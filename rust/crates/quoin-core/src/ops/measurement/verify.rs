// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `measurement.verify`: the independent verdict checker, over a real store
//! (FR-108, PLAT-961).
//!
//! The checker itself is `quoin_measurement::verify`, which is pure. This
//! route does its I/O — load the plans, read every retained collection — and
//! hands them over with the intake order the caller supplies. The store
//! records no intake order of its own; `quoin measurement verify` supplies the
//! order in which git first added each collection file, which the producer
//! cannot choose after the fact the way it chooses a `timestamp`.
//!
//! An `accept` is a clean success. A `reject` or `inconclusive` is a complete
//! payload with a `CORE_REJECTED` or `CORE_INCONCLUSIVE` diagnostic and exit
//! 1, so a gate can stop on the status without parsing the verdict.
//!
//! A collection whose file name is not its `collectionId` is refused: the
//! intake order is keyed by file name and the checker by id, and a file that
//! names one collection while holding another would take a position that is
//! not its own.

use std::path::Path;

use quoin_measurement::plans::{PlanLoadOptions, load_measurement_plans};
use quoin_measurement::source::{DiskMeasurement, MeasurementSource as _};
use quoin_measurement::store::read_measurement_collection_results;
use quoin_measurement::{
    IntakeOrder, OrderSource, TamperFacts, Verdict, verdict_json, verify as check,
};

use crate::error::{CoreError, CoreErrorCode};
use crate::protocol::Response;

use super::taxonomy::map_measurement;
use super::wire::{MAX_VERIFY_REQUEST_BYTES, TamperedCollectionRequest, VerifyRequest};
use super::{bound, parse};

/// Answer a `measurement.verify`.
///
/// # Errors
///
/// - [`CoreErrorCode::BadRequest`] when stdin is not a [`VerifyRequest`] or
///   names an unknown claimed verdict.
/// - [`CoreErrorCode::Refused`] when the request exceeds its ceiling, no plan
///   has the requested id, or the store cannot be read.
pub fn verify(request: &serde_json::Value) -> Result<Response, CoreError> {
    const OP: &str = "measurement.verify";
    bound(request, OP, MAX_VERIFY_REQUEST_BYTES)?;
    let request: VerifyRequest = parse(request, OP)?;
    let claimed = request
        .claimed
        .as_deref()
        .map(|claimed| {
            Verdict::from_wire(claimed).ok_or_else(|| {
                CoreError::new(
                    CoreErrorCode::BadRequest,
                    format!("unknown claimed verdict `{claimed}`; expected accept, reject or inconclusive"),
                )
                .with_context("op", OP)
            })
        })
        .transpose()?;
    let source = DiskMeasurement::new(Path::new(&request.repo));
    let plans = load_measurement_plans(&source, PlanLoadOptions::default())
        .map_err(|error| map_measurement(&error, OP))?;
    let plan = plans
        .iter()
        .find(|plan| plan.id.as_str() == request.plan)
        .ok_or_else(|| {
            CoreError::new(
                CoreErrorCode::Refused,
                format!("no MeasurementPlan has id `{}`", request.plan),
            )
            .with_context("op", OP)
        })?;
    let intake = intake_order(request.order_source.as_deref(), request.intake_order, OP)?;
    let order = intake.source;
    let collections = collections(&source, Path::new(&request.repo))?;
    let ranked = intake.rank(&collections);
    // A deleted or edited collection is attributed to this plan when the
    // caller read this plan's id among the observations it carried, in any
    // content it had (PLAT-985); the caller alone has git and did that
    // reading.
    let naming_plan = |tampered: &[TamperedCollectionRequest]| -> Vec<String> {
        tampered
            .iter()
            .filter(|entry| entry.plan_ids.iter().any(|id| id == plan.id.as_str()))
            .map(|entry| entry.id.clone())
            .collect()
    };
    let deleted_collections = naming_plan(&request.deleted);
    let edited_collections = naming_plan(&request.edited_collections);
    let unattributed_collections: Vec<String> = request
        .deleted
        .iter()
        .chain(&request.edited_collections)
        .filter(|entry| entry.plan_ids.is_empty())
        .map(|entry| entry.id.clone())
        .collect();
    let tamper = TamperFacts {
        deleted_collections: &deleted_collections,
        edited_collections: &edited_collections,
        definition_changed_without_version_bump: request.definition_changed_without_version_bump,
        unreadable_plan_revisions: &request.unreadable_plan_revisions,
        unattributed_collections: &unattributed_collections,
    };
    let verdict = check(plan, &ranked, tamper, order, claimed);
    let payload = verdict_json(&verdict).map_err(|error| map_measurement(&error, OP))?;
    if verdict.verdict == Verdict::Accept {
        return Ok(Response::ok(payload));
    }
    let reasons: Vec<&str> = verdict
        .reasons
        .iter()
        .map(|reason| reason.as_str())
        .collect();
    let code = if verdict.verdict == Verdict::Reject {
        CoreErrorCode::Rejected
    } else {
        CoreErrorCode::Inconclusive
    };
    let diagnostic = CoreError::new(
        code,
        format!("{} is {}", verdict.plan_id, verdict.verdict.as_str()),
    )
    .with_context("op", OP)
    .with_context("verdict", verdict.verdict.as_str())
    .with_context("reasons", reasons.join(","));
    Ok(Response::partial(payload, &diagnostic))
}

