// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The retained read-only `quoin evidence audit` adapter.

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::ops::auditor::MAX_AUDITOR_REQUEST_BYTES;
use quoin_core::ops::request_size;
use quoin_core::protocol::{Diagnostic, Response};
use quoin_evidence::footprints::declared_suites;
use quoin_evidence::independence::assess_independence;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::mock_inspection::{is_exempt_image, mock_inspection_input};
use quoin_evidence::monitoring::{SeriesReport, SessionReport, is_session_run};
use quoin_evidence::origin::{
    FailedTest, OtherTests, SkippedBeside, SourceState, backed_by_other_tests, count,
    skipped_beside_a_result,
};
use quoin_evidence::paths::{RUNS_DIR, TEST_FILES_DIR};
use quoin_evidence::source::DiskEvidence;
use quoin_evidence::store::AuditRuns;
use quoin_evidence::types::{
    Binding, GoneTest, IndependencePolicy, MockInjection, Outcome as RunOutcome, RunEntry,
    RunRecord, SuiteUninspected,
};
use quoin_evidence::{
    CLOCK_SKEW_MINUTES, ObligationId, SuiteId, SymbolId, is_unclear_path, parse_timestamp,
};
use quoin_finding_types::{RecordedFailure, UnbackedReason, UnbackedTest, first_files};
use quoin_quire_types::{
    CRITERIA_MODULE, CoverageMatrixBinder, CoverageMatrixRequirement, Obligation, Recognition,
    UnreadableSource, UnrecognizedCriterion,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use time::OffsetDateTime;

use super::external;
use super::{canonical_timestamp, json_arg, repo_arg, required};
use crate::analysis_evidence::HostInputs;
use crate::core_runtime::invoke;
use crate::installed_modules::{self, InstalledModules, defaults_not_loaded, module_command};

/// What the audit's findings say, and that none of them looks at the state of the source.
const FINDINGS_HELP: &str = "\
What the audit reports:
  stale-evidence        the bound suite has no recorded run, or its newest run failed
  mocked-confirmation   the bound tests replace what the criterion is about
  vacuous-evidence      every bound test was skipped or is not in the run
  undischarged          no evidence is bound
  method-conformance, unknown-method, multiplicity, mutation and independence findings
                        the evidence does not fit the declared method or the selected policy

Evidence is judged as it was recorded. The audit does not compare the revision that a
run tested with the present state: a requirement, a test or a program that changed after
the run stays healthy until its suite is recorded again. Record the suites at the state
you want to judge.";

/// Define the evidence audit command.
#[implements("FR-032-AC-68")]
#[must_use]
pub fn command() -> Command {
    Command::new("audit")
        .about("Audit the evidence store: staleness, vacuity")
        .after_long_help(FINDINGS_HELP)
        .arg(repo_arg())
        .arg(module_arg())
        .arg(external::source_arg())
        .arg(Arg::new("strict").long("strict").action(ArgAction::SetTrue))
        .arg(json_arg())
        .args(crate::formal_rules::trust_arguments())
        .args(crate::analysis_evidence::host_arguments())
        .args(policy_args())
}

/// `--module`: the traceability model's roots, shared with `quoin matrix`.
#[must_use]
pub fn module_arg() -> Arg {
    Arg::new("module").long("module").action(ArgAction::Append)
}

/// The auditor's policy inputs, shared with `quoin matrix` so both commands
/// read one flag grammar into one [`assemble`].
#[must_use]
pub fn policy_args() -> [Arg; 4] {
    [
        Arg::new("multiplicity-requires")
            .long("multiplicity-requires")
            .action(ArgAction::Append),
        Arg::new("mutation-floor")
            .long("mutation-floor")
            .action(ArgAction::Append),
        Arg::new("independence-policy").long("independence-policy"),
        // FR-160: a person's file saying what evidence each software safety
        // class needs. Absent, the audit and the matrix read no class at all.
        Arg::new("class-policy")
            .long("class-policy")
            .value_name("FILE")
            .help("YAML or JSON policy for floors by stated software safety class"),
    ]
}

/// An audit, with the two inputs a caller joins it against.
pub struct Audited {
    /// The `quire.coverage` payload the audit's obligations came from.
    pub coverage: serde_json::Value,
    /// The counted bindings the audit read (FR-030-AC-46).
    pub bindings: serde_json::Value,
    /// The exact auditor input, used when a consumer projects another method
    /// through the FR-160 class evidence join.
    pub audit_input: serde_json::Value,
    /// The `auditor.audit` response, whose payload carries `report`.
    pub response: Response,
    /// The store's whole host input, used by the FR-153 evidence bridge, with the
    /// counted bindings and `unbacked_tests`.
    pub store_inputs: serde_json::Value,
    /// Why the audit cannot speak for every requirement of the project. Each is among
    /// the diagnostics of `response` too.
    pub requirements_not_seen: Vec<Diagnostic>,
    /// The criteria that the documents state and no loaded module recognizes.
    pub criteria_not_audited: Vec<UnrecognizedCriterion>,
    /// The sentence about them when no missing module can be the reason, which fails no
    /// audit. It is among the diagnostics of `response` too.
    pub criteria_note: Option<Diagnostic>,
}

/// What [`assemble`] produced.
pub enum Assembly {
    /// Every step answered.
    Audited(Box<Audited>),
    /// A step declined; its response is the command's answer.
    Declined(Response),
}

/// The auditor's inputs that come from flags.
#[derive(Default)]
pub struct AuditOptions {
    modules: Vec<String>,
    external_sources: Vec<String>,
    multiplicity_requires: Vec<String>,
    mutation_floor: Vec<String>,
    independence_policy: Option<String>,
    class_policy: Option<String>,
    /// The request size above which the run history is left out, when it is not
    /// the auditor's own limit.
    pub(crate) history_limit: Option<usize>,
}

impl AuditOptions {
    /// The options a command with the shared flag grammar was given.
    #[must_use]
    pub fn from_arguments(arguments: &ArgMatches) -> Self {
        Self {
            modules: values(arguments, "module"),
            external_sources: values(arguments, "external-source"),
            multiplicity_requires: values(arguments, "multiplicity-requires"),
            mutation_floor: values(arguments, "mutation-floor"),
            independence_policy: arguments.get_one::<String>("independence-policy").cloned(),
            class_policy: arguments.get_one::<String>("class-policy").cloned(),
            history_limit: None,
        }
    }

    /// Options naming only the module roots, as a caller without the flag
    /// grammar supplies them.
    #[must_use]
    pub fn for_modules(modules: Vec<String>) -> Self {
        Self {
            modules,
            ..Self::default()
        }
    }

    /// The closed module roots supplied to the coverage walk.
    #[must_use]
    pub fn module_paths(&self) -> &[String] {
        &self.modules
    }

    /// The explicitly selected module roots.
    #[must_use]
    pub fn modules(&self) -> &[String] {
        &self.modules
    }
}

/// Assemble and run the audit: coverage, the store, the catalog, the policy.
///
/// The one assembly `quoin evidence audit` and `quoin matrix` share, so the
/// two commands cannot audit the same working tree differently.
///
/// # Errors
///
/// Returns an error if any audit operation or input fails.
pub fn assemble(arguments: &ArgMatches, repo: &str) -> Result<Assembly, String> {
    let host = HostInputs::from_arguments(arguments)?;
    assemble_with(&AuditOptions::from_arguments(arguments), repo, &host)
}

/// [`assemble`] over options already read from the flags.
///
/// # Errors
///
/// Returns an error if any audit operation or input fails.
pub fn assemble_with(
    options: &AuditOptions,
    repo: &str,
    host: &HostInputs,
) -> Result<Assembly, String> {
    assemble_with_coverage_operation(options, repo, host, "quire.coverage")
}

/// Assemble a matrix audit using quire-rs `design_matrix` for its coverage input.
///
/// The inventory includes in-memory bindings derived from retained run trace
/// IDs within the selected coverage population.
///
/// # Errors
///
/// Returns an error if any audit operation or input fails.
#[implements("FR-115-AC-26")]
pub fn assemble_for_matrix_with(
    options: &AuditOptions,
    repo: &str,
    host: &HostInputs,
) -> Result<Assembly, String> {
    assemble_with_coverage_operation(options, repo, host, "quire.design_matrix")
}

fn assemble_with_coverage_operation(
    options: &AuditOptions,
    repo: &str,
    host: &HostInputs,
    coverage_operation: &str,
) -> Result<Assembly, String> {
    let operation = |operation: &str, request: &serde_json::Value| {
        if operation == "quire.design_matrix" {
            crate::core_runtime::invoke_declining(operation, request)
        } else {
            invoke(operation, request)
        }
    };
    assemble_with_operation(options, repo, host, coverage_operation, operation)
}

#[implements("NFR-011-M-2")]
fn assemble_with_operation(
    options: &AuditOptions,
    repo: &str,
    host: &HostInputs,
    coverage_operation: &str,
    mut operation: impl FnMut(&str, &serde_json::Value) -> Result<Response, String>,
) -> Result<Assembly, String> {
    let modules = options.modules.clone();
    let coverage_request = &serde_json::json!({ "scope": repo, "modules": modules });
    let coverage = operation(coverage_operation, coverage_request)?;
    if !coverage.outcome.carries_payload() {
        return Ok(Assembly::Declined(coverage));
    }
    let obligations = field(&coverage.payload, "obligations")?;
    let policy = policy(options.independence_policy.as_deref(), &obligations)?;
    let mut store = operation(
        "evidence.audit_inputs",
        &serde_json::json!({ "repo": repo, "independence_policy": policy }),
    )?;
    if !store.outcome.carries_payload() {
        return Ok(Assembly::Declined(store));
    }
    let catalog = operation("catalog.methods", &catalog_request(&modules))?;
    if !catalog.outcome.carries_payload() {
        return Ok(Assembly::Declined(catalog));
    }
    let sight = sight(&coverage.payload, &store.payload, &mut operation)?;
    let with_trace_ids = coverage_operation == "quire.design_matrix";
    let external = external::declarations(repo)?;
    let external_notes = count_with_external(
        &mut store.payload,
        &coverage.payload,
        repo,
        with_trace_ids,
        &external,
        &options.external_sources,
    )?;
    let bindings = field(&store.payload, "bindings")?;
    let runs = field(&store.payload, "runs")?;
    let independence = independence_assessments(&policy, &bindings, &runs)?;
    if let Some(payload) = store.payload.as_object_mut() {
        payload.insert("independence".to_owned(), independence.clone());
    }
    // It judges the sessions on the bindings that count, so it comes after them.
    let monitoring = monitoring_report(repo, &store.payload, host, &obligations)?;
    let (history, listed, gone) =
        resolved_history(&mut store.payload, &coverage.payload, repo, &external)?;
    let scans = field(&store.payload, "scans")?;
    let skipped: Vec<String> = list(&store.payload, "skipped")?;
    // The files that `gc` kept of a suite's tests decide which of its failures stand.
    let of_runs = [RUNS_DIR, TEST_FILES_DIR].map(|family| format!("{family}/"));
    let unreadable: Vec<String> = skipped
        .into_iter()
        .filter(|path| of_runs.iter().any(|family| path.starts_with(family)))
        .collect();
    let ahead: Vec<String> = list(&store.payload, "dated_ahead")?;
    // A record that cannot be ordered can hide a failure, as an unreadable one can.
    let unordered = [unreadable.as_slice(), ahead.as_slice()].concat();
    let mut input = serde_json::json!({
        "obligations": obligations,
        "bindings": bindings,
        "unbackedTests": field(&store.payload, "unbacked_tests")?,
        "runs": runs,
        "runHistory": history,
        "listedHistory": listed,
        "goneTests": gone,
        "unreadableRuns": unordered,
        "scans": scans,
        "injections": field(&store.payload, "injections")?,
        "mockInspectionSuites": field(&store.payload, "mock_inspection_suites")?,
        "uninspectedTests": field(&store.payload, "uninspected_tests")?,
        "vacuousScanSuites": field(&store.payload, "vacuous_scan_suites")?,
        "independence": independence,
        "catalog": catalog.payload,
        "multiplicityRequires": options.multiplicity_requires,
        "mutationFloor": mutation_floor(&options.mutation_floor)?,
        "independencePolicy": policy,
    });
    if let (Some(report), Some(input)) = (monitoring, input.as_object_mut()) {
        input.insert("monitoring".to_owned(), report);
    }
    if let Some(maximum_days) = store.payload.get("maximum_ages") {
        add_evidence_age(&mut input, maximum_days)?;
    }
    if let (Some(outdated), Some(input)) =
        (store.payload.get("outdated_scans"), input.as_object_mut())
    {
        input.insert("outdatedScans".to_owned(), outdated.clone());
    }
    if let Some(path) = options.class_policy.as_deref() {
        add_class_inputs(&mut input, path, &coverage.payload)?;
    }
    let mut request = serde_json::json!({ "input": input });
    let left_out = drop_oversized_history(&mut request, options.history_limit)?;
    let mut audited = operation("auditor.audit", &request)?;
    let report = audited.payload.get_mut("report");
    if let (Some(notice), Some(report)) = (&left_out, report.and_then(|r| r.as_object_mut())) {
        let code = notice.code.clone().into();
        report.insert("recordedFailuresOmitted".to_owned(), code);
    }
    audited.diagnostics.extend(left_out);
    audited.diagnostics.extend(external_notes);
    audited
        .diagnostics
        .extend(unreadable_run_records(&unreadable));
    audited.diagnostics.extend(dated_ahead_records(&ahead));
    audited.diagnostics.extend(source_diagnostics(&coverage));
    audited.diagnostics.extend(sight.unchecked);
    audited.diagnostics.extend(sight.note.clone());
    let not_seen = sight.requirements_not_seen;
    audited.diagnostics.extend(not_seen.iter().cloned());
    if !audited.outcome.carries_payload() {
        return Ok(Assembly::Declined(audited));
    }
    Ok(Assembly::Audited(Box::new(Audited {
        coverage: coverage.payload,
        bindings,
        audit_input: field(&request, "input")?,
        response: audited,
        store_inputs: store.payload,
        requirements_not_seen: not_seen,
        criteria_not_audited: sight.unrecognized,
        criteria_note: sight.note,
    })))
}

/// Name the declared maximum ages and the time they are measured against, now.
#[implements("FR-304-AC-1", "FR-304-AC-3")]
fn add_evidence_age(
    input: &mut serde_json::Value,
    maximum_days: &serde_json::Value,
) -> Result<(), String> {
    let as_of = canonical_timestamp(OffsetDateTime::now_utc())?;
    if let Some(input) = input.as_object_mut() {
        input.insert(
            "evidenceAge".to_owned(),
            serde_json::json!({ "asOf": as_of, "maximumDays": maximum_days }),
        );
    }
    Ok(())
}

/// What an audit saw of the modules and requirements it depends on.
#[derive(Default)]
struct Sight {
    /// Why it cannot speak for every requirement (FR-283).
    requirements_not_seen: Vec<Diagnostic>,
    /// Why the installed modules could not be checked, which fails no audit.
    unchecked: Option<Diagnostic>,
    /// What is not audited although no default module would read it, which fails no
    /// audit.
    note: Option<Diagnostic>,
    /// The stated criteria that no loaded module recognizes.
    unrecognized: Vec<UnrecognizedCriterion>,
}

/// Compare what the coverage run recognized with what is installed, written and
/// bound. An audit over criteria that it did not see has no finding to report.
#[implements(
    "FR-283-AC-1",
    "FR-283-AC-2",
    "FR-283-AC-3",
    "FR-283-AC-4",
    "FR-283-AC-5",
    "FR-283-AC-10",
    "FR-283-AC-18"
)]
fn sight(
    coverage: &serde_json::Value,
    store: &serde_json::Value,
    operation: impl FnOnce(&str, &serde_json::Value) -> Result<Response, String>,
) -> Result<Sight, String> {
    let Some(recognition) = coverage.get("recognition") else {
        return Ok(Sight::default());
    };
    let Recognition {
        modules,
        is_ambient,
        unrecognized,
        own_types,
    } = serde_json::from_value(recognition.clone())
        .map_err(|error| format!("the coverage recognition is malformed: {error}"))?;
    let mut sight = Sight::default();
    // Modules that the caller or the repository named do not come from the install.
    if is_ambient {
        match InstalledModules::read(operation) {
            Ok(installed) => sight.requirements_not_seen = installed.not_there(&modules),
            Err(detail) => sight.unchecked = Some(installed_modules::unchecked(&detail)),
        }
    }
    let not_loaded = defaults_not_loaded(&modules)?;
    // Loading the module that reads the criteria of the default types is a repair for
    // these only, and only while it is not loaded.
    let is_repairable = not_loaded.iter().any(|name| name == CRITERIA_MODULE);
    if is_repairable && !unrecognized.is_empty() {
        sight.requirements_not_seen.push(not_recognized(format!(
            "the documents state criteria that no loaded module recognizes {}; {}",
            named_criteria(&unrecognized),
            repair(&not_loaded, is_ambient)
        )));
    }
    sight.unrecognized = [unrecognized, own_types.clone()].concat();
    let criteria = &mut sight.unrecognized;
    criteria.sort_by(|left, right| left.document.cmp(&right.document));
    let not_read = if is_repairable {
        &own_types
    } else {
        &sight.unrecognized
    };
    if !not_read.is_empty() {
        let kind = if is_ambient { "installed" } else { "loaded" };
        sight.note = Some(Diagnostic {
            code: "criteria-not-audited".to_owned(),
            message: format!(
                "criteria read by no {kind} module, not audited {}; check the headings, columns and cells of their tables, or load a module that defines them",
                named_criteria(not_read)
            ),
            context: BTreeMap::new(),
        });
    }
    let obligations: Vec<Obligation> = list(coverage, "obligations")?;
    let known: BTreeSet<&str> = obligations.iter().map(|row| row.id.as_str()).collect();
    let bindings: Vec<Binding> = list(store, "bindings")?;
    let bound = bindings.iter().map(|binding| binding.obligation.as_str());
    let unknown: BTreeSet<&str> = bound.filter(|id| !known.contains(id)).collect();
    if !unknown.is_empty() {
        let first = first_files(unknown.iter().copied());
        let repair = if is_repairable {
            repair(&not_loaded, is_ambient)
        } else {
            "load the module that defines them".to_owned()
        };
        sight.requirements_not_seen.push(not_recognized(format!(
            "the evidence store binds evidence to criteria that no loaded module recognizes ({}): {first}; {repair}; if a criterion was withdrawn on purpose, remove its entry from spec/evidence/bindings.json",
            unknown.len()
        )));
    }
    Ok(sight)
}

