// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The audit host's read of declared external tests at immutable Git revisions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction};
use ix_trace_rs::implements;
use quoin_core::protocol::Diagnostic;
use quoin_evidence::external::{self, ExternalCheckout, ExternalSuite};
use quoin_evidence::mock_inspection::inspect_mocks;
use quoin_evidence::parse_timestamp;
use quoin_evidence::paths::{RUNS_DIR, record_path};
use quoin_evidence::source::{DiskEvidence, MemoryEvidence};
use quoin_evidence::types::{Binding, MockInjection, RunEntry, RunRecord, RunSource};
use quoin_finding_types::{UnbackedReason, UnbackedTest};

pub(super) type Suites = BTreeMap<String, ExternalSuite>;

/// Supply a local source for a declared external suite.
pub(crate) fn source_arg() -> Arg {
    Arg::new("external-source")
        .long("external-source")
        .value_name("SUITE=CHECKOUT")
        .action(ArgAction::Append)
        .help("Read a declared external suite's pinned commit from this local Git checkout")
}

pub(super) fn declarations(repo: &str) -> Result<Suites, String> {
    external::suites(&DiskEvidence::new(repo)).map_err(|error| error.to_string())
}

#[derive(Default)]
pub(super) struct ExternalCount {
    pub(super) bindings: Vec<Binding>,
    pub(super) unbacked: Vec<UnbackedTest>,
    pub(super) injections: Vec<MockInjection>,
    pub(super) suites: BTreeSet<String>,
    pub(super) diagnostics: Vec<Diagnostic>,
}

/// The reason a declared binding does not count.
#[derive(Clone, Copy)]
struct Unavailable {
    reason: UnbackedReason,
    detail: &'static str,
}

impl Unavailable {
    fn unknown(detail: &'static str) -> Self {
        Self {
            reason: UnbackedReason::ExternalSourceUnevaluated,
            detail,
        }
    }
}

fn roots(values: &[String], suites: &Suites) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut roots = BTreeMap::new();
    for value in values {
        let (suite, path) = value
            .split_once('=')
            .filter(|(suite, path)| !suite.is_empty() && !path.is_empty())
            .ok_or("expected --external-source SUITE=CHECKOUT")?;
        if !suites.contains_key(suite) {
            return Err(format!(
                "external suite {suite:?} has no source declaration"
            ));
        }
        if roots
            .insert(suite.to_owned(), PathBuf::from(path))
            .is_some()
        {
            return Err(format!(
                "more than one --external-source was supplied for {suite:?}"
            ));
        }
    }
    Ok(roots)
}

/// Count bindings from the declared run only, keeping the ordinary binding
/// graph and run outcomes as the source of the target and outcome.
#[implements("FR-030-AC-82", "FR-032-AC-65", "FR-032-AC-66")]
pub(super) fn count(
    bindings: Vec<Binding>,
    runs: &[RunRecord],
    suites: &Suites,
    supplied: &[String],
) -> Result<ExternalCount, String> {
    let roots = roots(supplied, suites)?;
    let mut counted = ExternalCount::default();
    let mut checkouts = BTreeMap::new();
    let mut inspections = BTreeMap::new();
    for mut binding in bindings {
        let name = binding.suite.as_str();
        let Some(declaration) = suites.get(name) else {
            continue;
        };
        let run = runs.iter().find(|run| run.suite == binding.suite);
        let checked = checkouts
            .entry(name.to_owned())
            .or_insert_with(|| checkout(declaration, run, roots.get(name).map(PathBuf::as_path)));
        let mut retained = Vec::new();
        for symbol in &binding.symbols {
            let result = checked
                .as_ref()
                .map_err(|reason| *reason)
                .and_then(|(checkout, run)| {
                    let mut results = binding.results(symbol, run);
                    let entry = results
                        .next()
                        .filter(|_| results.next().is_none())
                        .ok_or_else(|| {
                            Unavailable::unknown(
                                "the run does not name exactly one result for the bound test",
                            )
                        })?;
                    let key = (name.to_owned(), symbol.clone(), entry.path.clone());
                    inspections
                        .entry(key)
                        .or_insert_with(|| inspect(checkout, run, entry))
                        .as_ref()
                        .map_err(|reason| *reason)
                });
            match result {
                Ok(injections) => {
                    counted.suites.insert(name.to_owned());
                    counted.injections.extend(injections.iter().cloned());
                    retained.push(symbol.clone());
                }
                Err(reason) => counted.unbacked.push(UnbackedTest {
                    obligation: binding.obligation.as_str().to_owned(),
                    suite: name.to_owned(),
                    symbol: symbol.as_str().to_owned(),
                    reason: reason.reason,
                    failed: false,
                    skipped: false,
                    unread: reason.detail.to_owned(),
                    candidates: String::new(),
                }),
            }
        }
        if !retained.is_empty() {
            binding.symbols = retained;
            counted.bindings.push(binding);
        }
    }
    counted.injections.sort_by(|left, right| {
        left.suite
            .cmp(&right.suite)
            .then_with(|| left.symbol.cmp(&right.symbol))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.line.cmp(&right.line))
            .then_with(|| left.injects.cmp(&right.injects))
    });
    counted.injections.dedup();
    for (name, definition) in suites {
        if counted.suites.contains(name) {
            counted.diagnostics.push(Diagnostic {
                code: "external-test-source".to_owned(),
                message: format!(
                    "checked external suite {name} against {} at {}",
                    definition.repository, definition.revision
                ),
                context: BTreeMap::from([
                    ("suite".to_owned(), name.clone()),
                    ("repository".to_owned(), definition.repository.clone()),
                    ("revision".to_owned(), definition.revision.clone()),
                    ("run".to_owned(), definition.run.clone()),
                ]),
            });
        }
    }
    Ok(counted)
}

