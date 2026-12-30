// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `evidence` domain's wire shapes, and the ceilings they are read under.
//!
//! Request and payload types only: what a caller may say, and what it gets
//! back. No decision is taken here. The operations that take them live in
//! [`super`], and the exit-taxonomy mapping in [`super::taxonomy`].
//!
//! Two rules shape this file.
//!
//! **The store's own record vocabulary is re-used, never restated.** Every
//! payload that carries a run, a scan, a binding, an inspection, a trust
//! assessment or an independence assessment carries `quoin_evidence`'s type
//! directly. A second declaration of those shapes here would be a second answer
//! to what a `RunRecord` is, and the first thing to drift from the bytes on
//! disk — the store is `camelCase` because that is what is already written
//! there (NFR-025), and this file does not get to have an opinion about it.
//!
//! **The wrapper fields are `snake_case`**, as every other domain's request is.
//! The two conventions sit side by side on purpose: the wrapper is this
//! boundary's vocabulary, the records inside it are the store's.
//!
//! The size ceilings sit with the shapes rather than with the operations
//! because each is a property of a request and not of the work: they bound what
//! may be read off stdin at all, and [`super`] applies each one **before the
//! evidence host is consulted**. stdin is untrusted (rust-style §11).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use quoin_evidence::monitoring::StoredSessions;
use quoin_evidence::types::{
    Binding, EvidenceLineage, FileCoverage, Finding, FindingRecord, IndependenceAssessment,
    IndependencePolicy, InspectedTests, MockInjection, RunEntry, RunRecord, RunSource,
    StatedTotals, SuiteUninspected, TrustAssessment, TrustTrigger,
};
use quoin_evidence::{ObligationId, SuiteId};

/// The largest `evidence.store_facts` request, in bytes.
///
/// The request is empty. The ceiling exists so the operation has one at all:
/// a request with no ceiling is a request whose size nothing states.
pub const MAX_STORE_FACTS_BYTES: usize = 4 * 1024;

/// The largest `evidence.gc` request, in bytes.
///
/// A repository path and a boolean.
pub const MAX_GC_BYTES: usize = 8 * 1024;

/// The largest `evidence.trust_assessments` request, in bytes.
pub const MAX_TRUST_ASSESSMENTS_BYTES: usize = 8 * 1024;

/// The largest `evidence.inspect_mocks` request, in bytes.
///
/// Suite, tool and timestamp. The SOURCE it inspects never rides on
/// the request — the host walks it.
pub const MAX_INSPECT_MOCKS_BYTES: usize = 64 * 1024;

/// The largest `evidence.parse_lineage` request, in bytes.
///
/// Five optional short strings as a JSON document the caller read off disk.
pub const MAX_PARSE_LINEAGE_BYTES: usize = 64 * 1024;

/// The largest `evidence.parse_policy` request, in bytes.
///
/// The policy document plus every derived obligation id, because
/// `require_known_policy_obligations` is asked in the same call.
pub const MAX_PARSE_POLICY_BYTES: usize = 8 * 1024 * 1024;

/// The largest `evidence.record_experiment` or `evidence.record_operational`
/// request, in bytes.
///
/// One assurance record as its producer published it.
pub const MAX_ASSURANCE_RECORD_BYTES: usize = 4 * 1024 * 1024;

/// The largest `evidence.record_customer_artifact` request, in bytes.
///
/// One document of five bounded strings (the longest is 2 KiB) plus the repo path.
pub const MAX_CUSTOMER_ARTIFACT_BYTES: usize = 16 * 1024;

/// The largest composed-proof record or inspection request, in bytes.
pub const MAX_COMPOSED_PROOF_BYTES: usize = 17 * 1024 * 1024;

/// Largest complete pair sent to a producer verifier, in bytes.
pub const MAX_COMPOSED_PROOF_PAIR_BYTES: usize = 16 * 1024 * 1024;

/// The largest `evidence.record_scenario` request, in bytes.
///
/// One scenario-evidence document: bounded manifests, owners, claims and budget
/// figures.
pub const MAX_SCENARIO_RECORD_BYTES: usize = 4 * 1024 * 1024;

