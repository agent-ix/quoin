// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Installed trace-matrix profiles (FR-249).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::{DossierError, DossierErrorCode};

const PROFILE_SCHEMA: &str = "trace-matrix-profile-v1";
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// One of the seven trace-matrix roles a profile names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TraceRole {
    /// A stakeholder requirement.
    UserNeed,
    /// A functional or non-functional requirement satisfying a user need.
    DesignInput,
    /// A design element associated with an input.
    DesignOutput,
    /// A test or other verification criterion and its evidence.
    Verification,
    /// A stakeholder validation criterion and its evidence.
    Validation,
    /// A review record connected to an input or output.
    DesignReview,
    /// A release snapshot shown as standalone transfer evidence.
    DesignTransfer,
}

impl TraceRole {
    /// Every role required by this profile contract.
    pub const ALL: [Self; 7] = [
        Self::UserNeed,
        Self::DesignInput,
        Self::DesignOutput,
        Self::Verification,
        Self::Validation,
        Self::DesignReview,
        Self::DesignTransfer,
    ];

    /// The stable role key used in profile data and rendered output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserNeed => "userNeed",
            Self::DesignInput => "designInput",
            Self::DesignOutput => "designOutput",
            Self::Verification => "verification",
            Self::Validation => "validation",
            Self::DesignReview => "designReview",
            Self::DesignTransfer => "designTransfer",
        }
    }
}

/// A profile's source for one named trace role.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TraceRoleProfile {
    /// The label rendered for this role.
    pub label: String,
    /// The source class consumed by the matrix projection.
    pub source: TraceSource,
    /// The Quire document kinds selected by `records` or `matrix_criteria`.
    #[serde(default)]
    pub record_kinds: Vec<String>,
}

/// A source class for a trace-matrix role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceSource {
    /// Quire-resolved documents of the listed record kinds.
    Records,
    /// Design element references carried by the FR-165 matrix output.
    MatrixDesignElements,
    /// Criteria and evidence carried by the FR-115 matrix output.
    MatrixCriteria,
    /// The release snapshot supplied to the dossier run.
    ReleaseSnapshot,
}

/// Direction of a Quire-resolved relationship selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipDirection {
    /// The source document declares an edge to the target document.
    SourceToTarget,
    /// The target document declares an edge to the source document.
    TargetToSource,
}

/// A directed relationship selector between two profile roles.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TraceRelationship {
    /// The role whose records are the edge's source.
    pub from: TraceRole,
    /// The role whose records are the edge's target.
    pub to: TraceRole,
    /// The declared relationship name.
    pub name: String,
    /// Which endpoint's Quire edge carries `name`.
    pub direction: RelationshipDirection,
}

/// A `trace-matrix-profile-v1` module artifact.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TraceMatrixProfile {
    /// Always `trace-matrix-profile-v1`.
    pub schema_version: String,
    /// Equal to the file stem.
    pub name: String,
    /// The seven named roles, each with a source declaration.
    pub roles: BTreeMap<TraceRole, TraceRoleProfile>,
    /// Directed relationship selectors used to join record roles.
    pub relationships: Vec<TraceRelationship>,
}

/// Find and parse one profile under an installed module root.
///
/// # Errors
///
/// Returns [`DossierErrorCode::InvalidTraceMatrixProfile`] for an unsafe name,
/// a missing or duplicate profile, or data that breaks the closed format.
#[implements("FR-249-AC-1")]
pub fn load_trace_matrix_profile(
    name: &str,
    roots: &[PathBuf],
) -> Result<TraceMatrixProfile, DossierError> {
    if !is_plain_name(name) {
        return Err(invalid(format!(
            "trace-matrix profile name {name:?} must be one plain path component"
        )));
    }
    let mut shipped = roots
        .iter()
        .map(|root| root.join("trace-matrices").join(format!("{name}.yaml")))
        .filter(|file| file.is_file());
    let Some(file) = shipped.next() else {
        return Err(invalid(format!(
            "no installed module ships trace-matrices/{name}.yaml (looked in {} module root(s))",
            roots.len()
        )));
    };
    if let Some(second) = shipped.next() {
        return Err(invalid(format!(
            "trace-matrix profile `{name}` is shipped twice: {} and {}",
            file.display(),
            second.display()
        )));
    }
    let text = read_bounded(&file)
        .map_err(|reason| invalid(format!("{}: cannot read: {reason}", file.display())))?;
    parse_trace_matrix_profile(&file, name, &text)
}

