// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! Deserialize-only readers for quire's wire formats (quoin#384).
//!
//! # This crate defines nothing
//!
//! **quire owns every format in this crate.** These types are projections of
//! what `quire coverage --json` emits, restricted to the fields quoin actually
//! reads. They are not a definition, they do not compete with quire's own
//! types, and quoin is not entitled to change the shape by changing this file.
//!
//! The alternative was a dependency on quire-rs's crate. Rejected: it buys a
//! version coupling across the whole burn-down for two fields, and the
//! burn-down is the thing that has to stay able to move.
//!
//! # What that obliges of anyone editing this crate
//!
//! Adding a field here is adding a field to a **reader**. Check quire's
//! emitter first, and match its spelling exactly — a reader that invents a
//! name reads nothing and reports empty, which is the silent-drift failure
//! this whole program exists to catch.
//!
//! The coupling is recorded from quire's side too, so it is visible to the
//! owner rather than only to us.
//!
//! # How drift is made loud
//!
//! Two mechanisms, because either alone is insufficient:
//!
//! 1. **Fields quoin reads are required, never `Option`.** A rename or removal
//!    upstream fails deserialization at the boundary instead of reading as an
//!    empty string and rendering a blank row.
//! 2. **The fixture is captured from the pinned quire binary**, never written
//!    by hand — a hand-written fixture asserts against bytes the test itself
//!    invented, which the retire-after-parity rule names as a self-fixture tautology. See
//!    `tests/coverage_reader.rs`.
//!
//! There is deliberately **no** `deny_unknown_fields`: [`Obligation`] reads
//! two of the nine fields quire emits, so unknown fields are the normal case
//! and not an error.
//!
//! # Readers that are also the wire shape (quoin#502)
//!
//! [`Obligation`] and [`CoverageDiagnostic`] are `Serialize` as well as
//! `Deserialize`, and that is a widening of this crate's job worth stating.
//! Since the `src/quire/` cutover, quire is no longer a subprocess quoin's
//! TypeScript reads: `quoin-core` links the engine and re-emits what it read,
//! so these types are the shape a `quire.coverage` payload is WRITTEN in as
//! well as the shape `auditor.audit` reads it back in. One declaration serves
//! both directions, deliberately — a second struct for the outbound side would
//! be the hand-written duplicate the schema-source rule forbids, and nothing would
//! compare the two.
//!
//! It does NOT make this crate a definition. `skip_serializing_if` mirrors
//! quire's own emitter field for field, so a payload written here is the shape
//! quire would have written, minus the fields quoin never read.

pub mod clauses;

pub use clauses::{
    ClauseBinding, ClauseBindingOutcome, ClauseBindingReason, ClauseBindingReport,
    ClauseBindingSchemaVersion, ClauseForce, ClausePolicy, ClauseSetKey, EngineProvenance,
    OutputPolicy, SetPolicy,
};

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// One obligation, as quoin reads it off `quire coverage --json`.
///
/// # Two fields of the record
///
/// The assurance view reads `id` (to derive the owning requirement, and as the
/// solution node's id) and `statement` (as the node's statement). It reads none
/// of the other fields quire emits — not even `document`, which a reader might
/// reasonably expect a view to cite, and does not.
///
/// The required fields here are required for the reason in the module header:
/// they are read unconditionally, so their absence must be an error rather than
/// a silent empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Obligation {
    /// The obligation id, e.g. `FR-001-AC-1` or `NFR-010-M-2`.
    pub id: String,
    /// Exact native target when the obligation came from the FR-078 selected
    /// inventory. Ordinary coverage and auditor inputs leave it absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TargetLocus>,
    /// Scope-relative path of the document that states the obligation, as the
    /// engine reports it. Absent on an obligation built outside the coverage
    /// projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// The criterion's statement, in the spec's own words.
    pub statement: String,
    /// Test-case ids the criterion's method cell names, when it names any.
    ///
    /// The indirection an agent-eval report and every other Test-Matrix-keyed
    /// tool arrives on: the tool reports `TC-EV-057`, the row says that test
    /// case verifies this criterion, and quire-rs FR-053-AC-11 carries the join
    /// here rather than making quoin re-parse the table (agent-ix/quoin#144).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_ids: Option<Vec<String>>,
    /// The authored `Verification` cell, verbatim.
    ///
    /// # Why the three below are `Option` when the header says fields quoin reads are required
    ///
    /// The rule in the module header is about **drift**: a field quoin reads
    /// unconditionally must fail loudly if quire renames it, rather than read
    /// as an empty string. These three are not read unconditionally — quire
    /// emits them as `method?: string | null`, `parameters?` and
    /// `criticality?: string | null`, and every reader here branches on the
    /// absence first. `unknownMethodFinding` returns `null` without a method;
    /// `multiplicityFinding` and `mutationFinding` return `null` without a
    /// criticality. An absence is an answer, so it must be representable.
    ///
    /// `null` and the missing key both read as [`None`], which is what the
    /// retained `!obligation.method` guard does with either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The obligation's declared criticality, verbatim (`P0`, `high`, …).
    ///
    /// Carried, never interpreted. CR-008 deleted a hardcoded `["P0"]`
    /// precisely so the engine does not decide which values count as high.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criticality: Option<String>,
    /// The obligation's structured parameters, as quire emits them —
    /// `{"target": "< 4 min", "threshold": "< 5 min"}` on an NFR row.
    ///
    /// A `BTreeMap` and not a `Value`: the advisor asks whether the keys
    /// `target` or `threshold` are present, which an opaque value would put a
    /// cast in front of at the one read site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<std::collections::BTreeMap<String, String>>,
}

