// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Dossier determinism and recorded-values constraints.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "test failures should report the violated assertion"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;

fn quoin(work: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(args)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn quoin_with_safety_fixture(work: &Path, args: &[&str]) -> Output {
    let checkout = safety_checkout();
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(args)
        .env("SPEC_OBJECTS_SAFETY_DIR", checkout)
        .current_dir(work)
        .output()
        .expect("quoin starts")
}

fn repo(work: &Path) -> String {
    work.to_str().unwrap().to_owned()
}

fn write_fixture(root: &Path, order: &[&str]) {
    fs::create_dir_all(root.join("spec")).unwrap();
    let fixture_manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quoin-core/tests/fixtures/quire-repo/manifest.yaml");
    fs::copy(fixture_manifest, root.join("manifest.yaml")).unwrap();
    for id in order {
        fs::write(
            root.join("spec").join(format!("{id}.md")),
            format!(
                "---\nid: {id}\ntype: FR\ntitle: Requirement {id}\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n| --- | --- | --- |\n| {id}-AC-1 | Authored statement for {id}. | Test |\n"
            ),
        )
        .unwrap();
    }
}

fn omit_verification_methods(root: &Path, ids: &[&str]) {
    for id in ids {
        let path = root.join("spec").join(format!("{id}.md"));
        let text = fs::read_to_string(&path)
            .unwrap()
            .replace("| Test |", "|  |");
        fs::write(path, text).unwrap();
    }
}

fn safety_checkout() -> std::path::PathBuf {
    let module_exists =
        |checkout: &Path| checkout.join("spec_objects_safety/manifest.yaml").is_file();
    if let Some(override_path) = std::env::var_os("SPEC_OBJECTS_SAFETY_DIR") {
        let checkout = std::path::PathBuf::from(override_path);
        if module_exists(&checkout) {
            return checkout;
        }
    }

    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|ancestor| ancestor.join("spec-objects-safety"))
        .find(|checkout| module_exists(checkout))
        .expect("spec-objects-safety checkout with module manifest is available")
}

fn safety_module() -> String {
    safety_checkout()
        .join("spec_objects_safety")
        .to_str()
        .unwrap()
        .to_owned()
}

fn policy_record(region: &str) -> String {
    format!(
        r"---
id: POL-1
title: Policy
type: acceptability_policy
object: acceptability_policy
---
# Policy

## Severity levels

| Severity level |
| --- |
| serious |

## Probability levels

| Probability level |
| --- |
| likely |

## Regions

| Region | Outside acceptable |
| --- | --- |
| {region} | true |

## Cells

| Severity | Probability | Region |
| --- | --- | --- |
| serious | likely | {region} |

## Properties

| Field | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| record_id | UUID | 1..1 | identity |
"
    )
}

fn generated_risk_management_plan(region: &str) -> String {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    fs::write(work.path().join("spec/POL-1.md"), policy_record(region)).unwrap();
    let scope = repo(work.path());
    let safety = safety_module();
    let output = quoin(
        work.path(),
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--doc",
            "risk-management-plan",
            "--scope",
            &scope,
            "--module",
            &scope,
            "--module",
            &safety,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    fs::read_to_string(work.path().join("dossier/DOS-RMP.md")).unwrap()
}

fn values_after_field<'a>(document: &'a str, field: &str) -> impl Iterator<Item = &'a str> {
    document
        .lines()
        .filter_map(move |line| line.strip_prefix(field))
        .map(str::trim)
}

fn table_cells(document: &str) -> impl Iterator<Item = &str> {
    document
        .lines()
        .filter(|line| line.starts_with('|'))
        .flat_map(|line| line.split('|').map(str::trim))
        .filter(|cell| !cell.is_empty() && !cell.chars().all(|character| character == '-'))
}

