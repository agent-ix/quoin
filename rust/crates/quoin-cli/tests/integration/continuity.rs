// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin continuity` over a repository of records (FR-308).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

use super::access_modules;
use super::recovery::{Files, copy, plant, record, remove, replace};

const AT: &str = "2026-12-10T00:00:00Z";
const PLAN: &str = "ix://example/plant/RUN";

const WORKAROUND: &str = "| ORDERS | Take orders on paper forms | 480 | 2026-11-12 | passed |\n";
const STEPS: &str = "| ORDERS | 2 | Enter the forms once the system is back. | CLERK |\n\
                     | ORDERS | 1 | Hand out the paper forms. | CLERK |\n";
const SITE: &str = "| ORDERS | Main office | The warehouse office |\n";
const STAFF: &str = "| ORDERS | CLERK | 2 |\n";
const CONTACT: &str = "| ORDERS | Carrier | Labels are written by hand | Printed list |\n";

fn section(heading: &str, columns: &str, rows: &str) -> String {
    let rule = "---|".repeat(columns.matches('|').count() - 1);
    format!("\n## {heading}\n\n{columns}\n|{rule}\n{rows}")
}

/// The systems DB, API and APP with a plan that keeps ORDERS going, and
/// INVOICES, which no plan names.
fn orders() -> Files {
    let mut files = plant();
    let (_, plan) = files
        .iter_mut()
        .find(|(name, _)| name == "RUN.md")
        .expect("plan");
    *plan = plan.replacen(
        "object: runbook\n",
        "object: runbook\nplan_form: recovery_plan\nrelationships:\n  \
         - {type: continues, target: \"ORDERS\"}\n",
        1,
    );
    for (heading, columns, rows) in [
        (
            "Manual Workarounds",
            "| Process | Workaround | Lasts Minutes | Last Tried | Result |",
            WORKAROUND,
        ),
        (
            "Workaround Steps",
            "| Process | Order | Step | Role |",
            STEPS,
        ),
        ("Work Sites", "| Process | If Closed | Work From |", SITE),
        ("Minimum Staff", "| Process | Role | People |", STAFF),
        (
            "Contacts",
            "| Process | Contact | Reason | List Kept At |",
            CONTACT,
        ),
    ] {
        plan.push_str(&section(heading, columns, rows));
    }
    files.push(record(
        "ORDERS",
        "process",
        "criticality: critical\n",
        &[],
        "",
    ));
    files.push(record(
        "INVOICES",
        "process",
        "criticality: critical\n",
        &[],
        "",
    ));
    files.push(record("CLERK", "position", "", &[], ""));
    files
}

fn run(files: &Files, process: &str) -> Output {
    let scratch = tempfile::tempdir().expect("scratch");
    let root = scratch.path().join("member");
    fs::create_dir_all(&root).expect("member");
    for (name, text) in files {
        fs::write(root.join(name), text).expect("record");
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["continuity", process, "--as-of", AT, "--repo"])
        .arg(format!("example/plant={}", root.display()));
    for module in access_modules::roots(scratch.path(), &[]) {
        command.arg("--module").arg(module);
    }
    command.output().expect("run quoin")
}

