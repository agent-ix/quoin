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
use crate::registry::{DocumentSpec, Generated, Registry};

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
    check_kinds(&profile, registry)?;
    Ok(profile)
}

/// Parse and check `text` as the profile named `stem`, naming `file` on a
/// refusal.
///
/// # Errors
///
/// [`DossierErrorCode::InvalidSubmission`] naming the file and the broken rule.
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
    Ok(profile)
}

#[implements("FR-244-AC-8")]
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
    }
    Ok(())
}

fn check_kinds(profile: &SubmissionProfile, registry: &Registry) -> Result<(), DossierError> {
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
    profile: Option<String>,
    #[serde(default)]
    context: BTreeMap<String, String>,
    sets: Vec<EvaluatedSet>,
    #[serde(default)]
    ot_overlay: Option<EvaluatedOtOverlay>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvaluatedOtOverlay {
    source: String,
    level: String,
    selected_controls: Vec<String>,
    added_controls: Vec<String>,
    removed_controls: Vec<String>,
    selected_enhancements: Vec<String>,
    unresolved_controls: Vec<String>,
}

/// Outcomes by set key and clause id; a set the evaluation did not evaluate
/// is absent.
pub(crate) struct Outcomes {
    sets: BTreeMap<SetKey, Vec<(String, Outcome)>>,
    ot_overlay: Option<EvaluatedOtOverlay>,
}

/// Read the optional evaluation once for every document in a submission run.
///
/// # Errors
///
/// A source failure named `applicability` when the evaluation cannot be read
/// or does not have the supported schema.
#[implements("FR-249-AC-11")]
#[implements("FR-245-AC-11")]
pub(crate) fn submission_outcomes(
    submission: &Submission,
) -> Result<Option<Outcomes>, SourceFailure> {
    let outcomes = submission
        .applicability
        .as_deref()
        .map(read_applicability)
        .transpose()?;
    if submission.profile.name == "nist-sp800-82r3-ot"
        && outcomes
            .as_ref()
            .is_none_or(|result| result.ot_overlay.is_none())
    {
        return Err(SourceFailure {
            source: "applicability".to_owned(),
            detail: "the nist-sp800-82r3-ot submission requires a matching OT overlay evaluation"
                .to_owned(),
        });
    }
    Ok(outcomes)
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
            let Some(rows) = outcomes.sets.get(&refs.set) else {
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
    let is_ot_profile = evaluation.profile.as_deref() == Some("nist-sp800-82r3-ot");
    if is_ot_profile != evaluation.ot_overlay.is_some() {
        return Err(failure(format!(
            "{} has profile {:?} but {} OT overlay evaluation",
            path.display(),
            evaluation.profile,
            if is_ot_profile { "no" } else { "an unexpected" }
        )));
    }
    if let Some(overlay) = &evaluation.ot_overlay {
        if overlay.source != "NIST SP 800-82 Rev. 3 Appendix F Table 22"
            || evaluation.context.get("baseline") != Some(&overlay.level)
            || !matches!(overlay.level.as_str(), "low" | "moderate" | "high")
            || !evaluation.sets.iter().any(|set| {
                set.key.authority == "nist"
                    && set.key.id == "sp800-53"
                    && set.key.version == "5.2.0"
                    && set.report.is_some()
            })
        {
            return Err(failure(format!(
                "{} has an OT overlay that does not match its evaluated nist/sp800-53@5.2.0 baseline context",
                path.display()
            )));
        }
    }
    let Evaluation {
        sets, ot_overlay, ..
    } = evaluation;
    let mut outcomes = BTreeMap::new();
    for set in sets {
        if let Some(report) = set.report {
            let overlay_set = ot_overlay.is_some()
                && set.key.authority == "nist"
                && set.key.id == "sp800-53"
                && set.key.version == "5.2.0";
            let rows = report
                .clauses
                .into_iter()
                .map(|clause| {
                    let outcome = if overlay_set {
                        ot_overlay.as_ref().map_or(clause.outcome, |overlay| {
                            if overlay.unresolved_controls.contains(&clause.clause_id) {
                                Outcome::Unresolved
                            } else if overlay.selected_controls.contains(&clause.clause_id) {
                                Outcome::Binding
                            } else {
                                Outcome::NotBinding
                            }
                        })
                    } else {
                        clause.outcome
                    };
                    (clause.clause_id, outcome)
                })
                .collect();
            outcomes.insert(set.key, rows);
        }
    }
    Ok(Outcomes {
        sets: outcomes,
        ot_overlay,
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

fn joined_ids(ids: &[String]) -> String {
    if ids.is_empty() {
        "none".to_owned()
    } else {
        cell(&ids.join(", "))
    }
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
    ))
}

/// Compute DOS-PKG using the submission evaluation already read for this run.
#[implements("FR-249-AC-11")]
pub(crate) fn package_with_outcomes(
    submission: &Submission,
    documents: &[DocumentResult],
    outcomes: Option<&Outcomes>,
) -> Generated {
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
        body.push_str(&section_row(section, applies, documents, &mut gaps));
    }
    if let Some(overlay) = outcomes.and_then(|value| value.ot_overlay.as_ref()) {
        body.push_str("\n## Overlay applicability\n\n");
        let _ = writeln!(body, "Source: {}", cell(&overlay.source));
        let _ = writeln!(body, "Impact level: {}", cell(&overlay.level));
        let _ = writeln!(
            body,
            "Selected controls: {}",
            joined_ids(&overlay.selected_controls)
        );
        let _ = writeln!(
            body,
            "Added controls: {}",
            joined_ids(&overlay.added_controls)
        );
        let _ = writeln!(
            body,
            "Removed controls: {}",
            joined_ids(&overlay.removed_controls)
        );
        let _ = writeln!(
            body,
            "Selected enhancements: {}",
            joined_ids(&overlay.selected_enhancements)
        );
        let _ = writeln!(
            body,
            "Unresolved selected controls: {}",
            joined_ids(&overlay.unresolved_controls)
        );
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
    Generated {
        body,
        document_version: None,
        gaps,
    }
}

/// One row of the `Sections` table, adding the section's document and client
/// gaps to `gaps` (FR-245 "Section rows").
#[implements("FR-245-AC-9", "FR-245-AC-10")]
fn section_row(
    section: &Section,
    applies: Applies,
    documents: &[DocumentResult],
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
    let client: Vec<String> = section
        .client_provided
        .iter()
        .map(|item| format!("{}: {}", item.id, item.description.trim()))
        .collect();
    if applies != Applies::No {
        for item in &section.client_provided {
            gaps.push(
                Gap::new(
                    GapKind::ClientItemUnconfirmed,
                    section.id.as_str(),
                    format!(
                        "{} is provided by the client and is not checked here",
                        item.id
                    ),
                )
                .for_requirement(section.id.as_str())
                .for_element(item.id.as_str()),
            );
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
        let set = outcomes.sets.get(&refs.set);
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
        let Some(rows) = outcomes.sets.get(key) else {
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

    #[trace("FR-245-AC-11")]
    #[test]
    fn ot_submission_identity_rejects_ordinary_only_applicability_input() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("A", "binding")]);
        let mut input: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        input["profile"] = serde_json::json!("nist-sp800-53-ordinary");
        input["context"] = serde_json::json!({"baseline": "high"});
        std::fs::write(&path, input.to_string()).unwrap();
        let mut profile = profile();
        profile.name = "nist-sp800-82r3-ot".to_owned();
        let failure = package(
            &Submission {
                profile,
                applicability: Some(path),
            },
            &documents(),
        )
        .err()
        .expect("baseline-only input must not masquerade as OT");
        assert_eq!(failure.source, "applicability");
        assert!(
            failure.detail.contains("requires a matching OT overlay"),
            "{}",
            failure.detail
        );
    }

    #[trace("FR-245-AC-11")]
    #[test]
    fn ot_submission_identity_preserves_ordinary_legacy_applicability() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("A", "binding")]);
        let mut input: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        input.as_object_mut().unwrap().remove("profile");
        input.as_object_mut().unwrap().remove("context");
        std::fs::write(&path, input.to_string()).unwrap();
        let outcomes = submission_outcomes(&Submission {
            profile: profile(),
            applicability: Some(path),
        })
        .expect("legacy ordinary evaluation is accepted")
        .expect("applicability is present");
        assert!(outcomes.ot_overlay.is_none());
    }

    #[trace("FR-245-AC-11")]
    #[test]
    fn plat2487_ot_evaluation_refuses_a_context_mismatched_overlay() {
        let dir = tempfile::tempdir().unwrap();
        let path = evaluation(dir.path(), &[("A", "binding")]);
        let mut input: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        input["profile"] = serde_json::json!("nist-sp800-82r3-ot");
        input["context"] = serde_json::json!({"baseline": "high"});
        input["sets"][0]["key"] = serde_json::json!({
            "authority": "nist", "id": "sp800-53", "version": "5.2.0"
        });
        input["sets"][0]["report"]["clauseSet"] = serde_json::json!({
            "authority": "nist", "id": "sp800-53", "version": "5.2.0"
        });
        input["otOverlay"] = serde_json::json!({
            "source": "NIST SP 800-82 Rev. 3 Appendix F Table 22",
            "level": "moderate",
            "selectedControls": ["A"],
            "addedControls": [],
            "removedControls": [],
            "selectedEnhancements": [],
            "unresolvedControls": []
        });
        std::fs::write(&path, input.to_string()).unwrap();
        let failure = match read_applicability(&path) {
            Err(failure) => failure,
            Ok(_) => panic!("mismatched overlay is refused"),
        };
        assert_eq!(failure.source, "applicability");
        assert!(failure.detail.contains("baseline context"), "{failure:?}");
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
