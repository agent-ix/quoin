// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The generated questions, answered by the real analyzer.
//!
//! Run separately on the tagged release source. Run it from the repository
//! root with the absolute paths of the programs:
//!
//! ```sh
//! QUOIN_TEST_ENGINEERING_ASSURANCE=/abs/engineering-assurance \
//! QUOIN_TEST_CEDAR=/abs/cedar QUOIN_TEST_CVC5=/abs/cvc5 \
//!   make policy-analysis-real-test
//! ```

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

use super::evidence::{record, with_criteria};
use super::{Clinic, stderr};

const BILLING: &str = "never-permits:ROLE-billing:view:ASSET-patient-record";

fn program(variable: &str) -> String {
    std::env::var(variable).expect(variable)
}

fn analyze(clinic: &Clinic) -> Output {
    Command::new(program("QUOIN_TEST_ENGINEERING_ASSURANCE"))
        .current_dir(clinic.repo.path())
        .args(["cedar-analysis", "--questions"])
        .arg(clinic.path("out/question-set.json"))
        .arg("--result")
        .arg(clinic.path("result.json"))
        .args(["--cedar", &program("QUOIN_TEST_CEDAR")])
        .args(["--cedar-version", "4.14.1"])
        .args(["--cvc5", &program("QUOIN_TEST_CVC5")])
        .args(["--cvc5-version", "1.3.1"])
        .output()
        .expect("the analyzer runs")
}

/// Generate, analyze and record; the billing question and its run entry.
fn answer(clinic: &Clinic) -> (Value, Value) {
    clinic.generate("out", &[]);
    let output = analyze(clinic);
    let bytes = fs::read(clinic.path("result.json"))
        .map_err(|_| stderr(&output))
        .expect("the analyzer writes a result");
    let result: Value = serde_json::from_slice(&bytes).expect("result JSON");
    assert_eq!(result["questions"][0]["id"], BILLING);

    let arguments = ["--tool", "cedar 4.14.1", "--adapter", "cedar-analysis"];
    let recorded = record(clinic, &clinic.path("result.json"), &arguments);
    assert_eq!(recorded.status.code(), Some(0), "{}", stderr(&recorded));
    let response: Value = serde_json::from_slice(&recorded.stdout).expect("JSON response");
    let path = response["run_path"].as_str().expect("the run path");
    let run: Value = serde_json::from_slice(&fs::read(clinic.path(path)).expect("the run record"))
        .expect("run JSON");
    (result["questions"][0].clone(), run["entries"][0].clone())
}

fn assert_refuted(clinic: &Clinic, role: &str) {
    let (question, entry) = answer(clinic);
    assert_eq!(question["verdict"], "does_not_hold");
    let witness = question["steps"][0]["counterexample"]
        .as_str()
        .expect("a counterexample");
    assert!(witness.contains(&format!("Role::\"{role}\"")), "{witness}");
    assert_eq!(entry["outcome"], "fail");
}

#[trace("FR-275-AC-11", "FR-275-AC-13")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "needs the real engineering-assurance, cedar and cvc5 programs; see the module text"
)]
fn the_real_analyzer_answers_the_generated_question() {
    let clinic = with_criteria();
    let (question, entry) = answer(&clinic);
    assert_eq!(question["verdict"], "holds", "{question}");
    assert_eq!(entry["outcome"], "pass");
    let clinician = fs::read_to_string(clinic.path("policies/clinic.cedar")).expect("policy");

    // The policy also grants billing.
    let clinic = with_criteria();
    let billing = clinician.replace("clinician", "billing");
    clinic.write("policies/clinic.cedar", &format!("{clinician}{billing}"));
    assert_refuted(&clinic, "billing");

    // Roles can nest, so billing can itself be a clinician.
    let clinic = with_criteria();
    fs::copy(
        clinic.path("policies/nested.cedarschema"),
        clinic.path("policies/clinic.cedarschema"),
    )
    .expect("the nesting schema");
    assert_refuted(&clinic, "clinician");

    // The policy grants a role that no record grants the access.
    let clinic = with_criteria();
    fs::copy(
        clinic.path("policies/via-other.cedar"),
        clinic.path("policies/clinic.cedar"),
    )
    .expect("the wider policy");
    assert_refuted(&clinic, "auditor");

    // Nothing to ask: the analyzer refuses before it starts Cedar.
    let clinic = with_criteria();
    clinic.record(
        "ROLE-billing",
        "role",
        "relationships:\n  - {type: grants, target: PERM-view-record}\n",
    );
    clinic.generate("out", &[]);
    let output = analyze(&clinic);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let refusal: Value = serde_json::from_slice(&output.stdout).expect("the typed error");
    assert_eq!(refusal["code"], "cedar_analysis_no_questions", "{refusal}");
    assert!(!clinic.path("result.json").exists());
}
