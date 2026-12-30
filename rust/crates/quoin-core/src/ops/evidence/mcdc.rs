// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Recording an MC/DC export (FR-298): tie it to the test run and the source it
//! belongs to, or refuse it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_evidence::adapters::FindingResult;
use quoin_evidence::mcdc::exceptions::{EXCEPTIONS_FILE, Exception, parse_exceptions};
use quoin_evidence::mcdc::export::{
    Branch, Expansion, Export, ExportDecision, Region, is_decision, parse_export,
    unmeasured_compound,
};
use quoin_evidence::mcdc::{
    Condition, MCDC_ADAPTER, McdcDecision, McdcEvidence, McdcFunction, TestRun, UNCOVERED_RULE,
};
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::types::{
    Finding, Outcome, RunRecord, RunSource, SourceObject, UnstatedReason, is_source_path,
};
use quoin_evidence::{EvidenceError, SuiteId};

use crate::capabilities::EvidenceHost;
use crate::error::{CoreError, CoreErrorCode};

use super::records::write_scan_record;
use super::taxonomy::map_error;
use super::wire::RecordRequest;

fn refused(op: &'static str, message: impl Into<String>) -> CoreError {
    CoreError::new(
        CoreErrorCode::Refused,
        format!("{MCDC_ADAPTER}: {}; nothing was recorded", message.into()),
    )
    .with_context("op", op)
}

/// Record the MC/DC export that `request.results` holds.
#[implements("FR-298-AC-1", "FR-298-AC-3")]
pub(super) fn record(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    op: &'static str,
) -> Result<serde_json::Value, CoreError> {
    let extra = [
        request.log.is_some(),
        request.policy.is_some(),
        request.artifact.is_some(),
        request.lockfile.is_some(),
        request.run_kind.is_some(),
        request.formal_rule_selection.is_some(),
    ];
    if extra.contains(&true) {
        return Err(refused(
            op,
            "it takes no --log, --policy, --capability-root, --lockfile, --run-kind or --formal-rule-selection",
        ));
    }
    let test_run = test_run(request, op)?;
    let results_written = request.results_written.ok_or_else(|| {
        refused(
            op,
            "--results must be a file, whose time of writing is known",
        )
    })?;
    let mut export = parse_export(&request.results).map_err(|error| map_error(&error, op))?;
    let paths = relative_paths(&request.repo, &export, op)?;
    let (run, exceptions) = stored_inputs(request, host, &test_run, op)?;
    let (objects, test_objects) = stated_objects(request, host, &paths, &run, results_written, op)?;
    add_single_conditions(request, host, &mut export, &paths, op)?;

    let mut evidence = evidence_of(&export, &paths, test_run, objects, test_objects);
    let mut notes = Vec::new();
    let failed = run
        .entries
        .iter()
        .filter(|entry| matches!(entry.outcome, Outcome::Fail | Outcome::Error))
        .count();
    if failed > 0 {
        notes.push(format!(
            "the test run has {failed} failed or errored results"
        ));
    }
    apply(&mut evidence, &exceptions, &mut notes);
    let result = FindingResult {
        findings: findings(&evidence),
        ruleset: Some("llvm-cov MC/DC".to_owned()),
        rules_evaluated: Some(evidence.decisions.len() as u64),
        notes,
        ..FindingResult::default()
    }
    .on_one_line();
    write_scan_record(request, &result, Some(&evidence), None, host, op)
}

fn test_run(request: &RecordRequest, op: &'static str) -> Result<TestRun, CoreError> {
    request
        .test_run
        .as_deref()
        .and_then(|value| value.split_once('@'))
        .filter(|(suite, timestamp)| {
            is_source_path(suite) && !suite.contains('/') && !timestamp.is_empty()
        })
        .map(|(suite, timestamp)| TestRun {
            suite: SuiteId::new(suite),
            timestamp: timestamp.to_owned(),
        })
        .ok_or_else(|| {
            refused(
                op,
                "--test-run <SUITE>@<timestamp> must name the recorded run of the tests",
            )
        })
}

