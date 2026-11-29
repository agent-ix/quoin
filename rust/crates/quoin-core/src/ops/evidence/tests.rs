// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Unit tests for the `evidence` domain, over an in-memory store.
//!
//! Nothing here touches a disk. The host is a `MemoryEvidence` behind a
//! `RefCell`, which is the same seam `main.rs` fills with `DiskEvidence` — so
//! the refusal, mapping and payload paths are exercised without a temporary
//! directory, and the containment audit stays true of this file too.
//!
//! These are HANDLER tests. They cannot see a swapped match arm in
//! `dispatch.rs`, which is why every operation is ALSO driven by its wire
//! spelling through the real binary in `tests/tc_458_evidence_boundary.rs`
//! (the quoin#447 trap).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quoin_evidence::{EvidenceSource, MemoryEvidence};
use serde_json::json;

use super::*;

/// An evidence host over a store held in memory.
///
/// `store_root` answers a fixed absolute path rather than resolving one: the
/// property under test is that a store-relative path gets JOINED to whatever
/// the host reports, and a host that reported a real directory would let a
/// wrong join pass by accident.
struct TestHost {
    store: RefCell<MemoryEvidence>,
    root: PathBuf,
}

impl TestHost {
    fn new(store: MemoryEvidence) -> Self {
        Self {
            store: RefCell::new(store),
            root: PathBuf::from("/somewhere/spec/evidence"),
        }
    }

    fn empty() -> Self {
        Self::new(MemoryEvidence::new())
    }
}

impl EvidenceHost for TestHost {
    fn with_store(
        &self,
        _repo: &Path,
        action: &mut dyn FnMut(&mut dyn EvidenceSource) -> Result<serde_json::Value, CoreError>,
    ) -> Result<serde_json::Value, CoreError> {
        let mut store = self.store.borrow_mut();
        action(&mut *store)
    }

    fn store_root(&self, _repo: &Path) -> PathBuf {
        self.root.clone()
    }
}

/// A host that is never consulted. Handing one of these to an operation and
/// asserting the store is untouched is how "refused before the host" is
/// distinguished from "refused after doing the work".
struct RefusingHost;

impl EvidenceHost for RefusingHost {
    fn with_store(
        &self,
        _repo: &Path,
        _action: &mut dyn FnMut(&mut dyn EvidenceSource) -> Result<serde_json::Value, CoreError>,
    ) -> Result<serde_json::Value, CoreError> {
        panic!("the host was consulted; the bound did not refuse first");
    }

    fn store_root(&self, _repo: &Path) -> PathBuf {
        panic!("the host was consulted; the bound did not refuse first");
    }
}

fn run_record(suite: &str, timestamp: &str) -> String {
    json!({
        "schemaVersion": 1,
        "suite": suite,
        "tool": "vitest 1.0.0",
        "timestamp": timestamp,
        "entries": [{"symbol": "a", "outcome": "pass"}],
    })
    .to_string()
}

/// A string of `size` bytes that is still a legal JSON string value.
fn filler(size: usize) -> String {
    "x".repeat(size)
}

///
/// The facts the command layer needs before it can build any other request,
/// served from the crate rather than restated in TypeScript.
#[test]
fn store_facts_serves_the_constants_the_command_layer_would_otherwise_restate() {
    let response = store_facts(&json!({})).unwrap();
    let payload = response.payload;
    assert_eq!(payload["mutation_score_metric"], "mutation-score");
    assert_eq!(payload["store_schema_version"], 1);
    assert_eq!(payload["bindings_path"], "bindings.json");
    assert_eq!(payload["suites_path"], "suites.md");
    assert_eq!(payload["inspections_path"], "inspections.md");
    let families = payload["collected_families"].as_array().unwrap();
    assert_eq!(families.len(), 2, "{families:?}");
    let adapters = payload["adapter_names"].as_array().unwrap();
    assert!(adapters.iter().any(|name| name == "junit"), "{adapters:?}");
    assert!(payload["required_triggers"].is_array());
}

#[test]
fn store_facts_takes_no_arguments() {
    let error = store_facts(&json!({"repo": "/repo"})).unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.outcome().code(), 3);
}