fn write_undecided_risk(root: &Path) {
    let spec = root.join("spec");
    fs::write(
        spec.join("HAZ-1.md"),
        "---\nid: HAZ-1\ntitle: Hazard\ntype: hazard\nobject: hazard\n---\n## Condition\n\nA test hazard.\n",
    )
    .unwrap();
    fs::write(
        spec.join("SIT-1.md"),
        "---\nid: SIT-1\ntitle: Situation\ntype: hazardous_situation\nobject: hazardous_situation\nrelationships:\n  - target: HAZ-1\n    type: arises_from\n---\n## Description\n\nA test situation.\n",
    )
    .unwrap();
    fs::write(
        spec.join("EST-1.md"),
        "---\nid: EST-1\ntitle: Estimate\ntype: risk_estimate\nobject: risk_estimate\nphase: post_control\nrelationships:\n  - target: SIT-1\n    type: estimates\n---\n## Judgement\n\n| Severity | Probability | Rationale |\n| --- | --- | --- |\n| serious | likely | not assessed |\n\n## Provenance\n\n| Asserted by | Asserted at |\n| --- | --- |\n| Test Author | 2026-01-01 |\n\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n| --- | --- | --- | --- |\n| record_id | UUID | 1..1 | identity |\n",
    )
    .unwrap();
    fs::write(
        spec.join("RR-1.md"),
        "---\nid: RR-1\ntitle: Residual risk\ntype: residual_risk\nobject: residual_risk\nrelationships:\n  - target: EST-1\n    type: estimate\n---\n## Determination\n\n| Decision | Rationale | Decided by |\n| --- | --- | --- |\n| undecided | not recorded |  |\n\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n| --- | --- | --- | --- |\n| record_id | UUID | 1..1 | identity |\n",
    )
    .unwrap();
}

fn selected_docs(root: &Path) -> [String; 3] {
    let path = repo(root);
    let output = quoin(
        root,
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--doc",
            "srs",
            "--doc",
            "architecture",
            "--doc",
            "trace-matrix",
            "--scope",
            &path,
            "--module",
            &path,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    ["DOS-SRS", "DOS-ARCH", "DOS-TRACE"]
        .map(|name| fs::read_to_string(root.join("dossier").join(format!("{name}.md"))).unwrap())
}

fn all_generated_docs(root: &Path) -> BTreeMap<String, String> {
    let path = repo(root);
    let output = quoin(
        root,
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--as-of",
            "2026-11-27T00:00:00Z",
            "--doc",
            "srs",
            "--doc",
            "architecture",
            "--doc",
            "trace-matrix",
            "--doc",
            "rmm",
            "--doc",
            "verification-report",
            "--doc",
            "soup",
            "--doc",
            "anomalies",
            "--doc",
            "risk-management",
            "--doc",
            "risk-management-plan",
            "--doc",
            "release-record",
            "--doc",
            "threat-model",
            "--doc",
            "software-description",
            "--doc",
            "documentation-level-decision",
            "--doc",
            "software-design-specification",
            "--doc",
            "device-description",
            "--doc",
            "records-of-processing",
            "--doc",
            "vulnerability-management-plan",
            "--scope",
            &path,
            "--module",
            &path,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    fs::read_dir(root.join("dossier"))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let id = path.file_stem().unwrap().to_string_lossy().into_owned();
            (id, fs::read_to_string(path).unwrap())
        })
        .collect()
}

fn unrecorded_dossier_value_violations(documents: &BTreeMap<String, String>) -> Vec<String> {
    let mut violations = Vec::new();
    if documents.is_empty() {
        violations.push("no dossier documents were generated".to_owned());
    }
    for (name, document) in documents {
        for (field, allowed) in [
            (
                "Criticality: ",
                ["unassigned", "not stated", "unknown"].as_slice(),
            ),
            (
                "Software safety class: ",
                ["unassigned", "not stated", "unknown"].as_slice(),
            ),
            ("Risk: ", ["not stated", "unknown", "none"].as_slice()),
            ("Compliance: ", ["not stated", "unknown", "none"].as_slice()),
            (
                "Acceptability: ",
                ["not stated", "unknown", "none"].as_slice(),
            ),
        ] {
            for value in values_after_field(document, field) {
                if !allowed.contains(&value) {
                    violations.push(format!(
                        "{name} rendered an unrecorded {field}{value}: {document}"
                    ));
                }
            }
        }
        let cells: Vec<_> = table_cells(document).collect();
        for unsupported in ["high", "critical", "compliant", "acceptable"] {
            if cells.contains(&unsupported) {
                violations.push(format!(
                    "{name} rendered an unrecorded table value {unsupported:?}: {document}"
                ));
            }
        }
        if cells.iter().any(|cell| cell.starts_with("class-")) {
            violations.push(format!(
                "{name} rendered an unrecorded class in a table: {document}"
            ));
        }
    }
    violations
}

