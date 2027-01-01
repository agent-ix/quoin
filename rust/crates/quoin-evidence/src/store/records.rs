// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reading and writing the three per-suite record families.
//!
//! Runs, scans and mock inspections are laid out identically — one directory
//! per suite, one file per record, named by its timestamp — so they share the generic readers below and
//! differ only in their family directory and their record type. The retained
//! `store.ts` writes the three sets out three times; a port that copied that
//! would have three places for the ordering defect agent-ix/quoin#104 fixed to
//! come back to.

use ix_trace_rs::implements;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::adapters::{AFL_HANGS, matches_declared_tool};
use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::monitoring::is_session_run;
use crate::paths::{
    ANALYSIS_REPORTS_DIR, COVERAGE_DIR, MOCK_INSPECTIONS_DIR, RUNS_DIR, SCANS_DIR,
    is_repository_path, record_path, stem_timestamp, suite_dir,
};
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::store::monitoring::refuse_session_suite;
use crate::store::policy_analysis::{check_pair, is_policy_analysis};
use crate::timestamp::{TimestampKey, is_ahead_of_clock, parse_timestamp};
use crate::types::{
    Branches, Count, CoverageRecord, FindingRecord, FuzzCrashEvidence, FuzzMetric, InspectedTests,
    MEASURED_RUN_VERSION, MockInspectionRecord, RunRecord, RunSource, SESSION_RUN_VERSION,
    SOURCE_RUN_VERSION, STORE_SCHEMA_VERSION, SecurityTestEvidence, UninspectedReason,
    qualified_spec_reference,
};

/// What the store orders records by: the caller's timestamp, then the file name.
///
/// The timestamp is read from the record, not from the file name, which is only
/// a sanitised spelling of it.
pub(crate) trait StoredRecord {
    /// The family directory this record lives under.
    const FAMILY: &'static str;
    /// A name for the record class, used in a canonicalization refusal.
    const LABEL: &'static str;

    /// The suite the record covers.
    fn suite(&self) -> &SuiteId;
    /// The caller-supplied ISO-8601 stamp.
    fn timestamp(&self) -> &str;

    /// Whether a suite of monitoring sessions refuses it (FR-280-AC-27).
    const IS_REFUSED_BESIDE_SESSIONS: bool;

    /// Refuse malformed fields before a key or bytes are published.
    fn validate(&self) -> Result<(), EvidenceError>;
}

/// Validate a run value at a reader boundary that must retain its source bytes.
///
/// The analysis qualifier reads exact bytes for provenance, so it cannot route
/// through the generic store decoder. It uses this same semantic intake check
/// before it admits the typed record.
///
/// # Errors
///
/// Returns an error when any run-record field violates the retained-record
/// validation rules.
pub fn validate_run_record(record: &RunRecord) -> Result<(), EvidenceError> {
    record.validate()
}

impl StoredRecord for RunRecord {
    const FAMILY: &'static str = RUNS_DIR;
    const LABEL: &'static str = "run record";
    const IS_REFUSED_BESIDE_SESSIONS: bool = true;

    fn suite(&self) -> &SuiteId {
        &self.suite
    }
    fn timestamp(&self) -> &str {
        &self.timestamp
    }