/// Each file name of the export beside its path in the repository.
fn relative_paths(
    repo: &str,
    export: &Export,
    op: &'static str,
) -> Result<BTreeMap<String, String>, CoreError> {
    let canonical = Path::new(repo).canonicalize().ok();
    let names = export
        .files
        .iter()
        .chain(export.branches.iter().map(|branch| &branch.file))
        .chain(export.expansions.iter().map(|used| &used.file))
        .chain(export.functions.iter().map(|function| &function.file))
        .chain(export.decisions.iter().map(|decision| &decision.file));
    let mut paths = BTreeMap::new();
    for name in names {
        if paths.contains_key(name) {
            continue;
        }
        let file = Path::new(name);
        let relative = if file.is_absolute() {
            let real = file.canonicalize().ok();
            real.as_deref()
                .zip(canonical.as_deref())
                .and_then(|(real, root)| real.strip_prefix(root).ok())
                .or_else(|| file.strip_prefix(repo).ok())
                .map(Path::to_path_buf)
        } else {
            Some(file.to_path_buf())
        };
        let relative = relative
            .as_deref()
            .and_then(Path::to_str)
            .map(|path| path.trim_start_matches("./"))
            .filter(|path| is_source_path(path))
            .ok_or_else(|| {
                refused(
                    op,
                    format!(
                        "{name} is not a file of the repository; leave it out of the export with -ignore-filename-regex"
                    ),
                )
            })?;
        paths.insert(name.clone(), relative.to_owned());
    }
    Ok(paths)
}

/// The test run and the exceptions, as the store holds them.
fn stored_inputs(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    test_run: &TestRun,
    op: &'static str,
) -> Result<(RunRecord, Vec<Exception>), CoreError> {
    let mut found = None;
    host.with_store(Path::new(&request.repo), &mut |source| {
        let read = |path: &str| source.read(path).map_err(|e| map_error(&e, op));
        let path = record_path(RUNS_DIR, &test_run.suite, &test_run.timestamp);
        let run = read(&path)?.ok_or_else(|| {
            refused(
                op,
                format!(
                    "no run of {} is recorded at {}",
                    test_run.suite, test_run.timestamp
                ),
            )
        })?;
        let run: RunRecord = serde_json::from_str(&run)
            .map_err(|error| refused(op, format!("{path} cannot be read: {error}")))?;
        let exceptions = match read(EXCEPTIONS_FILE)? {
            Some(text) => parse_exceptions(&text).map_err(|e: EvidenceError| map_error(&e, op))?,
            None => Vec::new(),
        };
        found = Some((run, exceptions));
        Ok(serde_json::Value::Null)
    })?;
    found.ok_or_else(|| refused(op, "the store could not be read"))
}

