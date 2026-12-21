// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Composition of compliance operations with the shared core runtime.

use ix_trace_rs::implements;
use quoin_core::capabilities::Capabilities;
use quoin_core::dispatch::OperationExtension;
use quoin_core::error::CoreError;
use quoin_core::protocol::Response;
use quoin_core::runtime::RuntimeSettings;

/// Operation spellings routed by the compliance extension.
pub const OPERATIONS: &[&str] = &[
    "assurance.requirement_of",
    "assurance.build_case",
    "assurance.render_case",
    "assurance.parse_argument",
    "assurance.build_authored_argument",
    "assurance.render_authored_argument",
    "assurance.build_discharge",
    "assurance.render_discharge",
    "evidence.approval_subject",
    "evidence.record_discharge",
    "evidence.discharge_report",
    "evidence.inward_completeness",
    "evidence.pack_requirements_matrix",
    "evidence.requirements_matrix",
];

#[cfg(test)]
mod tests {
    #![allow(
        clippy::expect_used,
        reason = "the source-shape test fails immediately when its router fixture is missing"
    )]

    use super::OPERATIONS;
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    #[trace("FR-100-AC-13")]
    #[test]
    fn extension_operations_match_its_dispatch_arms() {
        let source = include_str!("runtime.rs");
        let body = source
            .split_once("match operation {")
            .expect("extension dispatch match is present")
            .1
            .split_once("\n        }")
            .expect("extension dispatch match is closed")
            .0;
        let routed: BTreeSet<String> = body
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"'))
            .filter_map(|rest| rest.split_once("\" =>"))
            .map(|(name, _)| name.to_owned())
            .collect();
        let declared: BTreeSet<String> = OPERATIONS.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(declared, routed);
    }

    #[trace("FR-100-AC-13")]
    #[test]
    fn composed_unknown_operation_keeps_the_compliance_vocabulary() {
        let error_result = super::dispatch(
            "assurance.not_an_operation",
            &serde_json::json!({}),
            &quoin_core::runtime::RuntimeSettings::default(),
        );
        let error = error_result
            .err()
            .expect("an unknown operation must be refused");
        assert_eq!(error.code, quoin_core::error::CoreErrorCode::UnknownOp);
        let known = error
            .context
            .get("known")
            .expect("known operations are listed");
        assert!(known.contains("core.ping"), "{known}");
        assert!(known.contains("assurance.build_case"), "{known}");
    }
}

struct ComplianceOperations;

impl OperationExtension for ComplianceOperations {
    #[implements("FR-100-AC-13")]
    fn operations(&self) -> &'static [&'static str] {
        OPERATIONS
    }

    #[implements("FR-100-AC-13")]
    fn dispatch(
        &self,
        operation: &str,
        request: &serde_json::Value,
        capabilities: &Capabilities<'_>,
    ) -> Result<Response, CoreError> {
        match operation {
            "assurance.requirement_of" => crate::ops::assurance::requirement_of(request),
            "assurance.build_case" => crate::ops::assurance::build_case(request),
            "assurance.render_case" => crate::ops::assurance::render_case(request),
            "assurance.parse_argument" => crate::ops::assurance::parse_argument(request),
            "assurance.build_authored_argument" => {
                crate::ops::assurance::build_authored_argument(request, capabilities)
            }
            "assurance.render_authored_argument" => {
                crate::ops::assurance::render_authored_argument(request)
            }
            "assurance.build_discharge" => {
                crate::ops::assurance::build_discharge(request, capabilities)
            }
            "assurance.render_discharge" => {
                crate::ops::assurance::render_discharge(request, capabilities)
            }
            "evidence.approval_subject" => crate::ops::evidence::approval_subject(request),
            "evidence.record_discharge" => {
                crate::ops::evidence::record_discharge(request, capabilities)
            }
            "evidence.discharge_report" => {
                crate::ops::evidence::discharge_report(request, capabilities)
            }
            "evidence.inward_completeness" => {
                crate::ops::evidence::inward_completeness(request, capabilities)
            }
            "evidence.pack_requirements_matrix" => {
                crate::ops::evidence::pack_matrix(request, capabilities)
            }
            "evidence.requirements_matrix" => {
                crate::ops::evidence::requirements_matrix(request, capabilities)
            }
            _ => Err(CoreError::new(
                quoin_core::error::CoreErrorCode::UnknownOp,
                "no such compliance operation in this build",
            )
            .with_context("op", operation)),
        }
    }
}

/// Dispatch a native operation with the compliance extension installed.
#[implements("FR-100-AC-13")]
pub fn dispatch(
    operation: &str,
    request: &serde_json::Value,
    settings: &RuntimeSettings,
) -> Result<Response, CoreError> {
    quoin_core::runtime::dispatch_with(operation, request, settings, &ComplianceOperations).map_err(
        |mut error| {
            if error.code == quoin_core::error::CoreErrorCode::UnknownOp {
                let mut known = quoin_core::dispatch::OPERATIONS
                    .iter()
                    .chain(OPERATIONS.iter())
                    .copied()
                    .collect::<Vec<_>>();
                known.sort_unstable();
                error.context.insert("known".to_owned(), known.join(","));
            }
            error
        },
    )
}
