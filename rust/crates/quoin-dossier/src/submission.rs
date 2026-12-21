// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Submission profiles and the package document (FR-244, FR-245, FR-246).
//!
//! A submission profile is module data that lays out one kind of submission
//! or audit package: its title, its bundle id and its ordered sections. Each
//! section names the clauses it answers and the dossier documents that answer
//! them. The engine knows no authority or regulation; every such fact lives in
//! the profile a module ships under `submissions/<name>.yaml`.
//!
//! The package document `DOS-PKG` is computed from the other documents of the
//! same run, in memory, and from an optional source-profile evaluation
//! (FR-181) that says which clauses apply. It writes clause ids only, never
//! clause text.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::{DossierError, DossierErrorCode, SourceFailure};
use crate::gap::{Gap, GapKind};
use crate::registry::{ContextDecisionSource, DocumentSpec, Generated, Registry};

/// The one accepted `schemaVersion` of a submission profile.
const PROFILE_SCHEMA: &str = "submission-profile-v1";

/// The one accepted `schemaVersion` of a source-profile evaluation.
const EVALUATION_SCHEMA: &str = "source-profile-evaluation-v1";

/// The ceiling on a profile or evaluation file, in bytes.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// The package document.
pub const PACKAGE_SPEC: DocumentSpec = DocumentSpec {
    kind: "submission-package",
    id: "DOS-PKG",
    title: "Submission package",
    needs_as_of: false,
};

/// The key of one clause set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetKey {
    /// The publishing authority.
    pub authority: String,
    /// The set id within the authority.
    pub id: String,
    /// The exact set version.
    pub version: String,
}

impl SetKey {
    fn text(&self) -> String {
        format!("{}/{}@{}", self.authority, self.id, self.version)
    }
}

/// Clauses of one set that a section answers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClauseRefs {
    /// The set.
    pub set: SetKey,
    /// Clause ids within the set.
    pub ids: Vec<String>,
}

/// An item the client supplies that no generator produces.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientItem {
    /// Unique within the section.
    pub id: String,
    /// What the client supplies.
    pub description: String,
    /// The committed repository file the client confirms as this item.
    #[serde(default)]
    pub confirmation: Option<ClientItemConfirmation>,
}

/// The exact repository version a client confirms for one supplied item.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientItemConfirmation {
    /// One repository-relative file path.
    pub path: String,
    /// Full commit object id containing the confirmed file bytes.
    pub revision: String,
}

/// One section of a submission.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Section {
    /// Unique within the profile.
    pub id: String,
    /// The section title.
    pub title: String,
    /// The clauses the section answers.
    #[serde(default)]
    pub clauses: Vec<ClauseRefs>,
    /// The dossier document kinds that answer them.
    #[serde(default)]
    pub documents: Vec<String>,
    /// Exact change-assurance record ids whose trails this section requires.
    #[serde(default, rename = "approvalRecords")]
    pub approval_records: Vec<String>,
    /// Items the client supplies.
    #[serde(default)]
    pub client_provided: Vec<ClientItem>,
}

/// A `submission-profile-v1` document.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SubmissionProfile {
    /// Always `submission-profile-v1`.
    pub schema_version: String,
    /// Equal to the file stem.
    pub name: String,
    /// The bundle title and the package heading.
    pub title: String,
    /// The bundle id passed to `quire export`.
    pub bundle_id: String,
    /// What the submission is.
    pub description: String,
    /// The sections, in reading order.
    pub sections: Vec<Section>,
    /// Exact mappings from evaluation context dimensions to authored source fields.
    #[serde(default, rename = "contextDecisions")]
    pub context_decisions: Vec<ContextDecision>,
}

/// A declared comparison between one evaluation dimension and authored records.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ContextDecision {
    /// Exact key in `source-profile-evaluation-v1.context`.
    pub dimension: String,
    /// Selected dossier document that renders the source record.
    pub document: String,
    /// Exact authored `record_type` and source directory name.
    pub record_type: String,
    /// Exact string member on the authored source record.
    pub field: String,
}

impl SubmissionProfile {
    /// Every document kind the sections name, once, in order of first
    /// appearance (FR-245 "Selection").
    #[must_use]
    pub fn document_kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = Vec::new();
        for kind in self.sections.iter().flat_map(|section| &section.documents) {
            if !kinds.contains(kind) {
                kinds.push(kind.clone());
            }
        }
        kinds
    }

    /// Every set key the sections name, once, in order of first appearance.
    fn set_keys(&self) -> Vec<&SetKey> {
        let mut keys: Vec<&SetKey> = Vec::new();
        for refs in self.sections.iter().flat_map(|section| &section.clauses) {
            if !keys.contains(&&refs.set) {
                keys.push(&refs.set);
            }
        }
        keys
    }
}

/// A submission run: the profile and the optional applicability input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// The selected profile.
    pub profile: SubmissionProfile,
    /// `--applicability`: a `source-profile-evaluation-v1` file.
    pub applicability: Option<PathBuf>,
}

fn usage(message: String) -> DossierError {
    DossierError::new(DossierErrorCode::InvalidSubmission, message)
}

/// Whether `name` is one plain path component, so `submissions/{name}.yaml`
/// cannot leave the `submissions/` directory.
fn is_plain_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(only)), None) if only == name
    ) && !name.contains('\\')
        && !name.starts_with('.')
        && !name.is_empty()
}

/// Whether a client confirmation names one plain repository-relative file.
#[implements("FR-244-AC-10")]
fn is_client_item_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.starts_with(':')
        && !path.contains('\\')
        && !path.bytes().any(|byte| byte.is_ascii_control())
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && part != ".git")
}