fn assert_no_unrecorded_dossier_values(documents: &BTreeMap<String, String>) {
    let violations = unrecorded_dossier_value_violations(documents);
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

fn replace_document_line(document: &str, line_index: usize, replacement: String) -> String {
    let mut lines: Vec<_> = document.lines().map(str::to_owned).collect();
    lines[line_index] = replacement;
    lines.join("\n")
}

fn replace_table_cell(
    document: &str,
    line_index: usize,
    cell_index: usize,
    replacement: &str,
) -> String {
    let mut lines: Vec<_> = document.lines().map(str::to_owned).collect();
    let mut cells: Vec<_> = lines[line_index].split('|').map(str::to_owned).collect();
    let original = &cells[cell_index];
    let start = original.len() - original.trim_start().len();
    let end = original.trim_end().len();
    cells[cell_index] = format!("{}{}{}", &original[..start], replacement, &original[end..]);
    lines[line_index] = cells.join("|");
    lines.join("\n")
}

#[trace("NFR-040-AC-3", "NFR-040-M-3")]
#[test]
fn outputs_do_not_supply_unrecorded_criticality_or_safety_values() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-002", "FR-001"]);
    let documents = all_generated_docs(work.path());
    assert_no_unrecorded_dossier_values(&documents);
    assert!(documents["DOS-SRS"].contains("Authored statement"));
    assert!(documents["DOS-TRACE"].contains("Authored statement"));
}

#[trace("NFR-040-AC-3")]
#[test]
fn unrecorded_values_in_any_generated_field_or_table_cell_are_rejected() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-002", "FR-001"]);
    let documents = all_generated_docs(work.path());
    assert_no_unrecorded_dossier_values(&documents);

    let mut mutations = 0;
    for (name, document) in &documents {
        for (line_index, line) in document.lines().enumerate() {
            for field in [
                "Criticality: ",
                "Software safety class: ",
                "Risk: ",
                "Compliance: ",
                "Acceptability: ",
            ] {
                if line.starts_with(field) {
                    let mut mutated = documents.clone();
                    mutated.insert(
                        name.clone(),
                        replace_document_line(document, line_index, format!("{field}critical")),
                    );
                    assert!(
                        !unrecorded_dossier_value_violations(&mutated).is_empty(),
                        "{name} accepted fabricated {field}critical"
                    );
                    mutations += 1;
                }
            }

            if line.starts_with('|') {
                for (cell_index, cell) in line.split('|').enumerate() {
                    let trimmed = cell.trim();
                    if trimmed.is_empty() || trimmed.chars().all(|character| character == '-') {
                        continue;
                    }
                    let mut mutated = documents.clone();
                    mutated.insert(
                        name.clone(),
                        replace_table_cell(document, line_index, cell_index, "critical"),
                    );
                    assert!(
                        !unrecorded_dossier_value_violations(&mutated).is_empty(),
                        "{name} accepted fabricated table value in column {cell_index}"
                    );
                    mutations += 1;
                }
            }
        }
    }
    assert!(
        mutations > 0,
        "fixture generated no fields or table cells to mutate"
    );
}

#[trace("NFR-040-AC-4")]
#[test]
fn disk_creation_order_does_not_change_generated_bytes() {
    let left = tempfile::tempdir().unwrap();
    let right = tempfile::tempdir().unwrap();
    write_fixture(left.path(), &["FR-001", "FR-002"]);
    write_fixture(right.path(), &["FR-002", "FR-001"]);
    assert_eq!(selected_docs(left.path()), selected_docs(right.path()));
}

#[trace("NFR-040-AC-5")]
#[test]
fn untimed_document_selection_writes_no_evaluation_time() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    let docs = selected_docs(work.path());
    for document in docs {
        for time_field in ["as_of:", "generated_at:", "timestamp:"] {
            assert!(!document.contains(time_field), "{time_field}: {document}");
        }
    }
}

