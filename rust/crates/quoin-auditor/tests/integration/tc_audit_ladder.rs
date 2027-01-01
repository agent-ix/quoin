// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The audit ladder (FR-032), the mutation-score floor (FR-039) and the
//! combinatorial finding (FR-035), each asserted on live `audit` calls over
//! inputs built in the test. Nothing is replayed from a recorded report.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use proptest::prelude::*;
use quoin_auditor::audit::{AuditInput, audit};
use quoin_auditor::catalog::{
    MemoryModuleCatalogSource, MethodCatalog, ModuleRoot, VerificationMethod,
    load_method_catalog_from,
};
use quoin_evidence::ids::{ObligationId, SuiteId, SymbolId};
use quoin_evidence::monitoring::{Fault, MonitoringReport, SessionFault};
use quoin_evidence::types::{
    Binding, Finding as ScanFinding, FindingRecord, MUTATION_SCORE_METRIC, MockInjection, Outcome,
    RunEntry, RunRecord, STORE_SCHEMA_VERSION, SuiteUninspected, Survivor, UninspectedReason,
    UninspectedTest,
};
use quoin_finding_types::{AuditReport, Finding, Severity, UnbackedReason, UnbackedTest};
use quoin_quire_types::Obligation;

fn ob(id: &str, statement: &str) -> Obligation {
    Obligation {
        id: id.to_owned(),
        identity: None,
        document: None,
        statement: statement.to_owned(),
        target_ids: None,
        method: None,
        criticality: None,
        parameters: None,
    }
}

fn ob_with(id: &str, method: Option<&str>, criticality: Option<&str>) -> Obligation {
    Obligation {
        method: method.map(ToOwned::to_owned),
        criticality: criticality.map(ToOwned::to_owned),
        ..ob(id, "the system SHALL do the thing")
    }
}

fn bind(obligation: &str, suite: &str, symbols: &[&str]) -> Binding {
    Binding {
        obligation: ObligationId::new(obligation),
        suite: SuiteId::new(suite),
        symbols: symbols
            .iter()
            .map(|symbol| SymbolId::new(*symbol))
            .collect(),
        origins: std::collections::BTreeMap::new(),
        files: std::collections::BTreeMap::new(),
        skip_marked: std::collections::BTreeSet::new(),
        lineage: None,
    }
}

fn run_of(suite: &str, kind: Option<&str>, entries: Vec<RunEntry>) -> RunRecord {
    RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(suite),
        tool: "some-tool".to_owned(),
        evidence_kind: kind.map(ToOwned::to_owned),
        timestamp: "2026-09-27T00:00:00Z".to_owned(),
        entries,
        source: None,
        measured_suite: None,
    }
}

fn scan_of(suite: &str, rules_evaluated: u64) -> FindingRecord {
    FindingRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(suite),
        tool: "semgrep 1.2.3".to_owned(),
        evidence_kind: None,
        timestamp: "2026-09-27T00:00:00Z".to_owned(),
        ruleset: None,
        rules_evaluated: Some(rules_evaluated),
        findings: Vec::<ScanFinding>::new(),
        evaluated: None,
        notes: Vec::new(),
        security_test: None,
        structural_coverage: None,
        source: None,
    }
}

fn pass(symbol: &str) -> RunEntry {
    RunEntry::new(symbol, Outcome::Pass)
}

fn scored(symbol: &str, outcome: Outcome, score: f64, metric: Option<&str>) -> RunEntry {
    RunEntry {
        score: Some(score),
        metric: metric.map(ToOwned::to_owned),
        ..RunEntry::new(symbol, outcome)
    }
}

/// An input with every named suite already inspected for mocks,
/// so the `unevaluated` bucket does not mask what a test is about.
fn input(obligations: Vec<Obligation>, bindings: Vec<Binding>, runs: Vec<RunRecord>) -> AuditInput {
    let suites = runs
        .iter()
        .map(|run| run.suite.as_str().to_owned())
        .collect();
    AuditInput {
        obligations,
        bindings,
        runs,
        mock_inspection_suites: Some(suites),
        ..AuditInput::default()
    }
}

fn report(input: &AuditInput) -> AuditReport {
    audit(input).expect("a well-formed input is never refused")
}

fn of_kind<'a>(report: &'a AuditReport, kind: &str, obligation: &str) -> Vec<&'a Finding> {
    report
        .findings
        .iter()
        .filter(|finding| finding.kind == kind && finding.obligation == obligation)
        .collect()
}

fn method(id: &str, class: &str, evidence_kind: Option<&str>) -> VerificationMethod {
    VerificationMethod {
        id: id.to_owned(),
        name: id.to_owned(),
        class: class.to_owned(),
        definition: String::new(),
        evidence_kind: evidence_kind.map(ToOwned::to_owned),
        unreachable_reason: None,
        applicability: BTreeMap::new(),
        tooling: Vec::new(),
        module_name: "m".to_owned(),
    }
}

fn catalog() -> MethodCatalog {
    MethodCatalog {
        methods: vec![
            method("unit-testing", "Test", Some("test-run")),
            method("model-checking", "Analysis", Some("analysis-report")),
        ],
        duplicates: Vec::new(),
        unreadable: Vec::new(),
    }
}

// ── FR-032 ────────────────────────────────────────────────────────────────

/// A passing run produces no finding and is healthy.
#[trace("FR-032-AC-1")]
#[test]
fn a_passing_run_at_head_is_healthy_and_silent() {
    let audited = input(
        vec![ob("FR-9-AC-1", "the system SHALL do the thing")],
        vec![bind("FR-9-AC-1", "unit", &["t::a"])],
        vec![run_of("unit", None, vec![pass("t::a")])],
    );
    let out = report(&audited);
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert_eq!(out.healthy, ["FR-9-AC-1"]);
}

