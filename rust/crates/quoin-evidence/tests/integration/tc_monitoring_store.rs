// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Sessions in the store: written, read back, damaged, closed and collected.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;

use ix_trace_rs::trace;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    Closing, Fault, Inspected, Introduced, MonitoringReport, MonitoringStop, SessionKey,
    SessionReport, SessionResult, StoredSessions, ViolationStanding, judge_sessions,
    listed_sessions,
};
use quoin_evidence::observation::Tool;
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_evidence::qualify::manual::{
    AdmittedInspection, CiNotApplicable, Finding, INSPECTION_PROTOCOL, InspectedTarget,
    InspectionAttestation, InspectionQuestion, Signed, Signer,
};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::{
    gc, read_bindings, read_runs, read_sessions, validate_run_record, write_run, write_session,
};
use quoin_evidence::types::{Outcome, RunEntry, RunRecord};
use quoin_quire_types::TargetLocus;
use serde_json::{Value, json};

use crate::monitoring_support::document;

const CRITERION: &str = "FR-1-AC-1";
const WARD: &str = "WARD";
const LAB: &str = "LAB";

/// One session: suite, shipped result, days of its period, day of its record.
type Row = (&'static str, &'static str, (u8, u8), u8);
/// What a case does to a sound value.
type Change<T> = fn(&mut T);

fn key(suite: &str, day: u8) -> SessionKey {
    SessionKey {
        suite: SuiteId::new(suite),
        timestamp: format!("2026-03-{day:02}T12:00:00.000Z"),
        criterion: CRITERION.to_owned(),
    }
}

/// The file as the store names it.
fn file_of(family: &str, suite: &str, day: u8) -> String {
    let key = key(suite, day);
    record_path(family, &key.suite, &key.timestamp)
}

fn run_file(suite: &str, day: u8) -> String {
    file_of(RUNS_DIR, suite, day)
}

fn document_file(suite: &str, day: u8) -> String {
    file_of(ANALYSIS_REPORTS_DIR, suite, day)
}

fn store(rows: &[Row]) -> MemoryEvidence {
    let mut store = MemoryEvidence::new();
    for (suite, name, days, recorded) in rows {
        write_session(
            &mut store,
            &key(suite, *recorded),
            &document(name, *days),
            None,
        )
        .unwrap_or_else(|error| panic!("{suite} {name}: {error}"));
    }
    store
}

fn judge(store: &MemoryEvidence, closings: &[Closing]) -> Result<MonitoringReport, MonitoringStop> {
    let known = BTreeSet::from([CRITERION]);
    let stored = read_sessions(store).unwrap();
    judge_sessions(&stored, Inspected::Judged(closings), &known)
}

/// Suite, day of the record and reason of each fault.
fn faults(report: &MonitoringReport) -> Vec<(String, u8, Fault)> {
    report
        .faults_of(CRITERION)
        .map(|fault| {
            let day = fault.timestamp[8..10].parse().unwrap();
            (fault.suite.clone(), day, fault.fault)
        })
        .collect()
}

fn fault(suite: &str, day: u8, fault: Fault) -> (String, u8, Fault) {
    (suite.to_owned(), day, fault)
}

/// Change a JSON file of the store.
fn change(store: &mut MemoryEvidence, path: &str, change: impl FnOnce(&mut Value)) {
    let text = store.read(path).unwrap().expect("the file");
    let mut value = serde_json::from_str(&text).unwrap();
    change(&mut value);
    store.write(path, value.to_string().as_bytes()).unwrap();
}

fn other_run(suite: &str, day: u8) -> RunRecord {
    RunRecord {
        schema_version: 1,
        suite: SuiteId::new(suite),
        tool: "cargo-nextest 0.9.0".to_owned(),
        evidence_kind: None,
        timestamp: key(suite, day).timestamp,
        entries: vec![RunEntry::new("a::test".to_owned(), Outcome::Pass)],
    }
}

#[trace("FR-280-AC-5", "FR-280-AC-6", "FR-280-AC-28")]
#[test]
fn tc_1555_050_a_session_is_one_entry_of_version_two_and_only_a_pass_binds() {
    for (name, outcome, spelled) in [
        ("pass", Outcome::Pass, "pass"),
        ("nothing-observed", Outcome::Skip, "nothing_observed"),
        ("incomplete", Outcome::Skip, "incomplete"),
        ("violation", Outcome::Fail, "violation"),
    ] {
        let store = store(&[(WARD, name, (1, 2), 2)]);
        let runs = read_runs(&store, &SuiteId::new(WARD), &mut Vec::new()).unwrap();
        let [run] = runs.as_slice() else {
            panic!("one run");
        };
        let [entry] = run.entries.as_slice() else {
            panic!("one entry");
        };
        let symbol = "fsl-monitor-session:ward-records:AccessIsAudited";
        let expected = if outcome == Outcome::Fail {
            format!("{symbol}@{}", run.timestamp)
        } else {
            symbol.to_owned()
        };
        assert_eq!(entry.symbol.as_str(), expected);
        assert_eq!(entry.outcome, outcome);
        assert_eq!(
            entry.trace_ids.as_deref(),
            Some([CRITERION.to_owned()].as_slice())
        );
        assert_eq!(run.tool, "fsl monitor 0.3.1");
        assert_eq!(run.schema_version, 2);
        let config = entry.config.as_ref().unwrap();
        assert_eq!(config["session_outcome"], spelled);
        let stored = store.read(&document_file(WARD, 2)).unwrap().unwrap();
        assert_eq!(
            config["session_digest"],
            quoin_store::attachment::sha256_hex(stored.as_bytes())
        );
        let bound = read_bindings(&store).unwrap().bindings;
        assert_eq!(bound.len(), usize::from(outcome == Outcome::Pass), "{name}");

        let mut old = run.clone();
        old.schema_version = 1;
        assert!(validate_run_record(&old).is_err(), "{name} as version 1");
    }
    let mut ordinary = other_run("TESTS", 1);
    assert!(validate_run_record(&ordinary).is_ok());
    ordinary.schema_version = 2;
    assert!(validate_run_record(&ordinary).is_err());
}

