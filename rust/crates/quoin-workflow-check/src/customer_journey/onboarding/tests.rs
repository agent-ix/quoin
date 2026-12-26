// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Admission and evidence oracles for the IT-005 synthetic rehearsal.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test assertions must report the unmet criterion"
)]

use super::account::STATED_STACK;
use super::{ACCOUNT, Account, Denial, Gate, Kind, Phase, is_fixture_claim};
use crate::customer_journey::Case;
use crate::customer_journey::stack::{Tools, tests::tools};
use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::cell::Cell;

#[cfg(target_os = "linux")]
fn check_product_binders(report: &Value, group_key: &str) {
    let rows = report[group_key]
        .as_array()
        .expect("product report groups")
        .iter()
        .flat_map(|group| group["criteria"].as_array().expect("criterion group"))
        .filter(|row| row["id"] == "FR-001-AC-1")
        .collect::<Vec<_>>();
    assert!(
        !rows.is_empty(),
        "{group_key}: product criterion is missing"
    );
    for row in &rows {
        let binders = row["binders"].as_array().expect("criterion binders");
        assert!(
            binders.iter().any(|binder| {
                binder["path"]
                    == "rust/crates/quoin-cli/tests/integration/tc_fr001_fr002_cli_contract.rs"
                    && binder["qualified_name"]
                        == "tc_fr001_target_value_syntaxes_bind_and_repeated_targets_accumulate"
            }),
            "{group_key}: authentic CLI binder missing: {binders:?}"
        );
        assert!(
            binders.iter().all(|binder| {
                let path = binder["path"].as_str().expect("binder path");
                let symbol = binder["qualified_name"].as_str().expect("binder name");
                !path.contains("/fixtures/customer-journey/")
                    && !matches!(symbol, "sample_link" | "stand_in_link")
            }),
            "{group_key}: synthetic fixture binder leaked: {binders:?}"
        );
    }
    eprintln!(
        "{group_key}: {} product FR-001-AC-1 row(s) contain the authentic CLI binder and no synthetic fixture binders",
        rows.len()
    );
}

