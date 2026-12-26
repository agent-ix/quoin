// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence::store::read_policy_analysis;
use quoin_evidence::{DiskEvidence, Outcome, SuiteId};
use serde_json::{Value, json};

use super::{Clinic, stderr, stdout, tree};

const SIX: &str = include_str!(
    "../../../../../../tests/fixtures/evidence/policy-analysis-result-v1/six-verdicts.json"
);
const MODULE: &str = include_str!("../../fixtures/policy-analysis/criteria-module.yaml");
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Clinic access\n---\n\n\
## Acceptance Criteria\n\n\
| ID | Criteria | Verification |\n\
|----|----------|--------------|\n\
| FR-001-AC-1 | Billing never views a patient record. | Test |\n\
| FR-001-AC-2 | An auditor never views a patient record. | Test |\n\
| FR-001-AC-3 | A cleaner never views a patient record. | Test |\n";
const STAMP: &str = "2026-12-22T00:00:00Z";

pub(super) fn with_criteria() -> Clinic {
    let clinic = Clinic::new();
    fs::create_dir(clinic.path("criteria")).expect("module directory");
    clinic.write("criteria/manifest.yaml", MODULE);
    clinic.write("spec/FR-001.md", SPEC);
    clinic
}

pub(super) fn record(clinic: &Clinic, results: &Path, arguments: &[&str]) -> Output {
    record_at(clinic, STAMP, results, arguments)
}

fn record_at(clinic: &Clinic, timestamp: &str, results: &Path, arguments: &[&str]) -> Output {
    clinic
        .quoin()
        .args(["evidence", "record", "--module", "criteria", "--json"])
        .args(["--suite", "SUITE-AUTHZ", "--timestamp", timestamp])
        .arg("--results")
        .arg(results)
        .args(arguments)
        .output()
        .expect("quoin runs")
}

const CEDAR: [&str; 4] = ["--tool", "cedar 4.14.1", "--adapter", "cedar-analysis"];

/// What a consumer such as the assurance view reads: the entries and the
/// complete result, a failure that nothing ever bound included.
#[trace(
    "FR-276-AC-5",
    "FR-276-AC-9",
    "FR-276-AC-12",
    "FR-276-AC-13",
    "FR-276-AC-19"
)]
#[test]
fn a_mixed_result_is_recorded_and_read_back() {
    let clinic = with_criteria();
    let results = clinic.path("result.json");
    fs::write(&results, SIX).expect("result file");
    let output = record(&clinic, &results, &CEDAR);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let response: Value = serde_json::from_str(&stdout(&output)).expect("JSON response");
    assert_eq!(response["bound"], json!(["FR-001-AC-1"]));
    assert_eq!(response["unrepresented"][0]["state"], "unrecognized_output");

    let store = DiskEvidence::new(clinic.repo.path());
    let record = read_policy_analysis(&store, &SuiteId::new("SUITE-AUTHZ"), STAMP)
        .expect("the pair agrees")
        .expect("a policy analysis");
    assert_eq!(
        serde_json::to_value(&record.result).expect("the result serializes"),
        serde_json::from_str::<Value>(SIX).expect("fixture JSON")
    );
    let entries: Vec<_> = record
        .run
        .entries
        .iter()
        .take(2)
        .map(|entry| (entry.outcome, entry.trace_ids.clone()))
        .collect();
    assert_eq!(
        entries,
        [
            (Outcome::Pass, Some(vec!["FR-001-AC-1".to_owned()])),
            (Outcome::Fail, Some(vec!["FR-001-AC-2".to_owned()])),
        ]
    );
    assert!(record.run.entries[0].config.is_some());
}

