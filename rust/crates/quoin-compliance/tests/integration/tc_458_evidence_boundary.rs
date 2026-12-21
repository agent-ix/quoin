// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `evidence` operations, reached through the production runtime (quoin#458).
//!
//! `tc_447_600_every_operation_is_invoked_by_name_by_some_test` requires every
//! entry in `OPERATIONS` to be handed to the production runtime, spelled, by some
//! integration test — because a swapped match arm leaves the drift guard, the
//! unit tests and native fixture replays all green and breaks only for a user. A unit
//! test that calls the handler function directly cannot see that swap at all.
//!
//! So each test below asserts a field **only its own handler writes**. Where
//! two operations would otherwise answer the same shape (`evidence.record` and
//! `evidence.record_experiment` both report a `path`, say), the assertion is on
//! the discriminating key, never on the shared one.
//!
//! This file is also the one place the whole crossing runs end to end: a real
//! evidence store on a real temporary repository, canonical JSON response
//! payloads and the same exit taxonomy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::fs;
use std::path::{Path, PathBuf};

use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_core::runtime::RuntimeSettings;
use serde_json::{Value, json};

struct Run {
    stdout: String,
    stderr: String,
    status: i32,
}

/// An IX home with no installed module but one declaring the clause set of
/// [`discharge_binding`], so the installed modules of the machine running the
/// test never take part and a discharge still finds its clause policies.
fn empty_home() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home =
            std::env::temp_dir().join(format!("quoin-core-empty-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).expect("the empty home is created");
        let source =
            std::env::temp_dir().join(format!("quoin-core-clause-source-{}", std::process::id()));
        std::fs::create_dir_all(&source).expect("the module source is created");
        std::fs::write(
            source.join("manifest.yaml"),
            "name: quire-spec\nversion: 0.1.0\nclause_sets:\n  - set.yaml\n",
        )
        .expect("the manifest is written");
        std::fs::write(
            source.join("set.yaml"),
            "schemaVersion: clause-set-v1\nauthority: quire\nid: spec\ntitle: Spec\nversion: \"1\"\nrights:\n  structure: original\n  text: none\nclauses:\n  - id: C-1\n    force: mandatory\n  - id: C-2\n    force: mandatory\n",
        )
        .expect("the clause set is written");
        let settings = RuntimeSettings {
            ix_home: Some(home.clone()),
            semantic_root: Some(semantic_root()),
        };
        let installed = quoin_compliance::runtime::dispatch(
            "modules.install",
            &json!({ "source": format!("path:{}", source.display()) }),
            &settings,
        )
        .expect("the clause set installs");
        assert_eq!(installed.outcome.code(), 0, "{:?}", installed.diagnostics);
        let _ = std::fs::remove_dir_all(&source);
        home
    })
    .clone()
}

/// The embedded semantic contract, written once per process beside the home
/// so operations that read the module set find it.
fn semantic_root() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root =
            std::env::temp_dir().join(format!("quoin-core-tc-458-semantic-{}", std::process::id()));
        quoin_semantic::materialize_embedded_contract(&root)
            .expect("the embedded semantic contract materializes");
        root
    })
    .clone()
}

fn run(op: &str, request: &Value) -> Run {
    let settings = RuntimeSettings {
        ix_home: Some(empty_home()),
        semantic_root: Some(semantic_root()),
    };
    let response =
        quoin_compliance::runtime::dispatch(op, request, &settings).unwrap_or_else(|error| {
            Response {
                payload: Value::Null,
                diagnostics: vec![Diagnostic::from(&error)],
                outcome: error.outcome(),
            }
        });
    let stdout = if response.outcome.carries_payload() {
        canonical_json(&response.payload).unwrap()
    } else {
        String::new()
    };
    let stderr = if response.diagnostics.is_empty() {
        String::new()
    } else {
        canonical_json(&response.diagnostics).unwrap()
    };
    Run {
        stdout,
        stderr,
        status: i32::from(response.outcome.code()),
    }
}

/// The payload of a run that must have succeeded outright.
fn ok(result: &Run) -> Value {
    assert_eq!(result.status, 0, "{}", result.stderr);
    assert_eq!(result.stderr, "");
    serde_json::from_str(&result.stdout).unwrap()
}

/// A temporary repository with an evidence store under `spec/evidence`.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("spec/evidence")).unwrap();
    dir
}

/// A repository whose store holds the run record `discharge_fact` cites.
fn discharge_repo() -> tempfile::TempDir {
    let dir = repo();
    write_store(dir.path(), "runs/SUITE-1/one.json", "{}");
    dir
}

