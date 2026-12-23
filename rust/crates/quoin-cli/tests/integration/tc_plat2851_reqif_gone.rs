// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A later `ReqIF` file that no longer holds a requirement is reported
//! (FR-254, PLAT-2851).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test failures should panic with their fixture assertion"
)]

use ix_trace_rs::trace;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const PROJECT: &str = "vendor/project";

const DEFINITIONS: [&str; 8] = [
    "IX_SOURCE_NAMESPACE",
    "IX_REQUIREMENT_KIND",
    "IX_REQUIREMENT_TITLE",
    "IX_REQUIREMENT_DESCRIPTION",
    "IX_REQUIREMENT_WHY",
    "IX_REQUIREMENT_DEPENDENCIES",
    "IX_CRITERIA_JSON",
    "IX_SOURCE_REVISION",
];

/// A `ReqIF` document: the objects it holds and what each specification lists.
/// An item's id is also its transport identifier.
fn document(namespace: &str, objects: &[&str], specifications: &[(&str, &[&str])]) -> String {
    let declared = DEFINITIONS.iter().fold(String::new(), |mut all, id| {
        let _ = write!(all, "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>");
        all
    });
    let held = objects.iter().fold(String::new(), |mut all, item| {
        let title = format!("Requirement {item}");
        let criteria = "[{&quot;key&quot;:&quot;k&quot;,&quot;text&quot;:&quot;it works&quot;,&quot;verification&quot;:&quot;Test&quot;}]";
        let values = [
            namespace,
            "FR",
            &title,
            "Description",
            "Rationale",
            "None",
            criteria,
            "1",
        ];
        let _ = write!(all, "<SPEC-OBJECT IDENTIFIER=\"{item}\"><VALUES>");
        for (id, value) in DEFINITIONS.iter().zip(values) {
            let _ = write!(
                all,
                "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{value}\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{id}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>"
            );
        }
        all.push_str("</VALUES></SPEC-OBJECT>");
        all
    });
    let listed = specifications
        .iter()
        .fold(String::new(), |mut all, (specification, items)| {
            let _ = write!(all, "<SPECIFICATION IDENTIFIER=\"{specification}\"><CHILDREN>");
            for item in *items {
                let _ = write!(
                    all,
                    "<SPEC-HIERARCHY><OBJECT><SPEC-OBJECT-REF>{item}</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY>"
                );
            }
            all.push_str("</CHILDREN></SPECIFICATION>");
            all
        });
    format!(
        "<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\"><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER=\"type-1\"><SPEC-ATTRIBUTES>{declared}</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES><SPEC-OBJECTS>{held}</SPEC-OBJECTS><SPECIFICATIONS>{listed}</SPECIFICATIONS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
    )
}

/// One specification that lists exactly the objects the file holds.
fn whole(items: &[&str]) -> String {
    document(PROJECT, items, &[("module-1", items)])
}

struct Repository {
    temp: tempfile::TempDir,
}

impl Repository {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temporary directory");
        let root = temp.path();
        fs::create_dir_all(root.join("scope/spec/functional")).expect("records directory");
        fs::create_dir_all(root.join("module/schemas")).expect("schema directory");
        fs::write(
            root.join("module/schemas/FR.json"),
            r#"{"properties":{"externalSource":{"$ref":"externalSource.json"},"acceptanceCriteria":{"type":"array","items":{"$ref":"criteria.json"}}}}"#,
        )
        .expect("schema");
        fs::write(
            root.join("module/mappings.yaml"),
            "models:\n  FR:\n    properties:\n      externalSource:\n        kind: frontmatter\n        source:\n          key: external_source\n        lossless: false\n      acceptanceCriteria:\n        kind: typed-table\n        source:\n          section: Acceptance Criteria\n          columns: [ID, Criteria, Verification]\n",
        )
        .expect("module mapping");
        let definitions: BTreeMap<&str, &str> = DEFINITIONS.iter().map(|id| (*id, *id)).collect();
        fs::write(
            root.join("mapping.json"),
            serde_json::to_vec(&json!({
                "schemaVersion": "quoin-reqif-import-mapping/v1",
                "attributeDefinitions": definitions,
                "revisionKind": "integer"
            }))
            .expect("mapping JSON"),
        )
        .expect("mapping file");
        Self { temp }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.temp.path().join(relative)
    }

    fn run(&self, file: &str, reqif: &str, extra: &[&str]) -> Output {
        let input = self.path(file);
        fs::write(&input, reqif).expect("ReqIF input");
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(["import", "reqif", "--input"])
            .arg(input)
            .arg("--scope")
            .arg(self.path("scope"))
            .arg("--module")
            .arg(self.path("module"))
            .arg("--mapping")
            .arg(self.path("mapping.json"))
            .args(extra)
            .current_dir(self.temp.path())
            .env("IX_HOME", self.path("home"))
            .output()
            .expect("quoin binary runs")
    }

    /// The text report of an import that exits 0.
    fn text(&self, file: &str, reqif: &str) -> String {
        let output = self.run(file, reqif, &[]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8 report")
    }

    /// The `--json` report of an import that exits 0.
    fn report(&self, file: &str, reqif: &str) -> Value {
        let output = self.run(file, reqif, &["--json"]);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("JSON report")
    }

    fn records(&self) -> BTreeMap<String, String> {
        fs::read_dir(self.path("scope/spec/functional"))
            .expect("records directory")
            .map(|entry| {
                let entry = entry.expect("record");
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    fs::read_to_string(entry.path()).expect("record text"),
                )
            })
            .collect()
    }
}