/// The largest `evidence.trust_decision` request, in bytes.
pub const MAX_TRUST_DECISION_BYTES: usize = 4 * 1024 * 1024;

/// The largest `evidence.audit_inputs` request, in bytes.
///
/// The store is READ by the host, so this bounds the repository path and an
/// optional independence policy — not the records.
pub const MAX_AUDIT_INPUTS_BYTES: usize = 8 * 1024 * 1024;

/// The largest `evidence.parse_results` request, in bytes.
///
/// A producer document. A `JUnit` XML or a SARIF report from a corpus-wide scan
/// is the largest thing this boundary reads that is not a repository.
pub const MAX_PARSE_RESULTS_BYTES: usize = 32 * 1024 * 1024;

/// The largest `evidence.record` request, in bytes.
///
/// The largest producer document any adapter accepts (64 MiB, the
/// `differential-report` adapter's `MAX_REPORT_BYTES`), plus 16 MiB for every
/// obligation quire derived for the repository and the other request members.
/// The bound is on the serialized request, so a report whose JSON string
/// escaping grows it past the allowance is refused on the request, not the report.
pub const MAX_RECORD_BYTES: usize = 80 * 1024 * 1024;

/// The largest single path, identity or timestamp this domain accepts, in
/// bytes.
///
/// A repository root, a suite id, a tool identity and an ISO-8601
/// stamp are all one of these. 4 KiB is past every platform's `PATH_MAX` and
/// still refuses a stream.
pub const MAX_SCALAR_BYTES: usize = 4 * 1024;

/// A request with no arguments.
///
/// Deserialised rather than ignored so a caller that sends a field learns that
/// this operation takes none, instead of having it silently dropped.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmptyRequest {}

/// A request naming only the repository whose store is read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RepoRequest {
    /// The repository root. The store is `<repo>/spec/evidence`.
    pub repo: String,
}

/// The payload `evidence.store_facts` writes to stdout.
///
/// The constants the TypeScript command layer needs *before* it can build a
/// request at all — the adapter names an `--adapter` flag offers, the metric a
/// mutation score is recorded under, the schema version, and where the two
/// checked-in store files live. They are served rather than restated so that
/// `src/core/evidence.ts` has one pinned copy instead of a second declaration.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StoreFactsPayload {
    /// Every adapter name, run-shaped then finding-shaped, in `--help` order.
    pub adapter_names: Vec<String>,
    /// The metric name a `cargo-mutants` score is recorded under.
    pub mutation_score_metric: String,
    /// The version stamped into every record envelope.
    pub store_schema_version: u32,
    /// The store root itself, relative to the repository root.
    ///
    /// Repo-relative rather than absolute because this operation is handed no
    /// repository: it states the layout, and the caller joins it to whichever
    /// root it is asking about. The other four paths below are relative to
    /// THIS one, not to the repository.
    pub store_root_path: String,
    /// Store-relative path of the binding graph.
    pub bindings_path: String,
    /// Store-relative path of the authored suite registry.
    pub suites_path: String,
    /// Store-relative path of the authored inspection register.
    pub inspections_path: String,
    /// The family directories `evidence.gc` collects.
    pub collected_families: Vec<String>,
    /// The revalidation triggers every trust decision must declare.
    pub required_triggers: Vec<TrustTrigger>,
}

/// The request accepted by `evidence.gc`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GcRequest {
    /// The repository root.
    pub repo: String,
    /// Report what would be collected and remove nothing.
    #[serde(default)]
    pub dry_run: bool,
}

/// The payload `evidence.gc` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct GcPayload {
    /// The collected records, as **absolute** paths, sorted.
    ///
    /// Every path this domain reports is absolute, and none of the ones
    /// `quoin_evidence` returns are: a library that names no host capability
    /// cannot know the root. The join is [`super::absolute`], against the root
    /// [`crate::capabilities::EvidenceHost::store_root`] reports.
    pub deleted: Vec<String>,
    /// Records `gc` could not read and therefore kept, as absolute paths. A
    /// suite with one of these has nothing collected.
    pub skipped: Vec<String>,
}

