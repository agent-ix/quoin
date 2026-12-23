// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Whether a criterion is healthy, over generated evidence stores: the files are
//! written, read back, judged and audited, and the audit is compared with the
//! model.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::trace;
use proptest::prelude::*;
use proptest::strategy::ValueTree as _;
use proptest::test_runner::{TestCaseResult, TestRunner};
use quoin_auditor::audit::{AuditInput, audit};
use quoin_evidence::monitoring::{
    ClosedBy, Closing, SessionKey, SessionResult, ViolationStanding, judge_sessions, read_result,
    session_run, session_symbol,
};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::{latest_runs, read_sessions};
use quoin_evidence::types::{Binding, Outcome as Entry};
use quoin_evidence::{ObligationId, SuiteId, SymbolId};
use quoin_finding_types::StaleCause;
use quoin_quire_types::Obligation;
use serde_json::{Value, json};

use super::cases;
use super::drive::{CONTRACTS, SOURCE, stamp};
use super::model::{self, Fault, Files, Outcome, Record};

const CASES: u32 = 2_048;
const CLAUSE: &str = "AccessIsAudited";
const CRITERIA: [&str; 2] = ["FR-1-AC-1", "FR-1-AC-2"];

/// What is wrong with a session of which both files are there.
#[derive(Clone, Copy, Debug)]
enum Damage {
    DocumentChanged,
    DocumentRepeatsAMember,
    DocumentCut,
    EntryOutcome,
    EntryDigest,
    RunVersion,
}

/// An attestation that lists files of the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attested {
    No,
    /// It lists what is there, by an admitted signer.
    Rightly,
    OtherCriterion,
    /// It lists the files of a session of another time.
    OtherSession,
    SignerNotAdmitted,
    /// It lists the run and not the document.
    RunOnly,
    /// It lists both, and the document was there when it was introduced.
    WithDocument,
}

impl Attested {
    fn closes(self, files: Files) -> bool {
        match self {
            Self::No | Self::OtherCriterion | Self::OtherSession | Self::SignerNotAdmitted => false,
            Self::Rightly => true,
            Self::RunOnly => files == Files::NoDocument,
            Self::WithDocument => files != Files::NoDocument,
        }
    }
}

/// One session with everything that its files need. `record.closed` follows from
/// `attested`.
#[derive(Clone, Copy, Debug)]
struct Made {
    record: Record,
    damage: Damage,
    attested: Attested,
}

#[derive(Clone, Debug)]
struct Suite {
    sessions: Vec<Made>,
    /// A person removed every file of its sessions and left the bindings.
    removed: bool,
    /// The first criterion is bound to it, whatever its sessions name.
    bound_anyway: bool,
}

#[derive(Clone, Debug)]
struct World {
    suites: Vec<Suite>,
    inspected: bool,
}

fn source_of(record: &Record) -> &'static str {
    if record.source == 0 {
        SOURCE
    } else {
        "lab-records"
    }
}

/// A result document of the given outcome.
pub(crate) fn document(outcome: Outcome, period: (i64, i64), source: &str, rule: u8) -> Value {
    let none = json!({ "count": 0, "ranges": [] });
    let calm = json!({ "count": 0, "positions": [] });
    let (seen, subjects, gaps, violations, reasons, until) = match outcome {
        Outcome::Pass => (2, 1, none, calm, json!([]), period.1),
        Outcome::NothingObserved => (2, 0, none, calm, json!(["no_subject_event"]), period.1),
        Outcome::Violation => {
            let at = json!([{ "window_sequence": 3, "event_sequence": 1 }]);
            let violations = json!({ "count": 1, "positions": at });
            (2, 1, none, violations, json!(["rule_violated"]), period.1)
        }
        Outcome::Incomplete => {
            let gaps = json!({ "count": 1, "ranges": [{ "first": 2, "last": 2 }] });
            (1, 1, gaps, calm, json!(["sequence_gap"]), period.0)
        }
    };
    json!({
        "schema": "monitoring-session-result/v1",
        "source": source,
        "period": { "start": stamp(period.0), "end": stamp(period.1) },
        "covered_until": stamp(until),
        "windows": 1,
        "events": { "expected": 2, "seen": seen },
        "subjects": { "expected": subjects, "seen": subjects },
        "gaps": gaps,
        "violations": violations,
        "rule": {
            "authority": "agent-ix",
            "identity": "access-logging",
            "clause": CLAUSE,
            "digest": format!("sha256:{}", rule.to_string().repeat(64)),
            "request_digest": format!("sha256:{}", "2".repeat(64)),
        },
        "fsl_version": "0.3.1",
        "outcome": outcome.as_str(),
        "reasons": reasons,
    })
}

