// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The retained read-only `quoin evidence audit` adapter.

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::ops::auditor::MAX_AUDITOR_REQUEST_BYTES;
use quoin_core::ops::request_size;
use quoin_core::protocol::{Diagnostic, Response};
use quoin_evidence::ObligationId;
use quoin_evidence::independence::assess_independence;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::monitoring::{SessionReport, is_session_run};
use quoin_evidence::types::{Binding, IndependencePolicy, Outcome as RunOutcome, RunRecord};
use quoin_finding_types::RecordedFailure;
use quoin_quire_types::{CoverageMatrixRequirement, Obligation};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::{json_arg, repo_arg, required};
use crate::analysis_evidence::HostInputs;
use crate::core_runtime::invoke;

/// Define the evidence audit command.
#[must_use]
pub fn command() -> Command {
    Command::new("audit")
        .about("Audit the evidence store: staleness, vacuity")
        .arg(repo_arg())
        .arg(module_arg())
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
    /// The binding graph the audit read, as `evidence.audit_inputs` served it.
    pub bindings: serde_json::Value,
    /// The exact auditor input, used when a consumer projects another method
    /// through the FR-160 class evidence join.
    pub audit_input: serde_json::Value,
    /// The `auditor.audit` response, whose payload carries `report`.
    pub response: Response,
    /// The store's whole host input, used by the FR-153 evidence bridge.
    pub store_inputs: serde_json::Value,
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
    let mut bindings = field(&store.payload, "bindings")?;
    let runs = field(&store.payload, "runs")?;
    let untagged = untagged_criteria(&coverage.payload);
    let source_symbols = source_symbols(&coverage.payload);
    let current_binders = criterion_binders(&coverage.payload);
    bindings = without_stale_bindings(
        &bindings,
        &runs,
        &untagged,
        &source_symbols,
        &current_binders,
    )?;
    if coverage_operation == "quire.design_matrix" {
        bindings = trace_bindings(
            &bindings,
            &runs,
            &obligations,
            &untagged,
            &source_symbols,
            &current_binders,
        )?;
    }
    let independence = independence_assessments(&policy, &bindings)?;
    if let Some(payload) = store.payload.as_object_mut() {
        payload.insert("bindings".to_owned(), bindings.clone());
        payload.insert("independence".to_owned(), independence.clone());
    }
    // It reads the bindings that count, so it comes after them.
    let monitoring = monitoring_report(repo, &store.payload, host, &obligations)?;
    let history = resolved_history(
        &mut store.payload,
        &coverage.payload,
        &untagged,
        &source_symbols,
        &current_binders,
    )?;
    let scans = field(&store.payload, "scans")?;
    let mut input = serde_json::json!({
        "obligations": obligations,
        "bindings": bindings,
        "runs": runs,
        "runHistory": history,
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
    if !audited.outcome.carries_payload() {
        return Ok(Assembly::Declined(audited));
    }
    Ok(Assembly::Audited(Box::new(Audited {
        coverage: coverage.payload,
        bindings,
        audit_input: field(&request, "input")?,
        response: audited,
        store_inputs: store.payload,
    })))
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

/// Add in-memory matrix bindings for criterion ids carried by retained runs.
/// The evidence store remains append-only and `bindings.json` is not changed.
fn trace_bindings(
    bindings: &serde_json::Value,
    runs: &serde_json::Value,
    obligations: &serde_json::Value,
    untagged: &BTreeSet<String>,
    source_symbols: &BTreeSet<(String, String)>,
    current_binders: &BTreeMap<String, BTreeSet<(String, String)>>,
) -> Result<serde_json::Value, String> {
    let mut bindings: Vec<Binding> = serde_json::from_value(bindings.clone())
        .map_err(|error| format!("evidence.audit_inputs bindings are malformed: {error}"))?;
    let runs: Vec<RunRecord> = serde_json::from_value(runs.clone())
        .map_err(|error| format!("evidence.audit_inputs runs are malformed: {error}"))?;
    let mut known = BTreeSet::new();
    collect_ids(obligations, &mut known);
    for run in runs {
        // A session binds only when it passed: a closed violation or an
        // incomplete session is no evidence that has gone stale.
        let is_session = is_session_run(&run);
        for entry in run.entries {
            if is_session && entry.outcome != RunOutcome::Pass {
                continue;
            }
            for obligation in entry.trace_ids.unwrap_or_default() {
                if !known.contains(obligation.as_str()) {
                    continue;
                }
                if is_withdrawn(
                    &obligation,
                    (entry.symbol.as_str(), entry.path.as_deref()),
                    untagged,
                    source_symbols,
                    current_binders,
                ) {
                    continue;
                }
                let binding = bindings.iter_mut().find(|binding| {
                    binding.obligation.as_str() == obligation && binding.suite == run.suite
                });
                if let Some(binding) = binding {
                    if !binding.symbols.contains(&entry.symbol) {
                        binding.symbols.push(entry.symbol.clone());
                        binding.symbols.sort();
                    }
                } else {
                    bindings.push(Binding {
                        obligation: ObligationId::new(obligation),
                        suite: run.suite.clone(),
                        symbols: vec![entry.symbol.clone()],
                        lineage: None,
                    });
                }
            }
        }
    }
    bindings.sort_by(|left, right| {
        left.obligation
            .cmp(&right.obligation)
            .then_with(|| left.suite.cmp(&right.suite))
    });
    serde_json::to_value(bindings)
        .map_err(|error| format!("cannot serialize in-memory trace bindings: {error}"))
}

/// Whether FR-030-AC-46 stops counting an entry's trace id: the criterion is
/// untagged and the entry's test still exists without naming it.
fn is_withdrawn(
    obligation: &str,
    (symbol, path): (&str, Option<&str>),
    untagged: &BTreeSet<String>,
    source_symbols: &BTreeSet<(String, String)>,
    current_binders: &BTreeMap<String, BTreeSet<(String, String)>>,
) -> bool {
    untagged.contains(obligation)
        && source_symbol_paths(source_symbols, symbol, path)
        && !current_binders
            .get(obligation)
            .is_some_and(|symbols| current_binder_matches(symbols, symbol, path))
}

/// Take the store's run history and name, in each failing entry's trace ids,
/// the obligations a passing one would bind; `null` when the store served none.
///
/// The FR-030-AC-46 withdrawal is decided per obligation and entry, after the
/// join, so it holds however the entry named the criterion.
#[implements("FR-032-AC-29")]
fn resolved_history(
    store: &mut serde_json::Value,
    coverage: &serde_json::Value,
    untagged: &BTreeSet<String>,
    source_symbols: &BTreeSet<(String, String)>,
    current_binders: &BTreeMap<String, BTreeSet<(String, String)>>,
) -> Result<serde_json::Value, String> {
    let Some(history) = store
        .as_object_mut()
        .and_then(|store| store.remove("run_history"))
    else {
        return Ok(serde_json::Value::Null);
    };
    let malformed = |error| format!("the audit's run history inputs are malformed: {error}");
    let mut history: Vec<RunRecord> = serde_json::from_value(history).map_err(malformed)?;
    let obligations: Vec<Obligation> =
        serde_json::from_value(field(coverage, "obligations")?).map_err(malformed)?;
    let matrix = coverage.get("coverage_matrix").cloned().unwrap_or_default();
    let matrix: Option<Vec<CoverageMatrixRequirement>> =
        serde_json::from_value(matrix).map_err(malformed)?;
    let matrix = matrix.unwrap_or_default();
    let join = ObligationJoin::new(&obligations, &matrix);
    for entry in history.iter_mut().flat_map(|run| &mut run.entries) {
        if entry.outcome != RunOutcome::Pass {
            let test = (entry.symbol.as_str(), entry.path.as_deref());
            let mut named = join.obligations_of(entry);
            named.retain(|id| !is_withdrawn(id, test, untagged, source_symbols, current_binders));
            entry.trace_ids = Some(named.into_iter().map(str::to_owned).collect());
        }
    }
    serde_json::to_value(history).map_err(malformed)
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
    Ok(Some(Diagnostic {
        code: "run-history-left-out".to_owned(),
        message: "the run history does not fit the audit request, so this audit names no \
                  recorded failure; its findings are otherwise complete"
            .to_owned(),
        context: BTreeMap::from([("limit_bytes".to_owned(), limit.to_string())]),
    }))
}

fn untagged_criteria(coverage: &serde_json::Value) -> BTreeSet<String> {
    let mut untagged = BTreeSet::new();
    collect_untagged(coverage, &mut untagged);
    untagged
}

fn collect_untagged(value: &serde_json::Value, ids: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Array(values) => {
            for value in values {
                collect_untagged(value, ids);
            }
        }
        serde_json::Value::Object(object) => {
            let id = object.get("id").and_then(serde_json::Value::as_str);
            let status = object
                .get("status")
                .or_else(|| object.get("static_status"))
                .and_then(serde_json::Value::as_str);
            let has_binders = object
                .get("binders")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|binders| !binders.is_empty());
            if status == Some("untagged")
                && !has_binders
                && let Some(id) = id
            {
                ids.insert(id.to_owned());
            }
            for value in object.values() {
                collect_untagged(value, ids);
            }
        }
        _ => {}
    }
}

#[implements("FR-030-AC-46")]
fn without_stale_bindings(
    bindings: &serde_json::Value,
    runs: &serde_json::Value,
    untagged: &BTreeSet<String>,
    source_symbols: &BTreeSet<(String, String)>,
    current_binders: &BTreeMap<String, BTreeSet<(String, String)>>,
) -> Result<serde_json::Value, String> {
    let bindings: Vec<Binding> = serde_json::from_value(bindings.clone())
        .map_err(|error| format!("evidence.audit_inputs bindings are malformed: {error}"))?;
    let runs: Vec<RunRecord> = serde_json::from_value(runs.clone())
        .map_err(|error| format!("evidence.audit_inputs runs are malformed: {error}"))?;
    serde_json::to_value(
        bindings
            .into_iter()
            .filter_map(|mut binding| {
                // A clean scan binds through `--discharges` and names no symbol
                // (FR-034-AC-16), so no source test can make it stale.
                if binding.symbols.is_empty() || !untagged.contains(binding.obligation.as_str()) {
                    return Some(binding);
                }
                let current = current_binders.get(binding.obligation.as_str());
                let suite = binding.suite.as_str().to_owned();
                binding.symbols.retain(|symbol| {
                    let entry_paths = binding_symbol_paths(&runs, &suite, symbol.as_str());
                    let paths = if entry_paths.is_empty() {
                        vec![None]
                    } else {
                        entry_paths.iter().map(Option::as_deref).collect()
                    };
                    !paths
                        .iter()
                        .any(|path| source_symbol_paths(source_symbols, symbol.as_str(), *path))
                        || current.is_some_and(|symbols| {
                            paths
                                .iter()
                                .any(|path| current_binder_matches(symbols, symbol.as_str(), *path))
                        })
                });
                (!binding.symbols.is_empty()).then_some(binding)
            })
            .collect::<Vec<_>>(),
    )
    .map_err(|error| format!("cannot serialize filtered evidence bindings: {error}"))
}

fn source_symbols(coverage: &serde_json::Value) -> BTreeSet<(String, String)> {
    coverage
        .get("source_symbols")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|symbol| {
            matches!(
                symbol.get("kind").and_then(serde_json::Value::as_str),
                Some("test_function" | "benchmark" | "fuzz_target" | "entry_point")
            )
        })
        .filter_map(|symbol| {
            let qualified_name = symbol
                .get("qualified_name")
                .and_then(serde_json::Value::as_str)?;
            let path = symbol.get("path").and_then(serde_json::Value::as_str)?;
            Some((path.to_owned(), qualified_name.to_owned()))
        })
        .collect()
}