/// The request accepted by `evidence.parse_lineage`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParseLineageRequest {
    /// The lineage document's text, as the caller read it.
    pub text: String,
}

/// The payload `evidence.parse_lineage` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParseLineagePayload {
    /// The validated lineage.
    pub lineage: EvidenceLineage,
}

/// The request accepted by `evidence.parse_policy`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParsePolicyRequest {
    /// The policy document's text, as the caller read it.
    pub text: String,
    /// Every obligation id the corpus derives today.
    ///
    /// Sent with the document rather than checked in a second call: a policy
    /// naming an obligation nothing derives reports every requirement as
    /// vacuously assessed, and the two questions have one answer.
    #[serde(default)]
    pub known_obligations: Vec<String>,
}

/// The payload `evidence.parse_policy` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParsePolicyPayload {
    /// The validated policy.
    pub policy: IndependencePolicy,
}

/// The request accepted by `evidence.parse_results`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ParseResultsRequest {
    /// The producer document's text, as the caller read it.
    pub text: String,
    /// An explicit adapter name. An unknown one is an error, never a fall back.
    #[serde(default)]
    pub adapter: Option<String>,
    /// The suite's declared tool, which selects an adapter when none is named.
    #[serde(default)]
    pub tool: Option<String>,
    /// The policy file's text, for the `licence-policy` adapter (FR-150).
    #[serde(default)]
    pub policy: Option<String>,
    /// The text of the producer artifact the result line names, for the
    /// `osv-scanner` adapter (FR-149). Any other adapter refuses it.
    #[serde(default)]
    pub artifact: Option<String>,
    /// The text of the `Cargo.lock` that the scan read, for the `cargo-audit`
    /// and `cargo-deny` adapters (FR-034-AC-36). Any other adapter refuses it.
    #[serde(default)]
    pub lockfile: Option<String>,
}

/// The payload `evidence.parse_results` writes to stdout.
///
/// Tagged, because the two adapter registries produce different record types
/// and the caller must be able to tell which it received without inferring it
/// from which fields are present.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ParseResultsPayload {
    /// A run-shaped adapter's transcript.
    Run {
        /// The transcribed results.
        entries: Vec<RunEntry>,
        /// Results the producer reported that no run outcome represents.
        #[serde(skip_serializing_if = "Option::is_none")]
        unrepresented: Option<Vec<UnrepresentedView>>,
        /// The evidence kind, when the FORMAT ITSELF determines it.
        #[serde(skip_serializing_if = "Option::is_none")]
        evidence_kind: Option<String>,
    },
    /// A coverage adapter's figures (FR-290), with paths as the report writes
    /// them.
    Coverage {
        /// The figures of each file.
        files: Vec<FileCoverage>,
        /// The totals of the report, when they differ and are kept.
        #[serde(skip_serializing_if = "Option::is_none")]
        stated_totals: Option<StatedTotals>,
    },
    /// A finding-shaped adapter's transcript.
    Finding {
        /// The transcribed findings. Empty is meaningful.
        findings: Vec<Finding>,
        /// The scanner, where the document names it.
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        /// The ruleset, where the document names it.
        #[serde(skip_serializing_if = "Option::is_none")]
        ruleset: Option<String>,
        /// How many rules the scanner reported evaluating.
        #[serde(skip_serializing_if = "Option::is_none")]
        rules_evaluated: Option<u64>,
        /// The symbols of the components the scan evaluated (FR-034-AC-27).
        #[serde(skip_serializing_if = "Option::is_none")]
        evaluated: Option<Vec<String>>,
        /// What the scan report says beside its results (FR-034-AC-30).
        #[serde(skip_serializing_if = "Option::is_none")]
        unrepresented: Option<Vec<UnrepresentedView>>,
        /// What the report leaves open about what was checked (FR-034-AC-35).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        notes: Vec<String>,
    },
}