/// Parse and validate one profile document.
#[implements("FR-249-AC-1")]
pub fn parse_trace_matrix_profile(
    file: &Path,
    stem: &str,
    text: &str,
) -> Result<TraceMatrixProfile, DossierError> {
    let bad = |reason: String| invalid(format!("{}: {reason}", file.display()));
    let value = quoin_yaml::from_str_without_aliases(text)
        .map_err(|error| bad(format!("not valid YAML: {error}")))?;
    let profile: TraceMatrixProfile = serde_json::from_value(value)
        .map_err(|error| bad(format!("not a trace-matrix profile: {error}")))?;
    if profile.schema_version != PROFILE_SCHEMA {
        return Err(bad(format!("schemaVersion must be `{PROFILE_SCHEMA}`")));
    }
    if profile.name.trim().is_empty() || profile.name != stem {
        return Err(bad(format!(
            "`name` must be non-empty and equal the file stem `{stem}`"
        )));
    }
    let actual: BTreeSet<_> = profile.roles.keys().copied().collect();
    let expected: BTreeSet<_> = TraceRole::ALL.into_iter().collect();
    if actual != expected {
        return Err(bad(
            "`roles` must define each of the seven trace roles exactly once".to_owned(),
        ));
    }
    for (role, role_profile) in &profile.roles {
        if role_profile.label.trim().is_empty() {
            return Err(bad(format!("role `{}` has an empty label", role.as_str())));
        }
        let expected_source = match role {
            TraceRole::UserNeed | TraceRole::DesignInput | TraceRole::DesignReview => {
                TraceSource::Records
            }
            TraceRole::DesignOutput => TraceSource::MatrixDesignElements,
            TraceRole::Verification | TraceRole::Validation => TraceSource::MatrixCriteria,
            TraceRole::DesignTransfer => TraceSource::ReleaseSnapshot,
        };
        if role_profile.source != expected_source {
            return Err(bad(format!(
                "role `{}` must use source `{}`",
                role.as_str(),
                match expected_source {
                    TraceSource::Records => "records",
                    TraceSource::MatrixDesignElements => "matrix_design_elements",
                    TraceSource::MatrixCriteria => "matrix_criteria",
                    TraceSource::ReleaseSnapshot => "release_snapshot",
                }
            )));
        }
        match role_profile.source {
            TraceSource::Records | TraceSource::MatrixCriteria
                if role_profile.record_kinds.is_empty() =>
            {
                let source = match role_profile.source {
                    TraceSource::Records => "records",
                    TraceSource::MatrixCriteria => "matrix_criteria",
                    TraceSource::MatrixDesignElements | TraceSource::ReleaseSnapshot => "",
                };
                return Err(bad(format!(
                    "role `{}` source `{source}` needs at least one record kind",
                    role.as_str()
                )));
            }
            TraceSource::MatrixDesignElements | TraceSource::ReleaseSnapshot
                if !role_profile.record_kinds.is_empty() =>
            {
                return Err(bad(format!(
                    "role `{}` source does not accept `recordKinds`",
                    role.as_str()
                )));
            }
            _ => {}
        }
        if role_profile
            .record_kinds
            .iter()
            .any(|kind| kind.trim().is_empty())
        {
            return Err(bad(format!(
                "role `{}` has an empty record kind",
                role.as_str()
            )));
        }
        let required_kinds: &[&str] = match role {
            TraceRole::UserNeed | TraceRole::Validation => &["StR"],
            TraceRole::DesignInput | TraceRole::Verification => &["FR", "NFR"],
            TraceRole::DesignReview => &["Review"],
            TraceRole::DesignOutput | TraceRole::DesignTransfer => &[],
        };
        let expected_kinds: BTreeSet<_> = required_kinds.iter().copied().collect();
        let actual_kinds: BTreeSet<_> = role_profile
            .record_kinds
            .iter()
            .map(String::as_str)
            .collect();
        if actual_kinds != expected_kinds {
            return Err(bad(format!(
                "role `{}` recordKinds must be exactly {}",
                role.as_str(),
                required_kinds.join(", ")
            )));
        }
        let unique: BTreeSet<_> = role_profile.record_kinds.iter().collect();
        if unique.len() != role_profile.record_kinds.len() {
            return Err(bad(format!(
                "role `{}` has duplicate recordKinds",
                role.as_str()
            )));
        }
    }
    let mut links = BTreeSet::new();
    for relationship in &profile.relationships {
        if relationship.name.trim().is_empty() {
            return Err(bad("relationship names must be non-empty".to_owned()));
        }
        if relationship.from == relationship.to {
            return Err(bad("a relationship must connect distinct roles".to_owned()));
        }
        if !supported_relationship(relationship) {
            return Err(bad(format!(
                "unsupported relationship selector {} --{} ({:?})--> {}",
                relationship.from.as_str(),
                relationship.name,
                relationship.direction,
                relationship.to.as_str()
            )));
        }
        let key = (
            relationship.from,
            relationship.to,
            relationship.name.as_str(),
            relationship.direction,
        );
        if !links.insert(key) {
            return Err(bad("duplicate directed relationship selector".to_owned()));
        }
    }
    Ok(profile)
}