fn write_store(root: &Path, relative: &str, text: &str) {
    let path = root.join("spec/evidence").join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn store_path(root: &Path, relative: &str) -> PathBuf {
    root.join("spec/evidence").join(relative)
}

/// One payload path, checked to be the absolute path the contract says it is.
///
/// Every path an `evidence.*` payload carries is absolute — the commands print
/// them for a person to open, and `quoin_evidence` returns store-relative ones.
/// Asserted as an equality against the store root rather than by handing the
/// reported string to `is_file()`, which a relative path would also satisfy
/// whenever the test process happened to be running in the repository.
fn reported_store_path(root: &Path, reported: &str, relative: &str) -> PathBuf {
    let expected = store_path(root, relative);
    assert_eq!(
        Path::new(reported),
        expected,
        "the payload path must be absolute and inside the store"
    );
    assert!(
        expected.is_file(),
        "the payload named a record the store does not hold"
    );
    expected
}

/// As [`reported_store_path`], where only the record's FAMILY is predictable —
/// an assurance record's file name is its minted UUID.
fn reported_store_family(root: &Path, reported: &str, family: &str) -> PathBuf {
    let prefix = store_path(root, family);
    let path = Path::new(reported);
    assert!(
        path.starts_with(&prefix),
        "{reported} is not an absolute path under {}",
        prefix.display()
    );
    assert!(
        path.is_file(),
        "the payload named a record the store does not hold"
    );
    path.to_path_buf()
}

fn junit(case: &str) -> String {
    format!(r#"<testsuite name="unit"><testcase name="{case}"/></testsuite>"#)
}

/// A passing case naming an obligation, so a recording of it binds and exits 0.
fn junit_traced(case: &str) -> String {
    format!(
        r#"<testsuite name="unit"><testcase name="{case}"><properties><property name="trace" value="FR-1-AC-1"/></properties></testcase></testsuite>"#
    )
}

/// The obligation `junit_traced` names.
fn obligations() -> Value {
    json!([{"id": "FR-1-AC-1", "statement": "s"}])
}

///
/// `store_facts` is the only operation that answers `mutation_score_metric`,
/// and the only one that takes no arguments at all.
#[test]
fn tc_458_010_store_facts_serves_the_store_constants() {
    let payload = ok(&run("evidence.store_facts", &json!({})));
    assert_eq!(payload["mutation_score_metric"], "mutation-score");
    assert_eq!(payload["bindings_path"], "bindings.json");
}

///
/// `parse_results` is the only operation that answers a bare `entries` list
/// with no store path beside it.
#[test]
fn tc_458_020_parse_results_transcribes_a_producer_document() {
    let payload = ok(&run(
        "evidence.parse_results",
        &json!({"text": junit("works"), "adapter": "junit"}),
    ));
    assert_eq!(payload["kind"], "run");
    let entries = payload["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{payload}");
    assert_eq!(entries[0]["outcome"], "pass");
    assert!(payload.get("run_path").is_none(), "{payload}");
}

#[test]
fn tc_458_030_parse_lineage_reads_a_lineage_document() {
    let payload = ok(&run(
        "evidence.parse_lineage",
        &json!({"text": json!({"actor": "peter", "technique": "unit"}).to_string()}),
    ));
    assert_eq!(payload["lineage"]["actor"], "peter");
}

#[test]
fn tc_458_040_parse_policy_reads_a_policy_and_checks_its_obligations() {
    let policy = json!({
        "schemaVersion": 1,
        "profile": "AP-001",
        "requirements": [{
            "id": "IR-1",
            "obligation": "FR-1-AC-1",
            "dimensions": ["actor"],
            "rationale": "two lines",
        }],
    })
    .to_string();
    let payload = ok(&run(
        "evidence.parse_policy",
        &json!({"text": policy, "known_obligations": ["FR-1-AC-1"]}),
    ));
    assert_eq!(payload["policy"]["profile"], "AP-001");

    // And the check is not decorative.
    let refused = run(
        "evidence.parse_policy",
        &json!({"text": policy, "known_obligations": ["FR-2-AC-1"]}),
    );
    assert_eq!(refused.status, 3, "{}", refused.stdout);
    assert!(refused.stderr.contains("QE-E007"), "{}", refused.stderr);
}

///
/// `record` is the only operation that answers `run_path`.
#[test]
fn tc_458_050_record_writes_a_run_record_through_the_real_store() {
    let dir = repo();
    let payload = ok(&run(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "unit",
            "tool": "vitest 1.0.0",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "junit",
            "results": junit_traced("works"),
            "obligations": obligations(),
        }),
    ));
    assert_eq!(payload["kind"], "run");
    let run_path = payload["run_path"].as_str().unwrap();
    reported_store_path(
        dir.path(),
        run_path,
        "runs/unit/2026-01-01T00~3A00~3A00Z.json",
    );
}

///
/// `gc` is the only operation that answers `deleted` — and the divergence this
/// ticket declares is asserted HERE, through the binary, because the join onto
/// the store root is what makes the path the caller prints a real one.
#[test]
fn tc_458_070_gc_reports_absolute_paths_and_removes_only_the_superseded() {
    let dir = repo();
    for timestamp in ["2026-01-01T00:00:00Z", "2026-02-01T00:00:00Z"] {
        ok(&run(
            "evidence.record",
            &json!({
                "repo": dir.path(),
                "suite": "unit",
                "tool": "vitest 1.0.0",
                "timestamp": timestamp,
                "adapter": "junit",
                "results": junit_traced("works"),
                "obligations": obligations(),
            }),
        ));
    }
    let payload = ok(&run(
        "evidence.gc",
        &json!({"repo": dir.path(), "dry_run": false}),
    ));
    let deleted = payload["deleted"].as_array().unwrap();
    assert_eq!(deleted.len(), 1, "{payload}");
    let expected = store_path(dir.path(), "runs/unit/2026-01-01T00~3A00~3A00Z.json");
    assert_eq!(
        deleted[0].as_str().unwrap(),
        expected.to_string_lossy(),
        "a store-relative path reached the caller"
    );
    assert!(!expected.exists());
    assert!(store_path(dir.path(), "runs/unit/2026-02-01T00~3A00~3A00Z.json").is_file());
}