#[cfg(target_os = "linux")]
#[trace("IT-005-SC-05")]
#[test]
#[ignore = "requires ACCEPTANCE_STACK, the stack file of the products under test, and installed product trace modules"]
fn product_trace_discovery_excludes_synthetic_source_assets() {
    use std::{env, path::Path, process::Command};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let stack = env::var("ACCEPTANCE_STACK").expect("the path of a stack file");
    let tools = Tools::read(Path::new(&stack)).expect("stack file");
    for (tool, arguments, group_key) in [
        (
            &tools.quoin,
            ["matrix", "--repo", ".", "--json"],
            "requirements",
        ),
        (
            &tools.quire,
            ["coverage", "--scope", ".", "--json"],
            "coverage_matrix",
        ),
    ] {
        let output = Command::new(&tool.executable)
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run product trace discovery");
        assert!(
            output.status.success(),
            "{arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).expect("product report JSON");
        check_product_binders(&report, group_key);
    }
}

#[trace("IT-005-SC-03")]
#[test]
fn a_trace_claim_may_name_no_digest_but_never_another_one() {
    let claim = json!({"trace_id":"FR-001-AC-1", "symbol":"stand_in_link", "path":"src/check.rs", "line":6, "form":"rust-trace-attribute", "language":"rust", "confidence":"structural"});
    let with = |digest: &str| {
        let mut claim = claim.clone();
        claim["sha256"] = json!(digest);
        claim
    };
    for (verifies, expected) in [
        (json!([claim]), true),
        (json!([with("read")]), true),
        (json!([with("other")]), false),
        (json!([claim, claim]), false),
        (json!([]), false),
    ] {
        let result = is_fixture_claim(Some(&verifies), "stand_in_link", "read");
        assert_eq!(result, expected, "{verifies}");
    }
}

#[trace("IT-005-SC-02", "IT-005-SC-03", "IT-005-SC-04")]
#[test]
fn each_required_receipt_gates_the_query_callback() {
    let account: Account = serde_json::from_str(ACCOUNT).unwrap();
    for missing in Kind::ALL {
        let mut gate = Gate::new();
        gate.support_environment();
        let calls = Cell::new(0);
        let query = |phase| {
            assert_eq!(phase, Phase::Ready);
            calls.set(calls.get() + 1);
        };
        for present in Kind::ALL.into_iter().filter(|kind| *kind != missing) {
            assert!(gate.receive(account.prerequisite(present, 1).unwrap(), 5));
        }
        let expected = match missing {
            Kind::Scope => Denial::UnconfirmedScope,
            Kind::Environment => Denial::UnsupportedEnvironment,
            Kind::Access => Denial::DelayedAccessApproval,
        };
        assert_eq!(gate.attempt(5, query), Err(expected));
        assert_eq!(calls.get(), 0);
        assert_eq!(gate.phase, Phase::Blocked);
        assert!(gate.receive(account.prerequisite(missing, 1).unwrap(), 5));
        assert_eq!(gate.attempt(5, query), Ok(()));
        assert_eq!(calls.get(), 1);
        gate.change_scope();
        assert_eq!(gate.phase, Phase::Intake);
        for kind in Kind::ALL {
            assert!(!gate.receive(account.prerequisite(kind, 1).unwrap(), 6));
        }
        assert_eq!(gate.attempt(6, query), Err(Denial::ChangedScope));
        assert!(gate.receive(account.prerequisite(Kind::Scope, 2).unwrap(), 6));
        assert!(gate.receive(account.prerequisite(Kind::Environment, 2).unwrap(), 6));
        assert!(!gate.receive(account.prerequisite(Kind::Access, 2).unwrap(), 6));
        assert_eq!(gate.attempt(6, query), Err(Denial::ChangedScope));
        gate.withdraw();
        assert!(!gate.receive(account.prerequisite(Kind::Scope, 2).unwrap(), 7));
        assert_eq!(gate.attempt(7, query), Err(Denial::Withdrawn));
        assert_eq!(calls.get(), 1);
        assert_eq!(gate.admitted_queries, 1);
        assert_eq!(gate.blocked_days.len(), 2);
    }
}

#[trace("IT-005-SC-02", "IT-005-SC-03")]
#[test]
fn incorrect_or_late_receipts_and_unsupported_environment_do_not_authorize() {
    let account: Account = serde_json::from_str(ACCOUNT).unwrap();
    let mut gate = Gate::new();
    assert!(!gate.receive(account.prerequisite(Kind::Environment, 1).unwrap(), 3));
    gate.support_environment();
    assert!(gate.receive(account.prerequisite(Kind::Scope, 1).unwrap(), 3));
    assert!(gate.receive(account.prerequisite(Kind::Environment, 1).unwrap(), 3));
    assert!(!gate.receive(account.prerequisite(Kind::Access, 1).unwrap(), 4));
    assert_eq!(gate.attempt(4, |_| ()), Err(Denial::DelayedAccessApproval));
    for (pointer, wrong) in [
        ("/prerequisites/2/route", "write access"),
        ("/prerequisites/2/version", "scope-v2"),
        ("/prerequisites/2/owner", "Engineering"),
        ("/prerequisites/2/receipt/id", "unconfirmed"),
        ("/prerequisites/2/receipt/approver", "Delivery"),
    ] {
        let mut raw: Value = serde_json::from_str(ACCOUNT).unwrap();
        *raw.pointer_mut(pointer).unwrap() = json!(wrong);
        let corrupted: Account = serde_json::from_value(raw).unwrap();
        let mut candidate = Gate::new();
        candidate.support_environment();
        assert!(candidate.receive(corrupted.prerequisite(Kind::Scope, 1).unwrap(), 5));
        assert!(candidate.receive(corrupted.prerequisite(Kind::Environment, 1).unwrap(), 5));
        assert!(!candidate.receive(corrupted.prerequisite(Kind::Access, 1).unwrap(), 5));
        assert_eq!(
            candidate.attempt(5, |_| ()),
            Err(Denial::DelayedAccessApproval)
        );
        assert_eq!(candidate.admitted_queries, 0);
    }
}

#[trace("IT-005-SC-01", "IT-005-SC-03")]
#[test]
fn incomplete_handoff_and_missing_prerequisite_records_fail_fixture_validation() {
    for (pointer, bad, expected_step) in [
        ("/plan/criterion", json!(""), "handoff_scope"),
        ("/plan/access_approver", json!(""), "handoff_scope"),
        (
            "/prerequisites/2/route",
            json!("write access"),
            "prerequisite_records",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut case = Case {
            root: root.path(),
            observations: vec![],
            observed_gaps: vec![],
        };
        case.setup(super::FIXTURE).unwrap();
        let mut raw: Value = serde_json::from_str(ACCOUNT).unwrap();
        *raw.pointer_mut(pointer).unwrap() = bad;
        std::fs::write(case.repo("account.json"), raw.to_string()).unwrap();
        let tools = tools(["/missing"; 4]);
        let failure = Account::load(&mut case, &tools).err().unwrap();
        assert_eq!(failure.step, expected_step);
        assert_eq!(failure.reason, "assertion_failed");
    }
}

fn observations(report: &Value, step: &str) -> Vec<Value> {
    report["observations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["step"] == step)
        .map(|item| {
            assert_eq!(item["matched"], true, "unmatched {step}");
            item["actual"].clone()
        })
        .collect()
}

fn assert_account_report(report: &Value) {
    assert_eq!(report["case_id"], "REG11-ONBOARDING-01");
    assert_eq!(report["actual_result"], "passed");
    assert_eq!(report["matches_expected"], true);
    assert_eq!(report["cleanup"], "removed");
    assert_eq!(report["activity"], "automated_regression");
    assert_eq!(report["independent_rehearsal"], "not_performed");
    assert_eq!(report["client_acceptance"], "not_requested");
    assert!(!report.to_string().contains(super::CUSTOMER));
    assert_eq!(
        report["input_sha256"].as_array().unwrap().len(),
        super::FIXTURE.len()
    );
    let handoff = observations(report, "handoff_record");
    assert_eq!(handoff.len(), 1);
    assert_eq!(handoff[0]["promise_status"], "question_excluded");
    let input: Value = serde_json::from_str(ACCOUNT).unwrap();
    assert_eq!(handoff[0]["plan"], input["plan"]);
    assert_eq!(handoff[0]["promise"], input["unconfirmed_promise"]);
    assert_eq!(handoff[0]["delivery_owner"], "Delivery");
    assert_eq!(handoff[0]["technical_lead"], "Engineering");
    assert_eq!(handoff[0]["scope_approver"], "scope approver");
    let prerequisites = observations(report, "prerequisite_plan");
    let receipts = prerequisites[0].as_array().unwrap();
    let stack = &report["supported_stack"];
    let environment = format!(
        "{}; quoin {}",
        stack["quire"]["version"].as_str().unwrap(),
        stack["quoin"]["version"].as_str().unwrap()
    );
    assert_eq!(receipts.len(), 6);
    for (actual, planned) in receipts
        .iter()
        .zip(input["prerequisites"].as_array().unwrap())
    {
        assert_eq!(actual["prerequisite"], planned["kind"]);
        assert_eq!(actual["scope_revision"], planned["revision"]);
        assert_eq!(actual["approved_route"], planned["route"]);
        if planned["kind"] == "environment" {
            assert_eq!(planned["version"], STATED_STACK);
            assert_eq!(actual["version"], environment);
        } else {
            assert_eq!(actual["version"], planned["version"]);
        }
        assert_eq!(actual["owner"], planned["owner"]);
        assert_eq!(
            actual["due_date"],
            format!("2026-12-{:02}", planned["due_day"].as_u64().unwrap())
        );
        if planned["receipt"].is_null() {
            assert_eq!(actual["receipt"], Value::Null);
        } else {
            assert_eq!(actual["receipt"]["id"], planned["receipt"]["id"]);
            assert_eq!(
                actual["receipt"]["approver"],
                planned["receipt"]["approver"]
            );
            assert_eq!(
                actual["receipt"]["date"],
                format!("2026-12-{:02}", planned["receipt"]["day"].as_u64().unwrap())
            );
        }
    }
    assert_eq!(receipts[2]["due_date"], "2026-12-03");
    assert_eq!(receipts[2]["receipt"]["date"], "2026-12-05");
    assert_eq!(receipts[5]["receipt"], Value::Null);
}

fn assert_gate_report(report: &Value) {
    let gates = observations(report, "access_decision");
    assert_eq!(
        gates,
        vec![
            json!({"day":1,"scope_revision":1,"phase":"blocked","denial":"unconfirmed_scope","stand_in_queries":0}),
            json!({"day":2,"scope_revision":1,"phase":"blocked","denial":"unsupported_environment","stand_in_queries":0}),
            json!({"day":3,"scope_revision":1,"phase":"blocked","denial":"delayed_access_approval","stand_in_queries":0}),
            json!({"day":4,"scope_revision":1,"phase":"blocked","denial":"delayed_access_approval","stand_in_queries":0}),
            json!({"day":5,"scope_revision":1,"phase":"ready","denial":null,"stand_in_queries":1}),
            json!({"day":6,"scope_revision":2,"phase":"blocked","denial":"changed_scope","stand_in_queries":1}),
            json!({"day":6,"scope_revision":2,"phase":"blocked","denial":"changed_scope","stand_in_queries":1}),
            json!({"day":7,"scope_revision":2,"phase":"closed","denial":"withdrawn","stand_in_queries":1}),
        ]
    );
    assert_eq!(
        observations(report, "trace_result"),
        vec![
            json!({"repository":"sample","criterion":"FR-001-AC-1","symbol":"sample_link","label":"sample","first_value":"pending"}),
            json!({"repository":"stand-in","criterion":"FR-001-AC-1","symbol":"stand_in_link","label":"synthetic stand-in","first_value":"pending"}),
        ]
    );
    let steps: Vec<_> = report["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["step"].as_str().unwrap())
        .collect();
    let position = |step| {
        steps
            .iter()
            .position(|candidate| *candidate == step)
            .unwrap()
    };
    assert!(position("sample_trace") < position("ready_before_query"));
    assert!(position("ready_before_query") < position("stand_in_trace"));
    assert_eq!(
        observations(report, "ready_before_query"),
        vec![json!(true)]
    );
    assert_eq!(observations(report, "stand_in_trace").len(), 1);
    assert_eq!(observations(report, "sample_trace").len(), 1);
    assert_eq!(
        observations(report, "trace_link"),
        vec![json!(true), json!(true)]
    );
    assert_eq!(observations(report, "return_to_intake"), vec![json!(true)]);
    let receipt_decisions = observations(report, "receipt_decision");
    assert_eq!(
        receipt_decisions,
        vec![
            json!({"day":2,"prerequisite":"scope","revision":1,"accepted":true}),
            json!({"day":2,"prerequisite":"environment","revision":1,"accepted":false}),
            json!({"day":3,"prerequisite":"environment","revision":1,"accepted":true}),
            json!({"day":3,"prerequisite":"access","revision":1,"accepted":false}),
            json!({"day":5,"prerequisite":"access","revision":1,"accepted":true}),
            json!({"day":6,"prerequisite":"scope","revision":1,"accepted":false}),
            json!({"day":6,"prerequisite":"environment","revision":1,"accepted":false}),
            json!({"day":6,"prerequisite":"access","revision":1,"accepted":false}),
            json!({"day":6,"prerequisite":"scope","revision":2,"accepted":true}),
            json!({"day":6,"prerequisite":"environment","revision":2,"accepted":true}),
            json!({"day":6,"prerequisite":"access","revision":2,"accepted":false}),
            json!({"day":7,"prerequisite":"scope","revision":2,"accepted":false}),
        ]
    );
}

fn assert_close_report(report: &Value) {
    let close = observations(report, "day_7_decision");
    assert_eq!(close.len(), 1);
    assert_eq!(close[0]["kickoff"], "2026-12-01");
    assert_eq!(close[0]["day_7"], "2026-12-07");
    assert_eq!(
        close[0]["blocked_days"],
        json!({"unconfirmed_scope":1,"unsupported_environment":1,"delayed_access_approval":2,"changed_scope":1})
    );
    assert_eq!(close[0]["decision"], "close_withdrawn");
    assert_eq!(close[0]["first_value"], "pending");
    assert_eq!(close[0]["handoff"], "not_completed");
    assert_eq!(close[0]["client_data"], "none");
    assert_eq!(close[0]["next_owner"], "Delivery");
    assert_eq!(close[0]["next_date"], "2026-12-07");
}

/// Assert the retained output of the actual released-tool replay, including
/// the distinct query labels, exact gate steps and calendar accounting.
pub(in crate::customer_journey) fn assert_rehearsal(report: &Value) {
    assert_account_report(report);
    assert_gate_report(report);
    assert_close_report(report);
}