///
/// The declared divergence: `quoin_evidence::store::gc` returns STORE-RELATIVE
/// paths because it names no host capability, and the retained `gc()` returned
/// absolute ones. The join is this module's, against the root the host reports.
#[test]
fn tc_458_gc_reports_absolute_paths_by_joining_the_store_root() {
    let store = MemoryEvidence::new()
        .with_file(
            "runs/alpha/2026-01-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-01-01T00:00:00Z"),
        )
        .with_file(
            "runs/alpha/2026-02-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-02-01T00:00:00Z"),
        );
    let host = TestHost::new(store);
    let capabilities = Capabilities::with_evidence(&host);

    let response = gc(
        &json!({"repo": "/somewhere", "dry_run": true}),
        &capabilities,
    )
    .unwrap();
    let deleted = response.payload["deleted"].as_array().unwrap();
    // Anti-vacuity: an empty list would pass any "every path is absolute" check.
    assert_eq!(deleted.len(), 1, "{deleted:?}");
    assert_eq!(
        deleted[0], "/somewhere/spec/evidence/runs/alpha/2026-01-01T00~3A00~3A00Z.json",
        "the store-relative path was reported without the root joined onto it"
    );
}

#[trace("FR-030-AC-23")]
#[test]
fn gc_reports_an_unreadable_record_as_skipped_with_an_absolute_path() {
    let store = MemoryEvidence::new()
        .with_file(
            "runs/alpha/2026-01-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-01-01T00:00:00Z"),
        )
        .with_file("runs/alpha/2026-02-01T00~3A00~3A00Z.json", "{ not json");
    let host = TestHost::new(store);
    let capabilities = Capabilities::with_evidence(&host);

    let response = gc(&json!({"repo": "/somewhere"}), &capabilities).unwrap();
    assert_eq!(response.payload["deleted"], json!([]));
    assert_eq!(
        response.payload["skipped"],
        json!(["/somewhere/spec/evidence/runs/alpha/2026-02-01T00~3A00~3A00Z.json"])
    );
}

#[test]
fn a_dry_run_gc_removes_nothing() {
    let store = MemoryEvidence::new()
        .with_file(
            "runs/alpha/2026-01-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-01-01T00:00:00Z"),
        )
        .with_file(
            "runs/alpha/2026-02-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-02-01T00:00:00Z"),
        );
    let host = TestHost::new(store);
    let capabilities = Capabilities::with_evidence(&host);

    gc(
        &json!({"repo": "/somewhere", "dry_run": true}),
        &capabilities,
    )
    .unwrap();
    assert_eq!(host.store.borrow().paths().len(), 2);

    gc(
        &json!({"repo": "/somewhere", "dry_run": false}),
        &capabilities,
    )
    .unwrap();
    // The surviving run, and the log naming the run gc retired.
    assert_eq!(
        host.store.borrow().paths(),
        vec![
            "retired/runs-alpha-2026-01-01T00~3A00~3A00Z.json",
            "runs/alpha/2026-02-01T00~3A00~3A00Z.json"
        ]
    );
}

///
/// The second declared divergence. The retained reader handed back a
/// structurally malformed record half-formed; typed deserialization refuses it,
/// skips it and NAMES it. The behaviour change is observable and reported.
#[test]
fn tc_458_a_malformed_record_is_skipped_and_named_rather_than_half_read() {
    let store = MemoryEvidence::new()
        .with_file(
            "runs/alpha/2026-01-01T00~3A00~3A00Z.json",
            run_record("alpha", "2026-01-01T00:00:00Z"),
        )
        .with_file(
            "runs/beta/cccccccccccc.json",
            r#"{"schemaVersion":1,"suite":"beta"}"#,
        );
    let host = TestHost::new(store);
    let capabilities = Capabilities::with_evidence(&host);

    let response = audit_inputs(&json!({"repo": "/somewhere"}), &capabilities).unwrap();
    let skipped = response.payload["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(
        skipped[0].as_str().unwrap().contains("beta"),
        "skipped: {skipped:?}"
    );
    // And the readable record is still there: skipping one is not refusing all.
    let runs = response.payload["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["suite"], "alpha");
}

///
/// One subprocess answers everything the pure auditor reads, including the two
/// questions it would otherwise ask inside per-obligation loops.
#[test]
fn audit_inputs_answers_vacuity_and_independence_alongside_the_records() {
    let scan = json!({
        "schemaVersion": 1,
        "suite": "scan-suite",
        "tool": "semgrep",
        "timestamp": "2026-01-01T00:00:00Z",
        "rulesEvaluated": 0,
        "findings": [],
    })
    .to_string();
    let host = TestHost::new(
        MemoryEvidence::new().with_file("scans/scan-suite/2026-01-01T00~3A00~3A00Z.json", scan),
    );
    let capabilities = Capabilities::with_evidence(&host);

    let response = audit_inputs(&json!({"repo": "/somewhere"}), &capabilities).unwrap();
    let vacuous = response.payload["vacuous_scan_suites"].as_array().unwrap();
    assert_eq!(vacuous.len(), 1, "{vacuous:?}");
    assert_eq!(vacuous[0], "scan-suite");
    assert_eq!(
        response.payload["independence"].as_array().unwrap().len(),
        0
    );
}

#[test]
fn an_unknown_adapter_is_a_caller_mistake_not_a_refusal() {
    let error = parse_results(&json!({"text": "{}", "adapter": "nosuch"})).unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.outcome().code(), 3);
    assert_eq!(error.context["evidence_code"], "QE-E002");
    assert_eq!(error.context["op"], "evidence.parse_results");
}