/// The source item ids of a report list, each with its `reason` if it has one.
fn named(report: &Value, list: &str) -> Vec<String> {
    report[list]
        .as_array()
        .expect("report list")
        .iter()
        .map(|entry| {
            let item = entry["itemId"].as_str().expect("item id");
            entry["reason"]
                .as_str()
                .map_or_else(|| item.to_owned(), |reason| format!("{item} {reason}"))
        })
        .collect()
}

#[test]
#[trace("FR-254-AC-13", "FR-254-AC-14")]
fn a_removed_requirement_is_counted_and_named_and_its_record_is_kept() {
    let repo = Repository::new();
    let first = repo.text("requirements.reqif", &whole(&["a", "b", "c"]));
    assert!(
        first.contains("No earlier requirement of this source: nothing to compare."),
        "{first}"
    );
    let unchanged = repo.text("requirements.reqif", &whole(&["a", "b", "c"]));
    assert!(
        unchanged.contains(
            "No requirement is gone: all 3 earlier requirements of this source are in the file."
        ),
        "{unchanged}"
    );
    let before = repo.records();

    let text = repo.text("requirements.reqif", &whole(&["a", "c"]));
    assert!(
        text.contains("1 requirement is gone from the file. Its record is unchanged and stays until a person decides."),
        "{text}"
    );
    assert!(
        text.contains("FR-002 spec/functional/FR-002-requirement-b.md (vendor/project, item b)"),
        "{text}"
    );
    assert_eq!(repo.records(), before);

    let report = repo.report("requirements.reqif", &whole(&["a", "c"]));
    assert_eq!(report["goneCount"], 1, "{report}");
    assert_eq!(report["compared"], 3, "{report}");
    assert_eq!(
        report["gone"],
        json!([{
            "localId": "FR-002",
            "path": "spec/functional/FR-002-requirement-b.md",
            "sourceNamespace": "vendor/project",
            "itemId": "b"
        }])
    );
    assert_eq!(report["notCompared"], json!([]));
    assert_eq!(repo.records(), before);

    let returned = repo.report("requirements.reqif", &whole(&["a", "b", "c"]));
    assert_eq!(returned["goneCount"], 0, "{returned}");
    assert_eq!(returned["unchanged"], 3, "{returned}");
    assert_eq!(returned["created"], 0, "{returned}");
    assert_eq!(repo.records(), before);
}

#[test]
#[trace("FR-254-AC-14")]
fn a_requirement_moved_between_specifications_is_not_gone() {
    let repo = Repository::new();
    let first = document(
        PROJECT,
        &["a", "b", "c"],
        &[("module-1", &["a", "b"]), ("module-2", &["c"])],
    );
    repo.text("requirements.reqif", &first);
    let moved = document(
        PROJECT,
        &["a", "b", "c"],
        &[("module-1", &["a"]), ("module-2", &["c", "b"])],
    );
    let report = repo.report("requirements.reqif", &moved);
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(report["compared"], 3, "{report}");

    // The new place is what a later file is compared with.
    let without_second = document(PROJECT, &["a"], &[("module-1", &["a"])]);
    let report = repo.report("requirements.reqif", &without_second);
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(
        named(&report, "notCompared"),
        ["b specification-not-in-file", "c specification-not-in-file"]
    );
}

