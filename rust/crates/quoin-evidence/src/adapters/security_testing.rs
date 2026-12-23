// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Penetration-test and fuzzing evidence adapters (FR-278).
//!
//! Each adapter reads only the text supplied by the caller. Campaign metadata
//! and qualified links are explicit envelope fields; the parser never infers
//! an anomaly or vulnerability identity from an artifact name.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use ix_trace_rs::implements;
use regex::Regex;
use serde::Deserialize;

use super::{FindingResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::timestamp::parse_timestamp;
use crate::types::{
    Finding, FuzzCrashEvidence, FuzzMetric, PenTestFindingEvidence, RetestState,
    SecurityTestEvidence, qualified_spec_reference,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PenTestDocument {
    schema_version: String,
    scope: Vec<String>,
    tester: String,
    independent: bool,
    started_at: String,
    ended_at: String,
    findings: Vec<PenTestFinding>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PenTestFinding {
    finding_id: String,
    vulnerability_ref: String,
    retest: RetestState,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

/// Parse a structured penetration-test report.
///
/// # Errors
///
/// Refuses malformed JSON, missing or blank context, invalid date order,
/// duplicate scope or finding identities, unqualified vulnerability refs, or
/// an unsupported schema version.
#[implements("FR-278-AC-1")]
pub fn parse_pen_test(raw: &str) -> Result<FindingResult, EvidenceError> {
    let document: PenTestDocument = serde_json::from_str(raw).map_err(|error| {
        refused(
            "pen-test",
            format!("input is not a pen-test report: {error}"),
        )
    })?;
    if document.schema_version != "pen-test-evidence-v1" {
        return Err(refused("pen-test", "unsupported schemaVersion"));
    }
    if document.scope.is_empty()
        || document.scope.iter().any(|value| blank(value))
        || document
            .scope
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != document.scope.len()
        || blank(&document.tester)
        || document.findings.is_empty()
    {
        return Err(refused(
            "pen-test",
            "scope, tester, and at least one finding are required; scope entries must be distinct",
        ));
    }
    let started = parse_timestamp(&document.started_at);
    let ended = parse_timestamp(&document.ended_at);
    if !matches!((started, ended), (Some(start), Some(end)) if start < end) {
        return Err(refused(
            "pen-test",
            "startedAt and endedAt must be valid increasing UTC instants",
        ));
    }
    let mut findings = Vec::with_capacity(document.findings.len());
    let mut evidence = Vec::with_capacity(document.findings.len());
    let mut seen = std::collections::BTreeSet::new();
    for report in document.findings {
        if blank(&report.finding_id)
            || !qualified_spec_reference(&report.vulnerability_ref)
            || !seen.insert(report.finding_id.clone())
        {
            return Err(refused(
                "pen-test",
                "each finding requires a distinct findingId and qualified vulnerabilityRef",
            ));
        }
        findings.push(Finding {
            rule_id: report.finding_id.clone(),
            severity: report.severity,
            message: report.message,
            ..Finding::new("")
        });
        evidence.push(PenTestFindingEvidence {
            finding_id: report.finding_id,
            vulnerability_ref: report.vulnerability_ref,
            retest: report.retest,
        });
    }
    Ok(FindingResult {
        findings,
        tool: Some("pen-test".to_owned()),
        ruleset: Some("penetration-test".to_owned()),
        rules_evaluated: None,
        evaluated: None,
        unrepresented: None,
        notes: Vec::new(),
        security_test: Some(SecurityTestEvidence::PenTest {
            scope: document.scope,
            tester: document.tester,
            independent: document.independent,
            started_at: document.started_at,
            ended_at: document.ended_at,
            findings: evidence,
        }),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FuzzDocument {
    schema_version: String,
    target: String,
    harness: String,
    duration_seconds: u64,
    corpus: String,
    anomaly_refs: Vec<FuzzCrashEvidence>,
    output: String,
}

fn parse_fuzz_envelope(raw: &str, adapter: &'static str) -> Result<FuzzDocument, EvidenceError> {
    let document: FuzzDocument = serde_json::from_str(raw).map_err(|error| {
        refused(
            adapter,
            format!("input is not a fuzzing evidence envelope: {error}"),
        )
    })?;
    if document.schema_version != "fuzzing-evidence-v1" {
        return Err(refused(adapter, "unsupported schemaVersion"));
    }
    if blank(&document.target)
        || blank(&document.harness)
        || document.duration_seconds == 0
        || blank(&document.corpus)
    {
        return Err(refused(
            adapter,
            "target, harness, positive durationSeconds, and corpus are required",
        ));
    }
    let mut artifacts = std::collections::BTreeSet::new();
    if document.anomaly_refs.iter().any(|link| {
        blank(&link.artifact)
            || !qualified_spec_reference(&link.anomaly_ref)
            || !artifacts.insert(link.artifact.as_str())
    }) {
        return Err(refused(
            adapter,
            "anomalyRefs requires distinct artifacts and qualified anomalyRef values",
        ));
    }
    Ok(document)
}

/// Parse cargo-fuzz output (native libFuzzer text) and an explicit campaign envelope.
///
/// # Errors
///
/// Refuses an incomplete envelope, a report without a libFuzzer progress row, a
/// run that reports an error without a saved input or that has no end, and
/// crash artifacts that do not match the explicit anomaly links.
#[implements("FR-278-AC-2")]
pub fn parse_cargo_fuzz(raw: &str) -> Result<FindingResult, EvidenceError> {
    parse_libfuzzer_named(raw, "cargo-fuzz")
}

/// Parse native libFuzzer output and an explicit campaign envelope.
///
/// # Errors
///
/// As [`parse_cargo_fuzz`].
#[implements("FR-278-AC-2")]
pub fn parse_libfuzzer(raw: &str) -> Result<FindingResult, EvidenceError> {
    parse_libfuzzer_named(raw, "libfuzzer")
}

fn parse_libfuzzer_named(raw: &str, tool: &'static str) -> Result<FindingResult, EvidenceError> {
    let document = parse_fuzz_envelope(raw, "libfuzzer")?;
    let mut coverage = None;
    let mut corpus = None;
    let mut artifacts = Vec::new();
    let mut slow_unit = false;
    let mut runs = vec![FuzzRun::default()];
    for line in document.output.lines() {
        if line.starts_with("INFO: Seed:") && runs.last().is_some_and(|run| run.seeded) {
            runs.push(FuzzRun::default());
        }
        if let Some(run) = runs.last_mut() {
            run.read(line);
        }
        if line.contains("Slowest unit:") {
            slow_unit = true;
        }
        if line.contains("cov:") || line.contains("ft:") {
            let progress = libfuzzer_progress(line)?;
            let (cov, features) = (progress.coverage, progress.features);
            coverage = Some(vec![metric("edges", cov), metric("features", features)]);
            if progress.corpus.is_some() {
                corpus = progress.corpus;
            }
        }
        if line.contains("Test unit written") {
            let artifact = libfuzzer_artifact(line)?;
            // LLVM emits a `Slowest unit:` diagnostic immediately before its
            // corresponding announcement. Artifact names are user controlled.
            let is_slow_unit = slow_unit;
            slow_unit = false;
            if !is_slow_unit {
                artifacts.push(artifact);
                if let Some(run) = runs.last_mut() {
                    run.saved_input = true;
                }
            }
        }
    }
    for (index, run) in runs.iter().enumerate() {
        run.refuse_unsaved_error(index.saturating_add(1))?;
    }
    let coverage = coverage
        .ok_or_else(|| refused("libfuzzer", "output has no libFuzzer cov/ft progress row"))?;
    let mut unrepresented = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        unrepresented.extend(run.ended(index.saturating_add(1), tool)?);
    }
    let notes = runs
        .iter()
        .enumerate()
        .filter_map(|(index, run)| {
            run.uncovered
                .map(|line| format!("run {}: {line}", index.saturating_add(1)))
        })
        .collect();
    let findings = linked_crashes(&artifacts, &document.anomaly_refs, "libfuzzer")?;
    Ok(fuzz_result(
        tool,
        document,
        findings,
        CampaignMetrics {
            coverage,
            execution: Vec::new(),
            corpus,
            unrepresented,
            notes,
        },
    ))
}

/// The end of a run, by its last progress row or its closing line.
static RUN_ENDED: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^(?:#\d+\s+DONE\b|Done \d+ runs? in )"));

/// An error of libFuzzer or of a sanitizer, or the exit that cargo-fuzz reports.
static RUN_FAILED: LazyLock<Regex> = LazyLock::new(|| {
    literal_regex(concat!(
        r"^(?:=+\d+=+\s*)?(?:ERROR: |WARNING: \w+Sanitizer: |SUMMARY: )",
        r"|: runtime error: |^Error: Fuzz target exited",
    ))
});

/// The number of executions that a progress row or the closing line states.
static RUN_EXECUTIONS: LazyLock<Regex> =
    LazyLock::new(|| literal_regex(r"^(?:#(\d+)\s|Done (\d+) runs? in )"));

const RUN_INTERRUPTED: &str = "libFuzzer: run interrupted; exiting";

/// The line of a run in which no input reached new code.
const RUN_WITHOUT_COVERAGE: &str = "WARNING: no interesting inputs were found so far";

/// Compile a pattern that is a source literal.
#[allow(
    clippy::expect_used,
    reason = "patterns are module literals that the tests of FR-278 run; a failure here is a typo caught by the suite, not a runtime condition"
)]
fn literal_regex(pattern: &'static str) -> Regex {
    Regex::new(pattern).expect("adapter pattern literal must compile")
}

/// What one libFuzzer process says about itself.
#[derive(Default)]
struct FuzzRun<'a> {
    /// The `INFO: Seed:` line that starts a run was read.
    seeded: bool,
    done: bool,
    interrupted: Option<&'a str>,
    error: Option<&'a str>,
    /// The warning that no input reached new code.
    uncovered: Option<&'a str>,
    /// An input that is not a slow unit was saved.
    saved_input: bool,
    /// The highest number of executions that a line states.
    executions: u64,
}

impl<'a> FuzzRun<'a> {
    fn read(&mut self, line: &'a str) {
        self.seeded |= line.starts_with("INFO: Seed:");
        self.done |= RUN_ENDED.is_match(line);
        if let Some(stated) = RUN_EXECUTIONS.captures(line) {
            let count = stated.get(1).or_else(|| stated.get(2));
            let count = count.and_then(|count| count.as_str().parse().ok());
            self.executions = self.executions.max(count.unwrap_or(0));
        }
        if line.starts_with(RUN_WITHOUT_COVERAGE) {
            self.uncovered = self.uncovered.or(Some(line));
        } else if line.contains(RUN_INTERRUPTED) {
            self.interrupted = Some(line);
        } else if self.error.is_none()
            && RUN_FAILED.is_match(line)
            // cargo-fuzz reports the exit status of an interrupted run too.
            && !(self.interrupted.is_some() && line.starts_with("Error: Fuzz target exited"))
        {
            self.error = Some(line);
        }
    }

    /// Refuse a run that reports an error and saved no input to link it to.
    #[implements("FR-278-AC-8")]
    fn refuse_unsaved_error(&self, number: usize) -> Result<(), EvidenceError> {
        match self.error {
            Some(error) if !self.saved_input => Err(refused(
                "libfuzzer",
                format!(
                    "run {number} reports an error but no saved input, so it is not a clean campaign: {error}"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// Refuse a run without a saved crash that did not end or executed nothing;
    /// name an interruption.
    #[implements("FR-278-AC-9", "FR-278-AC-11")]
    fn ended(
        &self,
        number: usize,
        tool: &'static str,
    ) -> Result<Option<UnrepresentedResult>, EvidenceError> {
        if self.saved_input {
            return Ok(None);
        }
        if self.interrupted.is_none() && !self.done {
            return Err(refused(
                "libfuzzer",
                format!(
                    "run {number} has no end (`DONE` or `Done <n> runs in`), so the log was cut or the process was killed"
                ),
            ));
        }
        if self.executions == 0 {
            return Err(refused(
                "libfuzzer",
                format!("run {number} states 0 executions, so the target was never tested"),
            ));
        }
        Ok(self.interrupted.map(|line| UnrepresentedResult {
            symbol: tool.to_owned(),
            state: "interrupted".to_owned(),
            reason: format!("run {number} did not end by itself: {line}"),
        }))
    }
}

fn libfuzzer_artifact(line: &str) -> Result<String, EvidenceError> {
    let Some((prefix, artifact)) = line.split_once("Test unit written to ") else {
        return Err(refused("libfuzzer", "malformed Test unit written to line"));
    };
    let valid_prefix = prefix.is_empty()
        || prefix
            .strip_prefix("artifact_prefix='")
            .and_then(|prefix| prefix.strip_suffix("'; "))
            .is_some();
    let artifact = artifact.trim();
    if !valid_prefix || artifact.is_empty() {
        return Err(refused("libfuzzer", "malformed Test unit written to line"));
    }
    Ok(artifact.to_owned())
}

/// The rule id of the one finding for the hangs that an AFL++ campaign saved.
/// The envelope links crashes only, so this finding has no path and no link.
pub(crate) const AFL_HANGS: &str = "afl-hangs";

/// Parse an AFL++ `fuzzer_stats` document carried in a campaign envelope.
///
/// # Errors
///
/// Refuses missing stats, a line that is no `key : value`, invalid metric
/// values, a campaign without an execution, or a unique crash count that differs
/// from the explicit anomaly link count.
#[implements("FR-278-AC-3", "FR-278-AC-10")]
pub fn parse_afl_plus_plus(raw: &str) -> Result<FindingResult, EvidenceError> {
    let document = parse_fuzz_envelope(raw, "afl++")?;
    let mut values = BTreeMap::new();
    for (index, line) in document.output.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':').ok_or_else(|| {
            refused(
                "afl++",
                format!(
                    "line {} of fuzzer_stats is no `key : value`",
                    index.saturating_add(1)
                ),
            )
        })?;
        if values.insert(key.trim(), value.trim()).is_some() {
            return Err(refused("afl++", format!("fuzzer_stats repeats {key}")));
        }
    }
    let read_count = |key: &str| {
        values
            .get(key)
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| refused("afl++", format!("fuzzer_stats has no valid {key}")))
    };
    let saved_crashes = read_count("saved_crashes")?;
    let crash_count = usize::try_from(saved_crashes)
        .map_err(|_| refused("afl++", "saved_crashes exceeds supported count"))?;
    if crash_count != document.anomaly_refs.len() {
        return Err(refused("afl++", "saved_crashes does not match anomalyRefs"));
    }
    let corpus_count = read_count("corpus_count")?;
    let execs_done = read_count("execs_done")?;
    if execs_done == 0 {
        return Err(refused(
            "afl++",
            "execs_done is 0 — the target was never executed",
        ));
    }
    let edges = read_count("edges_found")?;
    let saved_hangs = values
        .contains_key("saved_hangs")
        .then(|| read_count("saved_hangs"))
        .transpose()?;
    let mut findings: Vec<Finding> = document
        .anomaly_refs
        .iter()
        .map(|link| {
            let mut finding = Finding::new(format!("afl-crash:{}", link.artifact));
            finding.path = Some(link.artifact.clone());
            finding
        })
        .collect();
    if let Some(hangs) = saved_hangs.filter(|hangs| *hangs > 0) {
        let mut finding = Finding::new(AFL_HANGS);
        finding.message = Some(format!("saved_hangs: {hangs}"));
        findings.push(finding);
    }
    let mut execution = vec![
        metric("saved_crashes", saved_crashes),
        metric("corpus_count", corpus_count),
        metric("execs_done", execs_done),
    ];
    execution.extend(saved_hangs.map(|hangs| metric("saved_hangs", hangs)));
    let metrics = CampaignMetrics {
        coverage: vec![metric("edges_found", edges)],
        execution,
        corpus: None,
        unrepresented: saved_hangs
            .is_none()
            .then(|| UnrepresentedResult {
                symbol: "afl++".to_owned(),
                state: "missing".to_owned(),
                reason: "fuzzer_stats has no saved_hangs, so hangs are not known".to_owned(),
            })
            .into_iter()
            .collect(),
        notes: Vec::new(),
    };
    Ok(fuzz_result("afl++", document, findings, metrics))
}

/// What the fuzzer reported about a campaign, beside its crashes.
struct CampaignMetrics {
    coverage: Vec<FuzzMetric>,
    execution: Vec<FuzzMetric>,
    corpus: Option<CorpusReport>,
    /// What the report says that the record does not carry.
    unrepresented: Vec<UnrepresentedResult>,
    /// What the report leaves open about what the campaign tested.
    notes: Vec<String>,
}

/// A corpus unit count, and its size as the producer wrote it.
type CorpusReport = (u64, Option<String>);

fn fuzz_result(
    tool: &'static str,
    document: FuzzDocument,
    findings: Vec<Finding>,
    metrics: CampaignMetrics,
) -> FindingResult {
    let (corpus_count, corpus_size) = metrics
        .corpus
        .map_or((None, None), |(count, size)| (Some(count), size));
    let crashes = document.anomaly_refs;
    FindingResult {
        findings,
        tool: Some(tool.to_owned()),
        ruleset: Some(document.target.clone()),
        rules_evaluated: None,
        evaluated: None,
        unrepresented: (!metrics.unrepresented.is_empty()).then_some(metrics.unrepresented),
        notes: metrics.notes,
        security_test: Some(SecurityTestEvidence::Fuzzing {
            target: document.target,
            harness: document.harness,
            duration_seconds: document.duration_seconds,
            corpus: document.corpus,
            corpus_count,
            corpus_size,
            coverage: metrics.coverage,
            execution_metrics: metrics.execution,
            crashes,
        }),
    }
}

struct LibFuzzerProgress {
    coverage: u64,
    features: u64,
    corpus: Option<CorpusReport>,
}

fn libfuzzer_progress(line: &str) -> Result<LibFuzzerProgress, EvidenceError> {
    let mut words = line.split_ascii_whitespace();
    let Some(iteration) = words.next().and_then(|word| word.strip_prefix('#')) else {
        return Err(refused("libfuzzer", "malformed libFuzzer progress line"));
    };
    if iteration.is_empty() || iteration.parse::<u64>().is_err() {
        return Err(refused("libfuzzer", "malformed libFuzzer progress line"));
    }
    let status = words
        .next()
        .ok_or_else(|| refused("libfuzzer", "malformed libFuzzer progress line"))?;
    if !matches!(
        status,
        "NEW" | "REDUCE" | "pulse" | "INITED" | "RELOAD" | "DONE"
    ) {
        return Err(refused("libfuzzer", "malformed libFuzzer progress status"));
    }
    let mut cov = None;
    let mut features = None;
    let mut corpus = None;
    while let Some(word) = words.next() {
        let Some((key, inline_value)) = word.split_once(':') else {
            continue;
        };
        let value = if inline_value.is_empty() {
            words.next().unwrap_or("")
        } else {
            inline_value
        };
        if key == "corp" {
            let (count, size) = parse_libfuzzer_corpus(value)?;
            if corpus.replace((count, size)).is_some() {
                return Err(refused("libfuzzer", "duplicate libFuzzer corpus field"));
            }
            continue;
        }
        if key != "cov" && key != "ft" {
            continue;
        }
        let parsed = value
            .parse::<u64>()
            .map_err(|_| refused("libfuzzer", "malformed libFuzzer progress line"))?;
        let destination = if key == "cov" {
            &mut cov
        } else {
            &mut features
        };
        if destination.replace(parsed).is_some() {
            return Err(refused("libfuzzer", "duplicate libFuzzer progress field"));
        }
    }
    if cov.is_none() && features.is_none() {
        return Err(refused("libfuzzer", "malformed libFuzzer progress line"));
    }
    Ok(LibFuzzerProgress {
        coverage: cov.unwrap_or_default(),
        features: features.unwrap_or_default(),
        corpus,
    })
}

fn parse_libfuzzer_corpus(value: &str) -> Result<CorpusReport, EvidenceError> {
    let (count, size) = value
        .split_once('/')
        .map_or((value, None), |(count, size)| {
            (count, Some(size.to_owned()))
        });
    let count = count
        .parse::<u64>()
        .map_err(|_| refused("libfuzzer", "malformed libFuzzer corpus field"))?;
    if let Some(size) = &size {
        let number = size
            .strip_suffix("Kb")
            .or_else(|| size.strip_suffix("KB"))
            .or_else(|| size.strip_suffix("MB"))
            .or_else(|| size.strip_suffix("Mb"))
            .or_else(|| size.strip_suffix('b'))
            .or_else(|| size.strip_suffix('B'));
        if number.is_none_or(|number| number.is_empty() || number.parse::<u64>().is_err()) {
            return Err(refused("libfuzzer", "malformed libFuzzer corpus field"));
        }
    }
    Ok((count, size))
}

fn linked_crashes(
    artifacts: &[String],
    links: &[FuzzCrashEvidence],
    adapter: &'static str,
) -> Result<Vec<Finding>, EvidenceError> {
    if artifacts.len() != links.len() {
        return Err(refused(
            adapter,
            "reported crash artifacts do not match anomalyRefs",
        ));
    }
    let by_artifact: BTreeMap<&str, &str> = links
        .iter()
        .map(|link| (link.artifact.as_str(), link.anomaly_ref.as_str()))
        .collect();
    artifacts
        .iter()
        .map(|artifact| {
            if !by_artifact.contains_key(artifact.as_str()) {
                return Err(refused(
                    adapter,
                    format!("crash {artifact:?} has no anomalyRef"),
                ));
            }
            let mut finding = Finding::new(format!("libfuzzer-crash:{artifact}"));
            finding.path = Some(artifact.clone());
            Ok(finding)
        })
        .collect()
}

fn metric(name: &str, value: u64) -> FuzzMetric {
    FuzzMetric {
        name: name.to_owned(),
        value,
    }
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn refused(adapter: &'static str, reason: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(adapter, reason)
}
