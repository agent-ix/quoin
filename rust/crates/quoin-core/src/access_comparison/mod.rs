// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Compare reported actions with the access that was approved for them (FR-293).
//!
//! The rows of a log are statements of the source that exported them. Nothing
//! here observes a system.

mod acts;
mod clock;
mod coverage;
mod judge;
mod log;
mod render;
mod report;
mod request;
mod wire;

use ix_trace_rs::implements;
use quoin_quire::paths::Corpus;

use crate::effective_access::AccessError;
use crate::error::{CoreError, CoreErrorCode};
use crate::field_lineage::LineageError;

pub use coverage::{CoverageState, CoveredItem, CoveredPeriod};
pub use log::{LogProblem, MissingNumbers, Problem, RowNumbers};
pub use report::{
    ApprovedAccess, ComparisonReport, Entry, List, LogRead, NOT_ESTABLISHED, NUMBERS_NOT_JUDGED,
    Reason, RowRef,
};
pub use request::{
    ApprovedPeriod, ComparisonRequest, Flow, LogSource, NamedAction, Names, Session,
};
pub use wire::{End, Event, Header, LOG_SCHEMA, Line, LogVersion, Row, StatedCoverage};

/// The most lines that all logs of a request can have.
const MAX_LINES: usize = 10_000;

/// A comparison that gives no report.
#[derive(Debug, thiserror::Error)]
pub enum ComparisonError {
    /// The request is invalid.
    #[error("invalid_comparison_request: {0}")]
    InvalidRequest(String),
    /// A log, a snapshot or a bound is refused.
    #[error("comparison_refused: {0}")]
    Refused(String),
    /// FR-268 refused a query.
    #[error(transparent)]
    Access(#[from] AccessError),
    /// FR-269 refused a query.
    #[error(transparent)]
    Lineage(#[from] LineageError),
}

impl From<ComparisonError> for CoreError {
    fn from(error: ComparisonError) -> Self {
        let code = match error {
            ComparisonError::InvalidRequest(_) => CoreErrorCode::BadRequest,
            ComparisonError::Refused(_)
            | ComparisonError::Access(_)
            | ComparisonError::Lineage(_) => CoreErrorCode::Refused,
        };
        Self::new(code, error.to_string())
    }
}

/// Compare the rows of the logs with the approved access.
///
/// `approved` holds the snapshots of each approved period, and `logs` the content
/// of the log files of each source, both in the order of the request.
///
/// # Errors
/// Refuses a request that contradicts itself, evidence that does not belong to
/// it, a log of another source, an exceeded bound and what FR-268 or FR-269
/// refuses.
#[implements("FR-293-AC-1")]
pub fn compare(
    request: &ComparisonRequest,
    approved: &[Corpus],
    logs: &[Vec<Vec<u8>>],
) -> Result<ComparisonReport, ComparisonError> {
    request.check()?;
    let reading = log::read(request, logs)?;
    let mut judge = judge::Judge::new(request, approved)?;
    let (entries, outside_window) = acts::entries(request, &reading.rows, &mut judge)?;
    let coverage = coverage::coverage(request, &reading.logs);
    let logs = (reading.logs.into_iter())
        .map(|read| LogRead {
            source: (request.sources.get(read.source)).map_or_default(|source| source.name.clone()),
            log: read.name,
            exported_at: (read.header.as_ref())
                .map(|header| header.exported_at.as_str().to_owned()),
            export_id: read.header.map(|header| header.export_id),
            rows: read.rows,
        })
        .collect();
    Ok(ComparisonReport {
        schema: "quoin.access-comparison/v1",
        scope: request.scope.clone(),
        window: request.window.clone(),
        status: ComparisonReport::status(&entries, &coverage, &reading.problems),
        entries,
        outside_window,
        coverage,
        logs,
        problems: reading.problems,
        row_numbers: reading.numbers,
        approved: judge.into_approved(),
        names: request.names.clone(),
        flows: request.flows.clone(),
        not_established: (NOT_ESTABLISHED.into_iter())
            .chain(
                reading
                    .has_unexplained_numbers
                    .then_some(NUMBERS_NOT_JUDGED),
            )
            .collect(),
    })
}