/// A bound test that the inspection did not read leaves the check open for its
/// obligation alone, and a long list is counted rather than printed.
#[trace("FR-032-AC-39", "FR-032-AC-40")]
#[test]
fn a_test_that_was_not_inspected_leaves_its_obligation_not_evaluated() {
    let names = ["u1", "u2", "u3", "u4", "u5", "u6", "u7"];
    let unread = [&["read"][..], &names[..]].concat();
    let mut audited = input(
        vec![ob("FR-9-AC-1", "one"), ob("FR-9-AC-2", "two")],
        vec![
            bind("FR-9-AC-1", "unit", &unread),
            bind("FR-9-AC-2", "unit", &["read"]),
        ],
        vec![run_of(
            "unit",
            None,
            unread.iter().map(|name| pass(name)).collect(),
        )],
    );
    let because = |reason: UninspectedReason| {
        let tests = names.iter().map(|name| SymbolId::new(*name));
        vec![SuiteUninspected {
            suite: SuiteId::new("unit"),
            tests: tests
                .map(|symbol| UninspectedTest::new(&symbol, reason, None))
                .collect(),
        }]
    };
    // Bound tests were left out, so no caller calls the suite inspected; the
    // tests the inspection does answer for are still answered.
    audited.mock_inspection_suites = Some(Vec::new());
    audited.uninspected_tests = because(UninspectedReason::NoTestFound);
    let out = report(&audited);
    assert_eq!(out.healthy, ["FR-9-AC-2"]);
    assert_eq!(out.unevaluated.len(), 1);
    let check = &out.unevaluated[0];
    assert_eq!(check.obligation, "FR-9-AC-1");
    assert_eq!(check.suites, ["unit"]);
    let reason = &check.reason;
    assert!(
        reason.starts_with("tests of unit were not inspected for mocks: u1: no Rust"),
        "{reason}"
    );
    assert!(reason.ends_with("; and 2 more."), "{reason}");

    audited.uninspected_tests = because(UninspectedReason::NotStated);
    let reason = &report(&audited).unevaluated[0].reason;
    assert!(
        reason.ends_with(" Run quoin evidence inspect-mocks --suite unit again."),
        "{reason}"
    );

    // With no inspection of the suite at all, nothing is answered.
    audited.uninspected_tests = Vec::new();
    let out = report(&audited);
    assert_eq!(out.healthy, [] as [&str; 0]);
    assert_eq!(out.unevaluated.len(), 2);
}

/// A clean finding scan discharges its binding without becoming vacuous.
#[trace("FR-034-AC-9")]
#[test]
fn tc_fr034_a_clean_scan_is_neither_undischarged_nor_vacuous() {
    let obligation = "FR-034-AC-9";
    let mut audited = input(
        vec![ob(obligation, "a clean scan is evidence")],
        vec![bind(obligation, "scanner", &[])],
        vec![],
    );
    audited.scans = Some(vec![scan_of("scanner", 3)]);
    audited.vacuous_scan_suites = Some(Vec::new());

    let out = report(&audited);

    assert!(
        of_kind(&out, "undischarged", obligation).is_empty(),
        "{:?}",
        out.findings
    );
    assert!(
        of_kind(&out, "vacuous-evidence", obligation).is_empty(),
        "{:?}",
        out.findings
    );
}

/// Run-shaped checks use the run belonging to their binding's suite even when
/// another suite's scan is also bound to the same obligation.
#[trace("FR-034-AC-12")]
#[test]
fn tc_fr034_run_checks_stay_with_their_suite_beside_a_scan_binding() {
    let obligation = "FR-034-AC-12";
    let mut audited = input(
        vec![ob(obligation, "run checks stay suite-scoped")],
        vec![
            bind(obligation, "scanner", &["scanner::criterion"]),
            bind(obligation, "tests", &["tests::criterion"]),
        ],
        vec![run_of("tests", None, Vec::new())],
    );
    audited.scans = Some(vec![scan_of("scanner", 3)]);
    audited.vacuous_scan_suites = Some(Vec::new());

    let out = report(&audited);
    let vacuous = of_kind(&out, "vacuous-evidence", obligation);

    assert_eq!(vacuous.len(), 1, "{:?}", out.findings);
    assert_eq!(
        vacuous[0].summary,
        "every symbol bound to FR-034-AC-12 was skipped or absent from its run: tests:tests::criterion. The row reads as covered and nothing was verified."
    );
}

/// A missing recorded run is high severity.
#[trace("FR-032-AC-3")]
#[test]
fn a_missing_run_is_high() {
    let audited = input(
        vec![ob("FR-9-AC-1", "the system SHALL do the thing")],
        vec![bind("FR-9-AC-1", "ghost", &["t::a"])],
        vec![],
    );
    let out = report(&audited);
    let missing = of_kind(&out, "stale-evidence", "FR-9-AC-1");
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].severity, Some(Severity::high()));
}

/// Vacuity fires when every bound symbol was skipped or absent, and does not
/// fire when at least one passed.
#[trace("FR-032-AC-4")]
#[test]
fn vacuity_needs_every_bound_symbol_skipped_or_absent() {
    let audited = input(
        vec![
            ob("FR-9-AC-1", "the system SHALL do the thing"),
            ob("FR-9-AC-2", "the system SHALL do another thing"),
        ],
        vec![
            bind("FR-9-AC-1", "unit", &["t::skipped", "t::absent"]),
            bind("FR-9-AC-2", "unit", &["t::skipped", "t::ok"]),
        ],
        vec![run_of(
            "unit",
            None,
            vec![RunEntry::new("t::skipped", Outcome::Skip), pass("t::ok")],
        )],
    );
    let out = report(&audited);
    let vacuous = of_kind(&out, "vacuous-evidence", "FR-9-AC-1");
    assert_eq!(vacuous.len(), 1);
    assert_eq!(vacuous[0].severity, Some(Severity::high()));
    assert_eq!(of_kind(&out, "vacuous-evidence", "FR-9-AC-2").len(), 0);
}

/// The bound test `t::a` of `tests/a.rs`, and results of it and of its namesake in
/// `tests/b.rs`, in both orders.
fn beside_a_namesake(own: Outcome, other: Outcome) -> [AuditInput; 2] {
    let result = |outcome, path: &str| RunEntry {
        path: Some(path.to_owned()),
        ..RunEntry::new("t::a", outcome)
    };
    let entries = vec![result(own, "tests/a.rs"), result(other, "tests/b.rs")];
    let reversed = entries.iter().rev().cloned().collect();
    [entries, reversed].map(|entries| {
        let mut binding = bind("FR-9-AC-1", "unit", &["t::a"]);
        let files = BTreeSet::from(["tests/a.rs".to_owned()]);
        binding.files.insert(SymbolId::new("t::a"), files);
        input(
            vec![ob("FR-9-AC-1", "the parser SHALL reject malformed input")],
            vec![binding],
            vec![run_of("unit", None, entries)],
        )
    })
}

/// Each check reads the result of the bound test, wherever its namesake's stands.
#[trace("FR-032-AC-4", "FR-032-AC-54")]
#[test]
fn a_namesake_in_another_file_decides_no_check() {
    use Outcome::{Error, Fail, Pass, Skip};
    for (own, other, kind) in [
        (Skip, Pass, "vacuous-evidence"),
        (Skip, Fail, "vacuous-evidence"),
        (Fail, Pass, "stale-evidence"),
        (Error, Pass, "stale-evidence"),
        (Pass, Skip, ""),
        (Pass, Fail, ""),
        (Pass, Error, ""),
    ] {
        for audited in beside_a_namesake(own, other) {
            let out = report(&audited);
            let kinds: Vec<&str> = out.findings.iter().map(|it| it.kind.as_str()).collect();
            assert_eq!(kinds.join(""), kind, "{own:?} {other:?}");
            assert_eq!(out.healthy.is_empty(), !kind.is_empty());
        }
    }
}