/// The one place that makes the two files of a session, as `quoin evidence
/// monitor` writes them, and then damages them.
fn store_session(store: &mut MemoryEvidence, suite: &SuiteId, made: &Made) {
    let record = &made.record;
    let value = document(
        record.outcome,
        record.period,
        source_of(record),
        record.rule,
    );
    let result: SessionResult =
        read_result(&CONTRACTS, value.to_string().as_bytes()).expect("a sound document");
    let bytes = result.bytes().expect("canonical JSON");
    let mut document = String::from_utf8(bytes).expect("JSON is text");
    let key = SessionKey {
        suite: suite.clone(),
        timestamp: stamp(record.recorded),
        criterion: CRITERIA[usize::from(record.criterion)].to_owned(),
    };
    let digest = quoin_store::attachment::sha256_hex(document.as_bytes());
    let mut run = session_run(&key, &result, &digest);
    if record.files == Files::Damaged {
        let entry = &mut run.entries[0];
        match made.damage {
            Damage::DocumentChanged => {
                document = document.replacen("\"windows\": 1", "\"windows\": 2", 1);
            }
            Damage::DocumentRepeatsAMember => {
                document = document.replacen('{', "{\"windows\": 1,", 1);
            }
            Damage::DocumentCut => document.truncate(document.len() / 2),
            Damage::EntryOutcome => {
                entry.outcome = match entry.outcome {
                    Entry::Pass => Entry::Skip,
                    _ => Entry::Pass,
                };
            }
            Damage::EntryDigest => {
                let config = entry.config.as_mut().expect("the entry has a config");
                config.insert("session_digest".to_owned(), "0".repeat(64));
            }
            Damage::RunVersion => run.schema_version = 1,
        }
    }
    let run = serde_json::to_string(&run).expect("a run is JSON");
    let (run_path, document_path) = paths(suite, record.recorded);
    let mut write = |path: &str, text: &str| {
        store.write(path, text.as_bytes()).expect("a memory store");
    };
    match record.files {
        Files::NoRun => {}
        Files::RunUnreadable => write(&run_path, "{"),
        _ => write(&run_path, &run),
    }
    if record.files != Files::NoDocument {
        write(&document_path, &document);
    }
}

fn paths(suite: &SuiteId, recorded: i64) -> (String, String) {
    let at = stamp(recorded);
    (
        record_path(RUNS_DIR, suite, &at),
        record_path(ANALYSIS_REPORTS_DIR, suite, &at),
    )
}

fn closing(suite: &SuiteId, made: &Made) -> Option<Closing> {
    let record = &made.record;
    let missing = record.files == Files::NoDocument;
    let elsewhere = i64::from(made.attested == Attested::OtherSession) * 86_400;
    let (run, document) = paths(suite, record.recorded + elsewhere);
    let criterion = match made.attested {
        Attested::No => return None,
        Attested::OtherCriterion => 1 - record.criterion,
        _ => record.criterion,
    };
    let mut files = BTreeSet::from([run]);
    let lists_document = match made.attested {
        Attested::RunOnly => false,
        Attested::WithDocument => true,
        _ => !missing,
    };
    if lists_document {
        files.insert(document.clone());
    }
    let was_missing = missing && made.attested != Attested::WithDocument;
    Some(Closing {
        obligation: CRITERIA[usize::from(criterion)].to_owned(),
        record: "spec/evidence/inspections/close.json".to_owned(),
        files,
        missing_then: was_missing.then_some(document).into_iter().collect(),
        signed: if made.attested == Attested::SignerNotAdmitted {
            Err("its signer is not admitted".to_owned())
        } else {
            Ok(ClosedBy {
                by: "auditor".to_owned(),
                at: stamp(0),
                record: "spec/evidence/inspections/close.json".to_owned(),
                notes: vec!["The access was examined.".to_owned()],
            })
        },
    })
}

fn suite_id(index: usize) -> SuiteId {
    SuiteId::new(format!("SUITE-{index}"))
}