#[test]
fn a_store_that_cannot_be_read_is_refused_not_reported_as_empty() {
    let host = TestHost::new(MemoryEvidence::new().with_file("bindings.json", "<<<<<<< HEAD"));
    let capabilities = Capabilities::with_evidence(&host);
    let error = audit_inputs(&json!({"repo": "/somewhere"}), &capabilities).unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.outcome().code(), 2);
    assert_eq!(error.context["evidence_code"], "QE-E003");
}

///
/// A missing host is this build's fault, not the caller's: Internal (4), never
/// Refused (2). Every host-taking operation is driven, because the mapping is
/// per-operation code.
#[test]
fn an_operation_dispatched_without_a_host_is_an_internal_fault_not_a_refusal() {
    let none = Capabilities::none();
    let binding = json!({
        "schemaVersion": "clause-binding-v1",
        "clauseSet": {"authority": "quire", "id": "spec", "version": "1"},
        "context": {},
        "clauses": []
    });
    let cases: Vec<(&str, Result<Response, CoreError>)> = vec![
        ("evidence.gc", gc(&json!({"repo": "/r"}), &none)),
        (
            "evidence.record",
            record(
                &json!({"repo": "/r", "suite": "s", "tool": "junit", "timestamp": "t", "results": "<testsuite/>"}),
                &none,
            ),
        ),
        (
            "evidence.trust_assessments",
            trust_assessments(&json!({"repo": "/r"}), &none),
        ),
        (
            "evidence.inspect_mocks",
            inspect_mocks(
                &json!({"repo": "/r", "suite": "s", "tool": "t", "timestamp": "ts"}),
                &none,
            ),
        ),
        (
            "evidence.audit_inputs",
            audit_inputs(&json!({"repo": "/r"}), &none),
        ),
        (
            "evidence.record_experiment",
            record_experiment(&json!({"repo": "/r", "document": {}}), &none),
        ),
        (
            "evidence.record_operational",
            record_operational(&json!({"repo": "/r", "document": {}}), &none),
        ),
        (
            "evidence.record_discharge",
            record_discharge(
                &json!({"repo": "/r", "binding": binding, "facts": []}),
                &none,
            ),
        ),
        (
            "evidence.inward_completeness",
            inward_completeness(
                &json!({"repo": "/r", "binding": binding, "asOf": "2026-01-01T00:00:00Z"}),
                &none,
            ),
        ),
        (
            "evidence.discharge_report",
            discharge_report(
                &json!({"repo": "/r", "binding": binding, "asOf": "2026-01-01T00:00:00Z"}),
                &none,
            ),
        ),
        (
            "evidence.requirements_matrix",
            requirements_matrix(
                &json!({"repo": "/r", "binding": binding, "asOf": "2026-01-01T00:00:00Z"}),
                &none,
            ),
        ),
        (
            "evidence.record_scenario",
            record_scenario(&json!({"repo": "/r", "document": {}}), &none),
        ),
    ];
    for (op, outcome) in cases {
        let error = outcome.unwrap_err();
        assert_eq!(error.code, CoreErrorCode::Io, "{op}");
        assert_eq!(error.outcome().code(), 4, "{op}");
        assert_eq!(error.context["op"], op);
    }
}