/// The requirement an obligation belongs to.
///
/// `FR-001-AC-3` → `FR-001`; `NFR-010-M-2` → `NFR-010`. Derived from the id
/// rather than from an edge because obligations are minted from a document's
/// own tables — the ownership is not in question, and an edge for it would be
/// a second thing to keep in agreement.
///
/// # The suffix is deliberately unconstrained
///
/// The retained implementation is `/^([A-Za-z]+-\d+)/` and matches a *prefix*:
/// everything after the requirement id is ignored, whatever it spells. That is
/// load-bearing. An earlier check in this repository enumerated the suffixes it
/// expected — `AC|CON|VC|EX|SC` — and silently skipped every `-M-` obligation,
/// which is the whole `nfr-metric` source. A suffix list is a standing bet that
/// nobody mints a new kind, and the engine took no such bet.
///
/// # Non-matching input is returned unchanged
///
/// Not an error, and not empty. An id the pattern does not recognise is still
/// an id the caller holds, and returning it unchanged keeps the view total —
/// a projection that drops rows it cannot classify reads as a clean case over
/// a narrower population, which is the failure the retained module's header
/// names.
#[must_use]
pub fn requirement_of(obligation_id: &str) -> &str {
    let mut letters = 0usize;
    let mut digits = 0usize;
    let mut seen_dash = false;
    let mut end = 0usize;

    // A byte scan rather than an index walk: the workspace forbids
    // `indexing_slicing`, and an id off an untrusted stream is exactly the
    // input that lint exists for. Every branch below reads a byte the iterator
    // handed over, so there is no position to get wrong.
    for (offset, byte) in obligation_id.bytes().enumerate() {
        if seen_dash {
            // `\d+`
            if byte.is_ascii_digit() {
                digits += 1;
                end = offset + 1;
                continue;
            }
            // The match is a PREFIX: a suffix of any spelling ends the scan
            // rather than failing it.
            break;
        }
        // `[A-Za-z]+`
        if byte.is_ascii_alphabetic() {
            letters += 1;
            continue;
        }
        if byte == b'-' && letters > 0 {
            seen_dash = true;
            continue;
        }
        return obligation_id;
    }

    if letters == 0 || !seen_dash || digits == 0 {
        return obligation_id;
    }
    // `get` rather than a slice expression: `end` is an ASCII boundary by
    // construction, and saying so with a fallible call means a future edit
    // that breaks the invariant degrades to "unchanged" instead of panicking
    // inside a view whose whole contract is that it is total.
    obligation_id.get(..end).unwrap_or(obligation_id)
}

/// One coverage diagnostic, restricted to the two fields the advisor joins on.
///
/// # Two fields of seven
///
/// quire emits `declaration`, `reason`, `message`, `path`, `line`, `value` and
/// a subject field. The advisor reads `reason` — to select
/// `uncatalogued-verification-method` — and `value`, which quire-rs CR-091
/// guarantees is byte-equal to the [`Obligation::method`] it is about. It
/// renders none of the rest, so none of the rest is declared.
///
/// [`CoverageDiagnostic::value`] is the one `Option` that carries meaning by
/// being absent: an engine predating CR-091 emits the reason with no value,
/// and the advisor must degrade to two-state behaviour rather than misread
/// silence as "every authored method is catalogued".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoverageDiagnostic {
    /// The open machine vocabulary quire classifies the diagnostic under
    /// (quire-rs FR-055 leaves it open, so this is a `String`).
    pub reason: String,
    /// The catalog or vocabulary value the diagnostic is about, verbatim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// One `coverage_matrix` entry, as quoin reads it off `quire coverage --json`
/// (quire-rs FR-050-AC-47..51).
///
/// quire groups the matrix by the obligations' **stating document**; quoin's
/// evidence-backed matrix regroups by requirement id, so `document` is read
/// only to be carried, never to group.
///
/// On the wire `coverage_matrix` is a bare array of these, omitted entirely
/// when the module declares no `obligations:` source — there is no wrapping
/// object and no present-but-empty form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoverageMatrixRequirement {
    /// The obligation group's stating document, scope-relative.
    pub document: String,
    /// The values the document states for the module's declared
    /// `carried_fields`, each exactly as written, under its declared name
    /// (quire-rs FR-090). Absent when the document states none; read, never
    /// defaulted or inferred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<serde_json::Map<String, serde_json::Value>>,
    /// The document's criteria, in the engine's derivation order.
    pub criteria: Vec<CoverageMatrixCriterion>,
}