/// A stand-in in the file of the namesake is that test's, and one in the file of the
/// bound test is its own.
#[trace("FR-032-AC-15", "FR-032-AC-54")]
#[test]
fn a_stand_in_belongs_to_the_test_of_its_file() {
    for (path, expected) in [("tests/a.rs", 1), ("tests/b.rs", 0)] {
        for mut audited in beside_a_namesake(Outcome::Pass, Outcome::Pass) {
            audited.injections = Some(vec![MockInjection {
                path: Some(path.to_owned()),
                ..injection("unit", "t::a", &["fake_parser_reject"])
            }]);
            let out = report(&audited);
            let found = of_kind(&out, "mocked-confirmation", "FR-9-AC-1");
            assert_eq!(found.len(), expected, "{path}");
        }
    }
}

/// Vacuity folds symbols across every suite bound to the obligation.
#[trace("FR-032-AC-8")]
#[test]
fn vacuity_folds_over_all_bound_suites() {
    let obligation = ob("FR-9-AC-1", "the system SHALL do the thing");
    let mixed_case = |alpha: Outcome, zeta: Outcome| {
        let mixed = input(
            vec![obligation.clone()],
            vec![
                bind("FR-9-AC-1", "alpha", &["t::alpha"]),
                bind("FR-9-AC-1", "zeta", &["t::zeta"]),
            ],
            vec![
                run_of("alpha", None, vec![RunEntry::new("t::alpha", alpha)]),
                run_of("zeta", None, vec![RunEntry::new("t::zeta", zeta)]),
            ],
        );
        let report = report(&mixed);
        assert!(
            of_kind(&report, "vacuous-evidence", "FR-9-AC-1").is_empty(),
            "one passing bound symbol in another suite keeps the evidence non-vacuous"
        );
    };
    // Bindings sort by suite name: cover a passing first suite and a passing
    // later suite so neither a first-only nor last-only scan can pass.
    mixed_case(Outcome::Pass, Outcome::Skip);
    mixed_case(Outcome::Skip, Outcome::Pass);

    let all_vacuous = input(
        vec![obligation],
        vec![
            bind("FR-9-AC-1", "alpha", &["t::alpha"]),
            bind("FR-9-AC-1", "zeta", &["t::zeta"]),
        ],
        vec![
            run_of("alpha", None, vec![]),
            run_of("zeta", None, vec![RunEntry::new("t::zeta", Outcome::Skip)]),
        ],
    );
    let all_vacuous_report = report(&all_vacuous);
    let findings = of_kind(&all_vacuous_report, "vacuous-evidence", "FR-9-AC-1");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].severity, Some(Severity::high()));
}

/// An obligation with no binding is undischarged at medium severity.
#[trace("FR-032-AC-5")]
#[test]
fn an_unbound_obligation_is_undischarged_at_medium() {
    let out = report(&input(
        vec![ob("FR-9-AC-1", "the system SHALL do")],
        vec![],
        vec![],
    ));
    let found = of_kind(&out, "undischarged", "FR-9-AC-1");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Some(Severity::medium()));
    assert_eq!(out.healthy.len(), 0);
}

/// A non-test-class method discharged by a test run is flagged; a test-class
/// one is not; and with no catalog the question is not asked.
#[trace("FR-032-AC-6")]
#[test]
fn a_non_test_method_discharged_by_a_test_run_is_flagged() {
    let build = |declared: &str, catalog: Option<MethodCatalog>| {
        let mut audited = input(
            vec![ob_with("FR-9-AC-1", Some(declared), None)],
            vec![bind("FR-9-AC-1", "unit", &["t::a"])],
            vec![run_of("unit", Some("test-run"), vec![pass("t::a")])],
        );
        audited.catalog = catalog;
        report(&audited)
    };
    let flagged = build("model-checking", Some(catalog()));
    assert_eq!(
        of_kind(&flagged, "method-conformance", "FR-9-AC-1").len(),
        1
    );
    let test_class = build("Test", Some(catalog()));
    assert_eq!(
        of_kind(&test_class, "method-conformance", "FR-9-AC-1").len(),
        0
    );
    let no_catalog = build("model-checking", None);
    assert!(no_catalog.findings.is_empty(), "{:?}", no_catalog.findings);
}

/// A criticality demanding two independent methods is satisfied by two suites
/// and not by two symbols in one, and does not apply below the threshold.
#[trace("FR-032-AC-7", "FR-032-AC-8")]
#[test]
fn two_independent_methods_means_two_suites_not_two_symbols() {
    let build = |criticality: &str, bindings: Vec<Binding>| {
        let mut audited = input(
            vec![ob_with("FR-9-AC-1", None, Some(criticality))],
            bindings,
            vec![
                run_of("unit", None, vec![pass("t::a"), pass("t::b")]),
                run_of("prop", None, vec![pass("t::c")]),
            ],
        );
        audited.multiplicity_requires = Some(vec!["P0".to_owned()]);
        report(&audited)
    };
    let one_suite = build("P0", vec![bind("FR-9-AC-1", "unit", &["t::a", "t::b"])]);
    assert_eq!(
        of_kind(&one_suite, "insufficient-multiplicity", "FR-9-AC-1").len(),
        1
    );
    let two_suites = build(
        "P0",
        vec![
            bind("FR-9-AC-1", "unit", &["t::a"]),
            bind("FR-9-AC-1", "prop", &["t::c"]),
        ],
    );
    assert_eq!(
        of_kind(&two_suites, "insufficient-multiplicity", "FR-9-AC-1").len(),
        0
    );
    let below = build("P1", vec![bind("FR-9-AC-1", "unit", &["t::a"])]);
    assert_eq!(
        of_kind(&below, "insufficient-multiplicity", "FR-9-AC-1").len(),
        0
    );
}

/// A suite whose bound test was skipped, and a scan, are no second method.
#[trace("FR-032-AC-8")]
#[test]
fn only_a_suite_with_a_passed_test_is_a_second_method() {
    let bound = |suite: &str, test: &[&str]| {
        vec![
            bind("FR-9-AC-1", "unit", &["t::a"]),
            bind("FR-9-AC-1", suite, test),
        ]
    };
    for (bindings, expected) in [
        (bound("passed", &["t::c"]), 0),
        (bound("skipped", &["t::c"]), 1),
        (bound("scanner", &[]), 1),
    ] {
        let mut audited = input(
            vec![ob_with("FR-9-AC-1", None, Some("P0"))],
            bindings,
            vec![
                run_of("unit", None, vec![pass("t::a")]),
                run_of("passed", None, vec![pass("t::c")]),
                run_of(
                    "skipped",
                    None,
                    vec![RunEntry::new("t::c", Outcome::Skip), pass("t::other")],
                ),
            ],
        );
        audited.scans = Some(vec![scan_of("scanner", 3)]);
        audited.multiplicity_requires = Some(vec!["P0".to_owned()]);
        let out = report(&audited);
        let found = of_kind(&out, "insufficient-multiplicity", "FR-9-AC-1");
        assert_eq!(found.len(), expected, "{:?}", out.findings);
    }
}

