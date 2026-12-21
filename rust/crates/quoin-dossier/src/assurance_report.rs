// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Offline assurance reports over digest-verified frozen inputs (FR-239).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tempfile::Builder;

use ::quoin_assurance::matrix;

use crate::{DossierError, DossierErrorCode};

const REQUEST_PROTOCOL: &str = "quoin.assurance-report-request/v1";
const MANIFEST_PROTOCOL: &str = "quoin.assurance-report-manifest/v1";
const MAX_REQUEST_BYTES: u64 = 1_048_576;
const MAX_INPUT_BYTES: u64 = 33_554_432;
const MAX_TOTAL_INPUT_BYTES: u64 = 134_217_728;
const MAX_RENDERED_EXCERPT_BYTES: usize = 65_536;

/// Result of publishing one offline assurance report.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssuranceReportResult {
    /// The selected operation.
    pub operation: String,
    /// The published output directory.
    pub output_directory: PathBuf,
    /// Digests of the files published by the operation.
    pub files: BTreeMap<String, String>,
}

/// Identity of one software subject described by the report request.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SubjectIdentity {
    subject_id: String,
    name: String,
    version: String,
    artifact_name: String,
    sha256: String,
    source_revision: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Operation {
    Generate,
    Compare,
}

impl Operation {
    fn as_str(self) -> &'static str {
        match self {
            Self::Generate => "generate",
            Self::Compare => "compare",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Visibility {
    Public,
    Controlled,
    Withheld,
    Derivative,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum InputFormat {
    Json,
    Text,
    Binary,
}

/// An explicitly supplied link from one frozen source to another.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ArtifactRelationship {
    relation: String,
    target_id: String,
}

impl Visibility {
    fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Controlled => "controlled",
            Self::Withheld => "withheld",
            Self::Derivative => "derivative",
        }
    }
}

impl InputFormat {
    #[implements("FR-239-AC-9")]
    fn as_str(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Text => "text",
            Self::Binary => "binary",
        }
    }
}

/// One explicit source file selected by a report request.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FrozenInput {
    id: String,
    role: String,
    path: PathBuf,
    sha256: String,
    format: InputFormat,
    visibility: Visibility,
    withheld_reason: Option<String>,
    source_revision: Option<String>,
    run_identity: Option<String>,
    subject_id: Option<String>,
    activity_kind: Option<String>,
    platform: Option<String>,
    relationships: Vec<ArtifactRelationship>,
}