#[test]
#[trace("FR-254-AC-15")]
fn another_file_or_project_is_never_reported_as_gone() {
    let repo = Repository::new();
    repo.text("first.reqif", &whole(&["a", "b"]));
    let before = repo.records();

    let other_module = document(PROJECT, &["c"], &[("module-2", &["c"])]);
    let text = repo.text("second.reqif", &other_module);
    assert!(!text.contains("gone from the file"), "{text}");
    assert!(
        text.contains("Not compared, the file does not hold a specification that listed them:"),
        "{text}"
    );
    let report = repo.report("second.reqif", &other_module);
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(report["compared"], 1, "{report}");
    assert_eq!(
        named(&report, "notCompared"),
        ["a specification-not-in-file", "b specification-not-in-file"]
    );

    let other_project = document("vendor/other", &["d"], &[("module-1", &["d"])]);
    let report = repo.report("third.reqif", &other_project);
    assert_eq!(report["notCompared"], json!([]), "{report}");
    let report = repo.report("first.reqif", &other_project);
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(report["compared"], 1, "{report}");
    assert_eq!(
        named(&report, "notCompared"),
        ["a source-not-in-file", "b source-not-in-file"]
    );

    let records = repo.records();
    for (name, record) in before {
        assert_eq!(records[&name], record, "{name}");
    }
}

#[test]
#[trace("FR-254-AC-15")]
fn a_file_without_specifications_is_compared_by_its_name() {
    let repo = Repository::new();
    let plain = |items: &[&str]| document(PROJECT, items, &[]);
    repo.text("one.reqif", &plain(&["a", "b"]));
    let report = repo.report("two.reqif", &plain(&["c"]));
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(
        named(&report, "notCompared"),
        ["a different-file", "b different-file"]
    );
    let report = repo.report("one.reqif", &plain(&["a"]));
    assert_eq!(named(&report, "gone"), ["b"]);
    assert_eq!(named(&report, "notCompared"), ["c different-file"]);
}

#[test]
#[trace("FR-254-AC-15")]
fn a_record_whose_file_was_never_recorded_is_not_reported_as_gone() {
    let repo = Repository::new();
    repo.text("requirements.reqif", &whole(&["a", "b"]));
    let state_path = repo.path("scope/.quoin/reqif-import-state.json");
    let mut state: Value =
        serde_json::from_slice(&fs::read(&state_path).expect("state")).expect("state JSON");
    for entry in state["items"].as_array_mut().expect("entries") {
        assert!(
            entry
                .as_object_mut()
                .expect("entry")
                .remove("seen_in")
                .is_some()
        );
    }
    fs::write(&state_path, serde_json::to_vec(&state).expect("state JSON")).expect("state");
    let report = repo.report("requirements.reqif", &whole(&["a"]));
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(named(&report, "notCompared"), ["b origin-not-recorded"]);
}