/// One producer result the run-entry vocabulary cannot carry.
///
/// Declared here rather than re-used from `quoin_evidence::adapters` because
/// that type is not `Serialize`: it is an internal shape, and a `derive` added
/// to it there would put a wire contract on a type nothing wires.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct UnrepresentedView {
    /// The producer's own identity for the result.
    pub symbol: String,
    /// The producer's own state name, verbatim.
    pub state: String,
    /// Why no run-entry outcome carries it.
    pub reason: String,
}

/// The request accepted by `evidence.record`.
///
/// One request for both record types on purpose. The choice between a run
/// record and a finding-shaped scan record is made by the ADAPTER REGISTRY
/// before anything is parsed, and splitting it into two operations would move
/// that choice to the caller — which is exactly how a scan ends up in `runs/`
/// with the clean-versus-unrun distinction lost at the point of intake
/// (FR-034).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RecordRequest {
    /// The repository root.
    pub repo: String,
    /// The suite that ran.
    pub suite: String,
    /// Tool and version, as it identifies itself.
    pub tool: String,
    /// The declared evidence kind, when the caller names one.
    #[serde(default)]
    pub kind: Option<String>,
    /// Separation facts for every binding this record creates.
    #[serde(default)]
    pub lineage: Option<EvidenceLineage>,
    /// ISO-8601. Supplied, never read from the clock here.
    pub timestamp: String,
    /// An explicit adapter name.
    #[serde(default)]
    pub adapter: Option<String>,
    /// What the caller read `results` from, named when the results are refused.
    #[serde(default)]
    pub results_name: Option<String>,
    /// Explicit purpose for a report-backed differential-analysis run.
    #[serde(default)]
    pub run_kind: Option<String>,
    /// Claim-to-rule status mapping for a formal-rule run.
    #[serde(default)]
    pub formal_rule_selection: Option<serde_json::Value>,
    /// The producer document's text, as the caller read it.
    pub results: String,
    /// The exact FSL monitor observation log supplied to the `fsl-monitor`
    /// adapter. Any other adapter refuses this input.
    #[serde(default)]
    pub log: Option<String>,
    /// Obligation ids the recording was produced to check.
    ///
    /// A finding-shaped scan binds them directly, since a clean scan carries no
    /// finding to bind from. Of the run-shaped adapters only `sbom` takes it: an
    /// inventory carries no trace ids, so each stated id an obligation states is
    /// added to every entry as a trace id and binds through the same join. An
    /// id no obligation states is reported `unmatched`. Any other run adapter
    /// refuses it.
    #[serde(default)]
    pub discharges: Vec<String>,
    /// The suite whose tests this mutation run measured (FR-030-AC-72). Every
    /// entry must then be a mutation score without a trace id.
    #[serde(default)]
    pub measured_suite: Option<String>,
    /// The text of the person-authored policy file the `licence-policy`
    /// adapter evaluates the results against (FR-150). Any other adapter
    /// refuses it.
    #[serde(default)]
    pub policy: Option<String>,
    /// The text of the producer artifact the result line names, for the
    /// `osv-scanner` adapter (FR-149). Any other adapter refuses it.
    #[serde(default)]
    pub artifact: Option<String>,
    /// The text of the `Cargo.lock` that the scan read, for the `cargo-audit`
    /// and `cargo-deny` adapters (FR-034-AC-36). Any other adapter refuses it.
    #[serde(default)]
    pub lockfile: Option<String>,
    /// The obligations as quire derives them today.
    #[serde(default)]
    pub obligations: Vec<quoin_quire_types::Obligation>,
    /// The source binders used to resolve same-named test symbols by file path.
    #[serde(default)]
    pub coverage_matrix: Vec<quoin_quire_types::CoverageMatrixRequirement>,
    /// Every test the same coverage run found, tagged or not. Absent when the
    /// caller did not look: no origin but `tagged` is stored then.
    #[serde(default)]
    pub source_symbols: Option<Vec<quoin_quire_types::CoverageMatrixBinder>>,
    /// The tests of projects nested below `repo`, as the same coverage run found
    /// them. Their results bind nothing by trace id (FR-030-AC-81).
    #[serde(default)]
    pub nested_tests: Vec<quoin_quire_types::CoverageMatrixBinder>,
    /// The source files that coverage run could not read.
    #[serde(default)]
    pub unreadable_sources: Vec<quoin_quire_types::UnreadableSource>,
    /// Every id the specification declares, as the same coverage run found them.
    /// Without them, a trace id that no obligation states is unmatched.
    #[serde(default)]
    pub declared_ids: BTreeSet<String>,
    /// When the results were written, in nanoseconds after 1970, if the caller
    /// knows. Without it the source of the run is not known (FR-296).
    #[serde(default)]
    pub results_written: Option<u64>,
    /// Whether the results come from another checkout than `repo`.
    #[serde(default)]
    pub imported: bool,
    /// The run of the tests that produced an MC/DC export, `<SUITE>@<timestamp>`
    /// (FR-298). Required by that adapter and refused by every other.
    #[serde(default)]
    pub test_run: Option<String>,
}