/// A run declaring no evidence kind is not judged: the question cannot be
/// asked, which is different from the answer being yes.
#[trace("FR-032-AC-9")]
#[test]
fn a_run_declaring_no_kind_is_not_judged_for_conformance() {
    let build = |kind: Option<&str>| {
        let mut audited = input(
            vec![ob_with("FR-9-AC-1", Some("model-checking"), None)],
            vec![bind("FR-9-AC-1", "unit", &["t::a"])],
            vec![run_of("unit", kind, vec![pass("t::a")])],
        );
        audited.catalog = Some(catalog());
        report(&audited)
    };
    assert_eq!(build(None).findings.len(), 0);
    assert_eq!(build(Some("")).findings.len(), 0);
    assert_eq!(
        of_kind(&build(Some("test-run")), "method-conformance", "FR-9-AC-1").len(),
        1,
        "the same run, once it declares a mismatching kind, is judged"
    );
    let matching = build(Some("analysis-report"));
    assert_eq!(
        of_kind(&matching, "method-conformance", "FR-9-AC-1").len(),
        0
    );
}

/// A declared method matching neither a catalog id nor a class is reported.
#[trace("FR-032-AC-10")]
#[test]
fn an_undeclared_method_is_reported_as_unknown() {
    let mut audited = input(
        vec![
            ob_with("FR-9-AC-1", Some("Smoke (TC-1)"), None),
            ob_with("FR-9-AC-2", Some("unit-testing"), None),
            ob_with("FR-9-AC-3", Some("analysis"), None),
        ],
        vec![],
        vec![],
    );
    audited.catalog = Some(catalog());
    let out = report(&audited);
    assert_eq!(of_kind(&out, "unknown-method", "FR-9-AC-1").len(), 1);
    assert_eq!(of_kind(&out, "unknown-method", "FR-9-AC-2").len(), 0);
    assert_eq!(of_kind(&out, "unknown-method", "FR-9-AC-3").len(), 0);
}

/// The catalog is merged from exactly the module roots supplied: an ambient
/// module cannot extend an explicit set, and the supplied order decides which
/// module wins a colliding id.
#[trace("FR-032-AC-12")]
#[test]
fn an_explicit_module_set_supplies_the_catalog_and_ambient_modules_cannot_extend_it() {
    let manifest = |name: &str, id: &str| {
        format!(
            "name: {name}\nverification_catalog:\n  {id}:\n    name: {id}\n    class: Test\n  shared:\n    name: from-{name}\n    class: Test\n"
        )
    };
    let source = MemoryModuleCatalogSource::new()
        .with_module("/ambient", manifest("ambient", "ambient-only"))
        .with_module("/first", manifest("first", "first-only"))
        .with_module("/second", manifest("second", "second-only"));
    let explicit = [
        ModuleRoot::candidate("/second"),
        ModuleRoot::candidate("/first"),
    ];
    let merged = load_method_catalog_from(&source, &explicit);
    let ids: Vec<&str> = merged.methods.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["first-only", "second-only", "shared"]);
    let shared = merged.methods.iter().find(|m| m.id == "shared").unwrap();
    assert_eq!(
        shared.module_name, "second",
        "the first supplied module wins"
    );
    assert_eq!(merged.duplicates[0].modules, ["second", "first"]);
}

/// `unknown-method` is evaluated before the binding guard: an unbound
/// obligation with an uncatalogued method is both undischarged and unknown.
#[trace("FR-032-AC-14")]
#[test]
fn unknown_method_fires_whatever_the_evidence_state() {
    let mut audited = input(
        vec![ob_with("FR-9-AC-1", Some("Smoke"), None)],
        vec![],
        vec![],
    );
    audited.catalog = Some(catalog());
    let out = report(&audited);
    assert_eq!(of_kind(&out, "undischarged", "FR-9-AC-1").len(), 1);
    assert_eq!(of_kind(&out, "unknown-method", "FR-9-AC-1").len(), 1);
}

fn injection(suite: &str, symbol: &str, injects: &[&str]) -> MockInjection {
    MockInjection {
        suite: SuiteId::new(suite),
        symbol: SymbolId::new(symbol),
        injects: injects.iter().map(|name| (*name).to_owned()).collect(),
        path: Some("tests/parser.rs".to_owned()),
        line: Some(42),
    }
}

/// An obligation discharged only by tests injecting a stand-in for its own
/// subject is `mocked-confirmation` at medium, with the locus; one real suite
/// alongside a mocked one is ordinary test design.
#[trace("FR-032-AC-15")]
#[test]
fn only_mocked_bindings_make_a_mocked_confirmation() {
    let statement = "the parser SHALL reject malformed input";
    let build = |bindings: Vec<Binding>, injections: Vec<MockInjection>| {
        let mut audited = input(
            vec![ob("FR-9-AC-1", statement)],
            bindings,
            vec![
                run_of("unit", None, vec![pass("t::mocked")]),
                run_of("real", None, vec![pass("t::real")]),
            ],
        );
        audited.injections = Some(injections);
        report(&audited)
    };
    let stand_in = injection("unit", "t::mocked", &["fake_parser_reject"]);

    let only_mocked = build(
        vec![bind("FR-9-AC-1", "unit", &["t::mocked"])],
        vec![stand_in.clone()],
    );
    let found = of_kind(&only_mocked, "mocked-confirmation", "FR-9-AC-1");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Some(Severity::medium()));
    assert_eq!(found[0].path.as_deref(), Some("tests/parser.rs"));
    assert_eq!(found[0].line, Some(42));
    assert_eq!(found[0].symbol.as_deref(), Some("t::mocked"));

    let mixed = build(
        vec![
            bind("FR-9-AC-1", "unit", &["t::mocked"]),
            bind("FR-9-AC-1", "real", &["t::real"]),
        ],
        vec![stand_in],
    );
    assert_eq!(of_kind(&mixed, "mocked-confirmation", "FR-9-AC-1").len(), 0);

    let unrelated = build(
        vec![bind("FR-9-AC-1", "unit", &["t::mocked"])],
        vec![injection("unit", "t::mocked", &["clock", "tempdir"])],
    );
    assert_eq!(
        of_kind(&unrelated, "mocked-confirmation", "FR-9-AC-1").len(),
        0
    );
}

fn mocked_findings(statement: &str, stand_in: &str) -> usize {
    let mut audited = input(
        vec![ob("FR-9-AC-1", statement)],
        vec![bind("FR-9-AC-1", "unit", &["t::mocked"])],
        vec![run_of("unit", None, vec![pass("t::mocked")])],
    );
    audited.injections = Some(vec![injection("unit", "t::mocked", &[stand_in])]);
    of_kind(&report(&audited), "mocked-confirmation", "FR-9-AC-1").len()
}