///
/// Every bound refuses BEFORE the host is consulted. The host panics if it is
/// reached, so a bound applied after the store was opened fails here rather
/// than passing with a remark.
#[test]
fn tc_412_each_bound_refuses_before_the_host_is_consulted() {
    let host = RefusingHost;
    let capabilities = Capabilities::with_evidence(&host);
    let cases: Vec<(&str, usize, Result<Response, CoreError>)> = vec![
        (
            "evidence.gc",
            MAX_GC_BYTES,
            gc(&json!({"repo": filler(MAX_GC_BYTES)}), &capabilities),
        ),
        (
            "evidence.trust_assessments",
            MAX_TRUST_ASSESSMENTS_BYTES,
            trust_assessments(
                &json!({"repo": filler(MAX_TRUST_ASSESSMENTS_BYTES)}),
                &capabilities,
            ),
        ),
        (
            "evidence.inspect_mocks",
            MAX_INSPECT_MOCKS_BYTES,
            inspect_mocks(
                &json!({"repo": filler(MAX_INSPECT_MOCKS_BYTES)}),
                &capabilities,
            ),
        ),
        (
            "evidence.audit_inputs",
            MAX_AUDIT_INPUTS_BYTES,
            audit_inputs(
                &json!({"repo": filler(MAX_AUDIT_INPUTS_BYTES)}),
                &capabilities,
            ),
        ),
        (
            "evidence.record_discharge",
            MAX_DISCHARGE_BYTES,
            record_discharge(&json!({"repo": filler(MAX_DISCHARGE_BYTES)}), &capabilities),
        ),
        (
            "evidence.inward_completeness",
            MAX_DISCHARGE_BYTES,
            inward_completeness(&json!({"repo": filler(MAX_DISCHARGE_BYTES)}), &capabilities),
        ),
        (
            "evidence.discharge_report",
            MAX_DISCHARGE_BYTES,
            discharge_report(&json!({"repo": filler(MAX_DISCHARGE_BYTES)}), &capabilities),
        ),
        (
            "evidence.requirements_matrix",
            MAX_DISCHARGE_BYTES,
            requirements_matrix(&json!({"repo": filler(MAX_DISCHARGE_BYTES)}), &capabilities),
        ),
        (
            "evidence.record_customer_artifact",
            MAX_CUSTOMER_ARTIFACT_BYTES,
            record_customer_artifact(
                &json!({"repo": filler(MAX_CUSTOMER_ARTIFACT_BYTES)}),
                &capabilities,
            ),
        ),
        (
            "evidence.record_scenario",
            MAX_SCENARIO_RECORD_BYTES,
            record_scenario(
                &json!({"repo": filler(MAX_SCENARIO_RECORD_BYTES)}),
                &capabilities,
            ),
        ),
    ];
    for (op, limit, outcome) in cases {
        let error = outcome.unwrap_err();
        assert_eq!(error.code, CoreErrorCode::Refused, "{op}");
        assert_eq!(error.outcome().code(), 2, "{op}");
        assert_eq!(error.context["op"], op);
        assert_eq!(error.context["limit_bytes"], limit.to_string(), "{op}");
    }
}

///
/// A scalar field is measured on its own, so a field that fits inside the
/// request's ceiling but is absurd on its own is still refused before any work.
#[test]
fn an_oversized_scalar_is_refused_before_the_host_is_consulted() {
    let host = RefusingHost;
    let capabilities = Capabilities::with_evidence(&host);
    let error = audit_inputs(
        &json!({"repo": filler(MAX_SCALAR_BYTES + 1)}),
        &capabilities,
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.context["field"], "repo");
    assert_eq!(error.context["limit_bytes"], MAX_SCALAR_BYTES.to_string());
}

#[test]
fn a_run_shaped_record_writes_a_run_and_a_finding_shaped_one_writes_a_scan() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);

    let response = record(
        &json!({
            "repo": "/somewhere",
            "suite": "unit",
            "tool": "vitest 1.0.0",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "junit",
            "results": r#"<testsuite name="unit"><testcase name="works"/></testsuite>"#,
        }),
        &capabilities,
    )
    .unwrap();
    assert!(
        response.payload.get("run_path").is_some(),
        "{:?}",
        response.payload
    );

    let response = record(
        &json!({
            "repo": "/somewhere",
            "suite": "scan",
            "tool": "sarif",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "sarif",
            "results": json!({
                "version": "2.1.0",
                "runs": [{
                    "tool": {"driver": {"name": "sarif", "rules": [{"id": "R1"}]}},
                    "results": [],
                }],
            })
            .to_string(),
        }),
        &capabilities,
    )
    .unwrap();
    assert!(
        response.payload.get("scan_path").is_some(),
        "a finding-shaped adapter fell through to the run path: {:?}",
        response.payload
    );
}

