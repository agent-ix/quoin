// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which finding an old run or scan yields (FR-304).

#![allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use quoin_auditor::{AuditInput, audit};
use quoin_evidence::evidence_age::EvidenceAge;
use quoin_evidence::types::{
    Binding, FindingRecord, Outcome, RunEntry, RunRecord, STORE_SCHEMA_VERSION,
};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};

const ID: &str = "FR-001-AC-1";

fn run(suite: &str, timestamp: &str, outcome: Outcome, measured: Option<&str>) -> RunRecord {
    RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(suite),
        tool: "cargo-test".to_owned(),
        evidence_kind: None,
        timestamp: timestamp.to_owned(),
        entries: vec![RunEntry::new("tests::a", outcome)],
        source: None,
        measured_suite: measured.map(SuiteId::new),
    }
}

/// One criterion bound to `unit`, with a 30 day maximum on `suite`.
fn input(runs: Vec<RunRecord>, suite: &str) -> AuditInput {
    AuditInput {
        obligations: vec![
            serde_json::from_value(serde_json::json!({ "id": ID, "statement": "it works" }))
                .unwrap(),
        ],
        bindings: vec![Binding {
            obligation: ObligationId::new(ID),
            suite: SuiteId::new("unit"),
            symbols: vec![SymbolId::new("tests::a")],
            origins: BTreeMap::new(),
            files: BTreeMap::new(),
            skip_marked: BTreeSet::new(),
            lineage: None,
        }],
        runs,
        mock_inspection_suites: Some(vec!["unit".to_owned()]),
        evidence_age: Some(EvidenceAge {
            as_of: "2026-03-31T00:00:00Z".to_owned(),
            maximum_days: BTreeMap::from([(SuiteId::new(suite), 30)]),
        }),
        ..AuditInput::default()
    }
}

fn kinds(input: &AuditInput) -> Vec<String> {
    let report = audit(input).unwrap();
    report.findings.into_iter().map(|it| it.kind).collect()
}

#[trace("FR-304-AC-6")]
#[test]
fn an_old_clean_scan_is_too_old_beside_a_fresh_run() {
    let fresh = run("unit", "2026-03-30T00:00:00Z", Outcome::Pass, None);
    let mut input = input(vec![fresh], "sast");
    let mut sast = input.bindings.clone();
    for binding in &mut sast {
        binding.suite = SuiteId::new("sast");
        binding.symbols = Vec::new();
    }
    input.bindings.extend(sast);
    let scan = |timestamp: &str| -> FindingRecord {
        serde_json::from_value(serde_json::json!({
            "schemaVersion": STORE_SCHEMA_VERSION,
            "suite": "sast",
            "tool": "semgrep",
            "timestamp": timestamp,
            "findings": [],
        }))
        .unwrap()
    };

    input.scans = Some(vec![scan("2026-03-30T00:00:00Z")]);
    assert_eq!(audit(&input).unwrap().healthy, [ID]);

    input.scans = Some(vec![scan("2024-03-31T00:00:00Z")]);
    let report = audit(&input).unwrap();
    assert_eq!(report.healthy, Vec::<String>::new());
    assert_eq!(kinds(&input), ["expired-evidence"]);
    let summary = &report.findings.first().unwrap().summary;
    assert!(summary.contains("newest scan of sast"), "{summary}");
}

#[trace("FR-304-AC-2")]
#[test]
fn an_old_failed_run_stays_stale_evidence() {
    let old = "2026-01-01T00:00:00Z";
    let passed = input(vec![run("unit", old, Outcome::Pass, None)], "unit");
    assert_eq!(kinds(&passed), ["expired-evidence"]);
    let failed = input(vec![run("unit", old, Outcome::Fail, None)], "unit");
    assert_eq!(kinds(&failed), ["stale-evidence"]);
}

#[trace("FR-304-AC-5")]
#[test]
fn an_old_mutation_run_is_judged_where_a_floor_rests_on_it() {
    let runs = vec![
        run("unit", "2026-03-30T00:00:00Z", Outcome::Pass, None),
        run(
            "mutation",
            "2026-01-01T00:00:00Z",
            Outcome::Pass,
            Some("unit"),
        ),
    ];
    let mut input = input(runs, "mutation");
    assert!(!kinds(&input).contains(&"expired-evidence".to_owned()));

    for obligation in &mut input.obligations {
        obligation.criticality = Some("P0".to_owned());
    }
    input.mutation_floor = Some(BTreeMap::from([("P0".to_owned(), 0.8)]));
    assert_eq!(kinds(&input), ["expired-evidence"]);
}
