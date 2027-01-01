// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin recovery` over a repository of records (FR-305).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

use super::access_modules;

const AT: &str = "2026-12-10T00:00:00Z";
const APP: &str = "ix://example/plant/APP";

/// The files of one member, by name.
pub(super) type Files = Vec<(String, String)>;

pub(super) fn record(
    id: &str,
    kind: &str,
    fields: &str,
    links: &[(&str, &str)],
    body: &str,
) -> (String, String) {
    let mut text =
        format!("---\nid: {id}\ntitle: {id} title\ntype: {kind}\nobject: {kind}\n{fields}");
    if !links.is_empty() {
        text.push_str("relationships:\n");
        for (verb, target) in links {
            writeln!(text, "  - {{type: {verb}, target: \"{target}\"}}").expect("write");
        }
    }
    write!(text, "---\n# {id}\n\n{body}").expect("write");
    (format!("{id}.md"), text)
}

pub(super) fn rows(entries: &[(&str, &str)]) -> String {
    let mut body = "## Relationships\n\n| Name | Verb | Target |\n|---|---|---|\n".to_owned();
    for (verb, target) in entries {
        writeln!(body, "| n | {verb} | {target} |").expect("write");
    }
    body
}

/// A system with an owner, a target, a checked backup and a passed drill.
pub(super) fn system(id: &str, needs: &[&str]) -> Files {
    let mut links = vec![("owned_by_unit", "UNIT")];
    links.extend(needs.iter().map(|need| ("depends_on", *need)));
    let subject = |verb: &'static str| (verb, id);
    let (target, backup, drill) = (
        format!("RTG-{id}"),
        format!("BKP-{id}"),
        format!("DRL-{id}"),
    );
    vec![
        record(
            id,
            "governed_asset",
            "criticality: critical\n",
            &[],
            &rows(&links),
        ),
        record(
            &target,
            "recovery_target",
            "max_downtime_minutes: 240\nmax_data_loss_minutes: 15\ntest_interval_days: 180\n",
            &[subject("target_for"), ("set_by", "LEAD")],
            "",
        ),
        record(
            &backup,
            "backup",
            "interval_minutes: 15\nretention_days: 35\nchecked_on: 2026-12-01\ncheck_result: passed\n",
            &[subject("backs_up")],
            "## Location\n\n`second region`\n\n## Key\n\n`backup key`\n\n## Key Held At\n\n`safe`\n",
        ),
        record(
            &drill,
            "recovery_drill",
            "record_source: exercise\nenvironment: sandbox\nstarted: 2026-12-01T02:00Z\n\
             ended: 2026-12-01T04:30Z\nresult: passed\nmeasured_downtime_minutes: 150\n\
             measured_data_loss_minutes: 10\nvalidity_interval: {start: 2026-12-01, end: 2027-05-30}\n",
            &[
                subject("drills"),
                ("follows", "RUN"),
                ("restores_from", &backup),
                ("measured_against", &target),
                ("performed_by", "LEAD"),
            ],
            "## Steps\n\n| Step | Result | Finished At |\n|---|---|---|\n\
             | Restore | passed | 2026-12-01T03:00Z |\n| Check | passed | 2026-12-01T04:30Z |\n",
        ),
    ]
}

pub(super) fn shared(order: &[(u32, &str)]) -> Files {
    let mut body = "## Restore Order\n\n| Order | System |\n|---|---|\n".to_owned();
    for (number, system) in order {
        writeln!(body, "| {number} | {system} |").expect("write");
    }
    vec![
        record("UNIT", "organizational_unit", "", &[], ""),
        record("LEAD", "principal", "", &[], ""),
        record("RUN", "runbook", "", &[], &body),
    ]
}

/// APP depends on API, which depends on DB.
pub(super) fn plant() -> Files {
    let mut files = shared(&[(1, "DB"), (2, "API"), (3, "APP")]);
    files.extend(system("APP", &["API"]));
    files.extend(system("API", &["DB"]));
    files.extend(system("DB", &[]));
    files
}

pub(super) fn single() -> Files {
    let mut files = shared(&[(1, "APP")]);
    files.extend(system("APP", &[]));
    files
}

/// Replace `from`, which must be present, so that no case passes unchanged.
pub(super) fn replace(files: &mut Files, name: &str, from: &str, to: &str) {
    let (_, text) = files
        .iter_mut()
        .find(|(file, _)| file == name)
        .expect("fixture file");
    assert!(text.contains(from), "{name}: no {from:?}");
    *text = text.replacen(from, to, 1);
}

pub(super) fn remove(files: &mut Files, name: &str) {
    let before = files.len();
    files.retain(|(file, _)| file != name);
    assert_eq!(files.len() + 1, before, "no {name}");
}

/// A copy of the record `name` under another id.
pub(super) fn copy(files: &mut Files, name: &str, id: &str, changes: &[(&str, &str)]) {
    let old = name.trim_end_matches(".md");
    let (_, text) = files
        .iter()
        .find(|(file, _)| file == name)
        .expect("fixture file")
        .clone();
    let file = format!("{id}.md");
    files.push((
        file.clone(),
        text.replacen(&format!("id: {old}\n"), &format!("id: {id}\n"), 1),
    ));
    for (from, to) in changes {
        replace(files, &file, from, to);
    }
}

pub(super) fn run(files: &Files, system: &str, at: &str) -> Output {
    run_with(files, system, at, &[])
}