/// Whether `revision` is a full lower-case Git commit object id.
#[implements("FR-244-AC-10")]
fn is_full_commit_id(revision: &str) -> bool {
    matches!(revision.len(), 40 | 64)
        && revision
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn read_bounded(file: &Path) -> Result<String, String> {
    use std::io::Read as _;
    let handle = std::fs::File::open(file).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    handle
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).map_or(true, |len| len > MAX_FILE_BYTES) {
        return Err(format!("larger than {MAX_FILE_BYTES} bytes"));
    }
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

/// Find and read the profile `name` among the `submissions/` directories of
/// `roots`, and nowhere else (FR-244).
///
/// # Errors
///
/// [`DossierErrorCode::InvalidSubmission`] (exit 2) for a name that is not one
/// plain path component, a profile no root ships or two roots ship, a profile
/// that breaks the format, or a section naming an unregistered document kind.
pub fn load_profile(
    name: &str,
    roots: &[PathBuf],
    registry: &Registry,
) -> Result<SubmissionProfile, DossierError> {
    if !is_plain_name(name) {
        return Err(usage(format!(
            "submission profile name {name:?} must be one plain path component"
        ))
        .with_context("submission", name));
    }
    let mut shipped = roots
        .iter()
        .map(|root| root.join("submissions").join(format!("{name}.yaml")))
        .filter(|file| file.is_file());
    let Some(file) = shipped.next() else {
        return Err(usage(format!(
            "no installed module ships the submission profile `{name}` (looked for submissions/{name}.yaml in {} module root(s))",
            roots.len()
        ))
        .with_context("submission", name));
    };
    if let Some(second) = shipped.next() {
        return Err(usage(format!(
            "the submission profile `{name}` is shipped twice: {} and {}",
            file.display(),
            second.display()
        ))
        .with_context("submission", name));
    }
    let text = read_bounded(&file)
        .map_err(|reason| usage(format!("{}: cannot read: {reason}", file.display())))?;
    let profile = parse_profile(&file, name, &text)?;
    check_kinds_at(&profile, registry, Some(&file))?;
    Ok(profile)
}

/// Parse and check `text` as the profile named `stem`, naming `file` on a
/// refusal.
///
/// # Errors
///
/// [`DossierErrorCode::InvalidSubmission`] naming the file and the broken rule.
#[implements("FR-244-AC-9")]
pub fn parse_profile(
    file: &Path,
    stem: &str,
    text: &str,
) -> Result<SubmissionProfile, DossierError> {
    let bad = |rule: String| {
        usage(format!("{}: {rule}", file.display()))
            .with_context("file", file.display().to_string())
    };
    let value = quoin_yaml::from_str_without_aliases(text)
        .map_err(|error| bad(format!("not valid YAML: {error}")))?;
    let profile: SubmissionProfile = serde_json::from_value(value)
        .map_err(|error| bad(format!("not a submission profile: {error}")))?;
    if profile.schema_version != PROFILE_SCHEMA {
        return Err(bad(format!("schemaVersion must be `{PROFILE_SCHEMA}`")));
    }
    if profile.name.trim().is_empty() || profile.name != stem {
        return Err(bad(format!(
            "`name` must be non-empty and equal the file stem `{stem}`"
        )));
    }
    if profile.title.trim().is_empty() || profile.description.trim().is_empty() {
        return Err(bad("`title` and `description` must be non-empty".to_owned()));
    }
    let mut bundle = profile.bundle_id.chars();
    if !bundle
        .next()
        .is_some_and(|first| first.is_ascii_uppercase())
        || !bundle.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(bad("`bundleId` must match ^[A-Z][A-Z0-9-]*$".to_owned()));
    }
    if profile.sections.is_empty() {
        return Err(bad("`sections` must list at least one section".to_owned()));
    }
    let mut ids = BTreeSet::new();
    for section in &profile.sections {
        check_section(section, &mut ids).map_err(&bad)?;
    }
    let mut dimensions = BTreeSet::new();
    for decision in &profile.context_decisions {
        if decision.dimension.trim().is_empty()
            || decision.document.trim().is_empty()
            || decision.record_type.trim().is_empty()
            || decision.field.trim().is_empty()
        {
            return Err(bad("every contextDecisions mapping needs non-empty dimension, document, recordType and field".to_owned()));
        }
        if !is_plain_name(&decision.record_type) {
            return Err(bad(format!(
                "contextDecisions recordType `{}` must be one plain path component",
                decision.record_type
            )));
        }
        if !dimensions.insert(decision.dimension.as_str()) {
            return Err(bad(format!(
                "contextDecisions repeats dimension `{}`",
                decision.dimension
            )));
        }
        if !profile
            .sections
            .iter()
            .any(|section| section.documents.contains(&decision.document))
        {
            return Err(bad(format!(
                "contextDecisions document `{}` is not selected by a section",
                decision.document
            )));
        }
    }
    Ok(profile)
}

#[implements("FR-244-AC-8", "FR-244-AC-10")]
fn check_section(section: &Section, ids: &mut BTreeSet<String>) -> Result<(), String> {
    if section.id.trim().is_empty() || section.title.trim().is_empty() {
        return Err("every section needs a non-empty `id` and `title`".to_owned());
    }
    if !ids.insert(section.id.clone()) {
        return Err(format!("section id `{}` is repeated", section.id));
    }
    if section.documents.is_empty() && section.client_provided.is_empty() {
        return Err(format!(
            "section `{}` names no document and no client-provided item",
            section.id
        ));
    }
    let mut seen = BTreeSet::new();
    for refs in &section.clauses {
        for part in [&refs.set.authority, &refs.set.id, &refs.set.version] {
            if part.trim().is_empty() {
                return Err(format!(
                    "section `{}` names a clause set with an empty authority, id or version",
                    section.id
                ));
            }
        }
        if refs.ids.is_empty() {
            return Err(format!(
                "section `{}` names clause set {} with no clause ids",
                section.id,
                refs.set.text()
            ));
        }
        for clause in &refs.ids {
            if clause.trim().is_empty() || !seen.insert((refs.set.clone(), clause.clone())) {
                return Err(format!(
                    "section `{}` names clause {} {clause:?} twice or empty",
                    section.id,
                    refs.set.text()
                ));
            }
        }
    }
    let mut kinds = BTreeSet::new();
    for kind in &section.documents {
        if !kinds.insert(kind) {
            return Err(format!(
                "section `{}` names document `{kind}` twice",
                section.id
            ));
        }
    }
    if section
        .documents
        .iter()
        .any(|kind| kind == "approval-trail")
    {
        if section.approval_records.is_empty()
            || section
                .approval_records
                .iter()
                .any(|record| record.trim().is_empty())
        {
            return Err(format!(
                "section `{}` names approval-trail and must list non-empty approvalRecords",
                section.id
            ));
        }
        let unique: BTreeSet<&str> = section
            .approval_records
            .iter()
            .map(String::as_str)
            .collect();
        if unique.len() != section.approval_records.len() {
            return Err(format!(
                "section `{}` repeats an approvalRecords id",
                section.id
            ));
        }
    } else if !section.approval_records.is_empty() {
        return Err(format!(
            "section `{}` has approvalRecords but does not name approval-trail",
            section.id
        ));
    }
    let mut items = BTreeSet::new();
    for item in &section.client_provided {
        if item.id.trim().is_empty() || item.description.trim().is_empty() {
            return Err(format!(
                "section `{}` has a client-provided item with an empty id or description",
                section.id
            ));
        }
        if !items.insert(&item.id) {
            return Err(format!(
                "section `{}` names client-provided item `{}` twice",
                section.id, item.id
            ));
        }
        if let Some(confirmation) = &item.confirmation {
            if !is_client_item_path(&confirmation.path) {
                return Err(format!(
                    "section `{}` client item `{}` confirmation path must be one safe repository-relative file path",
                    section.id, item.id
                ));
            }
            if !is_full_commit_id(&confirmation.revision) {
                return Err(format!(
                    "section `{}` client item `{}` confirmation revision must be a full lowercase commit object id",
                    section.id, item.id
                ));
            }
        }
    }
    Ok(())
}

#[implements("FR-244-AC-9")]
#[cfg(test)]
fn check_kinds(profile: &SubmissionProfile, registry: &Registry) -> Result<(), DossierError> {
    check_kinds_at(profile, registry, None)
}

