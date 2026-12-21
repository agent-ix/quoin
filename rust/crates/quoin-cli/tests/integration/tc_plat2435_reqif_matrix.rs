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

fn module_arguments(module: &std::path::Path) -> Vec<String> {
    let mut modules = Vec::new();
    let roots = std::env::var_os("IX_FILAMENT_MODULES_PATH")
        .as_deref()
        .map(std::env::split_paths)
        .map(Iterator::collect::<Vec<_>>)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| vec![std::path::PathBuf::from(home).join(".ix/filament/modules")])
        })
        .unwrap_or_default();
    for name in [
        "spec-artifacts-process",
        "spec-objects-architecture",
        "spec-objects-security",
    ] {
        if let Some(provider) = roots
            .iter()
            .map(|root| root.join(name))
            .find(|provider| provider.join("manifest.yaml").is_file())
        {
            modules.push(provider);
        }
    }
    modules.push(module.to_path_buf());
    modules
        .into_iter()
        .flat_map(|module| ["--module".to_owned(), module.to_string_lossy().into_owned()])
        .collect()
}

fn matrix_criterion<'a>(matrix: &'a Value, id: &str) -> Option<&'a Value> {
    if matrix.get("id").and_then(Value::as_str) == Some(id) && matrix.get("binders").is_some() {
        return Some(matrix);
    }
    match matrix {
        Value::Array(values) => values.iter().find_map(|value| matrix_criterion(value, id)),
        Value::Object(values) => values
            .values()
            .find_map(|value| matrix_criterion(value, id)),
        _ => None,
    }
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
    let quire_modules = module_arguments(&module);
    fs::create_dir_all(root.join("spec/functional")).expect("functional requirements directory");
    fs::create_dir_all(root.join("src")).expect("Rust source directory");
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
    let quire_trace = || {
        let mut args = vec![
            "trace".to_owned(),
            "--scope".to_owned(),
            root.to_string_lossy().into_owned(),
        ];
        args.extend(quire_modules.iter().cloned());
        args.extend([
            "--id".to_owned(),
            "FR-001-AC-1".to_owned(),
            "--json".to_owned(),
        ]);
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        let output = run_quire(&args, root);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("Quire trace JSON")
    };
    let quire_matrix = || {
        let mut args = vec![
            "matrix".to_owned(),
            "--scope".to_owned(),
            root.to_string_lossy().into_owned(),
        ];
        args.extend(quire_modules.iter().cloned());
        args.extend(["--format".to_owned(), "json".to_owned()]);
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        let output = run_quire(&args, root);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).expect("Quire coverage matrix JSON")
    };
    let validate = || {
        let mut args = vec![
            "validate".to_owned(),
            "--scope".to_owned(),
            root.to_string_lossy().into_owned(),
        ];
        args.extend(quire_modules.iter().cloned());
        args.push("spec/functional/FR-001-imported-requirement.md".to_owned());
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        let output = run_quire(&args, root);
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
        root.join("src/lib.rs"),
        "#[cfg(test)]\nmod tests {\n    use ix_trace_rs::trace;\n\n    #[trace(\"FR-001-AC-1\")]\n    #[test]\n    fn verifies_imported_requirement() {}\n}\n",
    )
    .expect("trace-tagged test");
    let trace_before = quire_trace();
    assert_eq!(trace_before["resolved"], true);
    let before = quire_matrix();
    let before_criterion =
        matrix_criterion(&before, "FR-001-AC-1").expect("imported criterion in Quire matrix");
    assert!(
        before_criterion["binders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|binder| binder["path"] == "src/lib.rs")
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
    let matrix_same = quire_matrix();
    let same_criterion = matrix_criterion(&matrix_same, "FR-001-AC-1")
        .expect("same-revision criterion in Quire matrix");
    assert!(
        same_criterion["binders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|binder| binder["path"] == "src/lib.rs")
    );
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
    validate();
    let trace_after = quire_trace();
    assert_eq!(trace_after["resolved"], true);
    let after = quire_matrix();
    let after_criterion =
        matrix_criterion(&after, "FR-001-AC-1").expect("stable criterion in Quire matrix");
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
            .any(|binder| binder["path"] == "src/lib.rs")
    );
}