#[trace("FR-032-AC-57", "FR-032-AC-15")]
#[test]
fn audit_reports_a_camel_case_mock_of_the_criterion_subject() {
    let brake = "The emergency brake stops the press.";
    for stand_in in [
        "MockBrake::new",
        "FakePress::new",
        "MockEmergencyBrake::new",
        "MockBrake::default",
        "MockBrake::with_pressure_limit",
        "MockBrake2::new",
        "MockBrake",
        "mockBrake",
        "BrakeMock",
        "mock_brake",
        "Mock::brake",
        "Brake::allow",
        "MockBrakeController",
        "MockBrakeController::new",
        "FakePressDriver",
    ] {
        assert_eq!(mocked_findings(brake, stand_in), 1, "{stand_in}");
    }
    let client = "The HTTP client retries a request.";
    assert_eq!(mocked_findings(client, "HTTPClientMock"), 1);
    assert_eq!(mocked_findings("HTTPClient retries.", "HTTPClientMock"), 1);
}

/// A mock of something else, and a mock whose name only touches the subject.
#[trace("FR-032-AC-57", "FR-032-AC-15")]
#[test]
fn a_camel_case_mock_of_something_else_is_not_reported() {
    let brake = "The emergency brake stops the press.";
    for stand_in in [
        "MockClock::new",
        "FakeFileSystem::new",
        "MockBrakeFluidStore::new",
        "MockPressure::new",
        "MockBrakes::new",
        "Mock::new",
        "Mockbrake::new",
        "MockClockController",
    ] {
        assert_eq!(mocked_findings(brake, stand_in), 0, "{stand_in}");
    }
}

/// Names whose case the criterion does not repeat matched as one word.
#[trace("FR-032-AC-57")]
#[test]
fn a_name_that_matched_as_one_word_still_matches() {
    for (statement, stand_in) in [
        ("The GitHub token is refused.", "Github::allow"),
        ("The github token is refused.", "GitHub::allow"),
        ("A sha256 mismatch is refused.", "Sha256::allow"),
    ] {
        assert_eq!(mocked_findings(statement, stand_in), 1, "{stand_in}");
    }
}

/// `stops` and `press::stops` are two results of one run: the stand-in of the
/// first says nothing of the second, although the names join.
#[trace("FR-032-AC-43", "FR-032-AC-15")]
#[test]
fn a_stand_in_of_one_result_is_not_reported_for_another() {
    let build = |results: &[&str]| {
        let entries = results.iter().map(|name| pass(name)).collect();
        let mut audited = input(
            vec![ob("FR-9-AC-1", "the parser SHALL reject malformed input")],
            vec![bind("FR-9-AC-1", "unit", &["press::stops"])],
            vec![run_of("unit", None, entries)],
        );
        audited.injections = Some(vec![injection("unit", "stops", &["fake_parser_reject"])]);
        let report = report(&audited);
        of_kind(&report, "mocked-confirmation", "FR-9-AC-1").len()
    };
    assert_eq!(build(&["press::stops", "stops"]), 0);
    assert_eq!(build(&["press::stops"]), 1);
}

/// The auditor skips a check it cannot perform when the catalog is absent.
#[trace("FR-032-CON-3")]
#[test]
fn an_absent_catalog_removes_the_method_check() {
    let mut audited = input(
        vec![ob_with("FR-9-AC-1", Some("Smoke"), None)],
        vec![bind("FR-9-AC-1", "unit", &["t::a"])],
        vec![run_of("unit", None, vec![pass("t::a")])],
    );
    audited.catalog = None;
    let out = report(&audited);
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert_eq!(out.healthy, ["FR-9-AC-1"]);
}

// ── FR-039 ────────────────────────────────────────────────────────────────

fn floor(entries: &[(&str, f64)]) -> BTreeMap<String, f64> {
    entries
        .iter()
        .map(|(criticality, value)| ((*criticality).to_owned(), *value))
        .collect()
}

/// One P0 obligation bound to one suite whose run holds the given entries.
fn mutation_audit(
    entries: Vec<RunEntry>,
    floors: Option<BTreeMap<String, f64>>,
    criticality: &str,
) -> AuditReport {
    let symbols: Vec<String> = entries
        .iter()
        .map(|entry| entry.symbol.as_str().to_owned())
        .collect();
    let symbol_refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
    let mut audited = input(
        vec![ob_with("FR-9-AC-1", None, Some(criticality))],
        vec![bind("FR-9-AC-1", "mutants", &symbol_refs)],
        vec![run_of("mutants", None, entries)],
    );
    audited.mutation_floor = floors;
    report(&audited)
}

fn mutation_kinds(out: &AuditReport) -> Vec<&str> {
    out.findings
        .iter()
        .filter(|finding| finding.kind.ends_with("mutation-score"))
        .map(|finding| finding.kind.as_str())
        .collect()
}

/// With no floor declared, no mutation finding is produced whatever the score.
#[trace("FR-039-AC-1", "FR-039-CON-2")]
#[test]
fn no_declared_floor_produces_no_mutation_finding() {
    let out = mutation_audit(
        vec![scored(
            "t::a",
            Outcome::Pass,
            0.0,
            Some(MUTATION_SCORE_METRIC),
        )],
        None,
        "P0",
    );
    assert_eq!(mutation_kinds(&out).len(), 0);
    assert_eq!(out.healthy, ["FR-9-AC-1"]);
}

/// A bound score below the floor is reported at medium.
#[trace("FR-039-AC-2")]
#[test]
fn a_score_below_the_floor_is_reported_at_medium() {
    let out = mutation_audit(
        vec![scored(
            "t::a",
            Outcome::Pass,
            0.5,
            Some(MUTATION_SCORE_METRIC),
        )],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    let found = of_kind(&out, "insufficient-mutation-score", "FR-9-AC-1");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Some(Severity::medium()));
}

