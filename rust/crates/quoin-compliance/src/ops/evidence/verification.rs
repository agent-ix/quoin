// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The inputs FR-211 evidence resolution and approval verification take: the
//! clause policy of the installed clause set and the engineering-assurance
//! trust a caller supplies.

use std::path::Path;

use quoin_assurance::ApprovalVerifier;
use quoin_quire_types::{ClauseSetKey, SetPolicy};
use serde::Deserialize;

use crate::capabilities::{ApprovalSetup, Capabilities, ModuleHost};
use crate::discharge::{
    CheckError, DischargeChecks, DischargeReport, DischargeStoreError, check_report,
};
use crate::error::{CoreError, CoreErrorCode};

/// The engineering-assurance inputs of FR-188, as a request carries them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ApprovalInputs {
    /// The absolute path of the engineering-assurance executable.
    pub engineering_assurance: String,
    /// The absolute path of the allowed-signers file.
    pub allowed_signers: String,
    /// The gitsign identity mapping; all three members or none.
    #[serde(default)]
    pub gitsign: Option<GitsignInputs>,
}

/// The gitsign identity mapping of FR-040.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GitsignInputs {
    /// The certificate identity.
    pub certificate_identity: String,
    /// The certificate OIDC issuer.
    pub certificate_oidc_issuer: String,
    /// The principal the identity maps to.
    pub principal: String,
}

fn bad(op: &'static str, message: impl Into<String>) -> CoreError {
    CoreError::new(CoreErrorCode::BadRequest, message).with_context("op", op)
}

/// Validate the inputs and bind them to the repository.
///
/// # Errors
/// [`CoreErrorCode::BadRequest`] for a relative path, or a gitsign value that
/// is empty, over 256 bytes or holds a control character.
pub(super) fn approval_setup(
    op: &'static str,
    repo: &str,
    inputs: &ApprovalInputs,
) -> Result<ApprovalSetup, CoreError> {
    for (name, path) in [
        ("engineeringAssurance", &inputs.engineering_assurance),
        ("allowedSigners", &inputs.allowed_signers),
    ] {
        if !Path::new(path).is_absolute() {
            return Err(bad(op, format!("{name} must be an absolute path")));
        }
    }
    let gitsign = inputs
        .gitsign
        .as_ref()
        .map(|mapping| {
            let values = [
                mapping.certificate_identity.clone(),
                mapping.certificate_oidc_issuer.clone(),
                mapping.principal.clone(),
            ];
            if values.iter().any(|value| {
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control)
            }) {
                return Err(bad(
                    op,
                    "a gitsign value is empty, too long or holds a control character",
                ));
            }
            Ok(values)
        })
        .transpose()?;
    let repository = std::path::absolute(repo).map_err(|error| {
        bad(
            op,
            format!("the repository path cannot be made absolute: {error}"),
        )
    })?;
    Ok(ApprovalSetup {
        engineering_assurance: inputs.engineering_assurance.clone().into(),
        allowed_signers: inputs.allowed_signers.clone().into(),
        repository,
        gitsign,
    })
}

/// A verifier for the supplied inputs, or none when the caller supplied none.
///
/// # Errors
/// As [`approval_setup`], and [`CoreErrorCode::Io`] when inputs were supplied
/// and this build granted no approval host.
pub(super) fn verifier_for<'a>(
    capabilities: &Capabilities<'a>,
    setup: Option<&'a ApprovalSetup>,
    op: &'static str,
) -> Result<Option<Box<dyn ApprovalVerifier + 'a>>, CoreError> {
    let Some(setup) = setup else {
        return Ok(None);
    };
    let host = capabilities.approval.ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Io,
            "this build dispatched a discharge operation without granting an approval host",
        )
        .with_context("op", op)
    })?;
    Ok(Some(host.verifier(setup)))
}

