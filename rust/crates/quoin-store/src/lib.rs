// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Canonical JSON and durable evidence-store writes for Quoin.
//!
//! # Layout
//!
//! * [`json`] - the strict I-JSON reader and the two canonical writers.
//! * [`attachment`] - the SHA-256 content address of a retained binary attachment.
//! * [`bounded_read`] - the bounded, no-follow read of one regular file.
//! * [`reader_digest`] - the digest of a file, computed as it is read.
//! * [`store`] - store paths, [`store::STORE_SCHEMA_VERSION`], and durable
//!   atomic writes.
//! * [`error`] - one error enum, one stable code per refusal.
//! * [`trusted_git`] - git reads and work-tree comparison behind an evidence
//!   trust decision.
//!
//! # Records are addressed by identity, not content
//!
//! A change-assurance record is stored at
//! `change-assurance/records/<record_id>/<revision>.json` and an attestation at
//! `change-assurance/attestations/<attestation_id>/`. Both identities are
//! assigned by the caller; nothing in a path is derived from the bytes it
//! holds, so records carry no digest and git history is the tamper evidence. The
//! one stored digest here is [`attachment`]'s address for opaque binary attachments,
//! which binds a file to its bytes; its hash is also what the change-assurance
//! reader applies to a stored record's bytes to bind an approval to them (FR-063).
//! That value is computed on read and never stored.
//! [`reader_digest`] is the same: the operational report compares a raw-evidence
//! file with the digest that its record states (FR-060).
//!
//! # The frozen compatibility surface
//!
//! These are facts about evidence that already exists. They are not open for
//! improvement, and each is asserted by a test:
//!
//! 1. **`STORE_SCHEMA_VERSION == 1`.**
//! 2. **Two canonical serializations, not one.** RFC 8785 JCS for the
//!    change-assurance family's on-disk form; `canonicalJson` (two-space
//!    indent, `": "` separator, trailing newline) for every other store file.
//! 3. **JCS member order is UTF-16 code unit order**, not Unicode scalar order.
//! 4. **The pretty form's member order is ECMAScript own-property order**:
//!    array-index names first in ascending numeric order, then the rest in
//!    UTF-16 sorted order. This is not the same as (3) and never will be.
//! 5. **Numbers are ECMAScript `Number::toString`**, including `1e+21` with its
//!    `+`, `100000000000000000000` for `1e20`, and `0` for negative zero.
//! 6. **Every JSON number is an IEEE-754 double**, integers included. Integer
//!    precision beyond 2^53 is already lost in retained evidence.
//! 7. **No Unicode normalization**, ever, on member names or string values.

pub mod attachment;
pub mod bounded_read;
pub mod error;
pub mod instant;
pub mod json;
pub mod reader_digest;
pub mod store;
pub mod trusted_git;

pub use bounded_read::read_regular_file_bounded;
pub use error::{StoreError, StoreErrorCode};
pub use json::canonical::{canonical_bytes, canonicalize_jcs};
pub use json::external::{drop_zero_sign, parse_external};
pub use json::parse::{parse_strict_json, parse_strict_json_str};
pub use json::pretty::{canonical_json, canonical_json_bytes};
pub use json::value::{JsonNumber, JsonObject, JsonValue};
pub use store::STORE_SCHEMA_VERSION;
