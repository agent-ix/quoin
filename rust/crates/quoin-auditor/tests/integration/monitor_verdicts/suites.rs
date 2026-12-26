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
use super::drive::{CONTRACTS, SOURCE, moment, stamp};
use super::model::{self, Fault, Files, LostClose, Outcome, Record, Track};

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
        // "No attestation closes a violation whose run and document name two criteria"
        if files == Files::OtherCriterion {
            return false;
        }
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

fn windows(record: &Record) -> u64 {
    record.track.map_or(1, |track| {
        track
            .numbers
            .map_or(0, |(first, last)| (last + 1 - first) / 3)
    })
}

fn rule_digest(rule: u8) -> String {
    format!("sha256:{}", rule.to_string().repeat(64))
}

/// The result document of a session: windows of an access and its audit, of which the
/// first is the one that anything is wrong with.
pub(crate) fn document(record: &Record) -> Value {
    let Record {
        outcome, period, ..
    } = *record;
    let windows = windows(record);
    let numbers = record.track.and_then(|track| track.numbers);
    let first = numbers.map_or(1, |(first, _)| first);
    let events = windows * 2;
    let none = json!({ "count": 0, "ranges": [] });
    let calm = json!({ "count": 0, "positions": [] });
    let (seen, subjects, gaps, violations, reasons, until) = match outcome {
        Outcome::Pass => (events, windows, none, calm, json!([]), period.1),
        Outcome::NothingObserved => {
            let reasons = json!(["no_subject_event"]);
            (events, 0, none, calm, reasons, period.1)
        }
        Outcome::Violation => {
            let at = json!([{ "window_sequence": first + 2, "event_sequence": first }]);
            let violations = json!({ "count": 1, "positions": at });
            let reasons = json!(["rule_violated"]);
            (events, windows, none, violations, reasons, period.1)
        }
        Outcome::Incomplete if windows == 0 => (0, 0, none, calm, json!(["no_window"]), period.0),
        Outcome::Incomplete => {
            let lost = record.track.and_then(|track| track.lost);
            let range = |first: u64, last: u64| json!({ "first": first, "last": last });
            let ranges = match lost {
                None => vec![range(first + 1, first + 1)],
                Some(lost) if lost.goes_on => vec![range(first - lost.below, first)],
                Some(lost) => vec![
                    range(first - lost.below, first - 1),
                    range(first + 1, first + 1),
                ],
            };
            let gaps = json!({ "count": ranges.len(), "ranges": ranges });
            let reasons = json!(["sequence_gap"]);
            (events - 1, windows, gaps, calm, reasons, period.0)
        }
    };
    let mut value = json!({
        "schema": "monitoring-session-result/v1",
        "source": source_of(record),
        "period": { "start": stamp(period.0), "end": stamp(period.1) },
        "covered_until": stamp(until),
        "windows": windows,
        "events": { "expected": events, "seen": seen },
        "subjects": { "expected": subjects, "seen": subjects },
        "gaps": gaps,
        "violations": violations,
        "rule": {
            "authority": "agent-ix",
            "identity": "access-logging",
            "clause": CLAUSE,
            "digest": rule_digest(record.rule),
            "request_digest": format!("sha256:{}", "a".repeat(64)),
        },
        "fsl_version": "0.3.1",
        "outcome": outcome.as_str(),
        "reasons": reasons,
    });
    if let Some(track) = record.track {
        let mut watched = json!({ "count": 0, "unclassified": 0 });
        if track.watched && subjects > 0 {
            watched = json!({
                "count": 1, "unclassified": 0,
                "first": stamp(period.0), "last": stamp(period.0),
            });
        }
        // Two events of a window whose close it did not receive.
        let lines = if windows == 0 { 2 } else { windows + seen };
        if let Some((first, last)) = track.numbers {
            value["span"] = json!({
                "first_sequence": first,
                "last_sequence": last,
                "opened": stamp(period.0),
                "closed": stamp(period.1),
            });
        }
        let added = json!({
            "schema": "monitoring-session-result/v2",
            "criterion": CRITERIA[usize::from(record.criterion)],
            "record": "numbered-monitor-event/v1",
            "watched": watched,
            "faults": [],
            "lines": { "count": lines, "digest": format!("sha256:{}", "b".repeat(64)) },
            "replaces_rule": track.replaces.map(rule_digest).into_iter().collect::<Vec<_>>(),
            "ended": true,
        });
        let Value::Object(added) = added else {
            unreachable!("an object is one")
        };
        value.as_object_mut().expect("a document").extend(added);
    }
    value
}