/// The payload `evidence.record` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum RecordPayload {
    /// A run record was written.
    Run {
        /// Where it was written, as an **absolute** path.
        run_path: String,
        /// Where the document of a monitoring session was written, as an
        /// **absolute** path.
        #[serde(skip_serializing_if = "Option::is_none")]
        document_path: Option<String>,
        /// Obligations bound for the first time, sorted.
        bound: Vec<ObligationId>,
        /// Trace ids that the specification does not declare, sorted.
        unmatched: Vec<String>,
        /// Trace ids that the specification declares and that bind no criterion,
        /// sorted. They do not change the exit status.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        declared: Vec<String>,
        /// Qualified symbols that appeared in multiple files without an entry path.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        ambiguous: Vec<String>,
        /// The stderr line when the recording is exit 1: an unmatched trace id,
        /// or a test run whose entries carry no trace id at all.
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
        /// Results no run outcome represents.
        #[serde(skip_serializing_if = "Option::is_none")]
        unrepresented: Option<Vec<UnrepresentedView>>,
        /// What the run says about its source. A monitoring session has none.
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<RunSource>,
        /// Lines about the results file that change no entry and not the exit
        /// status.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        report_warnings: Vec<String>,
    },
    /// A coverage record was written (FR-290).
    Coverage {
        /// Where it was written, as an **absolute** path.
        coverage_path: String,
        /// How many files it holds.
        files: usize,
        /// The stated totals that differ from the files, one stderr line each.
        /// They do not change the exit status.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        report_warnings: Vec<String>,
    },
    /// A finding-shaped scan record was written.
    Scan {
        /// Where it was written, as an **absolute** path.
        scan_path: String,
        /// The transcribed findings.
        findings: Vec<Finding>,
        /// Obligations newly bound by the scan, sorted.
        bound: Vec<String>,
        /// Named `--discharges` ids no obligation states, sorted.
        unknown: Vec<String>,
        /// Whether the scan evaluated no rules, and so bound nothing.
        vacuous: bool,
        /// How many rules the scanner reported evaluating.
        #[serde(skip_serializing_if = "Option::is_none")]
        rules_evaluated: Option<u64>,
        /// Penetration-test or fuzzing campaign details and record links.
        #[serde(skip_serializing_if = "Option::is_none")]
        security_test: Option<quoin_evidence::types::SecurityTestEvidence>,
        /// What the scan report says beside its results (FR-034-AC-30).
        #[serde(skip_serializing_if = "Option::is_none")]
        unrepresented: Option<Vec<UnrepresentedView>>,
        /// What the report leaves open about what was checked (FR-034-AC-35).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        notes: Vec<String>,
        /// The files that a static analysis read (FR-310-AC-6).
        #[serde(skip_serializing_if = "Option::is_none")]
        source: Option<RunSource>,
    },
}

/// The request accepted by `evidence.trust_decision`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TrustDecisionRequest {
    /// The repository root.
    pub repo: String,
    /// The decision document, as the caller read it.
    pub decision: serde_json::Value,
}