#[trace("FR-280-AC-17", "FR-030-AC-52")]
#[test]
fn tc_1555_051_the_same_session_again_changes_nothing_and_completes_a_pair() {
    let whole = store(&[(WARD, "pass", (1, 2), 2)]);
    let pass = document("pass", (1, 2));
    let mut again = whole.clone();
    write_session(&mut again, &key(WARD, 2), &pass, None).unwrap();
    assert_eq!(again, whole);
    let other = document("violation", (1, 2));
    assert!(write_session(&mut again, &key(WARD, 2), &other, None).is_err());
    assert_eq!(again, whole, "a taken key is left alone");

    // What a crash between the two files leaves.
    let mut crashed = MemoryEvidence::new();
    let path = document_file(WARD, 2);
    let text = whole.read(&path).unwrap().unwrap();
    crashed.write(&path, text.as_bytes()).unwrap();
    let stop = judge(&crashed, &[]).unwrap_err().to_string();
    for part in [
        path.as_str(),
        "quoin evidence record --adapter fsl-monitor-session --suite WARD",
        "--timestamp 2026-03-02T12:00:00.000Z",
        "--tool \"fsl monitor 0.3.1\"",
    ] {
        assert!(stop.contains(part), "{part} is not in {stop}");
    }
    write_session(&mut crashed, &key(WARD, 2), &pass, None).unwrap();
    assert_eq!(crashed, whole);
}

#[trace("FR-280-AC-13", "FR-280-AC-27", "FR-030-AC-46")]
#[test]
fn tc_1555_052_a_suite_holds_the_sessions_of_one_subject_and_nothing_else() {
    let whole = store(&[(WARD, "pass", (1, 2), 2)]);
    let mut store = whole.clone();
    let refusal = write_run(&mut store, &other_run(WARD, 3)).unwrap_err();
    assert!(
        refusal.to_string().contains("monitoring session"),
        "{refusal}"
    );

    let changes: [(&str, Change<SessionResult>); 4] = [
        ("source", |result| result.source = "lab-records".to_owned()),
        ("rule", |result| result.rule.authority = "acme".to_owned()),
        ("rule", |result| result.rule.identity = "orders".to_owned()),
        ("clause", |result| result.rule.clause = "Other".to_owned()),
    ];
    for (what, change) in changes {
        let mut result = document("pass", (2, 3));
        change(&mut result);
        let refusal = write_session(&mut store, &key(WARD, 3), &result, None).unwrap_err();
        assert!(refusal.to_string().contains(what), "{what}: {refusal}");
    }
    let mut about_other = key(WARD, 3);
    about_other.criterion = "FR-1-AC-2".to_owned();
    let result = document("pass", (2, 3));
    let refusal = write_session(&mut store, &about_other, &result, None).unwrap_err();
    assert!(refusal.to_string().contains("criterion"), "{refusal}");
    assert_eq!(store, whole);

    let mut tests = MemoryEvidence::new();
    write_run(&mut tests, &other_run(WARD, 1)).unwrap();
    let before = tests.clone();
    assert!(write_session(&mut tests, &key(WARD, 3), &result, None).is_err());
    assert_eq!(tests, before);

    // An unreadable run that is not the newest one.
    let mut unreadable = store.clone();
    unreadable.write(&run_file(WARD, 1), b"{").unwrap();
    assert!(write_session(&mut unreadable, &key(WARD, 3), &result, None).is_err());
}

