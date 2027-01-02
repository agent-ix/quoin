// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Production composition for the M02 design and M70 assessment service.

use std::path::Path;

use ix_factory_contracts::{
    error::{ContractError, ErrorCode},
    permission::SourcePermissionDomain,
};
use ix_flow::runner::Runner;
use ix_trace_rs::implements;

use crate::error::{CoreError, CoreErrorCode};
use crate::protocol::Response;

use super::RuntimeSettings;
#[cfg(target_os = "linux")]
use super::assurance_depth::RuntimePermissionCustody;
use super::assurance_depth::{
    EnrolledPermissionSources, EnrolledWorkflow, WorkflowSources, Writer as AssessmentWriter,
};
use super::design_approval::{self, owners::OwnerSource};

/// Trusted values supplied by the embedding service for one M70 writer.
/// Request JSON cannot select or replace any of these bindings.
pub struct AssessmentEnrollment<'a> {
    /// Nonroot service owner.
    pub uid: u32,
    /// Private persistent assessment directory.
    pub store: &'a Path,
    /// Published model revision.
    pub model: &'a str,
    /// Approved FR-020 revision.
    pub common: &'a str,
    /// Current authorized program.
    pub program: crate::ops::assurance_depth::model::Coordinate,
    /// Source authority enrolled at Runtime.
    pub authority: crate::ops::assurance_depth::model::Coordinate,
    /// Quoin's protected original and local owner readers.
    pub quoin_sources: &'a dyn super::assurance_depth::Sources,
    /// Authenticated Runtime owner for protected source-permission originals.
    #[cfg(target_os = "linux")]
    pub runtime_permission: Option<&'a dyn RuntimePermissionCustody>,
    /// Independently enrolled M70-to-M71 relations and their Flow read fence.
    pub workflow: Option<EnrolledWorkflow<'a>>,
    /// M02 enrollment path for original specification events.
    pub design_enrollment: Option<&'a Path>,
    /// Service-owned end-to-end exchange budget.
    pub timeout: std::time::Duration,
}

/// Named fail-closed Board owner used until the deployment supplies its
/// protected review callback.
pub struct UnavailableBoardReview;

impl OwnerSource for UnavailableBoardReview {
    #[implements("FR-311-AC-3", "FR-312-AC-4")]
    fn compare(
        &self,
        _: &design_approval::owners::OwnerQuery,
        _: &mut dyn FnMut(&design_approval::owners::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        Err(CoreError::new(
            CoreErrorCode::Refused,
            "M02/Board-review-owner-unavailable",
        ))
    }
}

/// Compose owner callbacks into the protected M70 writer and M02 dispatcher.
/// The embedding service supplies Quoin's protected original/local readers
/// and immutable writer enrollment. This function constructs the production
/// Sources adapters and Writer; callers cannot pass a precomposed writer.
/// `runtime_domain` is the exact deployment enrollment from Runtime and
/// `flow` is the Flow-owned Runner installed by the embedding service.
/// Missing remote owners retain named refusing paths in the composed source.
#[implements("FR-311-AC-3", "FR-312-AC-4", "FR-312-AC-5", "FR-312-AC-6")]
pub fn dispatch_with_owner_callbacks(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
    m02_enrollment_path: &Path,
    board: Option<&dyn OwnerSource>,
    flow: Option<&Runner>,
    runtime_domain: Option<SourcePermissionDomain>,
    enrollment: &AssessmentEnrollment<'_>,
) -> Result<Response, CoreError> {
    let enrolled = match runtime_domain {
        Some(domain) => EnrolledPermissionSources::new(enrollment.quoin_sources, domain),
        None => EnrolledPermissionSources::refusing(enrollment.quoin_sources),
    };
    #[cfg(target_os = "linux")]
    let enrolled = match enrollment.runtime_permission {
        Some(owner) => enrolled.with_runtime_permission(owner),
        None => enrolled,
    };
    let sources = match flow {
        Some(flow) => WorkflowSources::new(&enrolled, flow),
        None => WorkflowSources::refusing(&enrolled),
    };
    let sources = match enrollment.workflow {
        Some(workflow) => sources.with_enrollment(workflow),
        None => sources,
    };
    let writer = AssessmentWriter {
        uid: enrollment.uid,
        store: enrollment.store,
        model: enrollment.model,
        common: enrollment.common,
        program: enrollment.program.clone(),
        authority: enrollment.authority.clone(),
        sources: &sources,
        design_enrollment: enrollment.design_enrollment,
        timeout: enrollment.timeout,
    };
    let unavailable_board = UnavailableBoardReview;
    design_approval::dispatch_with_assessment(
        operation,
        request,
        settings,
        m02_enrollment_path,
        enrollment.uid,
        board.unwrap_or(&unavailable_board),
        &writer,
    )
}

/// Runtime permission callback for a service without the deployed source pin.
/// This helper gives the missing owner a stable refusal at the actual M70 seam.
#[must_use]
#[implements("FR-312-AC-6")]
pub fn unavailable_runtime_permission() -> ContractError {
    ContractError::new(
        ErrorCode::UnsupportedBoundary,
        "M70/Runtime-source-permission-owner-unavailable",
    )
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "assertions report the exact boundary")]
mod tests {
    use super::*;
    use crate::ops::assurance_depth::model::{MODEL, Subject};
    use crate::ops::design_approval::model::{COMMON_REVISION, Coordinate, EventId, Reference};
    use crate::runtime::assurance_depth::{Locator, PriorPlan, Sources};
    use ix_trace_rs::trace;
    #[cfg(unix)]
    use std::time::Instant;
    use std::{cell::Cell, path::PathBuf};