/// Strict request format shared by the command parser and report generator.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AssuranceReportRequest {
    protocol: String,
    schema_version: u32,
    operation: Operation,
    input_root: PathBuf,
    output_directory: PathBuf,
    evidence_set_id: String,
    scope: String,
    subjects: Vec<SubjectIdentity>,
    expected_population: Option<ExpectedPopulation>,
    inputs: Vec<FrozenInput>,
    prior_manifest: Option<FrozenInput>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExpectedPopulation {
    declaration_id: String,
    items: Vec<ExpectedPopulationItem>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ExpectedPopulationKind {
    TestActivity,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ExpectedPopulationItem {
    item_id: String,
    kind: ExpectedPopulationKind,
    subject_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct FrozenSource {
    id: String,
    role: String,
    path: String,
    sha256: String,
    byte_length: u64,
    format: InputFormat,
    visibility: Visibility,
    withheld_reason: Option<String>,
    source_revision: Option<String>,
    run_identity: Option<String>,
    subject_id: Option<String>,
    activity_kind: Option<String>,
    platform: Option<String>,
    relationships: Vec<ArtifactRelationship>,
    content: Option<Value>,
    text: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AssuranceReportModel {
    protocol: String,
    schema_version: u32,
    evidence_set_id: String,
    scope: String,
    population_completeness: PopulationCompleteness,
    #[serde(skip_serializing_if = "Option::is_none")]
    matrix: Option<matrix::MatrixOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assurance_argument: Option<quoin_compliance::AuthoredArgumentView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    anomalies: Option<Vec<crate::release_snapshot::SnapshotAnomaly>>,
    test_activities: Vec<TestActivityView>,
    subjects: Vec<SubjectIdentity>,
    sources: Vec<FrozenSource>,
    limitations: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TestActivityView {
    source_id: String,
    subject_id: String,
    activity_kind: String,
    platform: String,
    source_revision: Option<String>,
    run_identity: String,
    relationships: Vec<ArtifactRelationship>,
    record: quoin_evidence::types::RunRecord,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PopulationCompleteness {
    state: &'static str,
    declaration_id: Option<String>,
    expected_count: Option<usize>,
    satisfied_count: usize,
    expected_item_ids: Vec<String>,
    missing_item_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ReportManifest {
    protocol: String,
    schema_version: u32,
    evidence_set_id: String,
    request_sha256: String,
    model_sha256: String,
    inputs: BTreeMap<String, String>,
    outputs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Comparison {
    protocol: String,
    schema_version: u32,
    evidence_set_id: String,
    prior_manifest_sha256: String,
    changes: Vec<ManifestChange>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestChange {
    category: String,
    state: String,
    path: String,
    prior_sha256: Option<String>,
    current_sha256: Option<String>,
}

/// Generates a deterministic, offline assurance report from explicitly frozen
/// request inputs. It verifies every input digest before staging any output.
///
/// # Errors
///
/// Returns a typed dossier error when the request is malformed, an input is
/// outside the declared root or fails its digest, or output publication fails.
#[implements("FR-239-AC-1")]
#[implements("FR-239-AC-2")]
#[implements("FR-239-AC-3")]
pub fn generate_assurance_report(
    request_path: &Path,
) -> Result<AssuranceReportResult, DossierError> {
    let request_bytes = read_bounded(request_path, MAX_REQUEST_BYTES).map_err(|error| {
        request_error("could not read assurance-report request")
            .with_context("path", request_path.display().to_string())
            .with_context("cause", error.to_string())
    })?;
    if u64::try_from(request_bytes.len()).unwrap_or(u64::MAX) > MAX_REQUEST_BYTES {
        return Err(
            request_error("assurance-report request exceeds the size limit")
                .with_context("maximum_bytes", MAX_REQUEST_BYTES.to_string()),
        );
    }
    let request: AssuranceReportRequest =
        serde_json::from_slice(&request_bytes).map_err(|error| {
            request_error("assurance-report request is not valid protocol JSON")
                .with_context("cause", error.to_string())
        })?;
    validate_request(&request)?;

    let root = canonical_input_root(&request.input_root, request_path)?;
    let mut sources = Vec::new();
    let request_digest = quoin_store::attachment::sha256_hex(&request_bytes);
    let mut input_digests = BTreeMap::new();
    let mut total_bytes = 0_u64;
    for input in &request.inputs {
        let source = load_frozen_input(input, &root, &mut total_bytes)?;
        input_digests.insert(input.id.clone(), input.sha256.clone());
        sources.push(source);
    }
    sources.sort_by(|left, right| left.id.cmp(&right.id));
    let matrix = typed_role_source(&sources, "criterion_matrix")?;
    let assurance_argument = typed_role_source(&sources, "assurance_argument")?;
    let anomalies = typed_role_source(&sources, "anomaly_set")?;
    let test_activities = test_activities(&sources, &request.subjects)?;
    let completeness =
        population_completeness(request.expected_population.as_ref(), &test_activities);

    let model = AssuranceReportModel {
        protocol: "quoin.assurance-report/v1".to_owned(),
        schema_version: 1,
        evidence_set_id: request.evidence_set_id.clone(),
        scope: request.scope.clone(),
        population_completeness: completeness,
        matrix,
        assurance_argument,
        anomalies,
        test_activities,
        subjects: request.subjects.clone(),
        sources,
        limitations: vec![
            "This report renders only the selected frozen inputs.".to_owned(),
            "Report generation does not rerun tools or independently verify source claims.".to_owned(),
            "The report does not make release authorization, customer acceptance, or compliance decisions.".to_owned(),
        ],
    };

    let output_directory = output_path(&request.output_directory, request_path, &root)?;
    let parent = output_directory
        .parent()
        .ok_or_else(|| request_error("output directory must have a parent directory"))?;
    fs::create_dir_all(parent).map_err(|error| {
        output_error("could not create output parent", &output_directory, error)
    })?;
    if fs::symlink_metadata(&output_directory).is_ok() {
        return Err(output_error(
            "output directory already exists",
            &output_directory,
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "refusing to replace existing output",
            ),
        ));
    }

    let staged = Builder::new()
        .prefix(".quoin-assurance-report-")
        .tempdir_in(parent)
        .map_err(|error| {
            output_error("could not stage assurance report", &output_directory, error)
        })?;
    let files = match request.operation {
        Operation::Generate => {
            stage_report(&model, &request_digest, &input_digests, staged.path())?
        }
        Operation::Compare => {
            let prior = request
                .prior_manifest
                .as_ref()
                .ok_or_else(|| request_error("compare operation requires priorManifest"))?;
            let prior_bytes = read_prior_manifest(prior, &root, &mut total_bytes)?;
            stage_comparison(&model, &input_digests, &prior_bytes, prior, staged.path())?
        }
    };
    publish_noreplace(staged.path(), &output_directory).map_err(|error| {
        output_error(
            "could not publish assurance report",
            &output_directory,
            error,
        )
    })?;
    Ok(AssuranceReportResult {
        operation: request.operation.as_str().to_owned(),
        output_directory,
        files,
    })
}

#[implements("FR-239-AC-1")]
fn validate_request(request: &AssuranceReportRequest) -> Result<(), DossierError> {
    if request.protocol != REQUEST_PROTOCOL || request.schema_version != 1 {
        return Err(request_error(
            "unsupported assurance-report request protocol or version",
        ));
    }
    for (name, value) in [
        ("evidenceSetId", request.evidence_set_id.as_str()),
        ("scope", request.scope.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(
                request_error("required assurance-report request field is empty")
                    .with_context("field", name),
            );
        }
    }
    let mut ids = BTreeSet::new();
    for input in &request.inputs {
        if input.id.trim().is_empty() || input.role.trim().is_empty() || input.role.len() > 128 {
            return Err(request_error("input id and bounded role are required")
                .with_context("input_id", &input.id));
        }
        if !ids.insert(input.id.as_str()) {
            return Err(request_error("input identities must be unique")
                .with_context("input_id", &input.id));
        }
        validate_digest(&input.sha256, &input.id)?;
        if input
            .relationships
            .iter()
            .any(|edge| edge.relation.trim().is_empty() || edge.target_id.trim().is_empty())
        {
            return Err(
                request_error("relationship kind and target identity are required")
                    .with_context("input_id", &input.id),
            );
        }
        if input.visibility == Visibility::Withheld
            && input.withheld_reason.as_deref().is_none_or(str::is_empty)
        {
            return Err(request_error("withheld input requires a reason")
                .with_context("input_id", &input.id));
        }
    }
    let mut subject_ids = BTreeSet::new();
    for subject in &request.subjects {
        if subject.subject_id.trim().is_empty()
            || subject.name.trim().is_empty()
            || subject.version.trim().is_empty()
            || subject.artifact_name.trim().is_empty()
            || !subject_ids.insert(subject.subject_id.as_str())
        {
            return Err(
                request_error("software subject identity is empty or duplicated")
                    .with_context("subject_id", &subject.subject_id),
            );
        }
        validate_digest(&subject.sha256, &subject.subject_id)?;
    }
    if let Some(prior) = &request.prior_manifest {
        if prior.role != "prior_manifest" {
            return Err(request_error("priorManifest role must be prior_manifest"));
        }
        validate_digest(&prior.sha256, &prior.id)?;
    }
    validate_expected_population(request, &ids)?;
    match (request.operation, request.prior_manifest.is_some()) {
        (Operation::Generate, true) => Err(request_error(
            "generate operation does not accept priorManifest",
        )),
        (Operation::Compare, false) => {
            Err(request_error("compare operation requires priorManifest"))
        }
        _ => Ok(()),
    }
}

#[implements("FR-239-AC-15")]
fn validate_expected_population(
    request: &AssuranceReportRequest,
    input_ids: &BTreeSet<&str>,
) -> Result<(), DossierError> {
    let Some(population) = &request.expected_population else {
        return Ok(());
    };
    if population.declaration_id.trim().is_empty() {
        return Err(request_error(
            "expected-population declaration identity is required",
        ));
    }
    let mut item_ids = BTreeSet::new();
    if population
        .items
        .iter()
        .any(|item| item.item_id.trim().is_empty() || !item_ids.insert(item.item_id.as_str()))
    {
        return Err(request_error(
            "expected-population item identities must be non-empty and unique",
        ));
    }
    if population
        .items
        .iter()
        .any(|item| input_ids.contains(item.item_id.as_str()))
    {
        return Err(request_error(
            "expected-population item identities must not collide with input identities",
        ));
    }
    let subject_ids: BTreeSet<&str> = request
        .subjects
        .iter()
        .map(|subject| subject.subject_id.as_str())
        .collect();
    if population.items.iter().any(|item| {
        item.subject_id.trim().is_empty() || !subject_ids.contains(item.subject_id.as_str())
    }) {
        return Err(request_error(
            "expected-population items must name a declared software subject",
        ));
    }
    Ok(())
}

#[implements("FR-239-AC-15")]
fn population_completeness(
    declaration: Option<&ExpectedPopulation>,
    activities: &[TestActivityView],
) -> PopulationCompleteness {
    let Some(declaration) = declaration else {
        return PopulationCompleteness {
            state: "not_assessed",
            declaration_id: None,
            expected_count: None,
            satisfied_count: 0,
            expected_item_ids: Vec::new(),
            missing_item_ids: Vec::new(),
        };
    };
    if declaration.items.is_empty() {
        return PopulationCompleteness {
            state: "empty",
            declaration_id: Some(declaration.declaration_id.clone()),
            expected_count: Some(0),
            satisfied_count: 0,
            expected_item_ids: Vec::new(),
            missing_item_ids: Vec::new(),
        };
    }
    let missing_item_ids: Vec<String> = declaration
        .items
        .iter()
        .filter(|item| {
            item.kind != ExpectedPopulationKind::TestActivity
                || !activities.iter().any(|activity| {
                    activity.subject_id == item.subject_id
                        && activity.relationships.iter().any(|edge| {
                            edge.relation == "satisfies_expected" && edge.target_id == item.item_id
                        })
                })
        })
        .map(|item| item.item_id.clone())
        .collect();
    let satisfied_count = declaration.items.len() - missing_item_ids.len();
    PopulationCompleteness {
        state: if missing_item_ids.is_empty() {
            "complete"
        } else {
            "incomplete"
        },
        declaration_id: Some(declaration.declaration_id.clone()),
        expected_count: Some(declaration.items.len()),
        satisfied_count,
        expected_item_ids: declaration
            .items
            .iter()
            .map(|item| item.item_id.clone())
            .collect(),
        missing_item_ids,
    }
}

#[implements("FR-239-AC-17")]
fn typed_role_source<T: DeserializeOwned>(
    sources: &[FrozenSource],
    role: &str,
) -> Result<Option<T>, DossierError> {
    let mut selected = sources.iter().filter(|source| source.role == role);
    let Some(source) = selected.next() else {
        return Ok(None);
    };
    if selected.next().is_some() {
        return Err(
            request_error("typed report roles must have one selected source")
                .with_context("role", role),
        );
    }
    let Some(content) = &source.content else {
        return Err(DossierError::new(
            DossierErrorCode::AssuranceReportInputInvalid,
            "typed JSON report source has no readable content",
        )
        .with_context("input_id", &source.id)
        .with_context("role", role));
    };
    serde_json::from_value(content.clone())
        .map(Some)
        .map_err(|error| {
            DossierError::new(
                DossierErrorCode::AssuranceReportInputInvalid,
                "typed report source does not match its library-owned record",
            )
            .with_context("input_id", &source.id)
            .with_context("role", role)
            .with_context("cause", error.to_string())
        })
}

#[implements("FR-239-AC-18")]
fn test_activities(
    sources: &[FrozenSource],
    subjects: &[SubjectIdentity],
) -> Result<Vec<TestActivityView>, DossierError> {
    let subject_ids: BTreeSet<&str> = subjects
        .iter()
        .map(|subject| subject.subject_id.as_str())
        .collect();
    sources
        .iter()
        .filter(|source| source.role == "test_activity")
        .map(|source| {
            let content = source.content.clone().ok_or_else(|| {
                DossierError::new(
                    DossierErrorCode::AssuranceReportInputInvalid,
                    "test activity content is withheld or unavailable",
                )
                .with_context("input_id", &source.id)
            })?;
            let record: quoin_evidence::types::RunRecord = serde_json::from_value(content)
                .map_err(|error| {
                    DossierError::new(
                        DossierErrorCode::AssuranceReportInputInvalid,
                        "test activity does not match the library-owned run record",
                    )
                    .with_context("input_id", &source.id)
                    .with_context("cause", error.to_string())
                })?;
            if record.evidence_kind.as_deref() != Some("test") {
                return Err(
                    request_error("test activity must declare evidenceKind=test")
                        .with_context("input_id", &source.id),
                );
            }
            let subject_id =
                required_activity_field(source, "subjectId", source.subject_id.as_deref())?;
            if !subject_ids.contains(subject_id) {
                return Err(
                    request_error("test activity subject is not declared in the report")
                        .with_context("input_id", &source.id)
                        .with_context("subject_id", subject_id),
                );
            }
            let activity_kind =
                required_activity_field(source, "activityKind", source.activity_kind.as_deref())?;
            if !["source_library", "installed_command", "packaged_executable"]
                .contains(&activity_kind)
            {
                return Err(request_error("test activity kind is unsupported")
                    .with_context("input_id", &source.id)
                    .with_context("activity_kind", activity_kind));
            }
            Ok(TestActivityView {
                source_id: source.id.clone(),
                subject_id: subject_id.to_owned(),
                activity_kind: activity_kind.to_owned(),
                platform: required_activity_field(source, "platform", source.platform.as_deref())?
                    .to_owned(),
                source_revision: source.source_revision.clone(),
                run_identity: required_activity_field(
                    source,
                    "runIdentity",
                    source.run_identity.as_deref(),
                )?
                .to_owned(),
                relationships: source.relationships.clone(),
                record,
            })
        })
        .collect()
}

fn required_activity_field<'a>(
    source: &FrozenSource,
    field: &str,
    value: Option<&'a str>,
) -> Result<&'a str, DossierError> {
    value
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            request_error("test activity is missing required report metadata")
                .with_context("input_id", &source.id)
                .with_context("field", field)
        })
}

#[implements("FR-239-AC-1")]
fn validate_digest(digest: &str, identity: &str) -> Result<(), DossierError> {
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(
            request_error("digest must be 64 lowercase hexadecimal characters")
                .with_context("identity", identity),
        );
    }
    Ok(())
}

#[implements("FR-239-AC-1")]
fn canonical_input_root(root: &Path, request_path: &Path) -> Result<PathBuf, DossierError> {
    let base = request_path.parent().unwrap_or_else(|| Path::new("."));
    let requested = if root.is_absolute() {
        root.to_owned()
    } else {
        base.join(root)
    };
    requested.canonicalize().map_err(|error| {
        request_error("input root does not exist or cannot be resolved")
            .with_context("path", requested.display().to_string())
            .with_context("cause", error.to_string())
    })
}

#[implements("FR-239-AC-1")]
fn output_path(output: &Path, request_path: &Path, root: &Path) -> Result<PathBuf, DossierError> {
    let base = request_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()
        .map_err(|error| {
            request_error("request directory does not exist or cannot be resolved")
                .with_context("cause", error.to_string())
        })?;
    let joined = if output.is_absolute() {
        output.to_owned()
    } else {
        base.join(output)
    };
    let name = joined
        .file_name()
        .ok_or_else(|| request_error("output directory has no final path component"))?;
    let parent = joined
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let resolved_parent = parent.canonicalize().map_err(|error| {
        request_error("output parent does not exist or cannot be resolved")
            .with_context("path", parent.display().to_string())
            .with_context("cause", error.to_string())
    })?;
    let resolved = resolved_parent.join(name);
    if resolved.starts_with(root) {
        return Err(
            request_error("output directory must be outside the frozen input root")
                .with_context("path", resolved.display().to_string()),
        );
    }
    Ok(resolved)
}

#[cfg(unix)]
#[implements("FR-239-AC-20")]
fn publish_noreplace(staged: &Path, destination: &Path) -> std::io::Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| std::io::Error::other("destination has no parent"))?;
    let staged_name = staged
        .file_name()
        .ok_or_else(|| std::io::Error::other("staged directory has no name"))?;
    let destination_name = destination
        .file_name()
        .ok_or_else(|| std::io::Error::other("destination has no name"))?;
    let parent_fd = fs::File::open(parent)?;
    rustix::fs::renameat_with(
        &parent_fd,
        staged_name,
        &parent_fd,
        destination_name,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(std::io::Error::from)
}

#[cfg(not(unix))]
#[implements("FR-239-AC-20")]
fn publish_noreplace(staged: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(staged, destination)
}

#[implements("FR-239-AC-3")]
#[implements("FR-239-AC-9")]
fn load_frozen_input(
    input: &FrozenInput,
    root: &Path,
    total_bytes: &mut u64,
) -> Result<FrozenSource, DossierError> {
    let path = resolve_input_path(&input.path, root, &input.id)?;
    let metadata = fs::metadata(&path)
        .map_err(|error| input_error("could not inspect frozen input", input, error.to_string()))?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT_BYTES {
        return Err(input_error(
            "frozen input is not a regular file or exceeds the size limit",
            input,
            metadata.len().to_string(),
        ));
    }
    let next_total = total_bytes.checked_add(metadata.len()).ok_or_else(|| {
        input_error(
            "frozen input total exceeds the size limit",
            input,
            "byte count overflow",
        )
    })?;
    if next_total > MAX_TOTAL_INPUT_BYTES {
        return Err(input_error(
            "frozen input total exceeds the size limit",
            input,
            next_total.to_string(),
        ));
    }
    let bytes = read_bounded(&path, MAX_INPUT_BYTES)
        .map_err(|error| input_error("could not read frozen input", input, error.to_string()))?;
    *total_bytes = next_total;
    let observed = quoin_store::attachment::sha256_hex(&bytes);
    if observed != input.sha256 {
        return Err(
            input_error("frozen input digest mismatch", input, observed.clone())
                .with_context("expected_sha256", &input.sha256)
                .with_context("observed_sha256", observed),
        );
    }
    let (content, text) = if input.visibility == Visibility::Withheld {
        (None, None)
    } else {
        match input.format {
            InputFormat::Json => (
                Some(serde_json::from_slice(&bytes).map_err(|error| {
                    input_error("frozen input is not valid JSON", input, error.to_string())
                })?),
                None,
            ),
            InputFormat::Text => (
                None,
                Some(String::from_utf8(bytes).map_err(|error| {
                    input_error("frozen text input is not UTF-8", input, error.to_string())
                })?),
            ),
            InputFormat::Binary => (None, None),
        }
    };
    let path = path.strip_prefix(root).map_err(|_| {
        input_error(
            "frozen input resolved outside input root",
            input,
            path.display().to_string(),
        )
    })?;
    Ok(FrozenSource {
        id: input.id.clone(),
        role: input.role.clone(),
        path: path.to_string_lossy().into_owned(),
        sha256: observed,
        byte_length: metadata.len(),
        format: input.format,
        visibility: input.visibility,
        withheld_reason: input.withheld_reason.clone(),
        source_revision: input.source_revision.clone(),
        run_identity: input.run_identity.clone(),
        subject_id: input.subject_id.clone(),
        activity_kind: input.activity_kind.clone(),
        platform: input.platform.clone(),
        relationships: input.relationships.clone(),
        content,
        text,
    })
}

#[implements("FR-239-AC-1")]
fn resolve_input_path(path: &Path, root: &Path, identity: &str) -> Result<PathBuf, DossierError> {
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(request_error("input path contains parent traversal")
            .with_context("input_id", identity)
            .with_context("path", path.display().to_string()));
    }
    let requested = if path.is_absolute() {
        path.to_owned()
    } else {
        root.join(path)
    };
    let resolved = requested.canonicalize().map_err(|error| {
        DossierError::new(
            DossierErrorCode::AssuranceReportInputInvalid,
            "frozen input does not exist",
        )
        .with_context("input_id", identity)
        .with_context("path", requested.display().to_string())
        .with_context("cause", error.to_string())
    })?;
    if !resolved.starts_with(root) {
        return Err(request_error("frozen input resolves outside input root")
            .with_context("input_id", identity)
            .with_context("path", path.display().to_string()));
    }
    Ok(resolved)
}

fn read_prior_manifest(
    input: &FrozenInput,
    root: &Path,
    total_bytes: &mut u64,
) -> Result<Vec<u8>, DossierError> {
    let path = resolve_input_path(&input.path, root, &input.id)?;
    let metadata = fs::metadata(&path).map_err(|error| {
        input_error("could not inspect prior manifest", input, error.to_string())
    })?;
    if !metadata.is_file() || metadata.len() > MAX_INPUT_BYTES {
        return Err(input_error(
            "prior manifest is not a regular file or exceeds the size limit",
            input,
            metadata.len().to_string(),
        ));
    }
    *total_bytes = total_bytes.checked_add(metadata.len()).ok_or_else(|| {
        input_error(
            "frozen input total exceeds the size limit",
            input,
            "byte count overflow",
        )
    })?;
    if *total_bytes > MAX_TOTAL_INPUT_BYTES {
        return Err(input_error(
            "frozen input total exceeds the size limit",
            input,
            total_bytes.to_string(),
        ));
    }
    let bytes = read_bounded(&path, MAX_INPUT_BYTES)
        .map_err(|error| input_error("could not read prior manifest", input, error.to_string()))?;
    let observed = quoin_store::attachment::sha256_hex(&bytes);
    if observed != input.sha256 {
        return Err(input_error(
            "prior manifest digest mismatch",
            input,
            observed,
        ));
    }
    Ok(bytes)
}

#[implements("FR-239-AC-2")]
fn stage_report(
    model: &AssuranceReportModel,
    request_digest: &str,
    input_digests: &BTreeMap<String, String>,
    directory: &Path,
) -> Result<BTreeMap<String, String>, DossierError> {
    let model_bytes = serde_json::to_vec_pretty(model).map_err(|error| {
        output_error(
            "could not serialize assurance report model",
            directory,
            error,
        )
    })?;
    let model_digest = quoin_store::attachment::sha256_hex(&model_bytes);
    let mut outputs = BTreeMap::new();
    let content = [
        ("index.html", render_html(model)),
        (
            "assurance-report.json",
            String::from_utf8_lossy(&model_bytes).into_owned(),
        ),
        ("assurance-report.md", render_markdown(model)),
        ("workflow-summary.md", render_workflow_summary(model)),
    ];
    for (name, bytes) in content {
        write_output(directory, name, bytes.as_bytes())?;
        outputs.insert(
            name.to_owned(),
            quoin_store::attachment::sha256_hex(bytes.as_bytes()),
        );
    }
    let manifest = ReportManifest {
        protocol: MANIFEST_PROTOCOL.to_owned(),
        schema_version: 1,
        evidence_set_id: model.evidence_set_id.clone(),
        request_sha256: request_digest.to_owned(),
        model_sha256: model_digest,
        inputs: input_digests.clone(),
        outputs: outputs.clone(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|error| {
        output_error(
            "could not serialize assurance report manifest",
            directory,
            error,
        )
    })?;
    write_output(directory, "manifest.json", &manifest_bytes)?;
    outputs.insert(
        "manifest.json".to_owned(),
        quoin_store::attachment::sha256_hex(&manifest_bytes),
    );
    Ok(outputs)
}

#[implements("FR-239-AC-13")]
fn stage_comparison(
    model: &AssuranceReportModel,
    current_inputs: &BTreeMap<String, String>,
    prior_bytes: &[u8],
    prior_ref: &FrozenInput,
    directory: &Path,
) -> Result<BTreeMap<String, String>, DossierError> {
    let prior: ReportManifest = serde_json::from_slice(prior_bytes).map_err(|error| {
        input_error("prior manifest is malformed", prior_ref, error.to_string())
    })?;
    if prior.protocol != MANIFEST_PROTOCOL || prior.schema_version != 1 {
        return Err(input_error(
            "prior manifest protocol or version is unsupported",
            prior_ref,
            "unsupported protocol",
        ));
    }
    if prior.outputs.get("assurance-report.json") != Some(&prior.model_sha256) {
        return Err(input_error(
            "prior manifest model digest does not match its JSON output digest",
            prior_ref,
            "assurance-report.json digest mismatch",
        ));
    }
    let mut changes = Vec::new();
    compare_map("input", &prior.inputs, current_inputs, &mut changes);
    let current_model = serde_json::to_vec_pretty(model).map_err(|error| {
        output_error(
            "could not serialize assurance report model",
            directory,
            error,
        )
    })?;
    if prior.evidence_set_id != model.evidence_set_id {
        changes.push(ManifestChange {
            category: "identity".to_owned(),
            state: "changed".to_owned(),
            path: "evidenceSetId".to_owned(),
            prior_sha256: Some(prior.evidence_set_id),
            current_sha256: Some(model.evidence_set_id.clone()),
        });
    }
    let current_outputs = BTreeMap::from([
        (
            "assurance-report.json".to_owned(),
            quoin_store::attachment::sha256_hex(&current_model),
        ),
        (
            "index.html".to_owned(),
            quoin_store::attachment::sha256_hex(render_html(model).as_bytes()),
        ),
        (
            "assurance-report.md".to_owned(),
            quoin_store::attachment::sha256_hex(render_markdown(model).as_bytes()),
        ),
        (
            "workflow-summary.md".to_owned(),
            quoin_store::attachment::sha256_hex(render_workflow_summary(model).as_bytes()),
        ),
    ]);
    compare_map("output", &prior.outputs, &current_outputs, &mut changes);
    changes.sort_by(|left, right| {
        left.category
            .cmp(&right.category)
            .then_with(|| left.path.cmp(&right.path))
    });
    let comparison = Comparison {
        protocol: "quoin.assurance-report-comparison/v1".to_owned(),
        schema_version: 1,
        evidence_set_id: model.evidence_set_id.clone(),
        prior_manifest_sha256: quoin_store::attachment::sha256_hex(prior_bytes),
        changes,
    };
    let json_bytes = serde_json::to_vec_pretty(&comparison).map_err(|error| {
        output_error(
            "could not serialize assurance report comparison",
            directory,
            error,
        )
    })?;
    let markdown = render_comparison(&comparison);
    write_output(directory, "comparison.json", &json_bytes)?;
    write_output(directory, "comparison.md", markdown.as_bytes())?;
    Ok(BTreeMap::from([
        (
            "comparison.json".to_owned(),
            quoin_store::attachment::sha256_hex(&json_bytes),
        ),
        (
            "comparison.md".to_owned(),
            quoin_store::attachment::sha256_hex(markdown.as_bytes()),
        ),
    ]))
}

#[implements("FR-239-AC-13")]
fn compare_map(
    category: &str,
    prior: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
    changes: &mut Vec<ManifestChange>,
) {
    for key in prior.keys().chain(current.keys()).collect::<BTreeSet<_>>() {
        let old = prior.get(key);
        let new = current.get(key);
        let state = match (old, new) {
            (Some(old), Some(new)) if old == new => "unchanged",
            (Some(_), Some(_)) => "changed",
            (Some(_), None) => "removed",
            (None, Some(_)) => "added",
            (None, None) => continue,
        };
        changes.push(ManifestChange {
            category: category.to_owned(),
            state: state.to_owned(),
            path: key.clone(),
            prior_sha256: old.cloned(),
            current_sha256: new.cloned(),
        });
    }
}

#[implements("FR-239-AC-6")]
#[implements("FR-239-AC-7")]
#[implements("FR-239-AC-9")]
#[implements("FR-239-AC-10")]
#[implements("FR-239-AC-11")]
#[implements("FR-239-AC-15")]
fn render_html(model: &AssuranceReportModel) -> String {
    let source_positions: BTreeMap<&str, usize> = model
        .sources
        .iter()
        .enumerate()
        .map(|(index, source)| (source.id.as_str(), index))
        .collect();
    let expected_positions: BTreeMap<&str, usize> = model
        .population_completeness
        .expected_item_ids
        .iter()
        .enumerate()
        .map(|(index, item_id)| (item_id.as_str(), index))
        .collect();
    let mut html = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>Assurance report</title><style>",
    );
    html.push_str("body{font:16px/1.5 system-ui,sans-serif;max-width:90rem;margin:auto;padding:1rem;color:#17212b}header,section{border-bottom:1px solid #ccd4dc;padding:1rem 0}nav{display:flex;gap:.75rem;flex-wrap:wrap}input,button,summary{font:inherit}input{min-width:20rem;padding:.5rem}article{border:1px solid #ccd4dc;border-radius:.35rem;margin:1rem 0;padding:.75rem}pre{white-space:pre-wrap;overflow-wrap:anywhere;background:#f4f6f8;padding:1rem}a{color:#0645ad}:focus-visible{outline:3px solid #ad3f00;outline-offset:2px}.badge{font-weight:700}.withheld{background:#f8f2e8}@media print{nav,#filters,button{display:none}body{max-width:none}article{break-inside:avoid}}");
    html.push_str(
        "</style></head><body><header><h1>Assurance report</h1><p><strong>Evidence set:</strong> ",
    );
    html.push_str(&escape_html(&model.evidence_set_id));
    html.push_str("</p><p><strong>Scope:</strong> ");
    html.push_str(&escape_html(&model.scope));
    html.push_str("</p><p>This report renders frozen supplied inputs. It does not rerun tools or make release, acceptance, or compliance decisions.</p></header><section><h2>Software subjects</h2><ul>");
    for subject in &model.subjects {
        let _ = write!(
            html,
            "<li>{}: {} {} — {} ({})</li>",
            escape_html(&subject.subject_id),
            escape_html(&subject.name),
            escape_html(&subject.version),
            escape_html(&subject.artifact_name),
            escape_html(&subject.sha256)
        );
    }
    html.push_str("</ul></section><section id=\"filters\"><h2>Evidence inventory</h2><label for=\"search\">Search evidence</label> <input id=\"search\" type=\"search\" aria-controls=\"evidence\"><button type=\"button\" id=\"reset\">Clear search</button><nav aria-label=\"Evidence navigation\">");
    for (index, source) in model.sources.iter().enumerate() {
        let _ = write!(
            html,
            "<a href=\"#source-{index}\">{}</a>",
            escape_html(&source.role)
        );
    }
    let _ = write!(
        html,
        "</nav><p>{} frozen sources supplied. Each source retains its stated role and disposition.</p></section>",
        model.sources.len()
    );
    render_html_population(&mut html, &model.population_completeness);
    render_html_domain_summaries(&mut html, model);
    render_html_activities(&mut html, &model.test_activities);
    html.push_str("<main id=\"evidence\">");
    for (index, source) in model.sources.iter().enumerate() {
        render_html_source(
            &mut html,
            source,
            index,
            &source_positions,
            &expected_positions,
        );
    }
    html.push_str("</main><section><h2>Limitations</h2><ul>");
    for limitation in &model.limitations {
        let _ = write!(html, "<li>{}</li>", escape_html(limitation));
    }
    html.push_str("</ul></section><script>const q=document.querySelector('#search');const items=[...document.querySelectorAll('#evidence article')];q.addEventListener('input',()=>{const s=q.value.toLocaleLowerCase();for(const item of items){item.hidden=!item.textContent.toLocaleLowerCase().includes(s)}});document.querySelector('#reset').addEventListener('click',()=>{q.value='';q.dispatchEvent(new Event('input'));q.focus()});</script></body></html>");
    html
}

#[implements("FR-239-AC-5")]
#[implements("FR-239-AC-7")]
#[implements("FR-239-AC-9")]
#[implements("FR-239-AC-10")]
fn render_html_source(
    html: &mut String,
    source: &FrozenSource,
    index: usize,
    source_positions: &BTreeMap<&str, usize>,
    expected_positions: &BTreeMap<&str, usize>,
) {
    let _ = write!(
        html,
        "<article id=\"source-{index}\" class=\"{}\"><h2>{}: {}</h2><p><span class=\"badge\">{}</span> · {} · SHA-256 <code>{}</code> · {} bytes</p><p>Source path: <code>{}</code></p>",
        if source.visibility == Visibility::Withheld {
            "withheld"
        } else {
            ""
        },
        escape_html(&source.id),
        escape_html(&source.role),
        source.visibility.as_str(),
        source.format.as_str(),
        escape_html(&source.sha256),
        source.byte_length,
        escape_html(&source.path)
    );
    if let Some(revision) = source.source_revision.as_deref() {
        let _ = write!(
            html,
            "<p>Source revision: <code>{}</code></p>",
            escape_html(revision)
        );
    }
    if let Some(identity) = source.run_identity.as_deref() {
        let _ = write!(
            html,
            "<p>Run identity: <code>{}</code></p>",
            escape_html(identity)
        );
    }
    if let Some(reason) = source.withheld_reason.as_deref() {
        let _ = write!(html, "<p>Withheld reason: {}</p>", escape_html(reason));
    }
    render_html_relationships(
        html,
        &source.relationships,
        source_positions,
        expected_positions,
    );
    render_html_content(html, source);
    html.push_str("</article>");
}

#[implements("FR-239-AC-15")]
fn render_html_population(html: &mut String, completeness: &PopulationCompleteness) {
    let _ = write!(
        html,
        "<section aria-labelledby=\"population-heading\"><h2 id=\"population-heading\">Evidence population</h2><p>Completeness: <strong>{}</strong>",
        completeness.state
    );
    if let Some(declaration) = &completeness.declaration_id {
        let _ = write!(
            html,
            " · declaration <code>{}</code> · satisfied {}/{}",
            escape_html(declaration),
            completeness.satisfied_count,
            completeness.expected_count.unwrap_or_default()
        );
    } else {
        html.push_str(" · no expected-population declaration supplied");
    }
    html.push_str("</p>");
    if !completeness.expected_item_ids.is_empty() {
        html.push_str("<h3>Expected items</h3><ul>");
        for (index, item_id) in completeness.expected_item_ids.iter().enumerate() {
            let state = if completeness.missing_item_ids.contains(item_id) {
                "missing"
            } else {
                "supplied"
            };
            let _ = write!(
                html,
                "<li id=\"expected-{index}\"><code>{}</code> — {state}</li>",
                escape_html(item_id)
            );
        }
        html.push_str("</ul>");
    }
    if !completeness.missing_item_ids.is_empty() {
        html.push_str("<h3>Missing expected items</h3><ul>");
        for item_id in &completeness.missing_item_ids {
            let _ = write!(html, "<li><code>{}</code></li>", escape_html(item_id));
        }
        html.push_str("</ul>");
    }
    html.push_str("</section>");
}

#[implements("FR-239-AC-17")]
#[implements("FR-239-AC-21")]
#[implements("FR-239-AC-22")]
#[implements("FR-239-AC-19")]
#[allow(
    clippy::too_many_lines,
    reason = "keeps the typed matrix and argument summaries together"
)]
fn render_html_domain_summaries(html: &mut String, model: &AssuranceReportModel) {
    if let Some(matrix) = &model.matrix {
        html.push_str("<section><h2>Criterion matrix</h2><ul>");
        for requirement in &matrix.requirements {
            for criterion in &requirement.criteria {
                let _ = write!(
                    html,
                    "<li><code>{}</code>: matrix status <strong>{}</strong>; evidence status <strong>{}</strong>; {} binding(s); {} finding(s)",
                    escape_html(&criterion.id),
                    escape_html(&criterion.static_status),
                    criterion.evidence_status.as_str(),
                    criterion.evidence_detail.bindings.len(),
                    criterion.evidence_detail.findings.len()
                );
                for binding in &criterion.evidence_detail.bindings {
                    let _ = write!(
                        html,
                        "<ul><li>Recorded binding: suite {}",
                        escape_html(&binding.suite)
                    );
                    if let Some(run) = &binding.run {
                        let _ = write!(
                            html,
                            " · run file {} · recorded {} · tool {} · pass {} · fail {} · error {} · skip {}",
                            escape_html(&run.file),
                            escape_html(&run.timestamp),
                            escape_html(&run.tool),
                            run.outcomes.pass,
                            run.outcomes.fail,
                            run.outcomes.error,
                            run.outcomes.skip
                        );
                        if let Some(revision) = &run.source_revision {
                            let _ = write!(html, " · source revision {}", escape_html(revision));
                        }
                    } else {
                        html.push_str(" · no retained run identity supplied");
                    }
                    html.push_str("</li></ul>");
                }
                for finding in &criterion.evidence_detail.findings {
                    let _ = write!(
                        html,
                        "<p>Finding {}: {}{}</p>",
                        escape_html(&finding.kind),
                        escape_html(&finding.summary),
                        finding
                            .path
                            .as_ref()
                            .map(|path| format!(
                                " · {}{}",
                                escape_html(path),
                                finding
                                    .line
                                    .map(|line| format!(":{line}"))
                                    .unwrap_or_default()
                            ))
                            .unwrap_or_default()
                    );
                }
                for unevaluated in &criterion.evidence_detail.unevaluated {
                    let _ = write!(html, "<p>Not evaluated: {}</p>", escape_html(unevaluated));
                }
                html.push_str("</li>");
            }
        }
        html.push_str("</ul></section>");
    }
    if let Some(argument) = &model.assurance_argument {
        let top_status = match argument.top_claim.status {
            quoin_compliance::authored::ViewStatus::Supported => "supported",
            quoin_compliance::authored::ViewStatus::Open => "open",
        };
        let _ = write!(
            html,
            "<section><h2>Assurance argument</h2><h3>{}: {}</h3><p>Subject: {} · source view status: {}</p>",
            escape_html(&argument.top_claim.id),
            escape_html(&argument.top_claim.statement),
            escape_html(&argument.top_claim.subject),
            top_status
        );
        if !argument.top_claim.reasons.is_empty() {
            html.push_str("<h3>Open reasons</h3><ul>");
            for reason in &argument.top_claim.reasons {
                let _ = write!(html, "<li>{}</li>", escape_html(reason));
            }
            html.push_str("</ul>");
        }
        render_html_argument_details(html, argument);
        html.push_str("</section>");
    }
    html.push_str("<section><h2>Anomaly inventory</h2>");
    match &model.anomalies {
        None => html.push_str("<p>Not provided.</p>"),
        Some(anomalies) if anomalies.is_empty() => {
            html.push_str("<p>None known in the selected empty anomaly set.</p>");
        }
        Some(anomalies) => {
            html.push_str("<ul>");
            for anomaly in anomalies {
                let _ = write!(
                    html,
                    "<li><code>{}</code> · {} · severity {} · safety impact {}{}</li>",
                    escape_html(&anomaly.id),
                    escape_html(&anomaly.status),
                    escape_html(anomaly.severity.as_deref().unwrap_or("not stated")),
                    escape_html(&anomaly.safety_impact),
                    if anomaly.unassessed {
                        " (unassessed)"
                    } else {
                        ""
                    }
                );
            }
            html.push_str("</ul>");
        }
    }
    html.push_str("</section>");
}