impl World {
    /// The sessions that are in the store.
    fn stored(&self) -> Vec<Vec<Record>> {
        let kept = |suite: &Suite| {
            if suite.removed {
                0
            } else {
                suite.sessions.len()
            }
        };
        self.suites
            .iter()
            .map(|suite| {
                suite
                    .sessions
                    .iter()
                    .take(kept(suite))
                    .map(|m| m.record)
                    .collect()
            })
            .collect()
    }

    /// A pass binds its criterion, and only a person takes a binding out.
    fn bound(&self) -> Vec<model::Binding> {
        let mut bound = BTreeSet::new();
        for (index, suite) in self.suites.iter().enumerate() {
            let passes = suite
                .sessions
                .iter()
                .filter(|m| m.record.outcome == Outcome::Pass);
            bound.extend(passes.map(|made| (made.record.criterion, index)));
            if suite.bound_anyway {
                bound.insert((0, index));
            }
        }
        bound
            .into_iter()
            .map(|(criterion, suite)| model::Binding { criterion, suite })
            .collect()
    }

    fn bindings(&self) -> Vec<Binding> {
        let made = |bound: &model::Binding| {
            let sources: BTreeSet<&str> = self.suites[bound.suite]
                .sessions
                .iter()
                .map(|made| source_of(&made.record))
                .chain([SOURCE])
                .collect();
            Binding {
                obligation: ObligationId::new(CRITERIA[usize::from(bound.criterion)]),
                suite: suite_id(bound.suite),
                symbols: sources
                    .into_iter()
                    .map(|source| SymbolId::new(session_symbol(source, CLAUSE)))
                    .collect(),
                origins: BTreeMap::new(),
                files: BTreeMap::new(),
                skip_marked: BTreeSet::new(),
                lineage: None,
            }
        };
        self.bound().iter().map(made).collect()
    }
}

fn obligation(id: &str) -> Obligation {
    Obligation {
        id: id.to_owned(),
        identity: None,
        document: None,
        statement: "Every access SHALL be recorded.".to_owned(),
        target_ids: Some(Vec::new()),
        method: None,
        criticality: None,
        parameters: None,
    }
}

/// What the audit has to say of each criterion of `world`.
fn agrees(world: &World) -> TestCaseResult {
    let mut store = MemoryEvidence::new();
    let mut closings = Vec::new();
    let mut violations = BTreeMap::new();
    for (index, suite) in world.suites.iter().enumerate().filter(|(_, s)| !s.removed) {
        let id = suite_id(index);
        for made in &suite.sessions {
            store_session(&mut store, &id, made);
            closings.extend(closing(&id, made));
            if made.record.outcome == Outcome::Violation {
                let key = (id.as_str().to_owned(), stamp(made.record.recorded));
                violations.insert(key, made.record.closed);
            }
        }
    }
    let stored = read_sessions(&store).expect("a memory store");
    let bindings = world.bindings();
    let known = BTreeSet::from(CRITERIA);
    let judged = judge_sessions(&stored, &bindings, &closings, &known);
    let suites = world.stored();
    prop_assert_eq!(judged.is_err(), model::stops(&suites), "{:?}", judged.err());
    let Ok(monitoring) = judged else {
        return Ok(());
    };
    // No violation is ever left out of the report, and none is closed in silence.
    let shown: BTreeMap<_, _> = monitoring
        .sessions
        .iter()
        .filter_map(|session| {
            let state = session.violation.as_ref()?.state;
            let key = (session.suite.clone(), session.timestamp.clone());
            Some((key, state == ViolationStanding::Closed))
        })
        .collect();
    prop_assert_eq!(shown, violations);

    let mut skipped = Vec::new();
    let runs = latest_runs(&store, &mut skipped).expect("a memory store");
    let inspected = (0..world.suites.len()).map(|index| suite_id(index).as_str().to_owned());
    let report = audit(&AuditInput {
        obligations: CRITERIA.map(obligation).to_vec(),
        bindings,
        runs,
        mock_inspection_suites: Some(inspected.filter(|_| world.inspected).collect()),
        monitoring: Some(monitoring),
        ..AuditInput::default()
    })
    .expect("a well-formed input");
    let bound = world.bound();
    for (id, name) in (0..).zip(CRITERIA) {
        let is_healthy = report.healthy.iter().any(|healthy| healthy == name);
        let expected = world.inspected && model::healthy(id, &suites, &bound);
        prop_assert_eq!(is_healthy, expected, "{} in {:?}", name, report.findings);
        let is_bound = bound.iter().any(|binding| binding.criterion == id);
        let expected = match model::criterion(id, &suites, &bound) {
            _ if !is_bound => vec![("undischarged", None)],
            // No text says yet which finding a mixed suite has.
            _ if suites
                .iter()
                .any(|s| model::faults(s).contains(&Fault::Mixed)) =>
            {
                continue;
            }
            None | Some(Fault::Mixed) => Vec::new(),
            Some(Fault::OpenViolation) => vec![("stale-evidence", Some(StaleCause::FailedRun))],
            Some(Fault::NotAccepted | Fault::BindingDoesNotCount) => {
                vec![("stale-evidence", Some(StaleCause::MissingRun))]
            }
            Some(Fault::NewestIsNoPass) => vec![("vacuous-evidence", None)],
        };
        let found: Vec<_> = report
            .findings
            .iter()
            .filter(|finding| finding.obligation == name)
            .map(|finding| (finding.kind.as_str(), finding.cause))
            .collect();
        prop_assert_eq!(found, expected, "{}", name);
    }
    Ok(())
}

