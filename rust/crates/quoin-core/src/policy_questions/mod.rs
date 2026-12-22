// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Never-permits questions from authored roles, permissions and data
//! classifications (FR-275).
//!
//! A question asks whether the application policy gives a role access that no
//! record grants it. Everything here is decided from records that were already
//! read; the caller reads the two Cedar files and writes the result. No Cedar
//! source is parsed: the generated policy is assembled from authored names.

mod error;
mod records;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use engineering_assurance::policy_analysis::{
    ChangeImpactBinding, Question, QuestionSet, QuestionSetStatus, RequestEnvironment,
    staged_schema_path,
};
use ix_trace_rs::implements;
use quoin_quire::records::Corpus;

use crate::protocol::Diagnostic;

pub use error::{PolicyQuestionError, PolicyQuestionRefusal};
use records::{Assets, CedarEntities, Declaration, QuestionKey, Records, Traces};
pub use records::{CATEGORIES, CHECKED_TYPES, CLASSIFICATION};

/// The name of the question-set document in the output directory.
pub const QUESTION_SET_FILE: &str = "question-set.json";
/// Most questions one set holds.
pub const MAX_QUESTIONS: usize = 256;

const QUESTION_SET_PROTOCOL: &str = "authorization-policy-analysis-question-set/v1";
/// The staged application policy in the output directory.
pub const STAGED_POLICY: &str = "inputs/application.cedar";

type Result<T> = std::result::Result<T, PolicyQuestionError>;

/// The files of a finished question set, by path in the output directory.
pub type OutputFiles = BTreeMap<String, Vec<u8>>;

/// What to generate the questions from, beside the records.
#[derive(Debug, Clone, Copy)]
pub struct QuestionRequest<'a> {
    /// The policy record as the corpus names it.
    pub record: &'a Path,
    /// The policy record as the command line named it.
    pub given: &'a str,
    /// The `<org>/<repo>` of the repository, when it is known.
    pub repository: Option<&'a str>,
    /// The regulated categories that the loaded module declares.
    pub vocabulary: &'a [String],
    /// The regulated categories to ask about.
    pub watched: &'a BTreeSet<String>,
}

/// The questions one policy record needs, before its Cedar files are read.
#[derive(Debug)]
pub struct QuestionPlan {
    set: QuestionSet,
    /// The generated policies, by path.
    policies: Vec<(String, String)>,
    /// What was left out of the selection.
    notices: Vec<Diagnostic>,
}

/// Refuse a path that is not a normalized relative path with `/` separators.
///
/// # Errors
///
/// [`PolicyQuestionRefusal::InvalidPath`] naming `field` and the path.
#[implements("FR-275-AC-8")]
pub fn check_relative_path(field: &str, path: &str) -> Result<()> {
    let normalized = !path.is_empty()
        && !path.contains(['\\', '\0'])
        && path.as_bytes().get(1) != Some(&b':')
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    if normalized {
        return Ok(());
    }
    Err(PolicyQuestionError::new(
        PolicyQuestionRefusal::InvalidPath,
        field,
        path,
        "a path is relative to the repository, with no empty, . or .. part",
    ))
}