#[trace(
    "FR-276-AC-4",
    "FR-276-AC-6",
    "FR-276-AC-10",
    "FR-276-AC-11",
    "FR-276-AC-14"
)]
#[test]
fn a_refused_recording_writes_no_evidence() {
    let changed = |pointer: &str, value: Value| {
        let mut document: Value = serde_json::from_str(SIX).expect("fixture JSON");
        *document.pointer_mut(pointer).expect("the member exists") = value;
        document.to_string()
    };
    let billing = "never-permits:ROLE-billing:view:ASSET-patient-record";
    let with_tool = |tool| ["--tool", tool, "--adapter", "cedar-analysis"].to_vec();
    let mut discharging = CEDAR.to_vec();
    discharging.extend(["--discharges", "FR-001-AC-1"]);
    for (text, arguments, expected) in [
        (SIX.to_owned(), CEDAR[..2].to_vec(), "cedar-analysis"),
        (
            SIX.to_owned(),
            vec!["--tool", "cedar 4.14.1", "--adapter", "entries"],
            "cedar-analysis",
        ),
        (SIX.to_owned(), with_tool("cedar"), "semantic version"),
        (
            SIX.to_owned(),
            with_tool("cedar@4.14.1"),
            "semantic version",
        ),
        (
            SIX.to_owned(),
            with_tool("cedar-analysis 4.14.1"),
            "cedar <semver>",
        ),
        (SIX.to_owned(), with_tool("cedar 4.14.0"), "4.14.1"),
        (SIX.to_owned(), discharging, "discharges_not_supported"),
        (
            changed("/questions/1/id", json!(billing)),
            CEDAR.to_vec(),
            "twice",
        ),
        (
            changed("/questions/1/verdict", json!("holds")),
            CEDAR.to_vec(),
            "contradicts",
        ),
        (
            changed("/schema", json!("other/v1")),
            CEDAR.to_vec(),
            "other/v1",
        ),
        (
            SIX[..200].to_owned(),
            CEDAR.to_vec(),
            "not one JSON document",
        ),
    ] {
        let clinic = with_criteria();
        let results = clinic.path("result.json");
        fs::write(&results, text).expect("result file");
        let output = record(&clinic, &results, &arguments);
        assert_ne!(output.status.code(), Some(0), "{arguments:?}");
        assert!(stderr(&output).contains(expected), "{}", stderr(&output));
        if clinic.path("spec/evidence").exists() {
            // Taking the store lock creates the directory.
            let mut written = tree(&clinic.path("spec/evidence"));
            written.remove("suites.md");
            assert_eq!(written, BTreeMap::new(), "{arguments:?}");
        }
    }
}

#[trace("FR-276-AC-6")]
#[test]
fn help_lists_the_adapter_with_its_summary() {
    let output = Clinic::new()
        .quoin()
        .args(["evidence", "record", "--help"])
        .output()
        .expect("quoin runs");
    let help = stdout(&output);
    let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        words.contains(
            "cedar-analysis: Cedar policy analysis (authorization-policy-analysis-result/v1)"
        ),
        "{help}"
    );
}

/// What the matrix says about FR-001-AC-1, and its stderr.
fn criterion(clinic: &Clinic) -> (Value, String) {
    let output = clinic
        .quoin()
        .args(["matrix", "--repo", ".", "--module", "criteria", "--json"])
        .output()
        .expect("quoin runs");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let matrix: Value = serde_json::from_slice(&output.stdout).expect("matrix JSON");
    let row = matrix["requirements"]
        .as_array()
        .expect("requirements")
        .iter()
        .filter_map(|requirement| requirement["criteria"].as_array())
        .flatten()
        .find(|row| row["id"] == "FR-001-AC-1")
        .expect("the criterion");
    (row.clone(), stderr(&output))
}

fn statuses(row: &Value) -> Vec<&str> {
    row["analysis_evidence"]
        .as_array()
        .expect("analysis evidence")
        .iter()
        .filter_map(|result| result["status"].as_str())
        .collect()
}

/// A clinic under git whose first criterion is verified by Analysis.
fn with_analysis_criterion() -> Clinic {
    let clinic = with_criteria();
    clinic.edit(
        "spec/FR-001.md",
        "Billing never views a patient record. | Test |",
        "Billing never views a patient record. | Analysis |",
    );
    for arguments in [
        &["init", "-q"][..],
        &["add", "."],
        &["commit", "-q", "-m", "clinic"],
    ] {
        let status = Command::new("git")
            .current_dir(clinic.repo.path())
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(arguments)
            .status()
            .expect("git runs");
        assert!(status.success(), "{arguments:?}");
    }
    clinic
}