#[test]
#[trace("FR-254-AC-16")]
fn an_incomplete_file_claims_nothing_gone() {
    let repo = Repository::new();
    repo.text("requirements.reqif", &whole(&["a", "b", "c"]));
    let before = repo.records();
    let partial = document(PROJECT, &["a", "c"], &[("module-1", &["a", "b", "c"])]);

    let output = repo.run("requirements.reqif", &partial, &[]);
    let text = String::from_utf8_lossy(&output.stdout);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{text}{diagnostics}");
    assert!(
        diagnostics.contains("reqif.file-incomplete"),
        "{diagnostics}"
    );
    assert!(!text.contains("gone from the file"), "{text}");
    assert!(
        text.contains("Not compared, the file is incomplete"),
        "{text}"
    );
    assert!(text.contains("item b"), "{text}");

    let output = repo.run("requirements.reqif", &partial, &["--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(named(&report, "notCompared"), ["b file-incomplete"]);
    assert_eq!(repo.records(), before);
}

const RECORD_B: &str = "scope/spec/functional/FR-002-requirement-b.md";

#[test]
#[trace("FR-254-AC-17")]
fn deleting_the_record_of_a_gone_requirement_retires_it_once() {
    let repo = Repository::new();
    repo.text("requirements.reqif", &whole(&["a", "b"]));
    let original = fs::read_to_string(repo.path(RECORD_B)).expect("record of b");
    assert!(original.contains("FR-002-AC-1"), "{original}");
    fs::remove_file(repo.path(RECORD_B)).expect("a person deletes the record");

    let text = repo.text("requirements.reqif", &whole(&["a"]));
    assert!(
        text.contains("1 requirement whose record was deleted is no longer in the file. It is retired from the import state:"),
        "{text}"
    );
    assert!(text.contains("item b"), "{text}");
    assert!(!repo.path(RECORD_B).exists());

    let report = repo.report("requirements.reqif", &whole(&["a"]));
    assert_eq!(report["retired"], json!([]), "{report}");
    assert_eq!(report["goneCount"], 0, "{report}");
    assert_eq!(report["compared"], 1, "{report}");

    repo.text("requirements.reqif", &whole(&["a", "c"]));
    assert!(
        repo.path("scope/spec/functional/FR-003-requirement-c.md")
            .is_file(),
        "a new requirement does not take the retired id"
    );

    let report = repo.report("requirements.reqif", &whole(&["a", "b", "c"]));
    assert_eq!(report["created"], 1, "{report}");
    let returned = fs::read_to_string(repo.path(RECORD_B)).expect("record of b again");
    assert!(returned.contains("id: FR-002"), "{returned}");
    assert!(returned.contains("FR-002-AC-1"), "{returned}");
    let report = repo.report("requirements.reqif", &whole(&["a", "b", "c"]));
    assert_eq!(report["unchanged"], 3, "{report}");
}

#[test]
#[trace("FR-254-AC-17")]
fn only_a_file_that_covers_a_deleted_record_retires_it() {
    let repo = Repository::new();
    repo.text("requirements.reqif", &whole(&["a", "b"]));
    fs::remove_file(repo.path(RECORD_B)).expect("a person deletes the record");

    let other_module = document(PROJECT, &["c"], &[("module-2", &["c"])]);
    let report = repo.report("second.reqif", &other_module);
    assert_eq!(report["retired"], json!([]), "{report}");

    let report = repo.report("requirements.reqif", &whole(&["a"]));
    assert_eq!(named(&report, "retired"), ["b"]);
    assert_eq!(report["goneCount"], 0, "{report}");
}

#[test]
#[trace("FR-254-AC-18")]
fn a_missing_record_of_a_held_or_unprovable_requirement_is_refused() {
    let repo = Repository::new();
    repo.text("requirements.reqif", &whole(&["a", "b"]));
    fs::remove_file(repo.path(RECORD_B)).expect("a person deletes the record");
    let records = repo.records();
    let state_path = repo.path("scope/.quoin/reqif-import-state.json");
    let state = fs::read_to_string(&state_path).expect("state");

    let partial = document(PROJECT, &["a"], &[("module-1", &["a", "b"])]);
    for (reqif, why) in [
        (whole(&["a", "b"]), "is still in the file"),
        (partial, "the file is incomplete"),
    ] {
        let output = repo.run("requirements.reqif", &reqif, &[]);
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{diagnostics}");
        for part in ["reqif.record-missing", why, "restore the record"] {
            assert!(diagnostics.contains(part), "{part}: {diagnostics}");
        }
        assert_eq!(repo.records(), records);
        assert_eq!(fs::read_to_string(&state_path).expect("state"), state);
    }
}

#[test]
#[trace("FR-254-AC-15")]
fn a_source_that_is_wholly_gone_from_its_file_is_named() {
    let repo = Repository::new();
    let both = whole(&["a", "b"]);
    let (head, tail) = both
        .split_once("<SPEC-OBJECT IDENTIFIER=\"b\">")
        .expect("object b");
    let both = format!(
        "{head}<SPEC-OBJECT IDENTIFIER=\"b\">{}",
        tail.replacen(PROJECT, "vendor/second", 1)
    );
    repo.text("requirements.reqif", &both);
    let text = repo.text("requirements.reqif", &whole(&["a"]));
    assert!(
        text.contains("Not compared, the file holds no requirement of their source:"),
        "{text}"
    );
    assert!(text.contains("item b"), "{text}");
    assert!(!text.contains("gone from the file"), "{text}");
}

#[test]
#[trace("FR-254-AC-17")]
fn a_dependency_on_a_retired_requirement_is_refused() {
    let repo = Repository::new();
    let depends = |items: &[&str]| {
        whole(items).replacen("THE-VALUE=\"None\"", "THE-VALUE=\"[&quot;b&quot;]\"", 1)
    };
    repo.text("requirements.reqif", &depends(&["a", "b"]));
    fs::remove_file(repo.path(RECORD_B)).expect("a person deletes the record");
    let records = repo.records();
    let state_path = repo.path("scope/.quoin/reqif-import-state.json");
    let state = fs::read_to_string(&state_path).expect("state");

    let output = repo.run("requirements.reqif", &depends(&["a"]), &[]);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{diagnostics}");
    for part in [
        "reqif.dependency-unresolved",
        "restore the record",
        "remove the dependency at its source",
    ] {
        assert!(diagnostics.contains(part), "{part}: {diagnostics}");
    }
    assert_eq!(repo.records(), records);
    assert_eq!(fs::read_to_string(&state_path).expect("state"), state);
}