fn checkout<'a>(
    declaration: &'a ExternalSuite,
    run: Option<&'a RunRecord>,
    root: Option<&'a Path>,
) -> Result<(ExternalCheckout<'a>, &'a RunRecord), Unavailable> {
    let run = run.ok_or_else(|| Unavailable::unknown("the declared run is missing"))?;
    if run.measured_suite.is_some() || quoin_evidence::monitoring::is_session_run(run) {
        return Err(Unavailable::unknown("the declared run is not a test run"));
    }
    match parse_timestamp(&run.timestamp).cmp(&parse_timestamp(&declaration.run)) {
        std::cmp::Ordering::Less => {
            return Err(Unavailable::unknown("the declared run is missing"));
        }
        std::cmp::Ordering::Greater => {
            return Err(Unavailable {
                reason: UnbackedReason::ExternalRunSuperseded,
                detail: "the newest retained run needs its own source declaration",
            });
        }
        std::cmp::Ordering::Equal => {}
    }
    if declaration
        .command
        .as_deref()
        .is_none_or(|command| command.trim().is_empty())
    {
        return Err(Unavailable::unknown(
            "historical result: the command was not retained",
        ));
    }
    let root =
        root.ok_or_else(|| Unavailable::unknown("no --external-source checkout was supplied"))?;
    let checkout = ExternalCheckout::open(root, declaration).map_err(Unavailable::unknown)?;
    Ok((checkout, run))
}

/// Use the same test and mock recognizer as local inspection, constrained to the
/// committed file the recorded result names. A record that names no file has
/// no fallback to a local test with the same name.
#[implements("FR-032-AC-65")]
fn inspect(
    checkout: &ExternalCheckout<'_>,
    run: &RunRecord,
    entry: &RunEntry,
) -> Result<Vec<MockInjection>, Unavailable> {
    let symbol = entry.symbol.as_str();
    let path_symbol = symbol
        .split_once("::")
        .filter(|(path, _)| path.contains('.'));
    let (path, name) = match (entry.path.as_deref(), path_symbol) {
        (Some(path), Some((embedded, name))) if path == embedded => (path, name),
        (Some(path), None) => (path, symbol),
        (None, Some(pair)) => pair,
        _ => {
            return Err(Unavailable::unknown(
                "the result does not name a unique external test file",
            ));
        }
    };
    let (object, text) = checkout.source(path).map_err(Unavailable::unknown)?;
    if let Some(RunSource::Read { objects, .. }) = &run.source
        && objects.get(path).is_some_and(|stated| stated != &object)
    {
        return Err(Unavailable::unknown(
            "the recorded source object differs from the pinned test file",
        ));
    }
    let mut scoped = run.clone();
    let mut named = entry.clone();
    named.symbol = quoin_evidence::SymbolId::new(name);
    named.path = Some(path.to_owned());
    scoped.entries = vec![named.clone()];
    let record = serde_json::to_string(&scoped)
        .map_err(|_| Unavailable::unknown("the external run could not be read for inspection"))?;
    let path_in_store = record_path(RUNS_DIR, &run.suite, &run.timestamp);
    let mut source = MemoryEvidence::new()
        .with_file(path_in_store, record)
        .with_source(path, text);
    if path.ends_with(".rs") {
        for folder in Path::new(path).ancestors().skip(1) {
            let manifest = folder.join("Cargo.toml");
            if let Some(manifest) = manifest.to_str()
                && let Ok((_, text)) = checkout.source(manifest)
            {
                source = source.with_source(manifest, text);
            }
        }
    }
    let inspection = inspect_mocks(&source, &run.suite)
        .map_err(|_| Unavailable::unknown("the external test could not be inspected"))?;
    if !inspection.tests.inspected.contains(&named.symbol) {
        return Err(Unavailable::unknown(
            "the recorded test could not be inspected in its pinned file",
        ));
    }
    Ok(inspection
        .injections
        .into_iter()
        .filter_map(|mut injection| {
            if injection.symbol != named.symbol {
                return None;
            }
            injection.symbol = entry.symbol.clone();
            Some(injection)
        })
        .collect())
}