/// The audit-script format carries no tool identity, so a scan is recorded
/// under whichever claimed tool the suite declares, not refused as another
/// tool's output.
#[trace("FR-036-AC-9")]
#[test]
fn tc_2900_an_audit_script_scan_records_under_each_tool_it_claims() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    // One timestamp each: a record at an occupied key is refused, not replaced.
    for (second, (tool, adapter)) in [
        ("audit-static", None),
        ("import-linter 2.0", None),
        ("audit-static", Some("audit-script")),
        ("audit-script", Some("audit-script")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut request = json!({
            "repo": "/somewhere",
            "suite": "audit",
            "tool": tool,
            "timestamp": format!("2026-01-01T00:00:0{second}Z"),
            "results": "check_a: OK\ncheck_b: FAIL - bad (FR-001-AC-1)\n",
        });
        if let Some(adapter) = adapter {
            request["adapter"] = json!(adapter);
        }
        let response = record(&request, &capabilities).unwrap();
        assert!(
            response.payload.get("scan_path").is_some(),
            "--tool {tool} --adapter {adapter:?}: {:?}",
            response.payload
        );
    }
}

#[test]
fn a_policy_naming_an_underived_obligation_is_refused_with_its_own_code() {
    let policy = json!({
        "schemaVersion": 1,
        "profile": "AP-001",
        "requirements": [{
            "id": "IR-1",
            "obligation": "FR-999-AC-1",
            "dimensions": ["actor"],
            "rationale": "because",
        }],
    })
    .to_string();
    let error =
        parse_policy(&json!({"text": policy, "known_obligations": ["FR-1-AC-1"]})).unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.context["evidence_code"], "QE-E007");
}

///
/// The assurance family and its wire spelling round trip, both ways.
///
/// An anti-vacuity floor on the census: two DISTINCT spellings, and neither is
/// accepted for the other. A table that answered one spelling for both
/// variants would satisfy `from_op(f.op()) == Some(f)` for whichever it named
/// and fail here.
#[test]
fn tc_458_the_assurance_family_round_trips_through_its_wire_spelling() {
    use super::records::AssuranceFamily;

    let families = [AssuranceFamily::Experiment, AssuranceFamily::Operational];
    for family in families {
        assert_eq!(AssuranceFamily::from_op(family.op()), Some(family));
    }
    assert_eq!(families[0].op(), "evidence.record_experiment");
    assert_eq!(families[1].op(), "evidence.record_operational");
    assert_ne!(families[0].op(), families[1].op());
    assert_eq!(AssuranceFamily::from_op("evidence.record"), None);
}

/// A pack that passes the pack check but fails to load when its sets are
/// evaluated is refused with the refusal status, naming the set and the load
/// error, and nothing is read from the store (FR-140-AC-8).
#[trace("FR-140-AC-8")]
#[test]
fn tc_1488_101_a_pack_that_fails_to_load_after_the_pack_check_is_refused_whole() {
    use crate::capabilities::Capabilities;
    use crate::error::CoreErrorCode;
    use crate::ops::modules::FakeHost;

    let mut modules = FakeHost::with_module("alpha");
    modules.packs = vec![("alpha", Ok(true))];
    modules.evaluation_error = Some("example.invalid/rules@2: malformed clause");
    let capabilities = Capabilities {
        modules: Some(&modules),
        evidence: Some(&RefusingHost),
        ..Capabilities::none()
    };
    let error = pack_matrix(
        &json!({"pack": "alpha", "repo": "/r", "asOf": "2026-08-15T00:00:00Z"}),
        &capabilities,
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.outcome().code(), 2);
    let message = error.to_string();
    assert!(message.contains("example.invalid/rules@2"), "{message}");
    assert!(message.contains("alpha"), "{message}");
    assert!(!message.contains("SENTINEL"), "{message}");
}

const SYFT_LICENCES: &str =
    include_str!("../../../../quoin-evidence/tests/fixtures/licence-npm.syft.cdx.json");
const LICENCE_POLICY: &str = "format: licence-policy-v1\nallow: [MIT]\ndeny: [GPL-3.0-only]\nban:\n  - purl: pkg:npm/fx-vale\n";