fn criterion_binders(coverage: &serde_json::Value) -> BTreeMap<String, BTreeSet<(String, String)>> {
    let mut binders = BTreeMap::new();
    collect_criterion_binders(coverage, &mut binders);
    binders
}

fn collect_criterion_binders(
    value: &serde_json::Value,
    binders: &mut BTreeMap<String, BTreeSet<(String, String)>>,
) {
    match value {
        serde_json::Value::Array(values) => {
            for value in values {
                collect_criterion_binders(value, binders);
            }
        }
        serde_json::Value::Object(object) => {
            if let (Some(id), Some(rows)) = (
                object.get("id").and_then(serde_json::Value::as_str),
                object.get("binders").and_then(serde_json::Value::as_array),
            ) {
                let symbols = binders.entry(id.to_owned()).or_default();
                for binder in rows {
                    if let (Some(path), Some(symbol)) = (
                        binder.get("path").and_then(serde_json::Value::as_str),
                        binder
                            .get("qualified_name")
                            .and_then(serde_json::Value::as_str),
                    ) {
                        symbols.insert((path.to_owned(), symbol.to_owned()));
                    }
                }
            }
            for value in object.values() {
                collect_criterion_binders(value, binders);
            }
        }
        _ => {}
    }
}

fn binding_symbol_paths(runs: &[RunRecord], suite: &str, symbol: &str) -> Vec<Option<String>> {
    runs.iter()
        .filter(|run| run.suite.as_str() == suite)
        .flat_map(|run| &run.entries)
        .filter(|entry| entry.symbol.as_str() == symbol)
        .map(|entry| entry.path.clone())
        .collect()
}