#[trace("NFR-041-AC-3", "NFR-041-M-3")]
#[test]
fn authored_requirement_bytes_are_preserved_and_change_only_the_srs_content() {
    let before = tempfile::tempdir().unwrap();
    let after = tempfile::tempdir().unwrap();
    write_fixture(before.path(), &["FR-001", "FR-002"]);
    write_fixture(after.path(), &["FR-001", "FR-002"]);
    let source = after.path().join("spec/FR-001.md");
    let authored = fs::read_to_string(&source).unwrap().replace(
        "Authored statement for FR-001.",
        "Changed authored meaning — preserve bytes.",
    );
    fs::write(source, authored).unwrap();

    let before_docs = selected_docs(before.path());
    let after_docs = selected_docs(after.path());
    let source_text = "Authored statement for FR-001.";
    let changed_text = "Changed authored meaning — preserve bytes.";
    assert_eq!(
        before_docs[0].replace(source_text, changed_text),
        after_docs[0]
    );
    assert_eq!(before_docs[1], after_docs[1], "architecture output changed");
    assert_eq!(
        before_docs[2].replace(source_text, changed_text),
        after_docs[2],
        "trace-matrix changed beyond the authored criterion bytes"
    );
    assert!(after_docs[0].contains(changed_text));
    assert!(after_docs[2].contains(changed_text));
    assert!(after_docs[0].contains("Authored statement for FR-002."));
    assert!(after_docs[2].contains("Authored statement for FR-002."));

    let first_region = generated_risk_management_plan("unacceptable");
    let changed_region = generated_risk_management_plan("review_required");
    assert!(first_region.contains("unacceptable"), "{first_region}");
    assert_eq!(
        first_region.replace("unacceptable", "review_required"),
        changed_region,
        "changing the policy region must change only that source-authored region"
    );
}

fn clause_binding(path: &Path, id: &str, clause: &str) {
    fs::write(
        path,
        format!(
            r#"{{"schemaVersion":"clause-binding-v1","clauseSet":{{"authority":"example.invalid","id":"{id}","version":"1"}},"context":{{}},"clauses":[{{"clauseId":"{clause}","force":"mandatory","outcome":"binding","reasons":[],"expectedOutputs":[]}}]}}"#
        ),
    )
    .unwrap();
}

/// The fields of one M2 dossier that may only hold an explicit gap value.
fn gap_fields(id: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match id {
        "DOS-VR" | "DOS-TRACE" => &[("Method: ", &["not stated", "unknown"])],
        "DOS-SOUP" => &[
            ("Support status: ", &["not stated", "unknown"]),
            ("Safety impact: ", &["not stated", "unknown"]),
        ],
        "DOS-RISK" => &[
            ("Policy region: ", &["not stated", "unknown"]),
            ("Decision: ", &["not stated", "unknown", "undecided"]),
        ],
        "DOS-RMP" => &[("Policy region: ", &["not stated", "unknown"])],
        "DOS-REL" => &[
            ("Release verdict: ", &["not stated", "unknown"]),
            ("Status: ", &["not_released", "not stated", "unknown"]),
        ],
        "DOS-ANOM" => &[],
        _ => unreachable!("unexpected M2 dossier {id}"),
    }
}

/// Each M2 dossier names the absence of its source facts.
fn assert_absence_is_named(id: &str, markdown: &str) {
    match id {
        "DOS-VR" => assert!(
            markdown.contains(
                "| FR-001-AC-1 | not stated | none | undischarged | not recorded | no run evidence |"
            ),
            "DOS-VR must bind the absent test method and evidence cells: {markdown}"
        ),
        "DOS-SOUP" => assert!(
            markdown.contains("no --soup-binding was supplied"),
            "DOS-SOUP must name the absent binding instead of supplying status values: {markdown}"
        ),
        "DOS-ANOM" => assert!(
            markdown.contains("## Anomalies") && markdown.contains("## Gaps"),
            "DOS-ANOM must retain its empty anomaly and gap sections: {markdown}"
        ),
        "DOS-RISK" => assert!(
            markdown.contains("## Overall residual risk evaluation\n\nnone")
                && markdown.contains("no overall residual risk evaluation record"),
            "DOS-RISK must show the absent decision source and named gap: {markdown}"
        ),
        "DOS-RMP" => assert!(
            markdown.contains("## Acceptability policy\n\n## Gaps")
                && markdown.contains("no authored risk management plan record exists"),
            "DOS-RMP must show the absent policy/plan and named gaps: {markdown}"
        ),
        "DOS-REL" => assert!(
            markdown.contains("Status: not stated")
                && markdown.contains("no --release-verify result was supplied"),
            "DOS-REL must retain the missing release status and named gap: {markdown}"
        ),
        "DOS-TRACE" => assert!(
            markdown.contains("| FR-001-AC-1 | Authored statement for FR-001. | n/a | — | untagged | no run evidence | unassigned |"),
            "DOS-TRACE must show no test method and no software safety class: {markdown}"
        ),
        _ => unreachable!("unexpected dossier id {id}"),
    }
}