/// Each damage of a stored pair, by what it does to the files of day 2.
type Damage = (&'static str, fn(&mut MemoryEvidence));

fn damages() -> Vec<Damage> {
    fn document(store: &mut MemoryEvidence, change_it: impl FnOnce(&mut Value)) {
        change(store, &document_file(WARD, 2), change_it);
    }
    fn entry(store: &mut MemoryEvidence, change_it: impl FnOnce(&mut Value)) {
        change(store, &run_file(WARD, 2), |run| {
            change_it(&mut run["entries"][0]);
        });
    }
    vec![
        ("missing document", |store| {
            store.remove(&document_file(WARD, 2)).unwrap();
        }),
        ("unreadable document", |store| {
            store.write(&document_file(WARD, 2), b"{").unwrap();
        }),
        ("changed member", |store| {
            document(store, |value| value["windows"] = json!(3));
        }),
        ("another period", |store| {
            document(store, |value| {
                value["period"]["start"] = json!("2026-02-28T00:00:00Z");
            });
        }),
        ("invalid document", |store| {
            document(store, |value| value["actor"] = json!("Mrs Miller"));
        }),
        ("broken reader rule", |store| {
            document(store, |value| {
                value["covered_until"] = json!("2026-02-30T00:00:00Z");
            });
        }),
        ("repeated member", |store| {
            let path = document_file(WARD, 2);
            let text = store.read(&path).unwrap().unwrap();
            let text = text.replacen('{', "{\"windows\":2,", 1);
            store.write(&path, text.as_bytes()).unwrap();
        }),
        ("unreadable run", |store| {
            store.write(&run_file(WARD, 2), b"{").unwrap();
        }),
        ("changed digest", |store| {
            entry(store, |entry| {
                entry["config"]["session_digest"] = json!("0".repeat(64));
            });
        }),
        ("changed symbol", |store| {
            entry(store, |entry| {
                entry["symbol"] = json!("fsl-monitor-session:ward-records:Other");
            });
        }),
        ("changed outcome", |store| {
            entry(store, |entry| {
                let is_pass = entry["outcome"] == "pass";
                entry["outcome"] = json!(if is_pass { "skip" } else { "pass" });
            });
        }),
        ("changed outcome of the session", |store| {
            entry(store, |entry| {
                let is_pass = entry["config"]["session_outcome"] == "pass";
                let other = if is_pass { "incomplete" } else { "pass" };
                entry["config"]["session_outcome"] = json!(other);
            });
        }),
    ]
}

/// A later pass and another suite that passes make no damage look better.
#[trace("FR-280-AC-8", "FR-280-AC-16")]
#[test]
fn tc_1555_053_a_damaged_session_never_looks_better_than_a_sound_one() {
    for name in ["pass", "incomplete", "violation"] {
        let sound = store(&[
            (WARD, name, (1, 2), 2),
            (WARD, "pass", (2, 5), 5),
            (LAB, "pass", (1, 9), 9),
        ]);
        let of_sound = faults(&judge(&sound, &[]).unwrap());
        let expected = match name {
            "violation" => vec![fault(WARD, 2, Fault::OpenViolation)],
            _ => vec![],
        };
        assert_eq!(of_sound, expected, "{name}");
        for (damage, apply) in damages() {
            let mut damaged = sound.clone();
            apply(&mut damaged);
            assert_ne!(damaged, sound, "{damage}");
            let report = judge(&damaged, &[]).unwrap();
            let reason = if name == "violation" {
                Fault::OpenViolation
            } else {
                Fault::NotAccepted
            };
            let found = faults(&report);
            assert_eq!(found, [fault(WARD, 2, reason)], "{damage} of {name}");
            let shown = report
                .sessions
                .iter()
                .find(|session| session.suite == WARD && session.timestamp.contains("-02T"))
                .unwrap_or_else(|| panic!("{damage} of {name} is not shown"));
            let error = shown.error.as_deref().unwrap_or_default();
            assert!(error.contains(WARD), "{damage} of {name}: {error}");
            assert!(shown.session.is_none(), "{damage} of {name}");
            let said = serde_json::to_string(&report).unwrap();
            assert!(!said.contains("Miller"), "{damage} of {name}: {said}");
        }
    }
}

#[trace("FR-280-AC-16", "FR-280-AC-30")]
#[test]
fn tc_1555_054_a_session_without_a_known_criterion_stops_the_audit() {
    let mut alone = store(&[(WARD, "pass", (1, 2), 2)]);
    alone.write(&run_file(WARD, 2), b"{").unwrap();
    let stop = judge(&alone, &[]).unwrap_err();
    assert!(matches!(stop, MonitoringStop::NoCriterion { .. }), "{stop}");

    let mut renamed = MemoryEvidence::new();
    let mut about = key(WARD, 2);
    about.criterion = "FR-9-AC-9".to_owned();
    write_session(&mut renamed, &about, &document("pass", (1, 2)), None).unwrap();
    let stop = judge(&renamed, &[]).unwrap_err().to_string();
    for part in [WARD, "2026-03-02T12:00:00.000Z", "FR-9-AC-9"] {
        assert!(stop.contains(part), "{part} is not in {stop}");
    }
}

#[trace("FR-280-AC-6", "FR-280-AC-23", "FR-280-AC-24")]
#[test]
fn tc_1555_055_the_report_shows_the_newest_sessions_in_words() {
    let lines = |rows: &[Row]| -> Vec<String> {
        let report = judge(&store(rows), &[]).unwrap();
        report.sessions.iter().map(SessionReport::line).collect()
    };
    let at = |day: u8| format!("{CRITERION} {WARD} 2026-03-{day:02}T12:00:00.000Z: ");
    assert_eq!(
        lines(&[
            (WARD, "pass", (1, 2), 2),
            (WARD, "nothing-observed", (2, 3), 3)
        ]),
        [at(3) + "no access observed, covered until 2026-03-03T00:00:00Z"]
    );
    assert_eq!(
        lines(&[(WARD, "pass", (1, 5), 5), (WARD, "incomplete", (3, 3), 6)]),
        [
            at(5) + "held in every window, covered until 2026-03-05T00:00:00Z",
            at(6) + "incomplete: sequence_gap, no covered period",
        ]
    );
    assert_eq!(
        lines(&[(WARD, "violation", (1, 2), 2), (WARD, "pass", (2, 3), 3)]),
        [
            at(2) + "violation, open, covered until 2026-03-02T00:00:00Z",
            at(3) + "held in every window, covered until 2026-03-03T00:00:00Z",
        ]
    );
    let store = store(&[(WARD, "pass", (1, 2), 2), (WARD, "incomplete", (2, 3), 3)]);
    let report = judge(&store, &[]).unwrap();
    let [only] = report.faults.as_slice() else {
        panic!("one fault");
    };
    let text = only.to_string();
    for part in ["2026-03-03T12:00:00.000Z", WARD, "incomplete: sequence_gap"] {
        assert!(text.contains(part), "{part} is not in {text}");
    }
    assert_eq!(read_bindings(&store).unwrap().bindings.len(), 1);
    assert_eq!(
        read_sessions(&MemoryEvidence::new()).unwrap(),
        StoredSessions::default()
    );
}

/// Each file of these sessions that is in the store.
fn files(store: &MemoryEvidence, days: &[u8]) -> Vec<String> {
    days.iter()
        .flat_map(|day| [run_file(WARD, *day), document_file(WARD, *day)])
        .filter(|path| store.read(path).unwrap().is_some())
        .collect()
}

#[trace("FR-280-AC-22", "FR-030-AC-51")]
#[test]
fn tc_1555_056_collection_keeps_violations_the_newest_and_what_is_attested() {
    let all = [
        (WARD, "pass", (1, 2), 2),
        (WARD, "violation", (2, 3), 3),
        (WARD, "pass", (3, 9), 4),
        (WARD, "incomplete", (4, 5), 5),
        (WARD, "pass", (5, 6), 6),
    ];
    let before = store(&all);
    let collect = |store: &MemoryEvidence| {
        let mut store = store.clone();
        let deleted = gc(&mut store, false, &mut Vec::new()).unwrap();
        (store, deleted)
    };
    let (after, deleted) = collect(&before);
    let mut expected = files(&before, &[2, 5]);
    expected.sort();
    assert_eq!(deleted, expected);
    assert_eq!(files(&after, &[3, 4, 6]).len(), 6);
    let mut untouched = before.clone();
    let named = gc(&mut untouched, true, &mut Vec::new()).unwrap();
    assert_eq!(named, expected, "a dry run names the same files");
    assert_eq!(untouched, before);
    let logs = after.list_files("retired").unwrap();
    let [log] = logs.as_slice() else {
        panic!("one log");
    };
    let log = after.read(&format!("retired/{log}")).unwrap().unwrap();
    for (day, is_named) in [(2, true), (3, false), (4, false), (5, true), (6, false)] {
        for file in files(&before, &[day]) {
            assert_eq!(log.contains(&file), is_named, "{file}");
        }
    }
    let judged = |store| faults(&judge(store, &[]).unwrap());
    assert_eq!(judged(&after), judged(&before));

    let mut attested = before.clone();
    let listed =
        json!({ "targets": [{ "material": [format!("spec/evidence/{}", run_file(WARD, 2))] }] });
    attested
        .write("inspections/a.json", listed.to_string().as_bytes())
        .unwrap();
    let (_, deleted) = collect(&attested);
    let mut expected = files(&before, &[5]);
    expected.sort();
    assert_eq!(deleted, expected);

    let mut damaged = before.clone();
    damaged.remove(&document_file(WARD, 6)).unwrap();
    assert_eq!(collect(&damaged).1, Vec::<String>::new());

    // The entry alone still says that it was a violation.
    let mut hidden = before;
    change(&mut hidden, &document_file(WARD, 3), |document| {
        document["outcome"] = json!("pass");
    });
    assert_eq!(collect(&hidden).1, Vec::<String>::new());
}

/// An attestation that is in order and lists these files.
fn attestation(material: &[String]) -> AdmittedInspection {
    AdmittedInspection {
        signed: Signed {
            file: "spec/evidence/inspections/a.json".to_owned(),
            commit: Some("1".repeat(40)),
            signer: Signer::Admitted {
                actor: "owner@example.invalid".to_owned(),
                admission_ref: "signed-commit".to_owned(),
            },
            record: InspectionAttestation {
                protocol: INSPECTION_PROTOCOL.to_owned(),
                targets: vec![InspectedTarget {
                    target: TargetLocus {
                        source: "s".to_owned(),
                        document: "d".to_owned(),
                        id: CRITERION.to_owned(),
                        origin: "criterion".to_owned(),
                        row: None,
                        line: None,
                    },
                    material: material
                        .iter()
                        .map(|file| format!("spec/evidence/{file}"))
                        .collect(),
                    questions: vec![InspectionQuestion {
                        id: "Q1".to_owned(),
                        text: "Why can it be closed?".to_owned(),
                        finding: Finding::Pass,
                        note: "The audit entry was late.".to_owned(),
                    }],
                }],
                procedure: "read".to_owned(),
                recording_tool: Tool {
                    name: "editor".to_owned(),
                    version: "1.0.0".to_owned(),
                },
                ci_not_applicable_reason: CiNotApplicable::RequiresHumanJudgement,
            },
        },
        material_current: vec![Some(true)],
    }
}

/// The same with the question that asks to retire the suite.
fn retirement(material: &[String]) -> AdmittedInspection {
    let mut admitted = attestation(material);
    let questions = &mut admitted.signed.record.targets[0].questions;
    questions.push(InspectionQuestion {
        id: "retire-suite".to_owned(),
        text: "Why does the suite no longer speak for the criterion?".to_owned(),
        finding: Finding::Pass,
        note: "The source was switched off.".to_owned(),
    });
    admitted
}

/// What the commit that introduced an attestation says, when it held `store`.
fn introduced_in(store: &MemoryEvidence, missing: &[String]) -> Introduced {
    let mut held = BTreeSet::new();
    for suite in [WARD, LAB] {
        for family in [RUNS_DIR, ANALYSIS_REPORTS_DIR] {
            for name in store.list_files(&format!("{family}/{suite}")).unwrap() {
                held.insert(format!("spec/evidence/{family}/{suite}/{name}"));
            }
        }
    }
    Introduced {
        at: Some("2026-03-20T10:00:00+01:00".to_owned()),
        missing: missing
            .iter()
            .map(|file| format!("spec/evidence/{file}"))
            .collect(),
        held: Some(held),
    }
}

/// The closings of an attestation that was introduced with `store` as it is.
fn closings(
    store: &MemoryEvidence,
    admitted: &AdmittedInspection,
    missing: &[String],
) -> Vec<Closing> {
    closings_of(store, admitted, &introduced_in(store, missing))
}

fn closings_of(
    store: &MemoryEvidence,
    admitted: &AdmittedInspection,
    introduced: &Introduced,
) -> Vec<Closing> {
    let stored = read_sessions(store).unwrap();
    let targets = admitted.signed.record.targets.iter().enumerate();
    targets
        .filter_map(|(index, target)| {
            let listed = listed_sessions(target, &stored)?;
            Closing::new(admitted, index, listed, introduced)
        })
        .collect()
}

#[trace("FR-280-AC-19", "FR-280-AC-21", "FR-280-AC-24")]
#[test]
fn tc_1555_057_a_closing_attestation_closes_exactly_what_it_lists() {
    let store = store(&[
        (WARD, "violation", (1, 2), 2),
        (WARD, "violation", (2, 3), 3),
        (WARD, "pass", (3, 4), 4),
    ]);
    let open = |days: &[u8]| -> Vec<_> {
        days.iter()
            .map(|day| fault(WARD, *day, Fault::OpenViolation))
            .collect()
    };
    let judged = |days: &[u8]| {
        let closing = closings(&store, &attestation(&files(&store, days)), &[]);
        judge(&store, &closing).unwrap()
    };
    assert_eq!(faults(&judge(&store, &[]).unwrap()), open(&[2, 3]));
    let report = judged(&[2]);
    assert_eq!(faults(&report), open(&[3]));
    let closed = report.sessions[0].violation.as_ref().unwrap();
    assert_eq!(closed.state, ViolationStanding::Closed);
    assert_eq!(closed.closed_by.as_deref(), Some("owner@example.invalid"));
    assert_eq!(
        closed.closed_at.as_deref(),
        Some("2026-03-20T10:00:00+01:00")
    );
    assert_eq!(
        closed.record.as_deref(),
        Some("spec/evidence/inspections/a.json")
    );
    assert_eq!(
        closed.notes.as_ref().unwrap(),
        &["The audit entry was late."]
    );
    let line = report.sessions[0].line();
    let words = "violation, closed by owner@example.invalid on 2026-03-20, covered until";
    assert!(line.contains(words), "{line}");
    assert_eq!(faults(&judged(&[2, 3])), []);
}

#[trace("FR-280-AC-20")]
#[test]
fn tc_1555_058_an_attestation_that_is_not_in_order_closes_nothing_and_says_why() {
    let store = store(&[(WARD, "violation", (1, 2), 2), (WARD, "pass", (2, 3), 3)]);
    let both = files(&store, &[2]);
    let cases: [(&str, Change<AdmittedInspection>); 10] = [
        ("not admitted: unsigned", |admitted| {
            admitted.signed.signer = Signer::Rejected("unsigned".to_owned());
        }),
        ("not admitted: no signature verifier", |admitted| {
            admitted.signed.signer = Signer::Unavailable("no signature verifier".to_owned());
        }),
        ("does not list analysis-reports/", |admitted| {
            admitted.signed.record.targets[0].material.pop();
        }),
        ("which is no file of a session", |admitted| {
            let material = &mut admitted.signed.record.targets[0].material;
            material.push("README.md".to_owned());
        }),
        ("did not pass", |admitted| {
            admitted.signed.record.targets[0].questions[0].finding = Finding::Fail;
        }),
        ("no question", |admitted| {
            admitted.signed.record.targets[0].questions.clear();
        }),
        ("an empty note", |admitted| {
            admitted.signed.record.targets[0].questions[0].note = " ".to_owned();
        }),
        ("another criterion", |admitted| {
            admitted.signed.record.targets[0].target.id = "FR-1-AC-2".to_owned();
        }),
        ("changed after it", |admitted| {
            admitted.material_current = vec![Some(false)];
        }),
        ("could not be compared", |admitted| {
            admitted.material_current = vec![None];
        }),
    ];
    for (reason, change) in cases {
        let mut admitted = attestation(&both);
        change(&mut admitted);
        let report = judge(&store, &closings(&store, &admitted, &[])).unwrap();
        assert_eq!(
            faults(&report),
            [fault(WARD, 2, Fault::OpenViolation)],
            "{reason}"
        );
        let error = report.sessions[0].error.as_deref().unwrap_or_default();
        assert!(error.contains(reason), "{reason} is not in {error}");
        assert!(error.contains("inspections/a.json"), "{error}");
    }
    let in_order = closings(&store, &attestation(&both), &[]);
    assert_eq!(faults(&judge(&store, &in_order).unwrap()), []);
}

#[trace("FR-280-AC-20")]
#[test]
fn tc_1555_059_a_violation_whose_document_was_missing_then_is_closed_by_its_run() {
    let mut store = store(&[(WARD, "violation", (1, 2), 2), (WARD, "pass", (2, 3), 3)]);
    let path = document_file(WARD, 2);
    let text = store.read(&path).unwrap().unwrap();
    store.remove(&path).unwrap();
    let run_alone = attestation(&[run_file(WARD, 2)]);
    let was_missing = closings(&store, &run_alone, std::slice::from_ref(&path));
    assert_eq!(faults(&judge(&store, &was_missing).unwrap()), []);
    let open = [fault(WARD, 2, Fault::OpenViolation)];
    let removed_later = closings(&store, &run_alone, &[]);
    assert_eq!(faults(&judge(&store, &removed_later).unwrap()), open);
    // Found again: nobody looked at it.
    store.write(&path, text.as_bytes()).unwrap();
    assert_eq!(faults(&judge(&store, &was_missing).unwrap()), open);
}

/// An attestation, the faults it leaves, and why the report says that the suite
/// is not retired. The suite is retired when no fault is left.
type Retirement = (
    &'static str,
    AdmittedInspection,
    Vec<(String, u8, Fault)>,
    Option<&'static str>,
);

#[allow(clippy::too_many_lines, reason = "a table of attestations")]
#[trace("FR-280-AC-29")]
#[test]
fn tc_1555_060_only_the_question_and_the_whole_list_retire_a_suite() {
    let store = store(&[
        (WARD, "violation", (1, 2), 2),
        (WARD, "incomplete", (2, 5), 5),
        (LAB, "pass", (1, 6), 6),
    ]);
    let all = files(&store, &[2, 5]);
    // The document of the incomplete session is left out, also when a second
    // target lists it.
    let part = &all[..3];
    let mut divided = retirement(part);
    let mut rest = retirement(&all[3..]).signed.record.targets;
    divided.signed.record.targets.append(&mut rest);
    divided.material_current.push(Some(true));
    let changed = |change: Change<AdmittedInspection>| {
        let mut admitted = retirement(&all);
        change(&mut admitted);
        admitted
    };
    let failed = changed(|admitted| {
        admitted.signed.record.targets[0].questions[1].finding = Finding::Fail;
    });
    let without_note = changed(|admitted| {
        admitted.signed.record.targets[0].questions[1].note = " ".to_owned();
    });
    let changed_file = changed(|admitted| admitted.material_current = vec![Some(false)]);

    let open = vec![
        fault(WARD, 2, Fault::OpenViolation),
        fault(WARD, 5, Fault::NotAPass),
    ];
    // Closed, and the newest session is still no pass.
    let closed = vec![fault(WARD, 5, Fault::NotAPass)];
    let cases: [Retirement; 9] = [
        (
            "the question and the whole list",
            retirement(&all),
            vec![],
            None,
        ),
        ("the whole list", attestation(&all), closed.clone(), None),
        (
            "the question and a file short",
            retirement(part),
            closed.clone(),
            Some("does not list analysis-reports/WARD/2026-03-05T12"),
        ),
        (
            "the question and one session",
            retirement(&all[..2]),
            closed.clone(),
            Some("does not list runs/WARD/2026-03-05T12"),
        ),
        (
            "the question and the other session",
            retirement(&all[2..]),
            open.clone(),
            Some("does not list runs/WARD/2026-03-02T12"),
        ),
        (
            "the list over two targets",
            divided,
            closed,
            Some("does not list analysis-reports/WARD/2026-03-05T12"),
        ),
        (
            "a question that failed",
            failed,
            open.clone(),
            Some("its question retire-suite did not pass"),
        ),
        (
            "a question without a note",
            without_note,
            open.clone(),
            Some("its question retire-suite has an empty note"),
        ),
        (
            "a changed file",
            changed_file,
            open,
            Some("a file it lists changed after it"),
        ),
    ];
    for (name, admitted, expected, reason) in cases {
        let report = judge(&store, &closings(&store, &admitted, &[])).unwrap();
        assert_eq!(faults(&report), expected, "{name}");
        let is_retired = expected.is_empty();
        assert_eq!(report.retired == [WARD], is_retired, "{name}");
        let lines: Vec<String> = report.sessions.iter().map(SessionReport::line).collect();
        let by = "retired by owner@example.invalid on 2026-03-20";
        assert_eq!(
            lines.iter().filter(|line| line.contains(by)).count(),
            if is_retired { 2 } else { 0 },
            "{name}: {lines:?}"
        );
        // The newest session of the suite says why, and no other one.
        let start = "spec/evidence/inspections/a.json does not retire the suite: ";
        let said: Vec<&String> = lines.iter().filter(|line| line.contains(start)).collect();
        assert_eq!(
            said.len(),
            usize::from(reason.is_some()),
            "{name}: {lines:?}"
        );
        if let (Some(line), Some(reason)) = (said.first(), reason) {
            assert!(line.contains("WARD 2026-03-05T12"), "{name}: {line}");
            assert!(line.contains(reason), "{name}: {line}");
        }
    }
}

#[trace("FR-280-AC-29")]
#[test]
fn tc_1555_063_a_retirement_ends_with_a_further_session_and_needs_a_successor() {
    let rows = [
        (WARD, "violation", (1, 2), 2),
        (WARD, "incomplete", (2, 5), 5),
        (LAB, "pass", (1, 6), 6),
    ];
    let retired = |store: &MemoryEvidence, admitted: &AdmittedInspection| {
        judge(store, &closings(store, admitted, &[])).unwrap()
    };
    let mut further = store(&rows);
    let all = files(&further, &[2, 5]);
    let pass = document("pass", (5, 6));
    write_session(&mut further, &key(WARD, 6), &pass, None).unwrap();
    let report = retired(&further, &retirement(&all));
    assert_eq!(report.retired, Vec::<String>::new());
    let said = report
        .sessions
        .iter()
        .find_map(|session| session.error.as_deref());
    let words = "does not retire the suite: it does not list runs/WARD/2026-03-06T12";
    assert!(said.is_some_and(|said| said.contains(words)), "{said:?}");

    // Another suite has to reach further than every period of this one.
    for days in [(1, 5), (1, 4)] {
        let mut rows = rows;
        rows[2].2 = days;
        let store = store(&rows);
        let report = retired(&store, &retirement(&all));
        assert_eq!(faults(&report), [fault(WARD, 5, Fault::NothingFurther)]);
    }
    let alone = store(&rows[..2]);
    let report = retired(&alone, &retirement(&all));
    assert_eq!(faults(&report), [fault(WARD, 5, Fault::NothingFurther)]);
}

/// Put the attestation into the store, as `gc` reads it.
fn write_attestation(store: &mut MemoryEvidence, admitted: &AdmittedInspection) {
    let text = serde_json::to_string(&admitted.signed.record).unwrap();
    store.write("inspections/a.json", text.as_bytes()).unwrap();
}

/// The faults and the retired suites.
fn said(report: &MonitoringReport) -> (Vec<(String, u8, Fault)>, Vec<String>) {
    (faults(report), report.retired.clone())
}

/// Every suite of three sessions, with a successor and without one, and lists of
/// its sessions in an attestation that asks to retire it. Then `gc`, or a person
/// by hand, deletes what the list leaves out.
#[trace("FR-280-AC-22", "FR-280-AC-29", "FR-030-AC-51")]
#[test]
fn tc_1555_064_a_deletion_never_completes_the_list_of_a_retirement() {
    const KINDS: [&str; 3] = ["pass", "incomplete", "violation"];
    let lists: [&[u8]; 4] = [&[4], &[2, 4], &[3, 4], &[2, 3, 4]];
    let mut stores = Vec::new();
    for first in KINDS {
        for second in KINDS {
            for third in KINDS {
                let rows = [
                    (WARD, first, (1, 2), 2),
                    (WARD, second, (2, 3), 3),
                    (WARD, third, (3, 4), 4),
                    (LAB, "pass", (1, 6), 6),
                ];
                for count in [3, 4] {
                    let name = format!("{first}, {second}, {third} of {count}");
                    stores.push((name, store(&rows[..count])));
                }
            }
        }
    }
    for (name, sound) in &stores {
        for days in lists {
            let name = format!("{name}, listed {days:?}");
            let is_whole = days.len() == 3;
            let admitted = retirement(&files(sound, days));
            let mut before = sound.clone();
            write_attestation(&mut before, &admitted);
            let introduced = introduced_in(&before, &[]);
            let judged = |store: &MemoryEvidence| {
                said(&judge(store, &closings_of(store, &admitted, &introduced)).unwrap())
            };
            let first = judged(&before);
            assert_eq!(first.1 == [WARD], is_whole, "{name}");

            let mut after = before.clone();
            let deleted = gc(&mut after, false, &mut Vec::new()).unwrap();
            assert_eq!(deleted, Vec::<String>::new(), "{name}");
            assert_eq!(judged(&after), first, "gc: {name}");

            for day in [2, 3].iter().filter(|day| !days.contains(day)) {
                for file in files(&before, &[*day]) {
                    after.remove(&file).unwrap();
                }
            }
            assert_eq!(judged(&after).1 == [WARD], is_whole, "by hand: {name}");
        }
    }
    assert_eq!(stores.len(), 54);
}

#[trace("FR-280-AC-22", "FR-280-AC-29")]
#[test]
fn tc_1555_065_collection_after_a_further_session_does_not_bring_a_retirement_back() {
    let mut store = store(&[(WARD, "pass", (2, 4), 4), (WARD, "pass", (3, 5), 5)]);
    let admitted = retirement(&files(&store, &[4, 5]));
    write_attestation(&mut store, &admitted);
    let introduced = introduced_in(&store, &[]);
    // Older by its period and by its record, so that it decides nothing.
    let older = document("pass", (1, 2));
    write_session(&mut store, &key(WARD, 2), &older, None).unwrap();
    let judged = |store: &MemoryEvidence| {
        said(&judge(store, &closings_of(store, &admitted, &introduced)).unwrap())
    };
    let before = judged(&store);
    assert_eq!(before, (vec![], vec![]));
    gc(&mut store, false, &mut Vec::new()).unwrap();
    assert_eq!(judged(&store), before);
    assert_eq!(files(&store, &[2]).len(), 2);
}

/// A suite that is good and reaches further than every other one: it is healthy
/// when it is not retired, and has nothing further when it is or may be.
#[trace("FR-280-AC-29", "FR-280-AC-20")]
#[test]
fn tc_1555_066_a_retirement_that_cannot_be_checked_is_not_taken_for_none() {
    type Host = Change<(AdmittedInspection, Introduced)>;
    let store = store(&[(WARD, "pass", (1, 6), 6), (LAB, "pass", (1, 5), 5)]);
    let cases: [(&str, bool, Host); 9] = [
        ("", true, |_| {}),
        ("no signature verifier", true, |(admitted, _)| {
            admitted.signed.signer = Signer::Unavailable("no signature verifier".to_owned());
        }),
        ("changed after it", true, |(admitted, _)| {
            admitted.material_current = vec![Some(false)];
        }),
        ("could not be compared", true, |(admitted, _)| {
            admitted.material_current = vec![None];
        }),
        ("the time of the commit", true, |(_, introduced)| {
            introduced.at = None;
        }),
        ("the files that the suite held", true, |(_, introduced)| {
            introduced.held = None;
        }),
        ("not admitted: unsigned", false, |(admitted, _)| {
            admitted.signed.signer = Signer::Rejected("unsigned".to_owned());
        }),
        ("an empty note", false, |(admitted, _)| {
            admitted.signed.record.targets[0].questions[1].note = " ".to_owned();
        }),
        (
            "does not list runs/WARD/1.json, which the suite held in the commit",
            false,
            |(_, introduced)| {
                let held = introduced.held.as_mut().unwrap();
                held.insert("spec/evidence/runs/WARD/1.json".to_owned());
            },
        ),
    ];
    for (reason, may_be_retired, change) in cases {
        let mut host = (retirement(&files(&store, &[6])), introduced_in(&store, &[]));
        change(&mut host);
        let report = judge(&store, &closings_of(&store, &host.0, &host.1)).unwrap();
        let expected = if may_be_retired {
            vec![fault(WARD, 6, Fault::NothingFurther)]
        } else {
            vec![]
        };
        assert_eq!(faults(&report), expected, "{reason}");
        assert_eq!(report.retired == [WARD], reason.is_empty(), "{reason}");
        let error = report
            .sessions
            .iter()
            .find_map(|session| session.error.as_deref())
            .unwrap_or_default();
        assert!(error.contains(reason), "{reason} is not in {error}");
    }
}

/// Two branches can each begin a suite with the same name.
#[trace("FR-280-AC-22")]
#[test]
fn tc_1555_067_collection_leaves_a_suite_about_two_criteria_alone() {
    let mut store = store(&[
        (WARD, "pass", (1, 2), 2),
        (WARD, "pass", (2, 3), 3),
        (WARD, "pass", (3, 4), 4),
    ]);
    let mut collected = store.clone();
    let deleted = gc(&mut collected, true, &mut Vec::new()).unwrap();
    assert_eq!(deleted.len(), 4, "with one criterion it collects two");
    change(&mut store, &run_file(WARD, 2), |run| {
        run["entries"][0]["traceIds"] = json!(["FR-1-AC-2"]);
    });
    let stored = read_sessions(&store).unwrap();
    assert_eq!(stored.sessions[0].criterion.as_deref(), Some("FR-1-AC-2"));
    assert_eq!(stored.sessions[0].error, None);
    let deleted = gc(&mut store, false, &mut Vec::new()).unwrap();
    assert_eq!(deleted, Vec::<String>::new());
}
