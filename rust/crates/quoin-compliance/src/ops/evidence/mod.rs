// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Clause discharge operations over the evidence host.

mod discharge;
mod verification;

use std::path::Path;

use quoin_core::capabilities::{Capabilities, EvidenceHost};
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::ops::{refusal, request_size};

pub(crate) mod taxonomy {
    pub(crate) use quoin_core::ops::evidence::taxonomy::map_error;
}
pub(crate) use quoin_core::ops::evidence::check_scalar;

pub use self::discharge::{
    ApprovalSubjectRequest, DischargeReportRequest, InwardCompletenessPayload, MAX_DISCHARGE_BYTES,
    PackRequirementsMatrixPayload, PackRequirementsMatrixRequest, RecordDischargeOpRequest,
    RecordDischargePayload, RecordedDischargeFact, RequirementsMatrixPayload, approval_subject,
    discharge_report, inward_completeness, pack_matrix, record_discharge, requirements_matrix,
};
pub(crate) use self::verification::policy_for_binding;
pub use self::verification::{ApprovalInputs, GitsignInputs, check_supplied_report};

fn absolute(root: &Path, relative: impl AsRef<Path>) -> String {
    root.join(relative).to_string_lossy().into_owned()
}

fn bound(request: &serde_json::Value, op: &'static str, limit: usize) -> Result<(), CoreError> {
    let size = request_size(request)?;
    if size > limit {
        return Err(refusal(op, limit, size));
    }
    Ok(())
}

fn parse<T: for<'de> serde::Deserialize<'de>>(
    request: &serde_json::Value,
    op: &'static str,
) -> Result<T, CoreError> {
    serde_json::from_value(request.clone()).map_err(|error| {
        CoreError::new(CoreErrorCode::BadRequest, error.to_string()).with_context("op", op)
    })
}

fn value<T: serde::Serialize>(payload: &T) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(payload)
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))
}

fn host<'a>(
    capabilities: &Capabilities<'a>,
    op: &'static str,
) -> Result<&'a dyn EvidenceHost, CoreError> {
    capabilities.evidence.ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Io,
            "this build dispatched an evidence operation without granting an evidence host",
        )
        .with_context("op", op)
    })
}