/// The policy of every clause of a clause set, from the
/// unique installed module that declares it. `None` when no module host was
/// granted or no installed module declares the set; the clauses of such a set
/// are never discharged.
///
/// # Errors
/// [`CoreErrorCode::Refused`] when a module fails to load or two installed
/// modules declare the set.
pub(crate) fn policy_for_binding(
    modules: Option<&dyn ModuleHost>,
    set_key: &ClauseSetKey,
    op: &'static str,
) -> Result<Option<SetPolicy>, CoreError> {
    let Some(modules) = modules else {
        return Ok(None);
    };
    let refused =
        |detail: String| CoreError::new(CoreErrorCode::Refused, detail).with_context("op", op);
    let installed = modules
        .list(None)
        .map_err(|error| refused(format!("installed modules cannot be listed: {error}")))?;
    let mut owner = None;
    for module in &installed {
        let policies = modules
            .clause_policies(module, &installed)
            .map_err(|error| {
                refused(format!(
                    "module {} failed to load clause policies: {error}",
                    module.name
                ))
            })?;
        for (set, policy) in policies {
            if set.authority.as_str() == set_key.authority
                && set.id.as_str() == set_key.id
                && set.version.as_str() == set_key.version
            {
                if owner.is_some() {
                    return Err(refused(format!(
                        "multiple installed modules declare clause set {}/{}/{}",
                        set_key.authority, set_key.id, set_key.version
                    )));
                }
                owner = Some(policy);
            }
        }
    }
    Ok(owner)
}

/// The refusal name a caller maps to an exit status: the allowed-signers file
/// refusal exits 2, an unavailable verifier exits 3.
pub(super) fn store_error_context(error: &DischargeStoreError) -> Option<&'static str> {
    match error {
        DischargeStoreError::Check(_) => Some("allowed-signers-invalid"),
        DischargeStoreError::FactsFailed(failures)
            if failures
                .iter()
                .any(|failure| failure.reason.starts_with("approval-verifier-unavailable")) =>
        {
            Some("approval-verifier-unavailable")
        }
        DischargeStoreError::FactsFailed(_) => Some("discharge-facts-failed"),
        _ => None,
    }
}

/// The refusal for a verifier that rejected its trust file.
pub(crate) fn check_error(op: &'static str, error: &CheckError) -> CoreError {
    CoreError::new(CoreErrorCode::Refused, error.to_string())
        .with_context("op", op)
        .with_context("refusal", "allowed-signers-invalid")
}

