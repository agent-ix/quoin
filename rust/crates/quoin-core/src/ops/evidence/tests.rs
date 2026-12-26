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
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quoin_evidence::types::{NotKnownReason, RunSource};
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

    /// A host whose registry declares the suites these tests record.
    fn empty() -> Self {
        Self::new(registry(&[
            "unit",
            "scan",
            "audit",
            "access-log",
            "SUITE-LIC",
        ]))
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

    fn read_source(&self, _: &Path, _: &BTreeSet<String>, _: u64) -> RunSource {
        RunSource::NotKnown {
            reason: NotKnownReason::NotAGitRepository,
        }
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

    fn read_source(&self, _: &Path, _: &BTreeSet<String>, _: u64) -> RunSource {
        panic!("the host was consulted; the bound did not refuse first");
    }
}

/// A store whose suite registry declares `suites`.
fn registry(suites: &[&str]) -> MemoryEvidence {
    let rows = suites.join(" |\n| ");
    MemoryEvidence::new().with_file(
        "suites.md",
        format!("## Suites\n\n| ID |\n|----|\n| {rows} |\n"),
    )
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
    assert_eq!(families.len(), 3, "{families:?}");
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
    let store = registry(&["alpha", "beta"])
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
/// Refused (2). Every core-owned host-taking operation is driven, because the
/// mapping is per-operation code.
#[test]
fn an_operation_dispatched_without_a_host_is_an_internal_fault_not_a_refusal() {
    let none = Capabilities::none();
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
/// Every core-owned evidence bound refuses BEFORE the host is consulted. The
/// host panics if it is reached, so a bound applied after the store was opened
/// fails here rather than passing with a remark.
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
        .filter(|path| *path != "suites.md")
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

const FSL_LOG: &str = concat!(
    r#"{"observation":{"sample":{"kind":{"integer":"0"},"actor":{"kind":"string","text":"u1"},"item":{"kind":"string","text":"r1"},"action":{"kind":"string","text":"read"},"classification":{"kind":"string","text":"health"}}},"stamp":"0"}"#,
    "\n{\"end\":true}\n"
);
const FSL_SUMMARY: &str = r#"{"clauses":[{"basis":"closed-scope","category":"success","clause":"Audited","disposition":{"category":"success","stage":"evaluate","temporal":{"kind":"holds"},"truth":true},"settled":true,"settlement":{"basis":"closed-scope","horizon":"0","position":"0","step":"1","trigger":"decided"}}],"format":"filament.monitor-summary/1","records":2,"refused":0}"#;

fn fsl_request(tool: &str, results: &str, log: &str) -> serde_json::Value {
    json!({
        "repo": "/somewhere",
        "suite": "access-log",
        "tool": tool,
        "timestamp": "2026-12-22T00:00:00Z",
        "adapter": "fsl-monitor",
        "results": results,
        "log": log,
    })
}

/// Record a valid run, then each `(output, log, diagnostic)` row. The refusal
/// carries the adapter's error code and leaves the store as it was.
fn assert_refusals_leave_the_store_unchanged(rows: &[(String, String, &str)]) {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    let tool = "fsl monitor 0.3.1";
    record(&fsl_request(tool, FSL_SUMMARY, FSL_LOG), &capabilities).unwrap();
    let before = host.store.borrow().clone();
    for (results, log, diagnostic) in rows {
        let error = record(&fsl_request(tool, results, log), &capabilities).unwrap_err();
        assert!(
            error.message.contains(diagnostic),
            "{diagnostic}: {}",
            error.message
        );
        assert_eq!(
            error.context.get("evidence_code").map(String::as_str),
            Some("QE-E001"),
            "{diagnostic}"
        );
        assert_eq!(*host.store.borrow(), before, "{diagnostic}");
    }
}

/// Replace one part of a valid text that must hold it.
fn spoiled(valid: &str, from: &str, to: &str) -> String {
    assert!(valid.contains(from), "{from}");
    valid.replacen(from, to, 1)
}

#[trace("FR-277-AC-5", "FR-277-AC-8")]
#[test]
fn tc_fr277_a_refused_monitor_output_leaves_the_store_unchanged() {
    let output = |text: &str, diagnostic| (text.to_owned(), FSL_LOG.to_owned(), diagnostic);
    let summary =
        |from: &str, to: &str, diagnostic| output(&spoiled(FSL_SUMMARY, from, to), diagnostic);
    let settlement = r#""settlement":{"basis":"closed-scope","horizon":"0","position":"0","step":"1","trigger":"decided"}"#;
    let clause = FSL_SUMMARY
        .strip_prefix(r#"{"clauses":["#)
        .and_then(|rest| rest.split_once(r#"],"format""#))
        .unwrap()
        .0;
    assert_refusals_leave_the_store_unchanged(&[
        output("", "final output line is not"),
        output(
            r#"{"format":"filament.monitor-event/1","record":0}"#,
            "final output line is not",
        ),
        output(
            r#"{"category":"refusal","format":"filament-outcome/1","items":[]}"#,
            "final output line is not",
        ),
        output(
            &format!("{{}}\n{FSL_SUMMARY}"),
            "before the final output line",
        ),
        summary(r#""refused":0}"#, r#""refused":0"#, "is not JSON"),
        summary(
            r#""refused":0"#,
            r#""refused":0,"items":[]"#,
            "unknown member \"items\"",
        ),
        summary(
            r#""refused":0"#,
            r#""refused":0,"registry":[]"#,
            "unknown member \"registry\"",
        ),
        summary(r#""refused":0"#, r#""refused":1"#, "refused is not 0"),
        summary(r#""records":2"#, r#""records":3"#, "line count 2"),
        summary(
            r#""records":2"#,
            r#""records":2,"records":2"#,
            "duplicate object name",
        ),
        summary(
            clause,
            &format!("{clause},{clause}"),
            "repeats clause name \"Audited\"",
        ),
        summary(r#""stage":"evaluate","#, "", "has no stage"),
        summary(
            r#""disposition":{"category":"success""#,
            r#""disposition":{"category":"violation""#,
            "differs from its disposition",
        ),
        summary(r#""position":"0""#, r#""position":"first""#, "not decimal"),
        summary(
            r#""trigger":"decided""#,
            r#""trigger":"finish""#,
            "settlement has unknown member",
        ),
        summary(
            settlement,
            r#""settlement":{"step":"1","trigger":"finish"}"#,
            "settled flag disagrees",
        ),
    ]);
}

#[trace("FR-277-AC-5")]
#[test]
fn tc_fr277_a_refused_observation_log_leaves_the_store_unchanged() {
    let log = |from: &str, to: &str, diagnostic| {
        (
            FSL_SUMMARY.to_owned(),
            spoiled(FSL_LOG, from, to),
            diagnostic,
        )
    };
    let end = "{\"end\":true}\n";
    assert_refusals_leave_the_store_unchanged(&[
        log(end, "", "must end with one"),
        log(end, &end.repeat(2), "line 2 has unknown member \"end\""),
        log(
            end,
            &format!("{end}{{\"checkpoint\":\"rel.json\"}}\n"),
            "must end with one",
        ),
        log(
            end,
            &format!("{{\"checkpoint\":\"rel.json\"}}\n{end}"),
            "line 2 has unknown member \"checkpoint\"",
        ),
        log(r#","stamp":"0"}"#, "", "line 1 is not JSON"),
        log(
            r#""stamp":"0""#,
            r#""stamp":"0","stamp":"0""#,
            "duplicate object name",
        ),
        log(
            r#""text":"u1""#,
            r#""text":"u1","text":"u2""#,
            "duplicate object name",
        ),
        log(r#""stamp":"0""#, r#""stamp":"1""#, "stamp is not 0"),
        log(
            r#"{"integer":"0"}"#,
            r#"{"integer":"0","unit":"s"}"#,
            "unknown member \"unit\"",
        ),
        log(
            r#""action":{"kind":"string","text":"read"},"#,
            "",
            "lacks one of kind, actor, item, action",
        ),
        log(
            r#""text":"health""#,
            r#""text":"Health""#,
            "line 1 classification \"Health\"",
        ),
        log(
            r#""text":"health""#,
            r#""text":"HEALTH""#,
            "line 1 classification \"HEALTH\"",
        ),
        log(
            r#""text":"health""#,
            r#""text":"health,financial""#,
            "line 1 classification \"health,financial\"",
        ),
    ]);
}

/// A monitor run is recorded under the exact version FSL prints, and only with
/// the log it read; no other adapter takes a log.
#[trace("FR-277-AC-7")]
#[test]
fn tc_fr277_monitor_recording_requires_its_exact_tool_and_log() {
    let host = TestHost::empty();
    let capabilities = Capabilities::with_evidence(&host);
    for tool in [
        "fsl monitor",
        "fsl monitor v0.3.1",
        "fsl monitor latest",
        "fsl 0.3.1",
    ] {
        let error = record(&fsl_request(tool, FSL_SUMMARY, FSL_LOG), &capabilities).unwrap_err();
        assert_eq!(error.code, CoreErrorCode::Refused, "{tool}");
        assert!(error.message.contains("exact semantic version"), "{tool}");
    }
    let mut without_log = fsl_request("fsl monitor 0.3.1", FSL_SUMMARY, FSL_LOG);
    without_log["log"] = json!(null);
    let error = record(&without_log, &capabilities).unwrap_err();
    assert!(
        error.message.contains("--log is required"),
        "{}",
        error.message
    );
    for adapter in ["sbom", "sarif"] {
        let mut request = fsl_request("other 1.0.0", "{}", FSL_LOG);
        request["adapter"] = json!(adapter);
        let error = record(&request, &capabilities).unwrap_err();
        assert!(
            error.message.contains("--log applies only to"),
            "{adapter}: {}",
            error.message
        );
    }
    assert_eq!(stored_paths(&host), [] as [std::string::String; 0]);
}

/// The history keeps the latest failure and pass of a symbol that failed, drops
/// the symbols that never did, and answers nothing for a suite with an
/// unreadable run.
#[trace("FR-032-AC-28")]
#[test]
fn audit_inputs_serve_the_history_of_failed_symbols() {
    let run = |suite: &str, timestamp: &str, outcome: &str| {
        json!({
            "schemaVersion": 1, "suite": suite, "tool": "runner 1", "timestamp": timestamp,
            "entries": [
                {"symbol": "t::a", "outcome": outcome, "traceIds": ["FR-001-AC-1"], "score": 0.5},
                {"symbol": "t::b", "outcome": "pass"}
            ]
        })
        .to_string()
    };
    let first = "2026-01-01T00:00:00Z";
    let second = "2026-02-01T00:00:00Z";
    let third = "2026-03-01T00:00:00Z";
    let store = registry(&["alpha", "beta", "gamma"])
        .with_file(
            "runs/alpha/2026-01-01T00~3A00~3A00Z.json",
            run("alpha", first, "fail"),
        )
        .with_file(
            "runs/alpha/2026-02-01T00~3A00~3A00Z.json",
            run("alpha", second, "pass"),
        )
        .with_file(
            "runs/alpha/2026-03-01T00~3A00~3A00Z.json",
            run("alpha", third, "pass"),
        )
        .with_file(
            "runs/beta/2026-01-01T00~3A00~3A00Z.json",
            run("beta", first, "error"),
        )
        .with_file("runs/beta/2026-02-01T00~3A00~3A00Z.json", "{ not json")
        .with_file(
            "runs/gamma/2026-01-01T00~3A00~3A00Z.json",
            run("gamma", first, "pass"),
        );
    let host = TestHost::new(store);
    let capabilities = Capabilities::with_evidence(&host);
    let payload = audit_inputs(&json!({"repo": "/somewhere"}), &capabilities)
        .unwrap()
        .payload;

    let newest: Vec<&str> = payload["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| run["suite"].as_str().unwrap())
        .collect();
    assert_eq!(newest, ["alpha", "gamma"]);
    let kept = |timestamp: &str, entry: serde_json::Value| {
        json!({
            "schemaVersion": 1, "suite": "alpha", "tool": "runner 1", "timestamp": timestamp,
            "entries": [entry]
        })
    };
    assert_eq!(
        payload["run_history"],
        json!([
            kept(
                first,
                json!({"symbol": "t::a", "outcome": "fail", "traceIds": ["FR-001-AC-1"]})
            ),
            kept(third, json!({"symbol": "t::a", "outcome": "pass"})),
        ])
    );
}