fn answer(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn codes(answer: &Value) -> Vec<String> {
    answer["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .map(|gap| gap["code"].as_str().expect("code").to_owned())
        .collect()
}

/// Change the plan, and expect exactly these gaps.
#[track_caller]
fn plan_with(from: &str, to: &str, expected: &[&str]) -> Value {
    let mut files = orders();
    replace(&mut files, "RUN.md", from, to);
    let answer = answer(&run(&files, "ORDERS"));
    assert_eq!(codes(&answer), expected, "{answer:#}");
    assert_eq!(answer["complete"], expected.is_empty());
    answer
}

#[test]
#[trace("FR-308-AC-1")]
fn a_process_gives_its_workaround_steps_sites_staff_contacts_and_last_try() {
    for name in ["ORDERS", "ix://example/plant/ORDERS"] {
        let answer = answer(&run(&orders(), name));
        assert_eq!(answer["gaps"], json!([]), "{answer:#}");
        assert_eq!(answer["complete"], true);
        assert_eq!(answer["schema"], "quoin.continuity/v1");
        assert_eq!(answer["process"], "ix://example/plant/ORDERS");
        assert_eq!(answer["title"], "ORDERS title");
        assert_eq!(answer["criticality"], "critical");
        assert_eq!(answer["plans"].as_array().map(Vec::len), Some(1));
        let plan = &answer["plans"][0];
        assert_eq!(plan["record"], PLAN);
        assert_eq!(plan["max_downtime_minutes"], 240);
        assert_eq!(
            plan["workarounds"],
            json!([{
                "workaround": "Take orders on paper forms",
                "lasts_minutes": 480,
                "last_tried": "2026-11-12",
                "result": "passed",
            }])
        );
        let role = "ix://example/plant/CLERK";
        assert_eq!(
            plan["steps"],
            json!([
                {"order": 1, "step": "Hand out the paper forms.", "role": role},
                {"order": 2, "step": "Enter the forms once the system is back.", "role": role},
            ])
        );
        assert_eq!(
            plan["work_sites"],
            json!([{"if_closed": "Main office", "work_from": "The warehouse office"}])
        );
        assert_eq!(plan["minimum_staff"], json!([{"role": role, "people": 2}]));
        assert_eq!(
            plan["contacts"],
            json!([{
                "contact": "Carrier",
                "reason": "Labels are written by hand",
                "list_kept_at": "Printed list",
                "readable_during_outage": true,
            }])
        );
    }
}

#[test]
#[trace("FR-308-AC-2")]
fn a_process_without_a_workaround_is_a_gap_and_a_draft_is_none() {
    let none = answer(&run(&orders(), "INVOICES"));
    assert_eq!(codes(&none), ["no_workaround"], "{none:#}");
    assert_eq!(none["plans"], json!([]));
    assert_eq!(none["complete"], false);

    let draft = plan_with(
        "plan_form: recovery_plan",
        "plan_form: recovery_draft",
        &["no_workaround"],
    );
    assert_eq!(draft["plans"], json!([]));
    assert!(draft["gaps"].to_string().contains("only a draft"));

    plan_with(WORKAROUND, "", &["no_workaround"]);
    plan_with(
        "plan_form: recovery_plan",
        "plan_form: something",
        &["no_workaround", "unreadable_runbook_form"],
    );
}

#[test]
#[trace("FR-308-AC-3")]
fn a_missing_part_and_a_value_that_names_nothing_are_gaps() {
    let of_invoices = |rows: &str| rows.replace("ORDERS", "INVOICES");
    for (rows, code) in [
        (STEPS, "no_workaround_steps"),
        (SITE, "no_work_site"),
        (STAFF, "no_minimum_staff"),
        (CONTACT, "no_contacts"),
    ] {
        plan_with(rows, &of_invoices(rows), &[code]);
    }
    plan_with("CLERK | 2 |", "CLERK | 0 |", &["unreadable_value"]);
    plan_with(
        "CLERK | 2 |",
        "NOBODY | 2 |",
        &["step_role_without_staff", "unresolved_role"],
    );
    // A system does no work by hand.
    plan_with(
        "CLERK | 2 |",
        "APP | 2 |",
        &["step_role_without_staff", "unresolved_role"],
    );
    plan_with(
        "| ORDERS | 2 | Enter",
        "| ORDERS | 1 | Enter",
        &["unreadable_step_order"],
    );
    plan_with("| Main office |", "| |", &["empty_value"]);
    plan_with(
        SITE,
        "| ORDER | a | b |\n",
        &["no_work_site", "unresolved_process"],
    );
}

#[test]
#[trace("FR-308-AC-3")]
fn a_link_without_rows_and_rows_without_a_link_are_gaps() {
    let unlinked = plan_with(
        "target: \"ORDERS\"",
        "target: \"INVOICES\"",
        &["link_and_rows_differ"],
    );
    assert_eq!(unlinked["plans"].as_array().map(Vec::len), Some(1));

    let mut files = orders();
    replace(
        &mut files,
        "RUN.md",
        "target: \"ORDERS\"",
        "target: \"INVOICES\"",
    );
    let linked = codes(&answer(&run(&files, "INVOICES")));
    assert!(linked.contains(&"link_and_rows_differ".to_owned()));
    assert!(linked.contains(&"no_workaround".to_owned()));
}

#[test]
#[trace("FR-308-AC-4")]
fn a_workaround_that_failed_was_never_tried_or_is_too_short_is_a_gap() {
    for (from, to, code) in [
        (
            "2026-11-12 | passed",
            "2026-11-12 | failed",
            "workaround_failed",
        ),
        (
            "2026-11-12 | passed",
            "never | not-tried",
            "workaround_never_tried",
        ),
        (
            "2026-11-12 | passed",
            "2026-12-11 | passed",
            "workaround_try_in_future",
        ),
        ("2026-11-12 | passed", "never | passed", "unreadable_value"),
        (
            "2026-11-12 | passed",
            "last week | passed",
            "unreadable_value",
        ),
        ("| 480 |", "| 239 |", "workaround_shorter_than_outage"),
        ("| 480 |", "| a day |", "unreadable_value"),
        (
            WORKAROUND,
            "| ORDERS | By phone | 480 | 2026-11-12 | passed |\n\
             | ORDERS | On paper | 480 | 2026-11-12 | passed |\n",
            "several_workarounds",
        ),
    ] {
        plan_with(from, to, &[code]);
    }
    // As long as the outage may last, and tried on the day of the question.
    plan_with("| 480 | 2026-11-12", "| 240 | 2026-12-10", &[]);
    let mut files = orders();
    remove(&mut files, "RTG-APP.md");
    let unknown = answer(&run(&files, "ORDERS"));
    assert_eq!(codes(&unknown), ["no_recovery_target"], "{unknown:#}");
}

#[test]
#[trace("FR-308-AC-5")]
fn a_contact_list_only_on_a_system_that_is_down_is_a_gap() {
    let down = plan_with(
        "Printed list",
        "ix://example/plant/DB",
        &["contact_list_down"],
    );
    assert_eq!(
        down["plans"][0]["contacts"][0]["readable_during_outage"],
        false
    );
    // A second list of the same contact that can be read is enough.
    plan_with(
        CONTACT,
        &format!("{CONTACT}| ORDERS | Carrier | Labels are written by hand | DB |\n"),
        &[],
    );
    // Another contact with a list that can be read is not.
    plan_with(
        CONTACT,
        &format!("{CONTACT}| ORDERS | Bank | Payments wait | DB |\n"),
        &["contact_list_down"],
    );
    plan_with(
        "Printed list",
        "ix://example/plant/GONE",
        &["contact_list_down", "unresolved_list_place"],
    );
}

#[test]
#[trace("FR-308-AC-5")]
fn a_contact_list_on_a_system_that_needs_a_lost_one_is_a_gap() {
    let mut files = orders();
    copy(&mut files, "DB.md", "WIKI", &[]);
    replace(&mut files, "RUN.md", "Printed list", "WIKI");
    let apart = answer(&run(&files, "ORDERS"));
    assert_eq!(codes(&apart), Vec::<String>::new(), "{apart:#}");

    // WIKI needs PORTAL, which needs a system that the plan restores.
    copy(&mut files, "DB.md", "PORTAL", &[]);
    for (id, need) in [("WIKI", "PORTAL"), ("PORTAL", "DB")] {
        replace(
            &mut files,
            &format!("{id}.md"),
            "| n | owned_by_unit | UNIT |\n",
            &format!("| n | owned_by_unit | UNIT |\n| n | runs_on | {need} |\n"),
        );
    }
    let through = answer(&run(&files, "ORDERS"));
    assert_eq!(codes(&through), ["contact_list_down"], "{through:#}");
    assert!(
        through["plans"][0]["systems_down"]
            .to_string()
            .contains("WIKI")
    );

    // A need that names nothing can be a need of a lost system.
    replace(
        &mut files,
        "PORTAL.md",
        "| n | runs_on | DB |",
        "| n | runs_on | GONE |",
    );
    let unknown = answer(&run(&files, "ORDERS"));
    assert_eq!(
        codes(&unknown),
        ["contact_list_down", "unresolved_link"],
        "{unknown:#}"
    );
}

#[test]
#[trace("FR-308-AC-6")]
fn a_plan_without_continuity_parts_answers_recovery_as_before() {
    let ask = |files: &Files| {
        let scratch = tempfile::tempdir().expect("scratch");
        let root = scratch.path().join("member");
        fs::create_dir_all(&root).expect("member");
        for (name, text) in files {
            fs::write(root.join(name), text).expect("record");
        }
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(["recovery", "DB", "--as-of", AT, "--repo"])
            .arg(format!("example/plant={}", root.display()));
        for module in access_modules::roots(scratch.path(), &[]) {
            command.arg("--module").arg(module);
        }
        answer(&command.output().expect("run quoin"))
    };
    let mut plain = plant();
    replace(
        &mut plain,
        "RUN.md",
        "object: runbook\n",
        "object: runbook\nplan_form: recovery_plan\n",
    );
    let without = ask(&plain);
    // FR-309: this short plan states neither its steps nor its copies.
    assert_eq!(
        codes(&without),
        ["plan_place_not_stated", "unreadable_recovery_steps"]
    );
    assert_eq!(ask(&orders()), without);
}

#[test]
#[trace("FR-308-AC-7")]
fn what_is_no_process_is_refused_and_what_is_not_read_is_a_gap() {
    for (name, error) in [("NOTHING", "unknown_process"), ("APP", "not_a_process")] {
        let output = run(&orders(), name);
        assert!(!output.status.success());
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains(error), "{said}");
    }
    let mut files = orders();
    let (_, text) = record("ORDERS", "process", "", &[], "");
    files.push(("again.md".to_owned(), text));
    let output = run(&files, "ORDERS");
    assert!(String::from_utf8_lossy(&output.stderr).contains("ambiguous_process"));

    plan_with(
        "## Contacts\n",
        "## Contacts\n\n<!-- never closed\n",
        &["no_contacts", "unread_content"],
    );
    // A blank line ends the table, so the row after it is not read.
    plan_with(SITE, &format!("{SITE}\n{SITE}"), &["unread_content"]);
    plan_with(
        "| Process | Role | People |",
        "| Process | Role | Persons |",
        &["no_minimum_staff", "unread_content"],
    );
}

/// The record types of the operational module, from its own checkout.
#[test]
#[trace("FR-308-AC-1")]
fn the_example_plan_of_the_operational_module_is_answered() {
    let checkout = std::env::var_os("SPEC_OBJECTS_OPERATIONAL_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-operational"),
        PathBuf::from,
    );
    let records = checkout.join("tests/fixtures/recovery/spec");
    assert!(
        records.join("continuity_plan.md").is_file(),
        "spec-objects-operational checkout with a continuity plan: set SPEC_OBJECTS_OPERATIONAL_DIR"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["continuity", "PROC-001", "--as-of", AT, "--repo"])
        .arg(format!("example-org/example-kb={}", records.display()))
        .arg("--module")
        .arg(checkout.join("spec_objects_operational"))
        .arg("--module")
        .arg(checkout.join("tests/fixtures/modules/spec-objects-operational-test-governance"))
        .output()
        .expect("run quoin");
    let answer = answer(&output);
    assert_eq!(answer["gaps"], json!([]), "{answer:#}");
    assert_eq!(answer["plans"][0]["title"], "ExampleSystemContinuityPlan");
}