impl QuestionPlan {
    /// Decide the questions of one policy record for the watched categories.
    ///
    /// # Errors
    ///
    /// [`PolicyQuestionError`] names the field and value at fault.
    #[implements(
        "FR-275-AC-1",
        "FR-275-AC-3",
        "FR-275-AC-4",
        "FR-275-AC-10",
        "FR-275-AC-11"
    )]
    pub fn new(corpus: &Corpus, request: &QuestionRequest<'_>) -> Result<Self> {
        check_watched(request)?;
        let records = Records::new(corpus, request.repository)?;
        let declaration = Declaration::read(&records, request.record, request.given)?;
        check_relative_path("policy_file", &declaration.policy_file)?;
        check_relative_path("schema_file", &declaration.schema_file)?;
        let entities = &declaration.cedar_entities;
        let traces = declaration.traces()?;
        records.check_types()?;
        records.check_mapped(entities)?;
        let Assets {
            watched,
            mut notices,
        } = records.assets(entities, request.watched)?;
        notices.extend(records.unmapped_roles(entities));
        if let Some(asset) = watched
            .iter()
            .find(|asset| !entities.resources.contains_key(**asset))
        {
            return Err(PolicyQuestionError::new(
                PolicyQuestionRefusal::UnmappedWatchedAsset,
                "cedar_entities.resources",
                *asset,
                "a watched asset has no Cedar resource type",
            ));
        }
        records.check_verbs(entities, &watched)?;
        let grants = entities
            .roles
            .keys()
            .map(|role| Ok((role.as_str(), records.direct_grants(role)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        let asked = asked(entities, &watched, &grants)?;

        let mut questions = Vec::with_capacity(asked.len());
        let mut policies = Vec::with_capacity(asked.len());
        for (index, (id, key)) in asked.into_iter().enumerate() {
            let policies2_path = format!("policies/{:06}.cedar", index + 1);
            policies.push((policies2_path.clone(), policy_text(entities, &grants, &key)));
            questions.push(question(entities, &traces, id, key, policies2_path));
        }
        Ok(Self {
            set: QuestionSet {
                schema: QUESTION_SET_PROTOCOL.to_owned(),
                status: if questions.is_empty() {
                    QuestionSetStatus::NoWork
                } else {
                    QuestionSetStatus::Ready
                },
                policy_path: STAGED_POLICY.to_owned(),
                schema_path: staged_schema_path(&declaration.schema_file).to_owned(),
                source_policy_path: declaration.policy_file.clone(),
                source_schema_path: declaration.schema_file.clone(),
                environments: environments(entities),
                change_impact_bindings: traces
                    .environments
                    .into_iter()
                    .map(|(request_env, trace_ids)| ChangeImpactBinding {
                        request_env,
                        trace_ids,
                    })
                    .collect(),
                questions,
            },
            policies,
            notices,
        })
    }

    /// The repository path of the application policy.
    #[must_use]
    pub fn policy_file(&self) -> &str {
        &self.set.source_policy_path
    }

    /// The repository path of the Cedar schema.
    #[must_use]
    pub fn schema_file(&self) -> &str {
        &self.set.source_schema_path
    }

    /// Each asset or link that was left out, and why.
    #[must_use]
    #[implements("FR-275-AC-21")]
    pub fn notices(&self) -> &[Diagnostic] {
        &self.notices
    }

    /// The one line a successful run prints.
    #[must_use]
    #[implements("FR-275-AC-11")]
    pub fn summary(&self) -> String {
        let status = match self.set.status {
            QuestionSetStatus::Ready => "ready",
            QuestionSetStatus::NoWork => "no_work",
        };
        format!(
            "question_set={QUESTION_SET_FILE} status={status} questions={} generated_policy_files={}",
            self.set.questions.len(),
            self.policies.len()
        )
    }

    /// Every output file, with the exact bytes of the two Cedar files.
    ///
    /// The question set goes through the shared reader first, so what is
    /// written is what the analyzer accepts.
    ///
    /// # Errors
    ///
    /// [`PolicyQuestionRefusal::InvalidQuestionSet`] when the shared reader
    /// refuses the set.
    #[implements("FR-275-AC-6", "FR-275-AC-8")]
    pub fn into_files(self, policy: Vec<u8>, schema: Vec<u8>) -> Result<OutputFiles> {
        let refuse = |detail: String| {
            PolicyQuestionError::new(
                PolicyQuestionRefusal::InvalidQuestionSet,
                QUESTION_SET_FILE,
                QUESTION_SET_PROTOCOL,
                detail,
            )
        };
        let mut document =
            serde_json::to_vec_pretty(&self.set).map_err(|error| refuse(error.to_string()))?;
        document.push(b'\n');
        QuestionSet::parse(&document).map_err(|error| refuse(error.to_string()))?;
        let mut files: OutputFiles = self
            .policies
            .into_iter()
            .map(|(path, text)| (path, text.into_bytes()))
            .collect();
        files.insert(self.set.policy_path, policy);
        files.insert(self.set.schema_path, schema);
        files.insert(QUESTION_SET_FILE.to_owned(), document);
        Ok(files)
    }
}

/// Whether a directory still holds exactly the questions that this plan makes.
/// The two staged Cedar files are not compared: they are not decided here.
///
/// # Errors
///
/// [`PolicyQuestionRefusal::InvalidQuestionSet`] when the plan is no valid set.
#[implements("FR-279-AC-5")]
pub fn same_questions(plan: QuestionPlan, files: &OutputFiles) -> Result<bool> {
    let decided = |path: &str| path == QUESTION_SET_FILE || path.starts_with("policies/");
    let mut planned = plan.into_files(Vec::new(), Vec::new())?;
    planned.retain(|path, _| decided(path));
    Ok(planned
        .iter()
        .eq(files.iter().filter(|(path, _)| decided(path))))
}

/// Refuse a category that no classification can have: it would match nothing,
/// and the set would look complete.
#[implements("FR-275-AC-19")]
fn check_watched(request: &QuestionRequest<'_>) -> Result<()> {
    match request
        .watched
        .iter()
        .find(|category| !request.vocabulary.contains(category))
    {
        None => Ok(()),
        Some(category) => Err(PolicyQuestionError::new(
            PolicyQuestionRefusal::UnknownWatchedCategory,
            "--watch",
            category,
            format!(
                "one of these regulated categories per --watch: {}",
                request.vocabulary.join(", ")
            ),
        )),
    }
}

/// What each mapped role is granted: asset and verb.
type Grants<'a> = BTreeMap<&'a str, BTreeSet<(String, String)>>;

/// The mapped role, watched asset and verb combinations that no record grants,
/// by question id.
fn asked(
    entities: &CedarEntities,
    watched: &BTreeSet<&str>,
    grants: &Grants<'_>,
) -> Result<BTreeMap<String, QuestionKey>> {
    let mut asked = BTreeMap::new();
    let mut required = 0_usize;
    for (role, granted) in grants {
        for asset in watched {
            for verb in entities.actions.keys() {
                if granted.contains(&((*asset).to_owned(), verb.clone())) {
                    continue;
                }
                required += 1;
                if required > MAX_QUESTIONS {
                    continue;
                }
                let id = format!("never-permits:{role}:{verb}:{asset}");
                let key = ((*role).to_owned(), (*asset).to_owned(), verb.clone());
                if asked.insert(id.clone(), key).is_some() {
                    return Err(PolicyQuestionError::new(
                        PolicyQuestionRefusal::InvalidQuestionSet,
                        "questions.id",
                        id,
                        "two questions have this id",
                    ));
                }
            }
        }
    }
    if required > MAX_QUESTIONS {
        return Err(PolicyQuestionError::new(
            PolicyQuestionRefusal::QuestionBudgetExceeded,
            "questions",
            required.to_string(),
            format!("one question set holds at most {MAX_QUESTIONS} questions"),
        ));
    }
    Ok(asked)
}

fn environment(entities: &CedarEntities, action: &str, resource_type: &str) -> RequestEnvironment {
    RequestEnvironment {
        principal_type: entities.principal_type.clone(),
        action: action.to_owned(),
        resource_type: resource_type.to_owned(),
    }
}

/// Every environment the mapping can name, sorted and unique.
fn environments(entities: &CedarEntities) -> Vec<RequestEnvironment> {
    let environments: BTreeSet<RequestEnvironment> = entities
        .actions
        .values()
        .flat_map(|action| {
            entities
                .resources
                .values()
                .map(move |resource| environment(entities, action, resource))
        })
        .collect();
    environments.into_iter().collect()
}

/// The Cedar name of a key that was checked to be mapped.
fn name<'a>(names: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    names.get(key).map_or("", String::as_str)
}

#[implements("FR-275-AC-2", "FR-275-AC-12")]
fn question(
    entities: &CedarEntities,
    traces: &Traces,
    id: String,
    key: QuestionKey,
    policies2_path: String,
) -> Question {
    let authored = traces.questions.get(&key).cloned().unwrap_or_default();
    let (role_id, asset_id, verb) = key;
    Question::NeverPermits {
        id,
        request_env: environment(
            entities,
            name(&entities.actions, &verb),
            name(&entities.resources, &asset_id),
        ),
        role_id,
        asset_id,
        verb,
        policies2_path,
        traces: authored,
    }
}

/// The access that the asked role must not give: everything it permits, except
/// to a person who also holds a role with an authored grant. The exclusion does
/// not apply when the asked role is itself nested in that role, because then
/// every holder of the asked role would be excluded and nothing asked.
#[implements("FR-275-AC-2", "FR-275-AC-13")]
fn policy_text(
    entities: &CedarEntities,
    grants: &Grants<'_>,
    (role, asset, verb): &QuestionKey,
) -> String {
    let asked = name(&entities.roles, role);
    let granted = (asset.clone(), verb.clone());
    let exclusions: Vec<String> = grants
        .iter()
        .filter(|(other, access)| **other != role && access.contains(&granted))
        .map(|(other, _)| {
            let granting = name(&entities.roles, other);
            format!("principal in {granting} && !({asked} in {granting})")
        })
        .collect();
    let unless = if exclusions.is_empty() {
        String::new()
    } else {
        format!(" unless {{ {} }}", exclusions.join(" || "))
    };
    format!(
        "permit(principal in {asked}, action == {}, resource is {}){unless};\n",
        name(&entities.actions, verb),
        name(&entities.resources, asset),
    )
}