///
/// `trust_decision` is the only operation that answers both a `path` and an
/// `assessment`.
#[test]
fn tc_458_080_trust_decision_is_assessed_before_it_is_stored() {
    let dir = repo();
    let context = json!({
        "name": "ripgrep",
        "version": "14.0.0",
        "configuration": "config-a",
        "validationCorpus": "corpus-a",
        "inputContract": "utf-8 text",
        "environment": "linux-x86_64",
    });
    let decision = json!({
        "schemaVersion": 1,
        "id": "ETD-001",
        "use": {
            "id": "TU-001",
            "intendedFunction": "find literal matches in the corpus",
            "permittedDecisions": ["a finding is reported"],
        },
        "decision": "relied-upon",
        "acceptedContext": context,
        "revalidateOn": [
            "producer-version",
            "configuration",
            "validation-corpus",
            "input-contract",
            "environment",
        ],
        "validationEvidence": [{"id": "EV-1", "reference": "evidence/ev-1"}],
        "limitations": [],
        "owner": "peter",
        "decidedAt": "2026-01-01T00:00:00Z",
    });
    let result = run(
        "evidence.trust_decision",
        &json!({"repo": dir.path(), "decision": decision}),
    );
    // The shape of a trust decision is `quoin-evidence`'s to define; this test
    // is about the ROUTE, so a refusal is reported with its code rather than
    // silently accepted as "some answer came back".
    assert_eq!(result.status, 0, "{} / {}", result.status, result.stderr);
    let payload = ok(&result);
    assert!(payload.get("assessment").is_some(), "{payload}");
    let path = payload["path"].as_str().unwrap();
    reported_store_family(dir.path(), path, "trust");
}

///
/// `trust_assessments` is the only operation that answers `unreadable`.
#[test]
fn tc_458_090_trust_assessments_reads_an_empty_store_as_empty() {
    let dir = repo();
    let payload = ok(&run(
        "evidence.trust_assessments",
        &json!({"repo": dir.path()}),
    ));
    assert_eq!(payload["assessments"], json!([]));
    assert_eq!(payload["unreadable"], json!([]));
}

///
/// `inspect_mocks` is the only operation that answers `injections`. An empty
/// COMPLETED inspection is still recorded — that is how audit tells "looked and
/// found none" from "nobody looked" (agent-ix/quoin#204).
#[test]
fn tc_458_100_inspect_mocks_records_an_empty_inspection() {
    let dir = repo();
    let payload = ok(&run(
        "evidence.inspect_mocks",
        &json!({
            "repo": dir.path(),
            "suite": "unit",
            "tool": "grep",
            "timestamp": "2026-01-01T00:00:00Z",
            "dry_run": false,
        }),
    ));
    assert_eq!(payload["injections"], json!([]));
    let path = payload["path"].as_str().unwrap();
    reported_store_path(
        dir.path(),
        path,
        "mock-inspections/unit/2026-01-01T00~3A00~3A00Z.json",
    );
}

///
/// `record_experiment` and `record_operational` are the only operations that
/// answer `created`, and they write to different families — which is the fact
/// that tells one from the other if an arm were swapped.
#[test]
fn tc_458_110_the_two_assurance_record_operations_write_different_families() {
    let dir = repo();
    let provenance = json!({
        "schemaVersion": "producer-provenance-v1",
        "identity": "quoin",
        "version": "0.1.0",
        "capabilities": ["record"],
        "artifacts": [{ "name": "report.json" }],
    });

    let payload = ok(&run(
        "evidence.record_experiment",
        &json!({
            "repo": dir.path(),
            "document": {
                "schemaVersion": "experiment-record-v1",
                "subject": {"kind": "requirement", "id": "FR-001" },
                "recordedAt": "2026-01-01T00:00:00Z",
                "hypothesis": "the adapter reads real output",
                "design": {
                    "timeBox": "1d",
                    "corpusRefs": ["corpus/a"],
                    "comparisonMethod": "A/B",
                    "decisionRule": "p<0.05",
                },
                "result": {
                    "status": "supported",
                    "summary": "it did",
                    "evidenceRefs": ["runs/SUITE-A"],
                },
                "producerProvenance": provenance,
            },
        }),
    ));
    assert_eq!(payload["created"], true);
    let experiment_path = payload["path"].as_str().unwrap().to_owned();
    reported_store_family(dir.path(), &experiment_path, "experiments");

    let payload = ok(&run(
        "evidence.record_operational",
        &json!({
            "repo": dir.path(),
            "document": {
                "schemaVersion": "operational-evidence-record-v1",
                "subject": {"kind": "service", "id": "quoin-core" },
                "recordedAt": "2026-01-01T00:00:00Z",
                "window": {
                    "startedAt": "2026-01-01T00:00:00Z",
                    "endedAt": "2026-01-02T00:00:00Z",
                },
                "environment": "production",
                "observations": [{
                    "signal": "latency",
                    "value": "12",
                    "unit": "ms",
                    "interpretation": "within bounds",
                    "evidenceRefs": ["metrics/1"],
                }],
                "outcome": "within_bounds",
                "producerProvenance": provenance,
            },
        }),
    ));
    // The discriminating fact: the same payload SHAPE, a different family. An
    // arm routed to the sibling handler would refuse the document outright, and
    // one that somehow accepted it would file it under `experiments/`.
    reported_store_family(dir.path(), payload["path"].as_str().unwrap(), "operational");
    assert_eq!(payload["created"], true);
}