fn run_with(files: &Files, system: &str, at: &str, options: &[&str]) -> Output {
    let scratch = tempfile::tempdir().expect("scratch");
    let root = scratch.path().join("member");
    fs::create_dir_all(&root).expect("member");
    for (name, text) in files {
        fs::write(root.join(name), text).expect("record");
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .arg("recovery")
        .arg(system)
        .arg("--repo")
        .arg(format!("example/plant={}", root.display()))
        .arg("--as-of")
        .arg(at)
        .args(options);
    for module in access_modules::roots(scratch.path(), &[]) {
        command.arg("--module").arg(module);
    }
    command.output().expect("run quoin")
}

fn draft(files: &Files) -> Value {
    let output = run_with(files, "APP", AT, &["--draft"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("draft JSON")
}

fn facts(draft: &Value, record: &str, field: &str) -> Vec<Value> {
    draft["facts"]
        .as_array()
        .expect("facts")
        .iter()
        .filter(|fact| {
            fact["record"] == format!("ix://example/plant/{record}") && fact["field"] == field
        })
        .cloned()
        .collect()
}

#[test]
#[trace("FR-305-AC-9")]
fn recovery_draft_links_each_kind_of_architecture_value_to_its_source() {
    let mut files = plant();
    replace(
        &mut files,
        "APP.md",
        "criticality: critical\n",
        "criticality: critical\nasset_kind: service\nlocation: north site\n",
    );
    let answer = draft(&files);
    assert_eq!(answer["status"], "draft");
    assert_eq!(
        answer["restore_order"],
        json!(["ix://example/plant/DB", "ix://example/plant/API", APP])
    );
    for (record, field, value) in [
        ("APP", "title", json!("APP title")),
        ("APP", "asset_kind", json!("service")),
        ("APP", "location", json!("north site")),
        (
            "APP",
            "relationships / depends_on / API",
            json!("ix://example/plant/API"),
        ),
        (
            "APP",
            "relationships / owned_by_unit / UNIT",
            json!("ix://example/plant/UNIT"),
        ),
        ("RTG-APP", "max_downtime_minutes", json!(240)),
        ("RTG-APP", "max_data_loss_minutes", json!(15)),
        ("RTG-APP", "test_interval_days", json!(180)),
        ("BKP-APP", "retention_days", json!(35)),
        ("BKP-APP", "## Location", json!("second region")),
        ("BKP-APP", "checked_on", json!("2026-12-01")),
    ] {
        let found = facts(&answer, record, field);
        assert_eq!(found.len(), 1, "{record} {field}: {found:?}");
        assert_eq!(found[0]["value"], value);
        assert_eq!(found[0]["file"], format!("{record}.md"));
        assert_eq!(found[0]["revision"], "working-tree");
    }
    let markdown = answer["markdown"].as_str().expect("runbook");
    assert!(markdown.contains("type: runbook"));
    assert!(markdown.contains("plan_form: recovery_draft"));
    assert!(markdown.contains("type: plans_for, target: \"ix://example/plant/RTG-APP\""));
    assert!(markdown.contains("[source](ix://example/plant/RTG-APP)"));
    assert!(!markdown.contains("## Approval"));
}

#[test]
#[trace("FR-305-AC-10")]
fn recovery_draft_leaves_missing_values_and_unknown_dependencies_open() {
    let mut files = plant();
    remove(&mut files, "RTG-APP.md");
    remove(&mut files, "BKP-APP.md");
    replace(&mut files, "APP.md", "| n | depends_on | API |\n", "");
    replace(&mut files, "APP.md", "| n | owned_by_unit | UNIT |\n", "");
    replace(
        &mut files,
        "APP.md",
        "criticality: critical\n",
        "approval: approved\n",
    );
    let answer = draft(&files);
    for missing in [
        "dependencies",
        "recovery-time limit",
        "backup covers",
        "deployed",
        "unit owns",
        "expected to take",
        "criticality",
    ] {
        assert!(
            answer["questions"]
                .as_array()
                .expect("questions")
                .iter()
                .any(|question| {
                    question["record"] == APP
                        && question["detail"]
                            .as_str()
                            .expect("detail")
                            .contains(missing)
                        && !question["role"].as_str().expect("role").is_empty()
                }),
            "{missing}: {}",
            answer["questions"]
        );
    }
    assert_eq!(answer["status"], "draft");
    assert!(
        !answer["markdown"]
            .as_str()
            .expect("runbook")
            .contains("approval: approved")
    );
    replace(
        &mut files,
        "API.md",
        "| n | depends_on | DB |",
        "| n | depends_on | GONE |",
    );
    replace(
        &mut files,
        "APP.md",
        "|---|---|---|\n",
        "|---|---|---|\n| n | depends_on | API |\n",
    );
    let bad = draft(&files);
    assert_eq!(bad["restore_order"], json!([]));
    assert!(bad["questions"].to_string().contains("GONE"));
}

#[test]
#[trace("FR-305-AC-10")]
fn recovery_draft_cannot_count_as_a_runbook_for_readiness_or_drill_evidence() {
    for (form, expected_gap) in [
        ("plan_form: recovery_draft\n", "no_runbook"),
        ("plan_form: [recovery_draft]\n", "unreadable_runbook_form"),
        ("plan_form: recovery-draft\n", "unreadable_runbook_form"),
        (
            "plan_form: recovery_draft\nplan_form: recovery_plan\n",
            "no_runbook",
        ),
    ] {
        let result = gap_after(expected_gap, |files| {
            replace(
                files,
                "RUN.md",
                "object: runbook\n",
                &format!("object: runbook\n{form}"),
            );
        });
        let system = app(&result);
        assert_eq!(system["runbooks"], json!([]));
        assert_eq!(system["last_drill"]["in_effect"], false);
        assert!(codes(&result).contains(&"drill_of_other_runbook".to_owned()));
    }
}

#[test]
#[trace("FR-305-AC-11")]
fn client_recovery_draft_reports_source_locations_and_unplaced_text() {
    let mut files = plant();
    replace(
        &mut files,
        "APP.md",
        "criticality: critical\n",
        "criticality: critical\nasset_kind: service\nlocation: north site\n",
    );
    let (_, body) = files
        .iter_mut()
        .find(|(name, _)| name == "APP.md")
        .expect("service");
    body.push_str(
        "\n## Draft Sources\n\n| Field | Source |\n|---|---|\n\
        | title | asset-list.csv#row-4:name |\n\
        | asset_kind | asset-list.csv#row-4:kind |\n\
        | location | asset-list.csv#row-4:site |\n\
        | location | old-plan.md#alternate-site |\n\
        | relationships / depends_on / API | old-plan.md#api |\n\
        | relationships / owned_by_unit / UNIT | asset-list.csv#row-4:owner |\n\n\
        ## Recovery Intake Questions\n\n| Role | Question | Source |\n|---|---|---|\n\
        | Service owner | Which earlier evacuation note applies? | old-plan.md#evacuation |\n",
    );
    let answer = draft(&files);
    let kind = facts(&answer, "APP", "asset_kind");
    assert_eq!(kind[0]["origin"], "asset-list.csv#row-4:kind");
    assert!(facts(&answer, "APP", "location").is_empty());
    assert!(facts(&answer, "APP", "criticality").is_empty());
    let questions = answer["questions"].to_string();
    assert!(questions.contains("Identify one source for location"));
    assert!(questions.contains("Identify one source for criticality"));
    assert!(questions.contains("old-plan.md#evacuation"));
    assert!(
        answer["markdown"]
            .as_str()
            .expect("runbook")
            .contains("old-plan.md#evacuation")
    );
}

#[test]
#[trace("FR-305-AC-10")]
fn recovery_draft_reports_a_bad_edge_outside_the_resolved_scope() {
    let mut files = plant();
    files.extend(system("DOWNSTREAM", &["APP-TYPO"]));
    let answer = draft(&files);
    assert_eq!(answer["restore_order"], json!([]));
    let questions = answer["questions"].as_array().expect("questions");
    assert!(questions.iter().any(|question| {
        question["record"] == "ix://example/plant/DOWNSTREAM"
            && question["detail"]
                .as_str()
                .expect("detail")
                .contains("APP-TYPO")
    }));
}

#[test]
#[trace("FR-305-AC-10")]
fn recovery_draft_leaves_cycles_unordered() {
    let mut files = plant();
    replace(
        &mut files,
        "DB.md",
        "| n | owned_by_unit | UNIT |\n",
        "| n | owned_by_unit | UNIT |\n| need | depends_on | APP |\n",
    );
    let answer = draft(&files);
    assert_eq!(answer["restore_order"], json!([]));
    assert!(
        answer["questions"]
            .as_array()
            .expect("questions")
            .iter()
            .any(|question| {
                question["role"] == "Architecture owner"
                    && question["detail"]
                        .as_str()
                        .expect("detail")
                        .contains("cycle")
            })
    );
}

#[test]
#[trace("FR-305-AC-9", "FR-305-AC-10")]
fn recovery_draft_cites_infrastructure_layout_without_ordering_a_host_as_a_system() {
    let mut files = plant();
    files.extend([
        record("HOST", "infrastructure_resource", "", &[], ""),
        record("SITE", "location", "", &[], ""),
    ]);
    replace(
        &mut files,
        "APP.md",
        "| n | owned_by_unit | UNIT |\n",
        "| n | owned_by_unit | UNIT |\n| host | runs_on | HOST |\n| site | sits_in | SITE |\n",
    );
    let answer = draft(&files);
    for (relationship, target) in [("runs_on", "HOST"), ("sits_in", "SITE")] {
        let field = format!("relationships / {relationship} / {target}");
        let found = facts(&answer, "APP", &field);
        assert_eq!(found.len(), 1, "{field}");
        assert_eq!(found[0]["value"], format!("ix://example/plant/{target}"));
        assert_eq!(found[0]["file"], "APP.md");
    }
    assert_eq!(answer["restore_order"], json!([]));
    let questions = answer["questions"].as_array().expect("questions");
    assert!(questions.iter().any(|question| {
        question["role"] == "Architecture owner"
            && question["record"] == APP
            && question["detail"].as_str().expect("detail").contains(
                "governed recovery system represents hosting resource ix://example/plant/HOST",
            )
    }));
    assert!(!questions.iter().any(|question| {
        question["record"] == APP && question["detail"] == "Where is this system deployed?"
    }));
}

#[test]
#[trace("FR-305-AC-9", "FR-305-AC-10")]
fn recovery_draft_refuses_resolved_people_links_of_the_wrong_kind() {
    let mut files = plant();
    replace(
        &mut files,
        "APP.md",
        "owned_by_unit | UNIT",
        "owned_by_unit | DB",
    );
    replace(
        &mut files,
        "RTG-APP.md",
        "set_by, target: \"LEAD\"",
        "set_by, target: \"DB\"",
    );
    let answer = draft(&files);
    assert!(facts(&answer, "APP", "relationships / owned_by_unit / DB").is_empty());
    assert!(facts(&answer, "RTG-APP", "relationships / set_by / DB").is_empty());
    let questions = answer["questions"].to_string();
    assert!(questions.contains("Which unit owns this system?"));
    assert!(questions.contains("Who set this target?"));
}

#[test]
#[trace("FR-305-AC-11")]
fn client_recovery_draft_does_not_trust_a_prose_only_source_ledger() {
    let mut files = plant();
    let (_, body) = files
        .iter_mut()
        .find(|(name, _)| name == "APP.md")
        .expect("service");
    body.push_str("\n## Draft Sources\n\nThe citations will be added later.\n");
    let answer = draft(&files);
    assert!(facts(&answer, "APP", "title").is_empty());
    assert!(
        answer["questions"]
            .to_string()
            .contains("Identify one source for title")
    );
    assert_eq!(answer["restore_order"], json!([]));
}

#[test]
#[trace("FR-305-AC-11")]
fn recovery_draft_retains_the_item_and_snapshot_from_inventory_imports() {
    for (item, revision, metadata) in [
        (
            "https://snow.example.test/api/now/table/cmdb_ci/asset-107",
            "cmdb-observation-7",
            "## Source data\n\n- **source URL:** https://snow.example.test/api/now/table/cmdb_ci/asset-107\n- **snapshot revision:** cmdb-observation-7\n",
        ),
        (
            "https://xdome.example.test/assets/controller-9",
            "ot-export-42",
            "Source key: claroty:controller-9\nSource snapshot revision: ot-export-42\nSource item: https://xdome.example.test/assets/controller-9\n",
        ),
        (
            "https://cmc.example.test/#/query/controller-9",
            "ot-export-43",
            "Source key: nozomi:controller-9\nSource snapshot revision: ot-export-43\nSource item: https://cmc.example.test/#/query/controller-9\n",
        ),
    ] {
        let mut files = plant();
        replace(
            &mut files,
            "APP.md",
            "# APP\n\n",
            &format!("# APP\n\n{metadata}\n"),
        );
        let answer = draft(&files);
        let title = facts(&answer, "APP", "title");
        assert_eq!(title[0]["origin"], item);
        assert_eq!(title[0]["origin_revision"], revision);
        assert_eq!(title[0]["revision"], "working-tree");
        assert!(answer["markdown"].as_str().expect("runbook").contains(item));
    }
}

fn answer(files: &Files) -> Value {
    answer_for(files, "APP")
}

fn answer_for(files: &Files, system: &str) -> Value {
    let output = run(files, system, AT);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn refused(files: &Files, system: &str, at: &str) -> String {
    let output = run(files, system, at);
    assert!(!output.status.success(), "{system} was answered");
    assert_eq!(output.stdout, b"");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The gap codes of the whole answer.
fn codes(answer: &Value) -> Vec<String> {
    let systems = answer["restore_order"].as_array().expect("systems");
    let mut codes: Vec<String> = systems
        .iter()
        .map(|system| &system["gaps"])
        .chain([&answer["gaps"]])
        .flat_map(|gaps| gaps.as_array().expect("gaps"))
        .map(|gap| gap["code"].as_str().expect("code").to_owned())
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

/// The answer after `change`, which must be incomplete and name `code`.
fn gap_after(code: &str, change: impl FnOnce(&mut Files)) -> Value {
    let mut files = single();
    change(&mut files);
    let answer = answer(&files);
    assert!(
        codes(&answer).iter().any(|found| found == code),
        "no {code}: {answer:#}"
    );
    assert_eq!(answer["complete"], false, "{code}");
    answer
}

fn app(answer: &Value) -> &Value {
    &answer["restore_order"][0]
}

#[test]
#[trace("FR-305-AC-1")]
fn a_system_with_everything_has_five_answers_and_no_gap() {
    let answer = answer(&single());
    assert_eq!(codes(&answer), Vec::<String>::new(), "{answer:#}");
    assert_eq!(answer["complete"], true);
    let app = app(&answer);
    assert_eq!(app["system"], APP);
    assert_eq!(app["order"], 1);
    assert_eq!(app["requested"], true);
    assert_eq!(app["owners"], json!(["ix://example/plant/UNIT"]));
    assert_eq!(app["recovery_targets"][0]["max_downtime_minutes"], 240);
    assert_eq!(
        app["last_good_backup"]["record"],
        "ix://example/plant/BKP-APP"
    );
    assert_eq!(app["last_good_backup"]["checked_on"], "2026-12-01");
    assert_eq!(app["last_good_backup"]["key_held_at"], "safe");
    assert_eq!(app["runbooks"][0]["record"], "ix://example/plant/RUN");
    assert_eq!(
        app["runbooks"][0]["via"],
        json!(["restore_order", "last_drill"])
    );
    assert_eq!(app["last_drill"]["record"], "ix://example/plant/DRL-APP");
    assert_eq!(app["last_drill"]["in_effect"], true);
}

#[test]
#[trace("FR-305-AC-2")]
fn dependencies_stand_before_the_systems_that_need_them() {
    let answer = answer_for(&plant(), "DB");
    assert_eq!(codes(&answer), Vec::<String>::new(), "{answer:#}");
    let order: Vec<_> = answer["restore_order"]
        .as_array()
        .expect("systems")
        .iter()
        .map(|system| {
            assert_eq!(system["last_drill"]["in_effect"], true);
            (
                system["title"].clone(),
                system["order"].clone(),
                system["requested"].clone(),
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            (json!("DB title"), json!(1), json!(true)),
            (json!("API title"), json!(2), json!(false)),
            (json!("APP title"), json!(3), json!(false)),
        ]
    );
}

#[test]
#[trace("FR-305-AC-2")]
fn a_dependency_cycle_has_no_order_and_is_a_gap() {
    for needs in [["API"], ["APP"]] {
        let mut files = plant();
        let row = format!("| n | depends_on | {} |\n", needs[0]);
        let (_, db) = files
            .iter_mut()
            .find(|(name, _)| name == "DB.md")
            .expect("DB");
        db.push_str(&row);
        let answer = answer_for(&files, "DB");
        assert!(
            codes(&answer).contains(&"dependency_cycle".to_owned()),
            "{answer:#}"
        );
        assert!(
            answer["restore_order"]
                .as_array()
                .expect("systems")
                .iter()
                .all(|system| system["order"].is_null()),
            "{answer:#}"
        );
        assert_eq!(answer["complete"], false);
    }
}

#[test]
#[trace("FR-305-AC-3")]
fn what_is_missing_or_unreadable_is_a_gap() {
    let answer = gap_after("no_owner", |files| {
        replace(files, "APP.md", "| n | owned_by_unit | UNIT |\n", "");
    });
    assert_eq!(app(&answer)["owners"], json!([]));
    gap_after("no_owner", |files| {
        replace(
            files,
            "APP.md",
            "| n | owned_by_unit | UNIT |",
            "<!--\n| n | owned_by_unit | UNIT |\n-->",
        );
    });
    gap_after("no_recovery_target", |files| remove(files, "RTG-APP.md"));
    let answer = gap_after("no_backup", |files| remove(files, "BKP-APP.md"));
    assert!(app(&answer)["last_good_backup"].is_null());
    let answer = gap_after("no_drill", |files| remove(files, "DRL-APP.md"));
    assert!(app(&answer)["last_drill"].is_null());
    let answer = gap_after("no_runbook", |files| {
        remove(files, "DRL-APP.md");
        replace(files, "RUN.md", "| 1 | APP |\n", "");
    });
    assert_eq!(app(&answer)["runbooks"], json!([]));
    for (name, from, to) in [
        ("RTG-APP.md", "max_downtime_minutes: 240\n", ""),
        (
            "RTG-APP.md",
            "max_downtime_minutes: 240",
            "max_downtime_minutes: \"240\"",
        ),
        ("BKP-APP.md", "retention_days: 35\n", ""),
        ("BKP-APP.md", "`backup key`", ""),
        ("BKP-APP.md", "check_result: passed\n", ""),
        ("DRL-APP.md", "ended: 2026-12-01T04:30Z", "ended: yesterday"),
        (
            "DRL-APP.md",
            "measured_downtime_minutes: 150",
            "measured_downtime_minutes: -1",
        ),
        ("DRL-APP.md", "result: passed", "result: ok"),
        (
            "DRL-APP.md",
            "validity_interval: {start: 2026-12-01, end: 2027-05-30}\n",
            "",
        ),
    ] {
        gap_after("unreadable_value", |files| replace(files, name, from, to));
    }
}

#[test]
#[trace("FR-305-AC-4")]
fn only_a_passed_check_is_a_good_backup() {
    for (date, result, code) in [
        ("2026-12-09", "failed", "backup_check_failed"),
        ("2026-12-11", "passed", "backup_check_in_future"),
        ("", "", "backup_never_checked"),
    ] {
        let answer = gap_after(code, |files| {
            let check = if date.is_empty() {
                String::new()
            } else {
                format!("checked_on: {date}\ncheck_result: {result}\n")
            };
            copy(
                files,
                "BKP-APP.md",
                "BKP-NEW",
                &[("checked_on: 2026-12-01\ncheck_result: passed\n", &check)],
            );
        });
        assert_eq!(
            app(&answer)["last_good_backup"]["record"],
            "ix://example/plant/BKP-APP"
        );
    }
    let answer = gap_after("no_good_backup", |files| {
        replace(
            files,
            "BKP-APP.md",
            "check_result: passed",
            "check_result: failed",
        );
    });
    assert!(app(&answer)["last_good_backup"].is_null());
    let answer = gap_after("tied_backups", |files| {
        copy(files, "BKP-APP.md", "BKP-Z", &[]);
    });
    assert_eq!(
        app(&answer)["last_good_backup"]["record"],
        "ix://example/plant/BKP-APP"
    );
    gap_after("backup_check_older_than_retention", |files| {
        replace(
            files,
            "BKP-APP.md",
            "retention_days: 35",
            "retention_days: 8",
        );
    });
}

#[test]
#[trace("FR-305-AC-5")]
fn the_latest_drill_of_this_system_is_taken() {
    // A later drill of another system never counts.
    let mut files = plant();
    replace(
        &mut files,
        "DRL-DB.md",
        "ended: 2026-12-01T04:30Z",
        "ended: 2026-12-09T00:00Z",
    );
    remove(&mut files, "DRL-APP.md");
    let other = answer_for(&files, "DB");
    let requested = &other["restore_order"][2];
    assert!(requested["last_drill"].is_null(), "{other:#}");

    let later: &[(&str, &str)] = &[
        ("ended: 2026-12-01T04:30Z", "ended: 2026-12-05T04:30+00:00"),
        ("result: passed", "result: failed"),
    ];
    let answer = gap_after("last_drill_failed", |files| {
        copy(files, "DRL-APP.md", "DRL-NEW", later);
    });
    assert_eq!(
        app(&answer)["last_drill"]["record"],
        "ix://example/plant/DRL-NEW"
    );
    assert_eq!(app(&answer)["last_drill"]["in_effect"], false);

    // Of two that ended together, the failed one is shown, whatever its id.
    for id in ["DRL-AAA", "DRL-ZZZ"] {
        let answer = gap_after("tied_drills", |files| {
            copy(
                files,
                "DRL-APP.md",
                id,
                &[("result: passed", "result: failed")],
            );
        });
        assert_eq!(app(&answer)["last_drill"]["result"], "failed", "{id}");
    }

    let answer = gap_after("drill_in_future", |files| {
        copy(
            files,
            "DRL-APP.md",
            "DRL-NEW",
            &[("ended: 2026-12-01", "ended: 2027-01-01")],
        );
    });
    assert_eq!(
        app(&answer)["last_drill"]["record"],
        "ix://example/plant/DRL-APP"
    );
}

#[test]
#[trace("FR-305-AC-6")]
fn a_drill_that_contradicts_itself_or_has_run_out_is_not_in_effect() {
    for (from, to, code) in [
        (
            "| Check | passed |",
            "| Check | failed |",
            "passed_drill_with_unpassed_step",
        ),
        (
            "| Check | passed |",
            "| Check | not-run |",
            "passed_drill_with_unpassed_step",
        ),
        ("## Steps", "## Notes", "passed_drill_with_unpassed_step"),
        (
            "downtime_minutes: 150",
            "downtime_minutes: 241",
            "drill_over_target",
        ),
        (
            "data_loss_minutes: 10",
            "data_loss_minutes: 16",
            "drill_over_target",
        ),
        ("end: 2027-05-30", "end: 2027-05-31", "drill_valid_too_long"),
        ("end: 2027-05-30", "end: 2026-12-09", "drill_expired"),
        (
            "started: 2026-12-01T02:00Z",
            "started: 2026-12-02T02:00Z",
            "drill_clock_order",
        ),
        (
            "  - {type: performed_by, target: \"LEAD\"}\n",
            "",
            "missing_link",
        ),
        ("target: \"RUN\"", "target: \"GONE\"", "unresolved_link"),
    ] {
        let answer = gap_after(code, |files| replace(files, "DRL-APP.md", from, to));
        assert_eq!(app(&answer)["last_drill"]["in_effect"], false, "{to}");
        assert!(
            codes(&answer).contains(&"no_drill_in_effect".to_owned()),
            "{to}"
        );
    }
    for (verb, code) in [
        ("restores_from", "drill_of_other_backup"),
        ("measured_against", "drill_against_other_target"),
    ] {
        let mut files = plant();
        let own = if verb == "restores_from" {
            "BKP"
        } else {
            "RTG"
        };
        replace(
            &mut files,
            "DRL-APP.md",
            &format!("\"{own}-APP\""),
            &format!("\"{own}-DB\""),
        );
        let answer = answer_for(&files, "DB");
        assert!(
            codes(&answer).contains(&code.to_owned()),
            "{code}: {answer:#}"
        );
        assert_eq!(answer["restore_order"][2]["last_drill"]["in_effect"], false);
    }
    // At the limit is within it, and the last day of the validity counts.
    let mut files = single();
    replace(
        &mut files,
        "DRL-APP.md",
        "downtime_minutes: 150",
        "downtime_minutes: 240",
    );
    replace(
        &mut files,
        "DRL-APP.md",
        "data_loss_minutes: 10",
        "data_loss_minutes: 15",
    );
    replace(
        &mut files,
        "DRL-APP.md",
        "end: 2027-05-30",
        "end: 2026-12-10",
    );
    assert_eq!(answer(&files)["complete"], true);
}

#[test]
#[trace("FR-305-AC-7")]
fn a_name_that_is_not_one_system_is_refused() {
    assert!(refused(&single(), "NOPE", AT).contains("unknown_system"));
    assert!(refused(&single(), "ix://example/other/APP", AT).contains("unknown_system"));
    assert!(refused(&single(), "UNIT", AT).contains("not_a_system"));
    assert!(refused(&single(), "APP", "tomorrow").contains("invalid_time"));
    let mut files = single();
    let (_, text) = files
        .iter()
        .find(|(name, _)| name == "APP.md")
        .expect("APP")
        .clone();
    files.push(("APP-again.md".to_owned(), text));
    assert!(refused(&files, "APP", AT).contains("ambiguous_system"));
}

#[test]
#[trace("FR-305-AC-7")]
fn what_can_hide_a_record_is_a_gap() {
    let answer = gap_after("unread_file", |files| {
        files.push(("BKP-BAD.md".to_owned(), "---\nid: [\n---\n".to_owned()));
    });
    assert_eq!(app(&answer)["last_drill"]["in_effect"], true);
    gap_after("duplicate_id", |files| {
        let (_, text) = files
            .iter()
            .find(|(n, _)| n == "BKP-APP.md")
            .expect("backup")
            .clone();
        files.push(("BKP-again.md".to_owned(), text));
    });
    for target in ["GONE", "UNIT"] {
        gap_after("unlinked_record", |files| {
            copy(
                files,
                "DRL-APP.md",
                "DRL-X",
                &[("target: \"APP\"", &format!("target: \"{target}\""))],
            );
        });
    }
    gap_after("unlinked_record", |files| {
        copy(
            files,
            "BKP-APP.md",
            "BKP-X",
            &[(
                "relationships:\n",
                "relationships:\n  - {type: backs_up, target: \"GONE\"}\n",
            )],
        );
    });
    gap_after("unresolved_link", |files| {
        replace(
            files,
            "APP.md",
            "| n | owned_by_unit | UNIT |",
            "| n | depends_on | GONE |\n| n | owned_by_unit | UNIT |",
        );
    });
    gap_after("repeated_key", |files| {
        replace(
            files,
            "DRL-APP.md",
            "result: passed\n",
            "result: failed\nresult: passed\n",
        );
    });
}

#[test]
#[trace("FR-305-AC-8")]
fn a_restore_order_that_ignores_a_dependency_is_a_gap() {
    for (from, to) in [
        ("| 1 | DB |\n", ""),
        ("| 1 | DB |", "| 3 | DB |"),
        ("| 2 | API |", "| 1 | API |"),
    ] {
        let mut files = plant();
        replace(&mut files, "RUN.md", from, to);
        let answer = answer_for(&files, "DB");
        assert!(
            codes(&answer).contains(&"restore_order_contradicts_dependencies".to_owned()),
            "{to}: {answer:#}"
        );
    }
    gap_after("unreadable_restore_order", |files| {
        replace(
            files,
            "RUN.md",
            "| 1 | APP |",
            "| 1 | APP |\n| first | GONE |",
        );
    });
    // A link with a path or an address names the same system.
    for cell in [
        "[APP](./APP.md)",
        APP,
        "[APP](ix://example/plant/APP)",
        "`APP`",
    ] {
        let mut files = single();
        replace(
            &mut files,
            "RUN.md",
            "| 1 | APP |",
            &format!("| 1 | {cell} |"),
        );
        assert_eq!(answer(&files)["complete"], true, "{cell}");
    }
}

fn systems(answer: &Value) -> Vec<String> {
    answer["restore_order"]
        .as_array()
        .expect("systems")
        .iter()
        .map(|system| {
            system["title"]
                .as_str()
                .expect("title")
                .replace(" title", "")
        })
        .collect()
}

fn addresses(ids: &[&str]) -> Value {
    ids.iter()
        .map(|id| format!("ix://example/plant/{id}"))
        .collect::<Vec<_>>()
        .into()
}

#[test]
#[trace("FR-305-AC-2")]
fn what_runs_on_a_system_is_restored_after_it_and_other_needs_are_prerequisites() {
    let mut files = shared(&[(1, "NET"), (2, "DB"), (3, "HOST"), (4, "APP"), (5, "WEB")]);
    for (id, needs) in [("NET", vec![]), ("DB", vec!["NET"]), ("HOST", vec![])] {
        files.extend(system(id, &needs));
    }
    files.extend(system("APP", &["DB"]));
    files.extend(system("WEB", &["APP"]));
    replace(
        &mut files,
        "APP.md",
        "| n | depends_on | DB |\n",
        "| n | depends_on | DB |\n| n | runs_on | HOST |\n",
    );
    let from_host = answer_for(&files, "HOST");
    assert_eq!(codes(&from_host), Vec::<String>::new(), "{from_host:#}");
    assert_eq!(systems(&from_host), ["HOST", "APP", "WEB"]);
    assert_eq!(from_host["prerequisites"], addresses(&["NET", "DB"]));
    assert_eq!(
        from_host["restore_order"][1]["runs_on"],
        addresses(&["HOST"])
    );
    assert_eq!(from_host["restore_order"][1]["order"], 2);
    // The top of the chain is restored alone, on what it needs.
    let top = answer_for(&files, "WEB");
    assert_eq!(systems(&top), ["WEB"]);
    assert_eq!(
        top["prerequisites"],
        addresses(&["HOST", "NET", "DB", "APP"])
    );
    // runs_on is a need of the restore order and of a cycle.
    replace(&mut files, "RUN.md", "| 3 | HOST |\n", "");
    assert!(
        codes(&answer_for(&files, "HOST"))
            .contains(&"restore_order_contradicts_dependencies".to_owned())
    );
}

#[test]
#[trace("FR-305-AC-7")]
fn a_need_that_cannot_be_read_outside_the_answer_is_a_gap() {
    // APP means DB and misspells it, so the answer for DB does not hold APP.
    for (from, to, code) in [
        (
            "| n | depends_on | API |",
            "| n | depends_on | APl |",
            "unresolved_link",
        ),
        (
            "| n | depends_on | API |",
            "| n | Depends-On | API |",
            "unreadable_link",
        ),
        (
            "| n | depends_on | API |",
            "\n| n | depends_on | API |",
            "unreadable_link",
        ),
        (
            "| n | depends_on | API |",
            "<!--\n| n | depends_on | API |",
            "unread_content",
        ),
        (
            "## Relationships",
            "```\n## Relationships",
            "unread_content",
        ),
        (
            "criticality: critical\n",
            "criticality: critical\nrelationships: []\nrelationships: []\n",
            "repeated_key",
        ),
    ] {
        let mut files = plant();
        replace(&mut files, "APP.md", from, to);
        let answer = answer_for(&files, "DB");
        assert!(
            codes(&answer).contains(&code.to_owned()),
            "{to}: {answer:#}"
        );
        assert_eq!(answer["complete"], false, "{to}");
    }
}

#[test]
#[trace("FR-305-AC-6", "FR-305-AC-8")]
fn rows_outside_the_one_table_of_a_section_are_read_or_reported() {
    let table = "| Step | Result | Finished At |\n|---|---|---|\n";
    let failed = "| Late | failed | 2026-12-01T04:30Z |\n";
    for added in [
        format!("\n{failed}"),
        format!("\n{table}{failed}"),
        format!("\n## Steps\n\n{table}| Late | passed | x |\n"),
        format!("\n### Phase 2\n\n{table}{failed}"),
        "\nLate | failed | x\n".to_owned(),
        "\n| Step | Outcome |\n|---|---|\n| Late | failed |\n".to_owned(),
        "\n```\nnever closed\n".to_owned(),
    ] {
        let mut files = single();
        let (_, drill) = files
            .iter_mut()
            .find(|(name, _)| name == "DRL-APP.md")
            .expect("drill");
        drill.push_str(&added);
        let answer = answer(&files);
        assert_eq!(app(&answer)["last_drill"]["in_effect"], false, "{added}");
        assert_eq!(answer["complete"], false, "{added}");
    }
    for added in ["\n| 2 | GONE |\n", "\n## Restore Order\n\nsee above\n"] {
        let mut files = single();
        let (_, runbook) = files
            .iter_mut()
            .find(|(name, _)| name == "RUN.md")
            .expect("runbook");
        runbook.push_str(added);
        let answer = answer(&files);
        assert!(
            codes(&answer).contains(&"unread_content".to_owned()),
            "{added}: {answer:#}"
        );
    }
    gap_after("unread_content", |files| {
        replace(
            files,
            "BKP-APP.md",
            "## Key\n",
            "## Location\n\n`elsewhere`\n\n## Key\n",
        );
    });
}

#[test]
#[trace("FR-305-AC-4", "FR-305-AC-5")]
fn a_key_given_twice_is_reported_before_a_record_is_passed_over() {
    let answer = gap_after("repeated_key", |files| {
        copy(
            files,
            "DRL-APP.md",
            "DRL-NEW",
            &[(
                "ended: 2026-12-01T04:30Z\nresult: passed",
                "ended: 2026-12-09T00:00Z\nended: 2026-11-01T00:00Z\nresult: failed",
            )],
        );
    });
    assert_eq!(
        app(&answer)["last_drill"]["record"],
        "ix://example/plant/DRL-APP"
    );
    gap_after("repeated_key", |files| {
        copy(
            files,
            "BKP-APP.md",
            "BKP-X",
            &[(
                "check_result: passed\n",
                "check_result: failed\nrelationships:\n  - {type: backs_up, target: \"APP\"}\n",
            )],
        );
        replace(
            files,
            "BKP-X.md",
            "target: \"APP\"}\n---",
            "target: \"UNIT\"}\n---",
        );
    });
}

#[test]
#[trace("FR-305-AC-6")]
fn a_drill_of_another_runbook_or_an_unread_limit_is_not_in_effect() {
    let answer = gap_after("drill_of_other_runbook", |files| {
        replace(files, "RUN.md", "| 1 | APP |\n", "");
    });
    assert_eq!(app(&answer)["runbooks"], json!([]));
    assert_eq!(app(&answer)["last_drill"]["in_effect"], false);
    assert!(codes(&answer).contains(&"no_runbook".to_owned()));
    for limit in [
        "max_downtime_minutes: 240\n",
        "max_data_loss_minutes: 15\n",
        "test_interval_days: 180\n",
    ] {
        let answer = gap_after("drill_not_compared", |files| {
            replace(files, "RTG-APP.md", limit, "");
        });
        assert_eq!(app(&answer)["last_drill"]["in_effect"], false, "{limit}");
    }
}

#[test]
#[trace("FR-305-AC-3", "FR-305-AC-7")]
fn odd_dates_empty_input_and_a_long_chain_are_answered() {
    // Times that UTC cannot hold are refused, not a crash.
    for at in ["9999-12-31T23:00:00-05:00", "2026-12-10T00:00", ""] {
        assert!(
            refused(&single(), "APP", at).contains("invalid_time"),
            "{at}"
        );
    }
    for date in ["2026-02-30T00:00Z", "9999-12-31T23:00:00-05:00"] {
        gap_after("unreadable_value", |files| {
            replace(files, "DRL-APP.md", "2026-12-01T04:30Z", date);
        });
    }
    assert!(refused(&Vec::new(), "APP", AT).contains("unknown_system"));
    assert!(refused(&single(), "", AT).contains("unknown_system"));
    // Line ends of another platform and a link written twice change nothing.
    let mut files = single();
    replace(
        &mut files,
        "APP.md",
        "| n | owned_by_unit | UNIT |\n",
        "| n | owned_by_unit | UNIT |\n| n | owned_by_unit | UNIT |\n",
    );
    for (_, text) in &mut files {
        *text = text.replace('\n', "\r\n");
    }
    let windows = answer(&files);
    assert_eq!(codes(&windows), Vec::<String>::new(), "{windows:#}");
    // A system that needs itself has no order.
    let looped = gap_after("dependency_cycle", |files| {
        replace(
            files,
            "APP.md",
            "| n | owned_by_unit | UNIT |",
            "| n | runs_on | APP |\n| n | owned_by_unit | UNIT |",
        );
    });
    assert!(app(&looped)["order"].is_null());

    let ids: Vec<String> = (0..300).map(|number| format!("S{number:03}")).collect();
    let mut files = shared(&[]);
    for (number, id) in ids.iter().enumerate() {
        let needs: Vec<&str> = ids[..number]
            .last()
            .map(String::as_str)
            .into_iter()
            .collect();
        files.extend(system(id, &needs));
    }
    let chain = answer_for(&files, "S000");
    assert_eq!(systems(&chain), ids);
    assert_eq!(chain["restore_order"][299]["order"], 300);
}

/// The record types of the operational module, from its own checkout.
#[test]
#[trace("FR-305-AC-1")]
fn the_example_records_of_the_operational_module_are_answered() {
    let checkout = std::env::var_os("SPEC_OBJECTS_OPERATIONAL_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-operational"),
        PathBuf::from,
    );
    let records = checkout.join("tests/fixtures/recovery/spec");
    assert!(
        records.is_dir(),
        "spec-objects-operational checkout with recovery records: set SPEC_OBJECTS_OPERATIONAL_DIR"
    );
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["recovery", "AST-001", "--as-of", AT, "--repo"])
        .arg(format!("example-org/example-kb={}", records.display()))
        .arg("--module")
        .arg(checkout.join("spec_objects_operational"))
        .arg("--module")
        .arg(checkout.join("tests/fixtures/modules/spec-objects-operational-test-governance"))
        .output()
        .expect("run quoin");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answer: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    // AST-002 depends on the system asked about and has no records of its own.
    assert_eq!(answer["restore_order"][1]["title"], "ReportService");
    assert_eq!(app(&answer)["gaps"], json!([]), "{answer:#}");
    assert_eq!(answer["gaps"], json!([]), "{answer:#}");
    assert_eq!(app(&answer)["last_drill"]["in_effect"], true);
}

#[test]
#[trace("FR-305-AC-7")]
fn a_need_written_as_a_frontmatter_key_is_a_gap() {
    for key in ["depends_on: API", "runs_on: [API]"] {
        let mut files = plant();
        replace(&mut files, "APP.md", "| n | depends_on | API |\n", "");
        replace(
            &mut files,
            "APP.md",
            "criticality: critical\n",
            &format!("criticality: critical\n{key}\n"),
        );
        let answer = answer_for(&files, "API");
        assert!(
            codes(&answer).contains(&"unreadable_link".to_owned()),
            "{key}: {answer:#}"
        );
        assert_eq!(answer["complete"], false, "{key}");
    }
}

#[test]
#[trace("FR-305-AC-7")]
fn a_need_written_as_a_relationship_list_item_is_a_gap() {
    for item in ["- depends_on: API", "1. Runs on `API`"] {
        let mut files = plant();
        replace(&mut files, "APP.md", "| n | depends_on | API |\n", "");
        replace(
            &mut files,
            "APP.md",
            "## Relationships\n\n",
            &format!("## Relationships\n\n{item}\n\n"),
        );
        let answer = answer_for(&files, "API");
        assert!(
            codes(&answer).contains(&"unreadable_link".to_owned()),
            "{item}: {answer:#}"
        );
        assert_eq!(answer["complete"], false, "{item}");
    }
}

#[test]
#[trace("FR-305-AC-6")]
fn a_drill_against_a_target_limit_given_twice_is_not_in_effect() {
    let answer = gap_after("repeated_key", |files| {
        replace(
            files,
            "RTG-APP.md",
            "max_downtime_minutes: 240\n",
            "max_downtime_minutes: 60\nmax_downtime_minutes: 240\n",
        );
    });
    assert_eq!(app(&answer)["last_drill"]["in_effect"], false);
    assert!(codes(&answer).contains(&"drill_not_compared".to_owned()));
}