#[implements("FR-244-AC-9")]
fn check_kinds_at(
    profile: &SubmissionProfile,
    registry: &Registry,
    profile_file: Option<&Path>,
) -> Result<(), DossierError> {
    let known: Vec<&str> = registry.specs().map(|spec| spec.kind).collect();
    for section in &profile.sections {
        if let Some(kind) = section
            .documents
            .iter()
            .find(|kind| !known.contains(&kind.as_str()))
        {
            return Err(usage(format!(
                "section `{}` of submission profile `{}` names document kind `{kind}`, which has no registered generator; the kinds are {}",
                section.id,
                profile.name,
                known.join(", ")
            ))
            .with_context("section", section.id.as_str())
            .with_context("kind", kind.as_str()));
        }
    }
    for mapping in &profile.context_decisions {
        if !registry.supports_context_decision(
            &mapping.document,
            &mapping.record_type,
            &mapping.field,
        ) {
            let mut error = usage(format!(
                "contextDecisions maps {}.{} to `{}`, but that document does not render that source field",
                mapping.record_type, mapping.field, mapping.document
            ))
            .with_context("document", mapping.document.as_str())
            .with_context("record_type", mapping.record_type.as_str())
                .with_context("field", mapping.field.as_str());
            if let Some(file) = profile_file {
                error = error.with_context("file", file.display().to_string());
            }
            return Err(error);
        }
    }
    Ok(())
}

/// How a clause binds, as the evaluation reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Binding,
    NotBinding,
    Unresolved,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvaluatedClause {
    clause_id: String,
    outcome: Outcome,
}

#[derive(Debug, Deserialize)]
struct EvaluatedReport {
    clauses: Vec<EvaluatedClause>,
}

#[derive(Debug, Deserialize)]
struct EvaluatedSet {
    key: SetKey,
    #[serde(default)]
    report: Option<EvaluatedReport>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Evaluation {
    schema_version: String,
    #[serde(default)]
    context: BTreeMap<String, String>,
    sets: Vec<EvaluatedSet>,
}

/// The exact evaluation context and clause outcomes from one source profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcomes {
    /// Authored context dimensions and their exact values.
    pub(crate) context: BTreeMap<String, String>,
    /// Outcomes by set key and clause id; an unevaluated set is absent.
    clauses: BTreeMap<SetKey, Vec<(String, Outcome)>>,
}

/// Read the optional evaluation once for every document in a submission run.
///
/// # Errors
///
/// A source failure named `applicability` when the evaluation cannot be read
/// or does not have the supported schema.
#[implements("FR-249-AC-11", "FR-245-AC-11")]
pub(crate) fn submission_outcomes(
    submission: &Submission,
) -> Result<Option<Outcomes>, SourceFailure> {
    submission
        .applicability
        .as_deref()
        .map(read_applicability)
        .transpose()
}

/// Binding clauses assigned by a security-controls section in the run's
/// already-read applicability outcomes.
#[implements("FR-249-AC-11")]
pub(crate) fn security_control_clauses(
    submission: &Submission,
    outcomes: Option<&Outcomes>,
) -> Vec<String> {
    let Some(outcomes) = outcomes else {
        return Vec::new();
    };
    let mut clauses = BTreeSet::new();
    for section in &submission.profile.sections {
        if !section
            .documents
            .iter()
            .any(|kind| kind == "security-controls")
        {
            continue;
        }
        for refs in &section.clauses {
            let Some(rows) = outcomes.clauses.get(&refs.set) else {
                continue;
            };
            for clause in &refs.ids {
                if rows
                    .iter()
                    .any(|(id, outcome)| id == clause && *outcome == Outcome::Binding)
                {
                    clauses.insert(format!("{} {clause}", refs.set.text()));
                }
            }
        }
    }
    clauses.into_iter().collect()
}

/// Read `--applicability` (FR-245 "Applicability").
#[implements("FR-245-AC-11")]
fn read_applicability(path: &Path) -> Result<Outcomes, SourceFailure> {
    let failure = |detail: String| SourceFailure {
        source: "applicability".to_owned(),
        detail,
    };
    let text =
        read_bounded(path).map_err(|reason| failure(format!("{}: {reason}", path.display())))?;
    let evaluation: Evaluation = serde_json::from_str(&text).map_err(|error| {
        failure(format!(
            "{} is not a {EVALUATION_SCHEMA} document: {error}",
            path.display()
        ))
    })?;
    if evaluation.schema_version != EVALUATION_SCHEMA {
        return Err(failure(format!(
            "{} has schemaVersion {:?}; expected {EVALUATION_SCHEMA}",
            path.display(),
            evaluation.schema_version
        )));
    }
    let mut clauses_by_set = BTreeMap::new();
    for set in evaluation.sets {
        if let Some(report) = set.report {
            clauses_by_set.insert(
                set.key,
                report
                    .clauses
                    .into_iter()
                    .map(|clause| (clause.clause_id, clause.outcome))
                    .collect(),
            );
        }
    }
    Ok(Outcomes {
        context: evaluation.context,
        clauses: clauses_by_set,
    })
}

/// The applicability of one section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Applies {
    Yes,
    No,
    Undecided,
}

impl Applies {
    const fn label(self) -> &'static str {
        match self {
            Self::Yes => "applies",
            Self::No => "does not apply",
            Self::Undecided => "undecided",
        }
    }
}

/// What the package needs to know of one document of the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocumentResult {
    /// The document's kind.
    pub(crate) kind: String,
    /// The document's id.
    pub(crate) id: String,
    /// How many gaps it carries.
    pub(crate) gaps: usize,
    /// The gap rows, retained so section-specific documents can be projected
    /// onto the records named by one profile section.
    pub(crate) gap_details: Vec<Gap>,
}

/// Escape a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

/// Compute `DOS-PKG` from the profile, the optional evaluation and the other
/// documents of the run (FR-245).
///
/// # Errors
///
/// A source failure named `applicability` when the evaluation file cannot be
/// read or is not `source-profile-evaluation-v1`.
#[cfg(test)]
pub(crate) fn package(
    submission: &Submission,
    documents: &[DocumentResult],
) -> Result<Generated, SourceFailure> {
    let outcomes = submission_outcomes(submission)?;
    Ok(package_with_outcomes(
        submission,
        documents,
        outcomes.as_ref(),
        Path::new(""),
        None,
    )?)
}