/// Re-run evidence resolution and approval verification over a report the
/// caller already holds (FR-211).
///
/// `repo` names the store and the repository holding the approval tags;
/// without it every direct fact and approval-class clause is open with
/// `no-store`.
///
/// # Errors
/// [`CoreErrorCode::BadRequest`] for approval inputs without a repository or
/// invalid inputs; [`CoreErrorCode::Refused`] when the verifier refuses its
/// trust file or the clause set cannot be resolved to one installed module.
pub fn check_supplied_report(
    op: &'static str,
    report: DischargeReport,
    repo: Option<&str>,
    approval: Option<&ApprovalInputs>,
    capabilities: &Capabilities<'_>,
) -> Result<DischargeReport, CoreError> {
    let policy = policy_for_binding(capabilities.modules, &report.clause_set, op)?;
    let setup = match (approval, repo) {
        (Some(inputs), Some(repo)) => Some(approval_setup(op, repo, inputs)?),
        (Some(_), None) => return Err(bad(op, "approval inputs need a repository")),
        (None, _) => None,
    };
    let verifier = verifier_for(capabilities, setup.as_ref(), op)?;
    let checks = DischargeChecks {
        policy: policy.as_ref(),
        verifier: verifier.as_deref(),
        offline: false,
    };
    let Some(repo) = repo else {
        return check_report(report, None, &checks, None)
            .map(|checked| checked.report)
            .map_err(|error| check_error(op, &error));
    };
    let mut outcome = None;
    super::host(capabilities, op)?.with_store(Path::new(repo), &mut |source| {
        outcome = Some(check_report(report.clone(), Some(&*source), &checks, None));
        Ok(serde_json::Value::Null)
    })?;
    match outcome {
        Some(Ok(checked)) => Ok(checked.report),
        Some(Err(error)) => Err(check_error(op, &error)),
        None => Err(
            CoreError::new(CoreErrorCode::Io, "the evidence host did not run the check")
                .with_context("op", op),
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        clippy::unwrap_used,
        clippy::panic,
        reason = "policy fixtures intentionally fail if an unused host path is reached"
    )]

    use super::policy_for_binding;
    use crate::capabilities::{Capabilities, EvidenceHost, ModuleHost};
    use crate::error::CoreError;
    use crate::ops::evidence::{pack_matrix, record_discharge};
    use ix_trace_rs::trace;
    use quoin_evidence::{EvidenceSource, MemoryEvidence};
    use quoin_modules::{
        InstallOutcome, InstalledModule, MarketplaceManifest, ModuleName, ModulesError,
        ReconcileMode, ReconcileReport, Source,
    };
    use quoin_quire::{ClauseSetAuthority, ClauseSetId, ClauseSetRef, ClauseSetVersion};
    use quoin_quire_types::{ClausePolicy, ClauseSetKey, SetPolicy};
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::path::PathBuf;

    struct SelectedModule(RefCell<SetPolicy>);

    struct TestEvidence(RefCell<MemoryEvidence>);

    impl TestEvidence {
        fn new() -> Self {
            Self(RefCell::new(MemoryEvidence::new()))
        }
    }

    impl EvidenceHost for TestEvidence {
        fn with_store(
            &self,
            _repo: &Path,
            action: &mut dyn FnMut(&mut dyn EvidenceSource) -> Result<serde_json::Value, CoreError>,
        ) -> Result<serde_json::Value, CoreError> {
            action(&mut *self.0.borrow_mut())
        }

        fn store_root(&self, _repo: &Path) -> PathBuf {
            PathBuf::from("/evidence")
        }
    }

    impl SelectedModule {
        fn clause_set() -> ClauseSetRef {
            ClauseSetRef {
                authority: ClauseSetAuthority::new("example.invalid").unwrap(),
                id: ClauseSetId::new("rules").unwrap(),
                version: ClauseSetVersion::new("1").unwrap(),
            }
        }

        fn installed() -> InstalledModule {
            InstalledModule {
                name: ModuleName::new("rules-pack").unwrap(),
                source: Source::Path {
                    path: "/module".to_owned(),
                },
                r#ref: None,
                resolved_path: "/cache/rules-pack".to_owned(),
                target_path: "/home/modules/rules-pack".to_owned(),
                installed_at: "2026-01-01T00:00:00Z".to_owned(),
            }
        }
    }

    impl ModuleHost for SelectedModule {
        fn list(&self, _home: Option<&Path>) -> Result<Vec<InstalledModule>, ModulesError> {
            Ok(vec![Self::installed()])
        }

        fn is_pack(&self, _module: &InstalledModule) -> Result<bool, String> {
            Ok(true)
        }

        fn evaluate_clause_sets(
            &self,
            _module: &InstalledModule,
            _context: &quoin_quire::clauses::Context,
        ) -> Result<Vec<quoin_quire_types::ClauseBindingReport>, String> {
            Ok(vec![
                serde_json::from_value(json!({
                    "schemaVersion": "clause-binding-v1",
                    "clauseSet": {
                        "authority": "example.invalid", "id": "rules", "version": "1"
                    },
                    "context": {},
                    "clauses": [{
                        "clauseId": "C-1", "force": "mandatory", "outcome": "binding",
                        "reasons": [], "expectedOutputs": []
                    }]
                }))
                .unwrap(),
            ])
        }

        fn clause_policies(
            &self,
            _module: &InstalledModule,
            _installed_modules: &[InstalledModule],
        ) -> Result<BTreeMap<ClauseSetRef, SetPolicy>, String> {
            Ok(BTreeMap::from([(
                Self::clause_set(),
                self.0.borrow().clone(),
            )]))
        }

        fn install(
            &self,
            _home: Option<&Path>,
            _source: &Source,
        ) -> Result<InstallOutcome, ModulesError> {
            Err(ModulesError::InvalidManifest {
                detail: "unused in this test".to_owned(),
            })
        }

        fn remove(&self, _home: Option<&Path>, _name: &ModuleName) -> Result<(), ModulesError> {
            Ok(())
        }

        fn ensure_defaults(
            &self,
            _home: Option<&Path>,
            _manifest: &MarketplaceManifest,
            _mode: ReconcileMode,
        ) -> Result<ReconcileReport, ModulesError> {
            Ok(ReconcileReport::default())
        }

        fn validate_installed(&self, _home: Option<&Path>) -> Result<(), ModulesError> {
            Ok(())
        }
    }

    #[trace("FR-100-AC-13")]
    #[test]
    fn selected_module_policy_transition_applies_to_the_same_clause() {
        let selected = SelectedModule(RefCell::new(SetPolicy::from([(
            "C-1".to_owned(),
            ClausePolicy::default(),
        )])));
        let binding_set = ClauseSetKey {
            authority: "example.invalid".to_owned(),
            id: "rules".to_owned(),
            version: "1".to_owned(),
        };

        let unprotected = policy_for_binding(
            Some(&selected),
            &binding_set,
            "evidence.pack_requirements_matrix",
        )
        .unwrap()
        .unwrap();
        assert!(
            unprotected
                .get("C-1")
                .expect("selected policy contains C-1")
                .approval_roles
                .is_empty()
        );

        selected
            .0
            .borrow_mut()
            .get_mut("C-1")
            .expect("selected policy contains C-1")
            .approval_roles = vec!["privacy-officer".to_owned()];
        let protected = policy_for_binding(
            Some(&selected),
            &binding_set,
            "evidence.pack_requirements_matrix",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            protected
                .get("C-1")
                .expect("selected policy contains C-1")
                .approval_roles,
            ["privacy-officer".to_owned()]
        );

        let evidence = TestEvidence::new();
        evidence
            .0
            .borrow_mut()
            .write("runs/SUITE-1/one.json", b"{}")
            .unwrap();
        selected
            .0
            .borrow_mut()
            .get_mut("C-1")
            .unwrap()
            .approval_roles
            .clear();
        let capabilities = Capabilities {
            evidence: Some(&evidence),
            modules: Some(&selected),
            ..Capabilities::none()
        };
        let binding = json!({
            "schemaVersion": "clause-binding-v1",
            "clauseSet": {"authority": "example.invalid", "id": "rules", "version": "1"},
            "context": {},
            "clauses": [{
                "clauseId": "C-1", "force": "mandatory", "outcome": "binding",
                "reasons": [], "expectedOutputs": []
            }]
        });
        let fact = json!({
            "kind": "direct", "clauseId": "C-1", "evidenceRefs": ["evidence://runs/SUITE-1/one"],
            "attestation": {
                "attestedBy": "alice", "authority": "lead",
                "attestedAt": "2026-08-01T00:00:00Z", "expiresAt": "2026-09-01T00:00:00Z"
            }
        });
        record_discharge(
            &json!({"repo": "/r", "binding": binding, "facts": [fact]}),
            &capabilities,
        )
        .unwrap();
        let unprotected_report = pack_matrix(
            &json!({"pack": "rules-pack", "repo": "/r", "asOf": "2026-08-15T00:00:00Z"}),
            &capabilities,
        )
        .unwrap();
        let unprotected = unprotected_report
            .payload
            .get("report")
            .and_then(|report| report.get("matrices"))
            .and_then(serde_json::Value::as_array)
            .and_then(|matrices| matrices.first())
            .and_then(|matrix| matrix.get("rows"))
            .and_then(serde_json::Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(|row| row.get("compliance"))
            .cloned()
            .expect("the selected module has one C-1 matrix row");
        assert_eq!(unprotected, "compliant");

        selected
            .0
            .borrow_mut()
            .get_mut("C-1")
            .unwrap()
            .approval_roles = vec!["privacy-officer".to_owned()];
        let protected_report = pack_matrix(
            &json!({"pack": "rules-pack", "repo": "/r", "asOf": "2026-08-15T00:00:00Z"}),
            &capabilities,
        )
        .unwrap();
        let protected = protected_report
            .payload
            .get("report")
            .and_then(|report| report.get("matrices"))
            .and_then(serde_json::Value::as_array)
            .and_then(|matrices| matrices.first())
            .and_then(|matrix| matrix.get("rows"))
            .and_then(serde_json::Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(|row| row.get("compliance"))
            .cloned()
            .expect("the selected module has one C-1 matrix row");
        assert_eq!(protected, "undischarged");
    }
}
