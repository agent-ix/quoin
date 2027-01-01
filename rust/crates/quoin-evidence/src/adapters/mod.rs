// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One tool output format per module, transcribed into store records.
//!
//! Ported from `src/evidence/adapters/`. The contract is deliberately narrow,
//! and the narrowness IS the contract (ADR-0011 invariant 1 — quoin
//! transcribes; the consumer's CI executes):
//!
//! - **Pure.** [`RunAdapter::parse`] receives the raw text and returns entries.
//!   It reads no file beyond that text, spawns no process, and reaches no
//!   network. The Rust signature enforces what the TypeScript could only state:
//!   a `fn(&str) -> Result<_, EvidenceError>` has no other input to reach for.
//! - **No verdict.** An adapter reports what the tool said. Deciding whether a
//!   result is acceptable belongs to the auditor and the consumer's gate
//!   policy, never here.

mod agent_eval;
mod audit_script;
mod cargo_clippy;
mod cargo_deny;
mod cargo_mutants;
mod cedar_analysis;
mod cobertura;
mod contract_conformance;
mod coverage;
#[cfg(feature = "differential-report")]
mod differential_report;
mod entries;
mod fsl_monitor;
mod gremlins;
mod junit;
mod junit_xml;
mod lcov;
mod licence_policy;
mod lockfile;
mod mutation;
mod mutmut;
mod osv_scanner;
mod registry;
mod sarif;
mod sbom;
mod security_testing;
mod shape;
mod stryker;
mod tool_identity;
mod xml;

pub use agent_eval::parse_agent_eval;
pub use audit_script::parse_audit_script;
pub use cargo_clippy::parse_cargo_clippy;
pub use cargo_deny::parse_cargo_deny;
pub use cargo_mutants::parse_cargo_mutants;
pub use cedar_analysis::{
    CEDAR_ANALYSIS, HOLDS_MEANING, HOLDS_SCOPE, check_cedar_selection, parse_cedar_analysis,
};
pub(crate) use cedar_analysis::{open_entries, policy_entries, read_result};
pub use cobertura::parse_cobertura;
pub use contract_conformance::{PROTOCOL, parse_contract_conformance};
pub use coverage::CoverageResult;
#[cfg(feature = "differential-report")]
pub use differential_report::{
    build_approved_claim_selection, build_approved_formal_rule_selection,
    parse_differential_report, parse_differential_report_for_run,
};
pub use entries::parse_entries;
pub use fsl_monitor::{
    MonitorCategory, MonitorClause, monitor_exit_status, parse_fsl_monitor,
    parse_session_without_store, parse_summary_without_log, read_monitor_summary,
    read_window_summary, validate_monitor_log,
};
pub use gremlins::parse_gremlins;
pub use junit::{parse_junit, parse_junit_for_tool, qualified_name};
pub use lcov::parse_lcov;
pub use licence_policy::parse_licence_policy;
pub use mutmut::parse_mutmut;
pub use osv_scanner::{AdvisoryReportArtifact, osv_advisory_artifact, parse_osv_scanner};
pub use registry::{
    ADAPTERS, AdapterSelection, COVERAGE_ADAPTERS, CoverageAdapter, FINDING_ADAPTERS,
    FindingAdapter, FindingInputs, FindingParser, RunAdapter, adapter_names, matches_declared_tool,
    refuse_artifact, refuse_lockfile, refuse_policy, reports_tests, select_adapter,
    select_coverage_adapter, select_finding_adapter,
};
pub use sarif::{parse_cargo_audit, parse_sarif};
pub use sbom::{
    DeclaredLicence, Inventory, SbomComponent, UnidentifiedComponent, parse_sbom, read_inventory,
};
pub(crate) use security_testing::AFL_HANGS;
pub use security_testing::{
    parse_afl_plus_plus, parse_cargo_fuzz, parse_libfuzzer, parse_pen_test,
};
pub use stryker::parse_stryker;
pub use tool_identity::is_canonical_semver;

use ix_trace_rs::implements;

use crate::types::RunEntry;

/// The rule id of a finding whose row names no rule. The row is kept, because a
/// scan without it would read as clean (FR-034-AC-4).
pub(crate) const UNCLASSIFIED: &str = "unclassified";

/// Something the producer reported that the record cannot carry: a result with
/// no run-entry outcome, or text of a scan report that states no result. It is
/// named to the user and not stored.
///
/// [`crate::types::Outcome`] is `pass | fail | skip | error`. A producer that
/// reports "the external tool does not support this case" is saying none of
/// those: it is not a skip (nothing chose to omit it) and not an error (nothing
/// failed). Mapping it onto the nearest word would delete the distinction at
/// the point of intake, permanently and silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrepresentedResult {
    /// The producer's own identity for the result.
    pub symbol: String,
    /// The producer's own state name, verbatim.
    pub state: String,
    /// Why the record does not carry it.
    pub reason: String,
}

