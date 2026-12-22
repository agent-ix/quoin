// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the six operations in [`super`] share.
//!
//! Split out at the module-size ceiling (quoin#457): the operations file states
//! the six answers and this one states the machinery they are built from. The
//! seam is real and not just a line count — nothing here knows which operation
//! called it, and everything here is decided with no disk at all.
//!
//! None of it duplicates `quoin-store`. Canonicalization, store paths
//! and atomic writes are that crate's, and are used from it; what remains is
//! the hex transport this boundary defines, the refusals the wire shapes cannot
//! express, and the small adapters between `JsonValue` and `serde_json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use quoin_change_assurance::verify::input::GoverningPlan;
use quoin_change_assurance::verify::{
    AuditReport, ReportFinding, ReportUnevaluated, RetainedAudit,
};
use quoin_change_assurance::{
    AttestationId, EvidenceStore, RecordId, Revision, Subject, read_change_record_with_digest,
};
use quoin_measurement::plans::{PlanLoadOptions, load_measurement_plans};
use quoin_measurement::source::DiskMeasurement;
use quoin_store::{JsonValue, canonical_json_bytes, parse_strict_json};

use crate::capabilities::{Capabilities, ChangeAssuranceHost};
use crate::error::{CoreError, CoreErrorCode};
use crate::ops::measurement::map_measurement;
use crate::protocol::Response;

use super::taxonomy::map_error;
use super::wire::{AuditInput, MAX_DIFF_PATHS, MAX_SCALAR_BYTES, ReceiptRequest};

/// Resolve a `change_assurance.receipt`'s `plan` link into the two members
/// FR-111's apparatus judgment reads, through `quoin-measurement`'s own plan
/// intake (PLAT-997) — the same load `measurement.verify` runs, so
/// `protected_apparatus` and `negative_controls` are read by the one parser
/// PLAT-975 already governs rather than a second copy of the entry grammar.
///
/// # Errors
///
/// [`CoreErrorCode::Refused`] when no `MeasurementPlan` in `repo` has `plan`'s
/// id, or the mapped [`crate::ops::measurement::map_measurement`] refusal when
/// a plan document itself cannot be loaded.
pub(super) fn governing_plan(
    repo: &str,
    plan_id: &str,
    op: &'static str,
) -> Result<GoverningPlan, CoreError> {
    let source = DiskMeasurement::new(Path::new(repo));
    let plans = load_measurement_plans(&source, PlanLoadOptions::default())
        .map_err(|error| map_measurement(&error, op))?;
    let plan = plans
        .iter()
        .find(|plan| plan.id.as_str() == plan_id)
        .ok_or_else(|| {
            CoreError::new(
                CoreErrorCode::Refused,
                format!("no MeasurementPlan has id `{plan_id}`"),
            )
            .with_context("op", op)
            .with_context("field", "plan")
        })?;
    Ok(GoverningPlan {
        id: plan.id.as_str().to_owned(),
        protected_apparatus: plan.protected_apparatus.clone(),
        negative_controls: plan.negative_controls.clone(),
    })
}

/// Read the record retained at `(record_id, revision)` with its record digest,
/// computed from the exact stored bytes, refusing an unknown identity rather
/// than skipping it.
pub(super) fn stored_record(
    store: &dyn EvidenceStore,
    record_id: &RecordId,
    revision: Revision,
    op: &'static str,
) -> Result<(JsonValue, String), CoreError> {
    let (record, digest) = read_change_record_with_digest(store, record_id, revision)
        .map_err(|e| map_error(&e, op))?
        .ok_or_else(|| missing(op, "record_id", &format!("{record_id}/{revision}"), ""))?;
    Ok((record.to_json().map_err(|e| map_error(&e, op))?, digest))
}

/// Every retained predecessor of `revision`, in revision order, as stored.
///
/// Read as JSON and not validated here: a predecessor that is not a valid
/// record is a verification result (`parent_invalid`), not a refusal to
/// answer. One that is not retained is simply absent, and lineage reports the
/// gap.
pub(super) fn stored_predecessors(
    store: &dyn EvidenceStore,
    record_id: &RecordId,
    revision: Revision,
    op: &'static str,
) -> Result<Vec<JsonValue>, CoreError> {
    let mut parents = Vec::new();
    for earlier in 1..revision.get() {
        let earlier =
            Revision::new(earlier, Subject::Record, "revision").map_err(|e| map_error(&e, op))?;
        if let Some(bytes) = store
            .record(record_id, earlier)
            .map_err(|e| map_error(&e, op))?
        {
            parents.push(parse_strict_json(&bytes).map_err(|e| map_error(&e.into(), op))?);
        }
    }
    Ok(parents)
}

/// A record id, or the caller's spelling refused.
pub(super) fn record_id_of(value: &str, op: &'static str) -> Result<RecordId, CoreError> {
    RecordId::parse(value, Subject::Record, "record_id").map_err(|e| map_error(&e, op))
}