/// Publishing an assurance record again under the `recordId` it was given is
/// idempotent at the boundary: the same record, `created` false, one file.
#[trace("FR-048-AC-2")]
#[test]
fn tc_458_115_republishing_under_the_assigned_record_id_is_idempotent() {
    let dir = repo();
    let document = |record_id: Option<&str>| {
        let mut document = json!({
            "schemaVersion": "experiment-record-v1",
            "subject": {"kind": "requirement", "id": "FR-001" },
            "recordedAt": "2026-01-01T00:00:00Z",
            "hypothesis": "the adapter reads real output",
            "design": {
                "timeBox": "1d",
                "corpusRefs": ["corpus/a"],
                "comparisonMethod": "A/B",
                "decisionRule": "p<0.05",
            },
            "result": {"status": "supported", "summary": "it did", "evidenceRefs": ["runs/SUITE-A"]},
            "producerProvenance": {
                "schemaVersion": "producer-provenance-v1",
                "identity": "quoin",
                "version": "0.1.0",
                "capabilities": ["record"],
                "artifacts": [{ "name": "report.json" }],
            },
        });
        if let Some(id) = record_id {
            document["recordId"] = json!(id);
        }
        document
    };
    let first = ok(&run(
        "evidence.record_experiment",
        &json!({"repo": dir.path(), "document": document(None)}),
    ));
    assert_eq!(first["created"], true);
    let id = first["record"]["recordId"]
        .as_str()
        .or_else(|| first["record_id"].as_str())
        .expect("the assigned record id")
        .to_owned();
    let again = ok(&run(
        "evidence.record_experiment",
        &json!({"repo": dir.path(), "document": document(Some(&id))}),
    ));
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(again["path"], first["path"]);
}

///
/// `audit_inputs` is the only operation that answers `vacuous_scan_suites`.
#[test]
fn tc_458_120_audit_inputs_answers_everything_the_pure_auditor_reads() {
    let dir = repo();
    ok(&run(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "unit",
            "tool": "vitest 1.0.0",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "junit",
            "results": junit_traced("works"),
            "obligations": obligations(),
        }),
    ));
    let payload = ok(&run("evidence.audit_inputs", &json!({"repo": dir.path()})));
    assert_eq!(payload["runs"].as_array().unwrap().len(), 1, "{payload}");
    assert_eq!(payload["vacuous_scan_suites"], json!([]));
    assert_eq!(payload["skipped"], json!([]));
    assert_eq!(payload["independence"], json!([]));
}

///
/// The exit taxonomy, through the binary: a caller mistake is 3, a refusal is
/// 2, and neither writes a payload to stdout.
#[test]
fn tc_458_140_the_exit_taxonomy_reaches_the_status() {
    let bad = run(
        "evidence.parse_results",
        &json!({"text": "", "adapter": "nope"}),
    );
    assert_eq!(bad.status, 3, "{}", bad.stderr);
    assert_eq!(bad.stdout, "");
    assert!(bad.stderr.contains("QE-E002"), "{}", bad.stderr);

    let dir = repo();
    write_store(dir.path(), "bindings.json", "<<<<<<< HEAD");
    let refused = run("evidence.audit_inputs", &json!({"repo": dir.path()}));
    assert_eq!(refused.status, 2, "{}", refused.stderr);
    assert_eq!(refused.stdout, "");
    assert!(refused.stderr.contains("QE-E003"), "{}", refused.stderr);
}

