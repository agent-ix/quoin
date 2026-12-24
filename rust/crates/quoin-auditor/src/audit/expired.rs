// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Expired evidence: a run older than the maximum age of its suite (FR-304).

use ix_trace_rs::implements;
use quoin_evidence::types::{Binding, RunRecord};
use quoin_finding_types::{Finding, FindingKind, Severity};
use quoin_quire_types::Obligation;

use super::Indexed;
use super::input::AuditInput;
use super::scores::floor_for;

/// The finding for the first suite, in bytewise order, whose newest run is too
/// old. A criterion with a mutation floor rests on the runs that measured its
/// bound suites too.
#[implements("FR-304-AC-2", "FR-304-AC-5")]
pub(super) fn expired_evidence(
    input: &AuditInput,
    indexed: &Indexed<'_>,
    obligation: &Obligation,
    bindings: &[&Binding],
) -> Option<Finding> {
    let age = input.evidence_age.as_ref()?;
    let class_floor = indexed
        .class
        .as_ref()
        .and_then(|class| class.mutation_floor(&obligation.id));
    let has_floor = floor_for(obligation, input, class_floor).is_some();
    let is_bound = |suite: &str| bindings.iter().any(|it| it.suite.as_str() == suite);
    let rests_on = |run: &&&RunRecord| match &run.measured_suite {
        None => is_bound(run.suite.as_str()),
        Some(measured) => has_floor && is_bound(measured.as_str()),
    };
    // Keyed by suite name, so the order is bytewise.
    let (run, days) = indexed
        .runs_by_suite
        .values()
        .filter(rests_on)
        .find_map(|run| Some((run, age.exceeded(&run.suite, &run.timestamp)?)))?;
    let summary = format!(
        "{id} has evidence that is too old: the newest run of {suite} is from {timestamp}, past \
         the maximum evidence age of {days} days that the suite declares. Run the suite again \
         and record it.",
        id = obligation.id,
        suite = run.suite,
        timestamp = run.timestamp,
    );
    Some(Finding::new(
        FindingKind::EXPIRED_EVIDENCE,
        &obligation.id,
        Severity::high(),
        summary,
    ))
}
