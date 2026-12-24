// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The real `quoin completeness` command stays advisory for vocabulary gaps
//! unless strict mode is requested (FR-037).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test fixtures may panic"
)]

use ix_trace_rs::trace;
use serde_json::Value;
use std::fs;
use std::process::Command;

fn json_at<'a>(value: &'a Value, pointer: &str) -> &'a Value {
    value.pointer(pointer).unwrap_or(&Value::Null)
}

const MODULE: &str = "name: iso\n\
    artifact_types:\n\
    \x20 - name: NFR\n\
    \x20   frontmatter_schema_ref: schemas/nfr.json\n\
    traceability:\n\
    \x20 vocabulary_coverage:\n\
    \x20   - name: quality-characteristics\n\
    \x20     from: NFR\n\
    \x20     field: quality_attribute\n\
    \x20     check: vocabulary-coverage\n";

fn setup() -> (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir) {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated config root");
    let module = tempfile::tempdir().expect("module fixture");
    fs::create_dir_all(repo.path().join("spec")).expect("bundle directory");
    fs::create_dir_all(module.path().join("schemas")).expect("schema directory");
    let manifest = MODULE.replace(
        "check: vocabulary-coverage",
        "justified_absence_field: excluded\n      check: vocabulary-coverage",
    );
    fs::write(module.path().join("manifest.yaml"), manifest).expect("module manifest");
    fs::write(
        module.path().join("schemas/nfr.json"),
        r#"{"properties":{"quality_attribute":{"enum":["security","reliability"]}}}"#,
    )
    .expect("module schema");
    (repo, home, module)
}

fn run(
    repo: &tempfile::TempDir,
    home: &tempfile::TempDir,
    module: &tempfile::TempDir,
    strict: bool,
) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["completeness", "--json"])
        .arg("--repo")
        .arg(repo.path())
        .arg("--bundle")
        .arg(repo.path().join("spec"))
        .arg("--module")
        .arg(module.path())
        .current_dir(repo.path())
        .env("IX_HOME", home.path());
    if strict {
        command.arg("--strict");
    }
    command.output().expect("the native quoin binary runs")
}

#[trace("FR-037-AC-9")]
#[test]
fn tc_1915_completeness_reports_a_real_gap_as_advisory() {
    let repo = tempfile::tempdir().expect("repository fixture");
    let home = tempfile::tempdir().expect("isolated config root");
    let module = tempfile::tempdir().expect("module fixture");
    fs::create_dir_all(repo.path().join("spec")).expect("bundle directory");
    fs::create_dir_all(module.path().join("schemas")).expect("schema directory");
    fs::write(module.path().join("manifest.yaml"), MODULE).expect("module manifest");
    fs::write(
        module.path().join("schemas/nfr.json"),
        r#"{"properties":{"quality_attribute":{"enum":["security","reliability"]}}}"#,
    )
    .expect("module schema");
    fs::write(
        repo.path().join("spec/NFR-001.md"),
        "---\ntype: NFR\nquality_attribute: security\n---\nbody\n",
    )
    .expect("bundle document");

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["completeness", "--json"])
        .arg("--repo")
        .arg(repo.path())
        .arg("--bundle")
        .arg(repo.path().join("spec"))
        .arg("--module")
        .arg(module.path())
        .current_dir(repo.path())
        .env("IX_HOME", home.path())
        .output()
        .expect("the native quoin binary runs");

    assert!(
        output.status.success(),
        "advisory gaps should exit 0: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("CONDITIONAL"), "{stdout}");
    assert!(stdout.contains("reliability"), "{stdout}");
}