fn licence_request(policy: Option<&str>, adapter: &str) -> serde_json::Value {
    let mut request = json!({
        "repo": "/somewhere",
        "suite": "SUITE-LIC",
        "tool": "licence-policy",
        "timestamp": "2026-01-01T00:00:00Z",
        "adapter": adapter,
        "results": SYFT_LICENCES,
    });
    if let Some(policy) = policy {
        request["policy"] = json!(policy);
    }
    request
}

fn stored_paths(host: &TestHost) -> Vec<String> {
    host.store
        .borrow()
        .paths()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The licence-policy adapter writes one scan under `scans/` and nothing under
/// `runs/`, and the stored scan lists every component it evaluated and the
/// policy's entries.
#[trace("FR-150-AC-1", "FR-150-AC-15")]
#[test]
fn tc_1671_030_licence_policy_records_one_scan_and_no_run() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    let response = record(
        &licence_request(Some(LICENCE_POLICY), "licence-policy"),
        &capabilities,
    )
    .unwrap();
    assert_eq!(response.payload["kind"], "scan");
    assert_eq!(response.payload["rules_evaluated"], 5);
    let rules: Vec<&str> = response.payload["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["ruleId"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        [
            "licence-denied",
            "licence-unknown",
            "licence-not-allowed",
            "licence-unknown",
            "package-banned"
        ]
    );
    let paths = stored_paths(&host);
    assert!(paths.iter().any(|p| p.contains("scans/")), "{paths:?}");
    assert!(!paths.iter().any(|p| p.contains("runs/")), "{paths:?}");
    let scan_path = paths.iter().find(|p| p.contains("scans/")).unwrap();
    let stored = host.store.borrow().read(scan_path).unwrap().unwrap();
    let stored: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored["evaluated"].as_array().unwrap().len(), 5);
    assert_eq!(stored["evaluated"][0], "pkg:npm/fx-ember@0.4.1");
    assert!(stored["ruleset"].as_str().unwrap().contains("GPL-3.0-only"));
}

/// A missing policy, an invalid one and an unreadable SBOM each refuse, name the
/// reason and write nothing.
#[trace("FR-150-AC-6", "FR-150-AC-7", "FR-150-AC-8")]
#[test]
fn tc_1671_031_a_refused_input_writes_no_record() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    let missing = record(&licence_request(None, "licence-policy"), &capabilities).unwrap_err();
    assert!(missing.message.contains("--policy"), "{}", missing.message);
    let invalid = record(
        &licence_request(
            Some("format: licence-policy-v1\nallow: []\n"),
            "licence-policy",
        ),
        &capabilities,
    )
    .unwrap_err();
    assert!(
        invalid.message.contains("`allow` is required"),
        "{}",
        invalid.message
    );
    let mut not_an_sbom = licence_request(Some(LICENCE_POLICY), "licence-policy");
    not_an_sbom["results"] = json!(r#"{"hello":"world"}"#);
    let refused = record(&not_an_sbom, &capabilities).unwrap_err();
    assert!(
        refused.message.contains("neither a CycloneDX"),
        "{}",
        refused.message
    );
    assert_eq!(stored_paths(&host), [] as [std::string::String; 0]);
}

/// `--policy` on the sbom, a finding-shaped scanner or any other run adapter is
/// refused with an error naming the adapter, and nothing is recorded.
#[trace("FR-150-AC-13")]
#[test]
fn tc_1671_032_policy_on_any_other_adapter_is_refused() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    for adapter in ["sbom", "cargo-deny", "cargo-audit", "junit", "sarif"] {
        let mut request = licence_request(Some(LICENCE_POLICY), adapter);
        request["tool"] = json!(adapter);
        let error = record(&request, &capabilities).unwrap_err();
        assert!(
            error.message.contains(adapter) && error.message.contains("--policy"),
            "{adapter}: {}",
            error.message
        );
    }
    assert_eq!(stored_paths(&host), [] as [std::string::String; 0]);
}

fn discharge_binding() -> serde_json::Value {
    json!({
        "schemaVersion": "clause-binding-v1",
        "clauseSet": {"authority": "example.invalid", "id": "rules", "version": "1"},
        "context": {},
        "clauses": [{"clauseId": "C-1", "force": "mandatory", "outcome": "binding",
                     "reasons": [], "expectedOutputs": []}],
    })
}