/// The payload `evidence.trust_decision` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TrustDecisionPayload {
    /// Where the decision was written, as an **absolute** path.
    pub path: String,
    /// Its effective state, as compared against the observed context.
    pub assessment: TrustAssessment,
}

/// The payload `evidence.trust_assessments` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TrustAssessmentsPayload {
    /// One assessment per readable decision, in file-name order.
    pub assessments: Vec<TrustAssessment>,
    /// Paths of decisions that would not parse or would not validate.
    ///
    /// Named, not counted, and not fatal: one malformed decision must not hide
    /// every other reliance judgement in the store.
    pub unreadable: Vec<String>,
}

/// The request accepted by `evidence.inspect_mocks`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InspectMocksRequest {
    /// The repository root.
    pub repo: String,
    /// The suite whose test source is inspected.
    pub suite: String,
    /// The inspecting tool and its version.
    pub tool: String,
    /// ISO-8601 inspection time.
    pub timestamp: String,
    /// Inspect and report, writing no observation record.
    #[serde(default)]
    pub dry_run: bool,
}

/// The payload `evidence.inspect_mocks` writes to stdout.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct InspectMocksPayload {
    /// Where the record was written as an **absolute** path, or `null` on a
    /// dry run.
    pub path: Option<String>,
    /// One entry per substituting symbol, sorted.
    pub injections: Vec<MockInjection>,
    /// Which tests of the suite's newest run were inspected, and which were not.
    pub tests: InspectedTests,
}

/// The request accepted by `evidence.record_experiment` and
/// `evidence.record_operational`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssuranceRecordRequest {
    /// The repository root.
    pub repo: String,
    /// The record as its producer published it.
    pub document: serde_json::Value,
}

/// The payload `evidence.record_experiment` and `evidence.record_operational`
/// write to stdout.
///
/// The record itself is an opaque value rather than the typed shape: the
/// caller prints it and reads `recordId` off it, and the two record families
/// have different bodies under one operation shape.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssuranceRecordPayload {
    /// Where it was written, as an **absolute** path.
    pub path: String,
    /// Whether this call created it, or found identical bytes already there.
    pub created: bool,
    /// The stored record, including the identity derived from its content.
    pub record: serde_json::Value,
}

/// The request accepted by `evidence.record_scenario`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScenarioRecordRequest {
    /// The repository root.
    pub repo: String,
    /// The scenario-evidence document as Quire Protocol composed it.
    pub document: serde_json::Value,
}

/// The versioned result of an accepted `evidence.record_scenario`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ScenarioRecordPayload {
    /// The intake contract version that accepted the record.
    pub contract: String,
    /// The owner of that contract.
    pub owner: String,
    /// Where the record was filed, as an **absolute** path.
    pub path: String,
    /// Whether this call created it, or found identical bytes already there.
    pub created: bool,
    /// The accepted record.
    pub record: quoin_evidence::scenario::ScenarioEvidence,
}

/// The request accepted by `evidence.record_customer_artifact`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CustomerArtifactRequest {
    /// The repository root.
    pub repo: String,
    /// The customer artifact document: `artifactId`, `title`, `location`,
    /// `suppliedBy` and `suppliedAt`.
    pub document: serde_json::Value,
}

/// The result of an accepted `evidence.record_customer_artifact`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CustomerArtifactPayload {
    /// Where the record was filed, as an **absolute** path.
    pub path: String,
    /// Whether this call created it, or found identical bytes already there.
    pub created: bool,
    /// The stored record.
    pub record: quoin_evidence::customer_artifact::CustomerArtifact,
}

/// The request accepted by `evidence.record_composed_proof`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofRecordRequest {
    /// The repository whose existing evidence store receives the pair.
    pub repo: String,
    /// Producer identity retained as provenance, not authentication.
    pub producer_identity: String,
    /// The explicit source claim identity used by a report join.
    pub source_claim_id: String,
    /// The unchanged QSL planner-result envelope.
    pub pair: serde_json::Value,
    /// Optional UUID used to make a retry idempotent.
    #[serde(default)]
    pub record_id: Option<String>,
}

