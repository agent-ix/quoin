// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Quoin's evidence store and its producer adapters (quoin#456, FR-100).
//!
//! # What this crate owns
//!
//! The record vocabulary in [`types`], and the producer adapters in
//! [`adapters`] that transcribe a tool's own output into it. The store's
//! read/write surface follows in the same crate — one crate with module trees,
//! not a second crate for the adapters, because the adapters exist to produce
//! exactly the records the store holds and splitting them would put a version
//! boundary through one contract.
//!
//! # What this crate does NOT own
//!
//! Canonical JSON, JCS canonicalization and
//! atomic replacement all live in `quoin-store`, and FR-100-CON-4 forbids a
//! second implementation anywhere — including here. Every byte this crate
//! writes goes out through `quoin_store`.
//!
//! `quoin-evidence-types` holds the assurance renderer's narrow *reader* view
//! of `TrustAssessment` and `IndependenceAssessment`. This crate owns the full
//! shapes those are a projection of; the two are deliberately not merged,
//! because a field nothing renders cannot be covered by a byte comparison and
//! declaring it there would add unobservable surface. It also declares the run
//! entry that a producer writes (FR-300), which this crate re-exports.
//!
//! # The adapter contract
//!
//! Pure. `parse(&str) -> Result<_, EvidenceError>` reads no file, spawns no
//! process, reaches no network — an adapter that could run the tool would make
//! `quoin evidence record` a test runner, and a transcript nobody can trust
//! (ADR-0011 invariant 1).

#![forbid(unsafe_code)]

pub mod adapters;
pub mod assurance_records;
pub mod composed_proof;
pub mod customer_artifact;
pub mod error;
pub mod evidence_age;
pub mod export;
pub mod external;
pub mod footprints;
pub mod go_modules;
pub mod ids;
pub mod independence;
pub mod join;
pub mod lean_proofs;
mod marks;
pub mod mcdc;
pub mod mock_inspection;
pub mod monitoring;
pub mod observation;
pub mod origin;
pub mod paths;
pub mod purl;
pub mod qualify;
pub mod record;
mod report_modules;
mod results;
pub mod scan_exceptions;
pub mod scenario;
mod skip;
pub mod source;
pub mod stale;
pub mod store;
mod timestamp;
pub mod trust;
pub mod types;
pub mod work_tree;

pub use error::{EvidenceError, EvidenceErrorCode};
pub use ids::{ObligationId, ProfileId, SuiteId, SymbolId, TrustDecisionId};
pub use results::is_unclear_path;
pub use source::{DiskEvidence, EvidenceSource, MemoryEvidence, StoreLock};
pub use timestamp::{
    CLOCK_SKEW_MINUTES, TimestampKey, is_ahead_of, is_ahead_of_clock, parse_timestamp,
};
pub use types::{Finding, MUTATION_SCORE_METRIC, Outcome, RunEntry, STORE_SCHEMA_VERSION};
