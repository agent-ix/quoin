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
    clinic
        .quoin()
        .args(["evidence", "record", "--module", "criteria", "--json"])
        .args(["--suite", "SUITE-AUTHZ", "--timestamp", STAMP])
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
            let written = tree(&clinic.path("spec/evidence"));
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

/// What the matrix says about the analysis evidence of FR-001-AC-1.
fn analysis_rows(clinic: &Clinic) -> Vec<Value> {
    let output = clinic
        .quoin()
        .args(["matrix", "--repo", ".", "--module", "criteria", "--json"])
        .output()
        .expect("quoin runs");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let matrix: Value = serde_json::from_slice(&output.stdout).expect("matrix JSON");
    matrix["requirements"]
        .as_array()
        .expect("requirements")
        .iter()
        .filter_map(|requirement| requirement["criteria"].as_array())
        .flatten()
        .find(|row| row["id"] == "FR-001-AC-1")
        .expect("the criterion")["analysis_evidence"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The result of a policy analysis is no differential report, so an Analysis
/// criterion that it names reads as it does for any run without a report.
#[trace("FR-276-AC-23")]
#[test]
fn a_policy_analysis_is_not_read_as_a_differential_report() {
    let clinic = with_criteria();
    clinic.edit(
        "spec/FR-001.md",
        "Billing never views a patient record. | Test |",
        "Billing never views a patient record. | Analysis |",
    );
    let results = clinic.path("result.json");
    fs::write(&results, SIX).expect("result file");
    let output = record(&clinic, &results, &CEDAR);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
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
    let analysis = analysis_rows(&clinic);

    // The same entries, recorded by a tool that supplies no companion.
    let key = "SUITE-AUTHZ/2026-12-22T00~3A00~3A00Z.json";
    clinic.edit(
        &format!("spec/evidence/runs/{key}"),
        "cedar 4.14.1",
        "other 4.14.1",
    );
    fs::remove_file(clinic.path(&format!("spec/evidence/analysis-reports/{key}")))
        .expect("no companion");
    let plain = analysis_rows(&clinic);
    assert_eq!(analysis, plain);
    let statuses: Vec<_> = plain
        .iter()
        .filter_map(|row| row["status"].as_str())
        .collect();
    assert!(!statuses.is_empty(), "{plain:?}");
    assert!(
        !statuses.contains(&"record-conflict") && !statuses.contains(&"qualified-record"),
        "{plain:?}"
    );
}