/// The number of the criteria, and the first of them with their documents.
fn named_criteria(criteria: &[UnrecognizedCriterion]) -> String {
    let named: Vec<String> = criteria
        .iter()
        .map(|criterion| format!("{} in {}", criterion.id, criterion.document))
        .collect();
    let first = first_files(named.iter().map(String::as_str));
    format!("({}): {first}", criteria.len())
}

/// How to get the modules that would recognize a criterion.
fn repair(not_loaded: &[String], is_ambient: bool) -> String {
    let names = not_loaded.join(", ");
    if is_ambient {
        let install = module_command("ensure-defaults");
        format!(
            "these default modules are not loaded: {names}; run {install}, or load a module that defines these criteria"
        )
    } else {
        format!(
            "these default modules are not among the named ones: {names}; name the module that defines these criteria with --module too"
        )
    }
}

fn not_recognized(message: String) -> Diagnostic {
    Diagnostic {
        code: "requirements-not-recognized".to_owned(),
        message,
        context: BTreeMap::new(),
    }
}

/// The request for the method catalog of the modules that the obligations are
/// from.
fn catalog_request(modules: &[String]) -> serde_json::Value {
    if modules.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::json!({ "roots": modules })
    }
}

/// The state of the monitoring sessions, as the auditor reads it.
fn monitoring_report(
    repo: &str,
    store: &serde_json::Value,
    host: &HostInputs,
    obligations: &serde_json::Value,
) -> Result<Option<serde_json::Value>, String> {
    let sessions = crate::monitoring::stored(store)?;
    let known: BTreeSet<&str> = obligations
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|obligation| obligation.get("id")?.as_str())
        .collect();
    crate::monitoring::report(repo, store, &sessions, host, &known)?
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| format!("cannot serialize the monitoring sessions: {error}"))
}

/// Put the counted bindings of FR-030 in the place of the stored ones in an
/// `evidence.audit_inputs` payload, and the tests that the source no longer
/// backs beside them as `unbacked_tests`. `stored_bindings` holds the counted tests
/// that the store itself binds.
///
/// `coverage` is the Quire payload that names the source's tests. With
/// `with_trace_ids` the newest runs' trace ids count as bindings too, which only
/// the matrix does. The evidence store is not changed.
///
/// # Errors
///
/// Returns an error if a payload lacks a member or holds a malformed one.
#[implements("FR-030-AC-46", "FR-115-AC-26")]
pub fn count_stored(
    store: &mut serde_json::Value,
    coverage: &serde_json::Value,
    repo: &str,
    with_trace_ids: bool,
) -> Result<(), String> {
    count_with_external(
        store,
        coverage,
        repo,
        with_trace_ids,
        &external::declarations(repo)?,
        &[],
    )
    .map(|_| ())
}

