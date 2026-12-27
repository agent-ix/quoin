// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Embedded semantic contract (FR-073).

use std::fs;
use std::path::Path;

use agent_ix_semantic_schema::{
    COMMON, MODULE_MANIFEST, PACKAGE_MANIFEST, SEMANTIC_CORE_SCHEMAS, SEMANTIC_CORE_SCHEMAS_0_4_1,
    SEMANTIC_CORE_SCHEMAS_0_4_4, SEMANTIC_CORE_SCHEMAS_0_4_5, SEMANTIC_CORE_SCHEMAS_0_4_6,
};
use ix_trace_rs::implements;

use crate::contract::{
    common_schema_path, module_manifest_schema_path, package_manifest_schema_path,
    semantic_core_dir, sweep_report_schema_path,
};
use crate::error::SemanticError;

const SWEEP_REPORT: &[u8] = include_bytes!("../../../../src/semantic/sweep-report.schema.json");

/// Materialize the exact semantic-contract bytes compiled into this binary.
///
/// A stable cache root makes the work idempotent across native invocations.
///
/// # Errors
///
/// Returns [`SemanticError::EmbeddedContractWrite`] when the selected cache
/// root cannot be created or updated.
#[implements("FR-073-AC-6")]
pub fn materialize_embedded_contract(root: &Path) -> Result<(), SemanticError> {
    for (path, schema) in [
        (common_schema_path(root), COMMON),
        (package_manifest_schema_path(root), PACKAGE_MANIFEST),
        (module_manifest_schema_path(root), MODULE_MANIFEST),
    ] {
        materialize_file(&path, schema.as_bytes())?;
    }
    let core = semantic_core_dir(root);
    for (name, schema) in SEMANTIC_CORE_SCHEMAS {
        materialize_file(&core.join(name), schema.as_bytes())?;
    }
    for (version, schemas) in [
        ("0.4.1", SEMANTIC_CORE_SCHEMAS_0_4_1),
        ("0.4.4", SEMANTIC_CORE_SCHEMAS_0_4_4),
        ("0.4.5", SEMANTIC_CORE_SCHEMAS_0_4_5),
        ("0.4.6", SEMANTIC_CORE_SCHEMAS_0_4_6),
    ] {
        let version_dir = core.join(version);
        for (name, schema) in schemas {
            materialize_file(&version_dir.join(name), schema.as_bytes())?;
        }
    }
    materialize_file(&sweep_report_schema_path(root), SWEEP_REPORT)
}

fn materialize_file(target: &Path, bytes: &[u8]) -> Result<(), SemanticError> {
    if fs::read(target).is_ok_and(|existing| existing == bytes) {
        return Ok(());
    }
    let parent = target
        .parent()
        .ok_or_else(|| SemanticError::EmbeddedContractWrite {
            path: target.to_path_buf(),
            source: std::io::Error::other("embedded contract path has no parent"),
        })?;
    fs::create_dir_all(parent).map_err(|source| SemanticError::EmbeddedContractWrite {
        path: parent.to_path_buf(),
        source,
    })?;
    let staging = target.with_extension(format!("partial.{}", std::process::id()));
    fs::write(&staging, bytes).map_err(|source| SemanticError::EmbeddedContractWrite {
        path: staging.clone(),
        source,
    })?;
    fs::rename(&staging, target).map_err(|source| SemanticError::EmbeddedContractWrite {
        path: target.to_path_buf(),
        source,
    })
}