/// An attestation id, or the caller's spelling refused.
pub(super) fn attestation_id_of(
    value: &str,
    field: &'static str,
    op: &'static str,
) -> Result<AttestationId, CoreError> {
    AttestationId::parse(value, Subject::Attestation, field).map_err(|e| map_error(&e, op))
}

/// Evidence the caller named and the store does not hold.
///
/// `Refused` (2) and not `BadRequest` (3): the request was understood and the
/// spelling was fine. What is missing is in the store, which is the world.
pub(super) fn missing(op: &'static str, field: &'static str, id: &str, repo: &str) -> CoreError {
    let error = CoreError::new(
        CoreErrorCode::Refused,
        "no evidence is retained under that identity",
    )
    .with_context("op", op)
    .with_context("field", field)
    .with_context("id", id.to_owned());
    if repo.is_empty() {
        error
    } else {
        error.with_context("repo", repo.to_owned())
    }
}

/// Read `--audits` into the shape a verification takes.
///
/// Declarative rather than hand-walked: `serde` states the shape once and
/// refuses everything else, including an undeclared member. The retained
/// TypeScript asserted nothing here and passed whatever it parsed straight in;
/// see `DIVERGENCE.md`.
pub(super) fn read_audits(
    document: &JsonValue,
    op: &'static str,
) -> Result<Vec<RetainedAudit>, CoreError> {
    let value = to_serde(document, op)?;
    let parsed: Vec<AuditInput> = serde_json::from_value(value).map_err(|e| {
        CoreError::new(CoreErrorCode::BadRequest, e.to_string())
            .with_context("op", op)
            .with_context("field", "audits_hex")
    })?;
    Ok(parsed
        .into_iter()
        .map(|audit| RetainedAudit {
            proof_id: audit.proof_id,
            report: AuditReport {
                findings: audit
                    .report
                    .findings
                    .into_iter()
                    .map(|finding| ReportFinding {
                        obligation: finding.obligation,
                        kind: finding.kind,
                    })
                    .collect(),
                healthy: audit.report.healthy,
                unevaluated: audit
                    .report
                    .unevaluated
                    .into_iter()
                    .map(|entry| ReportUnevaluated {
                        obligation: entry.obligation,
                    })
                    .collect(),
            },
        })
        .collect())
}

/// Refuse a body that supplies a field the caller must not state.
///
/// The preparing operation derives these members, so without this check a
/// caller could hand in a wrong value and receive a cleanly prepared document
/// back, having been told nothing.
pub(super) fn refuse_supplied(
    body: &JsonValue,
    fields: &[&str],
    op: &'static str,
) -> Result<(), CoreError> {
    let object = body.as_object().map_err(|e| map_error(&e.into(), op))?;
    let supplied: Vec<&str> = fields
        .iter()
        .copied()
        .filter(|field| object.get(field).is_some())
        .collect();
    if supplied.is_empty() {
        return Ok(());
    }
    Err(
        CoreError::new(CoreErrorCode::BadRequest, "a derived member was supplied")
            .with_context("op", op)
            .with_context("supplied", supplied.join(",")),
    )
}

/// Decode one hex-encoded document and read it with the strict JSON reader.
///
/// The strict reader is applied to the bytes the producer supplied, which is
/// the whole reason they cross as hex — see [`wire`].
pub(super) fn strict_document(
    hex: &str,
    op: &'static str,
    field: &'static str,
) -> Result<JsonValue, CoreError> {
    let bytes = decode_hex(hex, op, field)?;
    parse_strict_json(&bytes).map_err(|e| {
        CoreError::new(CoreErrorCode::BadRequest, e.to_string())
            .with_context("op", op)
            .with_context("field", field)
    })
}

/// Decode lowercase or uppercase hexadecimal into bytes.
pub(super) fn decode_hex(
    hex: &str,
    op: &'static str,
    field: &'static str,
) -> Result<Vec<u8>, CoreError> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(
            CoreError::new(CoreErrorCode::BadRequest, "a hex field has an odd length")
                .with_context("op", op)
                .with_context("field", field),
        );
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[first, second] in bytes.as_chunks::<2>().0 {
        let (Some(high), Some(low)) = (nibble(first), nibble(second)) else {
            return Err(CoreError::new(
                CoreErrorCode::BadRequest,
                "a hex field holds a character that is not hexadecimal",
            )
            .with_context("op", op)
            .with_context("field", field));
        };
        out.push(high * 16 + low);
    }
    Ok(out)
}

/// One hexadecimal digit's value.
fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A byte count as the JSON number a retained output's `size_bytes` is.
///
/// Sizes are bounded by [`MAX_INTAKE_BYTES`] long before they reach this, so
/// the conversion is exact for every value that can actually arrive; the
/// saturating form is what keeps it total.
#[allow(
    clippy::cast_precision_loss,
    reason = "bounded by MAX_INTAKE_BYTES, far below 2^53"
)]
pub(super) fn size_bytes_as_f64(size: u64) -> f64 {
    size as f64
}

