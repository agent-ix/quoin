// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The schemas of FR-061 and FR-063, compiled from the crate of the module that
//! owns them.

use std::path::Path;

use agent_ix_monitoring_contracts::{
    EVENT_SCHEMA_ID, EXTERNAL_SCHEMA_IDS, READING_EVENT_SCHEMA_ID, RESULT_SCHEMA_ID,
    RESULT_V1_SCHEMA_ID, SCHEMAS, SINK_EVENT_SCHEMA_ID,
};
use quoin_jsonschema::SchemaValidator;
use serde_json::{Value, json};

use super::subject::EventSchema;
use crate::error::EvidenceError;

/// The name of the first version of the session result.
const RESULT_V1: &str = "monitoring-session-result/v1";

/// The compiled schemas of the three numbered events and of both versions of the session
/// result.
#[derive(Debug)]
pub struct Contracts {
    access_event: SchemaValidator,
    sink_event: SchemaValidator,
    reading_event: SchemaValidator,
    result_v1: SchemaValidator,
    result: SchemaValidator,
}

impl Contracts {
    /// Compile the five schemas.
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
            access_event: compile(EVENT_SCHEMA_ID)?,
            sink_event: compile(SINK_EVENT_SCHEMA_ID)?,
            reading_event: compile(READING_EVENT_SCHEMA_ID)?,
            result_v1: compile(RESULT_V1_SCHEMA_ID)?,
            result: compile(RESULT_SCHEMA_ID)?,
        })
    }

    /// The schema of a result that names this version. One that names no known version
    /// is held against the newest.
    pub(super) fn result(&self, version: Option<&str>) -> &SchemaValidator {
        if version == Some(RESULT_V1) {
            &self.result_v1
        } else {
            &self.result
        }
    }

    pub(super) const fn event(&self, schema: EventSchema) -> &SchemaValidator {
        match schema {
            EventSchema::Access => &self.access_event,
            EventSchema::SinkWrite => &self.sink_event,
            EventSchema::Reading => &self.reading_event,
        }
    }
}

fn document(id: &str, text: &str) -> Result<Value, EvidenceError> {
    serde_json::from_str(text).map_err(|error| unusable(id, &error.to_string()))
}

fn unusable(id: &str, detail: &str) -> EvidenceError {
    EvidenceError::invalid("monitoring schema", format!("{id}: {detail}"))
}
