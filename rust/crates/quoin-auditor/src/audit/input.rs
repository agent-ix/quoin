// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the auditor was given to read.
//!
//! Every field is data the caller assembled. There is no handle, no path to
//! open and no command to run in this struct, and [`crate::inert`] is what
//! makes that a fact rustc checks rather than a claim this comment makes.

use std::collections::BTreeMap;

use quoin_evidence::evidence_age::EvidenceAge;
use quoin_evidence::monitoring::MonitoringReport;
use quoin_evidence::types::{
    Binding, FindingRecord, GoneTest, IndependenceAssessment, IndependencePolicy, MockInjection,
    RunRecord, SuiteUninspected,
};
use quoin_finding_types::UnbackedTest;
use quoin_quire_types::{CoverageMatrixRequirement, Obligation};
use serde::Deserialize;

use super::class::ClassPolicy;
use crate::catalog::MethodCatalog;

/// Everything one audit reads.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AuditInput {
    /// Obligations as quire derives them today.
    #[serde(default)]
    pub obligations: Vec<Obligation>,
    /// The counted bindings: the store's graph without the tests that the source
    /// withdraws or leaves undecided (FR-030-AC-46).
    #[serde(default)]
    pub bindings: Vec<Binding>,
    /// Every stored test that the source no longer backs, from the same count.
    #[serde(default)]
    pub unbacked_tests: Vec<UnbackedTest>,
    /// Every run record the store holds, newest per suite.
    #[serde(default)]
    pub runs: Vec<RunRecord>,
    /// The failures and passes the standing-failure rule reads, and nothing
    /// else does (FR-032-AC-28). Each failing entry's trace ids name its
    /// obligations. Absent, `runs` is the history.
    #[serde(default)]
    pub run_history: Option<Vec<RunRecord>>,
    /// Failures that have no effect and are listed all the same: a pass that names
    /// no file ended them after their test left a file (FR-032-AC-25).
    #[serde(default)]
    pub listed_history: Vec<RunRecord>,
    /// The tests of recorded failures that the source that was read does not hold
    /// any more (FR-032-AC-61).
    #[serde(default)]
    pub gone_tests: Vec<GoneTest>,
    /// Whether the run history was left out, so no failure that stands in an older
    /// run can be seen (FR-032-AC-31).
    #[serde(default)]
    pub history_left_out: bool,
    /// The run records that cannot be read. Each may hold a failure that stands
    /// (FR-032-AC-62).
    #[serde(default)]
    pub unreadable_runs: Vec<String>,
    /// What each suite's tests INJECT in place of real behaviour (#204).
    ///
    /// Supplied by the caller because the auditor reads the store, not source.
    /// An absent list means "nobody looked", never "nothing was mocked": the
    /// result is recorded under `unevaluated`, not counted as healthy.
    #[serde(default)]
    pub injections: Option<Vec<MockInjection>>,
    /// Suites with a current completed inspection, including clean inspections.
    #[serde(default)]
    pub mock_inspection_suites: Option<Vec<String>>,
    /// The tests an inspected suite's newest inspection does not answer for. The
    /// check is not evaluated for an obligation bound to one of them.
    #[serde(default)]
    pub uninspected_tests: Vec<SuiteUninspected>,
    /// Suites whose newest finding-shaped scan evaluated no rules (FR-034).
    ///
    /// Answered by the store rather than recomputed here, and answered as a
    /// closed list: a tool that reported no rule count is NOT in it. An absent
    /// list means nothing was asked, never that nothing was vacuous.
    #[serde(default)]
    pub vacuous_scan_suites: Option<Vec<String>>,
    /// Suite → why its newest scan does not speak for the files as they are now
    /// (FR-310-AC-7), answered by the caller, who can read them.
    #[serde(default)]
    pub outdated_scans: BTreeMap<String, String>,
    /// One assessment per policy requirement, already made against the
    /// bindings.
    ///
    /// Supplied rather than computed for the same reason as `injections`: the
    /// assessment is the store's judgement over the binding graph, and the
    /// auditor reads.
    #[serde(default)]
    pub independence: Option<Vec<IndependenceAssessment>>,
    /// Every finding-shaped scan record the store holds, newest per suite.
    ///
    /// Separate from `runs` because the two answer different questions. A scan
    /// has no symbols and no pass/fail, so every check that reasons over
    /// `entries` is meaningless against it.
    #[serde(default)]
    pub scans: Option<Vec<FindingRecord>>,
    /// The merged verification-method catalog, for method conformance.
    #[serde(default)]
    pub catalog: Option<MethodCatalog>,
    /// Criticality values that demand two independent methods.
    #[serde(default)]
    pub multiplicity_requires: Option<Vec<String>>,
    /// Criticality value → the mutation score its obligations must reach.
    ///
    /// **Unset by default**, for the reason CR-008 removed the hardcoded
    /// `multiplicityRequires: ["P0"]`: a built-in floor is a rule that fires on
    /// everything the moment a criticality column appears, and nobody chose it.
    #[serde(default)]
    pub mutation_floor: Option<BTreeMap<String, f64>>,
    /// Exact obligations and separation axes selected by an `AssuranceProfile`.
    #[serde(default)]
    pub independence_policy: Option<IndependencePolicy>,
    /// What each software safety class demands (FR-160), a person's data.
    ///
    /// **Unset by default**, and no class has a built-in floor: with no policy
    /// the audit reads no class and adds nothing to its report.
    #[serde(default)]
    pub class_policy: Option<ClassPolicy>,
    /// The ordered legal values of each carried field, from the coverage
    /// report. A class policy is refused without the entry for its class field.
    #[serde(default)]
    pub carried_vocabulary: Option<BTreeMap<String, Vec<String>>>,
    /// quire's `coverage_matrix`: where each requirement's stated class is read
    /// from (`carried`), joined to its obligations by criterion id.
    #[serde(default)]
    pub coverage_matrix: Option<Vec<CoverageMatrixRequirement>>,
    /// The state of the monitoring sessions of the store, already judged
    /// (FR-280). Absent when the store holds none.
    #[serde(default)]
    pub monitoring: Option<MonitoringReport>,
    /// The maximum ages that suites declare for their evidence (FR-304).
    /// Absent when none declares one.
    #[serde(default)]
    pub evidence_age: Option<EvidenceAge>,
}