/// A score exactly at the floor is accepted.
#[trace("FR-039-AC-3")]
#[test]
fn a_score_exactly_at_the_floor_is_accepted() {
    let out = mutation_audit(
        vec![scored(
            "t::a",
            Outcome::Pass,
            0.8,
            Some(MUTATION_SCORE_METRIC),
        )],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert_eq!(mutation_kinds(&out).len(), 0);
}

/// The judgement is on the weakest bound symbol, not the mean.
#[trace("FR-039-AC-4")]
#[test]
fn the_weakest_symbol_decides_not_the_mean() {
    let out = mutation_audit(
        vec![
            scored("t::strong", Outcome::Pass, 1.0, Some(MUTATION_SCORE_METRIC)),
            scored("t::weak", Outcome::Pass, 0.7, Some(MUTATION_SCORE_METRIC)),
        ],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    let found = of_kind(&out, "insufficient-mutation-score", "FR-9-AC-1");
    assert_eq!(
        found.len(),
        1,
        "the mean 0.85 clears the floor; the worst 0.7 does not"
    );
    assert!(found[0].summary.contains("0.7"), "{}", found[0].summary);
}

/// A demanded floor with nothing measured is its own finding, distinct from
/// `undischarged`; a passing run or coverage never stands in for a score.
#[trace("FR-039-AC-5", "FR-039-CON-3")]
#[test]
fn a_demanded_floor_with_nothing_measured_is_unmeasured_not_undischarged() {
    let out = mutation_audit(vec![pass("t::a")], Some(floor(&[("P0", 0.8)])), "P0");
    assert_eq!(
        of_kind(&out, "unmeasured-mutation-score", "FR-9-AC-1").len(),
        1
    );
    assert_eq!(of_kind(&out, "undischarged", "FR-9-AC-1").len(), 0);
    assert!(!out.healthy.contains(&"FR-9-AC-1".to_owned()));
}

/// A skipped symbol's absent score is not read as zero.
#[trace("FR-039-AC-6")]
#[test]
fn a_skipped_symbols_score_is_not_read_as_zero() {
    let out = mutation_audit(
        vec![
            scored(
                "t::skipped",
                Outcome::Skip,
                0.0,
                Some(MUTATION_SCORE_METRIC),
            ),
            scored("t::ran", Outcome::Pass, 0.9, Some(MUTATION_SCORE_METRIC)),
        ],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert!(mutation_kinds(&out).is_empty(), "{:?}", out.findings);
}

/// A floor applies only to the criticality it names.
#[trace("FR-039-AC-7")]
#[test]
fn a_floor_applies_only_to_the_criticality_it_names() {
    let weak = || {
        vec![scored(
            "t::a",
            Outcome::Pass,
            0.1,
            Some(MUTATION_SCORE_METRIC),
        )]
    };
    let other = mutation_audit(weak(), Some(floor(&[("P0", 0.8)])), "P1");
    assert_eq!(mutation_kinds(&other).len(), 0);
    let named = mutation_audit(weak(), Some(floor(&[("P0", 0.8)])), "P0");
    assert_eq!(mutation_kinds(&named), ["insufficient-mutation-score"]);
}

/// A score whose entry declares another metric, or none, is not compared
/// against the floor.
#[trace("FR-039-AC-10")]
#[test]
fn a_score_labelled_with_another_metric_is_not_compared() {
    let out = mutation_audit(
        vec![
            scored(
                "t::mutants",
                Outcome::Pass,
                0.9,
                Some(MUTATION_SCORE_METRIC),
            ),
            scored("t::latency", Outcome::Pass, 0.1, Some("latency-ms")),
            scored("t::unlabelled", Outcome::Pass, 0.2, None),
        ],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert!(mutation_kinds(&out).is_empty(), "{:?}", out.findings);
}

/// The floor filters on the entry's metric, never on the run's tool name: a
/// labelled score from a tool no catalog lists is judged like any other.
#[trace("FR-039-AC-11")]
#[test]
fn the_metric_and_not_the_tool_decides_whether_a_score_is_judged() {
    let mut audited = input(
        vec![ob_with("FR-9-AC-1", None, Some("P0"))],
        vec![bind("FR-9-AC-1", "mutants", &["t::a"])],
        vec![RunRecord {
            tool: "a-mutation-tool-nobody-lists".to_owned(),
            ..run_of(
                "mutants",
                None,
                vec![scored(
                    "t::a",
                    Outcome::Pass,
                    0.5,
                    Some(MUTATION_SCORE_METRIC),
                )],
            )
        }],
    );
    audited.mutation_floor = Some(floor(&[("P0", 0.8)]));
    let out = report(&audited);
    assert_eq!(mutation_kinds(&out), ["insufficient-mutation-score"]);
}

/// The check reads no catalog, and an entry without a metric is not a mutation
/// score even when the run's tool is a mutation tool.
#[trace("FR-039-AC-12")]
#[test]
fn an_unlabelled_entry_is_not_a_score_whatever_the_tool_says() {
    let mut audited = input(
        vec![ob_with("FR-9-AC-1", None, Some("P0"))],
        vec![bind("FR-9-AC-1", "mutants", &["t::a"])],
        vec![RunRecord {
            tool: "cargo-mutants".to_owned(),
            ..run_of(
                "mutants",
                None,
                vec![scored("t::a", Outcome::Pass, 1.0, None)],
            )
        }],
    );
    audited.mutation_floor = Some(floor(&[("P0", 0.8)]));
    assert!(audited.catalog.is_none());
    let out = report(&audited);
    assert_eq!(mutation_kinds(&out), ["unmeasured-mutation-score"]);
}

// ── FR-035 ────────────────────────────────────────────────────────────────

fn configured(symbol: &str, pairs: &[(&str, &str)]) -> RunEntry {
    RunEntry {
        config: Some(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        ),
        ..pass(symbol)
    }
}

fn space_audit(statement: &str, entries: Vec<RunEntry>) -> AuditReport {
    let symbols: Vec<String> = entries
        .iter()
        .map(|entry| entry.symbol.as_str().to_owned())
        .collect();
    let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
    report(&input(
        vec![ob("FR-9-AC-1", statement)],
        vec![bind("FR-9-AC-1", "matrix", &refs)],
        vec![run_of("matrix", None, entries)],
    ))
}

const SPACE: &str = "2-way over a(1|2) b(3|4)";

/// `audit` reports `combinatorial-gap` naming the missing combinations, and the
/// finding is `medium`.
#[trace("FR-035-AC-9", "FR-035-CON-3")]
#[test]
fn an_incomplete_covering_array_is_a_medium_gap_naming_the_missing_combinations() {
    let out = space_audit(
        SPACE,
        vec![
            configured("t::one", &[("a", "1"), ("b", "3")]),
            configured("t::two", &[("a", "2"), ("b", "4")]),
        ],
    );
    let found = of_kind(&out, "combinatorial-gap", "FR-9-AC-1");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].severity, Some(Severity::medium()));
    assert!(
        found[0].summary.contains("a=1 & b=4"),
        "{}",
        found[0].summary
    );
    assert!(
        found[0].summary.contains("a=2 & b=3"),
        "{}",
        found[0].summary
    );
    assert!(
        !found[0].summary.contains("a=1 & b=3"),
        "{}",
        found[0].summary
    );
}

/// An obligation whose demanded combinations all ran is healthy.
#[trace("FR-035-AC-10")]
#[test]
fn an_obligation_whose_combinations_all_ran_is_healthy() {
    let out = space_audit(
        SPACE,
        vec![
            configured("t::1", &[("a", "1"), ("b", "3")]),
            configured("t::2", &[("a", "1"), ("b", "4")]),
            configured("t::3", &[("a", "2"), ("b", "3")]),
            configured("t::4", &[("a", "2"), ("b", "4")]),
        ],
    );
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert_eq!(out.healthy, ["FR-9-AC-1"]);
}

/// An obligation declaring no configuration space produces no combinatorial
/// finding.
#[trace("FR-035-AC-11")]
#[test]
fn an_obligation_with_no_declared_space_produces_no_combinatorial_finding() {
    let out = space_audit("the system SHALL do the thing", vec![pass("t::a")]);
    assert!(
        out.findings
            .iter()
            .all(|finding| finding.kind != "combinatorial-gap")
    );
    assert_eq!(out.healthy, ["FR-9-AC-1"]);
}

/// A combination in which the bound test was skipped, or which another test ran, is
/// named as missing.
#[trace("FR-035-AC-13")]
#[test]
fn a_skipped_or_unbound_result_reaches_no_combination() {
    let result = |symbol, outcome, a, b| RunEntry {
        outcome,
        ..configured(symbol, &[("a", a), ("b", b)])
    };
    for (symbol, outcome) in [("t::own", Outcome::Skip), ("t::other", Outcome::Pass)] {
        let entries = vec![
            result("t::own", Outcome::Pass, "1", "3"),
            result(symbol, outcome, "1", "4"),
            result(symbol, outcome, "2", "3"),
            result(symbol, outcome, "2", "4"),
        ];
        let out = report(&input(
            vec![ob("FR-9-AC-1", SPACE)],
            vec![bind("FR-9-AC-1", "matrix", &["t::own"])],
            vec![run_of("matrix", None, entries)],
        ));
        let found = of_kind(&out, "combinatorial-gap", "FR-9-AC-1");
        assert_eq!(found.len(), 1, "{symbol}: {out:?}");
        for gap in ["a=1 & b=4", "a=2 & b=3", "a=2 & b=4"] {
            assert!(found[0].summary.contains(gap), "{}", found[0].summary);
        }
        assert_eq!(out.healthy.len(), 0);
    }
}

// ── FR-039 surviving mutants ──────────────────────────────────────────────

fn with_survivors(symbol: &str, score: f64, count: usize) -> RunEntry {
    RunEntry {
        path: symbol.split_once("::").map(|(file, _)| file.to_owned()),
        survivors: Some(
            (0..count)
                .map(|n| Survivor::new(Some(10 + n as u64), &format!("replace {symbol} body {n}")))
                .collect(),
        ),
        ..scored(symbol, Outcome::Pass, score, Some(MUTATION_SCORE_METRIC))
    }
}

fn survivors(out: &AuditReport) -> Vec<&Finding> {
    of_kind(out, "surviving-mutant", "FR-9-AC-1")
}

/// A missed floor reports each recorded survivor with its locus.
#[trace("FR-039-AC-14")]
#[test]
fn a_missed_floor_reports_each_recorded_survivor() {
    let out = mutation_audit(
        vec![with_survivors("src/a.rs::f", 0.5, 2)],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert_eq!(
        of_kind(&out, "insufficient-mutation-score", "FR-9-AC-1").len(),
        1
    );
    let found = survivors(&out);
    assert_eq!(found.len(), 2);
    for finding in &found {
        assert_eq!(finding.severity, Some(Severity::medium()));
        assert_eq!(finding.path.as_deref(), Some("src/a.rs"));
        assert_eq!(finding.symbol.as_deref(), Some("src/a.rs::f"));
    }
    assert_eq!(found[0].line, Some(10));
    assert!(found[1].summary.contains("replace src/a.rs::f body 1"));
}

/// Survivors are findings only beside a missed floor, for a scored, unskipped
/// symbol that is itself below the floor, in a bound suite.
#[trace("FR-039-AC-15")]
#[test]
fn no_survivor_findings_unless_the_floor_is_missed() {
    let met = mutation_audit(
        vec![with_survivors("src/a.rs::f", 0.9, 1)],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert_eq!(survivors(&met), [] as [&quoin_finding_types::Finding; 0]);
    let undeclared = mutation_audit(vec![with_survivors("src/a.rs::f", 0.1, 1)], None, "P0");
    assert_eq!(
        survivors(&undeclared),
        [] as [&quoin_finding_types::Finding; 0]
    );
    let skipped = RunEntry {
        outcome: Outcome::Skip,
        ..with_survivors("src/s.rs::s", 0.0, 1)
    };
    let out = mutation_audit(
        vec![skipped, with_survivors("src/a.rs::f", 0.5, 1)],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    let found = survivors(&out);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].symbol.as_deref(), Some("src/a.rs::f"));
}

/// An obligation reports at most 25 survivors.
#[trace("FR-039-AC-16")]
#[test]
fn survivor_findings_are_bounded_per_obligation() {
    let out = mutation_audit(
        vec![
            with_survivors("src/a.rs::f", 0.1, 25),
            with_survivors("src/b.rs::g", 0.1, 25),
        ],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert_eq!(survivors(&out).len(), 25);
}

/// Unmeasured scores and unbound suites yield no survivor findings; a symbol
/// that meets the floor yields none beside one that misses it.
#[trace("FR-039-AC-15")]
#[test]
fn survivors_come_only_from_failing_symbols_of_bound_suites() {
    let unmeasured = mutation_audit(
        vec![RunEntry {
            survivors: Some(vec![Survivor::new(Some(1), "replace x")]),
            ..pass("src/a.rs::f")
        }],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    assert_eq!(
        of_kind(&unmeasured, "unmeasured-mutation-score", "FR-9-AC-1").len(),
        1
    );
    assert_eq!(
        survivors(&unmeasured),
        [] as [&quoin_finding_types::Finding; 0]
    );

    let mut audited = input(
        vec![ob_with("FR-9-AC-1", None, Some("P0"))],
        vec![bind("FR-9-AC-1", "mutants", &["src/a.rs::f"])],
        vec![
            run_of(
                "mutants",
                None,
                vec![
                    with_survivors("src/a.rs::f", 0.5, 1),
                    with_survivors("src/ok.rs::good", 0.9, 2),
                ],
            ),
            run_of("other", None, vec![with_survivors("src/o.rs::o", 0.0, 3)]),
        ],
    );
    audited.mutation_floor = Some(floor(&[("P0", 0.8)]));
    let out = report(&audited);
    let found = survivors(&out);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].symbol.as_deref(), Some("src/a.rs::f"));
}

/// The cap cuts the least-bad survivors: failing symbols are taken worst first.
#[trace("FR-039-AC-16")]
#[test]
fn the_cap_keeps_the_worst_failing_symbols_survivors() {
    let out = mutation_audit(
        vec![
            with_survivors("src/a.rs::aaa", 0.7, 25),
            with_survivors("src/z.rs::zzz", 0.1, 3),
        ],
        Some(floor(&[("P0", 0.8)])),
        "P0",
    );
    let found = survivors(&out);
    assert_eq!(found.len(), 25);
    assert_eq!(
        found
            .iter()
            .filter(|finding| finding.symbol.as_deref() == Some("src/z.rs::zzz"))
            .count(),
        3
    );
}

fn unbacked(symbol: &str, reason: UnbackedReason) -> UnbackedTest {
    UnbackedTest {
        obligation: "FR-9-AC-1".to_owned(),
        suite: "unit".to_owned(),
        symbol: symbol.to_owned(),
        reason,
        failed: false,
        skipped: false,
        unread: String::new(),
        candidates: String::new(),
    }
}

/// With nothing counted, one undecided test makes the criterion not evaluated
/// and withdrawn tests alone leave it undischarged; both name the tests. One
/// counted test decides alone.
#[trace("FR-032-AC-32", "FR-032-AC-33")]
#[test]
fn stored_tests_that_do_not_count_are_named_and_decide_nothing_beside_one_that_does() {
    let id = "FR-9-AC-1";
    let gone = unbacked("t::gone", UnbackedReason::TestRemoved);
    let unknown = unbacked("t::unknown", UnbackedReason::OriginNotRecorded);
    let audited = |bindings: Vec<Binding>, tests: &[&UnbackedTest]| {
        report(&AuditInput {
            unbacked_tests: tests.iter().map(|test| (*test).clone()).collect(),
            ..input(
                vec![ob(id, "the system SHALL do the thing")],
                bindings,
                vec![run_of("unit", None, vec![pass("t::counts")])],
            )
        })
    };

    let out = audited(vec![], &[&gone, &unknown]);
    assert_eq!(out.findings.len(), 0, "{:?}", out.findings);
    assert_eq!(out.healthy, Vec::<String>::new());
    assert_eq!(out.unevaluated.len(), 1);
    assert_eq!(out.unevaluated[0].check, "test-origin");
    assert_eq!(out.unevaluated[0].suites, ["unit"]);
    assert_eq!(out.unevaluated[0].reason, unknown.to_string());

    let out = audited(vec![], &[&gone]);
    assert_eq!(out.unevaluated.len(), 0, "{:?}", out.unevaluated);
    assert_eq!(
        of_kind(&out, "undischarged", id)[0].summary,
        "no evidence is bound to FR-9-AC-1; unit:t::gone is withdrawn: the test is no longer in the source"
    );

    let out = audited(vec![bind(id, "unit", &["t::counts"])], &[&gone, &unknown]);
    assert_eq!(out.healthy, [id]);
    assert_eq!(out.unbacked_tests, [gone, unknown]);
}

/// An undecided test does not hide that the monitoring sessions of its criterion
/// fail: the report has the finding and the check.
#[trace("FR-032-AC-33", "FR-032-AC-51", "FR-032-AC-53")]
#[test]
fn an_undecided_test_does_not_hide_a_monitoring_session() {
    let id = "FR-9-AC-1";
    let unknown = unbacked("t::unknown", UnbackedReason::OriginNotRecorded);
    for fault in [Fault::OpenViolation, Fault::NotAPass] {
        let fault = SessionFault {
            obligation: id.to_owned(),
            suite: "ward".to_owned(),
            timestamp: Some("2026-12-22T00:00:00.000Z".to_owned()),
            symbol: "session".to_owned(),
            fault,
            text: "is what the session says".to_owned(),
        };
        let named = fault.to_string();
        let out = report(&AuditInput {
            unbacked_tests: vec![unknown.clone()],
            monitoring: Some(MonitoringReport {
                faults: vec![fault],
                ..MonitoringReport::default()
            }),
            ..input(
                vec![ob(id, "the system SHALL do the thing")],
                vec![],
                vec![],
            )
        });
        assert_eq!(out.healthy, Vec::<String>::new());
        assert_eq!(out.unevaluated.len(), 1, "{:?}", out.unevaluated);
        assert_eq!(out.unevaluated[0].check, "test-origin");
        assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
        let summary = &of_kind(&out, "undischarged", id)[0].summary;
        assert!(summary.contains(&unknown.to_string()), "{summary}");
        assert!(summary.contains(&named), "{summary}");
    }
}

/// Any mix of evidence for one obligation over two suites: which suite is bound, what
/// each run holds, which suite has a scan, and what was inspected.
fn any_store() -> impl Strategy<Value = AuditInput> {
    let symbol = || prop::sample::select(vec!["t::a", "t::b"]);
    let outcome = prop::sample::select(vec![
        Outcome::Pass,
        Outcome::Fail,
        Outcome::Error,
        Outcome::Skip,
    ]);
    let entry = (symbol(), outcome).prop_map(|(symbol, outcome)| RunEntry::new(symbol, outcome));
    let run = prop::option::of(prop::collection::vec(entry, 0..4));
    let bound = prop::option::of(prop::collection::vec(symbol(), 0..3));
    let scan = prop::option::of((0..2_u64, 0..3_usize));
    let suite = (bound, run, scan, any::<bool>());
    let statement = prop::sample::select(vec!["the system SHALL do the thing", SPACE]);
    let method = prop::sample::select(vec![None, Some("unit-testing"), Some("Folklore")]);
    let unbacked = any::<bool>();
    (statement, method, [suite.clone(), suite], unbacked).prop_map(
        |(statement, method, suites, unbacked)| {
            let obligation = Obligation {
                method: method.map(str::to_owned),
                ..ob("FR-9-AC-1", statement)
            };
            let mut store = input(vec![obligation], vec![], vec![]);
            store.catalog = Some(catalog());
            let (mut inspected, mut scans, mut vacuous) = (vec![], vec![], vec![]);
            for (name, (bound, run, scan, is_inspected)) in ["one", "two"].iter().zip(suites) {
                let bound = bound.map(|symbols| bind("FR-9-AC-1", name, &symbols));
                store.bindings.extend(bound);
                store
                    .runs
                    .extend(run.map(|entries| run_of(name, Some("test-run"), entries)));
                if let Some((rules, findings)) = scan {
                    let mut scan = scan_of(name, rules);
                    scan.findings = vec![ScanFinding::new("S001"); findings];
                    scans.push(scan);
                    vacuous.extend((rules == 0).then(|| (*name).to_owned()));
                }
                inspected.extend(is_inspected.then(|| (*name).to_owned()));
            }
            store.mock_inspection_suites = Some(inspected);
            store.scans = Some(scans);
            store.vacuous_scan_suites = Some(vacuous);
            if unbacked {
                store.unbacked_tests = vec![UnbackedTest {
                    obligation: "FR-9-AC-1".to_owned(),
                    suite: "one".to_owned(),
                    symbol: "t::a".to_owned(),
                    reason: UnbackedReason::SeveralTests,
                    failed: false,
                    skipped: false,
                    unread: String::new(),
                    candidates: "tests/a.rs, tests/b.rs".to_owned(),
                }];
            }
            store
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    /// The report is never silent about an obligation: it is healthy, or a finding or a
    /// check that is not evaluated names it, and never both.
    #[trace("FR-032-AC-58")]
    #[test]
    fn every_obligation_is_in_exactly_one_audit_list(store in any_store()) {
        let out = report(&store);
        let is_healthy = out.healthy == ["FR-9-AC-1"];
        let is_open = !out.findings.is_empty() || !out.unevaluated.is_empty();
        prop_assert!(is_healthy != is_open, "{out:?}");
    }
}
