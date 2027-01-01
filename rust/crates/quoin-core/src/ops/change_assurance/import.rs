// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `change_assurance.import_baseline`: one export becomes one manifest (FR-294).

use ix_trace_rs::implements;
use quoin_change_assurance::external::import::{Capture, ImportMapping};
use quoin_change_assurance::external::{BaselineSource, Moment, SourceCompleteness};
use quoin_change_assurance::{Revision, Subject, record_digest};

use super::export_table::read_export;
use super::support::{check_bound, decode_hex, ok, parse, strict_document};
use super::taxonomy::map_error;
use super::wire::{
    ImportBaselinePayload, ImportBaselineRequest, MAX_EXPORT_BYTES, MAX_EXTERNAL_BASELINE_BYTES,
    MAX_IMPORT_BASELINE_BYTES, MAX_SCALAR_BYTES,
};
use crate::error::{CoreError, CoreErrorCode};
use crate::ops::{refusal, request_size};
use crate::protocol::Response;

const OP: &str = "change_assurance.import_baseline";

/// Answer a `change_assurance.import_baseline`.
///
/// It needs no capability: the manifest is returned, not retained.
///
/// # Errors
///
/// - [`CoreErrorCode::BadRequest`] when the request, the mapping or the export
///   is malformed, or a time is not an instant.
/// - [`CoreErrorCode::Refused`] when the request, a field or the manifest is
///   over its ceiling.
#[implements("FR-294-AC-3", "FR-294-AC-7", "FR-294-AC-8")]
pub fn import_baseline(request: &serde_json::Value) -> Result<Response, CoreError> {
    let size = request_size(request)?;
    if size > MAX_IMPORT_BASELINE_BYTES {
        return Err(refusal(OP, MAX_IMPORT_BASELINE_BYTES, size));
    }
    let request: ImportBaselineRequest = parse(request, OP)?;
    let limit = 2 * MAX_EXPORT_BYTES;
    check_bound(OP, "export_hex", &request.export_hex, limit)?;
    let captured_at = moment("captured_at", &request.captured_at)?;
    let fresh_until = request
        .fresh_until
        .as_deref()
        .map(|text| moment("fresh_until", text))
        .transpose()?;
    let completeness = request
        .completeness
        .as_deref()
        .map(|text| {
            SourceCompleteness::parse(text)
                .ok_or_else(|| malformed("completeness", "neither complete nor partial"))
        })
        .transpose()?;
    let mut not_stated = Vec::new();
    if completeness.is_none() {
        not_stated.push("completeness".to_owned());
    }
    if fresh_until.is_none() {
        not_stated.push("fresh_until".to_owned());
    }

    let mapping =
        ImportMapping::from_json(&strict_document(&request.mapping_hex, OP, "mapping_hex")?)
            .map_err(|error| map_error(&error, OP))?;
    let export = decode_hex(&request.export_hex, OP, "export_hex")?;
    let table = read_export(&export, mapping.format()).map_err(|error| map_error(&error, OP))?;
    let capture = Capture {
        revision: Revision::new(request.revision, Subject::ExternalBaseline, "revision")
            .map_err(|error| map_error(&error, OP))?,
        captured_at,
        fresh_until,
        completeness,
        export_digest: record_digest(&export),
    };
    let baseline = mapping
        .baseline(&table, capture)
        .map_err(|error| map_error(&error, OP))?;
    let bytes = baseline
        .canonical_bytes()
        .map_err(|error| map_error(&error, OP))?;
    if bytes.len() > MAX_EXTERNAL_BASELINE_BYTES {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "the baseline is larger than a receipt accepts; form one baseline per coverage scope",
        )
        .with_context("op", OP)
        .with_context("limit_bytes", MAX_EXTERNAL_BASELINE_BYTES.to_string())
        .with_context("observed_bytes", bytes.len().to_string()));
    }
    let digest = record_digest(&bytes);
    ok(&ImportBaselinePayload {
        manifest: String::from_utf8(bytes)
            .map_err(|error| CoreError::new(CoreErrorCode::Io, error.to_string()))?,
        baseline_id: baseline.baseline_id().to_owned(),
        revision: baseline.revision().get(),
        digest,
        items: u64::try_from(baseline.items().len()).unwrap_or(u64::MAX),
        completeness: baseline
            .source()
            .map_or(SourceCompleteness::Partial, BaselineSource::completeness)
            .as_str()
            .to_owned(),
        not_stated,
        unread_columns: mapping.unread_columns(&table),
        doubts: mapping.doubts(&table),
    })
}

fn moment(field: &'static str, text: &str) -> Result<Moment, CoreError> {
    check_bound(OP, field, text, MAX_SCALAR_BYTES)?;
    Moment::parse(text).ok_or_else(|| {
        malformed(
            field,
            "not an instant with seconds and an offset, such as 2026-03-01T10:00:00Z",
        )
    })
}

fn malformed(field: &'static str, cause: &str) -> CoreError {
    CoreError::new(CoreErrorCode::BadRequest, format!("{field} is {cause}"))
        .with_context("op", OP)
        .with_context("field", field)
}