#[trace("NFR-041-AC-1", "NFR-041-M-1")]
#[test]
fn missing_values_remain_explicit_gaps_in_the_selected_m2_documents() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    omit_verification_methods(work.path(), &["FR-001"]);
    let scope = repo(work.path());
    let output = quoin(
        work.path(),
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--json",
            "--doc",
            "verification-report",
            "--doc",
            "soup",
            "--doc",
            "anomalies",
            "--doc",
            "risk-management",
            "--doc",
            "risk-management-plan",
            "--doc",
            "release-record",
            "--doc",
            "trace-matrix",
            "--scope",
            &scope,
            "--module",
            &scope,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    let expected = [
        "DOS-VR",
        "DOS-SOUP",
        "DOS-ANOM",
        "DOS-RISK",
        "DOS-RMP",
        "DOS-REL",
        "DOS-TRACE",
    ];
    for id in expected {
        let markdown = fs::read_to_string(work.path().join("dossier").join(format!("{id}.md")))
            .unwrap_or_else(|error| panic!("{id} was not written: {error}"));
        for (field, allowed) in gap_fields(id) {
            let values = values_after_field(&markdown, field).collect::<Vec<_>>();
            assert!(
                values.iter().all(|value| allowed.contains(value)),
                "{id} rendered an unsupported {field} value: {values:?}\n{markdown}"
            );
        }
        assert_absence_is_named(id, &markdown);
        let cells: Vec<_> = table_cells(&markdown).collect();
        assert!(
            !cells
                .iter()
                .any(|cell| ["supported", "acceptable", "accepted", "released"].contains(cell)),
            "{id} rendered an unsupported decision or status cell: {markdown}"
        );
    }
    for id in expected {
        assert!(
            work.path()
                .join("dossier")
                .join(format!("{id}.md"))
                .is_file()
        );
    }
}

#[trace("NFR-041-AC-1")]
#[test]
fn missing_decider_is_reported_in_the_decider_column() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    write_undecided_risk(work.path());

    let scope = repo(work.path());
    let safety = safety_module();
    let output = quoin(
        work.path(),
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--doc",
            "risk-management",
            "--scope",
            &scope,
            "--module",
            &scope,
            "--module",
            &safety,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    let markdown = fs::read_to_string(work.path().join("dossier/DOS-RISK.md")).unwrap();
    assert!(
        markdown.contains("| Residual risk | Decision | Decider | Rationale |")
            && markdown.contains("| RR-1 | undecided | not stated | not recorded |")
            && markdown.contains("residual_risk_undecided"),
        "DOS-RISK must show the missing source value in the Decider column: {markdown}"
    );
}