/// Compute DOS-PKG using the submission evaluation already read for this run.
#[implements("FR-249-AC-11", "FR-245-AC-11", "FR-245-AC-12")]
pub(crate) fn package_with_outcomes(
    submission: &Submission,
    documents: &[DocumentResult],
    outcomes: Option<&Outcomes>,
    scope: &Path,
    decision_sources: Option<&[ContextDecisionSource]>,
) -> Result<Generated, SourceFailure> {
    let profile = &submission.profile;
    let mut gaps = Vec::new();
    if outcomes.is_none()
        && profile
            .sections
            .iter()
            .any(|section| !section.clauses.is_empty())
    {
        gaps.push(Gap::new(
            GapKind::NoApplicabilityInput,
            PACKAGE_SPEC.id,
            "no source-profile evaluation was supplied with --applicability, so no section's applicability is known",
        ));
    }
    gaps.extend(context_decision_gaps(
        &profile.context_decisions,
        outcomes.map(|value| &value.context),
        scope,
        decision_sources,
    )?);
    let mut body = String::new();
    let _ = writeln!(body, "# {}\n", cell(&profile.title));
    let _ = writeln!(body, "{}\n", profile.description.trim());
    body.push_str("## Sections\n\n");
    body.push_str(
        "| Section | Title | Applicability | Clauses | Documents | Provided by the client |\n",
    );
    body.push_str("|---|---|---|---|---|---|\n");
    for section in &profile.sections {
        let applies = section_applies(section, outcomes, &mut gaps);
        if applies == Applies::Undecided && outcomes.is_some() {
            gaps.push(
                Gap::new(
                    GapKind::SectionApplicabilityUndecided,
                    section.id.as_str(),
                    "no clause of this section is binding and at least one is unresolved under the supplied context",
                )
                .for_requirement(section.id.as_str()),
            );
        }
        body.push_str(&section_row(section, applies, documents, scope, &mut gaps));
    }
    body.push_str("\n## Clauses not in this package\n\n");
    let unmapped = unmapped_binding(profile, outcomes);
    if outcomes.is_none() {
        body.push_str("Not computed: no source-profile evaluation was supplied.\n");
    } else if unmapped.is_empty() {
        body.push_str("None: every binding clause of the named clause sets is in a section.\n");
    } else {
        for (key, clause) in &unmapped {
            let _ = writeln!(body, "- {} {clause}", key.text());
            gaps.push(
                Gap::new(
                    GapKind::ClauseNotInPackage,
                    format!("{} {clause}", key.text()),
                    "the clause is binding and no section of the profile names it",
                )
                .for_clause(clause.as_str()),
            );
        }
    }
    Ok(Generated {
        body,
        document_version: None,
        gaps,
    })
}

#[implements("FR-245-AC-11")]
fn context_decision_gaps(
    mappings: &[ContextDecision],
    context: Option<&BTreeMap<String, String>>,
    scope: &Path,
    decision_sources: Option<&[ContextDecisionSource]>,
) -> Result<Vec<Gap>, SourceFailure> {
    let mut gaps = Vec::new();
    for mapping in mappings {
        if let Some(sources) = decision_sources {
            let mut found = false;
            for source in sources
                .iter()
                .filter(|source| source.record_type == mapping.record_type)
            {
                found = true;
                decision_value_gap(
                    &mut gaps,
                    mapping,
                    Some((&source.value, &source.path)),
                    context.and_then(|values| values.get(&mapping.dimension)),
                );
            }
            if !found {
                decision_value_gap(
                    &mut gaps,
                    mapping,
                    None,
                    context.and_then(|values| values.get(&mapping.dimension)),
                );
            }
            continue;
        }
        let directory = scope.join("dossier/sources").join(&mapping.record_type);
        let mut directory_missing = false;
        for parent in [
            scope.join("dossier"),
            scope.join("dossier/sources"),
            directory.clone(),
        ] {
            match std::fs::symlink_metadata(&parent) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                    return Err(SourceFailure {
                        source: parent.display().to_string(),
                        detail:
                            "mapped source directory must be a directory within the selected scope"
                                .to_owned(),
                    });
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    directory_missing = true;
                    break;
                }
                Err(error) => {
                    return Err(SourceFailure {
                        source: parent.display().to_string(),
                        detail: format!("cannot inspect mapped source directory: {error}"),
                    });
                }
            }
        }
        if directory_missing {
            decision_value_gap(
                &mut gaps,
                mapping,
                None,
                context.and_then(|values| values.get(&mapping.dimension)),
            );
            continue;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                return Err(SourceFailure {
                    source: directory.display().to_string(),
                    detail: format!("cannot read mapped decision records: {error}"),
                });
            }
        };
        let mut files = entries
            .map(|entry| {
                entry
                    .map(|entry| entry.path())
                    .map_err(|error| SourceFailure {
                        source: directory.display().to_string(),
                        detail: format!("cannot read mapped decision record path: {error}"),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        files.sort();
        let mut found = false;
        for file in files {
            let metadata = std::fs::symlink_metadata(&file).map_err(|error| SourceFailure {
                source: file.display().to_string(),
                detail: format!("cannot inspect mapped decision record: {error}"),
            })?;
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(SourceFailure {
                    source: file.display().to_string(),
                    detail:
                        "mapped decision source must be a regular file within the selected scope"
                            .to_owned(),
                });
            }
            if file.extension().and_then(|extension| extension.to_str()) != Some("json") {
                return Err(SourceFailure {
                    source: file.display().to_string(),
                    detail: "mapped decision source must be a .json file".to_owned(),
                });
            }
            let text = std::fs::read_to_string(&file).map_err(|error| SourceFailure {
                source: file.display().to_string(),
                detail: format!("cannot read mapped decision record: {error}"),
            })?;
            let value: serde_json::Value =
                serde_json::from_str(&text).map_err(|error| SourceFailure {
                    source: file.display().to_string(),
                    detail: format!("mapped decision record is not valid JSON: {error}"),
                })?;
            if value.get("record_type").and_then(serde_json::Value::as_str)
                != Some(mapping.record_type.as_str())
            {
                return Err(SourceFailure {
                    source: file.display().to_string(),
                    detail: format!("record_type must be `{}`", mapping.record_type),
                });
            }
            let id = value.get("id").and_then(serde_json::Value::as_str);
            if id.is_none_or(|id| file.file_stem().and_then(|stem| stem.to_str()) != Some(id)) {
                return Err(SourceFailure {
                    source: file.display().to_string(),
                    detail: "source file stem must equal its non-empty string id".to_owned(),
                });
            }
            found = true;
            decision_value_gap(
                &mut gaps,
                mapping,
                Some((&value, &file)),
                context.and_then(|values| values.get(&mapping.dimension)),
            );
        }
        if !found {
            decision_value_gap(
                &mut gaps,
                mapping,
                None,
                context.and_then(|values| values.get(&mapping.dimension)),
            );
        }
    }
    Ok(gaps)
}

#[implements("FR-245-AC-11")]
fn decision_value_gap(
    gaps: &mut Vec<Gap>,
    mapping: &ContextDecision,
    record: Option<(&serde_json::Value, &Path)>,
    context_value: Option<&String>,
) {
    let record_label = record.map_or_else(
        || {
            format!(
                "{} source {}/<missing>.{}",
                mapping.document, mapping.record_type, mapping.field
            )
        },
        |(value, _file)| {
            let id = value
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("<unknown>");
            format!(
                "{} source {}/{}.{}",
                mapping.document, mapping.record_type, id, mapping.field
            )
        },
    );
    let authored = record.and_then(|(value, _)| {
        value
            .get(&mapping.field)
            .and_then(serde_json::Value::as_str)
    });
    let context_label = format!("source-profile-evaluation.context.{}", mapping.dimension);
    match (authored, context_value) {
        (Some(authored), Some(context)) if authored == context => {}
        (Some(authored), Some(context)) => gaps.push(Gap::new(
            GapKind::ContextDecisionMismatch,
            &mapping.dimension,
            format!("{record_label} is {authored:?}; {context_label} is {context:?}"),
        )),
        (authored, context) => gaps.push(Gap::new(
            GapKind::ContextDecisionMissing,
            &mapping.dimension,
            format!(
                "{record_label} is {}; {context_label} is {}",
                authored.map_or_else(|| "missing".to_owned(), |value| format!("{value:?}")),
                context.map_or_else(|| "missing".to_owned(), |value| format!("{value:?}")),
            ),
        )),
    }
}

/// The regular-file entry recorded for `path` in a committed tree or index.
struct ClientItemTreeFile {
    mode: String,
    object: String,
}

/// The exact file recorded for `path` in one committed tree.
#[implements("FR-245-AC-12")]
fn client_item_tree_file(
    root: &Path,
    revision: &str,
    path: &str,
) -> Result<Option<ClientItemTreeFile>, String> {
    let listing = quoin_store::trusted_git::read(
        root,
        &[
            "--literal-pathspecs",
            "ls-tree",
            "-r",
            "-z",
            revision,
            "--",
            path,
        ],
    )
    .ok_or_else(|| format!("could not read repository tree at {revision}"))?;
    let rows: Vec<&[u8]> = listing
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
        .collect();
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    if rows.len() != 1 {
        return Err(format!("repository path `{path}` is ambiguous"));
    }
    let tab = row
        .iter()
        .position(|byte| *byte == b'\t')
        .ok_or_else(|| format!("could not parse repository tree entry for `{path}`"))?;
    if &row[tab + 1..] != path.as_bytes() {
        return Ok(None);
    }
    let metadata = std::str::from_utf8(&row[..tab])
        .map_err(|_| format!("could not parse repository tree entry for `{path}`"))?;
    let fields: Vec<&str> = metadata.split(' ').collect();
    let [mode, object_type, object_id] = fields.as_slice() else {
        return Err(format!(
            "could not parse repository tree entry for `{path}`"
        ));
    };
    if *object_type != "blob" {
        return Ok(None);
    }
    Ok(Some(ClientItemTreeFile {
        mode: (*mode).to_owned(),
        object: (*object_id).to_owned(),
    }))
}

/// The exact file staged in the index for one literal path.
#[implements("FR-245-AC-12")]
fn client_item_index_file(root: &Path, path: &str) -> Result<ClientItemTreeFile, String> {
    let flags = quoin_store::trusted_git::read(
        root,
        &["--literal-pathspecs", "ls-files", "-v", "-z", "--", path],
    )
    .ok_or_else(|| "could not inspect the attachment's index flags".to_owned())?;
    let flag_rows: Vec<&[u8]> = flags
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
        .collect();
    if flag_rows.len() != 1 {
        return Err("could not identify one exact attachment index entry".to_owned());
    }
    let flag_row = flag_rows[0];
    if flag_row.first() != Some(&b'H') {
        return Err("the attachment's index flags prevent an exact checkout check".to_owned());
    }
    if flag_row.get(1) != Some(&b' ') || flag_row.get(2..) != Some(path.as_bytes()) {
        return Err("the attachment's index entry does not name the literal path".to_owned());
    }

    let staged = quoin_store::trusted_git::read(
        root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-z",
            "--",
            path,
        ],
    )
    .ok_or_else(|| "could not inspect the attachment's index entry".to_owned())?;
    let rows: Vec<&[u8]> = staged
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
        .collect();
    if rows.len() != 1 {
        return Err("could not identify one exact staged attachment".to_owned());
    }
    let row = rows[0];
    let tab = row
        .iter()
        .position(|byte| *byte == b'\t')
        .ok_or_else(|| "could not parse the attachment's index entry".to_owned())?;
    if &row[tab + 1..] != path.as_bytes() {
        return Err("the attachment's index entry does not name the literal path".to_owned());
    }
    let metadata = std::str::from_utf8(&row[..tab])
        .map_err(|_| "could not parse the attachment's index entry".to_owned())?;
    let fields: Vec<&str> = metadata.split(' ').collect();
    let [mode, object, stage] = fields.as_slice() else {
        return Err("could not parse the attachment's index entry".to_owned());
    };
    if *stage != "0" {
        return Err("the attachment has unresolved index stages".to_owned());
    }
    Ok(ClientItemTreeFile {
        mode: (*mode).to_owned(),
        object: (*object).to_owned(),
    })
}

