// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::capabilities::{Capabilities, DesignApprovalHost};
use crate::error::{CoreError, CoreErrorCode};
use crate::protocol::Response;

pub(crate) mod model;
pub(crate) mod reducer;

use model::{EventId, Revision, SpecRef};

const REQUEST_LIMIT: usize = 32 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Submit {
    pub(crate) repository: String,
    pub(crate) subject: Revision,
    pub(crate) commit: String,
    pub(crate) path: String,
    pub(crate) expected_version: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Current {
    pub(crate) repository: String,
    pub(crate) specification: SpecRef,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub(crate) repository: String,
    pub(crate) subject: Revision,
    pub(crate) original: EventId,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reconcile {
    pub(crate) repository: String,
    pub(crate) subject: Revision,
    pub(crate) original: EventId,
    pub(crate) expected_version: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Apply {
    pub(crate) repository: String,
    pub(crate) subject: Revision,
    pub(crate) original: EventId,
    pub(crate) expected_version: u64,
}

pub(crate) fn apply(
    request: &Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    host(capabilities)?.apply(&decode(request, "design_approval.apply")?)
}

pub(crate) fn submit(
    request: &Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    host(capabilities)?.submit(&decode(request, "design_approval.submit")?)
}

pub(crate) fn current(
    request: &Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    host(capabilities)?.current(&decode(request, "design_approval.current")?)
}

pub(crate) fn receipt(
    request: &Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    host(capabilities)?.receipt(&decode(request, "design_approval.receipt")?)
}

pub(crate) fn reconcile(
    request: &Value,
    capabilities: &Capabilities<'_>,
) -> Result<Response, CoreError> {
    host(capabilities)?.reconcile(&decode(request, "design_approval.reconcile")?)
}

fn host<'a>(capabilities: &Capabilities<'a>) -> Result<&'a dyn DesignApprovalHost, CoreError> {
    capabilities.design_approval.ok_or_else(|| {
        CoreError::new(
            CoreErrorCode::Refused,
            "M02 design approval host is unavailable",
        )
        .with_context("source", "design-approval-enrollment")
    })
}

fn decode<T: serde::de::DeserializeOwned>(
    request: &Value,
    operation: &'static str,
) -> Result<T, CoreError> {
    let size = super::request_size(request)?;
    if size > REQUEST_LIMIT {
        return Err(super::refusal(operation, REQUEST_LIMIT, size));
    }
    serde_json::from_value(request.clone()).map_err(|error| {
        CoreError::new(CoreErrorCode::BadRequest, error.to_string()).with_context("op", operation)
    })
}

pub(crate) fn payload<T: Serialize>(value: &T) -> Result<Value, CoreError> {
    serde_json::to_value(value)
        .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))
}