/// What the sessions of one suite do not have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mix {
    Nothing,
    Criterion,
    Source,
    Rule,
}

prop_compose! {
    fn made(mix: Mix, criterion: u8)(
        start in 0..4_i64,
        length in 0..3_i64,
        after in prop::sample::select(vec![-2_500_i64, -301, -300, 0, 0, 0, 600, 5_000]),
        outcome in prop_oneof![
            5 => Just(Outcome::Pass),
            1 => Just(Outcome::NothingObserved),
            1 => Just(Outcome::Incomplete),
            2 => Just(Outcome::Violation),
        ],
        files in prop_oneof![
            16 => Just(Files::Sound),
            2 => Just(Files::NoDocument),
            2 => Just(Files::Damaged),
            1 => Just(Files::RunUnreadable),
        ],
        damage in prop::sample::select(vec![
            Damage::DocumentChanged,
            Damage::DocumentRepeatsAMember,
            Damage::DocumentCut,
            Damage::EntryOutcome,
            Damage::EntryDigest,
            Damage::RunVersion,
        ]),
        attested in prop_oneof![
            2 => Just(Attested::No),
            5 => Just(Attested::Rightly),
            1 => Just(Attested::OtherCriterion),
            1 => Just(Attested::OtherSession),
            1 => Just(Attested::SignerNotAdmitted),
            1 => Just(Attested::RunOnly),
            1 => Just(Attested::WithDocument),
        ],
        is_odd in prop::bool::weighted(0.4),
    ) -> Made {
        let period = (start * 1_000, (start + length) * 1_000);
        let odd = |of: Mix| u8::from(is_odd && mix == of);
        // Where a suite names two criteria, nothing shows which of them an
        // unreadable run is about, nor whether an attestation names the right one.
        let is_unknown = mix == Mix::Criterion && files == Files::RunUnreadable;
        let attested = if is_unknown { Attested::No } else { attested };
        Made {
            record: Record {
                criterion: criterion ^ odd(Mix::Criterion),
                recorded: period.1 + after,
                period,
                outcome,
                files,
                closed: outcome == Outcome::Violation && attested.closes(files),
                source: odd(Mix::Source),
                rule: odd(Mix::Rule),
            },
            damage,
            attested,
        }
    }
}

fn suite(mix: Mix) -> impl Strategy<Value = Suite> {
    prop::sample::select(vec![0_u8, 0, 0, 0, 1])
        .prop_flat_map(move |criterion| {
            (
                prop::collection::vec(made(mix, criterion), 1..5),
                prop::bool::weighted(0.05),
                prop::bool::weighted(0.1),
                prop::bool::weighted(0.02),
            )
        })
        .prop_map(|(mut sessions, removed, bound_anyway, lost_run)| {
            // One key holds one session.
            let mut keys = BTreeSet::new();
            sessions.retain(|made| keys.insert(made.record.recorded));
            if lost_run {
                sessions[0].record.files = Files::NoRun;
            }
            Suite {
                sessions,
                removed,
                bound_anyway,
            }
        })
}