///
/// The half of FR-034's vacuity rule that moved into `quoin-evidence`: which
/// suites' newest scan evaluated no rules. The auditor no longer asks the
/// question per obligation — it is handed the answer as `vacuous_scan_suites`
/// — so the rule `rulesEvaluated == 0` is stated here and what the auditor
/// does with it stays on `tests/finding-record.test.ts`.
///
/// Both halves of the distinction in one store, because the defect this guards
/// is collapsing them: a scan that declared zero rules is vacuous, and a scan
/// whose tool reported no count at all is a question that cannot be asked, so
/// it must be absent from the list rather than in it or assumed clean.
#[trace("FR-034-AC-10", "FR-034-AC-11")]
#[test]
fn tc_458_150_audit_inputs_names_the_scans_that_evaluated_no_rules() {
    let dir = repo();
    let scan = |suite: &str, driver: &str| {
        ok(&run(
            "evidence.record",
            &json!({
                "repo": dir.path(),
                "suite": suite,
                "tool": "semgrep 1.2.3",
                "timestamp": "2026-01-01T00:00:00Z",
                "adapter": "sarif",
                "results": format!(
                    r#"{{"runs":[{{"tool":{{"driver":{driver}}},"results":[]}}]}}"#
                ),
            }),
        ))
    };
    // `rules: []` — the tool said it evaluated zero rules.
    scan("SUITE-VACUOUS", r#"{"name":"semgrep","rules":[]}"#);
    // No `rules` key — the tool said nothing about how many it evaluated.
    scan("SUITE-SILENT", r#"{"name":"semgrep"}"#);

    let payload = ok(&run("evidence.audit_inputs", &json!({"repo": dir.path()})));
    assert_eq!(payload["scans"].as_array().unwrap().len(), 2, "{payload}");
    assert_eq!(payload["vacuous_scan_suites"], json!(["SUITE-VACUOUS"]));
}

/// A clean scan has no finding from which to infer an obligation; its stated
/// `discharges` list is written as a binding.
#[trace("FR-034-AC-16")]
#[test]
fn tc_458_151_a_clean_scan_binds_its_stated_discharges() {
    let dir = repo();
    let obligation_id = "FR-034-AC-16";
    let sarif = json!({
        "version": "2.1.0",
        "runs": [{
            "tool": {"driver": {"name": "semgrep", "rules": [{"id": "S001"}]}},
            "results": [],
        }],
    });
    let payload = ok(&run(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "SUITE-CLEAN",
            "tool": "semgrep 1.2.3",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "sarif",
            "results": sarif.to_string(),
            "discharges": [obligation_id],
            "obligations": [{"id": obligation_id, "statement": "the clean scan checks this"}],
        }),
    ));

    assert_eq!(payload["kind"], "scan");
    assert_eq!(payload["findings"], json!([]));
    assert_eq!(payload["bound"], json!([obligation_id]));
    let bindings: Value =
        serde_json::from_slice(&fs::read(dir.path().join("spec/evidence/bindings.json")).unwrap())
            .unwrap();
    assert_eq!(bindings["bindings"][0]["obligation"], obligation_id);
    assert_eq!(bindings["bindings"][0]["suite"], "SUITE-CLEAN");
    assert_eq!(bindings["bindings"][0]["symbols"], json!([]));
}

/// A rule-less scan writes the scan record but cannot bind even a stated
/// discharge.
#[trace("FR-034-AC-17")]
#[test]
fn tc_458_152_a_vacuous_scan_does_not_bind_stated_discharges() {
    let dir = repo();
    let obligation_id = "FR-034-AC-17";
    let sarif = json!({
        "version": "2.1.0",
        "runs": [{
            "tool": {"driver": {"name": "semgrep", "rules": []}},
            "results": [],
        }],
    });
    let payload = ok(&run(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "SUITE-VACUOUS",
            "tool": "semgrep 1.2.3",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "sarif",
            "results": sarif.to_string(),
            "discharges": [obligation_id],
            "obligations": [{"id": obligation_id, "statement": "a vacuous scan cannot verify this"}],
        }),
    ));

    assert_eq!(payload["kind"], "scan");
    assert_eq!(payload["findings"], json!([]));
    assert_eq!(payload["bound"], json!([]));
    assert_eq!(payload["unknown"], json!([]));
    assert!(!dir.path().join("spec/evidence/bindings.json").exists());
    let scans = fs::read_dir(dir.path().join("spec/evidence/scans/SUITE-VACUOUS"))
        .unwrap()
        .count();
    assert_eq!(
        scans, 1,
        "the attempted scan remains evidence that the tool ran"
    );
}