#[trace("NFR-041-AC-4")]
#[test]
fn not_released_stays_not_released_and_undecided_risk_is_not_accepted() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    write_undecided_risk(work.path());
    let verify = work.path().join("release-verify.json");
    fs::write(
        &verify,
        r#"{"protocol":"engineering-assurance.release-verify-result/v1","status":"not_released","tag":"v1","reasons":["approval_not_found"]}"#,
    )
    .unwrap();
    let verify = verify.to_str().unwrap();
    let scope = repo(work.path());
    let safety = safety_module();
    let output = quoin_with_safety_fixture(
        work.path(),
        &[
            "dossier",
            "generate",
            "--version",
            "1",
            "--json",
            "--doc",
            "release-record",
            "--doc",
            "risk-management",
            "--scope",
            &scope,
            "--module",
            &scope,
            "--module",
            &safety,
            "--release-verify",
            verify,
        ],
    );
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    let json_output: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let release_report = json_output["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|document| document["id"] == "DOS-REL")
        .unwrap();
    assert_eq!(release_report["status"], "incomplete", "{json_output}");
    let mut release_fields: Vec<_> = release_report
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    release_fields.sort_unstable();
    assert_eq!(release_fields, ["gaps", "id", "kind", "path", "status"]);
    assert!(
        release_report["gaps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|gap| {
                gap["gap_kind"] == "release_not_verified"
                    && gap["detail"].as_str().unwrap().contains("not_released")
            })
    );
    let risk_report = json_output["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|document| document["id"] == "DOS-RISK")
        .unwrap();
    assert_eq!(risk_report["status"], "incomplete", "{json_output}");
    assert!(
        !risk_report.to_string().contains("accepted"),
        "{risk_report}"
    );
    assert!(
        !risk_report.to_string().contains("acceptable"),
        "{risk_report}"
    );
    let release = fs::read_to_string(work.path().join("dossier/DOS-REL.md")).unwrap();
    assert!(release.contains("Status: not_released"), "{release}");
    assert!(!release.contains("Status: accepted"), "{release}");
    let risk = fs::read_to_string(work.path().join("dossier/DOS-RISK.md")).unwrap();
    let residual = risk
        .lines()
        .find(|line| line.starts_with("| RR-1 | residual_risk |"))
        .unwrap_or_else(|| panic!("risk decision queue omitted RR-1: {risk}"));
    assert!(residual.contains("not stated"), "{residual}");
    assert!(!residual.contains("accepted"), "{residual}");
    assert!(!residual.contains("acceptable"), "{residual}");
}

fn rmm_sections(document: &str) -> (Vec<String>, BTreeMap<String, String>) {
    let sections = document
        .split("\n## ")
        .skip(1)
        .map(|section| {
            let (heading, body) = section.split_once('\n').unwrap();
            (heading.to_owned(), body.to_owned())
        })
        .filter(|(heading, _)| heading != "Gaps")
        .collect::<Vec<_>>();
    let order = sections
        .iter()
        .map(|(heading, _)| heading.clone())
        .collect();
    let by_heading = sections.into_iter().collect();
    (order, by_heading)
}

#[trace("NFR-040-AC-4")]
#[test]
fn clause_binding_order_changes_only_the_order_of_rmm_tables() {
    let work = tempfile::tempdir().unwrap();
    write_fixture(work.path(), &["FR-001"]);
    let first = work.path().join("first.json");
    let second = work.path().join("second.json");
    clause_binding(&first, "first-set", "C-1");
    clause_binding(&second, "second-set", "C-2");
    let generate = |output_dir: &str, left: &Path, right: &Path| {
        let scope = repo(work.path());
        let left = left.to_str().unwrap();
        let right = right.to_str().unwrap();
        let output = quoin(
            work.path(),
            &[
                "dossier",
                "generate",
                "--version",
                "1",
                "--doc",
                "rmm",
                "--out",
                output_dir,
                "--scope",
                &scope,
                "--module",
                &scope,
                "--as-of",
                "2026-11-27T00:00:00Z",
                "--clause-binding",
                left,
                "--clause-binding",
                right,
            ],
        );
        assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
        fs::read_to_string(work.path().join(output_dir).join("DOS-RMM.md")).unwrap()
    };
    let forward = generate("forward", &first, &second);
    let reverse = generate("reverse", &second, &first);
    let (forward_order, forward_tables) = rmm_sections(&forward);
    let (reverse_order, reverse_tables) = rmm_sections(&reverse);
    assert_eq!(
        forward_order,
        [
            "example.invalid/first-set@1",
            "example.invalid/second-set@1"
        ]
    );
    assert_eq!(
        reverse_order,
        [
            "example.invalid/second-set@1",
            "example.invalid/first-set@1"
        ]
    );
    assert_eq!(forward_tables, reverse_tables);
    assert_eq!(forward.split("\n## ").next(), reverse.split("\n## ").next());
    assert!(forward.contains("As of: 2026-11-27T00:00:00Z"));
}