#[implements("FR-032-AC-65", "FR-032-AC-66")]
fn count_with_external(
    store: &mut serde_json::Value,
    coverage: &serde_json::Value,
    repo: &str,
    with_trace_ids: bool,
    external: &external::Suites,
    supplied: &[String],
) -> Result<Vec<Diagnostic>, String> {
    let malformed =
        |error| format!("evidence.audit_inputs bindings or runs are malformed: {error}");
    let bindings: Vec<Binding> =
        serde_json::from_value(field(store, "bindings")?).map_err(malformed)?;
    let (mut bindings, external_bindings): (Vec<_>, _) = bindings
        .into_iter()
        .partition(|binding| !external.contains_key(binding.suite.as_str()));
    let runs: Vec<RunRecord> = serde_json::from_value(field(store, "runs")?).map_err(malformed)?;
    let local = || {
        runs.iter()
            .filter(|run| !external.contains_key(run.suite.as_str()))
    };
    let source = source_state(coverage, repo)?;
    // Qualification judges the stored tests only: a trace id of a run does not
    // answer a question that the recording left open (FR-276-AC-20).
    let stored = count(bindings.clone(), &runs, &source).bindings;
    let mut known = BTreeSet::new();
    collect_ids(&field(coverage, "obligations")?, &mut known);
    if with_trace_ids {
        bindings = trace_bindings(bindings, local(), &known);
    }
    let open = open_tests(&bindings, local(), &source, &known);
    let mut counted = count(bindings, &runs, &source);
    let others = backed_by_other_tests(&counted.bindings, &runs, &source);
    let skipped = skipped_beside_a_result(&counted.bindings, &runs, &source);
    let external_count = external::count(external_bindings, &runs, external, supplied)?;
    counted.bindings.extend(external_count.bindings);
    counted.bindings.sort_by(|left, right| {
        left.obligation
            .cmp(&right.obligation)
            .then_with(|| left.suite.cmp(&right.suite))
    });
    counted.unbacked.extend(open);
    counted.unbacked.extend(external_count.unbacked);
    counted.unbacked.sort();
    if !external.is_empty() {
        pin_external_inspections(
            store,
            external,
            external_count.suites,
            external_count.injections,
        )?;
    }
    if let Some(store) = store.as_object_mut() {
        store.insert("bindings".to_owned(), serde_json::json!(counted.bindings));
        store.insert("stored_bindings".to_owned(), serde_json::json!(stored));
        if !external_count.diagnostics.is_empty() {
            let sources: Vec<_> = external_count
                .diagnostics
                .iter()
                .map(|note| &note.context)
                .collect();
            store.insert("external_sources".to_owned(), serde_json::json!(sources));
        }
        let unbacked = serde_json::json!(counted.unbacked);
        store.insert("unbacked_tests".to_owned(), unbacked);
    }
    let mut diagnostics = external_count.diagnostics;
    diagnostics.extend(others.iter().map(from_other_tests));
    diagnostics.extend(skipped.iter().map(skipped_beside));
    Ok(diagnostics)
}

const SKIPPED_BESIDE: &str = "tagged-test-skipped";

fn skipped_beside(found: &SkippedBeside) -> Diagnostic {
    let names = |tests: &BTreeSet<String>| tests.iter().cloned().collect::<Vec<_>>().join(", ");
    let (ran, skipped, criterion) = (names(&found.ran), names(&found.skipped), &found.criterion);
    Diagnostic {
        code: SKIPPED_BESIDE.to_owned(),
        message: format!(
            "{criterion}: the result comes from {ran} alone. The tag is also on {skipped}, which \
             was skipped"
        ),
        context: BTreeMap::from([
            ("criterion".to_owned(), criterion.clone()),
            ("tests".to_owned(), ran),
            ("skipped".to_owned(), skipped),
        ]),
    }
}

const FROM_OTHER_TESTS: &str = "result-from-other-test";

fn from_other_tests(found: &OtherTests) -> Diagnostic {
    let names = |tests: &BTreeSet<String>| tests.iter().cloned().collect::<Vec<_>>().join(", ");
    let (counted, not_run) = (names(&found.counted), names(&found.not_run));
    let skipped = names(&found.skipped);
    let criterion = &found.criterion;
    let of_carriers = match (not_run.is_empty(), skipped.is_empty()) {
        (false, true) => format!("there is no result of {not_run}, which does"),
        (true, _) => format!("{skipped}, which does, was skipped"),
        (false, false) => format!(
            "there is no result of {not_run}, which does, and {skipped}, which does too, was skipped"
        ),
    };
    Diagnostic {
        code: FROM_OTHER_TESTS.to_owned(),
        message: format!(
            "{criterion}: the result comes from {counted}, which carries no tag of the \
             criterion, and {of_carriers}"
        ),
        context: BTreeMap::from([
            ("criterion".to_owned(), criterion.clone()),
            ("tests".to_owned(), counted),
            ("not_run".to_owned(), not_run),
            ("skipped".to_owned(), skipped),
        ]),
    }
}

/// An inspection made in the consumer cannot answer for a declared external
/// suite. Use only the inspection of its pinned source for this audit.
#[implements("FR-032-AC-65", "FR-032-AC-67")]
fn pin_external_inspections(
    store: &mut serde_json::Value,
    external: &external::Suites,
    checked: BTreeSet<String>,
    external_injections: Vec<MockInjection>,
) -> Result<(), String> {
    let mut suites: Vec<String> = list(store, "mock_inspection_suites")?;
    suites.retain(|suite| !external.contains_key(suite));
    suites.extend(checked);
    let mut injections: Vec<MockInjection> = list(store, "injections")?;
    injections.retain(|injection| !external.contains_key(injection.suite.as_str()));
    injections.extend(external_injections);
    let mut uninspected: Vec<SuiteUninspected> = list(store, "uninspected_tests")?;
    uninspected.retain(|entry| !external.contains_key(entry.suite.as_str()));
    if let Some(store) = store.as_object_mut() {
        store.insert(
            "mock_inspection_suites".to_owned(),
            serde_json::json!(suites),
        );
        store.insert("injections".to_owned(), serde_json::json!(injections));
        store.insert(
            "uninspected_tests".to_owned(),
            serde_json::json!(uninspected),
        );
    }
    Ok(())
}

/// The current bindings and inspections used to decide whether an image
/// result counts for a criterion without a source test.
pub struct MatrixImageResults<'a> {
    runs: BTreeMap<&'a SuiteId, &'a RunRecord>,
    bindings: Vec<Binding>,
    uninspected: Vec<SuiteUninspected>,
}

impl MatrixImageResults<'_> {
    /// Whether the matrix counts this result as image evidence for `criterion`.
    /// A counted failure is stale evidence. Other criteria or checks can
    /// still keep the matrix row from being healthy.
    #[implements("FR-300-AC-6")]
    #[must_use]
    pub fn counts(&self, suite: &SuiteId, entry: &RunEntry, criterion: &str) -> bool {
        let Some(run) = self.runs.get(suite) else {
            return false;
        };
        if entry.outcome == RunOutcome::Skip || !run.entries.contains(entry) {
            return false;
        }
        let reason = self
            .uninspected
            .iter()
            .find(|inspection| &inspection.suite == suite)
            .and_then(|inspection| {
                inspection
                    .tests
                    .iter()
                    .find(|test| test.symbol == entry.symbol)
            })
            .map(|test| test.reason);
        is_exempt_image(run, &entry.symbol, reason)
            && self.bindings.iter().any(|binding| {
                &binding.suite == suite
                    && binding.obligation.as_str() == criterion
                    && binding.holds(
                        entry.symbol.as_str(),
                        entry.path.as_deref(),
                        entry.outcome,
                        entry.trace_ids.as_deref(),
                    )
            })
    }
}

/// Prepare the default matrix's image-result decision from the same run and
/// ownership ledger snapshot as the auditor. Read it with
/// [`quoin_evidence::store::audit_runs`] and report skipped files separately.
/// This function does not reopen the run records.
///
/// # Errors
///
/// Returns an error if the coverage payload is malformed or the suite registry
/// or inspection store cannot be read.
#[implements("FR-300-AC-6")]
pub fn matrix_image_results<'a>(
    repo: &str,
    coverage: &serde_json::Value,
    audited: &'a AuditRuns,
    mut bindings: Vec<Binding>,
) -> Result<MatrixImageResults<'a>, String> {
    let source = DiskEvidence::new(Path::new(repo));
    let declared = declared_suites(&source).map_err(|error| error.to_string())?;
    let runs: Vec<_> = audited
        .newest
        .iter()
        .filter(|run| declared.contains(&run.suite))
        .cloned()
        .collect();
    bindings.retain(|binding| declared.contains(&binding.suite));
    let inspections =
        mock_inspection_input(&source, &runs, &bindings).map_err(|error| error.to_string())?;
    let mut store = serde_json::json!({
        "bindings": bindings,
        "runs": runs,
        "mock_inspection_suites": inspections.suites,
        "injections": inspections.injections,
        "uninspected_tests": inspections.uninspected,
    });
    count_stored(&mut store, coverage, repo, true)?;
    Ok(MatrixImageResults {
        runs: audited
            .newest
            .iter()
            .filter(|run| {
                declared.contains(&run.suite)
                    && run.measured_suite.is_none()
                    && !is_session_run(run)
            })
            .map(|run| (&run.suite, run))
            .collect(),
        bindings: list(&store, "bindings")?,
        uninspected: list(&store, "uninspected_tests")?,
    })
}

/// Add in-memory matrix bindings for criterion ids carried by the results of retained
/// runs that did not pass. An added test has no stored origin; one that is already bound
/// keeps its own.
///
/// A pass adds nothing: it binds through the stored graph alone, which is what the
/// audit reads, so a run record edited from `fail` to `pass` is covered in neither. A
/// session supports only by a pass.
#[implements("FR-115-AC-26")]
fn trace_bindings<'a>(
    mut bindings: Vec<Binding>,
    runs: impl Iterator<Item = &'a RunRecord>,
    known: &BTreeSet<String>,
) -> Vec<Binding> {
    for run in runs.filter(|run| !is_session_run(run)) {
        let unpassed = run.entries.iter();
        for entry in unpassed.filter(|entry| entry.outcome != RunOutcome::Pass) {
            for obligation in entry.trace_ids.iter().flatten() {
                if !known.contains(obligation.as_str()) {
                    continue;
                }
                // A clean scan's binding names no test and stands without one.
                let binding = bindings.iter_mut().find(|binding| {
                    binding.obligation.as_str() == obligation
                        && binding.suite == run.suite
                        && !binding.symbols.is_empty()
                });
                if let Some(binding) = binding {
                    binding.add_stated(&entry.symbol, run);
                } else {
                    let mut binding = Binding {
                        obligation: ObligationId::new(obligation),
                        suite: run.suite.clone(),
                        symbols: Vec::new(),
                        origins: BTreeMap::new(),
                        files: BTreeMap::new(),
                        skip_marked: BTreeSet::new(),
                        lineage: None,
                    };
                    binding.add_stated(&entry.symbol, run);
                    bindings.push(binding);
                }
            }
        }
    }
    bindings.sort_by(|left, right| {
        left.obligation
            .cmp(&right.obligation)
            .then_with(|| left.suite.cmp(&right.suite))
    });
    bindings
}