///
/// The second declared divergence, through the real binary.
///
/// The retained TypeScript reader handed a structurally malformed record back
/// half-formed — whatever fields happened to parse, with the rest absent — so a
/// run with no `entries` reached the auditor as a run that discharged nothing.
/// Typed deserialization refuses it. The behaviour change is observable, so it
/// is REPORTED: the record is skipped and its path is named in `skipped`.
///
/// Driven here as well as in the handler unit test because what a user can act
/// on is the payload the binary writes, and `skipped` is the whole point of the
/// divergence: an unreadable record must not become a silent absence.
#[test]
fn tc_458_160_a_malformed_record_is_skipped_and_named_through_the_binary() {
    let dir = repo();
    ok(&run(
        "evidence.record",
        &json!({
            "repo": dir.path(),
            "suite": "readable",
            "tool": "vitest 1.0.0",
            "timestamp": "2026-01-01T00:00:00Z",
            "adapter": "junit",
            "results": junit_traced("works"),
            "obligations": obligations(),
        }),
    ));
    // Well-formed JSON, and not a run record: no `entries`.
    write_store(
        dir.path(),
        "runs/broken/cccccccccccc.json",
        r#"{"schemaVersion":1,"suite":"broken"}"#,
    );

    let payload = ok(&run("evidence.audit_inputs", &json!({"repo": dir.path()})));
    let skipped = payload["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1, "{payload}");
    assert!(skipped[0].as_str().unwrap().contains("broken"), "{payload}");
    // Skipping one record is not refusing the store: the readable run survives.
    assert_eq!(payload["runs"].as_array().unwrap().len(), 1, "{payload}");
    assert_eq!(payload["runs"][0]["suite"], "readable");
}

fn scenario_document() -> Value {
    json!({
        "contract": "quoin.protocol-scenario-intake/v1",
        "integration": "IT-002",
        "scenario": "IT-002-SC-07a",
        "resolution": {"kind": "full", "entries": [
            {"owner": "fobs", "contractVersion": "v1", "revision": "r1"}
        ]},
        "valueOwners": [
            {"value": "obs-1", "owner": "fobs", "contractVersion": "v1", "revision": "r1"}
        ],
        "outcome": {"operation": "assessed", "claims": [{"kind": "row", "identity": "c1"}]},
        "budget": [{"dimension": "node", "granted": 10, "consumed": 3}],
        "traceBinding": {"criterion": "IT-002-SC-07a"},
    })
}

/// The intake answers a versioned payload naming its owner and contract, files
/// the record under `scenarios/`, and refuses a wrong contract with a typed
/// refusal kind.
#[trace("FR-130-AC-1", "FR-130-AC-3", "FR-130-AC-9")]
#[test]
fn tc_2208_the_scenario_intake_answers_a_versioned_result_or_a_typed_refusal() {
    let dir = repo();
    let payload = ok(&run(
        "evidence.record_scenario",
        &json!({"repo": dir.path(), "document": scenario_document()}),
    ));
    assert_eq!(payload["contract"], "quoin.protocol-scenario-intake/v1");
    assert_eq!(payload["owner"], "quoin");
    assert_eq!(payload["created"], true);
    reported_store_path(
        dir.path(),
        payload["path"].as_str().unwrap(),
        "scenarios/IT-002/it-002-sc-07a.json",
    );

    let mut wrong = scenario_document();
    wrong["contract"] = json!("quoin.protocol-scenario-intake/v9");
    let refused = run(
        "evidence.record_scenario",
        &json!({"repo": dir.path(), "document": wrong}),
    );
    assert_eq!(refused.status, 3);
    assert!(
        refused.stderr.contains("wrong-contract"),
        "{}",
        refused.stderr
    );
    assert!(refused.stderr.contains("QE-E010"), "{}", refused.stderr);
}

fn discharge_binding() -> Value {
    json!({
        "schemaVersion": "clause-binding-v1",
        "clauseSet": { "authority": "quire", "id": "spec", "version": "1" },
        "context": {},
        "clauses": [
            { "clauseId": "C-1", "force": "mandatory", "outcome": "binding",
              "reasons": [], "expectedOutputs": [] },
            { "clauseId": "C-2", "force": "mandatory", "outcome": "binding",
              "reasons": [], "expectedOutputs": [] }
        ]
    })
}

fn discharge_fact() -> Value {
    json!({
        "kind": "direct",
        "clauseId": "C-1",
        "evidenceRefs": ["evidence://runs/SUITE-1/one"],
        "attestation": {
            "attestedBy": "reviewer-1",
            "authority": "quality-lead",
            "attestedAt": "2026-08-01T00:00:00Z",
            "expiresAt": "2026-09-01T00:00:00Z"
        }
    })
}

/// Facts recorded through the wire are the only thing the store keeps; the
/// partition is re-derived from the live binding report on every read.
#[trace("FR-133-AC-6")]
#[test]
fn tc_2605_recorded_discharge_facts_feed_a_live_partition_and_the_completeness_report() {
    let dir = discharge_repo();
    let recorded = ok(&run(
        "evidence.record_discharge",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "facts": [discharge_fact()],
        }),
    ));
    assert_eq!(recorded["recorded"][0]["clauseId"], "C-1");
    reported_store_family(
        dir.path(),
        recorded["recorded"][0]["path"].as_str().unwrap(),
        "discharge",
    );

    let report = ok(&run(
        "evidence.discharge_report",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "asOf": "2026-08-15T00:00:00Z",
        }),
    ));
    assert_eq!(report["binding"]["direct"][0]["clauseId"], "C-1");
    assert_eq!(report["binding"]["open"][0]["clauseId"], "C-2");

    let accounted = ok(&run(
        "evidence.inward_completeness",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "asOf": "2026-08-15T00:00:00Z",
        }),
    ));
    assert_eq!(accounted["completeness"]["binding"], 2);
    assert_eq!(accounted["completeness"]["discharged"], 1);
    assert_eq!(accounted["completeness"]["open"][0]["clauseId"], "C-2");
    assert!(
        accounted["rendered"]
            .as_str()
            .unwrap()
            .contains("- Binding clauses: 2")
    );

    // Past the attestation's expiry the same stored fact no longer discharges.
    let later = ok(&run(
        "evidence.discharge_report",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "asOf": "2026-10-01T00:00:00Z",
        }),
    ));
    assert_eq!(later["binding"]["direct"], json!([]));
}

#[trace("FR-133-AC-3")]
#[test]
fn tc_2602_a_refused_fact_list_exits_bad_request_and_writes_nothing() {
    let dir = discharge_repo();
    let refused = run(
        "evidence.record_discharge",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "facts": [discharge_fact(), discharge_fact()],
        }),
    );
    assert_eq!(refused.status, 3, "{}", refused.stderr);
    assert!(!store_path(dir.path(), "discharge").exists());
}

#[trace("FR-133-AC-5")]
#[test]
fn tc_2604_a_binding_report_naming_a_clause_twice_is_refused_by_every_discharge_operation() {
    let dir = repo();
    let mut binding = discharge_binding();
    let first = binding["clauses"][0].clone();
    binding["clauses"].as_array_mut().unwrap().push(first);
    for op in ["evidence.discharge_report", "evidence.inward_completeness"] {
        let refused = run(
            op,
            &json!({"repo": dir.path(), "binding": binding, "asOf": "2026-08-15T00:00:00Z"}),
        );
        assert_eq!(refused.status, 3, "{op}: {}", refused.stderr);
        assert!(
            refused.stderr.contains("duplicate clause C-1"),
            "{}",
            refused.stderr
        );
    }
}