#[implements("FR-239-AC-22")]
#[allow(
    clippy::too_many_lines,
    reason = "keeps typed argument evidence and assurance context in one readable section"
)]
fn render_html_argument_details(
    html: &mut String,
    argument: &quoin_compliance::AuthoredArgumentView,
) {
    html.push_str("<h3>Assumptions, decisions, and participants</h3><ul>");
    for assumption in &argument.assumptions {
        let _ = write!(
            html,
            "<li>Assumption {}: {} · declared {} · view {} · owner {} · review by {}{}</li>",
            escape_html(&assumption.id),
            escape_html(&assumption.statement),
            assumption_status(assumption.declared_status),
            view_status(assumption.status),
            escape_html(&assumption.owner),
            escape_html(&assumption.review_by),
            assumption
                .reason
                .as_ref()
                .map(|reason| format!(" · {}", escape_html(reason)))
                .unwrap_or_default()
        );
    }
    for participant in &argument.participants {
        let _ = write!(
            html,
            "<li>Participant {}: {} · authority {} · independence {}</li>",
            escape_html(&participant.id),
            escape_html(&participant.role),
            escape_html(&participant.authority),
            escape_html(&participant.independence)
        );
    }
    for reasoning in &argument.reasoning {
        for criterion in &reasoning.criteria {
            if let Some(decision) = &criterion.decision {
                let _ = write!(
                    html,
                    "<li>Decision on {}: {} by {} · authority {} · decided {} · expires {} · evidence {}{}</li>",
                    escape_html(&criterion.criterion),
                    decision_state(decision.state),
                    escape_html(&decision.decided_by),
                    escape_html(&decision.authority),
                    escape_html(&decision.decided_at),
                    escape_html(&decision.expires_at),
                    decision
                        .evidence_refs
                        .iter()
                        .map(|reference| escape_html(reference))
                        .collect::<Vec<_>>()
                        .join(", "),
                    decision
                        .rationale
                        .as_ref()
                        .map(|reason| format!(" · {}", escape_html(reason)))
                        .unwrap_or_default()
                );
            }
        }
    }
    html.push_str("</ul>");
    if !argument.challenges.is_empty() {
        html.push_str("<h3>Challenges</h3><ul>");
        for challenge in &argument.challenges {
            let _ = write!(
                html,
                "<li>{} targets {}: {} · declared {} · view {} · owner {}{}{}</li>",
                escape_html(&challenge.id),
                escape_html(&challenge.target),
                escape_html(&challenge.statement),
                authored_challenge_status(challenge.declared_status),
                challenge_status(challenge.status),
                escape_html(&challenge.owner),
                challenge
                    .resolution_ref
                    .as_ref()
                    .map(|reference| format!(" · resolution {}", escape_html(reference)))
                    .unwrap_or_default(),
                challenge
                    .reason
                    .as_ref()
                    .map(|reason| format!(" · {}", escape_html(reason)))
                    .unwrap_or_default()
            );
        }
        html.push_str("</ul>");
    }
    for reference in &argument.top_claim.evidence_refs {
        let _ = write!(
            html,
            "<p>Claim evidence reference: <code>{}</code></p>",
            escape_html(&reference.reference)
        );
    }
    for relationship in &argument.relationships {
        let _ = write!(
            html,
            "<p>Argument relationship {} → {}</p>",
            relationship_type(relationship.kind),
            escape_html(&relationship.target)
        );
    }
    for unused in &argument.unused_decisions {
        let _ = write!(
            html,
            "<p>Unmatched decision: reasoning {} · criterion {}</p>",
            escape_html(&unused.reasoning_id),
            escape_html(&unused.criterion)
        );
    }
    if let Some(discharge) = &argument.discharge {
        render_html_discharge(html, argument, discharge);
    }
}