/// The tests that no binding holds because their passing result does not say which test
/// of the name ran, so the criterion they may belong to is listed with the reason.
#[implements("FR-030-AC-57")]
fn open_tests<'a>(
    bindings: &[Binding],
    runs: impl Iterator<Item = &'a RunRecord>,
    source: &SourceState,
    known: &BTreeSet<String>,
) -> Vec<UnbackedTest> {
    let mut open = BTreeSet::new();
    for run in runs.filter(|run| !is_session_run(run)) {
        let passed = run.entries.iter();
        for entry in passed.filter(|entry| entry.outcome == RunOutcome::Pass) {
            for criterion in source.open_criteria(entry) {
                let is_bound = bindings.iter().any(|binding| {
                    binding.obligation.as_str() == criterion
                        && binding.suite == run.suite
                        && binding.symbols.contains(&entry.symbol)
                });
                if known.contains(criterion) && !is_bound {
                    open.insert(UnbackedTest {
                        obligation: criterion.to_owned(),
                        suite: run.suite.as_str().to_owned(),
                        symbol: entry.symbol.as_str().to_owned(),
                        reason: UnbackedReason::SeveralTests,
                        failed: false,
                        skipped: false,
                        unread: String::new(),
                        candidates: source.candidates(entry.symbol.as_str()),
                    });
                }
            }
        }
    }
    open.into_iter().collect()
}

/// Take the store's run history and name, in each failing entry's trace ids,
/// the obligations a passing one would bind; `null` when the store served none.
/// With it, the tests of those failures that the source held and holds no more.
#[implements("FR-032-AC-29", "FR-032-AC-61")]
fn resolved_history(
    store: &mut serde_json::Value,
    coverage: &serde_json::Value,
    repo: &str,
    external: &external::Suites,
) -> Result<(serde_json::Value, Vec<RunRecord>, BTreeSet<GoneTest>), String> {
    let Some(history) = store
        .as_object_mut()
        .and_then(|store| store.remove("run_history"))
    else {
        return Ok((serde_json::Value::Null, Vec::new(), BTreeSet::new()));
    };
    let malformed = |error| format!("the audit's run history inputs are malformed: {error}");
    let mut history: Vec<RunRecord> = serde_json::from_value(history).map_err(malformed)?;
    let obligations: Vec<Obligation> =
        serde_json::from_value(field(coverage, "obligations")?).map_err(malformed)?;
    let matrix: Vec<CoverageMatrixRequirement> = list(coverage, "coverage_matrix")?;
    let external_bindings: Vec<Binding> = list(store, "bindings")?;
    let source = source_state(coverage, repo)?;
    let join = ObligationJoin::new(&obligations, &matrix, &source);
    let mut gone = BTreeSet::new();
    // The files that a failed test has left, as its suite and name.
    let mut left = BTreeSet::new();
    for run in history
        .iter_mut()
        .filter(|run| !external.contains_key(run.suite.as_str()))
    {
        for entry in &mut run.entries {
            entry.path = source.path_of(entry);
            let is_failure = matches!(entry.outcome, RunOutcome::Fail | RunOutcome::Error);
            if !is_failure || entry.found_in_source.is_none() {
                continue;
            }
            match source.failed_test(entry.symbol.as_str(), entry.path.as_deref()) {
                FailedTest::Gone => {
                    gone.insert(GoneTest {
                        suite: run.suite.clone(),
                        symbol: entry.symbol.clone(),
                    });
                }
                FailedTest::Left => {
                    let file = entry.path.clone();
                    left.insert((run.suite.clone(), entry.symbol.clone(), file));
                }
                FailedTest::Held => {}
            }
        }
    }
    let mut listed = ended_without_a_file(&history);
    let file_names = end_left_failures(&mut history, &left, Path::new(repo));
    for run in history.iter_mut().chain(&mut listed) {
        if let Some(declaration) = external.get(run.suite.as_str()) {
            let pinned = parse_timestamp(&run.timestamp) == parse_timestamp(&declaration.run);
            let bindings: Vec<_> = external_bindings
                .iter()
                .filter(|binding| binding.suite == run.suite && pinned)
                .collect();
            for entry in &mut run.entries {
                let ids: BTreeSet<_> = bindings
                    .iter()
                    .filter(|binding| {
                        binding.holds(
                            entry.symbol.as_str(),
                            entry.path.as_deref(),
                            entry.outcome,
                            entry.trace_ids.as_deref(),
                        )
                    })
                    .map(|binding| binding.obligation.as_str().to_owned())
                    .collect();
                entry.trace_ids = Some(ids.into_iter().collect());
                entry.found_in_source = None;
            }
            continue;
        }
        for entry in run
            .entries
            .iter_mut()
            .filter(|entry| entry.outcome != RunOutcome::Pass)
        {
            let named = join.obligations_of(entry).into_iter().map(str::to_owned);
            let mut named: BTreeSet<String> = named.collect();
            // The criteria that the test carried then: removing the tag or the test
            // since ends no failure without a word.
            named.extend(entry.found_in_source.iter().flatten().cloned());
            entry.trace_ids = Some(named.into_iter().collect());
        }
    }
    // Added last, so that they are given no criterion and are never listed.
    for (run, entry) in file_names {
        if let Some(run) = history.get_mut(run) {
            run.entries.push(entry);
        }
    }
    let history = serde_json::to_value(history).map_err(malformed)?;
    Ok((history, listed, gone))
}

/// The failures that a later pass naming no file does not end while the history names
/// several files for the test, as their runs. Where such a failure ends because the
/// test has left a file, the records cannot tell a removed test from a moved one, so
/// the failure has no effect and stays listed.
#[implements("FR-032-AC-25")]
fn ended_without_a_file(history: &[RunRecord]) -> Vec<RunRecord> {
    let mut files = BTreeMap::<_, BTreeSet<&String>>::new();
    let mut passed = BTreeMap::new();
    for run in history {
        let at = parse_timestamp(&run.timestamp);
        for entry in &run.entries {
            let test = (&run.suite, &entry.symbol);
            if entry.outcome != RunOutcome::Skip {
                files.entry(test).or_default().extend(&entry.path);
            }
            if entry.outcome == RunOutcome::Pass {
                let last = passed.entry((test, entry.path.as_ref())).or_insert(at);
                *last = (*last).max(at);
            }
        }
    }
    let runs = history.iter().filter_map(|run| {
        let at = parse_timestamp(&run.timestamp);
        let is_listed = |entry: &&RunEntry| {
            let test = (&run.suite, &entry.symbol);
            let is_later = |path| passed.get(&(test, path)).is_some_and(|pass| *pass > at);
            let own = entry.path.as_ref();
            matches!(entry.outcome, RunOutcome::Fail | RunOutcome::Error)
                && files.get(&test).is_some_and(|files| files.len() > 1)
                && is_later(None)
                && !(own.is_some_and(|path| !is_unclear_path(path)) && is_later(own))
        };
        let entries: Vec<RunEntry> = run.entries.iter().filter(is_listed).cloned().collect();
        (!entries.is_empty()).then(|| RunRecord {
            entries,
            ..run.clone()
        })
    });
    runs.collect()
}

/// A file that a failed test has left no longer tells it from a namesake: a later
/// pass of the name ends its failure, however many files hold the name, and a
/// failure of that file that no pass has ended is read as naming none. A pass
/// keeps its file, so it does not end the failure of a namesake in another one.
///
/// The history still names a left file that had a result beside another file of the
/// name in one run, or that is deleted from the repository at `root`: of each of its
/// failures, the result is an entry with that file and no criterion, with the
/// position of its run. Without it a pass that names no file could end the failure
/// in the other file. A file that is kept and never shared a run is where the test
/// moved from.
#[implements("FR-032-AC-25", "FR-032-AC-61")]
fn end_left_failures(
    history: &mut [RunRecord],
    left: &BTreeSet<(SuiteId, SymbolId, Option<String>)>,
    root: &Path,
) -> Vec<(usize, RunEntry)> {
    let mut passed = BTreeMap::new();
    for run in history.iter() {
        let at = parse_timestamp(&run.timestamp);
        let entries = run.entries.iter();
        for entry in entries.filter(|entry| entry.outcome == RunOutcome::Pass) {
            let last = passed
                .entry((run.suite.clone(), entry.symbol.clone()))
                .or_insert(at);
            *last = (*last).max(at);
        }
    }
    let mut beside = BTreeSet::new();
    for run in history.iter() {
        let mut files = BTreeMap::<&SymbolId, BTreeSet<&String>>::new();
        for entry in &run.entries {
            if entry.outcome != RunOutcome::Skip {
                files.entry(&entry.symbol).or_default().extend(&entry.path);
            }
        }
        for (symbol, files) in files.into_iter().filter(|(_, files)| files.len() > 1) {
            let keys = files.into_iter().cloned();
            beside.extend(keys.map(|file| (run.suite.clone(), symbol.clone(), Some(file))));
        }
    }
    let mut file_names = Vec::new();
    for (index, run) in history.iter_mut().enumerate() {
        let at = parse_timestamp(&run.timestamp);
        let suite = run.suite.clone();
        run.entries.retain_mut(|entry| {
            let key = (suite.clone(), entry.symbol.clone(), entry.path.clone());
            if !left.contains(&key) {
                return true;
            }
            let is_failure = matches!(entry.outcome, RunOutcome::Fail | RunOutcome::Error);
            let is_beside = beside.contains(&key);
            let ended = passed.get(&(key.0, key.1)).is_some_and(|pass| *pass > at);
            if is_failure {
                let file = entry.path.take();
                let is_named = |file: &String| is_beside || !root.join(file).is_file();
                if file.as_ref().is_some_and(is_named) {
                    let name = RunEntry {
                        path: file,
                        trace_ids: Some(Vec::new()),
                        ..RunEntry::new(entry.symbol.as_str(), entry.outcome)
                    };
                    file_names.push((index, name));
                }
            }
            !(is_failure && ended)
        });
    }
    file_names
}

/// Name the records dated ahead of the clock.
#[implements("FR-030-AC-77")]
fn dated_ahead_records(records: &[String]) -> Option<Diagnostic> {
    (!records.is_empty()).then(|| Diagnostic {
        code: "record-dated-ahead".to_owned(),
        message: format!(
            "a record is dated more than {CLOCK_SKEW_MINUTES} minutes ahead of this clock, so this audit orders it with nothing and calls no criterion healthy; check the clock of the machine that wrote it and delete the record: {}",
            records.join(", ")
        ),
        context: BTreeMap::from([("records".to_owned(), records.join(", "))]),
    })
}

/// Name the run records that cannot be read (FR-032-AC-62).
#[implements("FR-032-AC-62")]
fn unreadable_run_records(records: &[String]) -> Option<Diagnostic> {
    (!records.is_empty()).then(|| Diagnostic {
        code: "run-record-unreadable".to_owned(),
        message: format!(
            "a run record, or the files that gc kept of the tests of a suite, cannot be read, so this audit calls no criterion healthy: {}",
            records.join(", ")
        ),
        context: BTreeMap::from([("records".to_owned(), records.join(", "))]),
    })
}