fn run_fact(reference: &str) -> serde_json::Value {
    json!({
        "kind": "direct", "clauseId": "C-1", "evidenceRefs": [reference],
        "attestation": {"attestedBy": "alice", "authority": "lead",
                        "attestedAt": "2026-08-01T00:00:00Z",
                        "expiresAt": "2026-09-01T00:00:00Z"},
    })
}

/// An installed module declaring the clause set of [`discharge_binding`]:
/// `C-1` expects nothing and needs no approval.
fn module_declaring_the_rules() -> crate::ops::modules::FakeHost {
    let mut modules = crate::ops::modules::FakeHost::with_module("rules-pack");
    modules.policies = vec![(
        quoin_quire::ClauseSetRef {
            authority: quoin_quire::ClauseSetAuthority::new("example.invalid").unwrap(),
            id: quoin_quire::ClauseSetId::new("rules").unwrap(),
            version: quoin_quire::ClauseSetVersion::new("1").unwrap(),
        },
        quoin_quire_types::SetPolicy::from([(
            "C-1".to_owned(),
            quoin_quire_types::ClausePolicy::default(),
        )]),
    )];
    modules
}

fn store_with_run() -> TestHost {
    let mut store = MemoryEvidence::new();
    store.write("runs/SUITE-1/one.json", b"{}").unwrap();
    TestHost::new(store)
}

/// `--facts` beside `--repo`: the request's facts are the facts, the stored
/// ones are ignored, and the store resolves what they cite.
#[trace("FR-211-AC-1", "FR-211-AC-14", "FR-211-AC-21")]
#[test]
fn a_report_from_supplied_facts_resolves_their_refs_against_the_store() {
    let host = store_with_run();
    let modules = module_declaring_the_rules();
    let capabilities = Capabilities {
        evidence: Some(&host),
        modules: Some(&modules),
        ..Capabilities::none()
    };
    let report = |facts: serde_json::Value| {
        discharge_report(
            &json!({"repo": "/r", "binding": discharge_binding(),
                    "asOf": "2026-08-15T00:00:00Z", "facts": facts}),
            &capabilities,
        )
        .unwrap()
        .payload
    };
    let held = report(json!([run_fact("evidence://runs/SUITE-1/one")]));
    assert_eq!(held["binding"]["direct"][0]["clauseId"], "C-1");

    let missing = report(json!([run_fact("evidence://runs/SUITE-1/gone")]));
    assert_eq!(
        missing["binding"]["direct"].as_array().unwrap().as_slice(),
        [] as [serde_json::Value; 0]
    );
    let reason = missing["binding"]["open"][0]["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("unresolved: evidence://runs/SUITE-1/gone"),
        "{reason}"
    );

    let none = report(json!([]));
    assert_eq!(none["binding"]["open"][0]["reason"], "no discharge fact");
}

/// The pack matrix judges each set by the selected module's own approval
/// policy: a recorded direct fact with no `approvalRef` is compliant while the
/// clause needs no approval, and stops being so once the selected module
/// declares an approval role for it.
#[trace("FR-140-AC-3", "FR-208-AC-1")]
#[test]
fn the_pack_matrix_applies_the_selected_modules_approval_policy() {
    let host = store_with_run();
    let mut modules = module_declaring_the_rules();
    modules.bindings = vec![serde_json::from_value(discharge_binding()).unwrap()];
    record_discharge(
        &json!({"repo": "/r", "binding": discharge_binding(),
                "facts": [run_fact("evidence://runs/SUITE-1/one")]}),
        &Capabilities {
            evidence: Some(&host),
            modules: Some(&modules),
            ..Capabilities::none()
        },
    )
    .unwrap();

    let row = |modules: &crate::ops::modules::FakeHost| {
        let capabilities = Capabilities {
            evidence: Some(&host),
            modules: Some(modules),
            ..Capabilities::none()
        };
        pack_matrix(
            &json!({"pack": "rules-pack", "repo": "/r", "asOf": "2026-08-15T00:00:00Z"}),
            &capabilities,
        )
        .unwrap()
        .payload["report"]["matrices"][0]["rows"][0]
            .clone()
    };
    assert_eq!(row(&modules)["compliance"], "compliant");

    modules.policies[0].1.get_mut("C-1").unwrap().approval_roles =
        vec!["privacy-officer".to_owned()];
    let unapproved = row(&modules);
    assert_eq!(unapproved["compliance"], "undischarged", "{unapproved}");
}