#[implements("FR-239-AC-22")]
fn render_html_discharge(
    html: &mut String,
    argument: &quoin_compliance::AuthoredArgumentView,
    discharge: &quoin_compliance::DischargeReport,
) {
    html.push_str("<h3>Clause attestations</h3><ul>");
    for clause in discharge
        .binding
        .direct
        .iter()
        .chain(&discharge.binding.dispositions)
        .chain(&discharge.binding.open)
        .chain(&discharge.unresolved)
        .chain(&discharge.not_binding)
    {
        let Some(fact) = &clause.fact else { continue };
        match fact {
            quoin_compliance::DischargeFact::Direct(fact) => {
                let attestation = &fact.attestation;
                let _ = write!(
                    html,
                    "<li>Claim {} for subject {} · clause {} · state {} · evidence {} · attested by {} under {} · attested {} · expires {}{}</li>",
                    escape_html(&argument.top_claim.id),
                    escape_html(&argument.top_claim.subject),
                    escape_html(&fact.clause_id),
                    clause.state.as_str(),
                    fact.evidence_refs
                        .iter()
                        .map(|reference| escape_html(reference))
                        .collect::<Vec<_>>()
                        .join(", "),
                    escape_html(&attestation.attested_by),
                    escape_html(&attestation.authority),
                    escape_html(&attestation.attested_at),
                    escape_html(&attestation.expires_at),
                    fact.approval_ref
                        .as_ref()
                        .map(|reference| format!(" · approval {}", escape_html(reference)))
                        .unwrap_or_default()
                );
            }
            quoin_compliance::DischargeFact::Disposition(fact) => {
                let attestation = &fact.attestation;
                let _ = write!(
                    html,
                    "<li>Claim {} for subject {} · clause {} · state {} · decision {} · owner {} · rationale {} · attested by {} under {} · attested {} · expires {} · approval {}</li>",
                    escape_html(&argument.top_claim.id),
                    escape_html(&argument.top_claim.subject),
                    escape_html(&fact.clause_id),
                    clause.state.as_str(),
                    fact.decision.as_str(),
                    escape_html(&fact.owner),
                    escape_html(&fact.rationale),
                    escape_html(&attestation.attested_by),
                    escape_html(&attestation.authority),
                    escape_html(&attestation.attested_at),
                    escape_html(&attestation.expires_at),
                    escape_html(&fact.approval_ref)
                );
            }
        }
    }
    for unused in &discharge.unused_facts {
        let _ = write!(
            html,
            "<li>Unused attestation fact for clause {}: {} · {}</li>",
            escape_html(&unused.clause_id),
            unused.kind.as_str(),
            unused.reason.as_str()
        );
    }
    html.push_str("</ul>");
}

fn view_status(status: quoin_compliance::authored::ViewStatus) -> &'static str {
    match status {
        quoin_compliance::authored::ViewStatus::Supported => "supported",
        quoin_compliance::authored::ViewStatus::Open => "open",
    }
}

fn assumption_status(status: quoin_compliance::argument::AssumptionStatus) -> &'static str {
    match status {
        quoin_compliance::argument::AssumptionStatus::Open => "open",
        quoin_compliance::argument::AssumptionStatus::Confirmed => "confirmed",
        quoin_compliance::argument::AssumptionStatus::Invalid => "invalid",
    }
}

fn authored_challenge_status(status: quoin_compliance::argument::ChallengeStatus) -> &'static str {
    match status {
        quoin_compliance::argument::ChallengeStatus::Open => "open",
        quoin_compliance::argument::ChallengeStatus::Resolved => "resolved",
        quoin_compliance::argument::ChallengeStatus::Accepted => "accepted",
    }
}

fn relationship_type(kind: quoin_compliance::argument::RelationshipType) -> &'static str {
    match kind {
        quoin_compliance::argument::RelationshipType::Supports => "supports",
        quoin_compliance::argument::RelationshipType::References => "references",
    }
}

fn decision_state(state: quoin_compliance::authored::DecisionState) -> &'static str {
    match state {
        quoin_compliance::authored::DecisionState::Satisfied => "satisfied",
        quoin_compliance::authored::DecisionState::Open => "open",
    }
}

fn challenge_status(status: quoin_compliance::authored::ChallengeViewStatus) -> &'static str {
    match status {
        quoin_compliance::authored::ChallengeViewStatus::Resolved => "resolved",
        quoin_compliance::authored::ChallengeViewStatus::Open => "open",
    }
}

#[implements("FR-239-AC-22")]
#[allow(
    clippy::too_many_lines,
    reason = "keeps typed argument evidence and assurance context in one readable section"
)]
fn render_markdown_argument_details(
    out: &mut String,
    argument: &quoin_compliance::AuthoredArgumentView,
) {
    for assumption in &argument.assumptions {
        let _ = writeln!(
            out,
            "- Assumption `{}`: {} · declared {} · view {} · owner `{}` · review by {}{}",
            md_code(&assumption.id),
            md_cell(&assumption.statement),
            assumption_status(assumption.declared_status),
            view_status(assumption.status),
            md_code(&assumption.owner),
            md_cell(&assumption.review_by),
            assumption
                .reason
                .as_ref()
                .map(|reason| format!(" · {}", md_cell(reason)))
                .unwrap_or_default()
        );
    }
    for participant in &argument.participants {
        let _ = writeln!(
            out,
            "- Participant `{}`: {} · authority {} · independence {}",
            md_code(&participant.id),
            md_cell(&participant.role),
            md_cell(&participant.authority),
            md_cell(&participant.independence)
        );
    }
    for challenge in &argument.challenges {
        let _ = writeln!(
            out,
            "- Challenge `{}` targets `{}`: {} · declared {} · view {} · owner `{}`{}{}",
            md_code(&challenge.id),
            md_code(&challenge.target),
            md_cell(&challenge.statement),
            authored_challenge_status(challenge.declared_status),
            challenge_status(challenge.status),
            md_code(&challenge.owner),
            challenge
                .resolution_ref
                .as_ref()
                .map(|reference| format!(" · resolution `{}`", md_code(reference)))
                .unwrap_or_default(),
            challenge
                .reason
                .as_ref()
                .map(|reason| format!(" · {}", md_cell(reason)))
                .unwrap_or_default()
        );
    }
    for reference in &argument.top_claim.evidence_refs {
        let _ = writeln!(
            out,
            "- Claim evidence reference: `{}` · state {}{}",
            md_code(&reference.reference),
            reference
                .state
                .map_or("unresolved".to_owned(), |state| format!("{state:?}")
                    .to_lowercase()),
            reference
                .reason
                .as_ref()
                .map(|reason| format!(" · {}", md_cell(reason)))
                .unwrap_or_default()
        );
    }
    for relationship in &argument.relationships {
        let _ = writeln!(
            out,
            "- Argument relationship {} → `{}`",
            relationship_type(relationship.kind),
            md_code(&relationship.target)
        );
    }
    for unused in &argument.unused_decisions {
        let _ = writeln!(
            out,
            "- Unmatched decision: reasoning `{}` · criterion {}",
            md_code(&unused.reasoning_id),
            md_cell(&unused.criterion)
        );
    }
    if let Some(discharge) = &argument.discharge {
        for clause in discharge
            .binding
            .direct
            .iter()
            .chain(&discharge.binding.dispositions)
            .chain(&discharge.binding.open)
            .chain(&discharge.unresolved)
            .chain(&discharge.not_binding)
        {
            let Some(fact) = &clause.fact else { continue };
            match fact {
                quoin_compliance::DischargeFact::Direct(fact) => {
                    let attestation = &fact.attestation;
                    let _ = writeln!(
                        out,
                        "- Attestation for claim `{}` and subject `{}` · clause `{}` · state {} · evidence {} · attested by `{}` under {} · attested {} · expires {}{}",
                        md_code(&argument.top_claim.id),
                        md_code(&argument.top_claim.subject),
                        md_code(&fact.clause_id),
                        clause.state.as_str(),
                        fact.evidence_refs
                            .iter()
                            .map(|reference| format!("`{}`", md_code(reference)))
                            .collect::<Vec<_>>()
                            .join(", "),
                        md_code(&attestation.attested_by),
                        md_cell(&attestation.authority),
                        md_cell(&attestation.attested_at),
                        md_cell(&attestation.expires_at),
                        fact.approval_ref
                            .as_ref()
                            .map(|reference| format!(" · approval `{}`", md_code(reference)))
                            .unwrap_or_default()
                    );
                }
                quoin_compliance::DischargeFact::Disposition(fact) => {
                    let attestation = &fact.attestation;
                    let _ = writeln!(
                        out,
                        "- Attestation for claim `{}` and subject `{}` · clause `{}` · state {} · decision {} · owner `{}` · rationale {} · attested by `{}` under {} · attested {} · expires {} · approval `{}`",
                        md_code(&argument.top_claim.id),
                        md_code(&argument.top_claim.subject),
                        md_code(&fact.clause_id),
                        clause.state.as_str(),
                        fact.decision.as_str(),
                        md_code(&fact.owner),
                        md_cell(&fact.rationale),
                        md_code(&attestation.attested_by),
                        md_cell(&attestation.authority),
                        md_cell(&attestation.attested_at),
                        md_cell(&attestation.expires_at),
                        md_code(&fact.approval_ref)
                    );
                }
            }
        }
    }
}