/// Empty the run history of a request it would push over the auditor's limit,
/// and say so. The history only adds information, so it never costs the audit.
#[implements("FR-032-AC-31")]
fn drop_oversized_history(
    request: &mut serde_json::Value,
    limit: Option<usize>,
) -> Result<Option<Diagnostic>, String> {
    let limit = limit.unwrap_or(MAX_AUDITOR_REQUEST_BYTES);
    if request_size(request).map_err(|error| error.to_string())? <= limit {
        return Ok(None);
    }
    let history = request.pointer_mut("/input/runHistory");
    let Some(history) = history.filter(|history| !history.is_null()) else {
        return Ok(None);
    };
    *history = serde_json::json!([]);
    if let Some(listed) = request.pointer_mut("/input/listedHistory") {
        *listed = serde_json::json!([]);
    }
    if let Some(input) = request
        .get_mut("input")
        .and_then(serde_json::Value::as_object_mut)
    {
        input.insert("historyLeftOut".to_owned(), true.into());
    }
    Ok(Some(Diagnostic {
        code: "run-history-left-out".to_owned(),
        message: "the run history does not fit the audit request, so this audit names no \
                  recorded failure and calls no criterion healthy"
            .to_owned(),
        context: BTreeMap::from([("limit_bytes".to_owned(), limit.to_string())]),
    }))
}

/// The source's tests and their tags, from a `quire.coverage` or
/// `quire.design_matrix` payload.
fn source_state(coverage: &serde_json::Value, repo: &str) -> Result<SourceState, String> {
    let matrix: Vec<CoverageMatrixRequirement> = list(coverage, "coverage_matrix")?;
    let tests: Vec<CoverageMatrixBinder> = list(coverage, "source_symbols")?;
    let unread: Vec<UnreadableSource> = list(coverage, "unreadable_sources")?;
    let mut state = SourceState::scanned(&matrix, &tests, &unread);
    state.set_root(Path::new(repo));
    for obligation in list::<serde_json::Value>(coverage, "obligations")? {
        let cases = obligation.get("target_ids").and_then(|ids| ids.as_array());
        let cases = cases.into_iter().flatten().filter_map(|id| id.as_str());
        if let Some(id) = obligation.get("id").and_then(|id| id.as_str()) {
            cases.for_each(|case| state.add_case(id, case));
        }
    }
    Ok(state)
}

/// Does the diagnostic name a document or a source file that was not read?
#[implements("FR-029-AC-37")]
fn names_unread_input(diagnostic: &Diagnostic) -> bool {
    match diagnostic.code.as_str() {
        "document-unreadable" | "source-unreadable" => true,
        // The engine refuses strict results over a minified file, which it only warns about.
        "source-warning" => diagnostic.message.starts_with("source-kind-not-read:"),
        _ => false,
    }
}

/// What a coverage run says about the source that it could not count or read.
#[implements("FR-029-AC-25")]
#[must_use]
pub fn source_diagnostics(coverage: &Response) -> Vec<Diagnostic> {
    let unread = unreadable_sources(&coverage.payload);
    coverage.diagnostics.iter().cloned().chain(unread).collect()
}

/// Name the source files that Quire could not read: a test in one of them looks
/// deleted, and a criterion can be healthy without it.
#[implements("FR-030-AC-49")]
#[must_use]
pub fn unreadable_sources(coverage: &serde_json::Value) -> Option<Diagnostic> {
    let files: Vec<UnreadableSource> = list(coverage, "unreadable_sources").ok()?;
    let files = first_files(files.iter().map(|file| file.path.as_str()));
    (!files.is_empty()).then(|| Diagnostic {
        code: "source-unreadable".to_owned(),
        message: format!(
            "source files that could not be read, so their tests are unknown: {files}"
        ),
        context: BTreeMap::from([("files".to_owned(), files)]),
    })
}

/// The assessment of each requirement over the suites in whose newest run a bound test
/// passed.
#[implements("FR-094-AC-6")]
fn independence_assessments(
    policy: &serde_json::Value,
    bindings: &serde_json::Value,
    runs: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    if policy.is_null() {
        return Ok(serde_json::json!([]));
    }
    let policy: IndependencePolicy = serde_json::from_value(policy.clone())
        .map_err(|error| format!("independence policy is malformed: {error}"))?;
    let bindings: Vec<Binding> = serde_json::from_value(bindings.clone())
        .map_err(|error| format!("evidence bindings are malformed: {error}"))?;
    let runs: Vec<RunRecord> = serde_json::from_value(runs.clone())
        .map_err(|error| format!("evidence runs are malformed: {error}"))?;
    let has_passed = |binding: &Binding| {
        let mut runs = runs.iter().filter(|run| run.suite == binding.suite);
        runs.any(|run| binding.has_passed(run))
    };
    let assessments = policy
        .requirements
        .iter()
        .map(|requirement| {
            let matching: Vec<Binding> = bindings
                .iter()
                .filter(|binding| binding.obligation == requirement.obligation)
                .filter(|binding| has_passed(binding))
                .cloned()
                .collect();
            assess_independence(&policy.profile, requirement, &matching)
        })
        .collect::<Vec<_>>();
    serde_json::to_value(assessments)
        .map_err(|error| format!("cannot serialize independence assessments: {error}"))
}

fn collect_ids(value: &serde_json::Value, ids: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Array(values) => {
            for value in values {
                collect_ids(value, ids);
            }
        }
        serde_json::Value::Object(object) => {
            if let Some(id) = object.get("id").and_then(serde_json::Value::as_str) {
                ids.insert(id.to_owned());
            }
            for value in object.values() {
                collect_ids(value, ids);
            }
        }
        _ => {}
    }
}

/// What a reader of `healthy` has to check outside the evidence store.
pub const HEALTHY_LIMITS: &str = "Healthy describes evidence present in this project's current \
store. Removed suites and their violations may be absent. Verify the expected suite list, source \
project, revision and collection history independently. Review deletions and check coverage end \
times before relying on this result.";

/// Audit the selected evidence and render its findings.
///
/// # Errors
///
/// Returns an error if evidence assembly or rendering fails.
#[implements("FR-283-AC-6", "FR-032-AC-63", "FR-032-AC-69", "FR-029-AC-39")]
pub fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let assembled = match assemble(arguments, &repo)? {
        Assembly::Audited(assembled) => assembled,
        Assembly::Declined(response) => return Ok(response),
    };
    let class_gate = class_gate_set(&assembled.audit_input);
    let audited = assembled.response;
    let report = audited
        .payload
        .get("report")
        .ok_or_else(|| "auditor.audit did not return report".to_owned())?;
    let reported = report
        .get("findings")
        .ok_or_else(|| "auditor.audit did not return findings".to_owned())?;
    let unevaluated = report
        .get("unevaluated")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);
    let findings = reported.as_array().map_or(0, Vec::len);
    let not_seen: Vec<&str> = assembled
        .requirements_not_seen
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    let not_audited = &assembled.criteria_not_audited;
    let messages = |is_named: fn(&Diagnostic) -> bool| -> Vec<&str> {
        let named = audited.diagnostics.iter().filter(|one| is_named(one));
        named.map(|one| one.message.as_str()).collect()
    };
    let unread = messages(names_unread_input);
    let ambiguous = messages(|one| one.code == "requirement-ambiguous");
    let others = messages(|one| one.code == FROM_OTHER_TESTS);
    let skipped = messages(|one| one.code == SKIPPED_BESIDE);
    let rendered = if arguments.get_flag("json") {
        let mut output = json_report(
            report,
            reported,
            audited
                .payload
                .get("independence")
                .unwrap_or(&serde_json::Value::Null),
            &assembled.store_inputs,
        );
        if let (Some(output), false) = (output.as_object_mut(), not_seen.is_empty()) {
            output.insert("requirementsNotSeen".to_owned(), not_seen.clone().into());
        }
        if let (Some(output), false) = (output.as_object_mut(), not_audited.is_empty()) {
            output.insert(
                "criteriaNotAudited".to_owned(),
                serde_json::json!(not_audited),
            );
        }
        if let (Some(output), false) = (output.as_object_mut(), unread.is_empty()) {
            output.insert("unreadInputs".to_owned(), unread.clone().into());
        }
        if let (Some(output), false) = (output.as_object_mut(), ambiguous.is_empty()) {
            output.insert("ambiguousRequirements".to_owned(), ambiguous.clone().into());
        }
        if let (Some(output), false) = (output.as_object_mut(), others.is_empty()) {
            output.insert("resultsOfOtherTests".to_owned(), others.clone().into());
        }
        if let (Some(output), false) = (output.as_object_mut(), skipped.is_empty()) {
            output.insert("taggedTestsSkipped".to_owned(), skipped.clone().into());
        }
        serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
    } else {
        let saw_all = not_seen.is_empty()
            && not_audited.is_empty()
            && unread.is_empty()
            && ambiguous.is_empty()
            && others.is_empty()
            && skipped.is_empty();
        let mut rendered = render_text(report, reported, saw_all)?;
        if !not_seen.is_empty() {
            rendered.push_str("\n\nRequirements that this audit did not see:\n- ");
            rendered.push_str(&not_seen.join("\n- "));
        }
        if let Some(note) = &assembled.criteria_note {
            rendered.push_str("\n\nCriteria that this audit did not judge:\n- ");
            rendered.push_str(&note.message);
        }
        if !unread.is_empty() {
            rendered.push_str("\n\nInputs that this audit did not read:\n- ");
            rendered.push_str(&unread.join("\n- "));
        }
        if !ambiguous.is_empty() {
            rendered
                .push_str("\n\nRequirements that this audit cannot tell apart or read whole:\n- ");
            rendered.push_str(&ambiguous.join("\n- "));
        }
        if !others.is_empty() {
            rendered.push_str("\n\nResults of tests that do not carry the criterion's tag:\n- ");
            rendered.push_str(&others.join("\n- "));
        }
        if !skipped.is_empty() {
            rendered.push_str("\n\nTests with the criterion's tag that were skipped:\n- ");
            rendered.push_str(&skipped.join("\n- "));
        }
        rendered.push_str(&render_security_tests(&security_test_records(
            &assembled.store_inputs,
        )));
        let _ = write!(rendered, "\n\n{HEALTHY_LIMITS}");
        rendered
    };
    let unread_input = !unread.is_empty() || !ambiguous.is_empty();
    Ok(Response {
        payload: serde_json::json!({ "rendered": rendered }),
        diagnostics: audited.diagnostics,
        outcome: if (arguments.get_flag("strict")
            && (findings > 0 || unevaluated > 0 || !not_seen.is_empty() || unread_input))
            || (class_gate && class_findings(reported) > 0)
        {
            Outcome::Partial
        } else {
            audited.outcome
        },
    })
}

