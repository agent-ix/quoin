// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! ReqIF-imported acceptance criteria remain visible to Quire matrix.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test failures should panic with their fixture assertion"
)]

use ix_trace_rs::trace;
use serde_json::Value;
use std::fs;
use std::process::Command;

fn run_quoin(
    arguments: &[&str],
    home: &std::path::Path,
    cwd: &std::path::Path,
) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .current_dir(cwd)
        .env("IX_HOME", home)
        .output()
        .expect("quoin binary runs")
}

fn run_quire(arguments: &[&str], cwd: &std::path::Path) -> std::process::Output {
    Command::new("quire")
        .args(arguments)
        .current_dir(cwd)
        .output()
        .expect("quire CLI runs")
}

#[test]
#[trace("FR-250-AC-9")]
fn reqif_imported_criterion_traces_through_matrix_after_reimport() {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated IX home");
    let root = repo.path();
    let Some(module) = std::env::var_os("IX_SPEC_ARTIFACTS_ISO_MODULE") else {
        eprintln!("skipped: set IX_SPEC_ARTIFACTS_ISO_MODULE to a compatible ISO module root");
        return;
    };
    let module = std::path::PathBuf::from(module);
    assert!(
        module.join("manifest.yaml").is_file(),
        "real module manifest exists"
    );
    fs::create_dir_all(root.join("spec/functional")).expect("functional requirements directory");
    fs::create_dir_all(root.join("tests")).expect("tests directory");
    let mapping = root.join("mapping.json");
    let reqif = root.join("requirements.reqif");
    let definitions = [
        ("IX_SOURCE_NAMESPACE", "namespace"),
        ("IX_REQUIREMENT_KIND", "kind"),
        ("IX_REQUIREMENT_TITLE", "title"),
        ("IX_REQUIREMENT_DESCRIPTION", "description"),
        ("IX_REQUIREMENT_WHY", "why"),
        ("IX_REQUIREMENT_DEPENDENCIES", "dependencies"),
        ("IX_CRITERIA_JSON", "criteria"),
        ("IX_SOURCE_ITEM_ID", "item-id"),
        ("IX_SOURCE_REVISION", "revision"),
        ("IX_SOURCE_LAST_CHANGED", "last-changed"),
    ];
    let mapping_json = serde_json::json!({
        "schemaVersion": "quoin-reqif-import-mapping/v1",
        "attributeDefinitions": definitions.iter().map(|(key, id)| ((*key).to_owned(), (*id).to_owned())).collect::<std::collections::BTreeMap<_, _>>(),
        "revisionKind": "integer"
    });
    fs::write(
        &mapping,
        serde_json::to_vec(&mapping_json).expect("mapping JSON"),
    )
    .expect("mapping file");
    let source = |criterion: &str,
                  dependencies: &str,
                  revision: &str,
                  timestamp: &str,
                  transport_id: &str| {
        let attrs = definitions
            .iter()
            .map(|(key, id)| {
                let value = match *key {
                    "IX_SOURCE_NAMESPACE" => "vendor/project".to_owned(),
                    "IX_REQUIREMENT_KIND" => "FR".to_owned(),
                    "IX_REQUIREMENT_TITLE" => "Imported requirement".to_owned(),
                    "IX_REQUIREMENT_DESCRIPTION" => "The importer projects this requirement.".to_owned(),
                    "IX_REQUIREMENT_WHY" => "The source owns this content.".to_owned(),
                    "IX_REQUIREMENT_DEPENDENCIES" => dependencies.to_owned(),
                    "IX_CRITERIA_JSON" => serde_json::json!([{"key":"accept","text":criterion,"verification":"Test"}]).to_string(),
                    "IX_SOURCE_ITEM_ID" => "native-item-1".to_owned(),
                    "IX_SOURCE_REVISION" => revision.to_owned(),
                    "IX_SOURCE_LAST_CHANGED" => timestamp.to_owned(),
                    _ => unreachable!(),
                };
                let encoded = value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
                format!("<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{encoded}\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{id}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>")
            })
            .collect::<String>();
        let declared = definitions
            .iter()
            .map(|(_, id)| format!("<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>"))
            .collect::<String>();
        format!(
            "<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\"><CORE-CONTENT><SPEC-TYPES><SPEC-ATTRIBUTES>{declared}</SPEC-ATTRIBUTES></SPEC-TYPES><REQ-IF-CONTENT><SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER=\"{transport_id}\"><VALUES>{attrs}</VALUES></SPEC-OBJECT></SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
        )
    };
    let import = |reqif_text: &str, accept_change: bool| {
        fs::write(&reqif, reqif_text).expect("ReqIF input");
        let mut args = vec![
            "import",
            "reqif",
            "--input",
            reqif.to_str().expect("input path"),
            "--scope",
            root.to_str().expect("scope path"),
            "--module",
            module.to_str().expect("module path"),
            "--mapping",
            mapping.to_str().expect("mapping path"),
        ];
        if accept_change {
            args.push("--accept-unversioned-change");
        }
        run_quoin(&args, home.path(), root)
    };
    let valid_first = source(
        "Imported text is visible.",
        "None",
        "1",
        "2026-12-21T12:00:00Z",
        "transport-1",
    );
    for (invalid, code) in [
        (
            source(
                "Invalid timestamp.",
                "None",
                "1",
                "not-a-timestamp",
                "transport-time",
            ),
            "reqif.timestamp-invalid",
        ),
        (
            source(
                "Unresolved dependency.",
                "[\"missing-item\"]",
                "1",
                "2026-12-21T12:00:00Z",
                "transport-dependency",
            ),
            "reqif.dependency-unresolved",
        ),
    ] {
        let output = import(&invalid, false);
        let output_text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(2), "{code}: {output_text}");
        assert!(output_text.contains(code), "{code}: {output_text}");
        assert_eq!(
            fs::read_dir(root.join("spec/functional")).unwrap().count(),
            0
        );
        assert!(!root.join(".quoin/reqif-import-state.json").exists());
    }
    let object = valid_first
        .split("<SPEC-OBJECTS>")
        .nth(1)
        .unwrap()
        .split("</SPEC-OBJECTS>")
        .next()
        .unwrap()
        .to_owned();
    let second = object.replace("transport-1", "transport-2");
    let duplicate_source_identity =
        valid_first.replace("</SPEC-OBJECTS>", &format!("{second}</SPEC-OBJECTS>"));
    let duplicate_output = import(&duplicate_source_identity, false);
    let duplicate_text = format!(
        "{}{}",
        String::from_utf8_lossy(&duplicate_output.stdout),
        String::from_utf8_lossy(&duplicate_output.stderr)
    );
    assert_eq!(duplicate_output.status.code(), Some(2), "{duplicate_text}");
    assert!(
        duplicate_text.contains("reqif.duplicate-source-identity"),
        "{duplicate_text}"
    );
    assert_eq!(
        fs::read_dir(root.join("spec/functional")).unwrap().count(),
        0
    );
    assert!(!root.join(".quoin/reqif-import-state.json").exists());

    let first_output = import(&valid_first, false);
    assert_eq!(
        first_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first_output.stderr)
    );
    let matrix = || {
        let output = run_quoin(
            &[
                "matrix",
                "--repo",
                ".",
                "--module",
                module.to_str().expect("module path"),
                "--json",
            ],
            home.path(),
            root,
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("matrix JSON")
    };
    let quire_trace = || {
        let output = run_quire(
            &[
                "trace",
                "--scope",
                root.to_str().expect("scope path"),
                "--module",
                module.to_str().expect("module path"),
                "--id",
                "FR-001-AC-1",
                "--json",
            ],
            root,
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("Quire trace JSON")
    };
    let quire_matrix = || {
        let output = run_quire(
            &[
                "matrix",
                "--scope",
                root.to_str().expect("scope path"),
                "--module",
                module.to_str().expect("module path"),
                "--format",
                "json",
            ],
            root,
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("Quire matrix UTF-8")
    };
    let validate = || {
        let output = run_quire(
            &[
                "validate",
                "--scope",
                root.to_str().expect("scope path"),
                "--module",
                module.to_str().expect("module path"),
                "spec/functional/FR-001-imported-requirement.md",
            ],
            root,
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };
    validate();
    fs::write(
        root.join("tests/imported.rs"),
        "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn verifies_imported_requirement() {}\n",
    )
    .expect("trace-tagged test");
    let before = matrix();
    let trace_before = quire_trace();
    assert_eq!(trace_before["resolved"], true);
    assert!(
        !trace_before["claims"]["verifies"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let matrix_before = quire_matrix();
    assert!(matrix_before.contains("FR-001-AC-1"));
    assert!(matrix_before.contains("tests/imported.rs"));
    let before_criterion = before["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "FR-001")
        .expect("imported FR in matrix")["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "FR-001-AC-1")
        .expect("imported criterion");
    assert!(
        before_criterion["binders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|binder| binder["path"] == "tests/imported.rs")
    );
    let same_revision = import(&valid_first, false);
    assert_eq!(
        same_revision.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&same_revision.stderr)
    );
    let trace_same = quire_trace();
    assert_eq!(trace_same["resolved"], true);
    assert!(
        !trace_same["claims"]["verifies"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(quire_matrix().contains("FR-001-AC-1"));
    let changed = source(
        "Changed text remains traceable.",
        "None",
        "2",
        "2026-12-21T12:01:00Z",
        "transport-1",
    );
    let changed_output = import(&changed, false);
    assert_eq!(
        changed_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&changed_output.stderr)
    );
    let after = matrix();
    validate();
    let trace_after = quire_trace();
    assert_eq!(trace_after["resolved"], true);
    assert!(
        !trace_after["claims"]["verifies"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(quire_matrix().contains("FR-001-AC-1"));
    let after_criterion = after["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "FR-001")
        .expect("updated FR in matrix")["criteria"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "FR-001-AC-1")
        .expect("stable criterion");
    assert_eq!(after_criterion["id"], "FR-001-AC-1");
    assert!(
        fs::read_to_string(root.join("spec/functional/FR-001-imported-requirement.md"))
            .expect("updated record")
            .contains("Changed text"),
        "the reimport diff changes the criterion text"
    );
    assert!(
        after_criterion["binders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|binder| binder["path"] == "tests/imported.rs")
    );
}