#[trace("FR-037-AC-10")]
#[test]
fn tc_1915_unjustified_exclusion_fails_without_strict_mode() {
    let (repo, home, module) = setup();
    fs::write(
        repo.path().join("spec/NFR-001.md"),
        "---\ntype: NFR\nquality_attribute: security\nexcluded: reliability\n---\nno reason table\n",
    )
    .expect("bundle document");

    let output = run(&repo, &home, &module, false);
    assert!(
        !output.status.success(),
        "high findings must fail: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("unjustified-exclusion"));
}

#[trace("FR-037-AC-11")]
#[test]
fn tc_1915_strict_mode_fails_on_an_unowned_gap_alone() {
    let (repo, home, module) = setup();
    fs::write(
        repo.path().join("spec/NFR-001.md"),
        "---\ntype: NFR\nquality_attribute: security\n---\nbody\n",
    )
    .expect("bundle document");

    let output = run(&repo, &home, &module, true);
    assert!(
        !output.status.success(),
        "strict gaps must fail: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("unowned"));
}

#[trace("FR-037-AC-13")]
#[test]
fn tc_1915_reported_unowned_values_match_the_bundle_projection() {
    let (repo, home, module) = setup();
    fs::write(
        repo.path().join("spec/NFR-001.md"),
        "---\ntype: NFR\nquality_attribute: security\n---\nbody\n",
    )
    .expect("first bundle document");
    let output = run(&repo, &home, &module, false);
    assert!(output.status.success(), "advisory gaps should exit 0");
    let payload: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON output");
    let unowned: Vec<&str> = json_at(&payload, "/findings")
        .as_array()
        .expect("findings array")
        .iter()
        .filter(|finding| finding.get("kind").and_then(Value::as_str) == Some("unowned"))
        .filter_map(|finding| finding.get("value").and_then(Value::as_str))
        .collect();
    assert_eq!(unowned, vec!["reliability"]);
    assert_eq!(json_at(&payload, "/rollups/0/owned"), 1);
    assert_eq!(json_at(&payload, "/rollups/0/unowned"), 1);
}

/// The setup bundle with every declared value owned, read with two modules: the
/// good one and one whose manifest is `manifest`.
fn run_with_second_module(manifest: &str, flags: &[&str]) -> std::process::Output {
    let (repo, home, module) = setup();
    for value in ["security", "reliability"] {
        fs::write(
            repo.path().join(format!("spec/{value}.md")),
            format!("---\ntype: NFR\nquality_attribute: {value}\n---\nbody\n"),
        )
        .expect("bundle document");
    }
    let second = repo.path().join("second-module");
    fs::create_dir_all(&second).expect("second module");
    fs::write(second.join("manifest.yaml"), manifest).expect("second manifest");
    let modules = std::env::join_paths([module.path(), second.as_path()]).expect("module paths");
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("completeness")
        .args(flags)
        .arg("--repo")
        .arg(repo.path())
        .arg("--bundle")
        .arg(repo.path().join("spec"))
        .current_dir(repo.path())
        .env("IX_HOME", home.path())
        .env("QUOIN_MODULE_PATHS", modules)
        .output()
        .expect("the native quoin binary runs")
}

/// Provenance: PLAT-2808
#[trace("FR-037-AC-14")]
#[test]
fn tc_2808_a_module_whose_manifest_does_not_parse_is_named_and_not_complete() {
    let complete = run_with_second_module("name: second\n", &["--strict"]);
    let stdout = String::from_utf8_lossy(&complete.stdout);
    assert!(complete.status.success(), "{stdout}");
    assert!(stdout.contains("PASS"), "{stdout}");

    let broken = "name: [second\n";
    let advisory = run_with_second_module(broken, &[]);
    let stdout = String::from_utf8_lossy(&advisory.stdout);
    let stderr = String::from_utf8_lossy(&advisory.stderr);
    assert!(advisory.status.success(), "{stderr}");
    assert!(stdout.contains("UNCHECKED"), "{stdout}");
    assert!(!stdout.contains("PASS"), "{stdout}");
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("second-module") && line.contains("does not parse")),
        "{stderr}"
    );

    let strict = run_with_second_module(broken, &["--strict", "--json"]);
    assert_eq!(strict.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&strict.stdout).expect("a JSON report");
    assert_eq!(json_at(&report, "/verdict"), "UNCHECKED");
    let module = json_at(&report, "/unreadableModules/0/module");
    assert!(
        module
            .as_str()
            .is_some_and(|module| module.ends_with("second-module")),
        "{report}"
    );
}

/// Whether the reader takes the last value or refuses the key, the module is
/// read or named, never dropped.
///
/// Provenance: PLAT-2808
#[trace("FR-037-AC-14")]
#[test]
fn tc_2808_a_module_with_a_repeated_key_is_read_or_named() {
    let manifest = MODULE.replace("quality-characteristics", "second-vocabulary");
    let output = run_with_second_module(&format!("name: first\n{manifest}"), &["--json"]);
    let report: Value = serde_json::from_slice(&output.stdout).expect("a JSON report");
    let seen = |pointer: &str| json_at(&report, pointer).to_string();
    assert!(
        seen("/unresolved").contains("second-vocabulary")
            || seen("/unreadableModules").contains("second-module"),
        "{report}"
    );
}

#[trace("FR-037-AC-16")]
#[test]
fn a_document_that_was_not_read_is_named_and_fails_strict_completeness() {
    let (repo, home, module) = setup();
    for (name, value) in [("NFR-001", "security"), ("NFR-002", "reliability")] {
        fs::write(
            repo.path().join(format!("spec/{name}.md")),
            format!("---\nid: {name}\ntype: NFR\nquality_attribute: {value}\n---\nbody\n"),
        )
        .expect("bundle document");
    }
    let clean = run(&repo, &home, &module, true);
    let stdout = String::from_utf8_lossy(&clean.stdout);
    assert_eq!(clean.status.code(), Some(0), "{stdout}");

    let unread = |path: &str| {
        let output = run(&repo, &home, &module, true);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{path}: {stdout}");
        let report: Value = serde_json::from_slice(&output.stdout).expect("a report");
        assert_eq!(json_at(&report, "/verdict"), "UNCHECKED", "{stdout}");
        assert_eq!(json_at(&report, "/unreadable/0/path"), path, "{stdout}");
    };
    for (bytes, path) in [
        (&b"---\nid: NFR-003\ntype: NFR\nbody\n"[..], "NFR-003.md"),
        (&b"---\nid: [\n---\nbody\n"[..], "NFR-003.md"),
        (&b"---\nid: NFR-003\ntitle: \xe9\n---\n"[..], "NFR-003.md"),
    ] {
        fs::write(repo.path().join("spec").join(path), bytes).expect("bad document");
        unread(path);
    }
    fs::remove_file(repo.path().join("spec/NFR-003.md")).expect("remove");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = repo.path().join("spec/locked");
        fs::create_dir(&locked).expect("folder");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("lock");
        // A privileged user lists it all the same.
        if fs::read_dir(&locked).is_err() {
            unread("locked");
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("unlock");
    }
}
