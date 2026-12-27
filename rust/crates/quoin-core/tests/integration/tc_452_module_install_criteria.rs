// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The install-path halves of FR-070, FR-074 and FR-075 (quoin#452).
//!
//! `tests/semantic-manifest.test.ts` and `tests/semantic-package-manifest.test.ts`
//! carried these against `installModule`. The criteria are about *a module
//! joining a population* — a package another module already claims, a rejected
//! re-install, the manifest and the pin an accepted install leaves behind — so
//! they are restated where that composition actually happens: the production
//! runtime, a real temporary `~/.ix`, the real vendored contract.
//!
//! A unit test against `ContractGate` proves the rule and not the wiring, and
//! the wiring is what these criteria are about. The reconcile half of the same
//! family lives in `tc_446_reconcile_revalidation.rs`, which already restates
//! FR-070-AC-1 and NFR-017-AC-1 against this same path.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use ix_trace_rs::trace;
use std::fs;
use std::path::{Path, PathBuf};

use crate::common;

use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_core::runtime::{RuntimeSettings, dispatch};
use serde_json::{Value, json};

struct Run {
    stdout: String,
    stderr: String,
    status: i32,
}

impl Run {
    /// The payload of a run that must have succeeded.
    fn ok(&self) -> Value {
        assert_eq!(self.status, 0, "{}", self.stderr);
        serde_json::from_str(&self.stdout).unwrap()
    }

    /// The stderr diagnostics of a run that must have been refused.
    fn refused(&self) -> String {
        assert_eq!(
            self.status, 2,
            "expected a refusal; stdout={} stderr={}",
            self.stdout, self.stderr
        );
        assert_eq!(self.stdout, "", "a refusal carries no payload");
        self.stderr.clone()
    }
}

fn run(op: &str, request: &Value) -> Run {
    let settings = RuntimeSettings {
        ix_home: None,
        semantic_root: Some(semantic_root()),
        composed_proof_verifier: None,
    };
    let response = dispatch(op, request, &settings).unwrap_or_else(|error| Response {
        payload: Value::Null,
        diagnostics: vec![Diagnostic::from(&error)],
        outcome: error.outcome(),
    });
    let stdout = if response.outcome.carries_payload() {
        canonical_json(&response.payload).unwrap()
    } else {
        String::new()
    };
    let stderr = if response.diagnostics.is_empty() {
        String::new()
    } else {
        canonical_json(&response.diagnostics).unwrap()
    };
    Run {
        stdout,
        stderr,
        status: i32::from(response.outcome.code()),
    }
}

/// The real semantic contract `QUOIN_SEMANTIC_ROOT` publishes in production.
/// Materialized once per process from the embedded bytes `quoin-semantic`'s
/// `build.rs` compiles in (PLAT-887 de-vendoring), not read from a
/// source-tree `src/semantic`, which no longer holds a schema tree.
fn semantic_root() -> PathBuf {
    static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "quoin-core-tc-452-install-semantic-{}",
            std::process::id()
        ));
        quoin_semantic::materialize_embedded_contract(&root)
            .expect("the embedded semantic contract materializes");
        root
    })
    .clone()
}

/// A copy of the `module-ok` fixture under `parent`, renamed to `name`, with
/// `extra` appended to its `semantic` block.
///
/// Edited as TEXT, and the edit is asserted to have landed: the `semantic`
/// block is the last thing in the fixture's `manifest.yaml`, so an appended
/// key joins it. Re-emitting the document would put a YAML writer in the test
/// scaffolding for the sake of two lines.
fn module_copy(parent: &Path, name: &str, extra: &str) -> PathBuf {
    let root = parent.join(name);
    common::copy_module_ok(&root);
    let manifest_path = root.join("manifest.yaml");
    let text = fs::read_to_string(&manifest_path).unwrap();
    let renamed = text.replace(
        "\nname: spec-objects-fixture\n",
        &format!("\nname: {name}\n"),
    );
    assert_ne!(renamed, text, "the fixture's name line moved");
    assert!(
        renamed.trim_end().ends_with("markdown]"),
        "the semantic block is no longer last in the fixture: {renamed}"
    );
    fs::write(&manifest_path, format!("{renamed}{extra}")).unwrap();
    root
}

fn install(home: &Path, source: &Path) -> Run {
    run(
        "modules.install",
        &json!({
            "sources": [format!("path:{}", source.display())],
            "home": home.to_string_lossy(),
        }),
    )
}