fn world(mix: Mix) -> impl Strategy<Value = World> {
    let suites = prop::collection::vec(suite(mix), 0..3);
    (suites, prop::bool::weighted(0.9)).prop_map(|(suites, inspected)| World { suites, inspected })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    #[trace(
        "FR-280-AC-16", "FR-280-AC-18", "FR-280-AC-19", "FR-280-AC-23", "FR-280-AC-26",
        "FR-280-AC-29", "FR-280-AC-31", "FR-032-AC-51", "FR-032-AC-53"
    )]
    fn a_criterion_is_healthy_exactly_when_the_text_says_so(world in world(Mix::Nothing)) {
        agrees(&world)?;
    }
}

/// The cases worked by hand, through the same store and audit.
#[test]
#[trace("FR-280-AC-16", "FR-280-AC-19", "FR-280-AC-26", "FR-280-AC-29")]
fn a_criterion_has_the_state_worked_by_hand() {
    for case in cases::states() {
        let suites = case
            .suites
            .iter()
            .enumerate()
            .map(|(index, records)| Suite {
                sessions: records
                    .iter()
                    .map(|record| Made {
                        record: *record,
                        damage: Damage::DocumentChanged,
                        attested: if record.closed {
                            Attested::Rightly
                        } else {
                            Attested::No
                        },
                    })
                    .collect(),
                removed: false,
                bound_anyway: case.bindings.iter().any(|binding| binding.suite == index),
            });
        let world = World {
            suites: suites.collect(),
            inspected: true,
        };
        let fault = model::criterion(0, &world.stored(), &world.bound());
        assert_eq!(fault, case.fault, "{}", case.name);
        agrees(&world).unwrap_or_else(|error| panic!("{}: {error}", case.name));
    }
}

/// Search a store whose suites are mixed in one way for a difference.
fn follows(mix: Mix) {
    let mut runner = TestRunner::new(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::with_cases(CASES)
    });
    if let Err(error) = runner.run(&world(mix), |world| agrees(&world)) {
        panic!("{error}");
    }
}

#[test]
#[ignore = "PLAT-2567: FR-280 as decided there, not yet implemented"]
fn only_sessions_that_name_a_criterion_count_for_it() {
    follows(Mix::Criterion);
}

#[test]
#[ignore = "PLAT-2567: FR-280 as decided there, not yet implemented"]
fn a_suite_with_sessions_of_two_sources_is_not_good() {
    follows(Mix::Source);
}

#[test]
#[ignore = "PLAT-2567: FR-280 as decided there, not yet implemented"]
fn a_suite_with_sessions_of_two_rule_files_is_not_good() {
    follows(Mix::Rule);
}

/// The generator has to reach a healthy criterion and every fault often enough.
#[test]
fn the_stores_reach_every_state() {
    const SAMPLES: usize = 10_000;
    let mut runner = TestRunner::deterministic();
    let strategy = world(Mix::Nothing);
    let mut reached: BTreeMap<&str, usize> = BTreeMap::new();
    for _ in 0..SAMPLES {
        let world = strategy.new_tree(&mut runner).expect("a store").current();
        let (suites, bound) = (world.stored(), world.bound());
        let state = if model::stops(&suites) {
            "stops"
        } else if model::healthy(0, &suites, &bound) {
            "healthy"
        } else {
            match model::criterion(0, &suites, &bound) {
                None => "undischarged",
                Some(Fault::OpenViolation) => "open violation",
                Some(Fault::NotAccepted) => "not accepted",
                Some(Fault::BindingDoesNotCount) => "binding does not count",
                Some(Fault::NewestIsNoPass) => "newest is no pass",
                Some(Fault::Mixed) => "mixed",
            }
        };
        *reached.entry(state).or_default() += 1;
        let has_closed = suites.iter().flatten().any(|record| record.closed);
        if state == "healthy" && has_closed {
            *reached.entry("healthy after a closing").or_default() += 1;
        }
    }
    println!("{reached:?}");
    for (state, least_percent) in [
        ("healthy", 5),
        ("healthy after a closing", 1),
        ("undischarged", 5),
        ("open violation", 5),
        ("not accepted", 5),
        ("binding does not count", 1),
        ("newest is no pass", 5),
        ("stops", 1),
    ] {
        let share = reached.get(state).copied().unwrap_or(0) * 100 / SAMPLES;
        assert!(share >= least_percent, "{state}: {reached:?}");
    }
}
