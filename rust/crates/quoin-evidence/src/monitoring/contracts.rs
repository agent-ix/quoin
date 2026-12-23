// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The two FR-061 schemas, compiled from the crate of the module that owns them.

use std::path::Path;

use agent_ix_monitoring_contracts::{
    EVENT_SCHEMA_ID, EXTERNAL_SCHEMA_IDS, RESULT_SCHEMA_ID, SCHEMAS,
};
use quoin_jsonschema::SchemaValidator;
use serde_json::{Value, json};

use crate::error::EvidenceError;

/// The compiled schemas of the numbered event and of the session result.
#[derive(Debug)]
pub struct Contracts {
    pub(super) event: SchemaValidator,
    pub(super) result: SchemaValidator,
}

impl Contracts {
    /// Compile both schemas.
    ///
    /// # Errors
    ///
    /// When a schema this build carries does not compile, or one that they refer
    /// to is not the one semantic-core ships under that `$id`.
    pub fn load() -> Result<Self, EvidenceError> {
        let mut resources = Vec::with_capacity(SCHEMAS.len() + EXTERNAL_SCHEMA_IDS.len());
        for (id, text) in SCHEMAS {
            resources.push((*id, document(id, text)?));
        }
        for id in EXTERNAL_SCHEMA_IDS {
            let name = id.rsplit('/').next().unwrap_or(id);
            let text = agent_ix_semantic_schema::semantic_core_by_name(name)
                .ok_or_else(|| unusable(id, "semantic-core has no such schema"))?;
            let schema = document(id, text)?;
            if schema.get("$id").and_then(Value::as_str) != Some(*id) {
                return Err(unusable(id, "semantic-core ships another version"));
            }
            resources.push((*id, schema));
        }
        let compile = |id: &str| {
            SchemaValidator::compile_vendored(Path::new(id), &json!({ "$ref": id }), &resources)
                .map_err(|error| unusable(id, &error.to_string()))
        };
        Ok(Self {
            event: compile(EVENT_SCHEMA_ID)?,
            result: compile(RESULT_SCHEMA_ID)?,
        })
    }
}

fn document(id: &str, text: &str) -> Result<Value, EvidenceError> {
    serde_json::from_str(text).map_err(|error| unusable(id, &error.to_string()))
}

fn unusable(id: &str, detail: &str) -> EvidenceError {
    EvidenceError::invalid("monitoring schema", format!("{id}: {detail}"))
}
