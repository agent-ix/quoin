// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A pointer from a record to a retained evidence file, as the record wrote
//! it.
//!
//! Distinct from [`crate::raw_evidence::RawEvidenceReference`], which quoin#468
//! ported: that one is the reference `rawEvidenceFor` *mints*, built from
//! `RawEvidencePath` and `NonEmptyText`, so holding one is proof the path is
//! well-formed. This one is the
//! field as it appears in a stored record — read by serde, unvalidated.
//! Checking a record's claim against the file it names is intake's job, and
//! [`crate::raw_evidence::verify_raw_evidence_references`] takes this type
//! directly: quoin#472 deleted quoin#468's third spelling, `RawEvidenceClaim`,
//! so a retained evidence file has exactly two representations in this crate
//! and `tests/tc_472_evidence_representations.rs` fails if a third returns.

use serde::{Deserialize, Serialize};

use crate::common::identity::{EvidencePath, MediaType};
use crate::common::wire_enum::wire_enum;

wire_enum! {
    /// The algorithm of the digest of a raw-evidence file (FR-252, FR-056).
    pub enum DigestAlgorithm {
        /// SHA-256, 64 lowercase hex digits.
        Sha256 => "sha256",
        /// SHA-512, 128 lowercase hex digits.
        Sha512 => "sha512",
    }
}

/// The digest of the exact bytes of a raw-evidence file, as the producer
/// computed it (FR-252). It is not the digest of another form of the item, such
/// as the response of the source system before an export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceDigest {
    /// Which algorithm.
    pub algorithm: DigestAlgorithm,
    /// The lowercase hex digest.
    pub value: String,
}

/// A finding for each raw-evidence entry of `record` that names the path of an
/// earlier entry. A record with a digest on each entry names each file once, so
/// that a file cannot carry two digests (FR-252-AC-7, FR-056-AC-11).
pub(crate) fn repeated_path_findings(
    record: &serde_json::Map<String, serde_json::Value>,
) -> Vec<String> {
    let Some(entries) = record
        .get("raw_evidence")
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeMap::new();
    let mut findings = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let Some(path) = entry.get("path").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if let Some(first) = seen.insert(path, index) {
            seen.insert(path, first);
            findings.push(format!(
                "/raw_evidence/{index}/path: names the same file as /raw_evidence/{first}/path"
            ));
        }
    }
    findings
}

/// A retained file a record claims to rest on, as the record spells it.
///
/// `intervention-types.ts:12-17`. `operational-types.ts:1` imports this type
/// rather than redeclaring it, and so does this crate.
///
/// Checking that the file on disk exists with the recorded size is not this
/// type's job — it is
/// [`crate::raw_evidence::verify_raw_evidence_references`], which intake calls
/// on exactly this field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedEvidenceReference {
    /// Where the file is, relative to the store.
    pub path: EvidencePath,
    /// The file's media type as recorded.
    pub media_type: MediaType,
    /// The digest of the file's bytes, in a version-3 operational or a
    /// version-2 intervention record. Older versions hold none here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<EvidenceDigest>,
}