#[cfg(unix)]
fn is_client_item_mode(metadata: &std::fs::Metadata, mode: &str) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    matches!(mode, "100644" | "100755")
        && ((metadata.permissions().mode() & 0o100 != 0) == (mode == "100755"))
}

#[cfg(not(unix))]
fn is_client_item_mode(_: &std::fs::Metadata, mode: &str) -> bool {
    mode == "100644"
}

/// The object id of an unfiltered regular file in the checkout.
#[implements("FR-245-AC-12")]
fn client_item_checkout_object(
    root: &Path,
    file: &ClientItemTreeFile,
    path: &str,
) -> Result<String, String> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut full_path = root.to_owned();
    let mut metadata = None;
    for (index, part) in parts.iter().enumerate() {
        full_path.push(part);
        let current = std::fs::symlink_metadata(&full_path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                format!("confirmed path `{path}` is missing from the checkout")
            } else {
                format!("could not inspect confirmed path `{path}`: {error}")
            }
        })?;
        if index + 1 == parts.len() {
            metadata = Some(current);
        } else if !current.file_type().is_dir() {
            return Err(format!(
                "confirmed path `{path}` has a non-directory checkout parent"
            ));
        }
    }
    let metadata = metadata.ok_or_else(|| format!("confirmed path `{path}` is empty"))?;
    if !metadata.file_type().is_file() || !is_client_item_mode(&metadata, &file.mode) {
        return Err(format!(
            "confirmed path `{path}` is not a regular file in the checkout"
        ));
    }
    let output =
        quoin_store::trusted_git::command(root, &["hash-object", "--no-filters", "--", path])
            .output()
            .map_err(|error| format!("could not hash confirmed path `{path}`: {error}"))?;
    if !output.status.success() {
        return Err(format!("could not hash confirmed path `{path}`"));
    }
    String::from_utf8(output.stdout)
        .map(|object| object.trim().to_owned())
        .map_err(|_| format!("could not parse hash for confirmed path `{path}`"))
}

/// Capture the repository's current commit once for a confirmation check.
#[implements("FR-245-AC-12")]
fn client_item_head(root: &Path) -> Result<String, String> {
    quoin_store::trusted_git::read(root, &["rev-parse", "--verify", "HEAD"])
        .and_then(|output| String::from_utf8(output).ok())
        .map(|output| output.trim().to_owned())
        .ok_or_else(|| "could not read repository HEAD".to_owned())
}