#[implements("FR-278-AC-4", "FR-032-AC-32")]
fn json_report(
    report: &serde_json::Value,
    findings: &serde_json::Value,
    independence: &serde_json::Value,
    store_inputs: &serde_json::Value,
) -> serde_json::Value {
    let mut output = serde_json::json!({
        "findings": findings,
        "healthy": report.get("healthy"),
        "unevaluated": report.get("unevaluated"),
        "independence": independence,
        "securityTests": security_test_records(store_inputs),
        "healthyLimits": HEALTHY_LIMITS,
    });
    if let (Some(output), Some(sources)) =
        (output.as_object_mut(), store_inputs.get("external_sources"))
    {
        output.insert("externalSources".to_owned(), sources.clone());
    }
    // Present only when a failure stands (FR-032-AC-27), when the run history
    // did not fit the request (FR-032-AC-31), when the source no longer backs a
    // stored test (FR-032-AC-32), or when the store holds a monitoring session
    // (FR-280-AC-24).
    for name in [
        "recordedFailures",
        "recordedFailuresOmitted",
        "unbackedTests",
        "monitoringSessions",
        "monitoringSeries",
    ] {
        if let (Some(object), Some(member)) = (output.as_object_mut(), report.get(name)) {
            object.insert(name.to_owned(), member.clone());
        }
    }
    // Present only under `--class-policy` (FR-160-AC-1).
    if let (Some(object), Some(class)) = (output.as_object_mut(), report.get("classReport")) {
        object.insert("classReport".to_owned(), class.clone());
        object.insert(
            "unclassified".to_owned(),
            serde_json::json!(unassigned(class)),
        );
        object.insert(
            "classIndependence".to_owned(),
            report.get("classIndependence").cloned().unwrap_or_default(),
        );
    }
    output
}

#[implements("FR-278-AC-4")]
fn security_test_records(store_inputs: &serde_json::Value) -> Vec<serde_json::Value> {
    store_inputs
        .get("scans")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|scan| scan.get("securityTest").is_some_and(|test| !test.is_null()))
        .map(|scan| {
            serde_json::json!({
                "suite": scan.get("suite"),
                "tool": scan.get("tool"),
                "timestamp": scan.get("timestamp"),
                "securityTest": scan.get("securityTest"),
                "findings": scan.get("findings"),
            })
        })
        .collect()
}

#[implements("FR-278-AC-4")]
fn render_security_tests(records: &[serde_json::Value]) -> String {
    if records.is_empty() {
        return String::new();
    }
    let mut rendered = String::from("\nSecurity testing evidence:\n");
    for record in records {
        let suite = record
            .get("suite")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown suite");
        let Some(test) = record.get("securityTest") else {
            continue;
        };
        let kind = test
            .get("testType")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        // Writing to a string cannot fail.
        let _ = writeln!(rendered, "- {suite}: {kind}\n  {test}");
    }
    rendered
}

/// Whether the class policy the audit ran under asks for class findings to
/// gate (FR-160). A policy that does not say so reports and gates nothing.
#[must_use]
pub fn class_gate_set(audit_input: &serde_json::Value) -> bool {
    audit_input
        .get("classPolicy")
        .and_then(|policy| policy.get("gate"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// How many findings a class policy caused: those naming a `class`.
fn class_findings(findings: &serde_json::Value) -> usize {
    findings
        .as_array()
        .into_iter()
        .flatten()
        .filter(|finding| finding.get("class").is_some())
        .count()
}

fn policy(
    path: Option<&str>,
    obligations: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let Some(path) = path else {
        return Ok(serde_json::Value::Null);
    };
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    let known_obligations = obligations
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(serde_json::Value::as_str))
        .collect::<Vec<_>>();
    let parsed = invoke(
        "evidence.parse_policy",
        &serde_json::json!({ "text": text, "known_obligations": known_obligations }),
    )?;
    if !parsed.outcome.carries_payload() {
        return Err("independence policy was refused".to_owned());
    }
    field(&parsed.payload, "policy")
}

/// Hand the auditor the class policy and the three coverage facts it joins it
/// to (FR-160). The file is read as written: validating it against the report's
/// vocabulary and the catalog is the auditor's refusal to make, not this
/// adapter's.
fn add_class_inputs(
    input: &mut serde_json::Value,
    path: &str,
    coverage: &serde_json::Value,
) -> Result<(), String> {
    let policy = load_class_policy(path)?;
    let members = [
        ("classPolicy", Some(&policy)),
        ("carriedVocabulary", coverage.get("carried_vocabulary")),
        ("coverageMatrix", coverage.get("coverage_matrix")),
    ];
    if let Some(object) = input.as_object_mut() {
        for (name, value) in members {
            if let Some(value) = value {
                object.insert(name.to_owned(), value.clone());
            }
        }
    }
    Ok(())
}

/// Read the same strict YAML/JSON class policy used by the auditor adapter.
///
/// # Errors
///
/// Returns an error if the policy file is unreadable or has invalid YAML or JSON.
pub fn load_class_policy(path: &str) -> Result<serde_json::Value, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    quoin_yaml::from_str_without_aliases(&text)
        .map_err(|error| format!("{path} is not valid YAML or JSON: {error}"))
}

fn mutation_floor(entries: &[String]) -> Result<serde_json::Value, String> {
    if entries.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    let mut floor = serde_json::Map::new();
    for entry in entries {
        let Some((criticality, raw)) = entry.split_once('=') else {
            return Err(format!(
                "--mutation-floor expects <criticality>=<score>, got '{entry}'. Example: --mutation-floor P0=0.8"
            ));
        };
        let score = raw.parse::<f64>().map_err(|_| format!("--mutation-floor expects <criticality>=<score>, got '{entry}'. Example: --mutation-floor P0=0.8"))?;
        if criticality.is_empty() || !(0.0..=1.0).contains(&score) {
            return Err(format!(
                "--mutation-floor score must be a ratio in [0, 1], got '{raw}'. 80% is 0.8, not 80."
            ));
        }
        floor.insert(criticality.to_owned(), serde_json::json!(score));
    }
    Ok(serde_json::Value::Object(floor))
}

fn values(arguments: &ArgMatches, name: &str) -> Vec<String> {
    arguments
        .get_many::<String>(name)
        .map_or_else(Vec::new, |values| values.cloned().collect())
}

fn field(value: &serde_json::Value, name: &str) -> Result<serde_json::Value, String> {
    value
        .get(name)
        .cloned()
        .ok_or_else(|| format!("core response did not return {name}"))
}

/// A list member of a core payload, empty when the payload leaves it out.
///
/// # Errors
///
/// Returns an error if the member is not a list of `T`.
pub fn list<T: serde::de::DeserializeOwned>(
    value: &serde_json::Value,
    name: &str,
) -> Result<Vec<T>, String> {
    let Some(list) = value.get(name) else {
        return Ok(Vec::new());
    };
    serde_json::from_value(list.clone())
        .map_err(|error| format!("core response {name} is malformed: {error}"))
}

/// The rows of the recorded failures. An open violation of a monitoring session is
/// listed with the sessions, so it is not among them (FR-032-AC-52).
#[implements("FR-032-AC-27", "FR-032-AC-52")]
fn failure_rows(
    report: &serde_json::Value,
    sessions: &[SessionReport],
) -> Result<Vec<String>, String> {
    let failures: Vec<RecordedFailure> = list(report, "recordedFailures")?;
    let is_session = |failure: &RecordedFailure| {
        sessions
            .iter()
            .any(|session| session.suite == failure.suite && session.timestamp == failure.timestamp)
    };
    let mut rows: Vec<String> = failures
        .iter()
        .filter(|failure| !is_session(failure))
        .map(|failure| format!("- {}: {failure}", failure.obligation))
        .collect();
    let omitted = report.get("recordedFailuresOmitted");
    rows.extend(omitted.and_then(serde_json::Value::as_str).map(|code| {
        format!("- not listed: the run history does not fit the audit request ({code})")
    }));
    Ok(rows)
}

/// What the first line of the text says of the monitoring when nothing else is
/// reported. A pause is no loss and has its own sentence.
#[implements("FR-280-AC-64")]
fn of_series(series: &[SeriesReport]) -> String {
    let of = |is_so: fn(&SeriesReport) -> bool| {
        let found = series.iter().filter(|series| is_so(series));
        found
            .map(|series| series.obligation.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    let impaired = of(SeriesReport::is_impaired);
    let paused = of(|series| !series.pauses.is_empty());
    let mut text = if impaired == 0 {
        "nothing to report".to_owned()
    } else {
        format!(
            "no finding. The monitoring of {impaired} of them lost events or had a violation: see below"
        )
    };
    if paused > 0 {
        let _ = write!(
            text,
            ". The source of {paused} of them paused without losing an event"
        );
    }
    text
}

/// The text of a member, empty when it has none.
fn member<'a>(value: &'a serde_json::Value, name: &str) -> &'a str {
    let found = value.get(name).and_then(serde_json::Value::as_str);
    found.unwrap_or("")
}

/// `saw_all` says whether the audit saw every criterion that the documents state.
#[implements(
    "FR-032-AC-27",
    "FR-032-AC-32",
    "FR-280-AC-24",
    "FR-280-AC-64",
    "FR-280-AC-66",
    "FR-283-AC-10"
)]
fn render_text(
    report: &serde_json::Value,
    reported: &serde_json::Value,
    saw_all: bool,
) -> Result<String, String> {
    let mut lines = Vec::new();
    let findings = reported
        .as_array()
        .ok_or_else(|| "auditor.audit did not return findings".to_owned())?;
    let unevaluated = report
        .get("unevaluated")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "auditor.audit did not return unevaluated checks".to_owned())?;
    let sessions: Vec<SessionReport> = list(report, "monitoringSessions")?;
    let series: Vec<SeriesReport> = list(report, "monitoringSeries")?;
    let mut listed = failure_rows(report, &sessions)?;
    let unbacked: Vec<UnbackedTest> = list(report, "unbackedTests")?;
    let has_rows = !(findings.is_empty()
        && unevaluated.is_empty()
        && listed.is_empty()
        && unbacked.is_empty());
    if !has_rows && saw_all {
        let healthy = report.get("healthy").and_then(serde_json::Value::as_array);
        lines.push(format!(
            "{} obligation(s) with healthy evidence; {}",
            healthy.map_or(0, Vec::len),
            of_series(&series)
        ));
    } else {
        for finding in findings {
            lines.push(format!(
                "[{}] {}: {}",
                member(finding, "severity"),
                member(finding, "kind"),
                member(finding, "summary")
            ));
        }
        for check in unevaluated {
            lines.push(format!(
                "[not-evaluated] {}: {}: {}",
                member(check, "check"),
                member(check, "obligation"),
                member(check, "reason")
            ));
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!(
            "{} finding(s), {} check(s) not evaluated, {} healthy",
            findings.len(),
            unevaluated.len(),
            report
                .get("healthy")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len),
        ));
    }
    if !listed.is_empty() {
        lines.push(String::new());
        lines.push("Recorded failures:".to_owned());
        lines.append(&mut listed);
    }
    if !unbacked.is_empty() {
        lines.push(String::new());
        lines.push("Stored tests that the source no longer backs:".to_owned());
        for test in &unbacked {
            lines.push(format!("- {}: {test}", test.obligation));
        }
    }
    if !sessions.is_empty() {
        lines.push(String::new());
        lines.push("Monitoring sessions:".to_owned());
        lines.extend(
            sessions
                .iter()
                .map(|session| format!("- {}", session.line())),
        );
        for series in &series {
            lines.push(format!("- {}", series.lines().join("\n")));
        }
    }
    if let Some(class) = report.get("classReport") {
        lines.push(String::new());
        lines.push("class".to_owned());
        lines.extend(class_rows(class));
        lines.push(format!("{} obligation(s) unclassified", unassigned(class)));
    }
    Ok(lines.join("\n"))
}