/// The payload of an accepted `evidence.record_composed_proof`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofRecordPayload {
    /// The absolute path to the retained record.
    pub path: String,
    /// Whether this call created the record.
    pub created: bool,
    /// The retained typed record.
    pub record: quoin_evidence::types::ComposedProofEvidenceRecord,
}

/// A complete current planner request for one exact source claim id.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CurrentPlannerRequest {
    /// The explicit source claim identity.
    pub source_claim_id: String,
    /// The complete current request value.
    pub request: serde_json::Value,
}

/// The request accepted by `evidence.composed_proofs`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofsRequest {
    /// The repository whose evidence store is read.
    pub repo: String,
    /// Exact ids from the current Quire coverage result.
    pub obligation_ids: Vec<String>,
    /// Current complete planner requests, by exact source claim identity.
    pub current_requests: Vec<CurrentPlannerRequest>,
}

/// The payload of `evidence.composed_proofs`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ComposedProofsPayload {
    /// Retained records and their admission/currentness/join states.
    pub records: Vec<quoin_evidence::types::ComposedProofViewRecord>,
    /// Store-relative names of records that could not be read.
    pub unreadable: Vec<String>,
}

/// The request accepted by `evidence.audit_inputs`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AuditInputsRequest {
    /// The repository root.
    pub repo: String,
    /// The profile-selected independence policy, when one was given.
    #[serde(default)]
    pub independence_policy: Option<IndependencePolicy>,
}

/// The payload `evidence.audit_inputs` writes to stdout.
///
/// Everything the pure auditor needs from the store, in one call. One
/// subprocess per obligation is what a per-question operation would have cost,
/// and the auditor asks two of its questions — scan vacuity and profile
/// independence — inside per-obligation loops.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AuditInputsPayload {
    /// The binding graph.
    pub bindings: Vec<Binding>,
    /// The newest run per recorded suite, by timestamp.
    pub runs: Vec<RunRecord>,
    /// The latest failure of each test that has failed, and its latest pass
    /// (FR-032-AC-28).
    pub run_history: Vec<RunRecord>,
    /// The newest finding-shaped scan per recorded suite, by timestamp.
    pub scans: Vec<FindingRecord>,
    /// Mock injections recorded for each suite's newest inspection.
    pub injections: Vec<MockInjection>,
    /// The suites whose newest inspection answers for every bound or
    /// trace-tagged test of their newest run (FR-032-AC-42).
    ///
    /// Distinct from `injections`: an empty completed inspection means "looked
    /// and found none", no record at all means "nobody looked".
    pub mock_inspection_suites: Vec<SuiteId>,
    /// The tests an inspected suite's newest inspection does not answer for.
    pub uninspected_tests: Vec<SuiteUninspected>,
    /// Suites whose newest scan evaluated no rules.
    ///
    /// Answered here rather than asked per obligation. `None` — the tool
    /// reported no rule count — is not in this list, which is the same silence
    /// `scan_is_vacuous` returns for it.
    pub vacuous_scan_suites: Vec<SuiteId>,
    /// Suite → why its newest scan does not speak for the files as they are now
    /// (FR-310-AC-7). Absent when each scan that states its files read these.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub outdated_scans: BTreeMap<SuiteId, String>,
    /// One assessment per policy requirement, over that requirement's
    /// obligation's bindings. Empty when no policy was given.
    pub independence: Vec<IndependenceAssessment>,
    /// Store paths that would not parse, named rather than counted.
    pub skipped: Vec<String>,
    /// Records dated ahead of the clock, which are ordered with nothing
    /// (FR-030-AC-77).
    pub dated_ahead: Vec<String>,
    /// Suite → the days its evidence may be old, as the suite registry declares
    /// it (FR-304). Absent when no suite declares a maximum.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub maximum_ages: BTreeMap<SuiteId, u32>,
    /// Every monitoring session, with what is wrong with one that is not
    /// accepted (FR-280). Absent for a store without a session.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<serde_json::Value>"))]
    pub monitoring_sessions: Option<StoredSessions>,
}