/// What a run-shaped adapter produces.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AdapterResult {
    /// The transcribed results.
    pub entries: Vec<RunEntry>,
    /// Results the producer reported that no run-entry outcome represents.
    ///
    /// `None` when every result was transcribable. **Never `Some(vec![])`**: an
    /// adapter with nothing to report omits it rather than asserting an empty
    /// list, so `Some` always means the adapter looked and found some.
    pub unrepresented: Option<Vec<UnrepresentedResult>>,
    /// The evidence kind this format proves, when the FORMAT ITSELF determines
    /// it — and usually it does not.
    ///
    /// Every adapter shipped here leaves this unset rather than mint a fourth
    /// copy of a vocabulary that already exists in three places
    /// (agent-ix/quoin#114). The field exists for an external adapter for a
    /// single-purpose tool that legitimately knows.
    pub evidence_kind: Option<String>,
    /// The document retained beside the run: a closed allowlisted projection of
    /// a differential report, or the complete policy-analysis result.
    pub analysis_projection: Option<serde_json::Value>,
    /// What the reader noticed about the input that changes no entry, one line
    /// each, for the person recording.
    pub warnings: Vec<String>,
    /// The file of an entry as a `JUnit` report names it, by the index of the entry.
    pub modules: std::collections::BTreeMap<usize, ReportModule>,
    /// The Go module that the files of the entries are relative to, when the report
    /// names one instead of repository paths.
    pub go_module: Option<String>,
    /// The `container.member` name of an entry of a `JUnit` report, by the index of the
    /// entry. It is the entry's name where the source holds it as a C#, Java or C++ test
    /// ([`SourceState::with_dotted_names`](crate::origin::SourceState::with_dotted_names)).
    pub dotted: std::collections::BTreeMap<usize, DottedName>,
}

/// A `container.member` name that an entry may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DottedName {
    /// The name, as the engine emits it.
    pub name: String,
    /// Whether the report shows the case to be one of C++, so that only a C++ file can
    /// hold it.
    pub is_cpp: bool,
}

/// A file that a report names relative to the folder in which the tool ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportModule {
    /// Its path from that folder, which the report does not name.
    pub file: String,
    /// The number of the run in the report. Every module of one run has the same root.
    pub run: usize,
}

impl AdapterResult {
    /// A result carrying entries, and the number of surviving mutants beyond the
    /// bound of an entry where there are more.
    #[must_use]
    #[implements("FR-033-AC-24")]
    pub(crate) fn from_entries(mut entries: Vec<RunEntry>) -> Self {
        let mut unrepresented = Vec::new();
        for entry in &mut entries {
            let more = entry.bound_survivors();
            if more > 0 {
                unrepresented.push(UnrepresentedResult {
                    symbol: entry.symbol.to_string(),
                    state: "more survivors".to_owned(),
                    reason: format!("surviving mutants that the entry does not list: {more}"),
                });
            }
        }
        Self {
            entries,
            unrepresented: (!unrepresented.is_empty()).then_some(unrepresented),
            evidence_kind: None,
            analysis_projection: None,
            modules: std::collections::BTreeMap::new(),
            go_module: None,
            dotted: std::collections::BTreeMap::new(),
            warnings: Vec::new(),
        }
    }
}

/// What a finding-shaped adapter produces.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FindingResult {
    /// The transcribed findings. Empty is meaningful: a scan that ran and found
    /// nothing is the whole reason this record type exists.
    pub findings: Vec<crate::types::Finding>,
    /// The scanner that produced them, where the document names it.
    pub tool: Option<String>,
    /// The ruleset, where the document names it.
    pub ruleset: Option<String>,
    /// How many rules the scanner reported evaluating.
    ///
    /// `None` and `Some(0)` are different facts and FR-034 turns on the
    /// difference: the first is a question that cannot be asked, the second is
    /// a vacuous scan.
    pub rules_evaluated: Option<u64>,
    /// The symbols of the components the scan evaluated, set by an adapter whose
    /// tool evaluates a stated inventory (FR-034-AC-27). `None` claims nothing.
    pub evaluated: Option<Vec<String>>,
    /// What the report says beside its results. `None` when it says nothing
    /// more, never `Some(vec![])`, as in [`AdapterResult::unrepresented`].
    pub unrepresented: Option<Vec<UnrepresentedResult>>,
    /// What the report leaves open about what the scan checked, in sentences
    /// that the record keeps (FR-034).
    pub notes: Vec<String>,
    /// Typed penetration-test or fuzzing campaign context.
    pub security_test: Option<crate::types::SecurityTestEvidence>,
}

impl FindingResult {
    /// The result with each message and note on one line. A record refuses a
    /// text with a control character, and the messages of many tools have
    /// several lines. A message without any other character is none.
    #[implements("FR-034-AC-43")]
    #[must_use]
    pub fn on_one_line(mut self) -> Self {
        let line = |text: &str| {
            let text: String = text
                .chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .collect();
            Some(text.trim().to_owned()).filter(|text| !text.is_empty())
        };
        for finding in &mut self.findings {
            finding.message = finding.message.as_deref().and_then(line);
        }
        self.notes = self.notes.iter().filter_map(|note| line(note)).collect();
        self
    }
}