/// Convert a `quoin-store` document into the `serde_json` value a payload
/// carries.
///
/// Through the canonical bytes rather than field by field: the canonicaliser is
/// the one this store already writes with, so a payload cannot disagree with the
/// bytes that were retained for the same value.
pub(super) fn to_serde(
    value: &JsonValue,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    let bytes = canonical_json_bytes(value)
        .map_err(|e| CoreError::new(CoreErrorCode::Io, e.to_string()).with_context("op", op))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| CoreError::new(CoreErrorCode::Io, e.to_string()).with_context("op", op))
}

/// Parse a request, naming the operation on the refusal.
pub(super) fn parse<T: for<'de> Deserialize<'de>>(
    request: &serde_json::Value,
    op: &'static str,
) -> Result<T, CoreError> {
    serde_json::from_value(request.clone()).map_err(|e| {
        CoreError::new(CoreErrorCode::BadRequest, e.to_string()).with_context("op", op)
    })
}

/// Serialise a payload into a clean success.
pub(super) fn ok<T: Serialize>(payload: &T) -> Result<Response, CoreError> {
    let value = serde_json::to_value(payload)
        .map_err(|e| CoreError::new(CoreErrorCode::Io, e.to_string()))?;
    Ok(Response::ok(value))
}

/// The granted change-assurance host, or the internal fault of having none.
pub(super) fn host<'a>(
    capabilities: &Capabilities<'a>,
    op: &'static str,
) -> Result<&'a dyn ChangeAssuranceHost, CoreError> {
    capabilities.change_assurance.ok_or_else(|| {
        // Internal (4), not Refused (2): the caller did nothing wrong. This is
        // `main.rs` having failed to grant a capability the operation table
        // says this operation needs, and it must read as a build fault rather
        // than as "quoin declined to read your store".
        CoreError::new(
            CoreErrorCode::Io,
            "this build dispatched a change-assurance operation without granting a store",
        )
        .with_context("op", op)
    })
}

/// Refuse a list past its accepted length before any of it is read.
///
/// The sibling of [`check_bound`] for an accumulator that is bounded by COUNT
/// rather than by byte length — `diff_paths` is the first such field this
/// domain accepts (PLAT-997). Named separately from `ops::refusal` because
/// that helper's context keys (`limit_bytes`, `observed_bytes`) describe a
/// byte ceiling; a count ceiling earns its own words rather than reusing ones
/// that would misname what was actually measured.
pub(super) fn check_count(
    op: &'static str,
    field: &'static str,
    observed: usize,
    limit: usize,
) -> Result<(), CoreError> {
    if observed > limit {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "a request list exceeds the accepted number of entries",
        )
        .with_context("op", op)
        .with_context("field", field.to_owned())
        .with_context("limit_entries", limit.to_string())
        .with_context("observed_entries", observed.to_string()));
    }
    Ok(())
}

/// Every scalar and list ceiling `change_assurance.receipt` enforces, ahead of
/// any store or plan read.
///
/// Split out of `receipt()` (PLAT-997) so the operation stays under this
/// workspace's function-length lint; the checks themselves are unchanged from
/// what `receipt()` ran inline before `diff_paths` and `plan` were added.
pub(super) fn check_receipt_bounds(
    op: &'static str,
    request: &ReceiptRequest,
) -> Result<(), CoreError> {
    check_bound(op, "repo", &request.repo, MAX_SCALAR_BYTES)?;
    check_bound(
        op,
        "candidate_revision",
        &request.candidate_revision,
        MAX_SCALAR_BYTES,
    )?;
    check_bound(op, "record_id", &request.record_id, MAX_SCALAR_BYTES)?;
    for (field, value) in [
        (
            "prior_external_baseline_hex",
            &request.prior_external_baseline_hex,
        ),
        (
            "candidate_external_baseline_hex",
            &request.candidate_external_baseline_hex,
        ),
    ] {
        if let Some(hex) = value {
            check_bound(op, field, hex, 2 * super::MAX_EXTERNAL_BASELINE_BYTES)?;
        }
    }
    let diff_len = request.diff_paths.as_ref().map_or(0, Vec::len);
    check_count(op, "diff_paths", diff_len, MAX_DIFF_PATHS)?;
    for path in request.diff_paths.iter().flatten() {
        check_bound(op, "diff_paths", path, MAX_SCALAR_BYTES)?;
    }
    if let Some(plan) = &request.plan {
        check_bound(op, "plan", plan, MAX_SCALAR_BYTES)?;
    }
    for selection in &request.selections {
        check_bound(
            op,
            "selections.proof_id",
            &selection.proof_id,
            MAX_SCALAR_BYTES,
        )?;
        check_bound(
            op,
            "selections.attestation_id",
            &selection.attestation_id,
            MAX_SCALAR_BYTES,
        )?;
    }
    Ok(())
}

/// Refuse an oversized field before any work is done on it.
pub(super) fn check_bound(
    op: &'static str,
    field: &str,
    value: &str,
    limit: usize,
) -> Result<(), CoreError> {
    if value.len() > limit {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "a request field exceeds the accepted size",
        )
        .with_context("op", op)
        .with_context("field", field.to_owned())
        .with_context("limit_bytes", limit.to_string())
        .with_context("observed_bytes", value.len().to_string()));
    }
    Ok(())
}