/// The intake order a request states: its source as stated, or, when it
/// states none, `caller-supplied` for a non-empty order and `none` otherwise.
///
/// # Errors
///
/// [`CoreErrorCode::BadRequest`] for an unknown source.
pub(super) fn intake_order(
    stated: Option<&str>,
    groups: Vec<Vec<String>>,
    op: &'static str,
) -> Result<IntakeOrder, CoreError> {
    let source = match stated {
        Some(stated) => OrderSource::from_wire(stated).ok_or_else(|| {
            CoreError::new(
                CoreErrorCode::BadRequest,
                format!("unknown order source `{stated}`"),
            )
            .with_context("op", op)
        })?,
        None if groups.is_empty() => OrderSource::None,
        None => OrderSource::CallerSupplied,
    };
    Ok(IntakeOrder { source, groups })
}

/// Every retained collection, refusing the read when one is unreadable or
/// its file name is not its `collectionId`, or when an attachment it
/// references is missing, unreadable or no longer matches its address
/// (FR-125).
fn collections(
    source: &DiskMeasurement,
    repo: &Path,
) -> Result<Vec<quoin_measurement::MeasurementCollection>, CoreError> {
    const OP: &str = "measurement.verify";
    let mut out = Vec::new();
    for result in
        read_measurement_collection_results(source).map_err(|error| map_measurement(&error, OP))?
    {
        let collection = result.collection.map_err(|error| {
            CoreError::new(
                CoreErrorCode::Refused,
                format!(
                    "{}: unreadable measurement collection: {error}",
                    result.path
                ),
            )
            .with_context("op", OP)
        })?;
        let named = Path::new(&result.path)
            .file_stem()
            .and_then(std::ffi::OsStr::to_str);
        if named != Some(collection.collection_id.as_str()) {
            return Err(CoreError::new(
                CoreErrorCode::Refused,
                format!(
                    "{} holds collection `{}`; a collection's file name must be its collectionId",
                    result.path, collection.collection_id
                ),
            )
            .with_context("op", OP));
        }
        verify_attachments_of(source, repo, &result.path)?;
        out.push(collection);
    }
    Ok(out)
}

/// Check every attachment the collection file at `location` references.
fn verify_attachments_of(
    source: &DiskMeasurement,
    repo: &Path,
    location: &str,
) -> Result<(), CoreError> {
    const OP: &str = "measurement.verify";
    let name = Path::new(location)
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or(location);
    let value = source
        .collection_bytes(name)
        .and_then(|bytes| Ok(quoin_store::parse_strict_json(&bytes)?))
        .map_err(|error| map_measurement(&error, OP))?;
    quoin_measurement::verify_attachments(repo, &value).map_err(|error| map_measurement(&error, OP))
}