#[implements("FR-239-AC-18")]
fn render_html_activities(html: &mut String, activities: &[TestActivityView]) {
    if activities.is_empty() {
        return;
    }
    html.push_str("<section><h2>Test activities</h2><ul>");
    for activity in activities {
        let _ = write!(
            html,
            "<li id=\"activity-{}\"><strong>{}</strong> · {} · subject {} · platform {} · suite {} · run {} · recorded {}",
            escape_html(&activity.source_id),
            escape_html(&activity.activity_kind),
            escape_html(&activity.record.tool),
            escape_html(&activity.subject_id),
            escape_html(&activity.platform),
            escape_html(activity.record.suite.as_str()),
            escape_html(&activity.run_identity),
            escape_html(&activity.record.timestamp)
        );
        if let Some(revision) = &activity.source_revision {
            let _ = write!(html, " · source revision {}", escape_html(revision));
        }
        for edge in &activity.relationships {
            let _ = write!(
                html,
                " · relationship {} → {}",
                escape_html(&edge.relation),
                escape_html(&edge.target_id)
            );
        }
        html.push_str("<ul>");
        for entry in &activity.record.entries {
            let _ = write!(
                html,
                "<li><code>{}</code>: {}</li>",
                escape_html(entry.symbol.as_str()),
                entry.outcome.as_str()
            );
        }
        html.push_str("</ul></li>");
    }
    html.push_str("</ul></section>");
}

#[implements("FR-239-AC-5")]
#[implements("FR-239-AC-7")]
fn render_html_relationships(
    html: &mut String,
    relationships: &[ArtifactRelationship],
    source_positions: &BTreeMap<&str, usize>,
    expected_positions: &BTreeMap<&str, usize>,
) {
    if relationships.is_empty() {
        return;
    }
    html.push_str("<h3>Supplied relationships</h3><ul>");
    for edge in relationships {
        let _ = write!(html, "<li>{}: ", escape_html(&edge.relation));
        if edge.relation == "satisfies_expected"
            && let Some(target) = expected_positions.get(edge.target_id.as_str())
        {
            let _ = write!(
                html,
                "<a href=\"#expected-{target}\">expected item {}</a>",
                escape_html(&edge.target_id)
            );
        } else if edge.relation != "satisfies_expected"
            && let Some(target) = source_positions.get(edge.target_id.as_str())
        {
            let _ = write!(
                html,
                "<a href=\"#source-{target}\">{}</a>",
                escape_html(&edge.target_id)
            );
        } else {
            let _ = write!(
                html,
                "unresolved target <code>{}</code>",
                escape_html(&edge.target_id)
            );
        }
        html.push_str("</li>");
    }
    html.push_str("</ul>");
}

#[implements("FR-239-AC-9")]
#[implements("FR-239-AC-10")]
fn render_html_content(html: &mut String, source: &FrozenSource) {
    if let Some(content) = &source.content {
        if let Ok(pretty) = json_excerpt(content) {
            let _ = write!(
                html,
                "<details><summary>Frozen source content</summary><pre>{}</pre>{}</details>",
                escape_html(&pretty.text),
                if pretty.truncated {
                    "<p>Excerpt truncated; complete content is retained in assurance-report.json and the source artifact.</p>"
                } else {
                    ""
                }
            );
        } else {
            html.push_str("<p>Frozen JSON source could not be rendered.</p>");
        }
    } else if let Some(text) = &source.text {
        let excerpt = text_excerpt(text);
        let _ = write!(
            html,
            "<details><summary>Frozen source text</summary><pre>{}</pre>{}</details>",
            escape_html(&excerpt.text),
            if excerpt.truncated {
                "<p>Excerpt truncated; complete content is retained in the source artifact.</p>"
            } else {
                ""
            }
        );
    } else if source.visibility == Visibility::Withheld {
        html.push_str(
            "<p>Source content withheld; only its frozen identity and disposition are shown.</p>",
        );
    } else {
        html.push_str("<p>Binary content is referenced by exact path and digest and is not embedded in this report.</p>");
    }
}

#[implements("FR-239-AC-2")]
#[implements("FR-239-AC-4")]
#[implements("FR-239-AC-5")]
#[implements("FR-239-AC-6")]
#[implements("FR-239-AC-7")]
#[implements("FR-239-AC-8")]
#[implements("FR-239-AC-9")]
#[implements("FR-239-AC-10")]
#[implements("FR-239-AC-15")]
fn render_markdown(model: &AssuranceReportModel) -> String {
    let mut out = format!(
        "# Assurance report\n\n**Evidence set:** {}  \n**Scope:** {}  \n**Evidence population completeness:** {}\n\n",
        md_cell(&model.evidence_set_id),
        md_cell(&model.scope),
        model.population_completeness.state
    );
    render_markdown_population(&mut out, &model.population_completeness);
    out.push_str("This report renders only the selected frozen inputs. It does not rerun tools or make release, acceptance, or compliance decisions.\n\n## Software subjects\n\n");
    render_markdown_subjects(&mut out, &model.subjects);
    render_markdown_domain_summaries(&mut out, model);
    render_markdown_activities(&mut out, &model.test_activities);
    render_markdown_sources(&mut out, &model.sources, &model.population_completeness);
    out.push_str("## Limitations\n\n");
    for item in &model.limitations {
        let _ = writeln!(out, "- {}", md_cell(item));
    }
    out
}

#[implements("FR-239-AC-15")]
fn render_markdown_population(out: &mut String, completeness: &PopulationCompleteness) {
    if let Some(declaration) = &completeness.declaration_id {
        let _ = writeln!(
            out,
            "**Expected population declaration:** `{}`  \n**Satisfied items:** {}/{}\n",
            md_code(declaration),
            completeness.satisfied_count,
            completeness.expected_count.unwrap_or_default()
        );
    } else {
        out.push_str("No expected-population declaration was supplied, so completeness was not assessed.\n\n");
    }
    for (index, item_id) in completeness.expected_item_ids.iter().enumerate() {
        let state = if completeness.missing_item_ids.contains(item_id) {
            "missing"
        } else {
            "supplied"
        };
        let _ = writeln!(
            out,
            "<a id=\"expected-{index}\"></a>- Expected item `{}`: {state}",
            md_code(item_id)
        );
    }
    for item_id in &completeness.missing_item_ids {
        let _ = writeln!(out, "- Missing expected item: `{}`", md_code(item_id));
    }
}

fn render_markdown_subjects(out: &mut String, subjects: &[SubjectIdentity]) {
    for subject in subjects {
        let _ = writeln!(
            out,
            "- **{}:** {} {} — `{}` (SHA-256 `{}`)",
            md_cell(&subject.subject_id),
            md_cell(&subject.name),
            md_cell(&subject.version),
            md_code(&subject.artifact_name),
            md_code(&subject.sha256)
        );
    }
}

fn render_markdown_sources(
    out: &mut String,
    sources: &[FrozenSource],
    completeness: &PopulationCompleteness,
) {
    let source_positions: BTreeMap<&str, usize> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| (source.id.as_str(), index))
        .collect();
    let expected_positions: BTreeMap<&str, usize> = completeness
        .expected_item_ids
        .iter()
        .enumerate()
        .map(|(index, item_id)| (item_id.as_str(), index))
        .collect();
    out.push_str("\n## Evidence inventory\n\n");
    for (index, source) in sources.iter().enumerate() {
        let _ = writeln!(out, "<a id=\"source-{index}\"></a>");
        let _ = writeln!(
            out,
            "### {}: {}\n\n- Format: `{}`\n- Disposition: `{}`\n- SHA-256: `{}`\n- Source path: `{}`\n- Byte length: {}",
            md_cell(&source.id),
            md_cell(&source.role),
            md_code(source.format.as_str()),
            source.visibility.as_str(),
            md_code(&source.sha256),
            md_code(&source.path),
            source.byte_length
        );
        if let Some(reason) = &source.withheld_reason {
            let _ = writeln!(out, "- Withheld reason: {}", md_cell(reason));
        }
        for edge in &source.relationships {
            if edge.relation == "satisfies_expected"
                && let Some(target) = expected_positions.get(edge.target_id.as_str())
            {
                let _ = writeln!(
                    out,
                    "- Relationship `{}`: [expected item {}](#expected-{target})",
                    md_code(&edge.relation),
                    md_code(&edge.target_id)
                );
            } else if edge.relation != "satisfies_expected"
                && let Some(target) = source_positions.get(edge.target_id.as_str())
            {
                let _ = writeln!(
                    out,
                    "- Relationship `{}`: [{}](#source-{target})",
                    md_code(&edge.relation),
                    md_cell(&edge.target_id)
                );
            } else {
                let _ = writeln!(
                    out,
                    "- Relationship `{}`: unresolved target `{}`",
                    md_code(&edge.relation),
                    md_code(&edge.target_id)
                );
            }
        }
        if let Some(content) = &source.content {
            if let Ok(pretty) = json_excerpt(content) {
                out.push_str("\n```json\n");
                out.push_str(&pretty.text.replace("```", "` ` `"));
                out.push_str("\n```\n");
                if pretty.truncated {
                    let _ = writeln!(
                        out,
                        "Excerpt truncated; complete content is retained in `assurance-report.json` and source `{}`.\n",
                        md_code(&source.path)
                    );
                }
            } else {
                out.push_str("\nFrozen JSON source could not be rendered.\n");
            }
        } else if let Some(text) = &source.text {
            let excerpt = text_excerpt(text);
            out.push_str("\n```text\n");
            out.push_str(&excerpt.text.replace("```", "` ` `"));
            out.push_str("\n```\n");
            if excerpt.truncated {
                let _ = writeln!(
                    out,
                    "Text excerpt truncated; full content is retained in source `{}`.\n",
                    md_code(&source.path)
                );
            }
        } else if source.visibility == Visibility::Withheld {
            out.push_str("\nContent withheld.\n");
        } else {
            out.push_str("\nBinary content is referenced by its exact path and digest.\n");
        }
        out.push('\n');
    }
}