/// The one place that makes the two files of a session, as `quoin evidence
/// monitor` writes them, and then damages them.
fn store_session(store: &mut MemoryEvidence, suite: &SuiteId, made: &Made) {
    let record = &made.record;
    let value = document(record);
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
    if record.files == Files::OtherCriterion {
        let other = CRITERIA[usize::from(1 - record.criterion)];
        run.entries[0].trace_ids = Some(vec![other.to_owned()]);
    }
    if record.files == Files::Damaged {
        let entry = &mut run.entries[0];
        match made.damage {
            Damage::DocumentChanged => {
                let windows = windows(record);
                let changed = format!("\"windows\": {}", windows + 1);
                document = document.replacen(&format!("\"windows\": {windows}"), &changed, 1);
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

    /// A session that supports its criterion binds it, and only a person takes a binding
    /// out.
    fn bound(&self) -> Vec<model::Binding> {
        let mut bound = BTreeSet::new();
        for (index, suite) in self.suites.iter().enumerate() {
            let support = suite.sessions.iter().filter(|m| m.record.supports());
            bound.extend(support.map(|made| (made.record.criterion, index)));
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

    // A hole that a later session healed is still named.
    for (id, name) in (0..).zip(CRITERIA) {
        for (index, suite) in suites.iter().enumerate() {
            let Some(counted) = model::counting(id, suite) else {
                continue;
            };
            // It depends on the damage whether the document still says a period.
            if counted.iter().any(|record| record.files == Files::Damaged) {
                continue;
            }
            let suite = suite_id(index);
            let mut shown = monitoring.series_of(name);
            let shown = shown.find(|series| series.suite == suite.as_str());
            let shown = shown.map_or(&[][..], |series| series.holes.as_slice());
            let shown: BTreeSet<_> = shown
                .iter()
                .map(|hole| {
                    let missing = hole.missing.map(|missing| (missing.first, missing.last));
                    let sessions = hole.sessions.clone();
                    (hole.from.clone(), hole.to.clone(), missing, sessions)
                })
                .collect();
            let expected: BTreeSet<_> = model::holes(&counted)
                .into_iter()
                .map(|hole| {
                    let (from, to) = hole.between;
                    let sessions: Vec<_> = hole.sessions.into_iter().map(moment).collect();
                    (moment(from), moment(to), hole.missing, sessions)
                })
                .collect();
            prop_assert_eq!(shown, expected, "{} in {}", name, suite.as_str());

            // Pauses and what is lost, where every file is there to say its times.
            if counted.iter().any(|record| record.files != Files::Sound) {
                continue;
            }
            let mut shown = monitoring.series_of(name);
            let Some(shown) = shown.find(|series| series.suite == suite.as_str()) else {
                continue;
            };
            let paused: BTreeSet<_> = shown
                .pauses
                .iter()
                .map(|pause| (pause.from.clone(), pause.to.clone()))
                .collect();
            let expected: BTreeSet<_> = model::pauses(&counted)
                .into_iter()
                .map(|(from, to)| (moment(from), moment(to)))
                .collect();
            prop_assert_eq!(paused, expected, "{} in {}", name, suite.as_str());
            // A hole of which nothing is known also names sessions, after a colon.
            let stated_lost: BTreeSet<String> = shown
                .lost
                .iter()
                .map(|lost| match lost.split_once(": the session") {
                    Some((before, _)) => before.to_owned(),
                    None => lost.clone(),
                })
                .collect();
            let hole = |hole: model::Hole| {
                let (from, to) = (moment(hole.between.0), moment(hole.between.1));
                match hole.missing {
                    Some((first, last)) if from == to => {
                        format!("events {first} to {last} are in no session, at {from}")
                    }
                    Some((first, last)) => {
                        format!("events {first} to {last} are in no session, {from} to {to}")
                    }
                    None if hole.sessions.is_empty() => format!(
                        "the source began to number again, and nothing says what it sent from {from} to {to}"
                    ),
                    None => format!("nothing says what came before {to}"),
                }
            };
            let unjudged = model::unjudged(&counted).into_iter().map(|(from, to)| {
                let (from, to) = (moment(from), moment(to));
                format!("no session judged every event from {from} to {to}")
            });
            let expected: BTreeSet<String> = model::holes(&counted)
                .into_iter()
                .map(hole)
                .chain(unjudged)
                .collect();
            prop_assert_eq!(stated_lost, expected, "{} in {}", name, suite.as_str());
        }
    }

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
            None => Vec::new(),
            Some(Fault::OpenViolation) => vec![("stale-evidence", Some(StaleCause::FailedRun))],
            Some(Fault::NotAccepted | Fault::BindingDoesNotCount | Fault::OtherSubject) => {
                vec![("stale-evidence", Some(StaleCause::MissingRun))]
            }
            Some(Fault::RuleNotStated | Fault::NewestIsNoPass) => vec![("vacuous-evidence", None)],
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
    Version,
}

/// Where a session lies among those before it.
#[derive(Clone, Copy, Debug)]
struct Placed {
    /// In thousands of seconds.
    start: i64,
    length: u8,
    /// How long after its period it was recorded.
    after: i64,
    /// It goes on where the one before it in the list ended.
    goes_on: bool,
    /// So many numbers are in no session.
    jump: u64,
    /// Whether its period was asked for. That shows only without a window close.
    is_asked: bool,
}

prop_compose! {
    fn placed()(
        start in 0..4_i64,
        length in 0..3_u8,
        after in prop::sample::select(vec![-2_500_i64, -301, -300, 0, 0, 0, 600, 5_000]),
        goes_on in prop::bool::weighted(0.6),
        jump in prop::sample::select(vec![0_u64, 0, 0, 0, 0, 0, 0, 0, 1, 30]),
        is_asked in any::<bool>(),
    ) -> Placed {
        Placed { start, length, after, goes_on, jump, is_asked }
    }
}

prop_compose! {
    /// A session that is not placed yet.
    fn made(mix: Mix, criterion: u8)(
        outcome in prop_oneof![
            6 => Just(Outcome::Pass),
            1 => Just(Outcome::NothingObserved),
            1 => Just(Outcome::Incomplete),
            2 => Just(Outcome::Violation),
        ],
        files in prop_oneof![
            28 => Just(Files::Sound),
            2 => Just(Files::NoDocument),
            2 => Just(Files::Damaged),
            1 => Just(Files::OtherCriterion),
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
        is_first_version in prop::bool::weighted(if mix == Mix::Version { 0.4 } else { 0.03 }),
        watched in prop::bool::weighted(0.9),
        has_window in prop::bool::weighted(0.7),
        replaces in prop::sample::select(vec![None, Some(0), Some(0), Some(1), Some(3)]),
        lost in prop::sample::select(vec![
            None,
            Some(LostClose { below: 1, goes_on: false }),
            Some(LostClose { below: 1, goes_on: true }),
            Some(LostClose { below: 2, goes_on: true }),
        ]),
    ) -> Made {
        let odd = |of: Mix| u8::from(is_odd && mix == of);
        // Version 1 names no criterion, so the run cannot name another one, and nothing
        // shows which one an unreadable run is about, nor whether an attestation names
        // the right one.
        let files = match files {
            Files::OtherCriterion if is_first_version => Files::Damaged,
            files => files,
        };
        let is_unknown = is_first_version && files == Files::RunUnreadable;
        let attested = if is_unknown { Attested::No } else { attested };
        Made {
            record: Record {
                criterion: criterion ^ odd(Mix::Criterion),
                recorded: 0,
                period: (0, 0),
                outcome,
                files,
                closed: outcome == Outcome::Violation && attested.closes(files),
                source: odd(Mix::Source),
                rule: odd(Mix::Rule),
                track: (!is_first_version).then_some(Track {
                    numbers: (has_window || outcome != Outcome::Incomplete).then_some((0, 0)),
                    watched,
                    replaces: replaces.filter(|_| mix == Mix::Rule),
                    lost: lost.filter(|_| outcome == Outcome::Incomplete && has_window),
                }),
            },
            damage,
            attested,
        }
    }
}

/// Give each session its times and numbers. The source closes a window of three
/// numbers each 1,000 seconds.
fn place(sessions: Vec<(Made, Placed)>) -> Vec<Made> {
    let mut before: Option<((i64, i64), u64)> = None;
    let place = |(mut made, placed): (Made, Placed)| {
        // Numbers were sent before the first session here, so one of them can be lost.
        let sent = u64::try_from(placed.start).expect("a time after the first") * 3 + 3;
        let (start, sent) = before
            .filter(|_| placed.goes_on)
            .map_or((placed.start * 1_000, sent), |((_, end), last)| (end, last));
        let period = (start, start + i64::from(placed.length) * 1_000);
        let first = sent + placed.jump + 1;
        let last = first + 3 * u64::from(placed.length.max(1)) - 1;
        before = Some((period, last));
        made.record.period = period;
        made.record.recorded = period.1 + placed.after;
        if let Some(track) = &mut made.record.track {
            if let Some(numbers) = &mut track.numbers {
                *numbers = (first, last);
            } else if !placed.is_asked {
                made.record.period = (period.1, period.1);
            }
        }
        made
    };
    sessions.into_iter().map(place).collect()
}

/// Two passes that follow the sessions and are recorded after each of them. Few stores
/// become healthy again without them.
fn end_well(sessions: &mut Vec<(Made, Placed)>) {
    let (made, placed) = sessions[0];
    let pass = Made {
        record: Record {
            outcome: Outcome::Pass,
            files: Files::Sound,
            closed: false,
            track: Some(Track {
                numbers: Some((0, 0)),
                watched: true,
                replaces: made.record.track.and_then(|track| track.replaces),
                lost: None,
            }),
            ..made.record
        },
        attested: Attested::No,
        ..made
    };
    let next = Placed {
        length: 1,
        after: 6_000,
        goes_on: true,
        jump: 0,
        ..placed
    };
    sessions.extend([(pass, next); 2]);
}

fn suite(mix: Mix) -> impl Strategy<Value = Suite> {
    prop::sample::select(vec![0_u8, 0, 0, 0, 1])
        .prop_flat_map(move |criterion| {
            (
                prop::collection::vec((made(mix, criterion), placed()), 1..5),
                prop::bool::weighted(0.05),
                prop::bool::weighted(0.1),
                prop::bool::weighted(0.02),
                prop::bool::weighted(0.25),
            )
        })
        .prop_map(
            |(mut sessions, removed, bound_anyway, lost_run, ends_well)| {
                if ends_well {
                    end_well(&mut sessions);
                }
                let mut sessions = place(sessions);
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
            },
        )
}

fn world(mix: Mix) -> impl Strategy<Value = World> {
    let count = prop::sample::select(vec![0_usize, 1, 1, 1, 2, 2, 2]);
    let suites = count.prop_flat_map(move |count| prop::collection::vec(suite(mix), count));
    (suites, prop::bool::weighted(0.9)).prop_map(|(suites, inspected)| World { suites, inspected })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    #[trace(
        "FR-280-AC-16", "FR-280-AC-18", "FR-280-AC-19", "FR-280-AC-23", "FR-280-AC-26",
        "FR-280-AC-29", "FR-280-AC-31", "FR-280-AC-49", "FR-280-AC-51", "FR-280-AC-69",
        "FR-032-AC-51", "FR-032-AC-53"
    )]
    fn a_criterion_is_healthy_exactly_when_the_text_says_so(world in world(Mix::Nothing)) {
        agrees(&world)?;
    }
}

/// The cases worked by hand, through the same store and audit.
#[test]
#[trace(
    "FR-280-AC-16",
    "FR-280-AC-19",
    "FR-280-AC-26",
    "FR-280-AC-29",
    "FR-280-AC-49",
    "FR-280-AC-51",
    "FR-280-AC-52",
    "FR-280-AC-53",
    "FR-280-AC-70"
)]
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

/// What was lost is named, also when a later session made the state good.
#[test]
#[trace("FR-280-AC-51", "FR-280-AC-52", "FR-280-AC-64")]
fn a_healed_hole_is_the_one_worked_by_hand() {
    for case in cases::healed() {
        let cases::Healed { name, suite, .. } = &case;
        let behind = (0..suite.len()).filter(|at| model::is_behind_hole(*at, suite));
        assert_eq!(behind.collect::<Vec<_>>(), case.behind, "{name}");
        let holes: Vec<_> = model::holes(suite).into_iter().collect();
        assert_eq!(holes, case.holes, "{name}");
        assert_eq!(model::faults(suite), BTreeSet::new(), "{name}");
        let made = |record: &Record| Made {
            record: *record,
            damage: Damage::DocumentChanged,
            attested: if record.closed {
                Attested::Rightly
            } else {
                Attested::No
            },
        };
        let world = World {
            suites: vec![Suite {
                sessions: suite.iter().map(made).collect(),
                removed: false,
                bound_anyway: true,
            }],
            inspected: true,
        };
        agrees(&world).unwrap_or_else(|error| panic!("{name}: {error}"));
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
#[trace("FR-280-AC-29", "FR-280-AC-70")]
fn only_sessions_that_can_be_about_a_criterion_count_for_it() {
    follows(Mix::Criterion);
}

#[test]
#[trace("FR-280-AC-52")]
fn a_suite_with_sessions_of_two_sources_is_not_good() {
    follows(Mix::Source);
}

#[test]
#[trace("FR-280-AC-53")]
fn a_suite_with_sessions_of_two_rule_files_needs_a_statement() {
    follows(Mix::Rule);
}

#[test]
#[trace("FR-280-AC-49", "FR-280-AC-70")]
fn a_session_of_version_1_supports_nothing_and_hides_nothing() {
    follows(Mix::Version);
}

/// How often each state is reached, in stores that are mixed in one way.
fn reached(mix: Mix, samples: usize) -> BTreeMap<&'static str, usize> {
    let mut runner = TestRunner::deterministic();
    let strategy = world(mix);
    let mut reached: BTreeMap<&str, usize> = BTreeMap::new();
    for _ in 0..samples {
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
                Some(Fault::OtherSubject) => "other subject",
                Some(Fault::RuleNotStated) => "rule not stated",
                Some(Fault::NewestIsNoPass) => "newest is no pass",
            }
        };
        *reached.entry(state).or_default() += 1;
        if state != "healthy" {
            continue;
        }
        let counted: Vec<_> = suites
            .iter()
            .filter_map(|suite| model::counting(0, suite))
            .collect();
        let has = |is_so: &dyn Fn(usize, &[Record]) -> bool| {
            let mut suites = counted.iter();
            suites.any(|suite| (0..suite.len()).any(|at| is_so(at, suite)))
        };
        for (state, is_so) in [
            (
                "healthy after a closing",
                has(&|at, suite| suite[at].closed),
            ),
            ("healthy after a hole", has(&model::is_behind_hole)),
            (
                "healthy after a changed rule",
                has(&|at, suite| suite[at].rule != suite[0].rule),
            ),
            (
                "healthy after version 1",
                has(&|at, suite| suite[at].track.is_none()),
            ),
        ] {
            *reached.entry(state).or_default() += usize::from(is_so);
        }
    }
    reached
}

/// The generator has to reach a healthy criterion and every fault often enough.
#[test]
fn the_stores_reach_every_state() {
    const SAMPLES: usize = 10_000;
    for (mix, states) in [
        (
            Mix::Nothing,
            &[
                ("healthy", 50),
                ("healthy after a closing", 12),
                ("healthy after a hole", 18),
                ("undischarged", 50),
                ("open violation", 50),
                ("not accepted", 50),
                ("binding does not count", 10),
                ("newest is no pass", 50),
                ("stops", 10),
            ][..],
        ),
        (
            Mix::Rule,
            &[
                ("healthy after a changed rule", 10),
                ("healthy after a closing", 7),
                ("rule not stated", 40),
            ][..],
        ),
        (
            Mix::Source,
            &[("healthy after a closing", 5), ("other subject", 50)][..],
        ),
        (Mix::Criterion, &[("healthy after a closing", 7)][..]),
        (
            Mix::Version,
            &[
                ("healthy after a closing", 9),
                ("healthy after version 1", 25),
            ][..],
        ),
    ] {
        let reached = reached(mix, SAMPLES);
        println!("{mix:?}: {reached:?}");
        for &(state, least_in_a_thousand) in states {
            let share = reached.get(state).copied().unwrap_or(0) * 1_000 / SAMPLES;
            assert!(share >= least_in_a_thousand, "{state}: {reached:?}");
        }
    }
}
