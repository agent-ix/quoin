// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quoin assurance --gsn` output against the shipped schema (FR-234). It
//! links the schema validator, so unlike the export's other command tests it
//! is not part of the self-test runner.

#![allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::path::Path;
use std::process::Command;

#[trace("FR-234-AC-1", "FR-100-AC-13")]
#[test]
fn explicit_gsn_export_matches_the_shipped_schema() {
    let root = tempfile::tempdir().expect("a temporary directory");
    std::fs::create_dir(root.path().join("spec")).expect("spec directory");
    std::fs::write(
        root.path().join("spec/argument.md"),
        include_str!("../../../../../tests/fixtures/assurance-argument-cli/argument-no-refs.md"),
    )
    .expect("argument document");
    let decisions = root.path().join("decisions.json");
    std::fs::write(
        &decisions,
        include_str!("../../../../../tests/fixtures/assurance-argument-cli/decisions.json"),
    )
    .expect("decisions");

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["assurance", "--repo"])
        .arg(root.path())
        .args(["--argument", "AA-10180", "--decisions"])
        .arg(&decisions)
        .args(["--as-of", "2026-08-15T00:00:00.000Z", "--gsn"])
        .output()
        .expect("the native quoin binary runs");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let model: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("GSN output is JSON");
    let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../quoin-assurance/schemas/gsn-case-v1.schema.json");
    let schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&schema_path).expect("read shipped GSN schema"))
            .expect("shipped GSN schema is JSON");
    let validator = quoin_jsonschema::SchemaValidator::compile_vendored(&schema_path, &schema, &[])
        .expect("shipped GSN schema compiles");
    assert!(validator.is_valid(&model), "{:?}", validator.errors(&model));
}
