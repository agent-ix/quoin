// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! NFR-025: every evidence record family reads and re-serializes to the bytes
//! the store holds. The measurement and change-assurance stores are covered
//! beside their own writers.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::path::Path;

use ix_trace_rs::trace;
use quoin_evidence::assurance_records::{
    list_experiment_records, list_operational_evidence_records, read_experiment_record,
    read_operational_evidence_record, write_experiment_record, write_operational_evidence_record,
};
use quoin_evidence::customer_artifact::{read_customer_artifact, write_customer_artifact};
use quoin_evidence::record::{RecordRequest, record_run_with_analysis_projection};
use quoin_evidence::scenario::write_scenario_evidence;
use quoin_evidence::store::{
    read_bindings, read_mock_inspections, read_runs, read_scans, read_trust_decisions,
    write_bindings, write_mock_inspection, write_run, write_scan, write_trust_decision,
};
use quoin_evidence::types::{
    FindingRecord, MockInspectionRecord, Outcome, RunEntry, RunRecord, TrustDecision,
};
use quoin_evidence::{DiskEvidence, EvidenceSource, SuiteId};
use serde_json::{Value, json};

/// A stored experiment record as the store holds it, written out rather than
/// produced by the code under test: an earlier record keeps its id and bytes.
const HISTORICAL_ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
const HISTORICAL: &str = r#"{
  "design": {
    "comparisonMethod": "A/B",
    "corpusRefs": [
      "corpus/a"
    ],
    "decisionRule": "p<0.05",
    "timeBox": "1d"
  },
  "hypothesis": "the adapter reads real output",
  "producerProvenance": {
    "artifacts": [
      {
        "name": "report.json"
      }
    ],
    "capabilities": [
      "record"
    ],
    "identity": "quoin",
    "schemaVersion": "producer-provenance-v1",
    "version": "0.1.0"
  },
  "recordId": "0f8fad5b-d9cb-469f-a165-70867728950e",
  "recordedAt": "2026-01-01T00:00:00Z",
  "result": {
    "evidenceRefs": [
      "runs/SUITE-A"
    ],
    "status": "supported",
    "summary": "it did"
  },
  "schemaVersion": "experiment-record-v1",
  "subject": {
    "id": "FR-001",
    "kind": "requirement"
  }
}
"#;

fn typed<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

fn inspection() -> MockInspectionRecord {
    typed(json!({
        "schemaVersion": 1, "suite": "unit", "tool": "inspector 1.0.0",
        "timestamp": "2026-01-01T00:00:00Z",
        "injections": [{"suite": "unit", "symbol": "a", "injects": ["Clock"], "line": 2}],
        "tests": {
            "run": "2026-01-01T00:00:00Z", "inspected": ["a"],
            "notInspected": [
                {"symbol": "b", "reason": "language-not-read", "path": "b.c"},
                {"symbol": "c", "reason": "no-test-found"},
            ],
        },
    }))
}

/// One record of every family, through the production writers.
fn populate(store: &mut DiskEvidence) {
    let run: RunRecord = typed(json!({
        "schemaVersion": 1, "suite": "unit", "tool": "runner 1.0.0",
        "evidenceKind": "Unit", "timestamp": "2026-01-01T00:00:00Z",
        "entries": [{
            "symbol": "a", "outcome": "pass", "path": "src/a.rs", "score": 0.5,
            "metric": "mutation-score", "traceIds": ["FR-001-AC-1"],
            "config": {"os": "linux"},
            "survivors": [{"line": 3, "mutation": "replaced + with -"}],
        }],
    }));
    write_run(store, &run).unwrap();
    let scan: FindingRecord = typed(json!({
        "schemaVersion": 1, "suite": "scan", "tool": "scanner 1.0.0",
        "timestamp": "2026-01-01T00:00:00Z", "ruleset": "default", "rulesEvaluated": 4,
        "findings": [{"ruleId": "no-eval", "severity": "high", "line": 7}], "evaluated": ["pkg:npm/a@1"],
    }));
    write_scan(store, &scan).unwrap();
    write_mock_inspection(store, &inspection()).unwrap();
    write_bindings(
        store,
        &[typed(json!({
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["a"], "origins": {"a": "tagged"},
            "lineage": {"actor": "someone", "technique": "unit"},
        }))],
    )
    .unwrap();
    let context = json!({
        "name": "filament-analyze", "version": "0.1.0", "configuration": "run-package",
        "validationCorpus": "corpus", "inputContract": "filament.differential-report/v2",
        "environment": "ubuntu-24.04",
    });
    let decision: TrustDecision = typed(json!({
        "schemaVersion": 1, "id": "ETD-1",
        "use": {"id": "qualify-analysis-act", "intendedFunction": "qualify",
                "permittedDecisions": ["qualify-analysis-act"]},
        "decision": "relied-upon",
        "acceptedContext": context, "observedContext": context,
        "revalidateOn": ["producer-version", "configuration", "validation-corpus",
                         "input-contract", "environment"],
        "validationEvidence": [{"id": "V-1", "reference": "evidence/v-1"}],
        "limitations": [], "owner": "owner", "decidedAt": "2026-01-01T00:00:00Z",
    }));
    write_trust_decision(store, &decision).unwrap();
    let inputs: Value =
        serde_json::from_str(include_str!("../fixtures/assurance-record-inputs.json")).unwrap();
    for case in inputs["cases"].as_array().unwrap() {
        let value = &case["input"]["value"];
        match (case["name"].as_str(), case["input"]["record"].as_str()) {
            (Some("assurance-experiment-valid"), _) => {
                write_experiment_record(store, value).unwrap();
            }
            (Some("assurance-operational-valid"), _) => {
                write_operational_evidence_record(store, value).unwrap();
            }
            _ => {}
        }
    }
    write_customer_artifact(
        store,
        &json!({"artifactId": "CA-1", "title": "Report", "location": "dms/1",
                "suppliedBy": "customer", "suppliedAt": "2026-01-01T00:00:00Z"}),
    )
    .unwrap();
    let owner = json!({"owner": "fobs", "contractVersion": "v1", "revision": "r1"});
    write_scenario_evidence(
        store,
        &json!({
            "contract": quoin_evidence::scenario::INTAKE_CONTRACT,
            "integration": "IT-002",
            "scenario": "IT-002-SC-07a",
            "resolution": {"kind": "full", "entries": [owner]},
            "valueOwners": [{"value": "obs-1", "owner": "fobs",
                             "contractVersion": "v1", "revision": "r1"}],
            "outcome": {"operation": "assessed",
                        "claims": [{"kind": "row", "identity": "r1"}]},
            "budget": [{"dimension": "node", "granted": 10, "consumed": 4}],
            "traceBinding": {"criterion": "IT-002-SC-07a"},
        }),
    )
    .unwrap();
    record_run_with_analysis_projection(
        store,
        &RecordRequest {
            suite: SuiteId::new("ANALYSIS-1"),
            tool: "filament-analyze 0.1.0".to_owned(),
            evidence_kind: None,
            lineage: None,
            timestamp: "2026-01-01T00:00:00Z".to_owned(),
            entries: vec![RunEntry::new("consistency", Outcome::Pass)],
            source: None,
            measured_suite: None,
        },
        &[],
        &quoin_evidence::origin::SourceState::default(),
        &json!({"protocol": "quoin.analysis-report-projection/v1", "disposition": "agreement"}),
    )
    .unwrap();
}

