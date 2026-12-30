// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What `quoin recovery` finds wrong with a complete plan before any drill
//! (FR-309).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use ix_trace_rs::trace;
use serde_json::Value;

use super::recovery::{Files, copy, plant, record, replace, run};

const AT: &str = "2026-12-10T00:00:00Z";
const STEPS: &str = "\n## Recovery Steps\n\n| Order | System | Owner | Stand-in | Expected Minutes | Check |\n|---|---|---|---|---:|---|\n\
| 1 | DB | LEAD | OTHER | 60 | It answers. |\n\
| 2 | API | LEAD | OTHER | 60 | It answers. |\n\
| 3 | APP | LEAD | OTHER | 60 | It answers. |\n";
const COPIES: &str = "\n## Plan Copies\n\n| Copy | Kept At |\n|---|---|\n| File | APP |\n| Printed | Both offices |\n";
const CONTACTS: &str = "\n## Contacts\n\n| Process | Contact | Reason | List Kept At |\n|---|---|---|---|\n\
| ORDERS | Carrier | Is told | APP |\n| ORDERS | Carrier | Is told | Printed list |\n";

/// DB, API and APP, each needing the one before, with a complete plan.
fn planned() -> Files {
    let mut files = plant();
    replace(
        &mut files,
        "RUN.md",
        "object: runbook\n",
        "object: runbook\nplan_form: recovery_plan\n",
    );
    let (_, plan) = files
        .iter_mut()
        .find(|(name, _)| name == "RUN.md")
        .expect("plan");
    plan.push_str(STEPS);
    plan.push_str(COPIES);
    plan.push_str(CONTACTS);
    files.push(record("OTHER", "principal", "", &[], ""));
    files.push(record("CREW", "team", "", &[], ""));
    files
}

