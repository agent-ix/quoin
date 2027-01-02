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
use super::assurance_depth::{
    EnrolledPermissionSources, WorkflowSources, Writer as AssessmentWriter,
};
use super::design_approval::{self, owners::OwnerSource};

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

/// Compose actual owner callbacks into the protected M70 writer and M02
/// dispatcher. The base source supplies Quoin's protected M70 record reads
/// plus Runtime's authenticated channel/custody callbacks. `runtime_domain`
/// is the exact deployment enrollment from Runtime; `flow` is the Flow-owned
/// Runner installed by the embedding service. Missing remote owners retain
/// named refusing paths in the composed source.
#[implements("FR-311-AC-3", "FR-312-AC-4", "FR-312-AC-5", "FR-312-AC-6")]
pub fn dispatch_with_owner_callbacks(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
    m02_enrollment_path: &Path,
    authority_uid: u32,
    board: Option<&dyn OwnerSource>,
    flow: Option<&Runner>,
    runtime_domain: Option<SourcePermissionDomain>,
    assessment: &AssessmentWriter<'_>,
) -> Result<Response, CoreError> {
    let enrolled = match runtime_domain {
        Some(domain) => EnrolledPermissionSources::new(assessment.sources, domain),
        None => EnrolledPermissionSources::refusing(assessment.sources),
    };
    let sources = match flow {
        Some(flow) => WorkflowSources::new(&enrolled, flow),
        None => WorkflowSources::refusing(&enrolled),
    };
    let writer = AssessmentWriter {
        uid: assessment.uid,
        store: assessment.store,
        model: assessment.model,
        common: assessment.common,
        program: assessment.program.clone(),
        authority: assessment.authority.clone(),
        sources: &sources,
        design_enrollment: assessment.design_enrollment,
        timeout: assessment.timeout,
    };
    let unavailable_board = UnavailableBoardReview;
    design_approval::dispatch_with_assessment(
        operation,
        request,
        settings,
        m02_enrollment_path,
        authority_uid,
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
    use crate::ops::design_approval::model::{Coordinate, Reference};
    use crate::runtime::assurance_depth::{Locator, PriorPlan, Sources, Subject};
    use ix_trace_rs::trace;
    #[cfg(unix)]
    use std::time::Instant;

    struct MissingSources;
    impl Sources for MissingSources {
        fn compare(
            &self,
            _: &Locator,
            _: &mut dyn FnMut(&super::super::assurance_depth::Cut) -> Result<(), CoreError>,
        ) -> Result<(), CoreError> {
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
    fn production_dispatch_constructs_owner_stack_before_core_routing() {
        let sources = MissingSources;
        let writer = AssessmentWriter {
            uid: 1000,
            store: Path::new("/unused/m70"),
            model: "model-1",
            common: "common-1",
            program: coordinate("program", "Board", "p1"),
            authority: coordinate("authority", "Runtime", "r1"),
            sources: &sources,
            design_enrollment: None,
            timeout: std::time::Duration::from_secs(1),
        };
        let response = dispatch_with_owner_callbacks(
            "core.ping",
            &serde_json::json!({}),
            &RuntimeSettings::default(),
            Path::new("/unused/m02-enrollment"),
            1000,
            None,
            None,
            None,
            &writer,
        )
        .expect("the composed production dispatcher should route core operations");
        assert!(response.outcome.carries_payload());
        assert!(response.payload.get("core_version").is_some());
    }
}
