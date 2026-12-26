// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The four normative JSON Schema assets for FR-063, FR-064, FR-065 and FR-294.
//!
//! The FR-063 record, FR-065 receipt and FR-294 import mapping schemas are
//! generated from `typespec/main.tsp`. From the repository root, install the pinned build
//! inputs with `make build-inputs`, then run `make change-assurance-schemas`
//! to regenerate those three assets. CI checks them byte-for-byte with
//! `make change-assurance-schemas-check`.
//!
//! They are **data**, not logic — `quoin change-assurance schema` prints one
//! byte-for-byte so a consumer validates against the same file the writer
//! code was written against, and a re-serialization would defeat that. So they
//! are compiled in with `include_str!` rather than read off disk: a schema read
//! at run time is a schema that can differ from the one these tests measured.
//!
//! # The assets are asserted, not merely carried
//!
//! `tests/tc_503_schema_assets.rs` does not stop at "the file parses". Each
//! asset is compiled and a document this crate actually wrote is validated
//! against it, so a shape change in [`crate::model`] that nobody mirrored here
//! fails a test rather than shipping a schema that describes the previous
//! release. The tests live outside `src/` because they need a JSON reader and
//! a validator, and `tests/tc_455_boundary.rs` censuses this crate's own
//! sources for exactly that kind of dependency.

/// `change-assurance-record-v2`, the FR-063 record.
pub const CHANGE_ASSURANCE_RECORD_V2: &str =
    include_str!("../schemas/change-assurance-record-v2.schema.json");

/// `proof-attestation-v2`, the FR-064 producer attestation.
pub const PROOF_ATTESTATION_V2: &str = include_str!("../schemas/proof-attestation-v2.schema.json");

/// `verification-receipt-v2`, the FR-065 receipt.
pub const VERIFICATION_RECEIPT_V2: &str =
    include_str!("../schemas/verification-receipt-v2.schema.json");

/// `external-baseline-mapping-v1`, the FR-294 mapping of an export.
pub const EXTERNAL_BASELINE_MAPPING_V1: &str =
    include_str!("../schemas/external-baseline-mapping-v1.schema.json");

/// Every asset, by the file name a consumer asks for.
///
/// The names carry `.schema.json` because that is what the npm package ships
/// and what `quoin change-assurance schema --name` has always accepted; a
/// shorter spelling here would make this list a second vocabulary to keep in
/// step with the published one.
pub const ASSET_NAMES: [&str; 4] = [
    "change-assurance-record-v2.schema.json",
    "proof-attestation-v2.schema.json",
    "verification-receipt-v2.schema.json",
    "external-baseline-mapping-v1.schema.json",
];

/// One asset's exact bytes, or `None` for a name that is not an asset.
///
/// `None` rather than a default: an unknown name is a caller mistake the
/// surface reports, and answering it with some other schema would validate a
/// document against a contract nobody asked for.
#[must_use]
pub fn asset(name: &str) -> Option<&'static str> {
    match name {
        "change-assurance-record-v2.schema.json" => Some(CHANGE_ASSURANCE_RECORD_V2),
        "proof-attestation-v2.schema.json" => Some(PROOF_ATTESTATION_V2),
        "verification-receipt-v2.schema.json" => Some(VERIFICATION_RECEIPT_V2),
        "external-baseline-mapping-v1.schema.json" => Some(EXTERNAL_BASELINE_MAPPING_V1),
        _ => None,
    }
}