/// The result of a policy analysis is no differential report, so an Analysis
/// criterion that it names reads as it does for any run without a report.
#[trace("FR-276-AC-23")]
#[test]
fn a_policy_analysis_is_not_read_as_a_differential_report() {
    let clinic = with_analysis_criterion();
    let results = clinic.path("result.json");
    fs::write(&results, SIX).expect("result file");
    let output = record(&clinic, &results, &CEDAR);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let (analysis, notices) = criterion(&clinic);
    assert!(!notices.contains("damaged-policy-analysis"), "{notices}");

    // The same entries, recorded by a tool that supplies no companion.
    let key = "SUITE-AUTHZ/2026-12-22T00~3A00~3A00Z.json";
    clinic.edit(
        &format!("spec/evidence/runs/{key}"),
        "cedar 4.14.1",
        "other 4.14.1",
    );
    fs::remove_file(clinic.path(&format!("spec/evidence/analysis-reports/{key}")))
        .expect("no companion");
    let (plain, _) = criterion(&clinic);
    assert_eq!(analysis["analysis_evidence"], plain["analysis_evidence"]);
    let statuses = statuses(&plain);
    assert!(!statuses.is_empty(), "{plain}");
    assert!(
        !statuses.contains(&"record-conflict") && !statuses.contains(&"qualified-record"),
        "{plain}"
    );
}

/// The record of one December day, below the store and below the repository.
fn below_store(family: &str, day: u8) -> String {
    format!("{family}/SUITE-AUTHZ/2026-12-{day}T00~3A00~3A00Z.json")
}

fn stored(family: &str, day: u8) -> String {
    format!("spec/evidence/{}", below_store(family, day))
}

/// Record the analysis of one December day: the policy failed on the 22nd and
/// held on every other day.
fn analyse(clinic: &Clinic, day: u8) {
    let mut result: Value = serde_json::from_str(SIX).expect("fixture JSON");
    if day == 22 {
        let billing = result["questions"][0]["traces"].take();
        result["questions"][0]["traces"] = result["questions"][1]["traces"].take();
        result["questions"][1]["traces"] = billing;
    }
    let results = clinic.path("result.json");
    fs::write(&results, result.to_string()).expect("result file");
    let timestamp = format!("2026-12-{day}T00:00:00Z");
    let output = record_at(clinic, &timestamp, &results, &CEDAR);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
}

fn with_analyses_on(days: &[u8]) -> Clinic {
    let clinic = with_analysis_criterion();
    for day in days {
        analyse(&clinic, *day);
    }
    clinic
}

fn coverage(clinic: &Clinic) -> Output {
    let tool = clinic.home.path().join("engineering-assurance");
    let stub = b"#!/bin/sh\necho 'engineering-assurance 0.0.0'\n";
    quoin_test_support::write_script(&tool, stub).expect("tool stub");
    let signers = clinic.home.path().join("allowed-signers");
    fs::write(&signers, "").expect("allowed signers");
    clinic
        .quoin()
        .args(["formal-rules", "coverage", "--repo", "."])
        .args(["--module", "criteria", "--json"])
        .arg("--engineering-assurance")
        .arg(tool)
        .arg("--allowed-signers")
        .arg(signers)
        .output()
        .expect("quoin runs")
}

/// Both commands stop without an answer and name the run of the 22nd.
fn assert_both_refuse(clinic: &Clinic, named: &str) {
    let matrix = clinic
        .quoin()
        .args(["matrix", "--repo", ".", "--module", "criteria", "--json"])
        .output()
        .expect("quoin runs");
    for output in [matrix, coverage(clinic)] {
        let text = stderr(&output);
        assert!(!output.status.success(), "{}", stdout(&output));
        assert_eq!(stdout(&output), "", "{text}");
        assert!(text.contains(named), "{text}");
        assert!(text.contains(&below_store("runs", 22)), "{text}");
    }
}

const DAMAGED: &str = "SUITE-AUTHZ at 2026-12-22T00:00:00Z: ";

/// A failing run stays the latest word of its suite when its companion is lost
/// or replaced.
#[trace("FR-276-AC-22", "FR-276-AC-24")]
#[test]
fn a_damaged_companion_does_not_let_an_earlier_pass_decide() {
    let clinic = with_analyses_on(&[21, 22]);
    let (whole, notices) = criterion(&clinic);
    assert_eq!(statuses(&whole), ["failed"]);
    assert!(whole.to_string().contains(&below_store("runs", 22)));
    assert!(!notices.contains(DAMAGED), "{notices}");

    let companion = stored("analysis-reports", 22);
    fs::remove_file(clinic.path(&companion)).expect("the companion");
    let (alone, notices) = criterion(&clinic);
    assert_eq!(alone, whole);
    assert!(notices.contains(DAMAGED), "{notices}");
    assert!(notices.contains("damaged-policy-analysis"), "{notices}");

    // The run says that it is another tool's, whatever its companion is.
    for day in [21, 22] {
        clinic.edit(
            &stored("runs", day),
            "cedar 4.14.1",
            "filament-analyze 0.3.0",
        );
    }
    fs::remove_file(clinic.path(&stored("analysis-reports", 21))).expect("the companion");
    let (other, notices) = criterion(&clinic);
    assert_eq!(statuses(&other), ["failed"]);
    assert!(!notices.contains(DAMAGED), "{notices}");
    clinic.write(
        &companion,
        r#"{"schema":"authorization-policy-analysis-result/v1"}"#,
    );
    let (foreign, notices) = criterion(&clinic);
    assert_eq!(foreign, other);
    assert!(notices.contains(DAMAGED), "{notices}");
}