/// Every file below `directory`, by relative path.
fn files(root: &Path, directory: &Path, into: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(root, &path, into);
        } else {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            into.insert(name.to_owned(), std::fs::read(&path).unwrap());
        }
    }
}

fn tree(repo: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    files(repo, repo, &mut found);
    found.retain(|name, _| Path::new(name).extension().is_some_and(|end| end == "json"));
    found
}

/// Read every record through its family's reader and write what was read, ids
/// included, into an empty store.
fn rewrite(from: &DiskEvidence, to: &mut DiskEvidence) {
    let mut skipped = Vec::new();
    for suite in quoin_evidence::store::list_recorded_suites(from).unwrap() {
        for run in read_runs(from, &suite, &mut skipped).unwrap() {
            write_run(to, &run).unwrap();
        }
        for scan in read_scans(from, &suite, &mut skipped).unwrap() {
            write_scan(to, &scan).unwrap();
        }
        for inspection in read_mock_inspections(from, &suite, &mut skipped).unwrap() {
            write_mock_inspection(to, &inspection).unwrap();
        }
    }
    write_bindings(to, &read_bindings(from).unwrap().bindings).unwrap();
    for decision in read_trust_decisions(from, &mut skipped).unwrap() {
        write_trust_decision(to, &decision).unwrap();
    }
    assert_eq!(skipped, Vec::<String>::new());
    for id in list_experiment_records(from).unwrap() {
        let record = read_experiment_record(from, &id).unwrap().unwrap();
        write_experiment_record(to, &serde_json::to_value(record).unwrap()).unwrap();
    }
    for id in list_operational_evidence_records(from).unwrap() {
        let record = read_operational_evidence_record(from, &id)
            .unwrap()
            .unwrap();
        write_operational_evidence_record(to, &serde_json::to_value(record).unwrap()).unwrap();
    }
    let artifact = read_customer_artifact(from, "CA-1").unwrap().unwrap();
    let mut artifact = serde_json::to_value(artifact).unwrap();
    // The store states the schema version; a submission may not.
    artifact.as_object_mut().unwrap().remove("schemaVersion");
    write_customer_artifact(to, &artifact).unwrap();
    // Scenario records and analysis projections have no typed reader: the
    // stored document itself is read.
    let document =
        |path: &str| -> Value { serde_json::from_str(&from.read(path).unwrap().unwrap()).unwrap() };
    write_scenario_evidence(to, &document("scenarios/IT-002/it-002-sc-07a.json")).unwrap();
    for suite in from.list_directories("analysis-reports").unwrap() {
        for name in from
            .list_files(&format!("analysis-reports/{suite}"))
            .unwrap()
        {
            let path = format!("analysis-reports/{suite}/{name}");
            let value =
                quoin_store::parse_strict_json_str(&from.read(&path).unwrap().unwrap()).unwrap();
            to.publish(&path, &quoin_store::canonical_json_bytes(&value).unwrap())
                .unwrap();
        }
    }
}

#[trace("NFR-025-AC-3", "NFR-025-M-2")]
#[test]
fn every_evidence_record_reads_and_reserializes_byte_identically() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut from = DiskEvidence::new(first.path());
    populate(&mut from);
    from.write(
        &format!("experiments/{HISTORICAL_ID}.json"),
        HISTORICAL.as_bytes(),
    )
    .unwrap();

    let mut to = DiskEvidence::new(second.path());
    rewrite(&from, &mut to);

    let before = tree(first.path());
    // runs (two suites), scan, mock inspection, bindings, trust decision, two
    // experiments, operational record, customer artifact, scenario, projection.
    assert_eq!(before.len(), 12, "{:?}", before.keys());
    assert_eq!(tree(second.path()), before);
}
