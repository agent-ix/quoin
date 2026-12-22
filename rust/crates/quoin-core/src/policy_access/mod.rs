// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Recorded policy questions beside approved and configured access (FR-279).
//!
//! This joins results that exist. It runs no Cedar, reads no policy text and
//! keeps the recorded verdict and the configured decision apart.

mod types;

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use engineering_assurance::policy_analysis::{
    AnalysisResult, DocumentError, Question, QuestionInputs, QuestionSet, RequestEnvironment,
    Verdict,
};
use ix_trace_rs::implements;
use quoin_evidence::store::{read_policy_analyses, read_policy_analysis};
use quoin_evidence::{EvidenceError, EvidenceSource, SuiteId};
use quoin_quire::paths::{Address, Corpus, Coverage, Record, UtcTime};

use crate::effective_access::{
    AccessError, AccessQuery, AccessReport, Action, CandidateOutcome, Decision, group_in_tenant,
    role_subjects,
};
use crate::entitlement_snapshots::{
    Comparison as DriftRequest, DriftReport, History, PointReport, SnapshotError, SourceKind,
    compare,
};
use crate::policy_questions::{
    OutputFiles, PolicyQuestionError, QUESTION_SET_FILE, QuestionPlan, STAGED_POLICY,
    same_questions,
};

use types::LIMITS;
pub use types::{
    AnalysedInput, Answer, Comparison, Deployed, Gap, Holder, HolderAccess, PolicyAccessReport,
    PolicyStatement, Row, RunKey, TextChange, TextMatch, TextObservation, Unmatched,
    UnmatchedReason,
};

/// The JSON Schema of the report.
pub const POLICY_ACCESS_SCHEMA: &str = include_str!("../../schemas/policy-access-v1.schema.json");