/// An analysis without its run could have failed, however little is left of it.
#[trace("FR-276-AC-22")]
#[test]
fn a_lost_run_does_not_let_an_earlier_pass_decide() {
    let clinic = with_analyses_on(&[21, 22, 23]);
    assert_eq!(coverage(&clinic).status.code(), Some(0));
    let run = stored("runs", 22);
    let companion = stored("analysis-reports", 22);
    let whole = fs::read_to_string(clinic.path(&companion)).expect("the companion");

    fs::remove_file(clinic.path(&run)).expect("the run");
    clinic.write(&companion, "<<<<<<< HEAD");
    assert_both_refuse(&clinic, DAMAGED);
    clinic.write(&companion, &whole);
    assert_both_refuse(&clinic, DAMAGED);
    clinic.write(&run, "<<<<<<< HEAD");
    assert_both_refuse(&clinic, "is unreadable");
}

/// The recorded failure of one suite is not lost behind the pass of another.
#[trace("FR-276-AC-22")]
#[test]
fn a_lost_run_does_not_let_another_suite_decide() {
    let clinic = with_analyses_on(&[21]);
    let own = stored("runs", 21);
    let other = own.replace("SUITE-AUTHZ", "SUITE-OTHER");
    let text = fs::read_to_string(clinic.path(&own))
        .expect("the run")
        .replace("SUITE-AUTHZ", "SUITE-OTHER")
        .replace("cedar 4.14.1", "filament-analyze 0.3.0");
    fs::create_dir_all(clinic.path("spec/evidence/runs/SUITE-OTHER")).expect("suite directory");
    clinic.write(&other, &text);
    fs::remove_file(clinic.path(&own)).expect("the run");
    fs::remove_file(clinic.path(&stored("analysis-reports", 21))).expect("the companion");
    clinic.edit("spec/evidence/bindings.json", "SUITE-AUTHZ", "SUITE-OTHER");
    analyse(&clinic, 22);
    let (row, notices) = criterion(&clinic);
    assert!(statuses(&row).contains(&"failed"), "{row}");
    assert!(row.to_string().contains(&below_store("runs", 22)), "{row}");
    assert!(!notices.contains(DAMAGED), "{notices}");
    assert_eq!(coverage(&clinic).status.code(), Some(0));

    let run = stored("runs", 22);
    clinic.write(&run, "<<<<<<< HEAD");
    assert_both_refuse(&clinic, "is unreadable");
    fs::remove_file(clinic.path(&run)).expect("the run");
    assert_both_refuse(&clinic, DAMAGED);
}

/// The questions of an analysis are in no source file. Recording says so, and a
/// store that does not leaves the criterion without counted evidence.
#[trace("FR-030-AC-47", "FR-204-AC-10")]
#[test]
fn a_recorded_analysis_counts_by_its_stored_origins() {
    let clinic = with_analyses_on(&[21]);
    let path = clinic.path("spec/evidence/bindings.json");
    let mut store: Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("the store")).expect("JSON");
    let binding = store["bindings"][0].as_object_mut().expect("a binding");
    let origins = binding.remove("origins").expect("origins are stored");
    let origins = origins.as_object().expect("one per question");
    assert_eq!(
        origins.len(),
        binding["symbols"].as_array().expect("symbols").len()
    );
    assert!(
        origins.values().all(|origin| origin == "absent"),
        "{origins:?}"
    );
    let suites = |row: &Value| row["evidence_detail"]["bindings"].as_array().map(Vec::len);
    assert_eq!(suites(&criterion(&clinic).0), Some(1));
    assert_eq!(coverage(&clinic).status.code(), Some(0));

    fs::write(&path, store.to_string()).expect("a store without origins");
    let (row, _) = criterion(&clinic);
    assert_eq!(suites(&row), Some(0), "{row}");
    assert_eq!(
        row["evidence_detail"]["unevaluated"],
        json!(["test-origin"])
    );
}