/// One `coverage_matrix` criterion: the static axis of a matrix row.
///
/// `statement` is emitted by quire and not declared here: nothing in quoin
/// renders it from this record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CoverageMatrixCriterion {
    /// The obligation id, the join key into the evidence store and the audit.
    pub id: String,
    /// The declared verification method, omitted when the row states none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Every binding test symbol, empty (never absent) when there is none.
    pub binders: Vec<CoverageMatrixBinder>,
    /// The tests that carry the id of a test case this criterion's row names, in
    /// the shape of `binders`; absent when the producer did not look (FR-030-AC-50).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_case_binders: Option<Vec<CoverageMatrixBinder>>,
    /// The exact native selected identity when this coverage came from an
    /// evidence-mode `CoverageReport` (FR-153/FR-115).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<TargetLocus>,
    /// Diagnostic-only source claims that name this criterion without
    /// providing matrix backing (quire-rs FR-050-AC-68). Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unbacked_claims: Vec<CoverageMatrixUnbackedClaim>,
    /// The computed static status (`tagged`, `untagged`,
    /// `tagged-by-ignored-test`, `method-without-symbol`, `inspection-record`,
    /// `qualified-record`, `retired`, `gated`: backed only by tests that run
    /// under some condition).
    ///
    /// A `String` rather than an enum for the same reason as
    /// [`CoverageDiagnostic::reason`]: quire owns the vocabulary, and a value
    /// it adds must be carried verbatim rather than refused.
    pub status: String,
}

/// Exact authored identity of one Quire coverage row.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct FormalizationIdentity {
    /// Quire source declaration name.
    pub source: String,
    /// Scope-relative document path.
    pub document: String,
    /// Quire criterion id.
    pub id: String,
}

/// FR-078 target identity carried through the quire bridge without reduction.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct TargetLocus {
    /// Native source declaration name.
    pub source: String,
    /// Native selected document path.
    pub document: String,
    /// Native authored or rendered id.
    pub id: String,
    /// Native origin label.
    pub origin: String,
    /// Rendered-row ordinal when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// Original document line when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

/// One Quire source occurrence naming a criterion without backing it
/// (FR-050-AC-68).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CoverageMatrixUnbackedClaim {
    /// The engine-owned reason, preserved verbatim.
    pub reason: String,
    /// The criterion id exactly as the source occurrence states it.
    pub id: String,
    /// Repo-relative, `/`-separated source path.
    pub path: String,
    /// 1-based line of the occurrence.
    pub line: u64,
    /// Qualified source symbol, or file path for a module-header occurrence.
    pub symbol: String,
}

/// One binding test symbol of a [`CoverageMatrixCriterion`], field for field
/// as quire emits it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CoverageMatrixBinder {
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// 1-based declaration line.
    pub line: u64,
    /// 1-based UTF-8 byte declaration column.
    pub column: u64,
    /// The symbol's qualified name.
    pub qualified_name: String,
    /// The engine's symbol-kind label.
    pub kind: String,
    /// Whether the binder is an ignored test; serialized only when `true`,
    /// as quire does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignored: bool,
    /// Whether the binder is a test that runs only under some condition; it
    /// backs its criterion. Serialized only when `true`, as quire does.
    #[serde(default, skip_serializing_if = "is_false")]
    pub gated: bool,
}

/// A mark on production code that names a requirement or criterion, field for
/// field as quire emits it. It says what the code is about and is no evidence.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ImplementsRecord {
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// The marked symbol's qualified name.
    pub symbol: String,
    /// The requirement or criterion that the mark names.
    pub trace_id: String,
    /// The name of the declared form that the mark has.
    pub form: String,
}

/// A source file that the symbol walk could not read or parse.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UnreadableSource {
    /// Repo-relative, `/`-separated.
    pub path: String,
    /// The criteria whose tag the file may hold, because its bytes hold the id of
    /// the criterion or of a test case in its row. Absent when the bytes are not
    /// plain text or could not be had: the file may hold any tag then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criteria: Option<BTreeSet<String>>,
    /// The names of the tests found elsewhere that the bytes contain, so the file may
    /// hold another test of each.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub names: BTreeSet<String>,
}

/// The one default module that reads criteria. It reads those of the documents of the
/// types `FR`, `NFR` and `interface` (FR-283).
pub const CRITERIA_MODULE: &str = "spec-artifacts-process";

/// A criterion that a document states and no loaded module recognizes (FR-283).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct UnrecognizedCriterion {
    /// The id of the criterion. For a row without an id, its section and its number.
    pub id: String,
    /// Repo-relative, `/`-separated.
    pub document: String,
}

/// What a coverage run recognized of its scope (FR-283).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Recognition {
    /// The names of the loaded modules.
    pub modules: Vec<String>,
    /// Whether the engine found them by itself. Otherwise the caller or the scope
    /// named them.
    pub is_ambient: bool,
    /// The criteria that none of them recognizes, in the documents of the types that
    /// [`CRITERIA_MODULE`] reads. The order is that of the documents.
    pub unrecognized: Vec<UnrecognizedCriterion>,
    /// The same for the documents of all other types, whose criteria no default module
    /// reads.
    pub own_types: Vec<UnrecognizedCriterion>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if hands the predicate a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}