/// Why no report is made.
#[derive(Debug, thiserror::Error)]
pub enum PolicyAccessError {
    /// An input contradicts another one or is missing.
    #[error("invalid_policy_access_request: {0}")]
    Invalid(String),
    /// The question-set document does not read.
    #[error("invalid_question_set: {0}")]
    QuestionSet(#[from] DocumentError),
    /// The records give no question set.
    #[error(transparent)]
    Questions(#[from] PolicyQuestionError),
    /// A recorded run does not read.
    #[error(transparent)]
    Evidence(#[from] EvidenceError),
    /// The entitlement evidence cannot be compared.
    #[error(transparent)]
    Entitlements(#[from] SnapshotError),
    /// The approved assignments cannot be searched.
    #[error(transparent)]
    Access(#[from] AccessError),
}

type Result<T> = std::result::Result<T, PolicyAccessError>;

/// One recorded policy analysis that a request names.
#[derive(Debug)]
pub struct RecordedRun {
    key: RunKey,
    result: AnalysisResult,
    superseded: bool,
}

impl RecordedRun {
    /// Read a run, and whether a later policy analysis of its suite exists.
    ///
    /// # Errors
    /// Refuses a key without a policy analysis, and a pair that does not read.
    #[implements("FR-279-AC-6")]
    pub fn read(source: &impl EvidenceSource, key: RunKey) -> Result<Self> {
        let suite = SuiteId::new(key.suite.as_str());
        let Some(record) = read_policy_analysis(source, &suite, &key.timestamp)? else {
            return Err(PolicyAccessError::Invalid(format!(
                "{} has no recorded policy analysis at {}",
                key.suite, key.timestamp
            )));
        };
        let mut runs = read_policy_analyses(source)?.into_iter();
        let last = runs.rfind(|entry| entry.suite == suite);
        Ok(Self {
            superseded: last.is_none_or(|entry| entry.timestamp != record.run.timestamp),
            result: record.result,
            key,
        })
    }
}

/// A deployed policy text and its bytes.
pub type DeployedText = (TextObservation, Vec<u8>);

/// Everything a report joins, beside the questions of the current records.
pub struct Inputs<'a> {
    /// The dated exports.
    pub history: &'a History,
    /// The FR-270 comparison. Each asset of a question replaces its query.
    pub entitlements: DriftRequest<'a>,
    /// The authorization-policy record.
    pub policy_record: &'a Address,
    /// The question-set directory, as the request names it.
    pub question_set: &'a str,
    /// The files of that directory.
    pub files: &'a OutputFiles,
    /// The run that answered the questions.
    pub analysis: &'a RecordedRun,
    /// The run that compared two revisions.
    pub comparison: Option<&'a RecordedRun>,
    /// The deployed text at the current point.
    pub deployed: Option<&'a DeployedText>,
    /// The deployed text at the earlier point.
    pub previously_deployed: Option<&'a DeployedText>,
}

/// Join the recorded answers with approved and configured access. `plan` holds
/// the questions that the current records give.
///
/// # Errors
/// Returns [`PolicyAccessError`] when an input does not read or contradicts
/// another one.
#[implements("FR-279-AC-1", "FR-279-AC-7", "FR-279-AC-10")]
pub fn report<'a>(inputs: &Inputs<'a>, plan: QuestionPlan) -> Result<PolicyAccessReport<'a>> {
    let staged = |path: &str| {
        inputs.files.get(path).ok_or_else(|| {
            PolicyAccessError::Invalid(format!("{} has no {path}", inputs.question_set))
        })
    };
    let set = QuestionSet::parse(staged(QUESTION_SET_FILE)?)?;
    if let Some(source) = inputs
        .history
        .unexpected_source(inputs.entitlements.sources)
    {
        return Err(PolicyAccessError::Invalid(format!(
            "an export of {} ({:?}) is not of one of the sources",
            source.source_authority, source.source_kind
        )));
    }
    let mut unmatched = Vec::new();
    let mut policy = statement(inputs, staged(STAGED_POLICY)?)?;
    if !same_questions(plan, inputs.files)? {
        policy.gaps.insert(Gap::QuestionsDifferFromRecords);
    }
    other_answers(inputs.analysis, &set, &mut policy.gaps, &mut unmatched);
    let comparisons = inputs
        .comparison
        .map_or_else(Vec::new, |run| comparisons(run, &set, &mut unmatched));
    let mut access = BTreeMap::new();
    let mut rows = Vec::new();
    for question in &set.questions {
        let Question::NeverPermits {
            role_id,
            asset_id,
            verb,
            request_env,
            ..
        } = question
        else {
            continue;
        };
        let mut gaps = policy.gaps.clone();
        let (role, asset) = (inputs.address(role_id)?, inputs.address(asset_id)?);
        let record = |address| inputs.entitlements.approved.record(address);
        if record(&role).and_then(Record::kind) != Some("role") || record(&asset).is_none() {
            gaps.insert(Gap::UnresolvedRecord);
        }
        let drift = match access.entry(asset.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => new.insert(inputs.compare(&asset)?),
        };
        let mut bindings = drift.current.bindings.iter();
        if !bindings.any(|binding| binding.security_asset == asset) {
            gaps.insert(Gap::AssetNotInExports);
        }
        let of_environment = || comparisons.iter().filter(|c| c.environment == *request_env);
        if !of_environment().any(|comparison| comparison.change.is_some()) {
            gaps.insert(Gap::NoComparison);
        }
        rows.push(Row {
            question: question.id().to_owned(),
            analysis: answer(inputs.analysis, &set, question, &mut gaps),
            comparisons: of_environment().map(|c| c.id.clone()).collect(),
            holders: inputs.holders(drift, &role, (&asset, verb), &mut gaps)?,
            role,
            asset,
            verb: verb.clone(),
            environment: request_env.clone(),
            gaps,
        });
    }
    if rows.is_empty() {
        policy.gaps.insert(Gap::NoQuestions);
    }
    Ok(PolicyAccessReport {
        schema: "quoin.policy-access/v1",
        policy,
        rows,
        comparisons,
        access,
        unmatched,
        limits: LIMITS,
    })
}

/// What is known about the policy text, with the gaps of the text and the runs.
#[implements("FR-279-AC-4", "FR-279-AC-6")]
fn statement(inputs: &Inputs<'_>, analysed: &[u8]) -> Result<PolicyStatement> {
    let mut gaps = BTreeSet::new();
    let request = &inputs.entitlements;
    if inputs.analysis.superseded || inputs.comparison.is_some_and(|run| run.superseded) {
        gaps.insert(Gap::LaterAnalysisRecorded);
    }
    let now = deployed(inputs.deployed, &request.evaluation.as_of, analysed)?;
    match &now {
        None => {
            gaps.insert(Gap::DeployedPolicyNotSupplied);
        }
        Some(now) => {
            gaps.extend((now.text == TextMatch::Different).then_some(Gap::DeployedPolicyDiffers));
            gaps.extend(now.stale.then_some(Gap::DeployedPolicyStale));
        }
    }
    let before = match (&request.previous, inputs.previously_deployed) {
        (Some(point), text) => deployed(text, point.as_of, analysed)?,
        (None, None) => None,
        (None, Some(_)) => {
            return Err(PolicyAccessError::Invalid(
                "previously_deployed needs a previous point".to_owned(),
            ));
        }
    };
    if let (Some(now), Some(before)) = (&now, &before)
        && now.observation.observed_at < before.observation.observed_at
    {
        return Err(PolicyAccessError::Invalid(format!(
            "deployed policy {}: it was observed before the text of the earlier point",
            now.observation.file
        )));
    }
    let fresh = |seen: Option<&Deployed>| seen.is_some_and(|text| !text.stale);
    let text_change = if !fresh(now.as_ref()) || !fresh(before.as_ref()) {
        gaps.insert(if request.previous.is_some() {
            Gap::TextChangeUnknown
        } else {
            Gap::NoPreviousPoint
        });
        TextChange::Unknown
    } else if inputs.deployed.map(|text| &text.1) == inputs.previously_deployed.map(|text| &text.1)
    {
        TextChange::Same
    } else {
        TextChange::Different
    };
    Ok(PolicyStatement {
        record: inputs.policy_record.clone(),
        analysed_input: AnalysedInput {
            path: format!("{}/{STAGED_POLICY}", inputs.question_set),
            basis: "caller_statement",
        },
        analysis: inputs.analysis.key.clone(),
        comparison: inputs.comparison.map(|run| run.key.clone()),
        deployed: now,
        previously_deployed: before,
        text_change,
        gaps,
    })
}

fn deployed(
    text: Option<&DeployedText>,
    as_of: &UtcTime,
    analysed: &[u8],
) -> Result<Option<Deployed>> {
    let Some((seen, bytes)) = text else {
        return Ok(None);
    };
    if seen.observed_at > *as_of
        || seen.fresh_until <= seen.observed_at
        || seen.source.trim().is_empty()
    {
        return Err(PolicyAccessError::Invalid(format!(
            "deployed policy {}: it needs a source, an observation not later than its point and a \
             later fresh_until",
            seen.file
        )));
    }
    Ok(Some(Deployed {
        observation: seen.clone(),
        stale: *as_of >= seen.fresh_until,
        text: if bytes == analysed {
            TextMatch::Equal
        } else {
            TextMatch::Different
        },
    }))
}

/// Find the answers that belong to no row.
#[implements("FR-279-AC-7")]
fn other_answers(
    run: &RecordedRun,
    set: &QuestionSet,
    gaps: &mut BTreeSet<Gap>,
    unmatched: &mut Vec<Unmatched>,
) {
    for result in &run.result.questions {
        let asked = set.questions.iter().find(|asked| asked.id() == result.id);
        let reason = match asked {
            Some(Question::NeverPermits { .. }) => continue,
            Some(Question::ActionClosed { .. }) => UnmatchedReason::OtherQuestionKind,
            None => {
                gaps.insert(Gap::SetAndResultDiffer);
                UnmatchedReason::QuestionNotInSet
            }
        };
        unmatched.push(Unmatched::new(&run.key, result, reason));
    }
}

/// The recorded answer to one question of the set.
#[implements("FR-279-AC-2", "FR-279-AC-7")]
fn answer(
    run: &RecordedRun,
    set: &QuestionSet,
    question: &Question,
    gaps: &mut BTreeSet<Gap>,
) -> Option<Answer> {
    let mut results = run.result.questions.iter();
    let Some(result) = results.find(|result| result.id == question.id()) else {
        gaps.insert(Gap::NoResult);
        return None;
    };
    let same = matches!(
        (question, &result.inputs),
        (
            Question::NeverPermits { policies2_path: asked, traces, .. },
            QuestionInputs::NeverPermits { policy_path, schema_path, policies2_path },
        ) if asked == policies2_path
            && *traces == result.traces
            && *policy_path == set.policy_path
            && *schema_path == set.schema_path
    );
    if !same || result.request_env != *question.request_env() {
        gaps.insert(Gap::SetAndResultDiffer);
    }
    if !matches!(result.verdict, Verdict::Holds | Verdict::DoesNotHold) {
        gaps.insert(Gap::NoVerdict);
    }
    Some(Answer::new(&run.key, result))
}

/// The change-impact results of this policy for the asked environments.
#[implements("FR-279-AC-8")]
fn comparisons(
    run: &RecordedRun,
    set: &QuestionSet,
    unmatched: &mut Vec<Unmatched>,
) -> Vec<Comparison> {
    let asked = |environment: &RequestEnvironment| {
        set.questions.iter().any(|question| {
            matches!(question, Question::NeverPermits { .. })
                && question.request_env() == environment
        })
    };
    let mut listed = Vec::new();
    for result in &run.result.questions {
        let reason = match &result.inputs {
            QuestionInputs::ChangeImpact {
                source_policy_path,
                source_schema_path,
                from,
                to,
                ..
            } => {
                if *source_policy_path != set.source_policy_path
                    || *source_schema_path != set.source_schema_path
                {
                    UnmatchedReason::OtherSourcePaths
                } else if asked(&result.request_env) {
                    listed.push(Comparison {
                        id: result.id.clone(),
                        environment: result.request_env.clone(),
                        from: from.clone(),
                        to: to.clone(),
                        change: result.change_impact,
                        analysis: Answer::new(&run.key, result),
                    });
                    continue;
                } else {
                    UnmatchedReason::EnvironmentNotAsked
                }
            }
            QuestionInputs::NeverPermits { .. } | QuestionInputs::ActionClosed { .. } => {
                UnmatchedReason::OtherQuestionKind
            }
        };
        unmatched.push(Unmatched::new(&run.key, result, reason));
    }
    listed
}

impl<'a> Inputs<'a> {
    fn address(&self, id: &str) -> Result<Address> {
        Address::new(self.policy_record.repo(), id)
            .ok_or_else(|| PolicyAccessError::Invalid(format!("{id} is no record id")))
    }

    fn compare(&self, asset: &Address) -> Result<DriftReport<'a>> {
        let mut evaluation = self.entitlements.evaluation.clone();
        evaluation.query = AccessQuery::ToResource {
            resource: asset.clone(),
        };
        let mut request = self.entitlements;
        request.evaluation = &evaluation;
        Ok(compare(self.history, &request)?)
    }

    /// The people of a role at each point, with their two decisions.
    #[implements("FR-279-AC-3", "FR-279-AC-9")]
    fn holders(
        &self,
        drift: &DriftReport<'_>,
        role: &Address,
        access: (&Address, &str),
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<Vec<Holder>> {
        let (now, mut complete) = people(self.entitlements.approved, &drift.current, role)?;
        let mut everyone = now.clone();
        let mut before = None;
        if let Some((point, report)) = self.entitlements.previous.zip(drift.previous.as_ref()) {
            let (held, known) = people(point.approved, report, role)?;
            complete &= known;
            everyone.extend(held.iter().cloned());
            before = Some((held, report));
        }
        if !complete {
            gaps.insert(Gap::RoleHoldersIncomplete);
        } else if now.is_empty() {
            gaps.insert(Gap::NoRoleHolder);
        }
        let mut state = |held: &BTreeSet<Address>, report: &PointReport<'_>, person: &Address| {
            let approved = decision(&report.approved, person, access);
            let configured = decision(&report.configured, person, access);
            if [approved, configured].contains(&Decision::Unknown) {
                gaps.insert(Gap::DecisionUnknown);
            }
            HolderAccess {
                holds_role: held.contains(person),
                approved,
                configured,
            }
        };
        Ok(everyone
            .into_iter()
            .map(|person| Holder {
                current: state(&now, &drift.current, &person),
                previous: before
                    .as_ref()
                    .map(|(held, report)| state(held, report, &person)),
                principal: person,
            })
            .collect())
    }
}

/// The people that approved assignments give a role at one point, and whether
/// the list is complete. The selected directory exports replace each group by
/// its members. They also say which unapproved subjects are people.
fn people(
    approved: &Corpus,
    report: &PointReport<'_>,
    role: &Address,
) -> Result<(BTreeSet<Address>, bool)> {
    let assigned = role_subjects(approved, &report.approved.request, role)?;
    let mut complete = assigned.complete;
    let (mut groups, mut accounts) = (BTreeSet::new(), BTreeSet::new());
    for source in &report.sources {
        if source.source.source_kind == SourceKind::Directory {
            complete &= source.coverage == Coverage::Complete;
        }
        if let Some(export) = source.snapshot {
            groups.extend(export.memberships.iter().map(|row| &row.group));
            accounts.extend(export.accounts.iter().map(|row| &row.principal));
        }
    }
    let mut people = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut open: Vec<Address> = assigned.subjects.into_iter().collect();
    while let Some(subject) = open.pop() {
        if !seen.insert(subject.clone()) {
            continue;
        }
        let record = approved.record(&subject);
        let kind = record.and_then(Record::kind);
        if groups.contains(&subject) || kind == Some("access_group") {
            let tenant = &report.approved.request.scope;
            match record.map(|group| group_in_tenant(group, tenant)) {
                Some(CandidateOutcome::Inapplicable) => continue,
                None | Some(CandidateOutcome::Allow) => (),
                Some(CandidateOutcome::Deny | CandidateOutcome::Unknown) => complete = false,
            }
            let edges = report.membership_origins.iter();
            let members = edges.filter(|edge| edge.group == subject);
            open.extend(members.map(|edge| edge.member.clone()));
        } else if kind == Some("principal") || accounts.contains(&subject) {
            people.insert(subject);
        } else {
            complete = false;
        }
    }
    Ok((people, complete))
}

/// The decision for one person, or what the report says of an unlisted one.
fn decision(report: &AccessReport, person: &Address, (asset, verb): (&Address, &str)) -> Decision {
    let listed = report.decisions.iter().find(|listed| {
        listed.principal == *person
            && listed.target == *asset
            && matches!(&listed.action, Action::Operational(action) if action == verb)
    });
    listed.map_or(report.absence, |listed| listed.decision)
}
