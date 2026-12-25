// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the retained reports of the IT-007 cases must hold.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test assertions must report the unmet criterion"
)]

use super::{Decision, FIXTURE, Pilot};
use crate::customer_journey::Case;
use ix_trace_rs::trace;
use serde_json::{Value, json};

#[trace("IT-007-SC-03", "IT-007-SC-04")]
#[test]
fn the_fixture_marks_its_people_as_made_up_and_holds_every_decision() {
    let root = tempfile::tempdir().unwrap();
    let mut case = Case {
        root: root.path(),
        observations: vec![],
        observed_gaps: vec![],
    };
    case.setup(FIXTURE).unwrap();
    let pilot = Pilot::load(&mut case).unwrap();
    for decision in Decision::ALL {
        let entry = pilot.decision(decision).unwrap();
        for person in [&entry.reviewer, &entry.support_owner] {
            assert!(person.starts_with("Made-up "), "{person}");
        }
    }
    let path = case.repo("pilot.json");
    let mut raw: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    raw["people_are_made_up"] = json!(false);
    std::fs::write(&path, raw.to_string()).unwrap();
    let failure = Pilot::load(&mut case).err().unwrap();
    assert_eq!(failure.step, "pilot_people");
}

/// The value at `pointer` of every observation of `step`, in order.
fn facts(report: &Value, step: &str, pointer: &str) -> Vec<Value> {
    let observations = report["observations"].as_array().unwrap();
    let of_step = observations.iter().filter(|item| item["step"] == step);
    of_step
        .map(|item| {
            assert_eq!(item["matched"], true, "{item}");
            item["actual"].pointer(pointer).unwrap().clone()
        })
        .collect()
}

/// Whether the stand-in is queried once, and only after the last approval.
fn uses_stand_in_once_after_approvals(report: &Value) -> bool {
    let steps: Vec<_> = report["observations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["step"].as_str().unwrap())
        .collect();
    let first_use = steps.iter().position(|step| *step == "stand_in_trace");
    let last_approval = steps.iter().rposition(|step| *step == "receipt_decision");
    let uses = steps.iter().filter(|step| **step == "stand_in_trace");
    uses.count() == 1 && last_approval.is_some() && last_approval < first_use
}

#[trace("IT-007-SC-01")]
#[test]
fn a_use_of_the_stand_in_before_the_last_approval_is_found() {
    let (approval, used) = ("receipt_decision", "stand_in_trace");
    for (steps, expected) in [
        (vec![approval, approval, used], true),
        (vec![used, approval, used], false),
        (vec![approval, used, approval], false),
        (vec![approval, used, used], false),
        (vec![approval], false),
        (vec![used], false),
    ] {
        let observations: Vec<_> = steps.iter().map(|step| json!({"step": step})).collect();
        let report = json!({"observations": observations});
        let result = uses_stand_in_once_after_approvals(&report);
        assert_eq!(result, expected, "{steps:?}");
    }
}

fn assert_case(report: &Value, id: &str) {
    assert_eq!(report["case_id"], id);
    assert_eq!(report["actual_result"], "passed", "{}", report["failure"]);
    assert_eq!(report["matches_expected"], true);
    assert_eq!(report["client_acceptance"], "not_requested");
    assert_eq!(report["independent_rehearsal"], "not_performed");
    assert_eq!(report["cleanup"], "removed");
}

/// Assert the retained report of `REG11-FIRST-VALUE-01`.
pub(in crate::customer_journey) fn assert_first_value(report: &Value) {
    assert_case(report, "REG11-FIRST-VALUE-01");
    let refusals = facts(report, "first_value_decision", "/refusal");
    let expected = json!([
        "installation_only",
        "installation_only",
        "own_sample",
        "own_sample",
        "no_client_review",
        "other_report",
        "reviewer_not_named",
        "review_not_dated",
        "review_not_dated",
        "criterion_not_named",
        "other_criterion",
        "other_report",
        "rejected_by_reviewer",
        "other_report",
        null
    ]);
    assert_eq!(json!(refusals), expected);
    let states = facts(report, "first_value_decision", "/first_value");
    let (last, earlier) = states.split_last().unwrap();
    assert_eq!(last, "recorded");
    assert!(earlier.iter().all(|state| state == "pending"));
    let recorded = facts(report, "first_value_decision", "/recorded");
    let recorded = recorded.last().unwrap();
    assert_eq!(recorded["reviewer"], "Made-up Client Reviewer");
    assert_eq!(recorded["date"], "2026-12-07");
    assert_eq!(recorded["criterion"], "FR-001-AC-1");
    let files = facts(report, "review_files", "/files");
    let [sample, stand_in] = files.as_slice() else {
        panic!("files of two repositories: {files:?}");
    };
    assert_ne!(sample["trace_sha256"], stand_in["trace_sha256"]);
    for name in ["trace_sha256", "report_sha256", "source_sha256"] {
        assert_eq!(recorded[name], stand_in[name]);
        assert_eq!(recorded[name].as_str().unwrap().len(), 64);
    }

    assert!(uses_stand_in_once_after_approvals(report));
}

/// Assert the retained report of `REG11-CLOSEOUT-01`.
pub(in crate::customer_journey) fn assert_closeout(report: &Value) {
    assert_case(report, "REG11-CLOSEOUT-01");
    assert!(uses_stand_in_once_after_approvals(report));
    let decisions = facts(report, "evaluation_decision", "/input/decision");
    let refusals = facts(report, "evaluation_decision", "/refusal");
    for decision in Decision::ALL {
        let decision = json!(decision);
        let mut rows = decisions.iter().zip(&refusals);
        assert!(
            rows.any(|(it, refusal)| *it == decision && refusal.is_null()),
            "{decision}"
        );
    }
    let handoffs = facts(report, "evaluation_handoff", "/refusal");
    let expected = json!([
        "no_accepted_decision",
        "handoff_not_accepted",
        "not_the_support_owner",
        null,
        "evaluation_ended",
        "evaluation_ended"
    ]);
    assert_eq!(json!(handoffs), expected);
    let cancellations = facts(report, "evaluation_cancellation", "/refusal");
    let one = [
        json!("not_dated"),
        json!("person_not_named"),
        json!("reason_missing"),
        Value::Null,
    ];
    assert_eq!(cancellations, [one.clone(), one].concat());

    let unresolved = facts(report, "evaluation_closeout", "/unresolved");
    assert_eq!(unresolved.len(), 16);
    assert_eq!(unresolved[0], json!(["evaluation_not_ended"]));
    for refused in unresolved[1..10].chunks(3) {
        let all = json!([
            "access_unresolved",
            "retention_unresolved",
            {"item_unresolved": "setup deviation"}
        ]);
        let copy = json!(["residual_access"]);
        let unexplained = json!(["residual_access", "retention_unresolved"]);
        assert_eq!(refused, [all, unexplained, copy]);
    }
    for closed in unresolved[10..].chunks(2) {
        assert_eq!(closed, [json!([]), json!(["already_closed"])]);
    }
    let values = facts(report, "evaluation_record", "/first_value");
    let has_value: Vec<_> = values.iter().map(|value| !value.is_null()).collect();
    assert_eq!(has_value, [true, false, true]);
}
