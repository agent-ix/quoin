// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 native assessment boundary.
pub(crate) mod model;
pub(crate) mod qualification;
pub(crate) mod reducer;
pub(crate) use wire::operation;
mod wire;

use crate::capabilities::Capabilities;
use crate::error::{CoreError, CoreErrorCode};
use crate::protocol::Response;
use ix_trace_rs::implements;
use model::{EventId, Subject};
use serde::{Deserialize, Serialize};

/// Exact original and immutable scope requested by the caller.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Locator {
    /// Exact frozen subject.
    pub subject: Subject,
    /// Issuer and immutable event ID.
    pub original: EventId,
    /// Expected protected plan version. New admissions use zero.
    pub expected_version: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Operation {
    Submit,
    Reconcile,
    Original,
    Current,
}

pub(crate) trait AssessmentHost {
    fn execute(&self, operation: Operation, query: &Locator) -> Result<Response, CoreError>;
}

#[implements("FR-312-AC-1", "FR-312-AC-3")]
pub(crate) fn execute(
    op: Operation,
    value: &serde_json::Value,
    caps: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    let size = super::request_size(value)?;
    if size > 32768 {
        return Err(super::refusal("assurance_depth", 32768, size));
    }
    let query = serde_json::from_value(value.clone())
        .map_err(|e| CoreError::new(CoreErrorCode::BadRequest, e.to_string()))?;
    caps.assurance_depth
        .ok_or_else(|| CoreError::new(CoreErrorCode::Refused, "M70 owner comparison unavailable"))?
        .execute(op, &query)
}
#[cfg(test)]
pub(crate) mod tests;
