// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Authored inputs carried by the producing binary's run records (FR-030, FR-236).

use ix_trace_rs::implements;
use quoin_completeness::DocumentSource;
use serde::{Deserialize, Serialize};

/// One build-time embedded validation or anomaly record.
pub(crate) struct EmbeddedFile {
    /// Path beneath the record directory.
    pub(crate) path: &'static str,
    /// The record's original bytes.
    pub(crate) bytes: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/embedded_evidence.rs"));

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidationInputs {
    pub(crate) provided: bool,
    pub(crate) documents: Vec<DocumentSource>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct AnomalySet {
    pub(crate) provided: bool,
    pub(crate) producer_version: String,
    pub(crate) documents: Vec<DocumentSource>,
}

fn document_sources(files: &[EmbeddedFile]) -> Vec<DocumentSource> {
    files
        .iter()
        .map(|file| DocumentSource {
            path: file.path.to_owned(),
            raw: String::from_utf8_lossy(file.bytes).into_owned(),
        })
        .collect()
}

/// The validation documents embedded in this binary.
pub(crate) fn validation_inputs() -> ValidationInputs {
    ValidationInputs {
        provided: EMBEDDED_VALIDATION_INPUTS.is_some(),
        documents: EMBEDDED_VALIDATION_INPUTS.map_or_else(Vec::new, document_sources),
    }
}

/// The anomaly documents and exact version of the binary that embeds them.
#[implements("FR-030-AC-43", "FR-236-AC-8")]
pub(crate) fn anomaly_set(
    producer_version: &str,
    anomaly_documents: Option<&[EmbeddedFile]>,
) -> AnomalySet {
    AnomalySet {
        provided: anomaly_documents.is_some(),
        producer_version: producer_version.to_owned(),
        documents: anomaly_documents.map_or_else(Vec::new, document_sources),
    }
}