#[trace("FR-133-AC-3")]
#[test]
fn tc_2602_an_overlong_or_case_colliding_clause_id_is_a_typed_refusal_that_writes_nothing() {
    let dir = discharge_repo();
    let mut long = discharge_fact();
    long["clauseId"] = json!("x".repeat(120));
    let mut lower = discharge_fact();
    lower["clauseId"] = json!("c-1");
    for (facts, kind) in [
        (vec![discharge_fact(), long], "invalid-identifier"),
        (vec![discharge_fact(), lower], "case-collision"),
    ] {
        let refused = run(
            "evidence.record_discharge",
            &json!({"repo": dir.path(), "binding": discharge_binding(), "facts": facts}),
        );
        assert_eq!(refused.status, 3, "{}", refused.stderr);
        assert!(refused.stderr.contains(kind), "{}", refused.stderr);
        assert!(!store_path(dir.path(), "discharge").exists());
    }
}

/// The requirements mapping matrix is a view of the stored facts: the same
/// recorded fact is Compliant before its expiry and a not-current gap after.
#[trace("FR-135-AC-6")]
#[test]
fn tc_3205_the_requirements_matrix_operation_answers_from_stored_facts() {
    let dir = discharge_repo();
    ok(&run(
        "evidence.record_discharge",
        &json!({
            "repo": dir.path(),
            "binding": discharge_binding(),
            "facts": [discharge_fact()],
        }),
    ));
    let request =
        |as_of: &str| json!({"repo": dir.path(), "binding": discharge_binding(), "asOf": as_of});

    let now = ok(&run(
        "evidence.requirements_matrix",
        &request("2026-08-15T00:00:00Z"),
    ));
    assert_eq!(now["matrix"]["rows"][0]["clauseId"], "C-1");
    assert_eq!(now["matrix"]["rows"][0]["compliance"], "compliant");
    assert_eq!(
        now["matrix"]["rows"][0]["evidenceRefs"],
        json!(["evidence://runs/SUITE-1/one"])
    );
    assert_eq!(now["matrix"]["rows"][1]["compliance"], "undischarged");
    assert!(
        now["rendered"]
            .as_str()
            .unwrap()
            .contains("| C-2 | Applicable | Not compliant - undischarged: no discharge fact |")
    );

    let later = ok(&run(
        "evidence.requirements_matrix",
        &request("2026-10-01T00:00:00Z"),
    ));
    assert_eq!(
        later["matrix"]["rows"][0]["compliance"],
        "attestation_not_current"
    );

    let mut doubled = discharge_binding();
    let first = doubled["clauses"][0].clone();
    doubled["clauses"].as_array_mut().unwrap().push(first);
    let refused = run(
        "evidence.requirements_matrix",
        &json!({"repo": dir.path(), "binding": doubled, "asOf": "2026-08-15T00:00:00Z"}),
    );
    assert_eq!(refused.status, 3, "{}", refused.stderr);
    assert!(
        refused.stderr.contains("duplicate clause C-1"),
        "{}",
        refused.stderr
    );
}

/// The pack report refuses a name that is not an installed module, with the
/// refusal status and no payload, before it reads any store (FR-140).
#[trace("FR-140-AC-7")]
#[test]
fn tc_1488_100_the_pack_operation_refuses_an_unknown_module_by_name() {
    let dir = repo();
    let refused = run(
        "evidence.pack_requirements_matrix",
        &json!({"pack": "no-such-pack-1488", "repo": dir.path(), "asOf": "2026-08-15T00:00:00Z"}),
    );
    assert_eq!(refused.status, 2, "{}", refused.stderr);
    assert_eq!(refused.stdout, "");
    assert!(
        refused.stderr.contains("no-such-pack-1488"),
        "{}",
        refused.stderr
    );

    let malformed = run(
        "evidence.pack_requirements_matrix",
        &json!({"pack": "p", "repo": dir.path(), "asOf": "x", "context": ["no-equals"]}),
    );
    assert_eq!(malformed.status, 3, "{}", malformed.stderr);
}

/// A stored disposition whose rationale is blank was not written by
/// `record_discharge`; the operation refuses it and renders no matrix.
#[trace("FR-135-AC-6")]
#[test]
fn tc_3205_a_stored_disposition_with_a_blank_rationale_refuses_the_matrix() {
    let dir = repo();
    write_store(
        dir.path(),
        "discharge/quire/spec/1/c-1.json",
        &json!({
            "schemaVersion": "discharge-fact-record-v1",
            "clauseSet": { "authority": "quire", "id": "spec", "version": "1" },
            "fact": {
                "kind": "disposition",
                "clauseId": "C-1",
                "decision": "accepted_risk",
                "owner": "risk-owner-1",
                "rationale": " ",
                "approvalRef": "approval://1",
                "attestation": {
                    "attestedBy": "reviewer-1",
                    "authority": "quality-lead",
                    "attestedAt": "2026-08-01T00:00:00Z",
                    "expiresAt": "2026-09-01T00:00:00Z"
                }
            }
        })
        .to_string(),
    );
    let refused = run(
        "evidence.requirements_matrix",
        &json!({"repo": dir.path(), "binding": discharge_binding(), "asOf": "2026-08-15T00:00:00Z"}),
    );
    assert_eq!(refused.status, 2, "{}", refused.stderr);
    assert!(refused.stderr.contains("c-1.json"), "{}", refused.stderr);
    assert!(refused.stdout.is_empty(), "{}", refused.stdout);
    assert!(
        refused.stderr.contains("rationale must not be empty"),
        "{}",
        refused.stderr
    );
}