#[implements("FR-239-AC-17")]
#[implements("FR-239-AC-21")]
#[implements("FR-239-AC-22")]
#[implements("FR-239-AC-19")]
#[allow(
    clippy::too_many_lines,
    reason = "keeps the typed matrix and argument summaries together"
)]
fn render_markdown_domain_summaries(out: &mut String, model: &AssuranceReportModel) {
    if let Some(matrix) = &model.matrix {
        out.push_str("\n## Criterion matrix\n\n| Criterion | Matrix status | Evidence status | Bindings | Findings |\n|---|---|---|---:|---:|\n");
        for requirement in &matrix.requirements {
            for criterion in &requirement.criteria {
                let _ = writeln!(
                    out,
                    "| `{}` | {} | {} | {} | {} |",
                    md_code(&criterion.id),
                    md_cell(&criterion.static_status),
                    criterion.evidence_status.as_str(),
                    criterion.evidence_detail.bindings.len(),
                    criterion.evidence_detail.findings.len()
                );
                for binding in &criterion.evidence_detail.bindings {
                    let _ = write!(out, "- Recorded binding for `{}`", md_code(&binding.suite));
                    if let Some(run) = &binding.run {
                        let _ = write!(
                            out,
                            ": run file `{}` · recorded {} · tool {} · pass {} · fail {} · error {} · skip {}",
                            md_code(&run.file),
                            md_cell(&run.timestamp),
                            md_cell(&run.tool),
                            run.outcomes.pass,
                            run.outcomes.fail,
                            run.outcomes.error,
                            run.outcomes.skip
                        );
                        if let Some(revision) = &run.source_revision {
                            let _ = write!(out, " · source revision `{}`", md_code(revision));
                        }
                    } else {
                        out.push_str(": no retained run identity supplied");
                    }
                    out.push('\n');
                }
                for finding in &criterion.evidence_detail.findings {
                    let _ = writeln!(
                        out,
                        "- Finding `{}`: {}{}",
                        md_code(&finding.kind),
                        md_cell(&finding.summary),
                        finding
                            .path
                            .as_ref()
                            .map(|path| format!(
                                " · `{}`{}",
                                md_code(path),
                                finding
                                    .line
                                    .map(|line| format!(":{line}"))
                                    .unwrap_or_default()
                            ))
                            .unwrap_or_default()
                    );
                }
                for unevaluated in &criterion.evidence_detail.unevaluated {
                    let _ = writeln!(out, "- Not evaluated: {}", md_cell(unevaluated));
                }
            }
        }
    }
    if let Some(argument) = &model.assurance_argument {
        let status = match argument.top_claim.status {
            quoin_compliance::authored::ViewStatus::Supported => "supported",
            quoin_compliance::authored::ViewStatus::Open => "open",
        };
        let _ = writeln!(
            out,
            "\n## Assurance argument\n\n### {}: {}\n\nSubject: {}  \nSource view status: {}\n",
            md_code(&argument.top_claim.id),
            md_cell(&argument.top_claim.statement),
            md_cell(&argument.top_claim.subject),
            status
        );
        for reason in &argument.top_claim.reasons {
            let _ = writeln!(out, "- Open reason: {}", md_cell(reason));
        }
        for reasoning in &argument.reasoning {
            let _ = writeln!(
                out,
                "- Reasoning `{}` ({}): {}",
                md_code(&reasoning.id),
                match reasoning.status {
                    quoin_compliance::authored::ViewStatus::Supported => "supported",
                    quoin_compliance::authored::ViewStatus::Open => "open",
                },
                md_cell(&reasoning.statement)
            );
            for criterion in &reasoning.criteria {
                let _ = writeln!(
                    out,
                    "  - Criterion: {} ({}){}",
                    md_cell(&criterion.criterion),
                    match criterion.status {
                        quoin_compliance::authored::ViewStatus::Supported => "supported",
                        quoin_compliance::authored::ViewStatus::Open => "open",
                    },
                    criterion
                        .reason
                        .as_ref()
                        .map(|reason| format!(" · {}", md_cell(reason)))
                        .unwrap_or_default()
                );
                if let Some(decision) = &criterion.decision {
                    let _ = writeln!(
                        out,
                        "    - Decision: {} by `{}` under {} · decided {} · expires {} · evidence {}{}",
                        match decision.state {
                            quoin_compliance::authored::DecisionState::Satisfied => "satisfied",
                            quoin_compliance::authored::DecisionState::Open => "open",
                        },
                        md_code(&decision.decided_by),
                        md_cell(&decision.authority),
                        md_cell(&decision.decided_at),
                        md_cell(&decision.expires_at),
                        decision
                            .evidence_refs
                            .iter()
                            .map(|reference| format!("`{}`", md_code(reference)))
                            .collect::<Vec<_>>()
                            .join(", "),
                        decision
                            .rationale
                            .as_ref()
                            .map(|reason| format!(" · {}", md_cell(reason)))
                            .unwrap_or_default()
                    );
                }
            }
        }
        render_markdown_argument_details(out, argument);
    }
    out.push_str("\n## Anomaly inventory\n\n");
    match &model.anomalies {
        None => out.push_str("Not provided.\n"),
        Some(anomalies) if anomalies.is_empty() => {
            out.push_str("None known in the selected empty anomaly set.\n");
        }
        Some(anomalies) => {
            for anomaly in anomalies {
                let _ = writeln!(
                    out,
                    "- `{}`: {} · severity {} · safety impact {}{}",
                    md_code(&anomaly.id),
                    md_cell(&anomaly.status),
                    md_cell(anomaly.severity.as_deref().unwrap_or("not stated")),
                    md_cell(&anomaly.safety_impact),
                    if anomaly.unassessed {
                        " (unassessed)"
                    } else {
                        ""
                    }
                );
            }
        }
    }
}

#[implements("FR-239-AC-18")]
fn render_markdown_activities(out: &mut String, activities: &[TestActivityView]) {
    if activities.is_empty() {
        return;
    }
    out.push_str("\n## Test activities\n\n");
    for activity in activities {
        let _ = writeln!(
            out,
            "### `{}` — {}\n\n- Subject: `{}`\n- Platform: {}\n- Suite: `{}`\n- Run: `{}`\n- Tool: {}\n- Recorded: {}",
            md_code(&activity.source_id),
            md_cell(&activity.activity_kind),
            md_code(&activity.subject_id),
            md_cell(&activity.platform),
            md_code(activity.record.suite.as_str()),
            md_code(&activity.run_identity),
            md_cell(&activity.record.tool),
            md_cell(&activity.record.timestamp)
        );
        if let Some(revision) = &activity.source_revision {
            let _ = writeln!(out, "- Source revision: `{}`", md_code(revision));
        }
        for edge in &activity.relationships {
            let _ = writeln!(
                out,
                "- Relationship: `{}` → `{}`",
                md_code(&edge.relation),
                md_code(&edge.target_id)
            );
        }
        for entry in &activity.record.entries {
            let _ = writeln!(
                out,
                "- `{}`: **{}**",
                md_code(entry.symbol.as_str()),
                entry.outcome.as_str()
            );
        }
        out.push('\n');
    }
}

#[implements("FR-239-AC-2")]
#[implements("FR-239-AC-15")]
fn render_workflow_summary(model: &AssuranceReportModel) -> String {
    format!(
        "# Assurance workflow summary\n\n- Evidence set: `{}`\n- Scope: {}\n- Evidence population completeness: **{}**\n- Software subjects: {}\n- Frozen inputs: {}\n- Withheld inputs: {}\n\nNo suites were run by report generation. The report states only what the selected frozen inputs contain.\n",
        md_code(&model.evidence_set_id),
        md_cell(&model.scope),
        model.population_completeness.state,
        model.subjects.len(),
        model.sources.len(),
        model
            .sources
            .iter()
            .filter(|source| source.visibility == Visibility::Withheld)
            .count()
    )
}

#[implements("FR-239-AC-13")]
fn render_comparison(comparison: &Comparison) -> String {
    let mut out = format!(
        "# Assurance report comparison\n\nEvidence set: `{}`  \nPrior manifest SHA-256: `{}`\n\n",
        md_cell(&comparison.evidence_set_id),
        md_cell(&comparison.prior_manifest_sha256)
    );
    if comparison.changes.is_empty() {
        out.push_str("No report input or model changes were found.\n");
    } else {
        out.push_str("| Category | State | Path | Prior SHA-256 | Current SHA-256 |\n|---|---|---|---|---|\n");
        for change in &comparison.changes {
            let _ = writeln!(
                out,
                "| {} | {} | `{}` | `{}` | `{}` |",
                md_cell(&change.category),
                md_cell(&change.state),
                md_code(&change.path),
                md_code(change.prior_sha256.as_deref().unwrap_or("absent")),
                md_code(change.current_sha256.as_deref().unwrap_or("absent"))
            );
        }
    }
    out
}

struct JsonExcerpt {
    text: String,
    truncated: bool,
}

#[implements("FR-239-AC-10")]
fn json_excerpt(value: &Value) -> Result<JsonExcerpt, serde_json::Error> {
    let text = serde_json::to_string_pretty(value)?;
    if text.len() <= MAX_RENDERED_EXCERPT_BYTES {
        return Ok(JsonExcerpt {
            text,
            truncated: false,
        });
    }
    let mut end = MAX_RENDERED_EXCERPT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok(JsonExcerpt {
        text: text[..end].to_owned(),
        truncated: true,
    })
}

struct TextExcerpt {
    text: String,
    truncated: bool,
}

#[implements("FR-239-AC-10")]
fn text_excerpt(text: &str) -> TextExcerpt {
    if text.len() <= MAX_RENDERED_EXCERPT_BYTES {
        return TextExcerpt {
            text: text.to_owned(),
            truncated: false,
        };
    }
    let mut end = MAX_RENDERED_EXCERPT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    TextExcerpt {
        text: text[..end].to_owned(),
        truncated: true,
    }
}

#[implements("FR-239-AC-1")]
#[implements("FR-239-AC-2")]
fn write_output(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), DossierError> {
    let path = directory.join(name);
    fs::write(&path, bytes)
        .map_err(|error| output_error("could not write assurance report output", &path, error))
}

#[implements("FR-239-AC-10")]
fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[implements("FR-239-AC-10")]
fn md_cell(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\n' | '\r' => escaped.push(' '),
            '\\' | '`' | '*' | '_' | '{' | '}' | '[' | ']' | '(' | ')' | '#' | '+' | '-' | '.'
            | '!' | '|' | '>' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}

fn md_code(value: &str) -> String {
    value.replace('\\', "\\\\").replace('`', "\\`")
}

#[implements("FR-239-AC-10")]
fn read_bounded(path: &Path, maximum: u64) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)?;
    let observed = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if observed > maximum {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds configured size limit",
        ));
    }
    Ok(bytes)
}

fn request_error(message: &str) -> DossierError {
    DossierError::new(DossierErrorCode::AssuranceReportRequestInvalid, message)
}

fn input_error(message: &str, input: &FrozenInput, detail: impl Into<String>) -> DossierError {
    DossierError::new(DossierErrorCode::AssuranceReportInputInvalid, message)
        .with_context("input_id", &input.id)
        .with_context("role", &input.role)
        .with_context("path", input.path.display().to_string())
        .with_context("detail", detail.into())
}