fn source_symbol_paths(
    source_symbols: &BTreeSet<(String, String)>,
    symbol: &str,
    path: Option<&str>,
) -> bool {
    source_symbols
        .iter()
        .any(|(source_path, name)| name == symbol && path.is_none_or(|path| path == source_path))
}

fn current_binder_matches(
    binders: &BTreeSet<(String, String)>,
    symbol: &str,
    path: Option<&str>,
) -> bool {
    binders
        .iter()
        .any(|(binder_path, name)| name == symbol && path.is_none_or(|path| path == binder_path))
}

fn independence_assessments(
    policy: &serde_json::Value,
    bindings: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    if policy.is_null() {
        return Ok(serde_json::json!([]));
    }
    let policy: IndependencePolicy = serde_json::from_value(policy.clone())
        .map_err(|error| format!("independence policy is malformed: {error}"))?;
    let bindings: Vec<Binding> = serde_json::from_value(bindings.clone())
        .map_err(|error| format!("evidence bindings are malformed: {error}"))?;
    let assessments = policy
        .requirements
        .iter()
        .map(|requirement| {
            let matching: Vec<Binding> = bindings
                .iter()
                .filter(|binding| binding.obligation == requirement.obligation)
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

/// Audit the selected evidence and render its findings.
///
/// # Errors
///
/// Returns an error if evidence assembly or rendering fails.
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
    let rendered = if arguments.get_flag("json") {
        serde_json::to_string_pretty(&json_report(
            report,
            reported,
            audited
                .payload
                .get("independence")
                .unwrap_or(&serde_json::Value::Null),
            &assembled.store_inputs,
        ))
        .map_err(|error| error.to_string())?
    } else {
        let mut rendered = render_text(report, reported)?;
        rendered.push_str(&render_security_tests(&security_test_records(
            &assembled.store_inputs,
        )));
        rendered
    };
    Ok(Response {
        payload: serde_json::json!({ "rendered": rendered }),
        diagnostics: audited.diagnostics,
        outcome: if (arguments.get_flag("strict") && (findings > 0 || unevaluated > 0))
            || (class_gate && class_findings(reported) > 0)
        {
            Outcome::Partial
        } else {
            audited.outcome
        },
    })
}

#[implements("FR-278-AC-4")]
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
    });
    // Present only when a failure stands (FR-032-AC-27), when the run history
    // did not fit the request (FR-032-AC-31), or when the store holds a
    // monitoring session (FR-280-AC-24).
    for name in [
        "recordedFailures",
        "recordedFailuresOmitted",
        "monitoringSessions",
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

/// A list of the report that is there only when it has something to say.
fn list<T: serde::de::DeserializeOwned>(
    report: &serde_json::Value,
    name: &str,
) -> Result<Vec<T>, String> {
    let value = report.get(name).cloned();
    value
        .map_or_else(|| Ok(Vec::new()), serde_json::from_value)
        .map_err(|error| format!("auditor.audit {name} are malformed: {error}"))
}

/// The recorded failures that have no effect. An open violation of a monitoring
/// session has one, so it is not among them (FR-032-AC-52).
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

#[implements("FR-032-AC-27", "FR-280-AC-24")]
fn render_text(report: &serde_json::Value, reported: &serde_json::Value) -> Result<String, String> {
    let mut lines = Vec::new();
    let findings = reported
        .as_array()
        .ok_or_else(|| "auditor.audit did not return findings".to_owned())?;
    let unevaluated = report
        .get("unevaluated")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "auditor.audit did not return unevaluated checks".to_owned())?;
    let sessions: Vec<SessionReport> = list(report, "monitoringSessions")?;
    let mut listed = failure_rows(report, &sessions)?;
    if findings.is_empty() && unevaluated.is_empty() && listed.is_empty() {
        lines.push(format!(
            "{} obligation(s) with healthy evidence; nothing to report",
            report
                .get("healthy")
                .and_then(serde_json::Value::as_array)
                .map_or(0, Vec::len)
        ));
    } else {
        for finding in findings {
            lines.push(format!(
                "[{}] {}: {}",
                finding
                    .get("severity")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                finding
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                finding
                    .get("summary")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
            ));
        }
        for check in unevaluated {
            lines.push(format!(
                "[not-evaluated] {}: {}: {}",
                check
                    .get("check")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                check
                    .get("obligation")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(""),
                check
                    .get("reason")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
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
        lines.push("Recorded failures (no effect on findings or exit code):".to_owned());
        lines.append(&mut listed);
    }
    if !sessions.is_empty() {
        lines.push(String::new());
        lines.push("Monitoring sessions:".to_owned());
        lines.extend(
            sessions
                .iter()
                .map(|session| format!("- {}", session.line())),
        );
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
    use std::collections::{BTreeMap, BTreeSet};

    use super::{
        Assembly, AuditOptions, HostInputs, assemble_with, assemble_with_operation, command,
        criterion_binders, independence_assessments, is_withdrawn, json_report, render_text,
        source_symbols, trace_bindings, untagged_criteria, values, without_stale_bindings,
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
            let text = render_text(report, &report["findings"]).expect("audit text");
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
            let markdown = quoin_assurance::matrix::render_markdown(&output);
            (json, text, codes, matrix, markdown)
        };

        let (mut json, text, codes, mut matrix, markdown) = outputs(Some(1));
        assert_eq!(codes, ["run-history-left-out"]);
        assert_eq!(json["recordedFailuresOmitted"], "run-history-left-out");
        assert!(json.get("recordedFailures").is_none());
        let audit_note = "\n\nRecorded failures (no effect on findings or exit code):\n\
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

    #[trace("FR-115-AC-26")]
    #[test]
    fn matrix_bindings_are_derived_in_memory_from_known_run_trace_ids() {
        let bindings = serde_json::json!([]);
        let runs = serde_json::json!([{
            "schemaVersion": 1,
            "suite": "SUITE-004",
            "tool": "cargo test 1.0",
            "timestamp": "2026-11-24T00:00:00Z",
            "entries": [{
                "symbol": "cli_export::exports",
                "outcome": "pass",
                "traceIds": ["FR-031-AC-1", "FR-999-AC-1"]
            }]
        }]);
        let obligations = serde_json::json!([{"id": "FR-031-AC-1"}]);

        assert_eq!(
            trace_bindings(
                &bindings,
                &runs,
                &obligations,
                &BTreeSet::new(),
                &BTreeSet::new(),
                &BTreeMap::new(),
            )
            .expect("trace bindings"),
            serde_json::json!([{
                "obligation": "FR-031-AC-1",
                "suite": "SUITE-004",
                "symbols": ["cli_export::exports"]
            }])
        );
    }

    #[trace("FR-115-AC-26")]
    #[test]
    fn matrix_trace_bindings_merge_symbols_and_preserve_lineage() {
        let bindings = serde_json::json!([{
            "obligation": "FR-031-AC-1",
            "suite": "SUITE-004",
            "symbols": ["existing::test"],
            "lineage": {"actor": "recorded"}
        }]);
        let runs = serde_json::json!([{
            "schemaVersion": 1,
            "suite": "SUITE-004",
            "tool": "cargo test 1.0",
            "timestamp": "2026-11-24T00:00:00Z",
            "entries": [{
                "symbol": "existing::test",
                "outcome": "pass",
                "traceIds": ["FR-031-AC-1"]
            }, {
                "symbol": "new::test",
                "outcome": "pass",
                "traceIds": ["FR-031-AC-1"]
            }]
        }]);
        let obligations = serde_json::json!([{"id": "FR-031-AC-1"}]);

        assert_eq!(
            trace_bindings(
                &bindings,
                &runs,
                &obligations,
                &BTreeSet::new(),
                &BTreeSet::new(),
                &BTreeMap::new(),
            )
            .expect("trace bindings"),
            serde_json::json!([{
                "obligation": "FR-031-AC-1",
                "suite": "SUITE-004",
                "symbols": ["existing::test", "new::test"],
                "lineage": {"actor": "recorded"}
            }])
        );
    }

    #[trace("FR-030-AC-46")]
    #[test]
    fn tc_2503_matrix_filter_drops_stale_source_trace_and_keeps_runtime_only_trace() {
        let coverage = serde_json::json!({
            "source_symbols": [{
                "path": "tests/trace_fixture.rs",
                "qualified_name": "unit_case",
                "kind": "test_function"
            }],
            "coverage_matrix": [{
                "criteria": [
                    {"id": "FR-001-AC-1", "status": "untagged", "binders": []},
                    {"id": "FR-001-AC-2", "status": "untagged", "binders": []}
                ]
            }]
        });
        let bindings = serde_json::json!([
            {"obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["unit_case"]},
            {"obligation": "FR-001-AC-2", "suite": "import", "symbols": ["runtime_attachment"]}
        ]);
        let runs = serde_json::json!([
            {
                "schemaVersion": 1,
                "suite": "unit",
                "tool": "fixture 1.0.0",
                "timestamp": "2026-01-01T00:00:00Z",
                "entries": [{"symbol": "unit_case", "outcome": "pass", "traceIds": ["FR-001-AC-1"]}]
            },
            {
                "schemaVersion": 1,
                "suite": "import",
                "tool": "fixture 1.0.0",
                "timestamp": "2026-01-01T00:00:01Z",
                "entries": [{"symbol": "runtime_attachment", "outcome": "pass", "traceIds": ["FR-001-AC-2"]}]
            }
        ]);
        let untagged = untagged_criteria(&coverage);
        let source_symbols = source_symbols(&coverage);
        let current_binders = criterion_binders(&coverage);
        let filtered = without_stale_bindings(
            &bindings,
            &runs,
            &untagged,
            &source_symbols,
            &current_binders,
        )
        .expect("stale source binding is removed");
        let joined = trace_bindings(
            &filtered,
            &runs,
            &serde_json::json!([{"id": "FR-001-AC-1"}, {"id": "FR-001-AC-2"}]),
            &untagged,
            &source_symbols,
            &current_binders,
        )
        .expect("runtime-only trace is retained");

        assert_eq!(
            joined,
            serde_json::json!([{
                "obligation": "FR-001-AC-2",
                "suite": "import",
                "symbols": ["runtime_attachment"]
            }])
        );
    }

    #[trace("FR-030-AC-46")]
    #[test]
    fn tc_2513_a_binding_that_names_no_symbol_is_not_stale() {
        let bindings = serde_json::json!([
            {"obligation": "FR-001-AC-1", "suite": "scan", "symbols": []},
            {"obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["unit_case"]}
        ]);
        let filtered = without_stale_bindings(
            &bindings,
            &serde_json::json!([]),
            &BTreeSet::from(["FR-001-AC-1".to_owned()]),
            &BTreeSet::from([("tests/unit.rs".to_owned(), "unit_case".to_owned())]),
            &BTreeMap::new(),
        )
        .expect("bindings are filtered");

        assert_eq!(
            filtered,
            serde_json::json!([
                {"obligation": "FR-001-AC-1", "suite": "scan", "symbols": []}
            ])
        );
    }

    /// A failing entry is withdrawn exactly when the binding of the same symbol
    /// would be dropped, whether the test exists, is tagged or carries a path.
    #[trace("FR-032-AC-29", "FR-030-AC-46")]
    #[test]
    fn a_failure_is_withdrawn_exactly_when_its_binding_is_dropped() {
        let id = "FR-001-AC-1";
        let (here, there) = ("tests/a.rs", "tests/b.rs");
        let at = |paths: &[&str]| -> BTreeSet<(String, String)> {
            let named = |path: &&str| ((*path).to_owned(), "works".to_owned());
            paths.iter().map(named).collect()
        };
        let mut dropped = 0;
        for untagged in [BTreeSet::new(), BTreeSet::from([id.to_owned()])] {
            for source in [&[][..], &[here], &[there], &[here, there]] {
                for bound in [&[][..], &[here], &[there]] {
                    for path in [None, Some(here)] {
                        let (sources, binders) = (at(source), at(bound));
                        let binders = BTreeMap::from([(id.to_owned(), binders)]);
                        let kept = without_stale_bindings(
                            &serde_json::json!([{"obligation": id, "suite": "unit", "symbols": ["works"]}]),
                            &serde_json::json!([{
                                "schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                                "timestamp": "2026-01-01T00:00:00Z",
                                "entries": [{"symbol": "works", "outcome": "fail", "path": path}]
                            }]),
                            &untagged,
                            &sources,
                            &binders,
                        )
                        .expect("bindings are filtered");
                        let withdrawn =
                            is_withdrawn(id, ("works", path), &untagged, &sources, &binders);
                        assert_eq!(
                            kept == serde_json::json!([]),
                            withdrawn,
                            "{untagged:?} {source:?} {bound:?} {path:?}"
                        );
                        dropped += usize::from(withdrawn);
                    }
                }
            }
        }
        assert!(dropped > 0, "some case is withdrawn");
    }

    #[trace("FR-094-AC-3")]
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

        let assessments = independence_assessments(&policy, &bindings).expect("assessments");

        assert_eq!(assessments[0]["obligation"], "FR-001-AC-1");
        assert_eq!(assessments[0]["status"], "insufficient");
        assert_eq!(assessments[1]["obligation"], "FR-001-AC-2");
        assert_eq!(assessments[1]["status"], "satisfied");
    }
}