    fn validate(&self) -> Result<(), EvidenceError> {
        validate_version(
            Self::LABEL,
            self.schema_version,
            if is_session_run(self) {
                SESSION_RUN_VERSION
            } else if self.measured_suite.is_some() {
                MEASURED_RUN_VERSION
            } else if self.source.is_some() {
                SOURCE_RUN_VERSION
            } else {
                STORE_SCHEMA_VERSION
            },
        )?;
        if let Some(problem) = self.source.as_ref().and_then(RunSource::problem) {
            return Err(invalid(Self::LABEL, problem));
        }
        if is_session_run(self) && self.source.is_some() {
            return Err(invalid(Self::LABEL, "source: a session has none"));
        }
        if let Some(measured) = &self.measured_suite {
            identity(Self::LABEL, "measuredSuite", measured.as_str())?;
            if is_session_run(self) {
                return Err(invalid(Self::LABEL, "measuredSuite: a session has none"));
            }
            if *measured == self.suite {
                return Err(invalid(
                    Self::LABEL,
                    "measuredSuite: a run cannot measure itself",
                ));
            }
        }
        validate_identity(Self::LABEL, &self.suite, &self.tool, &self.timestamp)?;
        optional_text(Self::LABEL, "evidenceKind", self.evidence_kind.as_deref())?;
        for (index, entry) in self.entries.iter().enumerate() {
            identity(
                Self::LABEL,
                &format!("entries[{index}].symbol"),
                entry.symbol.as_str(),
            )?;
            if let Some(ids) = &entry.trace_ids {
                for (id_index, id) in ids.iter().enumerate() {
                    identity(
                        Self::LABEL,
                        &format!("entries[{index}].traceIds[{id_index}]"),
                        id,
                    )?;
                }
            }
            if entry.score.is_some_and(|score| !score.is_finite()) {
                return Err(invalid(
                    Self::LABEL,
                    format!("entries[{index}].score: must be finite"),
                ));
            }
            optional_text(
                Self::LABEL,
                &format!("entries[{index}].metric"),
                entry.metric.as_deref(),
            )?;
            if let Some(config) = &entry.config {
                for (key, value) in config {
                    identity(Self::LABEL, &format!("entries[{index}].config key"), key)?;
                    text(
                        Self::LABEL,
                        &format!("entries[{index}].config[{key}]"),
                        value,
                    )?;
                }
            }
            if let Some(survivors) = &entry.survivors {
                for (survivor_index, survivor) in survivors.iter().enumerate() {
                    if survivor.line == Some(0) {
                        return Err(invalid(
                            Self::LABEL,
                            format!(
                                "entries[{index}].survivors[{survivor_index}].line: must be greater than zero"
                            ),
                        ));
                    }
                    text(
                        Self::LABEL,
                        &format!("entries[{index}].survivors[{survivor_index}].mutation"),
                        &survivor.mutation,
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl StoredRecord for FindingRecord {
    const FAMILY: &'static str = SCANS_DIR;
    const LABEL: &'static str = "scan record";
    const IS_REFUSED_BESIDE_SESSIONS: bool = true;

    fn suite(&self) -> &SuiteId {
        &self.suite
    }
    fn timestamp(&self) -> &str {
        &self.timestamp
    }

    fn validate(&self) -> Result<(), EvidenceError> {
        validate_envelope(
            Self::LABEL,
            self.schema_version,
            &self.suite,
            &self.tool,
            &self.timestamp,
        )?;
        optional_text(Self::LABEL, "evidenceKind", self.evidence_kind.as_deref())?;
        optional_text(Self::LABEL, "ruleset", self.ruleset.as_deref())?;
        if let Some(problem) = self.source.as_ref().and_then(RunSource::problem) {
            return Err(invalid(Self::LABEL, problem));
        }
        for (index, finding) in self.findings.iter().enumerate() {
            identity(
                Self::LABEL,
                &format!("findings[{index}].ruleId"),
                &finding.rule_id,
            )?;
            optional_text(
                Self::LABEL,
                &format!("findings[{index}].severity"),
                finding.severity.as_deref(),
            )?;
            optional_text(
                Self::LABEL,
                &format!("findings[{index}].message"),
                finding.message.as_deref(),
            )?;
            optional_text(
                Self::LABEL,
                &format!("findings[{index}].path"),
                finding.path.as_deref(),
            )?;
            if let Some(ids) = &finding.trace_ids {
                for (id_index, id) in ids.iter().enumerate() {
                    identity(
                        Self::LABEL,
                        &format!("findings[{index}].traceIds[{id_index}]"),
                        id,
                    )?;
                }
            }
            if finding.line == Some(0) {
                return Err(invalid(
                    Self::LABEL,
                    format!("findings[{index}].line: must be greater than zero"),
                ));
            }
        }
        if let Some(evaluated) = &self.evaluated {
            for (index, symbol) in evaluated.iter().enumerate() {
                identity(Self::LABEL, &format!("evaluated[{index}]"), symbol)?;
            }
        }
        for (index, note) in self.notes.iter().enumerate() {
            optional_text(Self::LABEL, &format!("notes[{index}]"), Some(note))?;
        }
        validate_security_test(self)?;
        Ok(())
    }
}

#[implements("FR-278-AC-5")]
fn validate_security_test(record: &FindingRecord) -> Result<(), EvidenceError> {
    let Some(evidence) = &record.security_test else {
        return Ok(());
    };
    let rule_ids = record
        .findings
        .iter()
        .map(|finding| finding.rule_id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let finding_paths = record
        .findings
        .iter()
        .filter_map(|finding| finding.path.as_deref())
        .collect::<std::collections::BTreeSet<_>>();
    match evidence {
        SecurityTestEvidence::PenTest {
            scope,
            tester,
            started_at,
            ended_at,
            findings,
            ..
        } => {
            if scope.is_empty()
                || scope.iter().any(|value| value.trim().is_empty())
                || scope
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != scope.len()
                || tester.trim().is_empty()
                || !matches!(
                    (parse_timestamp(started_at), parse_timestamp(ended_at)),
                    (Some(start), Some(end)) if start < end
                )
                || findings.len() != record.findings.len()
                || rule_ids.len() != record.findings.len()
            {
                return Err(invalid(
                    "scan record",
                    "securityTest.penTest: incomplete context, invalid date order, or finding count mismatch",
                ));
            }
            let ids = findings
                .iter()
                .map(|finding| finding.finding_id.as_str())
                .collect::<std::collections::BTreeSet<_>>();
            if ids.len() != findings.len()
                || ids != rule_ids
                || findings.iter().any(|finding| {
                    finding.finding_id.trim().is_empty()
                        || !qualified_spec_reference(&finding.vulnerability_ref)
                })
            {
                return Err(invalid(
                    "scan record",
                    "securityTest.penTest.findings: invalid or unmatched vulnerability link",
                ));
            }
        }
        SecurityTestEvidence::Fuzzing {
            target,
            harness,
            duration_seconds,
            corpus,
            corpus_count,
            corpus_size,
            coverage,
            execution_metrics,
            crashes,
        } => {
            let mut metric_names = std::collections::BTreeSet::new();
            let crash_findings = crash_findings(record);
            if target.trim().is_empty()
                || harness.trim().is_empty()
                || *duration_seconds == 0
                || corpus.trim().is_empty()
                || (corpus_size.is_some() && corpus_count.is_none())
                || corpus_size
                    .as_deref()
                    .is_some_and(|size| size.trim().is_empty())
                || coverage.is_empty()
                || coverage.iter().any(|metric| {
                    metric.name.trim().is_empty() || !metric_names.insert(&metric.name)
                })
                || crashes.len() != crash_findings
                || finding_paths.len() != crash_findings
            {
                return Err(invalid(
                    "scan record",
                    "securityTest.fuzzing: incomplete context, duplicate metric, or crash count mismatch",
                ));
            }
            check_execution_metrics(&record.tool, coverage, execution_metrics, crashes.len())?;
            check_crash_links(crashes, &finding_paths)?;
        }
    }
    Ok(())
}

/// The number of findings that need a crash link: all but the one for hangs.
#[implements("FR-278-AC-10")]
fn crash_findings(record: &FindingRecord) -> usize {
    record
        .findings
        .iter()
        .filter(|finding| finding.rule_id != AFL_HANGS)
        .count()
}

/// The execution counters of a fuzzing record, and the native metrics an AFL++
/// record must carry.
#[implements("FR-278-AC-3", "FR-278-AC-5")]
fn check_execution_metrics(
    tool: &str,
    coverage: &[FuzzMetric],
    execution_metrics: &[FuzzMetric],
    crash_count: usize,
) -> Result<(), EvidenceError> {
    let metric_names = execution_metrics
        .iter()
        .map(|metric| metric.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if metric_names.len() != execution_metrics.len()
        || execution_metrics
            .iter()
            .any(|metric| metric.name.trim().is_empty())
    {
        return Err(invalid(
            "scan record",
            "securityTest.fuzzing.executionMetrics: empty or duplicate metric name",
        ));
    }
    let execution_values = execution_metrics
        .iter()
        .map(|metric| (metric.name.as_str(), metric.value))
        .collect::<std::collections::BTreeMap<_, _>>();
    let coverage_names = coverage
        .iter()
        .map(|metric| metric.name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if ["afl++", "afl-fuzz", "aflplusplus"]
        .iter()
        .any(|alias| matches_declared_tool(tool, alias))
        && (coverage_names.len() != 1
            || !coverage_names.contains("edges_found")
            || ["saved_crashes", "corpus_count", "execs_done"]
                .iter()
                .any(|name| !execution_values.contains_key(name))
            || execution_values
                .get("saved_crashes")
                .and_then(|count| usize::try_from(*count).ok())
                != Some(crash_count))
    {
        return Err(invalid(
            "scan record",
            "securityTest.fuzzing: AFL++ native metrics are missing or saved_crashes does not match crash links",
        ));
    }
    Ok(())
}

/// Every crash artifact is a finding of the record and links one anomaly.
#[implements("FR-278-AC-5")]
fn check_crash_links(
    crashes: &[FuzzCrashEvidence],
    finding_paths: &std::collections::BTreeSet<&str>,
) -> Result<(), EvidenceError> {
    let crash_paths = crashes
        .iter()
        .map(|crash| crash.artifact.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if crash_paths.len() != crashes.len()
        || crash_paths != *finding_paths
        || crashes.iter().any(|crash| {
            crash.artifact.trim().is_empty() || !qualified_spec_reference(&crash.anomaly_ref)
        })
    {
        return Err(invalid(
            "scan record",
            "securityTest.fuzzing.crashes: invalid or unmatched anomaly link",
        ));
    }
    Ok(())
}

impl StoredRecord for CoverageRecord {
    const FAMILY: &'static str = COVERAGE_DIR;
    const LABEL: &'static str = "coverage record";
    const IS_REFUSED_BESIDE_SESSIONS: bool = true;

    fn suite(&self) -> &SuiteId {
        &self.suite
    }
    fn timestamp(&self) -> &str {
        &self.timestamp
    }

    #[implements("FR-290-AC-3")]
    fn validate(&self) -> Result<(), EvidenceError> {
        validate_envelope(
            Self::LABEL,
            self.schema_version,
            &self.suite,
            &self.tool,
            &self.timestamp,
        )?;
        let count = |field: String, count: Count| {
            if count.covered > count.valid {
                return Err(invalid(
                    Self::LABEL,
                    format!("{field}: covered above valid"),
                ));
            }
            Ok(())
        };
        for (index, file) in self.files.iter().enumerate() {
            repository_path(Self::LABEL, &format!("files[{index}].path"), &file.path)?;
            count(format!("files[{index}].lines"), file.lines)?;
            if let Branches::Measured(branches) = file.branches {
                count(format!("files[{index}].branches"), branches)?;
            }
        }
        if let Some(totals) = self.stated_totals {
            for stated in [totals.lines, totals.branches].into_iter().flatten() {
                count("statedTotals".to_owned(), stated)?;
            }
        }
        Ok(())
    }
}

impl StoredRecord for MockInspectionRecord {
    const FAMILY: &'static str = MOCK_INSPECTIONS_DIR;
    const LABEL: &'static str = "mock inspection record";
    const IS_REFUSED_BESIDE_SESSIONS: bool = false;

    fn suite(&self) -> &SuiteId {
        &self.suite
    }
    fn timestamp(&self) -> &str {
        &self.timestamp
    }

    fn validate(&self) -> Result<(), EvidenceError> {
        validate_envelope(
            Self::LABEL,
            self.schema_version,
            &self.suite,
            &self.tool,
            &self.timestamp,
        )?;
        for (index, injection) in self.injections.iter().enumerate() {
            suite_id(
                Self::LABEL,
                &format!("injections[{index}].suite"),
                &injection.suite,
            )?;
            if injection.suite != self.suite {
                return Err(invalid(
                    Self::LABEL,
                    format!("injections[{index}].suite: must match the record suite"),
                ));
            }
            identity(
                Self::LABEL,
                &format!("injections[{index}].symbol"),
                injection.symbol.as_str(),
            )?;
            if injection.injects.is_empty() {
                return Err(invalid(
                    Self::LABEL,
                    format!("injections[{index}].injects: must contain an identifier"),
                ));
            }
            for (inject_index, injected) in injection.injects.iter().enumerate() {
                identity(
                    Self::LABEL,
                    &format!("injections[{index}].injects[{inject_index}]"),
                    injected,
                )?;
            }
            if injection.line == Some(0) {
                return Err(invalid(
                    Self::LABEL,
                    format!("injections[{index}].line: must be greater than zero"),
                ));
            }
            if let Some(path) = injection.path.as_deref() {
                repository_path(Self::LABEL, &format!("injections[{index}].path"), path)?;
            }
        }
        self.tests.as_ref().map_or(Ok(()), inspected_tests)
    }
}

/// What a record may say about the tests it answers for: each test once, sorted,
/// and only a reason that an inspection itself can have.
#[implements("FR-032-AC-35")]
fn inspected_tests(tests: &InspectedTests) -> Result<(), EvidenceError> {
    let label = MockInspectionRecord::LABEL;
    optional_text(label, "tests.run", tests.run.as_deref())?;
    for (index, symbol) in tests.inspected.iter().enumerate() {
        identity(label, &format!("tests.inspected[{index}]"), symbol.as_str())?;
    }
    for (index, test) in tests.not_inspected.iter().enumerate() {
        let field = format!("tests.notInspected[{index}]");
        identity(label, &format!("{field}.symbol"), test.symbol.as_str())?;
        if test.reason.is_outdated() {
            return Err(invalid(
                label,
                format!("{field}.reason: only a reader of an older record gives this reason"),
            ));
        }
        if let Some(path) = test.path.as_deref() {
            let field = format!("{field}.path");
            match test.reason {
                // As the result recorded it, when it matches no file.
                UninspectedReason::LanguageNotRead
                | UninspectedReason::FileNotRead
                | UninspectedReason::PathOutsideRepository => text(label, &field, path)?,
                _ => repository_path(label, &field, path)?,
            }
        }
        if tests.inspected.binary_search(&test.symbol).is_ok() {
            return Err(invalid(
                label,
                format!("{field}.symbol: is also in tests.inspected"),
            ));
        }
    }
    let not_inspected = tests.not_inspected.iter().map(|test| &test.symbol);
    if !tests.inspected.is_sorted_by(|a, b| a < b) || !not_inspected.is_sorted_by(|a, b| a < b) {
        return Err(invalid(
            label,
            "tests: each list must be sorted and name a test once",
        ));
    }
    Ok(())
}

fn repository_path(label: &'static str, field: &str, path: &str) -> Result<(), EvidenceError> {
    text(label, field, path)?;
    if !is_repository_path(path) {
        return Err(invalid(
            label,
            format!("{field}: must be a repository-relative path"),
        ));
    }
    Ok(())
}

fn invalid(label: &'static str, detail: impl Into<String>) -> EvidenceError {
    EvidenceError::invalid(label, detail)
}

fn text(label: &'static str, field: &str, value: &str) -> Result<(), EvidenceError> {
    if value.trim().is_empty() || value != value.trim() || value.chars().any(char::is_control) {
        return Err(invalid(
            label,
            format!("{field}: must be non-empty, trimmed text without control characters"),
        ));
    }
    Ok(())
}

fn optional_text(
    label: &'static str,
    field: &str,
    value: Option<&str>,
) -> Result<(), EvidenceError> {
    if let Some(value) = value {
        text(label, field, value)?;
    }
    Ok(())
}

fn identity(label: &'static str, field: &str, value: &str) -> Result<(), EvidenceError> {
    text(label, field, value)
}

fn suite_id(label: &'static str, field: &str, value: &SuiteId) -> Result<(), EvidenceError> {
    let value = value.as_str();
    identity(label, field, value)?;
    if value == "." || value == ".." || value.contains('/') || value.contains('\\') {
        return Err(invalid(
            label,
            format!("{field}: must be one safe path segment"),
        ));
    }
    Ok(())
}

fn validate_envelope(
    label: &'static str,
    schema_version: u32,
    suite: &SuiteId,
    tool: &str,
    timestamp: &str,
) -> Result<TimestampKey, EvidenceError> {
    validate_version(label, schema_version, STORE_SCHEMA_VERSION)?;
    validate_identity(label, suite, tool, timestamp)
}

#[implements("FR-280-AC-28")]
fn validate_version(label: &'static str, stated: u32, expected: u32) -> Result<(), EvidenceError> {
    if stated == expected {
        Ok(())
    } else {
        Err(invalid(
            label,
            format!("schemaVersion: expected {expected}"),
        ))
    }
}

fn validate_identity(
    label: &'static str,
    suite: &SuiteId,
    tool: &str,
    timestamp: &str,
) -> Result<TimestampKey, EvidenceError> {
    suite_id(label, "suite", suite)?;
    text(label, "tool", tool)?;
    parse_timestamp(timestamp).ok_or_else(|| {
        invalid(
            label,
            "timestamp: expected canonical UTC YYYY-MM-DDTHH:MM:SS[.mmm]Z".to_owned(),
        )
    })
}

/// Where one record belongs, from the record itself.
fn path_of<T: StoredRecord>(record: &T) -> String {
    record_path(T::FAMILY, record.suite(), record.timestamp())
}

/// Write one record at its `(suite, timestamp)` key.
///
/// Append-only: replaying the identical record is a no-op, and a different
/// record at an occupied key is refused with the original untouched. Replacing
/// it would silently turn a recorded failure into a pass (PLAT-1791,
/// FR-030-AC-3, 21 CFR 11.10(e)).
///
/// A record with another `schemaVersion` than its kind has is refused before
/// anything is written.
///
/// # Errors
///
/// [`EvidenceError::Canonicalization`] when the record has no canonical
/// spelling, [`EvidenceError::RecordIntegrity`] when the key holds different
/// bytes, [`EvidenceError::StoreIo`] when the write cannot be completed.
pub(crate) fn write_record<S, T>(source: &mut S, record: &T) -> Result<String, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord + Serialize + Clone + DeserializeOwned,
{
    record.validate()?;
    if T::IS_REFUSED_BESIDE_SESSIONS {
        refuse_session_suite(source, record.suite())?;
    }
    let path = path_of(record);
    refuse_timestamp_alias::<S, T>(source, record, &path)?;
    let bytes = canonical_bytes_of(T::LABEL, record)?;
    source.publish(&path, &bytes)?;
    Ok(path)
}

/// Atomically retain a run with the immutable document it came from: a
/// differential-report projection, or a complete policy-analysis result.
/// A changed replay is refused without modifying either file. The identical
/// request completes a pair that was interrupted after its run was published
/// and, for a policy analysis, after its document was.
#[implements("FR-030-AC-45")]
pub(crate) fn write_analysis_pair<S: EvidenceSource + ?Sized>(
    source: &mut S,
    record: &RunRecord,
    projection: &serde_json::Value,
) -> Result<String, EvidenceError> {
    record.validate()?;
    refuse_session_suite(source, &record.suite)?;
    let run_path = path_of(record);
    refuse_timestamp_alias::<S, RunRecord>(source, record, &run_path)?;
    let projection_path = record_path(ANALYSIS_REPORTS_DIR, &record.suite, &record.timestamp);
    let is_policy_analysis = is_policy_analysis(projection);
    if is_policy_analysis {
        check_pair(&projection_path, record, projection)?;
    }
    let run_bytes = canonical_bytes_of("run record", record)?;
    let projection_bytes = canonical_bytes_of("analysis report projection", projection)?;
    let existing_run = source.read(&run_path)?;
    let existing_projection = source.read(&projection_path)?;
    match (existing_run.as_deref(), existing_projection.as_deref()) {
        (Some(run), Some(projected))
            if run.as_bytes() == run_bytes && projected.as_bytes() == projection_bytes =>
        {
            return Ok(run_path);
        }
        // The process died after the run was published and before the
        // projection was: the identical retry completes the pair (FR-030-AC-21).
        (Some(run), None) if run.as_bytes() == run_bytes => {
            return if source.publish(&projection_path, &projection_bytes)? {
                Ok(run_path)
            } else {
                Err(pair_conflict(&run_path))
            };
        }
        (None, Some(projected))
            if is_policy_analysis && projected.as_bytes() == projection_bytes =>
        {
            return if source.publish(&run_path, &run_bytes)? {
                Ok(run_path)
            } else {
                Err(pair_conflict(&run_path))
            };
        }
        (Some(_) | None, Some(_)) | (Some(_), None) => {
            return Err(pair_conflict(&run_path));
        }
        (None, None) => {}
    }
    let published_run = source.publish(&run_path, &run_bytes)?;
    if !published_run {
        return Err(pair_conflict(&run_path));
    }
    match source.publish(&projection_path, &projection_bytes) {
        Ok(true) => Ok(run_path),
        Ok(false) => {
            source.remove(&run_path)?;
            Err(pair_conflict(&run_path))
        }
        Err(error) => {
            source.remove(&run_path)?;
            Err(error)
        }
    }
}

/// A second spelling for an instant would create a second path for one suite
/// event. Refuse it, and refuse to append when an existing record is missing or
/// malformed because its timestamp cannot be trusted for collision checks.
pub(super) fn refuse_timestamp_alias<S, T>(
    source: &S,
    record: &T,
    expected_path: &str,
) -> Result<(), EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord + DeserializeOwned,
{
    let expected = parse_timestamp(record.timestamp())
        .ok_or_else(|| invalid(T::LABEL, "timestamp: invalid canonical UTC timestamp"))?;
    let directory = suite_dir(T::FAMILY, record.suite());
    for name in source.list_files(&directory)? {
        let path = format!("{directory}/{name}");
        let Some(text) = source.read(&path)? else {
            return Err(existing_record_problem(&path));
        };
        let existing = decode::<T>(&path, &text).map_err(|_| existing_record_problem(&path))?;
        existing
            .validate()
            .map_err(|_| existing_record_problem(&path))?;
        if existing.suite() != record.suite() || path_of(&existing) != path {
            return Err(existing_record_problem(&path));
        }
        let existing_key =
            parse_timestamp(existing.timestamp()).ok_or_else(|| existing_record_problem(&path))?;
        if path != expected_path && existing_key == expected {
            return Err(EvidenceError::RecordIntegrity {
                what: T::LABEL,
                path,
                note: "; another timestamp spelling already names this instant, and existing bytes were not changed",
            });
        }
    }
    Ok(())
}

fn existing_record_problem(path: &str) -> EvidenceError {
    EvidenceError::RecordIntegrity {
        what: "unreadable existing evidence record",
        path: path.to_owned(),
        note: "; no bytes were changed",
    }
}

fn pair_conflict(path: &str) -> EvidenceError {
    EvidenceError::RecordIntegrity {
        what: "analysis report pair",
        path: path.to_owned(),
        note: "; existing bytes were not overwritten",
    }
}

/// Every record file recorded for a suite, in **file-name** order.
///
/// File-name order is not time order; this exists for enumeration, and
/// [`latest`] is what a caller who means "the newest" wants.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the directory exists and cannot be listed.
pub(crate) fn list<S, T>(source: &S, suite: &SuiteId) -> Result<Vec<String>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord,
{
    source.list_files(&suite_dir(T::FAMILY, suite))
}

/// Every valid record recorded for a suite, oldest first by parsed UTC instant.
/// A record dated ahead of the clock is left out, and [`dated_ahead`] names it.
///
/// An unreadable file is skipped and its path pushed onto `skipped`: one
/// corrupt record must not hide every finding in the report
/// (agent-ix/quoin#106). An I/O failure is not skipped — the file is there and
/// the host refused it, which is not the same fact.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when the directory or a present file cannot be
/// read.
pub(crate) fn read_all<S, T>(
    source: &S,
    suite: &SuiteId,
    skipped: &mut Vec<String>,
) -> Result<Vec<T>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord + DeserializeOwned,
{
    let directory = suite_dir(T::FAMILY, suite);
    let mut records: Vec<T> = Vec::new();
    for name in source.list_files(&directory)? {
        let path = format!("{directory}/{name}");
        let text = match source.read(&path) {
            Ok(Some(text)) => text,
            Ok(None) | Err(EvidenceError::StoreRead { .. }) => {
                skipped.push(path);
                continue;
            }
            Err(other) => return Err(other),
        };
        match decode::<T>(&path, &text) {
            Ok(record)
                if record.validate().is_ok()
                    && record.suite() == suite
                    && path_of(&record) == path =>
            {
                if !is_ahead_of_clock(record.timestamp()) {
                    records.push(record);
                }
            }
            Ok(_) | Err(EvidenceError::StoreRead { .. }) => skipped.push(path),
            Err(other) => return Err(other),
        }
    }
    records.sort_by(|a, b| {
        parse_timestamp(a.timestamp())
            .cmp(&parse_timestamp(b.timestamp()))
            .then_with(|| path_of(a).cmp(&path_of(b)))
    });
    Ok(records)
}

/// Every run, scan, mock inspection and coverage record whose name dates it more
/// than the allowed clock skew ahead of now, from the root of the store. No reader
/// orders such a record with the others, so a caller that answers for the store
/// has to name it.
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when a present directory cannot be listed.
#[implements("FR-030-AC-77")]
pub fn dated_ahead<S>(source: &S) -> Result<Vec<String>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
{
    let mut found = Vec::new();
    for suite in list_recorded_suites(source)? {
        for family in [RUNS_DIR, SCANS_DIR, MOCK_INSPECTIONS_DIR, COVERAGE_DIR] {
            let directory = suite_dir(family, &suite);
            for name in source.list_files(&directory)? {
                let stamp = name.strip_suffix(".json").and_then(stem_timestamp);
                if stamp.is_some_and(|stamp| is_ahead_of_clock(&stamp)) {
                    found.push(format!("{directory}/{name}"));
                }
            }
        }
    }
    Ok(found)
}

/// The newest record of a suite by parsed UTC instant, or `None` when it has none
/// or any listed record is missing or unreadable.
///
/// # Errors
///
/// As [`read_all`].
pub(crate) fn latest<S, T>(
    source: &S,
    suite: &SuiteId,
    skipped: &mut Vec<String>,
) -> Result<Option<T>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord + DeserializeOwned,
{
    let skipped_before = skipped.len();
    let mut records = read_all::<S, T>(source, suite, skipped)?;
    if skipped.len() != skipped_before {
        return Ok(None);
    }
    Ok(records.pop())
}

/// The newest record of every recorded suite that has one.
///
/// # Errors
///
/// As [`read_all`].
pub(crate) fn latest_each<S, T>(
    source: &S,
    skipped: &mut Vec<String>,
) -> Result<Vec<T>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
    T: StoredRecord + DeserializeOwned,
{
    let mut records = Vec::new();
    for suite in list_recorded_suites(source)? {
        if let Some(record) = latest::<S, T>(source, &suite, skipped)? {
            records.push(record);
        }
    }
    Ok(records)
}

/// Every suite with at least one recorded run, scan, inspection **or** coverage record.
///
/// All four directories. A suite that recorded only scans has evidence, and
/// reading `runs/` alone made it invisible to every caller that enumerates —
/// the auditor included, so its obligations read as undischarged while the
/// evidence sat on disk (SR-005 FND-003).
///
/// # Errors
///
/// [`EvidenceError::StoreIo`] when a present directory cannot be listed.
pub fn list_recorded_suites<S>(source: &S) -> Result<Vec<SuiteId>, EvidenceError>
where
    S: EvidenceSource + ?Sized,
{
    let mut suites = std::collections::BTreeSet::new();
    for family in [RUNS_DIR, SCANS_DIR, MOCK_INSPECTIONS_DIR, COVERAGE_DIR] {
        for name in source.list_directories(family)? {
            suites.insert(name);
        }
    }
    Ok(suites.into_iter().map(SuiteId::new).collect())
}

/// Whether a scan proves nothing — the finding-shaped meaning of vacuity.
///
/// **Not "found nothing".** A scan that ran every rule and reported no finding
/// is a clean result and is exactly the evidence this record type exists to
/// preserve. What proves nothing is a scan that evaluated no rules: it also
/// reports zero findings, and from the findings list alone the two are
/// identical.
///
/// `None` when the tool did not say how many rules it evaluated. The question
/// cannot be asked, so the auditor says nothing rather than something wrong.
#[must_use]
pub fn scan_is_vacuous(record: &FindingRecord) -> Option<bool> {
    record.rules_evaluated.map(|count| count == 0)
}