fn supported_relationship(relationship: &TraceRelationship) -> bool {
    matches!(
        (
            relationship.from,
            relationship.to,
            relationship.name.as_str(),
            relationship.direction,
        ),
        (
            TraceRole::DesignInput,
            TraceRole::UserNeed,
            "satisfies",
            RelationshipDirection::SourceToTarget
        ) | (
            TraceRole::DesignInput,
            TraceRole::UserNeed,
            "satisfied_by",
            RelationshipDirection::TargetToSource
        ) | (
            TraceRole::DesignReview,
            TraceRole::DesignInput,
            "reviews",
            RelationshipDirection::SourceToTarget
        ) | (
            TraceRole::DesignReview,
            TraceRole::DesignInput,
            "reviewed_by",
            RelationshipDirection::TargetToSource
        )
    )
}

fn invalid(message: String) -> DossierError {
    DossierError::new(DossierErrorCode::InvalidTraceMatrixProfile, message)
}

fn is_plain_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(only)), None) if only == name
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

    fn valid_text() -> String {
        r#"
schemaVersion: trace-matrix-profile-v1
name: fda-design-controls
roles:
  userNeed: {label: User need, source: records, recordKinds: [StR]}
  designInput: {label: Design input, source: records, recordKinds: [FR, NFR]}
  designOutput: {label: Design output, source: matrix_design_elements}
  verification: {label: Verification, source: matrix_criteria, recordKinds: [FR, NFR]}
  validation: {label: Validation, source: matrix_criteria, recordKinds: [StR]}
  designReview: {label: Design review, source: records, recordKinds: [Review]}
  designTransfer: {label: Design transfer, source: release_snapshot}
relationships:
  - {from: designInput, to: userNeed, name: satisfies, direction: source_to_target}
  - {from: designInput, to: userNeed, name: satisfied_by, direction: target_to_source}
  - {from: designReview, to: designInput, name: reviews, direction: source_to_target}
  - {from: designReview, to: designInput, name: reviewed_by, direction: target_to_source}
"#
        .to_owned()
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_parses_seven_roles_and_directed_relationship_selectors() {
        let profile = parse_trace_matrix_profile(
            Path::new("fda-design-controls.yaml"),
            "fda-design-controls",
            &valid_text(),
        )
        .unwrap();
        assert_eq!(profile.roles.len(), 7);
        assert_eq!(profile.roles[&TraceRole::Validation].label, "Validation");
        assert_eq!(profile.relationships.len(), 4);
        assert_eq!(
            profile.relationships[0].direction,
            RelationshipDirection::SourceToTarget
        );
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_refuses_incomplete_roles_unknown_members_or_wrong_source() {
        let incomplete = valid_text().replace(
            "  designTransfer: {label: Design transfer, source: release_snapshot}\n",
            "",
        );
        let error = parse_trace_matrix_profile(
            Path::new("fda-design-controls.yaml"),
            "fda-design-controls",
            &incomplete,
        )
        .unwrap_err();
        assert_eq!(error.code(), DossierErrorCode::InvalidTraceMatrixProfile);
        assert!(error.message().contains("seven trace roles"));

        let unknown = valid_text().replace(
            "name: fda-design-controls\n",
            "name: fda-design-controls\nextra: true\n",
        );
        let error = parse_trace_matrix_profile(
            Path::new("fda-design-controls.yaml"),
            "fda-design-controls",
            &unknown,
        )
        .unwrap_err();
        assert!(error.message().contains("not a trace-matrix profile"));

        let wrong_source = valid_text().replace(
            "  designOutput: {label: Design output, source: matrix_design_elements}",
            "  designOutput: {label: Design output, source: records, recordKinds: [DesignElement]}",
        );
        let error = parse_trace_matrix_profile(
            Path::new("fda-design-controls.yaml"),
            "fda-design-controls",
            &wrong_source,
        )
        .unwrap_err();
        assert!(
            error
                .message()
                .contains("must use source `matrix_design_elements`")
        );

        let empty_kind = valid_text().replace("recordKinds: [StR]", "recordKinds: ['  ']");
        let error = parse_trace_matrix_profile(
            Path::new("fda-design-controls.yaml"),
            "fda-design-controls",
            &empty_kind,
        )
        .unwrap_err();
        assert!(error.message().contains("empty record kind"));
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_rejects_role_record_kinds_outside_the_contract_and_duplicates() {
        for invalid in [
            valid_text().replace("recordKinds: [FR, NFR]", "recordKinds: [StR]"),
            valid_text().replace("recordKinds: [FR, NFR]", "recordKinds: [FR]"),
            valid_text().replace("recordKinds: [StR]", "recordKinds: [StR, StR]"),
        ] {
            let error = parse_trace_matrix_profile(
                Path::new("fda-design-controls.yaml"),
                "fda-design-controls",
                &invalid,
            )
            .unwrap_err();
            assert!(error.message().contains("recordKinds"));
        }
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_rejects_invalid_direction_and_duplicate_selectors() {
        let bad_direction = valid_text().replace("source_to_target", "sideways");
        assert!(
            parse_trace_matrix_profile(
                Path::new("fda-design-controls.yaml"),
                "fda-design-controls",
                &bad_direction
            )
            .is_err()
        );
        for invalid in [
            valid_text().replace(
                "from: designReview, to: designInput, name: reviews",
                "from: designReview, to: userNeed, name: reviews",
            ),
            valid_text().replace(
                "name: satisfies, direction: source_to_target",
                "name: mentions, direction: source_to_target",
            ),
        ] {
            assert!(
                parse_trace_matrix_profile(
                    Path::new("fda-design-controls.yaml"),
                    "fda-design-controls",
                    &invalid
                )
                .unwrap_err()
                .message()
                .contains("unsupported relationship selector")
            );
        }
        let duplicate = valid_text().replace(
            "  - {from: designReview, to: designInput, name: reviewed_by, direction: target_to_source}\n",
            "  - {from: designReview, to: designInput, name: reviews, direction: source_to_target}\n",
        );
        assert!(
            parse_trace_matrix_profile(
                Path::new("fda-design-controls.yaml"),
                "fda-design-controls",
                &duplicate
            )
            .unwrap_err()
            .message()
            .contains("duplicate directed relationship selector")
        );
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_loader_rejects_missing_and_duplicate_artifacts() {
        let first = tempfile::tempdir().unwrap();
        assert!(
            load_trace_matrix_profile("fda-design-controls", &[first.path().to_owned()])
                .unwrap_err()
                .message()
                .contains("no installed module")
        );

        let second = tempfile::tempdir().unwrap();
        for root in [first.path(), second.path()] {
            let dir = root.join("trace-matrices");
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("fda-design-controls.yaml"), valid_text()).unwrap();
        }
        assert!(
            load_trace_matrix_profile(
                "fda-design-controls",
                &[first.path().to_owned(), second.path().to_owned()]
            )
            .unwrap_err()
            .message()
            .contains("shipped twice")
        );
    }

    #[trace("FR-249-AC-1")]
    #[test]
    fn trace_matrix_profile_loader_reads_a_plain_name_under_one_module_root() {
        let root = tempfile::tempdir().unwrap();
        let profiles = root.path().join("trace-matrices");
        std::fs::create_dir(&profiles).unwrap();
        std::fs::write(profiles.join("fda-design-controls.yaml"), valid_text()).unwrap();
        let profile =
            load_trace_matrix_profile("fda-design-controls", &[root.path().to_owned()]).unwrap();
        assert_eq!(profile.name, "fda-design-controls");
        let error = load_trace_matrix_profile("../fda-design-controls", &[root.path().to_owned()])
            .unwrap_err();
        assert!(error.message().contains("one plain path component"));
    }
}
