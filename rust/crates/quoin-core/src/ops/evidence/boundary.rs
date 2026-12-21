// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared request and host adapters for evidence operations.

use std::path::Path;

use ix_trace_rs::implements;

use crate::capabilities::{Capabilities, EvidenceHost};
use crate::error::{CoreError, CoreErrorCode};

#[implements("FR-100-AC-13")]
pub fn absolute(root: &Path, relative: impl AsRef<Path>) -> String {
    root.join(relative).to_string_lossy().into_owned()
}

#[implements("FR-100-AC-13")]
pub fn bound(request: &serde_json::Value, op: &'static str, limit: usize) -> Result<(), CoreError> {
    let size = crate::ops::request_size(request)?;
    if size > limit {
        return Err(crate::ops::refusal(op, limit, size));
    }
    Ok(())
}

#[implements("FR-100-AC-13")]
pub fn parse<T: for<'de> serde::Deserialize<'de>>(
    request: &serde_json::Value,
    op: &'static str,
) -> Result<T, CoreError> {
    serde_json::from_value(request.clone()).map_err(|error| {
        CoreError::new(CoreErrorCode::BadRequest, error.to_string()).with_context("op", op)
    })
}

#[implements("FR-100-AC-13")]
pub fn value<T: serde::Serialize>(payload: &T) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(payload)
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))
}

#[implements("FR-100-AC-13")]
pub fn host<'a>(
    capabilities: &Capabilities<'a>,
    op: &'static str,
    message: &'static str,
) -> Result<&'a dyn EvidenceHost, CoreError> {
    capabilities
        .evidence
        .ok_or_else(|| CoreError::new(CoreErrorCode::Io, message).with_context("op", op))
}