/// Whether the client's path still identifies the exact committed item.
#[implements("FR-245-AC-12")]
fn client_item_status(scope: &Path, item: &ClientItem) -> Result<String, String> {
    let confirmation = item
        .confirmation
        .as_ref()
        .ok_or_else(|| "no client confirmation was recorded".to_owned())?;
    let root = quoin_store::trusted_git::work_tree_root(scope)
        .ok_or_else(|| "repository state is unavailable".to_owned())?;
    let head = client_item_head(&root)?;
    let revision_spec = format!("{}^{{commit}}", confirmation.revision);
    let revision = quoin_store::trusted_git::read(
        &root,
        &["rev-parse", "--verify", "--end-of-options", &revision_spec],
    )
    .and_then(|output| String::from_utf8(output).ok())
    .map(|output| output.trim().to_owned())
    .filter(|output| output == &confirmation.revision)
    .ok_or_else(|| {
        format!(
            "confirmed revision {} is unavailable",
            confirmation.revision
        )
    })?;
    let ancestor = quoin_store::trusted_git::command(
        &root,
        &["merge-base", "--is-ancestor", &revision, &head],
    )
    .status()
    .map_err(|_| "could not compare the confirmed revision with HEAD".to_owned())?;
    if !ancestor.success() {
        return Err(format!(
            "confirmed revision {} is not in the current repository history",
            confirmation.revision
        ));
    }
    let confirmed_file =
        client_item_tree_file(&root, &revision, &confirmation.path)?.ok_or_else(|| {
            format!(
                "confirmed path `{}` is missing at its revision",
                confirmation.path
            )
        })?;
    if !matches!(confirmed_file.mode.as_str(), "100644" | "100755") {
        return Err(format!(
            "confirmed path `{}` is not a regular file at its revision",
            confirmation.path
        ));
    }
    let head_file = client_item_tree_file(&root, &head, &confirmation.path)?.ok_or_else(|| {
        format!(
            "confirmed path `{}` is missing from current HEAD",
            confirmation.path
        )
    })?;
    if !matches!(head_file.mode.as_str(), "100644" | "100755") {
        return Err(format!(
            "confirmed path `{}` is not a regular file at current HEAD",
            confirmation.path
        ));
    }
    if confirmed_file.object != head_file.object || confirmed_file.mode != head_file.mode {
        return Err(format!(
            "confirmed path `{}` changed after revision {}",
            confirmation.path, confirmation.revision
        ));
    }
    let changed = quoin_store::trusted_git::command(
        &root,
        &[
            "--literal-pathspecs",
            "log",
            "--full-history",
            "--format=%H",
            &format!("{revision}..{head}"),
            "--",
            &confirmation.path,
        ],
    )
    .output()
    .map_err(|_| "could not inspect attachment history".to_owned())?;
    if !changed.status.success() {
        return Err("could not inspect attachment history".to_owned());
    }
    if !changed.stdout.is_empty() {
        return Err(format!(
            "confirmed path `{}` changed after revision {} and requires a new confirmation",
            confirmation.path, confirmation.revision
        ));
    }
    let index_file = client_item_index_file(&root, &confirmation.path)?;
    if index_file.mode != head_file.mode || index_file.object != head_file.object {
        return Err(format!(
            "confirmed path `{}` has staged changes",
            confirmation.path
        ));
    }
    let checkout_object = client_item_checkout_object(&root, &head_file, &confirmation.path)?;
    if checkout_object != head_file.object {
        return Err(format!(
            "confirmed path `{}` has unstaged changes",
            confirmation.path
        ));
    }
    if client_item_head(&root)? != head {
        return Err("repository HEAD changed during the confirmation check".to_owned());
    }
    Ok(format!(
        "{} at commit {} (content not substantively verified)",
        confirmation.path, confirmation.revision
    ))
}

/// One row of the `Sections` table, adding the section's document and client
/// gaps to `gaps` (FR-245 "Section rows").
#[implements("FR-245-AC-9", "FR-245-AC-10", "FR-245-AC-12")]
fn section_row(
    section: &Section,
    applies: Applies,
    documents: &[DocumentResult],
    scope: &Path,
    gaps: &mut Vec<Gap>,
) -> String {
    let clauses: Vec<String> = section
        .clauses
        .iter()
        .flat_map(|refs| {
            refs.ids
                .iter()
                .map(move |id| format!("{} {id}", refs.set.text()))
        })
        .collect();
    let mut document_cells = Vec::new();
    for kind in &section.documents {
        let Some(result) = documents.iter().find(|result| &result.kind == kind) else {
            continue;
        };
        let section_gaps = if kind == "approval-trail" {
            result
                .gap_details
                .iter()
                .filter(|gap| {
                    gap.element_id().is_some_and(|element| {
                        section
                            .approval_records
                            .iter()
                            .any(|record| record == element)
                    })
                })
                .count()
        } else {
            result.gaps
        };
        if section_gaps == 0 {
            document_cells.push(format!("{} complete", result.id));
        } else {
            document_cells.push(format!("{} incomplete ({} gaps)", result.id, section_gaps));
            if applies != Applies::No {
                gaps.push(
                    Gap::new(
                        GapKind::SectionDocumentIncomplete,
                        section.id.as_str(),
                        format!("{} carries {} gap(s)", result.id, section_gaps),
                    )
                    .for_requirement(section.id.as_str())
                    .for_element(result.id.as_str()),
                );
            }
        }
    }
    let client_statuses: Vec<Result<String, String>> = section
        .client_provided
        .iter()
        .map(|item| client_item_status(scope, item))
        .collect();
    let client: Vec<String> = section
        .client_provided
        .iter()
        .zip(&client_statuses)
        .map(|(item, status)| match status {
                Ok(confirmation) => format!(
                    "{}: {} — supplied at {}; accepted exception: none recorded; substantive verification: not assessed",
                    item.id,
                    item.description.trim(),
                    confirmation
                ),
                Err(reason) => format!(
                    "{}: {} — unconfirmed ({reason}); accepted exception: none recorded; substantive verification: not assessed",
                    item.id,
                    item.description.trim(),
                ),
        })
        .collect();
    if applies != Applies::No {
        for (item, status) in section.client_provided.iter().zip(&client_statuses) {
            if let Err(reason) = status {
                gaps.push(
                    Gap::new(
                        GapKind::ClientItemUnconfirmed,
                        section.id.as_str(),
                        format!("{} is not confirmed: {reason}", item.id),
                    )
                    .for_requirement(section.id.as_str())
                    .for_element(item.id.as_str()),
                );
            }
        }
    }
    let joined = |items: &[String]| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            cell(&items.join("; "))
        }
    };
    let mut row = String::new();
    let _ = writeln!(
        row,
        "| {} | {} | {} | {} | {} | {} |",
        cell(&section.id),
        cell(&section.title),
        applies.label(),
        joined(&clauses),
        joined(&document_cells),
        joined(&client),
    );
    row
}

fn section_applies(section: &Section, outcomes: Option<&Outcomes>, gaps: &mut Vec<Gap>) -> Applies {
    if section.clauses.is_empty() {
        return Applies::Yes;
    }
    let Some(outcomes) = outcomes else {
        return Applies::Undecided;
    };
    let mut any_binding = false;
    let mut all_not_binding = true;
    for refs in &section.clauses {
        let set = outcomes.clauses.get(&refs.set);
        for clause in &refs.ids {
            let outcome = set.and_then(|rows| {
                rows.iter()
                    .find(|(id, _)| id == clause)
                    .map(|(_, outcome)| *outcome)
            });
            match outcome {
                Some(Outcome::Binding) => {
                    any_binding = true;
                    all_not_binding = false;
                }
                Some(Outcome::NotBinding) => {}
                Some(Outcome::Unresolved) => all_not_binding = false,
                None => {
                    all_not_binding = false;
                    gaps.push(
                        Gap::new(
                            GapKind::ProfileClauseUnresolved,
                            format!("{} {clause}", refs.set.text()),
                            format!(
                                "section {} names this clause, but the evaluation holds no outcome for it",
                                section.id
                            ),
                        )
                        .for_requirement(section.id.as_str())
                        .for_clause(clause.as_str()),
                    );
                }
            }
        }
    }
    if any_binding {
        Applies::Yes
    } else if all_not_binding {
        Applies::No
    } else {
        Applies::Undecided
    }
}