/// The ids whose requirement states no class.
fn unassigned_ids(class: &serde_json::Value) -> impl Iterator<Item = &str> {
    class
        .get("unassigned")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
}

/// How many obligations state no class.
fn unassigned(class: &serde_json::Value) -> usize {
    unassigned_ids(class).count()
}

/// The class column, one row per obligation in id order: the value as written,
/// or `unassigned` (FR-160-AC-6, FR-160-AC-11).
fn class_rows(class: &serde_json::Value) -> Vec<String> {
    let mut rows: Vec<(&str, &str)> = class
        .get("classes")
        .and_then(serde_json::Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(id, value)| Some((id.as_str(), value.as_str()?)))
        .collect();
    rows.extend(unassigned_ids(class).map(|id| (id, "unassigned")));
    rows.sort_unstable();
    rows.into_iter()
        .map(|(id, value)| format!("  {id}  {value}"))
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use ix_cli_kit::exit::Outcome;
    use ix_trace_rs::trace;
    use quoin_core::protocol::Response;

    use super::{
        Assembly, AuditOptions, HostInputs, assemble_with, assemble_with_operation, command,
        count_stored, independence_assessments, json_report, matrix_image_results, render_text,
        unreadable_sources, values,
    };

    /// Provenance: PLAT-2045.
    #[trace("NFR-011-M-2")]
    #[test]
    fn evidence_audit_uses_one_coverage_load_for_its_bundle_input() {
        let mut calls = Vec::new();
        let assembly = assemble_with_operation(
            &AuditOptions::default(),
            "/caller",
            &HostInputs::without_git(),
            "quire.coverage",
            |name, request| {
                calls.push((name.to_owned(), request.clone()));
                let payload = match name {
                    "quire.coverage" => serde_json::json!({
                        "obligations": [], "diagnostics": [], "coverage_matrix": []
                    }),
                    "evidence.audit_inputs" => serde_json::json!({
                        "bindings": [], "runs": [], "scans": [], "injections": [],
                        "mock_inspection_suites": [], "uninspected_tests": [], "vacuous_scan_suites": [],
                        "independence": []
                    }),
                    "catalog.methods" => serde_json::json!({"methods": []}),
                    "auditor.audit" => serde_json::json!({"report": {}}),
                    other => return Err(format!("unexpected operation {other}")),
                };
                Ok(Response {
                    payload,
                    diagnostics: Vec::new(),
                    outcome: Outcome::Ok,
                })
            },
        )
        .expect("audit assembly");

        assert!(matches!(assembly, Assembly::Audited(_)));
        assert_eq!(
            calls
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            [
                "quire.coverage",
                "evidence.audit_inputs",
                "catalog.methods",
                "auditor.audit"
            ]
        );
        assert_eq!(calls[0].1["scope"], "/caller");
        assert!(
            calls
                .iter()
                .all(|(name, _)| name != "quire.document_snapshot")
        );
    }

    const MODULE: &str = "name: left-out-fixture\nversion: 0.1.0\ndescription: Fixture\nartifact_types:\n  - name: FR\n    grammar_ref: iso-spec-core\n    defaults:\n      id_pattern: FR-{next:03d}\ntraceability:\n  trace_targets:\n    - name: acceptance-criterion\n      archetype: FR\n      section: Acceptance Criteria\n      id_column: ID\n  obligations:\n    - name: acceptance-criterion\n      target: acceptance-criterion\n      statement_column: Criteria\n      method_column: Verification\n";
    const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | It works. |  |\n";
    const RUN: &str = r#"{"schemaVersion":1,"suite":"SUITE-1","tool":"t 1.0.0","timestamp":"2026-12-22T00:00:00Z","entries":[{"symbol":"s","outcome":"fail","traceIds":["FR-404-AC-1"]}]}"#;

    /// A history that alone takes the request over the limit is left out, and
    /// the JSON and the text of both commands say so. One that fits leaves both
    /// without a word of it.
    #[trace("FR-032-AC-31")]
    #[test]
    fn a_history_over_the_request_limit_is_left_out_and_both_commands_say_so() {
        let repo = tempfile::tempdir().expect("a repository");
        let write = |path: &str, text: &str| {
            let path = repo.path().join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
            std::fs::write(path, text).expect("a fixture file");
        };
        write("manifest.yaml", MODULE);
        write("spec/FR-001.md", SPEC);
        write(
            "spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A00Z.json",
            RUN,
        );
        let root = repo.path().to_str().expect("a UTF-8 path").to_owned();
        let outputs = |history_limit| {
            let options = AuditOptions {
                history_limit,
                ..AuditOptions::for_modules(vec![root.clone()])
            };
            let host = HostInputs::without_git();
            let audited = match assemble_with(&options, &root, &host).expect("an audit") {
                Assembly::Audited(audited) => Some(audited),
                Assembly::Declined(_) => None,
            }
            .expect("an audited assembly");
            let report = &audited.response.payload["report"];
            let json = json_report(
                report,
                &report["findings"],
                &serde_json::Value::Null,
                &audited.store_inputs,
            );
            let text = render_text(report, &report["findings"], true).expect("audit text");
            let codes: Vec<String> = audited
                .response
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.code.clone())
                .collect();
            let matrix = match crate::matrix::build(&options, &root, &host).expect("a matrix") {
                crate::matrix::Built::Matrix(built) => Some(built.response.payload),
                crate::matrix::Built::Declined(_) => None,
            }
            .expect("a built matrix");
            let output = serde_json::from_value(matrix.clone()).expect("a matrix output");
            let markdown = quoin_assurance::matrix::render_markdown(&output, &[]);
            (json, text, codes, matrix, markdown)
        };

        let (mut json, text, codes, mut matrix, markdown) = outputs(Some(1));
        assert_eq!(codes, ["run-history-left-out"]);
        assert_eq!(json["recordedFailuresOmitted"], "run-history-left-out");
        assert!(json.get("recordedFailures").is_none());
        let audit_note = "\n\nRecorded failures:\n\
             - not listed: the run history does not fit the audit request (run-history-left-out)";
        assert!(text.ends_with(audit_note), "{text}");
        assert_eq!(matrix["recorded_failures_omitted"], "run-history-left-out");
        let matrix_note = "\nRecorded failures are not named: the run history does not fit the \
             audit request (run-history-left-out).\n";
        assert!(markdown.contains(matrix_note), "{markdown}");

        // Without the member and the note, both answers are those of the audit
        // that had the history.
        let (json_with, text_with, codes_with, matrix_with, markdown_with) = outputs(None);
        assert_eq!(codes_with.len(), 0);
        for (value, name) in [
            (&mut json, "recordedFailuresOmitted"),
            (&mut matrix, "recorded_failures_omitted"),
        ] {
            value.as_object_mut().expect("an object").remove(name);
        }
        assert_eq!((json, matrix), (json_with, matrix_with));
        assert_eq!(text.replace(audit_note, ""), text_with);
        assert_eq!(markdown.replace(matrix_note, ""), markdown_with);
    }

    /// Repeatable `--module` arguments reach the producer one by one and in the
    /// order supplied, so the catalog loader and native coverage read one array.
    #[trace("FR-032-AC-12")]
    #[test]
    fn repeatable_module_arguments_keep_their_supplied_order() {
        let matches = command()
            .try_get_matches_from([
                "audit", "--module", "/zeta", "--module", "/alpha", "--module", "/mid",
            ])
            .expect("repeatable --module parses");
        assert_eq!(values(&matches, "module"), ["/zeta", "/alpha", "/mid"]);

        let none = command()
            .try_get_matches_from(["audit"])
            .expect("--module is optional");
        assert_eq!(values(&none, "module").len(), 0);
    }

    /// The bindings and the listed tests that [`count_stored`] puts in a store
    /// payload of these bindings and runs.
    fn counted(
        bindings: &serde_json::Value,
        entries: &serde_json::Value,
        coverage: &serde_json::Value,
        with_trace_ids: bool,
    ) -> (serde_json::Value, serde_json::Value) {
        let mut store = serde_json::json!({
            "bindings": bindings,
            "runs": [{
                "schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                "timestamp": "2026-01-01T00:00:00Z", "entries": entries
            }]
        });
        count_stored(&mut store, coverage, ".", with_trace_ids).expect("the bindings are counted");
        (store["bindings"].take(), store["unbacked_tests"].take())
    }

    /// A coverage payload with the tests of `tests/a.rs`: each name, and whether
    /// it carries `FR-001-AC-1`.
    fn coverage(tests: &[(&str, bool)]) -> serde_json::Value {
        let binder = |name: &str| {
            serde_json::json!({
                "path": "tests/a.rs", "line": 1, "column": 1,
                "qualified_name": name, "kind": "test_function"
            })
        };
        let named = |tagged_only: bool| -> Vec<serde_json::Value> {
            let kept = tests.iter().filter(|(_, tagged)| *tagged || !tagged_only);
            kept.map(|(name, _)| binder(name)).collect()
        };
        serde_json::json!({
            "obligations": [{"id": "FR-001-AC-1"}],
            "source_symbols": named(false),
            "coverage_matrix": [{"document": "spec/FR-001.md", "criteria": [
                {"id": "FR-001-AC-1", "status": "tagged", "binders": named(true)}
            ]}]
        })
    }

    #[trace("FR-300-AC-6")]
    #[test]
    fn image_results_count_independently_of_an_unreadable_suite() {
        use quoin_evidence::source::DiskEvidence;
        use quoin_evidence::store::{audit_runs, write_run};
        use quoin_evidence::types::{Binding, RunRecord};
        use serde_json::json;
        use std::fs;

        let repo = tempfile::tempdir().expect("a repository");
        let evidence = repo.path().join("spec/evidence");
        let broken = evidence.join("runs/broken");
        fs::create_dir_all(&broken).expect("run directory");
        fs::write(broken.join("2026-12-22T00-00-00Z.json"), "{").expect("broken run");
        fs::write(
            evidence.join("suites.md"),
            "## Suites\n\n| ID |\n| --- |\n| unit |\n| broken |\n| runner |\n| ledger |\n",
        )
        .expect("suite registry");
        let mut source = DiskEvidence::new(repo.path());
        let image = format!("sha256:{}", "a".repeat(64));
        let make_run = |suite, tool| {
            serde_json::from_value::<RunRecord>(json!({
                "schemaVersion": 1, "suite": suite, "tool": tool,
                "timestamp": "2026-12-22T00:00:00Z", "entries": [
                    {"symbol": "image", "outcome": "pass", "config": {"image": image}},
                    {"symbol": "failed", "outcome": "fail", "config": {"image": image},
                        "traceIds": ["FR-001-AC-1"]},
                    {"symbol": "skipped", "outcome": "skip", "config": {"image": image},
                        "traceIds": ["FR-001-AC-1"]}
                ]
            }))
            .expect("run")
        };
        let lab = make_run("unit", "lab 1.0.0");
        let runner = make_run("runner", "cargo test 1.98.1");
        let invalid_ledger = make_run("ledger", "lab 1.0.0");
        for run in [&lab, &runner, &invalid_ledger] {
            write_run(&mut source, run).expect("write run");
        }
        fs::create_dir_all(evidence.join("test-files")).expect("ownership ledger directory");
        fs::write(evidence.join("test-files/ledger.json"), "{").expect("broken ownership ledger");
        let mut skipped = Vec::new();
        let runs = audit_runs(&source, &mut skipped).expect("readable runs");
        assert_eq!(
            skipped,
            [
                "runs/broken/2026-12-22T00-00-00Z.json",
                "test-files/ledger.json",
            ]
        );
        let bindings: Vec<Binding> = ["unit", "runner", "ledger"]
            .iter()
            .map(|suite| {
                serde_json::from_value(json!({
                    "obligation": "FR-001-AC-1", "suite": suite, "symbols": ["image"],
                    "origins": {"image": "absent"}
                }))
                .expect("binding")
            })
            .collect();
        let matrix = matrix_image_results(
            repo.path().to_str().expect("UTF-8 path"),
            &coverage(&[("image", false)]),
            &runs,
            bindings,
        )
        .expect("decisions for both readable suites");
        for (entry, expected) in lab.entries.iter().zip([true, true, false]) {
            assert_eq!(matrix.counts(&lab.suite, entry, "FR-001-AC-1"), expected);
            assert!(!matrix.counts(&lab.suite, entry, "FR-001-AC-2"));
        }
        for entry in &runner.entries {
            assert!(!matrix.counts(&runner.suite, entry, "FR-001-AC-1"));
        }
        for entry in &invalid_ledger.entries {
            assert!(!matrix.counts(&invalid_ledger.suite, entry, "FR-001-AC-1"));
        }
    }

    /// Only the matrix reads the trace ids of a run, and only known ones. A test
    /// that the store does not hold counts by its tag.
    #[trace("FR-115-AC-26")]
    #[test]
    fn matrix_bindings_are_derived_in_memory_from_known_run_trace_ids() {
        let none = serde_json::json!([]);
        let entries = serde_json::json!([{
            "symbol": "works", "outcome": "skip", "traceIds": ["FR-001-AC-1", "FR-999-AC-1"]
        }]);
        let tagged = coverage(&[("works", true)]);
        let bound = serde_json::json!([
            {"obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["works"]}
        ]);
        assert_eq!(
            counted(&none, &entries, &tagged, true),
            (bound, none.clone())
        );
        assert_eq!(
            counted(&none, &entries, &tagged, false),
            (none.clone(), none.clone())
        );

        let (bindings, listed) = counted(&none, &entries, &coverage(&[("works", false)]), true);
        assert_eq!(bindings, none);
        assert_eq!(listed[0]["reason"], "origin-not-recorded");

        let passed = serde_json::json!([{
            "symbol": "works", "outcome": "pass", "traceIds": ["FR-001-AC-1"]
        }]);
        assert_eq!(
            counted(&none, &passed, &tagged, true),
            (none.clone(), none.clone()),
            "a pass binds through the stored graph alone"
        );
    }

    #[trace("FR-115-AC-26")]
    #[test]
    fn matrix_trace_bindings_merge_symbols_and_preserve_lineage_and_origins() {
        let stored = serde_json::json!([{
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["generated"],
            "origins": {"generated": "absent"}, "lineage": {"actor": "recorded"}
        }]);
        let entries = serde_json::json!([
            {"symbol": "generated", "outcome": "skip", "traceIds": ["FR-001-AC-1"]},
            {"symbol": "works", "outcome": "skip", "traceIds": ["FR-001-AC-1"]}
        ]);
        let (bindings, listed) = counted(&stored, &entries, &coverage(&[("works", true)]), true);
        assert_eq!(
            bindings,
            serde_json::json!([{
                "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["generated", "works"],
                "origins": {"generated": "absent"}, "lineage": {"actor": "recorded"}
            }])
        );
        assert_eq!(listed, serde_json::json!([]));
    }

    /// The matrix adds the tests that a run names; the qualification does not see
    /// them, and it sees a stored test only while that test counts.
    #[trace("FR-204-AC-10", "FR-276-AC-20")]
    #[test]
    fn the_qualification_gets_the_counted_tests_of_the_store_only() {
        let entries = serde_json::json!([
            {"symbol": "works", "outcome": "skip", "traceIds": ["FR-001-AC-1"]}
        ]);
        let bound = serde_json::json!([{
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["works"],
            "origins": {"works": "tagged"}
        }]);
        for (stored, tests, expected) in [
            (serde_json::json!([]), &[("works", true)][..], 0),
            (bound.clone(), &[("works", true)], 1),
            (bound, &[], 0),
        ] {
            let mut store = serde_json::json!({
                "bindings": stored,
                "runs": [{"schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                    "timestamp": "2026-12-22T00:00:00Z", "entries": entries}]
            });
            count_stored(&mut store, &coverage(tests), ".", true).expect("the store is counted");
            let read = store["stored_bindings"].as_array().map(Vec::len);
            assert_eq!(read, Some(expected), "{store}");
        }
    }

    /// A clean scan's binding names no test, so a run entry of the same suite
    /// does not turn it into a binding that stands or falls with that test.
    #[trace("FR-115-AC-26")]
    #[test]
    fn a_binding_that_names_no_test_takes_no_trace_id_symbols() {
        let scan = serde_json::json!({
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": []
        });
        let entries = serde_json::json!([
            {"symbol": "works", "outcome": "skip", "traceIds": ["FR-001-AC-1"]}
        ]);
        let stored = serde_json::json!([scan]);
        let (bindings, _) = counted(&stored, &entries, &coverage(&[("works", true)]), true);
        let added = serde_json::json!({
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["works"]
        });
        assert_eq!(bindings, serde_json::json!([scan, added]));
        let (bindings, listed) = counted(&stored, &entries, &coverage(&[]), true);
        assert_eq!(bindings, serde_json::json!([scan]));
        assert_eq!(listed[0]["symbol"], "works");
    }

    /// A payload names the unreadable files, at most ten, and a test is not evaluated
    /// only beside one that may hold the criterion's tag.
    #[trace("FR-030-AC-49")]
    #[test]
    fn an_unreadable_source_file_is_named_and_withdraws_nothing() {
        let stored = serde_json::json!([{
            "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["works"],
            "origins": {"works": "tagged"}
        }]);
        let entries = serde_json::json!([{"symbol": "works", "outcome": "pass"}]);
        let mut source = coverage(&[]);
        assert!(unreadable_sources(&source).is_none());
        let (_, listed) = counted(&stored, &entries, &source, false);
        assert_eq!(listed[0]["reason"], "test-removed");

        for (file, reason) in [
            (
                serde_json::json!({"path": "tests/a.rs"}),
                "source-unreadable",
            ),
            (
                serde_json::json!({"path": "tests/a.rs", "criteria": ["FR-001-AC-1"]}),
                "source-unreadable",
            ),
            (
                serde_json::json!({"path": "tests/a.rs", "criteria": ["FR-001-AC-2"]}),
                "test-removed",
            ),
        ] {
            source["unreadable_sources"] = serde_json::json!([file]);
            let notice = unreadable_sources(&source).expect("a diagnostic");
            assert_eq!(notice.code, "source-unreadable");
            assert!(notice.message.ends_with(": tests/a.rs"));
            let (_, listed) = counted(&stored, &entries, &source, false);
            assert_eq!(listed[0]["reason"], reason, "{file}");
        }

        let files = (0..12).map(|at| serde_json::json!({"path": format!("{at}.rs")}));
        source["unreadable_sources"] = files.collect();
        let notice = unreadable_sources(&source).expect("a diagnostic");
        assert!(notice.message.ends_with(", 8.rs, 9.rs and 2 more"));
    }

    #[trace("FR-094-AC-3", "FR-094-AC-6")]
    #[test]
    fn tc_2503_independence_requirements_ignore_other_obligation_bindings() {
        let policy = serde_json::json!({
            "schemaVersion": 1,
            "profile": "AP-1",
            "requirements": [
                {"id": "IR-1", "obligation": "FR-001-AC-1", "dimensions": ["actor"], "rationale": "independent lines"},
                {"id": "IR-2", "obligation": "FR-001-AC-2", "dimensions": ["actor"], "rationale": "independent lines"}
            ]
        });
        let bindings = serde_json::json!([
            {"obligation": "FR-001-AC-1", "suite": "ac1", "symbols": ["test_a"], "lineage": {"actor": "same"}},
            {"obligation": "FR-001-AC-2", "suite": "ac2a", "symbols": ["test_b"], "lineage": {"actor": "first"}},
            {"obligation": "FR-001-AC-2", "suite": "ac2b", "symbols": ["test_c"], "lineage": {"actor": "second"}}
        ]);

        let runs = |last: &str| {
            let run = |(suite, symbol, outcome): (&str, &str, &str)| {
                serde_json::json!({
                    "schemaVersion": 1, "suite": suite, "tool": "t 1.0.0",
                    "timestamp": "2026-12-22T00:00:00Z",
                    "entries": [{"symbol": symbol, "outcome": outcome}]
                })
            };
            let runs = [
                ("ac1", "test_a", "pass"),
                ("ac2a", "test_b", "pass"),
                ("ac2b", "test_c", last),
            ];
            serde_json::Value::from_iter(runs.map(run))
        };
        let assessments =
            independence_assessments(&policy, &bindings, &runs("pass")).expect("assessments");

        assert_eq!(assessments[0]["obligation"], "FR-001-AC-1");
        assert_eq!(assessments[0]["status"], "insufficient");
        assert_eq!(assessments[1]["obligation"], "FR-001-AC-2");
        assert_eq!(assessments[1]["status"], "satisfied");

        // A skipped suite is no second line.
        let assessments =
            independence_assessments(&policy, &bindings, &runs("skip")).expect("assessments");
        assert_eq!(assessments[1]["status"], "insufficient");
    }
}