/// `evidence.approval_subject` answers through the wire: the record id and
/// digest of the fact, whatever its `approvalRef`.
#[trace("FR-211-AC-17", "FR-211-AC-18")]
#[test]
fn tc_211_the_approval_subject_operation_names_the_record_and_its_digest() {
    let subject = ok(&run(
        "evidence.approval_subject",
        &json!({"binding": discharge_binding(), "fact": discharge_fact()}),
    ));
    assert_eq!(subject["record_id"], "quire/spec/1/C-1");
    let digest = subject["record_digest"].as_str().unwrap();
    assert!(
        digest.starts_with("sha256:") && digest.len() == 71,
        "{digest}"
    );
    let mut tagged = discharge_fact();
    tagged["approvalRef"] = json!("tag-1");
    let again = ok(&run(
        "evidence.approval_subject",
        &json!({"binding": discharge_binding(), "fact": tagged}),
    ));
    assert_eq!(again["record_digest"], subject["record_digest"]);

    let mut absent = discharge_fact();
    absent["clauseId"] = json!("C-9");
    let refused = run(
        "evidence.approval_subject",
        &json!({"binding": discharge_binding(), "fact": absent}),
    );
    assert_eq!(refused.status, 3, "{}", refused.stderr);
    assert_eq!(refused.stdout, "");
}

fn customer_artifact(id: &str) -> Value {
    json!({
        "artifactId": id,
        "title": "Complaint record",
        "location": "/nonexistent/path/complaint.pdf",
        "suppliedBy": "Quality manager",
        "suppliedAt": "2026-11-20T09:30:00Z"
    })
}

/// `evidence.record_customer_artifact` answers the stored record, files it under
/// the lowercased name, and exits with the taxonomy for each refusal.
#[trace("FR-030-AC-36", "FR-030-AC-37", "FR-030-AC-38")]
#[test]
fn tc_3501_the_customer_artifact_operation_files_one_record_or_refuses_by_taxonomy() {
    let dir = repo();
    let payload = ok(&run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("Complaint-001")}),
    ));
    assert_eq!(payload["created"], true);
    assert_eq!(payload["record"]["artifactId"], "Complaint-001");
    assert_eq!(payload["record"]["schemaVersion"], 1);
    reported_store_path(
        dir.path(),
        payload["path"].as_str().unwrap(),
        "customer-artifacts/complaint-001.json",
    );

    let replay = ok(&run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("Complaint-001")}),
    ));
    assert_eq!(replay["created"], false);

    let collision = run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("complaint-001")}),
    );
    assert_eq!(collision.status, 3, "{}", collision.stderr);
    assert!(collision.stderr.contains("QE-E011"), "{}", collision.stderr);
    assert!(
        collision.stderr.contains("case-collision"),
        "{}",
        collision.stderr
    );

    let mut changed = customer_artifact("Complaint-001");
    changed["title"] = json!("Another");
    let integrity = run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": changed}),
    );
    assert_eq!(integrity.status, 2, "{}", integrity.stderr);
    assert!(integrity.stderr.contains("QE-E008"), "{}", integrity.stderr);

    let bad_id = run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("a b")}),
    );
    assert_eq!(bad_id.status, 3, "{}", bad_id.stderr);
    assert!(
        bad_id.stderr.contains("invalid-identifier"),
        "{}",
        bad_id.stderr
    );

    let mut unknown = customer_artifact("other");
    unknown["digest"] = json!("sha256:00");
    let refused = run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": unknown}),
    );
    assert_eq!(refused.status, 3, "{}", refused.stderr);
    assert!(!store_path(dir.path(), "customer-artifacts/other.json").exists());
}

/// A stored fact holds the ref string only, and recording another customer
/// artifact leaves its bytes untouched.
#[trace("FR-133-AC-8")]
#[test]
fn tc_3502_a_fact_citing_a_customer_artifact_holds_only_the_ref() {
    let dir = repo();
    ok(&run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("complaint-001")}),
    ));
    let mut fact = discharge_fact();
    fact["evidenceRefs"] = json!(["evidence://customer-artifacts/complaint-001"]);
    let recorded = ok(&run(
        "evidence.record_discharge",
        &json!({"repo": dir.path(), "binding": discharge_binding(), "facts": [fact]}),
    ));
    let path = reported_store_family(
        dir.path(),
        recorded["recorded"][0]["path"].as_str().unwrap(),
        "discharge",
    );
    let before = fs::read(&path).unwrap();
    let text = String::from_utf8(before.clone()).unwrap();
    assert!(text.contains("evidence://customer-artifacts/complaint-001"));
    for member in [
        "Complaint record",
        "nonexistent",
        "Quality manager",
        "sha256",
        "digest",
    ] {
        assert!(!text.contains(member), "{member} in {text}");
    }

    ok(&run(
        "evidence.record_customer_artifact",
        &json!({"repo": dir.path(), "document": customer_artifact("complaint-002")}),
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}
