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
use sha2::Digest;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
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

/// Requires the compatible ISO module and its declared provider closure. Run
/// with `IX_SPEC_ARTIFACTS_ISO_MODULE=<module-root>` and
/// `IX_FILAMENT_MODULES_PATH=<provider-roots>` set, then select this test with
/// `ix-build run --units 2 --memory 6GB -- cargo test --locked -p quoin-cli reqif -j 4 -- --test-threads=4 --include-ignored`.
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "real-module probe; run with IX_SPEC_ARTIFACTS_ISO_MODULE and IX_FILAMENT_MODULES_PATH set, using cargo test --include-ignored"
)]
#[trace(
    "FR-254-AC-2",
    "FR-254-AC-3",
    "FR-254-AC-5",
    "FR-254-AC-6",
    "FR-254-AC-7",
    "FR-254-AC-8",
    "FR-254-AC-9"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one repository is imported, matrixed and re-imported, and each step reads the last"
)]
fn reqif_imported_criterion_traces_through_matrix_after_reimport() {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated IX home");
    let root = repo.path();
    let module = std::env::var_os("IX_SPEC_ARTIFACTS_ISO_MODULE")
        .expect("IX_SPEC_ARTIFACTS_ISO_MODULE must point to the compatible ISO module");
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
                  revision: Option<&str>,
                  timestamp: Option<&str>,
                  transport_id: &str| {
        let attrs = definitions
            .iter()
            .fold(String::new(), |mut attrs, (key, id)| {
                if (*key == "IX_SOURCE_REVISION" && revision.is_none())
                    || (*key == "IX_SOURCE_LAST_CHANGED" && timestamp.is_none())
                {
                    return attrs;
                }
                let value = match *key {
                    "IX_SOURCE_NAMESPACE" => "vendor/project".to_owned(),
                    "IX_REQUIREMENT_KIND" => "FR".to_owned(),
                    "IX_REQUIREMENT_TITLE" => "Imported requirement".to_owned(),
                    "IX_REQUIREMENT_DESCRIPTION" => {
                        "Description | source data & context.".to_owned()
                    }
                    "IX_REQUIREMENT_WHY" => "Rationale | source data & context.".to_owned(),
                    "IX_REQUIREMENT_DEPENDENCIES" => dependencies.to_owned(),
                    "IX_CRITERIA_JSON" => {
                        let criteria = if criterion.is_empty() {
                            serde_json::json!([{
                                "key": "support",
                                "text": "Changed text remains traceable.",
                                "verification": "Test"
                            }])
                        } else {
                            serde_json::json!([
                                {
                                    "key": "accept",
                                    "text": criterion,
                                    "verification": "Test"
                                },
                                {
                                    "key": "support",
                                    "text": "Supporting imported criterion.",
                                    "verification": "Test"
                                }
                            ])
                        };
                        criteria.to_string()
                    }
                    "IX_SOURCE_ITEM_ID" => "native-item-1".to_owned(),
                    "IX_SOURCE_REVISION" => revision.unwrap_or_default().to_owned(),
                    "IX_SOURCE_LAST_CHANGED" => timestamp.unwrap_or_default().to_owned(),
                    _ => unreachable!(),
                };
                let encoded = value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
                let _ = write!(attrs, "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{encoded}\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{id}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>");
                attrs
            });
        let declared = definitions
            .iter()
            .fold(String::new(), |mut declared, (_, id)| {
                let _ = write!(
                    declared,
                    "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>"
                );
                declared
            });
        format!(
            "<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\"><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER=\"type-1\"><SPEC-ATTRIBUTES>{declared}</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES><SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER=\"{transport_id}\"><VALUES>{attrs}</VALUES></SPEC-OBJECT></SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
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
        "Imported text | source data & context.",
        "None",
        Some("1"),
        Some("2026-12-21T12:00:00Z"),
        "transport-1",
    );
    for (invalid, code) in [
        (
            source(
                "Invalid timestamp.",
                "None",
                Some("1"),
                Some("not-a-timestamp"),
                "transport-time",
            ),
            "reqif.timestamp-invalid",
        ),
        (
            source(
                "Unresolved dependency.",
                "[\"missing-item\"]",
                Some("1"),
                Some("2026-12-21T12:00:00Z"),
                "transport-dependency",
            ),
            "reqif.dependency-unresolved",
        ),
        (
            source(
                "Missing mapped revision.",
                "None",
                None,
                Some("2026-12-21T12:00:00Z"),
                "transport-revision",
            ),
            "reqif.revision-missing",
        ),
        (
            source(
                "Imported *emphasis*.",
                "None",
                Some("1"),
                Some("2026-12-21T12:00:00Z"),
                "transport-markdown",
            ),
            "reqif.markdown-unroundtrippable",
        ),
        (
            format!("{}{}", valid_first, " ".repeat(16 * 1024 * 1024 + 1)),
            "reqif.input-invalid",
        ),
        (
            valid_first.replace(
                "<SPEC-OBJECT IDENTIFIER=\"transport-1\"",
                "<SPEC-OBJECT IDENTIFIER=\"transport-1\" IS-DELETED=\"true\"",
            ),
            "reqif.tombstone-refused",
        ),
        (
            valid_first
                .replace(
                    "</SPEC-ATTRIBUTES>",
                    "<ATTRIBUTE-DEFINITION-BOOLEAN IDENTIFIER=\"foreign-deleted-1\" LONG-NAME=\"ReqIF.ForeignDeleted\"/></SPEC-ATTRIBUTES>",
                )
                .replace(
                    "<VALUES>",
                    "<VALUES><ATTRIBUTE-VALUE-BOOLEAN THE-VALUE=\"true\"><DEFINITION><ATTRIBUTE-DEFINITION-BOOLEAN-REF>foreign-deleted-1</ATTRIBUTE-DEFINITION-BOOLEAN-REF></DEFINITION></ATTRIBUTE-VALUE-BOOLEAN>",
                ),
            "reqif.tombstone-refused",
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
    let first_record = root.join("spec/functional/FR-001-imported-requirement.md");
    let first_record_before_partial = fs::read(&first_record).expect("first imported record");
    let second_object = valid_first
        .split("<SPEC-OBJECTS>")
        .nth(1)
        .unwrap()
        .split("</SPEC-OBJECTS>")
        .next()
        .unwrap()
        .replace("native-item-1", "native-item-2")
        .replace("transport-1", "transport-2")
        .replace("Imported requirement", "Second requirement");
    let partial_batch = valid_first.replace(
        "</SPEC-OBJECTS>",
        &format!("{second_object}</SPEC-OBJECTS>"),
    );
    let batch_output = import(&partial_batch, false);
    assert_eq!(
        batch_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&batch_output.stderr)
    );
    let absent_record = root.join("spec/functional/FR-002-second-requirement.md");
    let absent_record_before_partial = fs::read(&absent_record).expect("second imported record");
    let partial_reimport = import(&valid_first, false);
    assert_eq!(
        partial_reimport.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&partial_reimport.stderr)
    );
    assert_eq!(
        fs::read(&absent_record).unwrap(),
        absent_record_before_partial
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
    assert!(
        trace_before["claims"]["verifies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim["path"] == "src/lib.rs" && claim["trace_id"] == "FR-001-AC-1")
    );
    let before = quire_matrix();
    let before_criterion =
        matrix_criterion(&before, "FR-001-AC-1").expect("imported criterion in Quire matrix");
    assert_eq!(
        before_criterion["statement"], "Imported text | source data & context.",
        "ReqIF text is preserved by Markdown rendering and Quire parsing"
    );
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
    assert!(
        trace_same["claims"]["verifies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim["path"] == "src/lib.rs" && claim["trace_id"] == "FR-001-AC-1")
    );
    let matrix_same = quire_matrix();
    let same_criterion = matrix_criterion(&matrix_same, "FR-001-AC-1")
        .expect("same-revision criterion in Quire matrix");
    assert_eq!(
        same_criterion["statement"],
        "Imported text | source data & context."
    );
    assert!(
        same_criterion["binders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|binder| binder["path"] == "src/lib.rs")
    );
    let missing_timestamp = source(
        "Imported text | source data & context.",
        "None",
        Some("2"),
        None,
        "transport-1",
    );
    let timestamp_output = import(&missing_timestamp, false);
    assert_eq!(
        timestamp_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&timestamp_output.stderr)
    );
    let state: Value = serde_json::from_slice(
        &fs::read(root.join(".quoin/reqif-import-state.json")).expect("import state"),
    )
    .expect("import state JSON");
    assert_eq!(state["items"][0]["current"]["revision"], "2");
    assert_eq!(state["items"][0]["current"]["revision_kind"], "integer");
    assert!(state["items"][0]["current"]["pulled_at"].is_string());
    assert_eq!(
        state["items"][0]["current"]["last_changed"],
        "2026-12-21T12:00:00Z"
    );
    let expected_projection = serde_json::json!({
        "source_namespace": "vendor/project",
        "item_id": "native-item-1",
        "requirement_kind": "FR",
        "title": "Imported requirement",
        "description": "Description | source data & context.",
        "why": "Rationale | source data & context.",
        "dependencies": [],
        "criteria": [
            {"key":"accept", "text":"Imported text | source data & context.", "verification":"Test"},
            {"key":"support", "text":"Supporting imported criterion.", "verification":"Test"}
        ]
    });
    let expected_digest_bytes = serde_json_canonicalizer::to_vec(&expected_projection)
        .expect("canonical mapped projection");
    let expected_digest = format!("sha256:{:x}", sha2::Sha256::digest(expected_digest_bytes));
    assert_eq!(state["items"][0]["current"]["digest"], expected_digest);
    assert!(
        fs::read_to_string(&first_record)
            .expect("updated source record")
            .contains("lastChanged: \"2026-12-21T12:00:00Z\"")
    );
    let record_path = first_record;
    fs::OpenOptions::new()
        .append(true)
        .open(&record_path)
        .expect("open imported record for local note")
        .write_all(b"\n## Local note\nKeep this note.\n")
        .expect("append local note outside source projection");
    let changed = source(
        "Changed text remains traceable.",
        "None",
        Some("3"),
        Some("2026-12-21T12:02:00Z"),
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
    assert!(
        trace_after["claims"]["verifies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim["path"] == "src/lib.rs" && claim["trace_id"] == "FR-001-AC-1")
    );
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
    let withdrawn = source(
        "",
        "None",
        Some("4"),
        Some("2026-12-21T12:03:00Z"),
        "transport-1",
    );
    let withdrawal_output = import(&withdrawn, false);
    assert_eq!(
        withdrawal_output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&withdrawal_output.stderr)
    );
    let withdrawn_record = fs::read_to_string(&record_path).expect("withdrawn record");
    assert!(withdrawn_record.contains("## Local note\nKeep this note."));
    assert_ne!(first_record_before_partial, fs::read(&record_path).unwrap());
    assert_eq!(
        fs::read(&absent_record).unwrap(),
        absent_record_before_partial
    );
    assert!(withdrawn_record.contains("FR-001-AC-1 | Withdrawn | Withdrawn"));
    let withdrawn_matrix = quire_matrix();
    let retired_criterion = matrix_criterion(&withdrawn_matrix, "FR-001-AC-1")
        .expect("withdrawn criterion remains in the matrix as history");
    assert_eq!(
        retired_criterion["status"], "retired",
        "the old source test tag remains present but is not live coverage: {retired_criterion}"
    );
    assert!(matrix_criterion(&withdrawn_matrix, "FR-001-AC-2").is_some());
}