fn answer(files: &Files, system: &str) -> Value {
    let output = run(files, system, AT);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

/// Every gap of an answer, as its code, the id of its record and its detail.
fn gaps(answer: &Value) -> Vec<(String, String, String)> {
    let plans = answer["restore_order"].as_array().expect("plans");
    let of_plans = plans
        .iter()
        .flat_map(|plan| plan["gaps"].as_array().expect("gaps"));
    let text = |gap: &Value, key: &str| gap[key].as_str().expect(key).to_owned();
    of_plans
        .chain(answer["gaps"].as_array().expect("gaps"))
        .map(|gap| {
            let record = text(gap, "record");
            let id = record.rsplit('/').next().unwrap_or_default().to_owned();
            (text(gap, "code"), id, text(gap, "detail"))
        })
        .collect()
}

/// Change one record, and expect one gap with this code, on this record, that
/// says `part`.
#[track_caller]
fn one_gap(name: &str, from: &str, to: &str, code: &str, on: &str, part: &str) {
    let mut files = planned();
    replace(&mut files, name, from, to);
    let answer = answer(&files, "DB");
    let found = gaps(&answer);
    assert_eq!(found.len(), 1, "{code}: {found:#?}");
    let (found_code, record, detail) = &found[0];
    assert_eq!((found_code.as_str(), record.as_str()), (code, on));
    assert!(detail.contains(part), "{detail}");
    assert_eq!(answer["complete"], false);
}

#[test]
#[trace("FR-309-AC-1")]
fn a_plan_that_holds_on_paper_has_no_gap() {
    for system in ["DB", "APP"] {
        let answer = answer(&planned(), system);
        assert_eq!(gaps(&answer), [], "{system}");
        assert_eq!(answer["complete"], true);
    }
}

#[test]
#[trace("FR-309-AC-1")]
fn a_step_names_an_owner_and_somebody_else_who_stands_in() {
    let step = "| 2 | API | LEAD | OTHER |";
    for (to, code, part) in [
        (
            "| 2 | API |  | OTHER |",
            "step_without_owner",
            "step 2 names nobody",
        ),
        (
            "| 2 | API | LEAD |  |",
            "step_without_stand_in",
            "step 2 names nobody",
        ),
        (
            "| 2 | API | LEAD | Somebody |",
            "step_without_stand_in",
            "`Somebody`",
        ),
        (
            "| 2 | API | LEAD | LEAD |",
            "step_without_stand_in",
            "the same",
        ),
        ("| 2 | API | DB | OTHER |", "step_without_owner", "`DB`"),
    ] {
        one_gap("RUN.md", step, to, code, "RUN", part);
    }
}

#[test]
#[trace("FR-309-AC-2")]
fn the_expected_time_counts_steps_side_by_side_once() {
    // 60 + 60 + 121 minutes in a row are over 240.
    one_gap(
        "RUN.md",
        "| 3 | APP | LEAD | OTHER | 60 |",
        "| 3 | APP | LEAD | OTHER | 121 |",
        "expected_time_over_target",
        "RUN",
        "APP is back after step 3, at 241 minutes, and its target allows 240",
    );
    // The same minutes with two systems that need nothing of each other.
    let apart = |owner: &str| {
        let mut files = planned();
        replace(&mut files, "API.md", "| n | depends_on | DB |\n", "");
        replace(
            &mut files,
            "RUN.md",
            "| 2 | API | LEAD | OTHER | 60 |",
            &format!("| 2 | API | {owner} | OTHER | 180 |"),
        );
        gaps(&answer(&files, "API"))
    };
    assert_eq!(apart("CREW"), []);
    // One person does the two steps one after the other.
    let one_person = apart("LEAD");
    assert_eq!(one_person.len(), 1, "{one_person:#?}");
    assert_eq!(one_person[0].0, "expected_time_over_target");
    assert!(one_person[0].2.contains("at 300 minutes"), "{one_person:?}");
}

#[test]
#[trace("FR-309-AC-3")]
fn a_backup_is_made_often_enough_for_the_target() {
    let often = "interval_minutes: 15\n";
    one_gap(
        "BKP-API.md",
        often,
        "interval_minutes: 16\n",
        "backup_interval_over_target",
        "BKP-API",
        "every 16 minutes, and the target allows 15",
    );
    one_gap(
        "BKP-API.md",
        often,
        "interval_minutes: often\n",
        "unreadable_value",
        "BKP-API",
        "interval_minutes",
    );
    // A second backup that is made often enough keeps the target.
    let mut files = planned();
    replace(&mut files, "BKP-API.md", often, "interval_minutes: 1440\n");
    copy(
        &mut files,
        "BKP-API.md",
        "BKP-API-2",
        &[
            ("interval_minutes: 1440", "interval_minutes: 15"),
            ("checked_on: 2026-12-01", "checked_on: 2026-11-30"),
        ],
    );
    assert_eq!(gaps(&answer(&files, "DB")), []);
}

#[test]
#[trace("FR-309-AC-4")]
fn a_key_is_not_held_on_a_system_that_is_not_back_yet() {
    let place = "`safe`";
    for holder in ["API", "APP"] {
        one_gap(
            "BKP-API.md",
            place,
            holder,
            "key_on_system_not_back",
            "BKP-API",
            &format!("only on ix://example/plant/{holder}"),
        );
    }
    one_gap(
        "BKP-API.md",
        place,
        "ix://example/plant/GONE",
        "unresolved_key_place",
        "BKP-API",
        "was not checked",
    );
    let mut files = planned();
    replace(&mut files, "BKP-API.md", place, "DB");
    assert_eq!(gaps(&answer(&files, "DB")), [], "DB is back before API");
}

#[test]
#[trace("FR-309-AC-5")]
fn a_plan_and_its_contact_lists_can_be_read_while_the_systems_are_down() {
    one_gap(
        "RUN.md",
        "| Printed | Both offices |\n",
        "",
        "plan_kept_on_system_it_restores",
        "RUN",
        "every copy",
    );
    one_gap(
        "RUN.md",
        COPIES,
        "",
        "plan_place_not_stated",
        "RUN",
        "not checked",
    );
    one_gap(
        "RUN.md",
        "| File | APP |",
        "| File | ix://example/plant/GONE |",
        "unresolved_plan_place",
        "RUN",
        "GONE",
    );
    one_gap(
        "RUN.md",
        "| ORDERS | Carrier | Is told | Printed list |\n",
        "",
        "contact_list_down",
        "RUN",
        "Carrier",
    );
}

#[test]
#[trace("FR-309-AC-6")]
fn a_step_starts_after_what_it_needs_is_back() {
    let mut files = planned();
    replace(&mut files, "RUN.md", "| 1 | DB | LEAD", "| 4 | DB | LEAD");
    let found = gaps(&answer(&files, "DB"));
    let codes: Vec<_> = found.iter().map(|(code, ..)| code.as_str()).collect();
    assert_eq!(codes, ["step_before_its_needs", "step_before_its_needs"]);
    assert!(
        found[0]
            .2
            .contains("before step 4 has brought back ix://example/plant/DB")
    );
    one_gap(
        "RUN.md",
        "| 3 | APP | LEAD | OTHER | 60 | It answers. |\n",
        "",
        "system_without_a_step",
        "RUN",
        "APP",
    );
}

#[test]
#[trace("FR-309-AC-7")]
fn what_cannot_be_read_is_not_taken_as_passed() {
    let read = "| 2 | API | LEAD | OTHER | 60 |";
    for (to, part) in [
        (
            "| 2 | API | LEAD | OTHER | an hour |",
            "minutes cannot be read",
        ),
        (
            "| 1 | API | LEAD | OTHER | 60 |",
            "no order number of its own",
        ),
        (
            "| 2 | GONE | LEAD | OTHER | 60 |",
            "no order number of its own",
        ),
    ] {
        one_gap("RUN.md", read, to, "unreadable_recovery_steps", "RUN", part);
    }
    one_gap(
        "RUN.md",
        "## Recovery Steps",
        "## Recovery Step List",
        "unreadable_recovery_steps",
        "RUN",
        "were not checked",
    );
}

#[test]
#[trace("FR-309-AC-8")]
fn an_ordinary_runbook_and_a_draft_are_not_checked_as_a_plan() {
    let wrong = |files: &mut Files| {
        replace(
            files,
            "RUN.md",
            "| 2 | API | LEAD | OTHER |",
            "| 2 | API |  |  |",
        );
    };
    let mut files = planned();
    wrong(&mut files);
    replace(&mut files, "RUN.md", "plan_form: recovery_plan\n", "");
    assert_eq!(gaps(&answer(&files, "DB")), []);
    let mut files = planned();
    wrong(&mut files);
    replace(&mut files, "RUN.md", "recovery_plan", "recovery_draft");
    let found = gaps(&answer(&files, "DB"));
    assert!(found.iter().all(|(code, ..)| code != "step_without_owner"));
}