fn output_error(message: &str, path: &Path, error: impl std::fmt::Display) -> DossierError {
    DossierError::new(DossierErrorCode::AssuranceReportOutputFailed, message)
        .with_context("path", path.display().to_string())
        .with_context("cause", error.to_string())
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
    use tempfile::tempdir;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let work = tempdir().unwrap();
        let input_root = work.path().join("frozen");
        fs::create_dir(&input_root).unwrap();
        let source = input_root.join("evidence.json");
        fs::write(&source, br#"{"outcome":"fail","case":"C-1"}"#).unwrap();
        let digest = quoin_store::attachment::sha256_hex(&fs::read(&source).unwrap());
        let output = work.path().join("report");
        let request = serde_json::json!({
            "protocol": REQUEST_PROTOCOL,
            "schemaVersion": 1,
            "operation": "generate",
            "inputRoot": "frozen",
            "outputDirectory": "report",
            "evidenceSetId": "set-1",
            "scope": "pilot",
            "subjects": [{"subjectId":"app","name":"Example","version":"1.0","artifactName":"app.tar","sha256":"a".repeat(64),"sourceRevision":null}],
            "expectedPopulation": null,
            "inputs": [{"id":"run-1","role":"test_run","path":"evidence.json","sha256":digest,"format":"json","visibility":"public","withheldReason":null,"sourceRevision":"rev-1","runIdentity":"run-1","relationships":[]}],
            "priorManifest": null
        });
        let request_path = work.path().join("request.json");
        fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
        assert!(!output.exists());
        (work, request_path)
    }

    #[trace("FR-239-AC-20")]
    #[test]
    fn publication_refuses_to_replace_a_destination_created_after_staging() {
        let work = tempdir().unwrap();
        let staged = work.path().join("staged");
        let destination = work.path().join("report");
        fs::create_dir(&staged).unwrap();
        fs::write(staged.join("report.json"), b"new").unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("owner.txt"), b"preserve").unwrap();
        let error = publish_noreplace(&staged, &destination).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read(destination.join("owner.txt")).unwrap(),
            b"preserve"
        );
        assert!(staged.join("report.json").is_file());
    }

    #[trace("FR-239-AC-15", "FR-239-AC-16")]
    #[allow(
        clippy::too_many_lines,
        reason = "covers the typed population lifecycle and wrong-source case end to end"
    )]
    #[test]
    fn reports_not_assessed_empty_incomplete_and_complete_populations() {
        let (work, request) = fixture();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs.clear();
        decoded.expected_population = Some(ExpectedPopulation {
            declaration_id: "empty-declaration".to_owned(),
            items: Vec::new(),
        });
        decoded.output_directory = PathBuf::from("empty-report");
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let empty: Value = serde_json::from_slice(
            &fs::read(work.path().join("empty-report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(empty["sources"].as_array().unwrap().len(), 0);
        assert_eq!(empty["populationCompleteness"]["state"], "empty");
        assert_eq!(empty["populationCompleteness"]["expectedCount"], 0);

        let run_bytes = br#"{"schemaVersion":1,"suite":"SUITE-001","tool":"cargo test","evidenceKind":"test","timestamp":"2026-12-05T10:00:00Z","entries":[{"symbol":"C-1","outcome":"pass"}]}"#;
        fs::write(work.path().join("frozen/run.json"), run_bytes).unwrap();
        decoded.inputs.push(FrozenInput {
            id: "run".to_owned(),
            role: "test_activity".to_owned(),
            path: PathBuf::from("run.json"),
            sha256: quoin_store::attachment::sha256_hex(run_bytes),
            format: InputFormat::Json,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: Some("run-1".to_owned()),
            subject_id: Some("app".to_owned()),
            activity_kind: Some("source_library".to_owned()),
            platform: Some("Linux x86_64".to_owned()),
            relationships: vec![ArtifactRelationship {
                relation: "satisfies_expected".to_owned(),
                target_id: "suite-a".to_owned(),
            }],
        });
        let arbitrary_bytes = br#"{"result":"pass"}"#;
        fs::write(work.path().join("frozen/arbitrary.json"), arbitrary_bytes).unwrap();
        decoded.inputs.push(FrozenInput {
            id: "arbitrary".to_owned(),
            role: "test_run".to_owned(),
            path: PathBuf::from("arbitrary.json"),
            sha256: quoin_store::attachment::sha256_hex(arbitrary_bytes),
            format: InputFormat::Json,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: vec![ArtifactRelationship {
                relation: "satisfies_expected".to_owned(),
                target_id: "suite-b".to_owned(),
            }],
        });
        decoded.expected_population = Some(ExpectedPopulation {
            declaration_id: "release-inventory".to_owned(),
            items: vec![
                ExpectedPopulationItem {
                    item_id: "suite-a".to_owned(),
                    kind: ExpectedPopulationKind::TestActivity,
                    subject_id: "app".to_owned(),
                },
                ExpectedPopulationItem {
                    item_id: "suite-b".to_owned(),
                    kind: ExpectedPopulationKind::TestActivity,
                    subject_id: "app".to_owned(),
                },
            ],
        });
        decoded.output_directory = PathBuf::from("incomplete-report");
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let incomplete: Value = serde_json::from_slice(
            &fs::read(work.path().join("incomplete-report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(incomplete["populationCompleteness"]["state"], "incomplete");
        assert_eq!(
            incomplete["populationCompleteness"]["missingItemIds"][0],
            "suite-b"
        );
        let incomplete_html =
            fs::read_to_string(work.path().join("incomplete-report/index.html")).unwrap();
        assert!(incomplete_html.contains("suite-b"));

        decoded.inputs[0].relationships.push(ArtifactRelationship {
            relation: "satisfies_expected".to_owned(),
            target_id: "suite-b".to_owned(),
        });
        decoded.output_directory = PathBuf::from("complete-report");
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let complete: Value = serde_json::from_slice(
            &fs::read(work.path().join("complete-report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(complete["populationCompleteness"]["state"], "complete");
        assert_eq!(complete["populationCompleteness"]["satisfiedCount"], 2);
    }

    #[trace("FR-239-AC-15", "FR-239-AC-18")]
    #[test]
    fn refuses_to_classify_untyped_or_undeclared_subject_activity_as_test_evidence() {
        let (work, request) = fixture();
        let bytes = br#"{"schemaVersion":1,"suite":"SUITE-001","tool":"inspector","timestamp":"2026-12-05T10:00:00Z","entries":[{"symbol":"C-1","outcome":"pass"}]}"#;
        fs::write(work.path().join("frozen/evidence.json"), bytes).unwrap();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs[0].sha256 = quoin_store::attachment::sha256_hex(bytes);
        decoded.inputs[0].role = "test_activity".to_owned();
        decoded.inputs[0].subject_id = Some("app".to_owned());
        decoded.inputs[0].activity_kind = Some("source_library".to_owned());
        decoded.inputs[0].platform = Some("Linux x86_64".to_owned());
        decoded.inputs[0].run_identity = Some("run-1".to_owned());
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        assert!(generate_assurance_report(&request).is_err());

        let bytes = br#"{"schemaVersion":1,"suite":"SUITE-001","tool":"runner","evidenceKind":"test","timestamp":"2026-12-05T10:00:00Z","entries":[{"symbol":"C-1","outcome":"pass"}]}"#;
        fs::write(work.path().join("frozen/evidence.json"), bytes).unwrap();
        decoded.inputs[0].sha256 = quoin_store::attachment::sha256_hex(bytes);
        decoded.inputs[0].subject_id = Some("other-app".to_owned());
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        assert!(generate_assurance_report(&request).is_err());
    }

    #[trace("FR-239-AC-17", "FR-239-AC-21", "FR-239-AC-22")]
    #[allow(
        clippy::too_many_lines,
        reason = "checks the typed matrix and argument summary output end to end"
    )]
    #[test]
    fn renders_library_owned_matrix_and_assurance_argument_views() {
        let (work, request) = fixture();
        let matrix = serde_json::json!({
            "requirements": [{
                "id": "FR-900",
                "criteria": [{
                    "id": "FR-900-AC-1",
                    "method": "Test",
                    "static_status": "tagged",
                    "binders": [],
                    "unbacked_claims": [],
                    "evidence_status": "no run evidence",
                    "evidence_detail": {"findings": [], "bindings": [{"suite":"SUITE-900","run":{"file":"runs/run-900.json","timestamp":"2026-12-05T10:00:00Z","tool":"cargo test","source_revision":"rev-900","outcomes":{"pass":2,"fail":1,"error":0,"skip":1}}}], "unevaluated": []}
                }]
            }]
        });
        let argument_request = quoin_compliance::BuildAuthoredArgumentRequest {
            argument: serde_json::json!({
                "id":"AA-900",
                "title":"Pilot release argument",
                "type":"AssuranceArgument",
                "status":"active",
                "owner":"release-owner",
                "profile":"ix://example.invalid/quoin/AP-1",
                "top_claim":{"id":"CLAIM-900","statement":"The supplied pilot evidence supports this bounded claim.","subject":"quoin 0.40.1","status":"open","evidence_refs":["evidence://app/release-record"]},
                "reasoning":[{"id":"ARG-900","statement":"The typed evidence is bounded to this subject.","supports":"CLAIM-900","sufficiency_criteria":["The retained evidence identifies the exact subject."]}],
                "assumptions":[{"id":"ASM-900","statement":"The synthetic environment represents the target.","owner":"release-owner","status":"confirmed","review_by":"2026-12-31T00:00:00Z"}],
                "participants":[{"id":"reviewer","role":"reviewer","authority":"may review the bounded claim","independence":"did not produce the evidence"}],
                "challenges":[{"id":"CH-900","target":"CLAIM-900","statement":"The recovery path needs checking.","owner":"release-owner","status":"open"}],
                "relationships":[]
            }),
            decisions: vec![serde_json::json!({
                "reasoningId":"ARG-900",
                "criterion":"The retained evidence identifies the exact subject.",
                "state":"satisfied",
                "evidenceRefs":["evidence://app/build-900"],
                "decidedBy":"reviewer",
                "authority":"may review the bounded claim",
                "decidedAt":"2026-12-05T00:00:00Z",
                "expiresAt":"2027-01-01T00:00:00Z"
            })],
            as_of: "2026-12-06T00:00:00Z".to_owned(),
            discharge: Some(
                serde_json::from_value(serde_json::json!({
                    "schemaVersion":"clause-discharge-v1",
                    "clauseSet":{"authority":"example.invalid","id":"pilot-clauses","version":"1.0.0"},
                    "context":{"product":"quoin"},
                    "asOf":"2026-12-05T00:00:00Z",
                    "binding":{"direct":[{
                        "clauseId":"SYN-001","force":"mandatory","state":"direct",
                        "expectedOutputs":["release-record"],
                        "fact":{"kind":"direct","clauseId":"SYN-001","evidenceRefs":["evidence://app/signed-build"],"approvalRef":"approval://pilot/1","attestation":{"attestedBy":"release-reviewer","authority":"may attest to this pilot evidence","attestedAt":"2026-12-05T00:00:00Z","expiresAt":"2027-01-05T00:00:00Z"}}
                    }],"dispositions":[],"open":[]},
                    "unresolved":[],"notBinding":[],"unusedFacts":[]
                }))
                .unwrap(),
            ),
            evidence: Vec::new(),
        };
        let argument = quoin_compliance::build_authored_argument_view(&argument_request).unwrap();
        let records = [
            (
                "matrix",
                "criterion_matrix",
                serde_json::to_value(matrix).unwrap(),
            ),
            (
                "argument",
                "assurance_argument",
                serde_json::to_value(argument).unwrap(),
            ),
        ];
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        for (id, role, content) in records {
            let path = format!("{id}.json");
            let bytes = serde_json::to_vec(&content).unwrap();
            fs::write(work.path().join("frozen").join(&path), &bytes).unwrap();
            decoded.inputs.push(FrozenInput {
                id: id.to_owned(),
                role: role.to_owned(),
                path: PathBuf::from(path),
                sha256: quoin_store::attachment::sha256_hex(&bytes),
                format: InputFormat::Json,
                visibility: Visibility::Public,
                withheld_reason: None,
                source_revision: None,
                run_identity: None,
                subject_id: None,
                activity_kind: None,
                platform: None,
                relationships: Vec::new(),
            });
        }
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let report: Value = serde_json::from_slice(
            &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            report["matrix"]["requirements"][0]["criteria"][0]["evidence_status"],
            "no run evidence"
        );
        assert_eq!(report["assuranceArgument"]["topClaim"]["id"], "CLAIM-900");
        let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(html.contains("Criterion matrix"));
        assert!(html.contains("runs/run-900.json"));
        assert!(html.contains("pass 2 · fail 1 · error 0 · skip 1"));
        let markdown = fs::read_to_string(work.path().join("report/assurance-report.md")).unwrap();
        assert!(markdown.contains("SUITE-900"));
        assert!(markdown.contains("rev-900"));
        assert!(html.contains("no run evidence"));
        assert!(html.contains("The supplied pilot evidence supports this bounded claim."));
        assert!(html.contains("The synthetic environment represents the target."));
        assert!(html.contains("Decision on The retained evidence identifies the exact subject."));
        assert!(html.contains("reviewer"));
        assert!(html.contains("Claim CLAIM-900 for subject quoin 0.40.1 · clause SYN-001"));
        assert!(
            html.contains("attested by release-reviewer under may attest to this pilot evidence")
        );
        assert!(html.contains("evidence://app/signed-build"));
        assert!(html.contains("attested 2026-12-05T00:00:00Z · expires 2027-01-05T00:00:00Z"));
        assert!(html.contains("approval://pilot/1"));
        assert!(html.contains("state direct"));
        assert!(html.contains("CH-900 targets CLAIM-900: The recovery path needs checking."));
        assert!(
            html.contains("Claim evidence reference: <code>evidence://app/release-record</code>")
        );
        assert!(markdown.contains("Assumption `ASM-900`"));
        assert!(markdown.contains("Decision: satisfied by `reviewer`"));
        assert!(markdown.contains("Attestation for claim `CLAIM-900` and subject `quoin 0.40.1`"));
        assert!(markdown.contains("release-reviewer"));
        assert!(markdown.contains("`evidence://app/signed-build`"));
        assert!(
            markdown
                .contains("attested 2026\\-12\\-05T00:00:00Z · expires 2027\\-01\\-05T00:00:00Z")
        );
        assert!(markdown.contains("state direct"));
        assert!(markdown.contains("Challenge `CH-900` targets `CLAIM-900`"));
        assert!(markdown.contains("Claim evidence reference: `evidence://app/release-record`"));
    }

    #[trace("FR-239-AC-19")]
    #[test]
    fn distinguishes_anomaly_inventory_not_provided_from_empty() {
        let (work, request) = fixture();
        generate_assurance_report(&request).unwrap();
        let not_provided_html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(not_provided_html.contains("<p>Not provided.</p>"));

        fs::write(work.path().join("frozen/anomalies.json"), b"[]").unwrap();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        let bytes = b"[]";
        decoded.inputs.push(FrozenInput {
            id: "anomalies".to_owned(),
            role: "anomaly_set".to_owned(),
            path: PathBuf::from("anomalies.json"),
            sha256: quoin_store::attachment::sha256_hex(bytes),
            format: InputFormat::Json,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        decoded.output_directory = PathBuf::from("empty-anomalies");
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let empty_report: Value = serde_json::from_slice(
            &fs::read(work.path().join("empty-anomalies/assurance-report.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(empty_report["anomalies"].as_array().unwrap().len(), 0);
        let empty_html =
            fs::read_to_string(work.path().join("empty-anomalies/index.html")).unwrap();
        assert!(empty_html.contains("None known in the selected empty anomaly set."));
    }

    #[trace("FR-239-AC-18")]
    #[test]
    fn preserves_separate_library_and_packaged_test_attempts() {
        let (work, request) = fixture();
        let attempts = [
            (
                "library-attempt-1",
                "source_library",
                "Linux x86_64",
                "run-fail",
                "2026-12-05T10:00:00Z",
                "fail",
                None,
            ),
            (
                "library-attempt-2",
                "source_library",
                "Linux x86_64",
                "run-retry",
                "2026-12-05T10:02:00Z",
                "pass",
                Some("library-attempt-1"),
            ),
            (
                "package-attempt-2",
                "packaged_executable",
                "macOS arm64",
                "run-pass",
                "2026-12-05T10:05:00Z",
                "pass",
                None,
            ),
        ];
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        for (id, kind, platform, run_identity, timestamp, outcome, retry_of) in attempts {
            let record = serde_json::json!({
                "schemaVersion": 1,
                "suite": "SUITE-001",
                "tool": "cargo test fixture",
                "evidenceKind": "test",
                "timestamp": timestamp,
                "entries": [{"symbol":"C-1","outcome":outcome}]
            });
            let bytes = serde_json::to_vec(&record).unwrap();
            let path = format!("{id}.json");
            fs::write(work.path().join("frozen").join(&path), &bytes).unwrap();
            decoded.inputs.push(FrozenInput {
                id: id.to_owned(),
                role: "test_activity".to_owned(),
                path: PathBuf::from(path),
                sha256: quoin_store::attachment::sha256_hex(&bytes),
                format: InputFormat::Json,
                visibility: Visibility::Public,
                withheld_reason: None,
                source_revision: Some("0123456789abcdef".to_owned()),
                run_identity: Some(run_identity.to_owned()),
                subject_id: Some("app".to_owned()),
                activity_kind: Some(kind.to_owned()),
                platform: Some(platform.to_owned()),
                relationships: retry_of
                    .map(|target_id| {
                        vec![ArtifactRelationship {
                            relation: "retry_of".to_owned(),
                            target_id: target_id.to_owned(),
                        }]
                    })
                    .unwrap_or_default(),
            });
        }
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let report: Value = serde_json::from_slice(
            &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        let activities = report["testActivities"].as_array().unwrap();
        assert_eq!(activities.len(), 3);
        assert_eq!(activities[0]["subjectId"], "app");
        assert_eq!(activities[0]["activityKind"], "source_library");
        assert_eq!(activities[0]["platform"], "Linux x86_64");
        assert_eq!(activities[0]["sourceRevision"], "0123456789abcdef");
        assert_eq!(activities[0]["runIdentity"], "run-fail");
        assert_eq!(activities[0]["record"]["entries"][0]["outcome"], "fail");
        assert_eq!(activities[1]["record"]["entries"][0]["outcome"], "pass");
        assert_eq!(activities[1]["runIdentity"], "run-retry");
        let markdown = fs::read_to_string(work.path().join("report/assurance-report.md")).unwrap();
        assert!(markdown.contains("source\\_library"));
        assert!(markdown.contains("packaged\\_executable"));
        assert!(markdown.contains("Linux x86\\_64"));
        assert!(markdown.contains("macOS arm64"));
        assert!(markdown.contains("`retry_of` → `library-attempt-1`"));
    }

    #[trace(
        "FR-239-AC-2",
        "FR-239-AC-4",
        "FR-239-AC-10",
        "FR-239-AC-15",
        "FR-239-CON-2",
        "FR-239-CON-3"
    )]
    #[test]
    fn generates_deterministic_offline_report_views_from_the_frozen_model() {
        let (work, request) = fixture();
        let first = generate_assurance_report(&request).unwrap();
        assert_eq!(first.files.len(), 5);
        let report = work.path().join("report");
        let html = fs::read_to_string(report.join("index.html")).unwrap();
        let markdown = fs::read_to_string(report.join("assurance-report.md")).unwrap();
        let workflow = fs::read_to_string(report.join("workflow-summary.md")).unwrap();
        let model: Value =
            serde_json::from_slice(&fs::read(report.join("assurance-report.json")).unwrap())
                .unwrap();
        let manifest: Value =
            serde_json::from_slice(&fs::read(report.join("manifest.json")).unwrap()).unwrap();
        assert!(!html.contains("https://"));
        assert!(html.contains("Completeness: <strong>not_assessed</strong>"));
        assert!(markdown.contains("Evidence population completeness:** not_assessed"));
        assert!(workflow.contains("Evidence population completeness: **not_assessed**"));
        assert_eq!(model["populationCompleteness"]["state"], "not_assessed");
        assert_eq!(
            manifest["requestSha256"],
            quoin_store::attachment::sha256_hex(&fs::read(&request).unwrap())
        );
        assert!(manifest["inputs"].get("__request__").is_none());
        assert!(html.contains("<script>const q="));
        assert!(html.contains("outcome&quot;: &quot;fail"));
        assert!(markdown.contains("test\\_run"));
        assert!(fs::read(report.join("manifest.json")).is_ok());
        fs::remove_dir_all(&report).unwrap();
        let second = generate_assurance_report(&request).unwrap();
        assert_eq!(first.files, second.files);
    }

    #[trace("FR-239-AC-1", "FR-239-AC-3", "FR-239-CON-1")]
    #[test]
    fn refuses_digest_mismatch_without_publishing_output() {
        let (work, request) = fixture();
        let observed_digest = quoin_store::attachment::sha256_hex(
            &fs::read(work.path().join("frozen/evidence.json")).unwrap(),
        );
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        let expected_digest = "b".repeat(64);
        decoded.inputs[0].sha256 = expected_digest.clone();
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        let error = generate_assurance_report(&request).unwrap_err();
        assert_eq!(error.code(), DossierErrorCode::AssuranceReportInputInvalid);
        assert_eq!(
            error.context().get("input_id").map(String::as_str),
            Some("run-1")
        );
        assert_eq!(
            error.context().get("role").map(String::as_str),
            Some("test_run")
        );
        assert_eq!(
            error.context().get("expected_sha256").map(String::as_str),
            Some(expected_digest.as_str())
        );
        assert!(error.context().contains_key("observed_sha256"));
        assert_eq!(
            error.context().get("observed_sha256").map(String::as_str),
            Some(observed_digest.as_str())
        );
        assert!(!work.path().join("report").exists());
    }

    #[trace("FR-239-AC-1")]
    #[test]
    fn rejects_symlink_escape_and_unknown_request_fields() {
        let (work, request) = fixture();
        let outside = work.path().join("outside.json");
        fs::write(&outside, b"{}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, work.path().join("frozen/escape.json")).unwrap();
        let mut decoded: Value = serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded["inputs"][0]["path"] = Value::String("escape.json".to_owned());
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        let error = generate_assurance_report(&request).unwrap_err();
        assert_eq!(
            error.code(),
            DossierErrorCode::AssuranceReportRequestInvalid
        );

        decoded["unknown"] = Value::Bool(true);
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        let error = generate_assurance_report(&request).unwrap_err();
        assert_eq!(
            error.code(),
            DossierErrorCode::AssuranceReportRequestInvalid
        );
    }

    #[trace("FR-239-AC-9", "FR-239-AC-10")]
    #[test]
    fn withheld_source_bytes_are_verified_but_not_rendered() {
        let (work, request) = fixture();
        let source = work.path().join("frozen/evidence.json");
        let bytes = fs::read(&source).unwrap();
        let digest = quoin_store::attachment::sha256_hex(&bytes);
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs[0].visibility = Visibility::Withheld;
        decoded.inputs[0].withheld_reason = Some("restricted source record".to_owned());
        decoded.inputs[0].sha256 = digest;
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(html.contains("restricted source record"));
        assert!(!html.contains("\"outcome\": \"fail\""));
    }

    #[trace("FR-239-AC-4", "FR-239-AC-6", "FR-239-AC-8", "FR-239-AC-12")]
    #[test]
    fn preserves_distinct_assurance_records_and_verification_observations() {
        let (work, request) = fixture();
        let records = [
            (
                "legacy-report",
                "validation_report",
                serde_json::json!({"status":"incomplete","cases":2,"criteria":3}),
            ),
            (
                "mixed-run",
                "test_run",
                serde_json::json!({"attempts":[{"case":"C-1","outcome":"fail"},{"case":"C-1","outcome":"pass"}],"inventory_count":2,"case_count":1,"criterion_count":3}),
            ),
            (
                "matrix",
                "matrix_state",
                serde_json::json!({"criterion":"FR-1-AC-1","state":"not_computed"}),
            ),
            (
                "counterclaim",
                "counterclaim",
                serde_json::json!({"claim":"coverage is incomplete"}),
            ),
            (
                "assumption",
                "assumption",
                serde_json::json!({"statement":"runner clock is trusted"}),
            ),
            (
                "statement",
                "unadmitted_statement",
                serde_json::json!({"statement":"release accepted","admitted":false}),
            ),
            (
                "creation-check",
                "creation_time_check",
                serde_json::json!({"actor":"builder","time":"2026-01-01T00:00:00Z","scope":"artifact","result":"pass"}),
            ),
            (
                "consumer-check",
                "consumer_verification",
                serde_json::json!({"actor":"consumer","time":"2026-01-02T00:00:00Z","scope":"installation","result":"fail"}),
            ),
        ];
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        for (id, role, content) in &records {
            let path = format!("{id}.json");
            let bytes = serde_json::to_vec(content).unwrap();
            fs::write(work.path().join("frozen").join(&path), &bytes).unwrap();
            decoded.inputs.push(FrozenInput {
                id: (*id).to_owned(),
                role: (*role).to_owned(),
                path: PathBuf::from(path),
                sha256: quoin_store::attachment::sha256_hex(&bytes),
                format: InputFormat::Json,
                visibility: Visibility::Public,
                withheld_reason: None,
                source_revision: None,
                run_identity: None,
                subject_id: None,
                activity_kind: None,
                platform: None,
                relationships: Vec::new(),
            });
        }
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let report: Value = serde_json::from_slice(
            &fs::read(work.path().join("report/assurance-report.json")).unwrap(),
        )
        .unwrap();
        let sources = report["sources"].as_array().unwrap();
        for (id, role, content) in &records {
            let source = sources.iter().find(|source| source["id"] == *id).unwrap();
            assert_eq!(source["role"], *role);
            assert_eq!(source["content"], *content);
        }
        let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(html.contains("unadmitted_statement"));
        assert!(html.contains("consumer_verification"));
        assert!(html.contains("creation_time_check"));
    }

    #[trace("FR-239-AC-10")]
    #[test]
    fn hostile_and_oversized_source_text_is_escaped_and_excerpted() {
        let (work, request) = fixture();
        let payload = serde_json::json!({
            "a_message": "<script>alert('x')</script>",
            "large": "x".repeat(MAX_RENDERED_EXCERPT_BYTES + 1)
        });
        let bytes = serde_json::to_vec(&payload).unwrap();
        fs::write(work.path().join("frozen/evidence.json"), &bytes).unwrap();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs[0].sha256 = quoin_store::attachment::sha256_hex(&bytes);
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(html.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"));
        assert!(!html.contains("<script>alert('x')</script>"));
        assert!(html.contains("Excerpt truncated"));
        let markdown = fs::read_to_string(work.path().join("report/assurance-report.md")).unwrap();
        assert!(markdown.contains("Excerpt truncated"));
    }

    #[trace("FR-239-AC-5", "FR-239-AC-7", "FR-239-AC-9")]
    #[test]
    fn report_links_only_supplied_exact_targets_and_renders_text_and_binary_references() {
        let (work, request) = fixture();
        let text_bytes = b"<evidence>observed</evidence>";
        fs::write(work.path().join("frozen/source.txt"), text_bytes).unwrap();
        fs::write(work.path().join("frozen/archive.bin"), [0_u8, 1, 2, 255]).unwrap();
        let derivative_bytes = b"derived evidence summary";
        fs::write(work.path().join("frozen/derivative.txt"), derivative_bytes).unwrap();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs[0].relationships = vec![
            ArtifactRelationship {
                relation: "supports".to_owned(),
                target_id: "raw-text".to_owned(),
            },
            ArtifactRelationship {
                relation: "attests-to".to_owned(),
                target_id: "missing-target".to_owned(),
            },
        ];
        decoded.inputs.push(FrozenInput {
            id: "raw-text".to_owned(),
            role: "raw_evidence".to_owned(),
            path: PathBuf::from("source.txt"),
            sha256: quoin_store::attachment::sha256_hex(text_bytes),
            format: InputFormat::Text,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        let binary = [0_u8, 1, 2, 255];
        decoded.inputs.push(FrozenInput {
            id: "archive".to_owned(),
            role: "software_archive".to_owned(),
            path: PathBuf::from("archive.bin"),
            sha256: quoin_store::attachment::sha256_hex(&binary),
            format: InputFormat::Binary,
            visibility: Visibility::Controlled,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        decoded.inputs.push(FrozenInput {
            id: "derivative".to_owned(),
            role: "derived_summary".to_owned(),
            path: PathBuf::from("derivative.txt"),
            sha256: quoin_store::attachment::sha256_hex(derivative_bytes),
            format: InputFormat::Text,
            visibility: Visibility::Derivative,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let html = fs::read_to_string(work.path().join("report/index.html")).unwrap();
        assert!(html.contains("href=\"#source-2\">raw-text</a>"));
        assert!(html.contains("unresolved target <code>missing-target</code>"));
        assert!(html.contains("&lt;evidence&gt;observed&lt;/evidence&gt;"));
        assert!(html.contains("Binary content is referenced by exact path and digest"));
        assert!(html.contains("class=\"badge\">derivative</span> · text"));
        assert!(html.contains("derived evidence summary"));
        let markdown = fs::read_to_string(work.path().join("report/assurance-report.md")).unwrap();
        assert!(markdown.contains("[raw\\-text](#source-2)"));
        assert!(markdown.contains("unresolved target `missing-target`"));
    }

    #[trace("FR-239-AC-13")]
    #[test]
    fn compare_reports_added_removed_and_changed_inputs() {
        let (work, request) = fixture();
        let run_2 = br#"{"result":"pass"}"#;
        fs::write(work.path().join("frozen/run-2.json"), run_2).unwrap();
        let run_2_digest = quoin_store::attachment::sha256_hex(run_2);
        let run_3 = br#"{"result":"error"}"#;
        fs::write(work.path().join("frozen/run-3.json"), run_3).unwrap();
        let run_3_digest = quoin_store::attachment::sha256_hex(run_3);
        let run_1_digest = quoin_store::attachment::sha256_hex(
            &fs::read(work.path().join("frozen/evidence.json")).unwrap(),
        );
        let prior_manifest = serde_json::json!({
            "protocol": MANIFEST_PROTOCOL,
            "schemaVersion": 1,
            "evidenceSetId": "set-1",
            "modelSha256": "c".repeat(64),
        "requestSha256": "a".repeat(64),
        "inputs": {"run-1":run_1_digest, "run-2":"d".repeat(64), "old":"e".repeat(64)},
            "outputs": {"assurance-report.json":"c".repeat(64), "index.html":"f".repeat(64)}
        });
        let manifest_bytes = serde_json::to_vec(&prior_manifest).unwrap();
        fs::write(work.path().join("frozen/prior.json"), &manifest_bytes).unwrap();
        let mut decoded: AssuranceReportRequest =
            serde_json::from_slice(&fs::read(&request).unwrap()).unwrap();
        decoded.inputs.push(FrozenInput {
            id: "run-2".to_owned(),
            role: "test_run".to_owned(),
            path: PathBuf::from("run-2.json"),
            sha256: run_2_digest,
            format: InputFormat::Json,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: Some("run-2".to_owned()),
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        decoded.inputs.push(FrozenInput {
            id: "run-3".to_owned(),
            role: "test_run".to_owned(),
            path: PathBuf::from("run-3.json"),
            sha256: run_3_digest,
            format: InputFormat::Json,
            visibility: Visibility::Public,
            withheld_reason: None,
            source_revision: None,
            run_identity: Some("run-3".to_owned()),
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        decoded.operation = Operation::Compare;
        decoded.output_directory = PathBuf::from("compare");
        decoded.prior_manifest = Some(FrozenInput {
            id: "prior".to_owned(),
            role: "prior_manifest".to_owned(),
            path: PathBuf::from("prior.json"),
            sha256: quoin_store::attachment::sha256_hex(&manifest_bytes),
            format: InputFormat::Json,
            visibility: Visibility::Controlled,
            withheld_reason: None,
            source_revision: None,
            run_identity: None,
            subject_id: None,
            activity_kind: None,
            platform: None,
            relationships: Vec::new(),
        });
        fs::write(&request, serde_json::to_vec(&decoded).unwrap()).unwrap();
        generate_assurance_report(&request).unwrap();
        let comparison = fs::read_to_string(work.path().join("compare/comparison.md")).unwrap();
        assert!(comparison.contains("| input | unchanged | `run-1`"));
        assert!(comparison.contains("| input | changed | `run-2`"));
        assert!(comparison.contains("| input | added | `run-3`"));
        assert!(comparison.contains("| input | removed | `old`"));
        assert!(comparison.contains("| output | changed | `assurance-report.json`"));
        assert!(!comparison.contains("__request__"));
        assert_eq!(
            fs::read(work.path().join("frozen/prior.json")).unwrap(),
            manifest_bytes
        );
    }
}