/// The Git object of each source file of the export, after checking that the
/// test run saw the same source.
#[implements("FR-298-AC-3")]
fn stated_objects(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    paths: &BTreeMap<String, String>,
    run: &RunRecord,
    results_written: u64,
    op: &'static str,
) -> Result<Objects, CoreError> {
    let Some(RunSource::Read {
        objects: tested,
        unstated: untested,
        ..
    }) = &run.source
    else {
        return Err(refused(op, "the source of the test run is not known"));
    };
    if let Some((path, reason)) = untested.iter().next() {
        return Err(refused(
            op,
            format!("the test run could not state {path}: {}", reason.as_str()),
        ));
    }
    let files: BTreeSet<String> = paths.values().cloned().collect();
    let covered = files.iter().chain(tested.keys()).cloned().collect();
    let (mut now, unstated) =
        match host.read_source(Path::new(&request.repo), &covered, results_written) {
            RunSource::Read {
                objects, unstated, ..
            } => (objects, unstated),
            RunSource::NotKnown { reason } => {
                return Err(refused(op, format!("the source is not known: {reason}")));
            }
        };
    let why = |path: &str| {
        unstated
            .get(path)
            .map_or("not stated", |reason: &UnstatedReason| reason.as_str())
    };
    if let Some(path) = files.iter().find(|path| !now.contains_key(*path)) {
        return Err(refused(
            op,
            format!("the source of {path} cannot be stated: {}", why(path)),
        ));
    }
    if let Some((path, _)) = tested
        .iter()
        .find(|(path, object)| now.get(*path) != Some(*object))
    {
        return Err(refused(
            op,
            format!("{path} is not as the test run saw it: another source version"),
        ));
    }
    let within = |file: &str| {
        tested.keys().any(|path| {
            file.strip_prefix(path.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    if let Some(path) = files.iter().find(|file| !within(file)) {
        return Err(refused(
            op,
            format!(
                "the test run does not state the source of {path}; declare it in spec/evidence/footprints.yaml and record the run again"
            ),
        ));
    }
    now.retain(|path, _| files.contains(path));
    Ok((now, tested.clone()))
}

/// Add the decisions of one condition, which llvm-cov states as branches only,
/// and refuse a compound condition that it counted as separate branches.
#[implements("FR-298-AC-2", "FR-298-AC-7")]
fn add_single_conditions(
    request: &RecordRequest,
    host: &dyn EvidenceHost,
    export: &mut Export,
    paths: &BTreeMap<String, String>,
    op: &'static str,
) -> Result<(), CoreError> {
    let mut functions: BTreeMap<usize, (Vec<&Branch>, Vec<&Expansion>)> = BTreeMap::new();
    for branch in &export.branches {
        functions.entry(branch.function).or_default().0.push(branch);
    }
    for used in &export.expansions {
        functions.entry(used.function).or_default().1.push(used);
    }
    functions.retain(|_, (branches, _)| branches.iter().any(|it| it.is_plain));
    let mut regions: BTreeMap<usize, Vec<&Region>> = BTreeMap::new();
    for region in &export.regions {
        regions.entry(region.function).or_default().push(region);
    }
    let mut read: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for (branches, expansions) in functions.values() {
        let names = branches
            .iter()
            .map(|it| &it.file)
            .chain(expansions.iter().map(|it| &it.file));
        for name in names {
            if read.contains_key(name.as_str()) {
                continue;
            }
            let path = paths.get(name).unwrap_or(name);
            let source = host
                .read_file(Path::new(&request.repo), path)
                .ok_or_else(|| refused(op, format!("{path} cannot be read")))?;
            read.insert(name, source);
        }
    }
    let sources: BTreeMap<&str, &[u8]> = read
        .iter()
        .map(|(name, source)| (*name, source.as_slice()))
        .collect();
    let mut singles = Vec::new();
    for (function, (branches, expansions)) in &functions {
        let regions = regions.get(function).map_or(&[][..], Vec::as_slice);
        if let Some((name, line)) = unmeasured_compound(branches, expansions, regions, &sources) {
            let path = paths.get(&name).unwrap_or(&name);
            return Err(refused(
                op,
                format!(
                    "partial export: {path}:{line} holds a compound condition without MC/DC data, or a macro whose definition cannot be found or that writes branches at one place, or a system macro given an operator, for which llvm-cov records none; build it with -fcoverage-mcdc"
                ),
            ));
        }
        singles.extend(
            branches
                .iter()
                .filter(|it| {
                    it.is_plain
                        && sources
                            .get(it.file.as_str())
                            .is_some_and(|source| is_decision(it, source))
                })
                .map(|it| ExportDecision {
                    function: it.function,
                    file: it.file.clone(),
                    line: it.start.0,
                    column: it.start.1,
                    conditions: vec![it.is_both],
                }),
        );
    }
    export.decisions.append(&mut singles);
    Ok(())
}

/// The objects of the exported files and those that the test run states.
type Objects = (
    BTreeMap<String, SourceObject>,
    BTreeMap<String, SourceObject>,
);

fn evidence_of(
    export: &Export,
    paths: &BTreeMap<String, String>,
    test_run: TestRun,
    objects: BTreeMap<String, SourceObject>,
    test_objects: BTreeMap<String, SourceObject>,
) -> McdcEvidence {
    let path = |name: &String| paths.get(name).unwrap_or(name).clone();
    let functions: Vec<McdcFunction> = export
        .functions
        .iter()
        .map(|function| McdcFunction {
            name: function.name.clone(),
            path: path(&function.file),
            line: function.line,
            end_line: function.end_line,
        })
        .collect();
    let mut decisions: Vec<McdcDecision> = export
        .decisions
        .iter()
        .filter_map(|decision| {
            Some(McdcDecision {
                function: functions.get(decision.function)?.clone(),
                path: path(&decision.file),
                line: decision.line,
                column: decision.column,
                conditions: decision
                    .conditions
                    .iter()
                    .map(|covered| {
                        if *covered {
                            Condition::Covered
                        } else {
                            Condition::Uncovered
                        }
                    })
                    .collect(),
            })
        })
        .collect();
    decisions.sort();
    // A header function has a record in each file that includes it; one that
    // was run stands for it.
    let ran: BTreeSet<(&String, u64)> = export
        .functions
        .iter()
        .filter(|it| !it.not_run)
        .map(|it| (&it.file, it.line))
        .collect();
    let (measured, unrun): (Vec<_>, Vec<_>) = functions
        .into_iter()
        .zip(&export.functions)
        .partition(|(_, it)| !it.not_run);
    let mut functions: Vec<McdcFunction> = measured.into_iter().map(|(it, _)| it).collect();
    functions.sort();
    let mut not_measured: Vec<McdcFunction> = unrun
        .into_iter()
        .filter(|(_, it)| !ran.contains(&(&it.file, it.line)))
        .map(|(it, _)| it)
        .collect();
    not_measured.sort();
    not_measured.dedup();
    McdcEvidence {
        test_run,
        objects,
        test_objects,
        functions,
        not_measured,
        decisions,
    }
}

/// Mark the conditions that an exception justifies, and note each exception that
/// justifies none.
#[implements("FR-298-AC-4")]
fn apply(evidence: &mut McdcEvidence, exceptions: &[Exception], notes: &mut Vec<String>) {
    let McdcEvidence {
        objects, decisions, ..
    } = evidence;
    for exception in exceptions {
        let same_file = objects
            .get(&exception.path)
            .is_some_and(|object| object.id == exception.object);
        let mut applied = false;
        for decision in decisions.iter_mut().filter(|decision| {
            same_file
                && decision.path == exception.path
                && decision.function.name == exception.function
                && decision.line == exception.line
                && decision.column == exception.column
        }) {
            let condition = exception
                .condition
                .checked_sub(1)
                .and_then(|at| decision.conditions.get_mut(at));
            if let Some(condition) = condition.filter(|it| **it == Condition::Uncovered) {
                *condition = Condition::Excepted {
                    name: exception.name.clone(),
                    reason: exception.reason.clone(),
                    date: exception.date.clone(),
                };
                applied = true;
            }
        }
        if !applied {
            let why = if same_file {
                "no uncovered condition is there"
            } else {
                "the file is not the object that it names"
            };
            notes.push(format!(
                "exception of {} for {}:{}:{} condition {} not applied: {why}",
                exception.name,
                exception.path,
                exception.line,
                exception.column,
                exception.condition
            ));
        }
    }
}

/// One finding for each condition that is not covered; an excepted one is closed.
#[implements("FR-298-AC-4")]
fn findings(evidence: &McdcEvidence) -> Vec<Finding> {
    let mut findings = Vec::new();
    for decision in &evidence.decisions {
        for (at, condition) in decision.conditions.iter().enumerate() {
            let number = at + 1;
            let function = &decision.function.name;
            let (message, closed) = match condition {
                Condition::Covered => continue,
                Condition::Uncovered => (
                    format!("condition {number} of the decision in {function} is not covered"),
                    None,
                ),
                Condition::Excepted { name, reason, date } => (
                    format!(
                        "condition {number} of the decision in {function} is excepted by {name} on {date}: {reason}"
                    ),
                    Some("excepted".to_owned()),
                ),
            };
            findings.push(Finding {
                severity: Some("uncovered-condition".to_owned()),
                message: Some(message),
                path: Some(decision.path.clone()),
                line: Some(decision.line),
                closed,
                ..Finding::new(UNCOVERED_RULE)
            });
        }
    }
    findings
}
