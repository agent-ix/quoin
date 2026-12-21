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

const MODULE: &str = r##"name: quoin-reqif-matrix-fixture
version: 0.1.0
description: ReqIF importer matrix fixture
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
  trace_tags:
    markers:
      - name: rust-trace-attribute
        language: rust
        pattern: '#\[trace\(([^)]*)\)\]'
        template: '#[trace({ids})]'
"##;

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

#[test]
#[trace("FR-250-AC-9")]
fn reqif_imported_criterion_traces_through_matrix_after_reimport() {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated IX home");
    let root = repo.path();
    fs::create_dir_all(root.join("spec/functional")).expect("functional requirements directory");
    fs::create_dir_all(root.join("schemas")).expect("schema directory");
    fs::create_dir_all(root.join("tests")).expect("tests directory");
    fs::write(root.join("manifest.yaml"), MODULE).expect("module manifest");
    fs::write(
        root.join("schemas/FR.json"),
        r#"{"properties":{"externalSource":{"$ref":"externalSource.json"},"acceptanceCriteria":{"$ref":"criteria.json"}}}"#,
    )
    .expect("FR schema");
    fs::write(
        root.join("mappings.yaml"),
        "models:\n  FR:\n    properties:\n      externalSource:\n        kind: frontmatter\n        source:\n          key: external_source\n        lossless: false\n      acceptanceCriteria:\n        kind: typed-table\n        source:\n          section: Acceptance Criteria\n          columns: [ID, Criteria, Verification]\n",
    )
    .expect("FR mapping");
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
    ];
    let mapping_json = serde_json::json!({
        "schemaVersion": "quoin-reqif-import-mapping/v1",
        "attributeDefinitions": definitions.iter().map(|(key, id)| ((*key).to_owned(), (*id).to_owned())).collect::<std::collections::BTreeMap<_, _>>()
    });
    fs::write(
        &mapping,
        serde_json::to_vec(&mapping_json).expect("mapping JSON"),
    )
    .expect("mapping file");
    let source = |criterion: &str| {
        let attrs = definitions
            .iter()
            .map(|(key, id)| {
                let value = match *key {
                    "IX_SOURCE_NAMESPACE" => "vendor/project".to_owned(),
                    "IX_REQUIREMENT_KIND" => "FR".to_owned(),
                    "IX_REQUIREMENT_TITLE" => "Imported requirement".to_owned(),
                    "IX_REQUIREMENT_DESCRIPTION" => "The importer projects this requirement.".to_owned(),
                    "IX_REQUIREMENT_WHY" => "The source owns this content.".to_owned(),
                    "IX_REQUIREMENT_DEPENDENCIES" => "None".to_owned(),
                    "IX_CRITERIA_JSON" => serde_json::json!([{"key":"accept","text":criterion,"verification":"Test"}]).to_string(),
                    _ => unreachable!(),
                };
                format!("<ATTRIBUTE-VALUE-STRING><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{id}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION><THE-VALUE>{value}</THE-VALUE></ATTRIBUTE-VALUE-STRING>")
            })
            .collect::<String>();
        let declared = definitions
            .iter()
            .map(|(_, id)| format!("<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>"))
            .collect::<String>();
        format!(
            "<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\"><CORE-CONTENT><SPEC-TYPES><SPEC-ATTRIBUTES>{declared}</SPEC-ATTRIBUTES></SPEC-TYPES><REQ-IF-CONTENT><SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER=\"transport-1\"><VALUES>{attrs}</VALUES></SPEC-OBJECT></SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
        )
    };
    fs::write(&reqif, source("Imported text is visible.")).expect("initial ReqIF");
    let import = |accept_change: bool| {
        let mut args = vec![
            "import",
            "reqif",
            "--input",
            reqif.to_str().expect("input path"),
            "--scope",
            root.to_str().expect("scope path"),
            "--module",
            root.to_str().expect("module path"),
            "--mapping",
            mapping.to_str().expect("mapping path"),
        ];
        if accept_change {
            args.push("--accept-unversioned-change");
        }
        let output = run_quoin(&args, home.path(), root);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    let matrix = || {
        let output = run_quoin(
            &["matrix", "--repo", ".", "--module", ".", "--json"],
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
    import(false);
    fs::write(
        root.join("tests/imported.rs"),
        "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn verifies_imported_requirement() {}\n",
    )
    .expect("trace-tagged test");
    let before = matrix();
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
    fs::write(&reqif, source("Changed text remains traceable.")).expect("changed ReqIF");
    import(true);
    let after = matrix();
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