fn installed(home: &Path) -> Vec<String> {
    run("modules.list", &json!({ "home": home.to_string_lossy() })).ok()["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|module| module["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A scratch directory and an empty `~/.ix` inside it.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    (dir, home)
}

/// The installer resolves the module schema's semantic-core reference from
/// the pinned embedded bundle, so a new module never reads it from npm.
#[trace("FR-073-AC-7")]
#[test]
fn module_install_accepts_only_exact_published_semantic_core_documents() {
    for (name, uri, accepted) in [
        (
            "core-041-field",
            "https://schemas.agent-ix.org/semantic-core/0.4.1/FieldDecl.json",
            true,
        ),
        (
            "core-044-clause-ref",
            "https://schemas.agent-ix.org/semantic-core/0.4.4/ClauseRef.json",
            true,
        ),
        (
            "core-045-field",
            "https://schemas.agent-ix.org/semantic-core/0.4.5/FieldDecl.json",
            true,
        ),
        (
            "core-046-field",
            "https://schemas.agent-ix.org/semantic-core/0.4.6/FieldDecl.json",
            true,
        ),
        (
            "core-046-new-document",
            "https://schemas.agent-ix.org/semantic-core/0.4.6/NotEnumValuesConstraint.json",
            true,
        ),
        (
            "core-unknown-version",
            "https://schemas.agent-ix.org/semantic-core/0.4.7/SemanticId.json",
            false,
        ),
        (
            "core-missing-041-document",
            "https://schemas.agent-ix.org/semantic-core/0.4.1/NotEnumValuesConstraint.json",
            false,
        ),
        (
            "core-missing-044-document",
            "https://schemas.agent-ix.org/semantic-core/0.4.4/NotEnumValuesConstraint.json",
            false,
        ),
        (
            "core-missing-legacy-document",
            "https://schemas.agent-ix.org/semantic-core/0.4.5/NotEnumValuesConstraint.json",
            false,
        ),
    ] {
        let (dir, home) = scratch();
        let module = module_copy(dir.path(), name, "");
        let schema_path = module.join("schemas/Entity.json");
        let mut schema: Value = serde_json::from_slice(&fs::read(&schema_path).unwrap()).unwrap();
        schema["properties"]["fields"]["items"] = json!({ "$ref": uri });
        fs::write(&schema_path, serde_json::to_vec(&schema).unwrap()).unwrap();

        let result = install(&home, &module);
        if accepted {
            result.ok();
            assert_eq!(installed(&home), vec![name.to_owned()], "{uri}");
        } else {
            assert!(
                result.refused().contains("semantic.schema-ref-unshipped"),
                "{uri}: {}",
                result.stderr
            );
            assert!(
                installed(&home).is_empty(),
                "the refused module was installed"
            );
        }
    }
}

/// A refused semantic-core upgrade preserves the previously installed module
/// and its exact schema bytes so the existing version remains readable.
#[trace("FR-070-AC-3", "FR-073-AC-8")]
#[test]
fn rejected_semantic_schema_reinstall_preserves_the_previous_install() {
    let (dir, home) = scratch();
    let stable = module_copy(dir.path(), "stable", "");
    let stable_schema = stable.join("schemas/Entity.json");
    let mut schema: Value = serde_json::from_slice(&fs::read(&stable_schema).unwrap()).unwrap();
    schema["properties"]["fields"]["items"] = json!({
        "$ref": "https://schemas.agent-ix.org/semantic-core/0.4.5/FieldDecl.json"
    });
    fs::write(&stable_schema, serde_json::to_vec(&schema).unwrap()).unwrap();

    install(&home, &stable).ok();
    let installed_schema = home.join("filament/modules/stable/schemas/Entity.json");
    let before = fs::read(&installed_schema).unwrap();

    let bad_parent = dir.path().join("bad");
    fs::create_dir_all(&bad_parent).unwrap();
    let bad = module_copy(&bad_parent, "stable", "");
    let bad_schema = bad.join("schemas/Entity.json");
    let mut schema: Value = serde_json::from_slice(&fs::read(&bad_schema).unwrap()).unwrap();
    schema["properties"]["fields"]["items"] = json!({
        "$ref": "https://schemas.agent-ix.org/semantic-core/0.4.7/FieldDecl.json"
    });
    fs::write(&bad_schema, serde_json::to_vec(&schema).unwrap()).unwrap();

    let refusal = install(&home, &bad).refused();
    assert!(
        refusal.contains("semantic.schema-ref-unshipped"),
        "{refusal}"
    );
    assert_eq!(installed(&home), vec!["stable".to_owned()]);
    assert_eq!(fs::read(&installed_schema).unwrap(), before);
}

// Exercise the evidence_kinds case through installation and the embedded schema.
#[trace("FR-070-AC-14")]
#[test]
fn the_embedded_contract_admits_a_module_with_an_evidence_kind_registry() {
    let (dir, home) = scratch();
    let module = module_copy(dir.path(), "recovery-evidence", "");
    let manifest_path = module.join("manifest.yaml");
    let manifest = fs::read_to_string(&manifest_path).unwrap();
    let registry = concat!(
        "\nevidence_kinds:\n",
        "  recovery-drill:\n",
        "    description: A drill that restored a system from backup.\n",
        "    facts:\n",
        "      timed_restore: The time and data loss measured in a passed restore.\n",
    );
    fs::write(&manifest_path, format!("{manifest}{registry}")).unwrap();

    install(&home, &module).ok();
    let installed_manifest =
        fs::read_to_string(home.join("filament/modules/recovery-evidence/manifest.yaml")).unwrap();
    assert!(
        installed_manifest.contains(registry),
        "{installed_manifest}"
    );
}

/// A second module declaring a package another installed module already claims
/// is refused, and the refusal names BOTH modules.
///
/// The first install is the control: without it a gate that refused every
/// install would satisfy the refusal.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-070-AC-6")]
#[test]
fn tc_452_660_a_second_module_claiming_an_installed_package_is_refused_naming_both() {
    let (dir, home) = scratch();
    let alpha = module_copy(dir.path(), "alpha-module", "");
    let beta = module_copy(dir.path(), "beta-module", "");

    install(&home, &alpha).ok();
    let refusal = install(&home, &beta).refused();
    assert!(refusal.contains("semantic.duplicate-package"), "{refusal}");
    assert!(refusal.contains("alpha-module"), "{refusal}");
    assert!(refusal.contains("beta-module"), "{refusal}");
    assert_eq!(installed(&home), vec!["alpha-module".to_owned()]);
}

/// A re-install refused by the contract leaves the version that was there.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-070-AC-3")]
#[test]
fn tc_452_661_a_rejected_reinstall_keeps_the_installed_version() {
    let (dir, home) = scratch();
    let good = module_copy(dir.path(), "stable", "");
    install(&home, &good).ok();

    let bad_parent = dir.path().join("bad");
    fs::create_dir_all(&bad_parent).unwrap();
    let bad = module_copy(&bad_parent, "stable", "  foo: 1\n");
    let refusal = install(&home, &bad).refused();
    assert!(refusal.contains("semantic.unknown-key"), "{refusal}");

    assert_eq!(installed(&home), vec!["stable".to_owned()]);
    let restored = fs::read_to_string(
        home.join("filament")
            .join("modules")
            .join("stable")
            .join("manifest.yaml"),
    )
    .unwrap();
    assert!(
        !restored.contains("foo:"),
        "the rejected manifest is what is on disk: {restored}"
    );
}

/// Installing a semantic module writes the derived package manifest beside it.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-075-AC-1")]
#[test]
fn tc_452_662_installing_writes_the_derived_manifest() {
    let (dir, home) = scratch();
    let root = module_copy(dir.path(), "derive", "");
    install(&home, &root).ok();

    let module_dir = home.join("filament").join("modules").join("derive");
    let derived: Value = serde_json::from_str(
        &fs::read_to_string(module_dir.join("semantic").join("package-manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        derived["package"],
        json!({ "identity": "agent-ix/spec-objects-fixture", "version": "0.1.0" })
    );
    assert_eq!(
        derived["exports"][0]["typeIdentity"],
        "ix://agent-ix/spec-objects-fixture/type/entity"
    );
}

/// `legacy_forms: error` without a usable sweep report refuses the install and
/// leaves nothing behind.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-074-AC-3", "NFR-017-M-5")]
#[test]
fn tc_452_663_legacy_forms_error_without_a_sweep_report_refuses_the_install() {
    let (dir, home) = scratch();
    let root = module_copy(dir.path(), "unguarded", "  legacy_forms: error\n");
    let refusal = install(&home, &root).refused();
    assert!(
        refusal.contains("semantic.sweep-report-required"),
        "{refusal}"
    );
    assert_eq!(installed(&home), Vec::<String>::new());
    assert!(
        !home
            .join("filament")
            .join("modules")
            .join("unguarded")
            .exists(),
        "a refused first install leaves nothing behind"
    );
}