/// The discharge request bound is 8 MiB, written here as a number so that a
/// change to the constant is seen: a request of exactly that size passes the
/// bound and is judged on its content, and one byte more is refused.
#[test]
fn the_discharge_request_bound_is_eight_mebibytes_inclusive() {
    const LIMIT: usize = 8_388_608;
    let envelope = serde_json::to_vec(&json!({"fact": ""})).unwrap().len();
    let sized = |bytes: usize| approval_subject(&json!({"fact": filler(bytes - envelope)}));

    let at_limit = sized(LIMIT).unwrap_err();
    assert_eq!(
        at_limit.code,
        CoreErrorCode::BadRequest,
        "{}",
        at_limit.message
    );

    let over = sized(LIMIT + 1).unwrap_err();
    assert_eq!(over.code, CoreErrorCode::Refused);
    assert_eq!(over.context["limit_bytes"], "8388608");
    assert_eq!(over.context["observed_bytes"], "8388609");
}

/// A list holding one fact whose ref does not resolve is refused whole and
/// nothing is written.
#[trace("FR-211-AC-15")]
#[test]
fn record_discharge_refuses_the_whole_list_when_a_ref_does_not_resolve() {
    let host = store_with_run();
    let modules = module_declaring_the_rules();
    let capabilities = Capabilities {
        evidence: Some(&host),
        modules: Some(&modules),
        ..Capabilities::none()
    };
    let error = record_discharge(
        &json!({"repo": "/r", "binding": discharge_binding(),
                "facts": [run_fact("evidence://runs/SUITE-1/gone")]}),
        &capabilities,
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.context["refusal"], "discharge-facts-failed");
    assert!(error.to_string().contains("C-1: unresolved"), "{error}");
    assert_eq!(
        host.store.borrow().list_directories("discharge").unwrap(),
        [] as [std::string::String; 0]
    );

    let written = record_discharge(
        &json!({"repo": "/r", "binding": discharge_binding(),
                "facts": [run_fact("evidence://runs/SUITE-1/one")]}),
        &capabilities,
    )
    .unwrap();
    assert_eq!(written.payload["recorded"][0]["clauseId"], "C-1");
}

/// Verification inputs without an approval host, or with a relative path, are
/// refused rather than ignored.
#[trace("FR-211-AC-11")]
#[test]
fn approval_inputs_are_validated_and_never_silently_dropped() {
    let host = store_with_run();
    let capabilities = Capabilities::with_evidence(&host);
    let request = |approval: serde_json::Value| {
        discharge_report(
            &json!({"repo": "/r", "binding": discharge_binding(),
                    "asOf": "2026-08-15T00:00:00Z", "approval": approval}),
            &capabilities,
        )
        .unwrap_err()
    };
    let relative = request(json!({"engineeringAssurance": "ea", "allowedSigners": "/s"}));
    assert_eq!(relative.code, CoreErrorCode::BadRequest);
    let ungranted = request(json!({"engineeringAssurance": "/ea", "allowedSigners": "/s"}));
    assert_eq!(ungranted.code, CoreErrorCode::Io);
}

/// The subject a person signs: record id and the RFC 8785 digest of the fact
/// without its `approvalRef`.
#[trace("FR-211-AC-17", "FR-211-AC-18")]
#[test]
fn approval_subject_names_the_record_and_refuses_what_it_cannot_name() {
    let mut fact = run_fact("evidence://runs/SUITE-1/one");
    let plain = approval_subject(&json!({"binding": discharge_binding(), "fact": fact}))
        .unwrap()
        .payload;
    assert_eq!(plain["record_id"], "example.invalid/rules/1/C-1");
    fact["approvalRef"] = "tag-1".into();
    let tagged = approval_subject(&json!({"binding": discharge_binding(), "fact": fact}))
        .unwrap()
        .payload;
    assert_eq!(tagged["record_digest"], plain["record_digest"]);

    let mut absent = run_fact("evidence://runs/SUITE-1/one");
    absent["clauseId"] = "C-9".into();
    for bad in [absent, json!({"kind": "direct"})] {
        let error =
            approval_subject(&json!({"binding": discharge_binding(), "fact": bad})).unwrap_err();
        assert_eq!(error.code, CoreErrorCode::BadRequest);
    }
}