/// Expected approval-record scope from applicable and undecided profile sections.
#[implements("FR-250-AC-10", "FR-245-AC-9")]
pub(crate) fn expected_approval_records(
    profile: &SubmissionProfile,
    outcomes: Option<&Outcomes>,
) -> Vec<String> {
    let mut records = Vec::new();
    for section in profile.sections.iter().filter(|section| {
        section
            .documents
            .iter()
            .any(|kind| kind == "approval-trail")
    }) {
        if section_applies(section, outcomes, &mut Vec::new()) == Applies::No {
            continue;
        }
        for record in &section.approval_records {
            if !records.contains(record) {
                records.push(record.clone());
            }
        }
    }
    records
}

/// Binding clauses of the profile's sets that no section names, in the set's
/// own order (FR-245 "Coverage").
fn unmapped_binding(
    profile: &SubmissionProfile,
    outcomes: Option<&Outcomes>,
) -> Vec<(SetKey, String)> {
    let Some(outcomes) = outcomes else {
        return Vec::new();
    };
    let named: BTreeSet<(&SetKey, &String)> = profile
        .sections
        .iter()
        .flat_map(|section| &section.clauses)
        .flat_map(|refs| refs.ids.iter().map(move |id| (&refs.set, id)))
        .collect();
    let mut unmapped = Vec::new();
    for key in profile.set_keys() {
        let Some(rows) = outcomes.clauses.get(key) else {
            continue;
        };
        for (clause, outcome) in rows {
            if *outcome == Outcome::Binding && !named.contains(&(key, clause)) {
                unmapped.push((key.clone(), clause.clone()));
            }
        }
    }
    unmapped
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    const PROFILE: &str = r#"
schemaVersion: submission-profile-v1
name: example-submission
title: Example submission
bundleId: EX-SUB
description: A made-up submission used by tests.
sections:
  - id: "1"
    title: First
    clauses:
      - set: {authority: example-authority, id: example-set, version: "1"}
        ids: [A]
    documents: [stub-a]
  - id: "2"
    title: Second
    clauses:
      - set: {authority: example-authority, id: example-set, version: "1"}
        ids: [B]
    documents: [stub-b]
    clientProvided:
      - id: plan
        description: The client's written plan.
"#;

    fn profile() -> SubmissionProfile {
        parse_profile(
            Path::new("example-submission.yaml"),
            "example-submission",
            PROFILE,
        )
        .unwrap()
    }

    fn documents() -> Vec<DocumentResult> {
        vec![
            DocumentResult {
                kind: "stub-a".to_owned(),
                id: "DOS-STUB-A".to_owned(),
                gaps: 0,
                gap_details: Vec::new(),
            },
            DocumentResult {
                kind: "stub-b".to_owned(),
                id: "DOS-STUB-B".to_owned(),
                gaps: 1,
                gap_details: Vec::new(),
            },
        ]
    }

    fn evaluation(dir: &Path, rows: &[(&str, &str)]) -> PathBuf {
        let clauses: Vec<serde_json::Value> = rows
            .iter()
            .map(|(id, outcome)| {
                serde_json::json!({"clauseId": id, "force": "recommended", "outcome": outcome, "reasons": [], "expectedOutputs": []})
            })
            .collect();
        let value = serde_json::json!({
            "schemaVersion": "source-profile-evaluation-v1",
            "profile": "example",
            "context": {},
            "sets": [{
                "key": {"authority": "example-authority", "id": "example-set", "version": "1"},
                "layer": "profile",
                "status": "evaluated",
                "report": {
                    "schemaVersion": "clause-binding-v1",
                    "clauseSet": {"authority": "example-authority", "id": "example-set", "version": "1"},
                    "context": {},
                    "clauses": clauses
                }
            }],
            "summary": {"setsEvaluated": 1, "setsUnavailable": 0, "clauses": {"binding": 0, "not_binding": 0, "unresolved": 0}}
        });
        let path = dir.join("evaluation.json");
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    fn kinds(generated: &Generated) -> Vec<&'static str> {
        generated
            .gaps
            .iter()
            .map(|gap| gap.gap_kind.as_str())
            .collect()
    }

    #[trace("FR-244-AC-1")]
    #[test]
    fn the_profile_selects_its_documents_in_order_of_first_appearance() {
        assert_eq!(profile().document_kinds(), ["stub-a", "stub-b"]);
    }

    #[trace("FR-244-AC-4")]
    #[test]
    fn a_broken_profile_is_refused_naming_the_rule() {
        let refuse = |text: &str| {
            parse_profile(Path::new("p.yaml"), "example-submission", text)
                .err()
                .unwrap()
                .to_string()
        };
        assert!(
            refuse(&PROFILE.replace("name: example-submission", "name: other"))
                .contains("file stem")
        );
        assert!(refuse(&PROFILE.replace("bundleId: EX-SUB", "bundleId: ex")).contains("bundleId"));
        assert!(refuse(&PROFILE.replace("id: \"2\"", "id: \"1\"")).contains("repeated"));
        assert!(
            refuse(&PROFILE.replace("description: A made-up", "extra: 1\ndescription: A made-up"))
                .contains("not a submission profile")
        );
        assert!(
            refuse(&PROFILE.replace("    documents: [stub-a]\n", "")).contains("names no document")
        );
    }

    #[trace("FR-244-AC-9")]
    #[test]
    fn context_decision_mappings_require_unique_dimensions_and_selected_documents() {
        let mapping = "contextDecisions:\n  - dimension: documentation_level\n    document: stub-a\n    recordType: documentation_level_decision\n    field: level\n";
        let valid = PROFILE.replace("sections:\n", &format!("{mapping}sections:\n"));
        assert!(parse_profile(Path::new("p.yaml"), "example-submission", &valid).is_ok());
        let repeated = valid.replace(
            "sections:\n",
            "  - dimension: documentation_level\n    document: stub-b\n    recordType: documentation_level_decision\n    field: level\nsections:\n",
        );
        assert!(
            parse_profile(Path::new("p.yaml"), "example-submission", &repeated)
                .unwrap_err()
                .to_string()
                .contains("repeats dimension")
        );
        let unselected = valid.replace("document: stub-a", "document: stub-c");
        assert!(
            parse_profile(Path::new("p.yaml"), "example-submission", &unselected)
                .unwrap_err()
                .to_string()
                .contains("not selected")
        );
    }

    #[trace("FR-244-AC-9")]
    #[test]
    fn context_decision_mapping_must_match_a_field_rendered_by_its_document() {
        let mut registry = crate::registry::Registry::new();
        registry
            .register(Box::new(crate::product::DocumentationDecision))
            .unwrap();
        let text = "schemaVersion: submission-profile-v1\nname: p\ntitle: Package\nbundleId: REG-1\ndescription: Package\ncontextDecisions:\n  - dimension: documentation_level\n    document: documentation-level-decision\n    recordType: documentation_level_decision\n    field: level\nsections:\n  - id: decision\n    title: Decision\n    documents: [documentation-level-decision]\n";
        let profile = parse_profile(Path::new("p.yaml"), "p", text).unwrap();
        assert!(check_kinds(&profile, &registry).is_ok());

        for invalid in [
            text.replace("field: level", "field: unrendered"),
            text.replace(
                "recordType: documentation_level_decision",
                "recordType: software_description",
            ),
        ] {
            let profile = parse_profile(Path::new("p.yaml"), "p", &invalid).unwrap();
            let error = check_kinds_at(
                &profile,
                &registry,
                Some(Path::new("/module/submissions/p.yaml")),
            )
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("does not render that source field"),
                "{error}"
            );
            assert_eq!(
                error.context().get("file").map(String::as_str),
                Some("/module/submissions/p.yaml")
            );
        }
    }

    #[trace("FR-244-AC-8")]
    #[test]
    fn approval_records_validation_uses_the_file_aware_parser_boundary() {
        let file = Path::new("module/submissions/example-submission.yaml");
        let base = PROFILE.replace("documents: [stub-a]", "documents: [approval-trail]");
        let invalid_profiles = [
            base.clone(),
            base.replace(
                "documents: [approval-trail]",
                "documents: [approval-trail]\n    approvalRecords: []",
            ),
            base.replace(
                "documents: [approval-trail]",
                "documents: [approval-trail]\n    approvalRecords: [CAR-1, CAR-1]",
            ),
        ];
        for text in invalid_profiles {
            let error = parse_profile(file, "example-submission", &text)
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains(&file.display().to_string()), "{error}");
            assert!(error.contains("approvalRecords"), "{error}");
        }
    }

    #[trace("FR-244-AC-7")]
    #[test]
    fn a_name_that_is_not_one_plain_component_is_refused() {
        assert!(!is_plain_name("../p"));
        assert!(!is_plain_name("a/b"));
        assert!(!is_plain_name(".hidden"));
        assert!(is_plain_name("example-submission"));
    }

    #[trace("FR-244-AC-10")]
    #[test]
    fn client_confirmations_require_a_safe_relative_path_and_full_commit_id() {
        assert!(is_client_item_path("evidence/plan.md"));
        assert!(!is_client_item_path("../plan.md"));
        assert!(!is_client_item_path("/plan.md"));
        assert!(!is_client_item_path(".git/config"));
        assert!(!is_client_item_path(":(glob)**/*.md"));
        assert!(is_full_commit_id(
            "0123456789abcdef0123456789abcdef01234567"
        ));
        assert!(is_full_commit_id(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(!is_full_commit_id("0123456"));
        assert!(!is_full_commit_id(
            "0123456789ABCDEF0123456789ABCDEF01234567"
        ));
    }

    #[trace("FR-244-AC-10")]
    #[test]
    fn a_profile_rejects_malformed_client_confirmation_paths_and_revisions() {
        let template = |path: &str, revision: &str| {
            format!(
                "schemaVersion: submission-profile-v1\nname: example-submission\ntitle: Example\nbundleId: EX-1\ndescription: Example\nsections:\n  - id: docs\n    title: Documents\n    clientProvided:\n      - id: plan\n        description: Client plan\n        confirmation:\n          path: \"{path}\"\n          revision: \"{revision}\"\n"
            )
        };
        for (path, revision) in [
            ("../plan.md", "0123456789abcdef0123456789abcdef01234567"),
            ("evidence/plan.md", "short"),
        ] {
            assert!(
                parse_profile(
                    Path::new("example-submission.yaml"),
                    "example-submission",
                    &template(path, revision),
                )
                .is_err()
            );
        }
    }

    #[trace("FR-245-AC-4")]
    #[test]
    fn without_applicability_every_section_with_clauses_is_undecided() {
        let generated = package(
            &Submission {
                profile: profile(),
                applicability: None,
            },
            &documents(),
        )
        .unwrap();
        assert!(generated.body.contains("| 1 | First | undecided |"));
        assert_eq!(
            kinds(&generated),
            [
                "no_applicability_input",
                "section_document_incomplete",
                "client_item_unconfirmed"
            ]
        );
    }

    #[trace("FR-245-AC-2")]
    #[test]
    fn a_section_that_does_not_apply_adds_no_gap() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("A", "binding"), ("B", "not_binding")]);
        let generated = package(
            &Submission {
                profile: profile(),
                applicability: Some(path),
            },
            &documents(),
        )
        .unwrap();
        assert!(generated.body.contains("| 2 | Second | does not apply |"));
        assert!(generated.gaps.is_empty(), "{:?}", generated.gaps);
    }

    #[trace("FR-245-AC-3")]
    #[test]
    fn an_applicable_section_with_an_incomplete_document_adds_one_gap() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("A", "binding"), ("B", "binding")]);
        let generated = package(
            &Submission {
                profile: profile(),
                applicability: Some(path),
            },
            &documents(),
        )
        .unwrap();
        assert_eq!(
            kinds(&generated),
            ["section_document_incomplete", "client_item_unconfirmed"]
        );
        assert_eq!(generated.gaps[0].subject, "2");
        assert!(generated.gaps[0].detail.contains("DOS-STUB-B"));
    }

    #[trace("FR-245-AC-5")]
    #[test]
    fn a_clause_the_evaluation_does_not_hold_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("B", "not_binding")]);
        let generated = package(
            &Submission {
                profile: profile(),
                applicability: Some(path),
            },
            &documents(),
        )
        .unwrap();
        assert!(kinds(&generated).contains(&"profile_clause_unresolved"));
        assert!(kinds(&generated).contains(&"section_applicability_undecided"));
    }

    #[trace("FR-245-AC-6")]
    #[test]
    fn a_binding_clause_no_section_names_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(
            dir.path(),
            &[("A", "binding"), ("B", "not_binding"), ("C", "binding")],
        );
        let generated = package(
            &Submission {
                profile: profile(),
                applicability: Some(path),
            },
            &documents(),
        )
        .unwrap();
        assert!(
            generated
                .body
                .contains("- example-authority/example-set@1 C")
        );
        assert_eq!(kinds(&generated), ["clause_not_in_package"]);
    }

    #[trace("FR-245-AC-7")]
    #[test]
    fn an_evaluation_of_another_schema_is_a_source_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("evaluation.json");
        std::fs::write(&path, r#"{"schemaVersion":"other","sets":[]}"#).unwrap();
        let failure = package(
            &Submission {
                profile: profile(),
                applicability: Some(path),
            },
            &documents(),
        )
        .err()
        .unwrap();
        assert_eq!(failure.source, "applicability");
    }

    #[trace("FR-245-AC-8")]
    #[test]
    fn two_runs_give_the_same_package() {
        let submission = Submission {
            profile: profile(),
            applicability: None,
        };
        assert_eq!(
            package(&submission, &documents()).unwrap(),
            package(&submission, &documents()).unwrap()
        );
    }
}