    struct MissingSources {
        comparisons: Cell<usize>,
    }
    impl Sources for MissingSources {
        fn compare(
            &self,
            _: &Locator,
            _: &mut dyn FnMut(&super::super::assurance_depth::Cut) -> Result<(), CoreError>,
        ) -> Result<(), CoreError> {
            self.comparisons.set(self.comparisons.get() + 1);
            Err(CoreError::new(
                CoreErrorCode::Refused,
                "M70/Quoin-owner-unavailable",
            ))
        }

        fn domain(&self, _: &Subject, _: Option<&PriorPlan>) -> Option<SourcePermissionDomain> {
            None
        }

        #[cfg(unix)]
        fn open(
            &self,
            _: &SourcePermissionDomain,
            _: Instant,
        ) -> Result<std::os::unix::net::UnixStream, ContractError> {
            Err(unavailable_runtime_permission())
        }
    }

    fn coordinate(kind: &str, issuer: &str, id: &str) -> Coordinate {
        Coordinate {
            subject: Reference {
                kind: kind.into(),
                issuer: issuer.into(),
                issued_id: id.into(),
            },
            revision: "1".into(),
        }
    }

    #[test]
    #[trace("FR-311-AC-3", "FR-312-AC-4")]
    fn missing_board_callback_refuses_without_visiting() {
        let query = design_approval::owners::OwnerQuery {
            revision: design_approval::owners::Revision {
                specification: design_approval::owners::SpecRef {
                    repository: "agent-ix/example".into(),
                    specification_id: "S1".into(),
                },
                revision: "rev-1".into(),
            },
            original: design_approval::owners::EventId {
                issuer: "quoin".into(),
                event_id: "evt-1".into(),
            },
            purpose: design_approval::owners::OwnerPurpose::BoardEvent,
            program_revision: Coordinate {
                subject: Reference {
                    kind: "program".into(),
                    issuer: "Board".into(),
                    issued_id: "p1".into(),
                },
                revision: "1".into(),
            },
        };
        let mut visited = false;
        let error = UnavailableBoardReview
            .compare(&query, &mut |_| {
                visited = true;
                Ok(())
            })
            .expect_err("missing Board owner must refuse");
        assert_eq!(error.message.as_ref(), "M02/Board-review-owner-unavailable");
        assert!(!visited);
    }

    #[test]
    #[trace("FR-312-AC-6")]
    fn missing_runtime_permission_owner_is_named_and_unavailable() {
        assert_eq!(
            unavailable_runtime_permission().code,
            ErrorCode::UnsupportedBoundary
        );
        assert_eq!(
            unavailable_runtime_permission().message.as_ref(),
            "M70/Runtime-source-permission-owner-unavailable"
        );
    }

    #[test]
    #[trace("FR-311-AC-3", "FR-312-AC-4", "FR-312-AC-6")]
    fn production_dispatch_reaches_the_m02_host() {
        let sources = MissingSources {
            comparisons: Cell::new(0),
        };
        let enrollment = AssessmentEnrollment {
            uid: 1000,
            store: Path::new("/unused/m70"),
            model: MODEL,
            common: COMMON_REVISION,
            program: coordinate("program", "Board", "p1"),
            authority: coordinate("authority", crate::ops::design_approval::model::QUOIN, "r1"),
            quoin_sources: &sources,
            #[cfg(target_os = "linux")]
            runtime_permission: None,
            workflow: None,
            design_enrollment: None,
            timeout: std::time::Duration::from_secs(1),
        };
        let error = dispatch_with_owner_callbacks(
            "design_approval.current",
            &serde_json::json!({
                "repository": "agent-ix/example",
                "specification": {
                    "repository": "agent-ix/example",
                    "specification_id": "S1"
                }
            }),
            &RuntimeSettings::default(),
            Path::new("/unused/m02-enrollment"),
            None,
            None,
            None,
            &enrollment,
        )
        .expect_err("missing native enrollment must refuse the M02 service request");
        assert_ne!(error.code, CoreErrorCode::UnknownOp);
    }

    #[test]
    #[trace("FR-312-AC-4", "FR-312-AC-6")]
    fn production_dispatch_reaches_m70_comparison_and_refuses_without_publishing() {
        let temp = tempfile::tempdir().expect("temporary service store");
        let store: PathBuf = temp.path().join("assessment");
        let sources = MissingSources {
            comparisons: Cell::new(0),
        };
        let enrollment = AssessmentEnrollment {
            uid: 1000,
            store: &store,
            model: MODEL,
            common: COMMON_REVISION,
            program: coordinate("program", "Board", "p1"),
            authority: coordinate("authority", crate::ops::design_approval::model::QUOIN, "r1"),
            quoin_sources: &sources,
            #[cfg(target_os = "linux")]
            runtime_permission: None,
            workflow: None,
            design_enrollment: None,
            timeout: std::time::Duration::from_secs(1),
        };
        let original = EventId {
            issuer: crate::ops::design_approval::model::QUOIN.into(),
            event_id: "00000000-0000-4000-8000-000000000001".into(),
        };
        let subject = Subject::Candidate(coordinate("repository", "Board", "repo-1"));
        let result = dispatch_with_owner_callbacks(
            "assurance_depth.current",
            &serde_json::json!({
                "subject": subject,
                "original": original,
                "expected_version": 0
            }),
            &RuntimeSettings::default(),
            Path::new("/unused/m02-enrollment"),
            None,
            None,
            None,
            &enrollment,
        );
        let error = result.expect_err("the absent Quoin source owner must refuse the read");
        assert_eq!(error.message.as_ref(), "M70/Quoin-owner-unavailable");
        assert_eq!(sources.comparisons.get(), 1);
        assert!(!store.join("assessment.json").exists());
    }
}
