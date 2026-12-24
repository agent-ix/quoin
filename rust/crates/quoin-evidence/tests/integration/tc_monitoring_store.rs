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
    Claim, Closing, Fault, Introduced, MonitoringReport, MonitoringStop, Reason, SessionFault,
    SessionKey, SessionReport, SessionResult, Span, StoredSessions, ViolationStanding, Watched,
    judge_sessions, listed_sessions,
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

use crate::monitoring_support::{
    CRITERION, about, change, document, first_version, moment, rewrite,
};

const OTHER: &str = "FR-1-AC-2";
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
    let known = BTreeSet::from([CRITERION, OTHER]);
    let stored = read_sessions(store).unwrap();
    let bindings = read_bindings(store).unwrap().bindings;
    judge_sessions(&stored, &bindings, closings, &known)
}

/// Suite, day of the record and reason of each fault.
fn faults(report: &MonitoringReport) -> Vec<(String, u8, Fault)> {
    faults_of(report, CRITERION)
}

fn faults_of(report: &MonitoringReport, criterion: &str) -> Vec<(String, u8, Fault)> {
    report
        .faults_of(criterion)
        .map(|fault| {
            let day = fault.timestamp.as_ref().unwrap()[8..10].parse().unwrap();
            (fault.suite.clone(), day, fault.fault)
        })
        .collect()
}

fn fault(suite: &str, day: u8, fault: Fault) -> (String, u8, Fault) {
    (suite.to_owned(), day, fault)
}

fn other_run(suite: &str, day: u8) -> RunRecord {
    RunRecord {
        schema_version: 1,
        suite: SuiteId::new(suite),
        tool: "cargo-nextest 0.9.0".to_owned(),
        evidence_kind: None,
        timestamp: key(suite, day).timestamp,
        entries: vec![RunEntry::new("a::test".to_owned(), Outcome::Pass)],
        source: None,
        measured_suite: None,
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

    let changes: [(&str, Change<SessionResult>); 3] = [
        ("source", |result| result.source = "lab-records".to_owned()),
        ("rule", |result| result.rule.authority = "acme".to_owned()),
        ("rule", |result| result.rule.identity = "orders".to_owned()),
    ];
    for (what, change) in changes {
        let mut result = document("pass", (2, 3));
        change(&mut result);
        let refusal = write_session(&mut store, &key(WARD, 3), &result, None).unwrap_err();
        assert!(refusal.to_string().contains(what), "{what}: {refusal}");
    }
    let mut about_other = key(WARD, 3);
    about_other.criterion = OTHER.to_owned();
    let result = about(document("pass", (2, 3)), OTHER);
    let refusal = write_session(&mut store, &about_other, &result, None).unwrap_err();
    assert!(refusal.to_string().contains("criterion"), "{refusal}");
    assert_eq!(store, whole);

    let mut tests = MemoryEvidence::new();
    write_run(&mut tests, &other_run(WARD, 1)).unwrap();
    let before = tests.clone();
    let result = document("pass", (2, 3));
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
        ("another criterion in the document", |store| {
            rewrite(store, &key(WARD, 2), |value| {
                value["criterion"] = json!(OTHER);
            });
        }),
        ("no criterion in the document", |store| {
            rewrite(store, &key(WARD, 2), |value| {
                value.as_object_mut().unwrap().remove("criterion");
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
        ("another criterion in the run", |store| {
            entry(store, |entry| entry["traceIds"] = json!([OTHER]));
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
            let mut found = faults(&report);
            // What a session cannot say any more, the later pass may have lost.
            found.retain(|found| *found != fault(WARD, 5, Fault::BehindHole));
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
    // Version 2 of the document names the criterion also without the run.
    let mut alone = store(&[(WARD, "pass", (1, 2), 2)]);
    alone.write(&run_file(WARD, 2), b"{").unwrap();
    let expected = [fault(WARD, 2, Fault::NotAccepted)];
    assert_eq!(faults(&judge(&alone, &[]).unwrap()), expected);

    let mut alone = MemoryEvidence::new();
    let old = first_version(document("pass", (1, 2)));
    write_session(&mut alone, &key(WARD, 2), &old, None).unwrap();
    alone.write(&run_file(WARD, 2), b"{").unwrap();
    let stop = judge(&alone, &[]).unwrap_err();
    assert!(matches!(stop, MonitoringStop::NoCriterion { .. }), "{stop}");

    let mut renamed = MemoryEvidence::new();
    let mut unknown = key(WARD, 2);
    unknown.criterion = "FR-9-AC-9".to_owned();
    let result = about(document("pass", (1, 2)), "FR-9-AC-9");
    write_session(&mut renamed, &unknown, &result, None).unwrap();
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
        [at(3) + "nothing observed that the rule is about, covered until 2026-03-03T00:00:00Z"]
    );
    assert_eq!(
        lines(&[(WARD, "pass", (1, 5), 5), (WARD, "incomplete", (3, 3), 6)]),
        [
            at(5) + "held in every window of this session, covered until 2026-03-05T00:00:00Z",
            at(6) + "incomplete: sequence_gap, no covered period",
        ]
    );
    assert_eq!(
        lines(&[(WARD, "violation", (1, 2), 2), (WARD, "pass", (2, 3), 3)]),
        [
            at(2) + "violation, open, covered until 2026-03-02T00:00:00Z",
            at(3) + "held in every window of this session, covered until 2026-03-03T00:00:00Z",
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

/// Nothing is removed from a suite of sessions, whatever is in it.
#[trace("FR-280-AC-22", "FR-030-AC-51")]
#[test]
fn tc_1555_056_collection_removes_no_file_of_a_session() {
    let sound = store(&[
        (WARD, "pass", (1, 2), 2),
        (WARD, "violation", (2, 3), 3),
        (WARD, "pass", (3, 9), 4),
        (WARD, "incomplete", (4, 5), 5),
        (WARD, "pass", (5, 6), 6),
    ]);
    let mut damaged = sound.clone();
    damaged.remove(&document_file(WARD, 6)).unwrap();
    let mut two_criteria = sound.clone();
    change(&mut two_criteria, &run_file(WARD, 2), |run| {
        run["entries"][0]["traceIds"] = json!([OTHER]);
    });
    for (name, before) in [
        ("sound", sound),
        ("damaged", damaged),
        ("about two criteria", two_criteria),
    ] {
        for is_dry in [true, false] {
            let mut after = before.clone();
            let deleted = gc(&mut after, is_dry, &mut Vec::new()).unwrap();
            assert_eq!(deleted, Vec::<String>::new(), "{name}");
            assert_eq!(after, before, "{name}");
        }
    }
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

/// The closings of an attestation, with the documents that were missing in the
/// commit that introduced it.
fn closings(
    store: &MemoryEvidence,
    admitted: &AdmittedInspection,
    missing: &[String],
) -> Vec<Closing> {
    let stored = read_sessions(store).unwrap();
    let introduced = Introduced {
        at: Some("2026-03-20T10:00:00+01:00".to_owned()),
        missing: missing
            .iter()
            .map(|file| format!("spec/evidence/{file}"))
            .collect(),
    };
    let targets = admitted.signed.record.targets.iter().enumerate();
    targets
        .filter_map(|(index, target)| {
            let listed = listed_sessions(target, &stored)?;
            Closing::new(admitted, index, listed, &introduced)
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

    // Each attestation has its line, whatever it says itself.
    let mut faulty = attestation(&both);
    faulty.signed.record.targets[0].questions[0].id = "Q\n1".to_owned();
    faulty.signed.record.targets[0].questions[0].note.clear();
    let mut unchecked = attestation(&both);
    unchecked.signed.file = "spec/evidence/inspections/b.json".to_owned();
    unchecked.signed.signer = Signer::Unavailable("no signature verifier".to_owned());
    let listed = [
        closings(&store, &faulty, &[]),
        closings(&store, &unchecked, &[]),
    ]
    .concat();
    let report = judge(&store, &listed).unwrap();
    let lines: Vec<&str> = report.sessions[0]
        .error
        .as_deref()
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("inspections/a.json closes nothing here: its question Q 1 has"));
    assert!(lines[1].contains("inspections/b.json") && lines[1].contains("no signature verifier"));
    assert_eq!(report.sessions[0].line().lines().count(), 3);
    let both_closed = [listed, in_order].concat();
    assert_eq!(faults(&judge(&store, &both_closed).unwrap()), []);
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
    // Without the document, nobody knows what the pass follows.
    let behind = fault(WARD, 3, Fault::BehindHole);
    let found = faults(&judge(&store, &was_missing).unwrap());
    assert_eq!(found, std::slice::from_ref(&behind));
    let open = [fault(WARD, 2, Fault::OpenViolation)];
    let removed_later = closings(&store, &run_alone, &[]);
    let found = faults(&judge(&store, &removed_later).unwrap());
    assert_eq!(found, [open[0].clone(), behind]);
    // Found again: nobody looked at it.
    store.write(&path, text.as_bytes()).unwrap();
    assert_eq!(faults(&judge(&store, &was_missing).unwrap()), open);
}

/// A binding that somebody wrote or left behind gives a criterion no share in
/// the sessions about another one.
#[trace("FR-280-AC-29")]
#[test]
fn tc_1555_060_a_binding_counts_only_when_a_session_names_the_criterion() {
    let passed = store(&[
        (WARD, "pass", (1, 2), 2),
        (WARD, "pass", (2, 3), 3),
        (LAB, "pass", (1, 4), 4),
    ]);
    let none = Vec::<SessionFault>::new();
    assert_eq!(judge(&passed, &[]).unwrap().faults, none);
    let mut bound = passed;
    change(&mut bound, "bindings.json", |graph| {
        let bindings = graph["bindings"].as_array_mut().unwrap();
        let mut other = bindings
            .iter()
            .find(|binding| binding["suite"] == WARD)
            .unwrap()
            .clone();
        other["obligation"] = json!(OTHER);
        bindings.push(other);
    });
    let report = judge(&bound, &[]).unwrap();
    assert!(faults(&report).is_empty(), "{report:?}");
    let does_not_count = [fault(WARD, 3, Fault::NotNamed)];
    assert_eq!(faults_of(&report, OTHER), does_not_count);
    let said = report.faults_of(OTHER).next().unwrap().to_string();
    for part in [WARD, "2026-03-03T12:00:00.000Z", CRITERION, OTHER] {
        assert!(said.contains(part), "{part} is not in {said}");
    }

    // What else is wrong in the suite is about the other criterion only.
    let mut open = bound.clone();
    let violation = document("violation", (3, 4));
    write_session(&mut open, &key(WARD, 4), &violation, None).unwrap();
    let report = judge(&open, &[]).unwrap();
    assert_eq!(faults(&report), [fault(WARD, 4, Fault::OpenViolation)]);
    let does_not_count = [fault(WARD, 4, Fault::NotNamed)];
    assert_eq!(faults_of(&report, OTHER), does_not_count);

    // One session that names it is enough, also an older one.
    let mut named = bound.clone();
    rewrite(&mut named, &key(WARD, 2), |document| {
        document["criterion"] = json!(OTHER);
    });
    change(&mut named, &run_file(WARD, 2), |run| {
        run["entries"][0]["traceIds"] = json!([OTHER]);
    });
    assert_eq!(judge(&named, &[]).unwrap().faults, none);

    // The sessions made both bindings, and none of them is left.
    for day in [2, 3] {
        bound.remove(&run_file(WARD, day)).unwrap();
        bound.remove(&document_file(WARD, day)).unwrap();
    }
    let assert_lost = |store: &MemoryEvidence| {
        let report = judge(store, &[]).unwrap();
        for criterion in [CRITERION, OTHER] {
            let found: Vec<_> = report.faults_of(criterion).collect();
            let [fault] = found.as_slice() else {
                panic!("{criterion}: {found:?}");
            };
            assert_eq!((fault.fault, &fault.timestamp), (Fault::NotNamed, &None));
            assert!(fault.to_string().starts_with("the suite WARD holds no"));
        }
    };
    assert_lost(&bound);
    write_run(&mut bound, &other_run(WARD, 5)).unwrap();
    assert_lost(&bound);
}

/// The id in a run is no longer the only thing that says what a session is about, so
/// changing it takes no session away from its criterion.
#[trace("FR-280-AC-69", "FR-280-AC-8", "FR-280-AC-16", "FR-280-AC-20")]
#[test]
fn tc_2566_060_a_violation_whose_id_was_changed_still_holds_its_criterion_back() {
    for days in [
        vec![(1, 2, "pass"), (2, 3, "violation")],
        vec![
            (1, 2, "pass"),
            (2, 3, "violation"),
            (3, 4, "pass"),
            (4, 5, "pass"),
        ],
    ] {
        let rows: Vec<Row> = days
            .iter()
            .map(|(start, end, name)| (WARD, *name, (*start, *end), *end))
            .collect();
        let sound = store(&rows);
        assert_eq!(
            faults(&judge(&sound, &[]).unwrap()),
            [fault(WARD, 3, Fault::OpenViolation)]
        );
        let of_run = |store: &mut MemoryEvidence| {
            change(store, &run_file(WARD, 3), |run| {
                run["entries"][0]["traceIds"] = json!([OTHER]);
            });
        };
        let of_document = |store: &mut MemoryEvidence| {
            rewrite(store, &key(WARD, 3), |document| {
                document["criterion"] = json!(OTHER);
            });
        };
        let changes: [&dyn Fn(&mut MemoryEvidence); 2] = [&of_run, &of_document];
        for change_one in changes {
            let mut store = sound.clone();
            change_one(&mut store);
            let report = judge(&store, &[]).unwrap();
            for criterion in [CRITERION, OTHER] {
                let found = faults_of(&report, criterion);
                let expected = [fault(WARD, 3, Fault::OpenViolation)];
                assert_eq!(found, expected, "{criterion}");
            }
            let error = report.sessions.iter().find_map(|it| it.error.as_deref());
            let error = error.expect("the session is not accepted");
            for part in [CRITERION, OTHER, "/entries/0/traceIds"] {
                assert!(error.contains(part), "{part} is not in {error}");
            }

            // Nothing says for which of the two a person examined it.
            for criterion in [CRITERION, OTHER] {
                let files = [run_file(WARD, 3), document_file(WARD, 3)];
                let mut admitted = attestation(&files);
                let target = &mut admitted.signed.record.targets[0].target;
                criterion.clone_into(&mut target.id);
                let report = judge(&store, &closings(&store, &admitted, &[])).unwrap();
                for held_back in [CRITERION, OTHER] {
                    let expected = [fault(WARD, 3, Fault::OpenViolation)];
                    assert_eq!(faults_of(&report, held_back), expected, "{criterion}");
                }
                let error = report.sessions.iter().find_map(|it| it.error.as_deref());
                let error = error.expect("the attestation is refused");
                assert!(error.contains("name two criteria"), "{error}");
            }
        }
    }
}

/// A session of version 1 that is no `pass` says nowhere but in its run which
/// criterion it is about. So it counts for each criterion of its suite.
#[trace("FR-280-AC-70")]
#[test]
fn tc_2566_061_a_violation_of_version_1_holds_every_criterion_of_its_suite_back() {
    let mut store = MemoryEvidence::new();
    let pass = document("pass", (1, 2));
    write_session(&mut store, &key(WARD, 2), &pass, None).unwrap();
    let old = first_version(document("violation", (2, 3)));
    write_session(&mut store, &key(WARD, 3), &old, None).unwrap();
    let later = document("pass", (3, 4));
    write_session(&mut store, &key(WARD, 4), &later, None).unwrap();
    let expected = [fault(WARD, 3, Fault::OpenViolation)];
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), expected);
    assert_eq!(faults_of(&report, OTHER), []);
    assert!(!report.faults[0].to_string().contains("counts for each"));

    change(&mut store, &run_file(WARD, 3), |run| {
        run["entries"][0]["traceIds"] = json!([OTHER]);
    });
    let report = judge(&store, &[]).unwrap();
    for criterion in [CRITERION, OTHER] {
        assert_eq!(faults_of(&report, criterion), expected, "{criterion}");
    }
    let of_first = report.faults_of(CRITERION).next().unwrap().to_string();
    assert!(of_first.ends_with("so it counts for each"), "{of_first}");
}

/// Two criteria that share a suite, each with sessions of its own.
#[trace("FR-280-AC-69", "FR-280-AC-25")]
#[test]
fn tc_2566_062_a_confirmed_violation_holds_only_its_own_criterion_back() {
    let sound = store(&[(WARD, "pass", (1, 2), 2), (WARD, "pass", (2, 3), 3)]);
    let mut store = MemoryEvidence::new();
    let mut other = key(LAB, 4);
    other.criterion = OTHER.to_owned();
    let violation = about(document("violation", (3, 4)), OTHER);
    write_session(&mut store, &other, &violation, None).unwrap();
    // As a merge of two branches leaves it: no command records it so.
    let mut merged = sound;
    for family in [RUNS_DIR, ANALYSIS_REPORTS_DIR] {
        let text = store.read(&file_of(family, LAB, 4)).unwrap().unwrap();
        let path = file_of(family, WARD, 4);
        merged.write(&path, text.as_bytes()).unwrap();
    }
    change(&mut merged, &run_file(WARD, 4), |run| {
        run["suite"] = json!(WARD);
    });
    let report = judge(&merged, &[]).unwrap();
    assert_eq!(
        report
            .sessions
            .iter()
            .filter(|it| it.error.is_some())
            .count(),
        0
    );
    assert_eq!(faults(&report), []);
    let expected = [fault(WARD, 4, Fault::OpenViolation)];
    assert_eq!(faults_of(&report, OTHER), expected);
}

/// What `quoin evidence record --discharges` gives beside the document.
#[trace("FR-280-AC-71", "FR-280-AC-69")]
#[test]
fn tc_2566_063_a_document_is_recorded_only_for_the_criterion_that_it_names() {
    let mut store = MemoryEvidence::new();
    let mut other = key(WARD, 2);
    other.criterion = OTHER.to_owned();
    let result = document("pass", (1, 2));
    let refused = write_session(&mut store, &other, &result, None).unwrap_err();
    let refused = refused.to_string();
    for part in [CRITERION, OTHER, &run_file(WARD, 2)] {
        assert!(refused.contains(part), "{part} is not in {refused}");
    }
    assert_eq!(store, MemoryEvidence::new());
}

/// A last close that is raised together with the digest in the run contradicts the
/// numbers of the same document.
#[trace("FR-280-AC-47")]
#[test]
fn tc_2566_064_a_raised_last_close_does_not_hide_a_hole() {
    let mut store = MemoryEvidence::new();
    let (first, next) = numbered((1, 2), 1, 1);
    write_session(&mut store, &key(WARD, 2), &first, None).unwrap();
    let (second, _) = numbered((2, 3), next + 5, 1);
    write_session(&mut store, &key(WARD, 3), &second, None).unwrap();
    let hole = [fault(WARD, 3, Fault::BehindHole)];
    assert_eq!(faults(&judge(&store, &[]).unwrap()), hole);
    rewrite(&mut store, &key(WARD, 2), |document| {
        document["span"]["last_sequence"] = json!(next + 4);
    });
    let report = judge(&store, &[]).unwrap();
    let refused = fault(WARD, 2, Fault::NotAccepted);
    assert_eq!(faults(&report), [refused, hole[0].clone()]);
}

/// Without a window close, a session says no numbers. What it received is lost all the
/// same, also when every line of it was refused.
/// The first session ended at noon of the second day. Without a period that was asked
/// for, that instant is its period, and the next session has a window from before it.
#[trace("FR-280-AC-51", "FR-280-AC-52")]
#[test]
fn tc_2566_065_lines_without_a_window_close_leave_a_hole() {
    let after = |is_asked: bool, lines: u64, reasons: &[Reason], is_first_version: bool| {
        let mut result = document("incomplete-no-window", (1, 2));
        if !is_asked {
            let ended = moment("2026-03-02T12:00:00Z");
            result.period.start.clone_from(&ended);
            result.period.end.clone_from(&ended);
            result.covered_until = ended;
        }
        result.reasons = reasons.to_vec();
        result.track.as_mut().unwrap().followed.lines.count = lines;
        if is_first_version {
            result = first_version(result);
        }
        let mut store = MemoryEvidence::new();
        write_session(&mut store, &key(WARD, 2), &result, None).unwrap();
        let (pass, _) = numbered((2, 3), 7, 1);
        write_session(&mut store, &key(WARD, 3), &pass, None).unwrap();
        let report = judge(&store, &[]).unwrap();
        assert!(
            report
                .sessions
                .iter()
                .all(|session| session.error.is_none())
        );
        faults(&report)
    };
    let hole = [fault(WARD, 3, Fault::BehindHole)];
    let refused = [Reason::EventRefused, Reason::NoWindow];
    for is_asked in [true, false] {
        let after = |lines, reasons, version| after(is_asked, lines, reasons, version);
        assert_eq!(after(0, &[Reason::NoWindow], false), [], "{is_asked}");
        assert_eq!(after(3, &[Reason::NoWindow], false), hole, "{is_asked}");
        assert_eq!(after(3, &refused, false), hole, "{is_asked}");
        assert_eq!(after(3, &refused, true), hole, "{is_asked}");
        assert_eq!(after(0, &[Reason::NoWindow], true), [], "{is_asked}");
    }
}

/// The second session received lines and no window close, and ended after the first one
/// was recorded. The third one follows the first, so the criterion is healthy, and the
/// lines that nobody judged stay named.
#[trace("FR-280-AC-51", "FR-280-AC-57", "FR-280-AC-64")]
#[test]
fn tc_2566_066_lines_without_a_window_close_are_named_when_later_sessions_follow() {
    let mut store = MemoryEvidence::new();
    let (first, next) = numbered((2, 3), 11, 1);
    write_session(&mut store, &key(WARD, 3), &first, None).unwrap();
    let mut lines = document("incomplete-no-window", (3, 4));
    let ended = moment("2026-03-04T12:00:00Z");
    lines.period.start.clone_from(&ended);
    lines.period.end.clone_from(&ended);
    lines.covered_until = ended;
    lines.track.as_mut().unwrap().followed.lines.count = 9;
    write_session(&mut store, &key(WARD, 4), &lines, None).unwrap();
    let (last, _) = numbered((3, 5), next, 1);
    write_session(&mut store, &key(WARD, 5), &last, None).unwrap();
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), []);
    let series = report.series_of(CRITERION).next().unwrap();
    let before = "nothing says what came before 2026-03-02T00:00:00Z: the session 2026-03-04T12:00:00.000Z can have received events from before that";
    assert_eq!(series.lost, [before]);
    assert_eq!(series.claim.claim, Claim::NotComplete);
}

/// An archive that is recorded out of order, each file with its period: the second day
/// from a damaged file, the first day, and the second day again from a repaired one.
#[trace("FR-280-AC-51", "FR-280-AC-57", "FR-280-AC-64")]
#[test]
fn tc_2566_067_lines_of_a_later_period_are_no_loss_before_an_older_file() {
    let mut store = MemoryEvidence::new();
    let mut damaged = document("incomplete-no-window", (3, 4));
    damaged.covered_until.clone_from(&damaged.period.start);
    damaged.track.as_mut().unwrap().followed.lines.count = 9;
    write_session(&mut store, &key(WARD, 5), &damaged, None).unwrap();
    let (first, next) = numbered((2, 3), 1, 1);
    write_session(&mut store, &key(WARD, 6), &first, None).unwrap();
    let (repaired, _) = numbered((3, 4), next, 1);
    write_session(&mut store, &key(WARD, 7), &repaired, None).unwrap();
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), []);
    let series = report.series_of(CRITERION).next().unwrap();
    assert_eq!(series.holes, []);
    assert_eq!(series.lost, Vec::<String>::new());
    assert_eq!(series.claim.claim, Claim::Held);
}

/// The document of a session under another version of the rule.
fn with_rule(name: &str, days: (u8, u8), clause: &str, digit: &str) -> SessionResult {
    let mut result = document(name, days);
    clause.clone_into(&mut result.rule.clause);
    result.rule.digest = format!("sha256:{}", digit.repeat(64));
    result
}

/// A session under another version is stored. The binding then has the symbol of
/// the newest version that supported the criterion, and no other.
#[trace("FR-280-AC-27", "FR-280-AC-55", "FR-280-AC-56")]
#[test]
fn tc_2567_020_a_session_under_another_version_of_the_rule_is_stored() {
    let mut store = store(&[(WARD, "pass", (1, 2), 2)]);
    let symbols = |store: &MemoryEvidence| -> Vec<Vec<String>> {
        let bindings = read_bindings(store).unwrap().bindings;
        let of = |symbols: &[quoin_evidence::ids::SymbolId]| {
            let symbols = symbols.iter().map(|symbol| symbol.as_str().to_owned());
            symbols.collect()
        };
        bindings.iter().map(|it| of(&it.symbols)).collect()
    };
    let symbol = |clause: &str| vec![vec![format!("fsl-monitor-session:ward-records:{clause}")]];
    assert_eq!(symbols(&store), symbol("AccessIsAudited"));

    let violation = with_rule("violation", (2, 3), "Weaker", "7");
    write_session(&mut store, &key(WARD, 3), &violation, None).unwrap();
    assert_eq!(symbols(&store), symbol("AccessIsAudited"));
    let report = judge(&store, &[]).unwrap();
    let expected = [
        fault(WARD, 3, Fault::OpenViolation),
        fault(WARD, 2, Fault::RuleNotStated),
    ];
    assert_eq!(faults(&report), expected);

    let pass = with_rule("pass", (3, 4), "Weaker", "7");
    write_session(&mut store, &key(WARD, 4), &pass, None).unwrap();
    assert_eq!(symbols(&store), symbol("Weaker"));
}

/// The finding prints the options that state the change, and with them the next
/// session makes the criterion healthy.
#[trace("FR-280-AC-53", "FR-280-AC-54")]
#[test]
fn tc_2567_021_the_finding_prints_what_the_next_session_has_to_state() {
    let mut store = store(&[(WARD, "pass", (1, 2), 2)]);
    let old = document("pass", (1, 2)).rule;
    let clause = old.clause.as_str();
    let next = with_rule("pass", (2, 3), clause, "7");
    write_session(&mut store, &key(WARD, 3), &next, None).unwrap();
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), [fault(WARD, 2, Fault::RuleNotStated)]);
    let old = old.digest.trim_start_matches("sha256:").to_owned();
    let text = report.faults[0].to_string();
    let option = format!("--replaces-rule {old}");
    assert!(text.ends_with(&option), "{text}");

    let mut last = with_rule("pass", (3, 4), clause, "7");
    last.track.as_mut().unwrap().replaces_rule = BTreeSet::from([format!("sha256:{old}")]);
    write_session(&mut store, &key(WARD, 4), &last, None).unwrap();
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), []);
    let changes = &report.series[0].rule_changes;
    let [change] = changes.as_slice() else {
        panic!("one change: {changes:?}");
    };
    let states = change.stated_by.as_ref().map(ToString::to_string);
    assert_eq!(states.as_deref(), Some("2026-03-04T12:00:00.000Z"));
}

/// Two suites are not compared. Each shows its rule, so that a person can.
#[trace("FR-280-AC-66")]
#[test]
fn tc_2567_022_two_suites_with_two_rules_each_show_their_clause_and_digest() {
    let mut store = store(&[(WARD, "pass", (1, 2), 2)]);
    let weaker = with_rule("pass", (1, 3), "Weaker", "7");
    write_session(&mut store, &key(LAB, 3), &weaker, None).unwrap();
    let report = judge(&store, &[]).unwrap();
    assert_eq!(faults(&report), []);
    let shown: Vec<(String, String)> = report
        .series_of(CRITERION)
        .map(|series| {
            let [rule] = series.rules.as_slice() else {
                panic!("one rule: {series:?}");
            };
            let text = series.lines().join("\n");
            assert!(text.contains(&rule.version.to_string()), "{text}");
            (series.suite.clone(), rule.version.to_string())
        })
        .collect();
    let [lab, ward] = shown.as_slice() else {
        panic!("two suites: {shown:?}");
    };
    assert_eq!((lab.0.as_str(), ward.0.as_str()), (LAB, WARD));
    let start = format!("clause Weaker, rule {}, request ", "7".repeat(12));
    assert!(lab.1.starts_with(&start), "{lab:?}");
    assert!(
        ward.1.starts_with("clause AccessIsAudited, rule "),
        "{ward:?}"
    );
}

/// A pass over whole days whose first event has the number `first`, and the number after
/// its last one. Its rule had `watched` events to check.
fn numbered(days: (u8, u8), first: u64, watched: u64) -> (SessionResult, u64) {
    let mut result = document("pass", days);
    let lines = result.windows + result.events.seen;
    let track = result.track.as_mut().unwrap();
    track.followed.span = Some(Span {
        first,
        last: first + lines - 1,
        opened: result.period.start.clone(),
        closed: result.period.end.clone(),
    });
    let within = (watched > 0).then(|| result.period.start.clone());
    track.followed.watched = Watched {
        count: watched,
        unclassified: 0,
        first: within.clone(),
        last: within,
    };
    (result, first + lines)
}

/// The report names a hole that a later pass healed, and a pass that supports
/// nothing says why.
#[trace("FR-280-AC-49", "FR-280-AC-51", "FR-280-AC-64")]
#[test]
fn tc_2610_020_the_report_names_a_healed_hole_and_why_a_pass_supports_nothing() {
    let mut store = MemoryEvidence::new();
    let mut record = |day: u8, (result, next): (SessionResult, u64)| {
        write_session(&mut store, &key(WARD, day), &result, None).unwrap();
        (judge(&store, &[]).unwrap(), next)
    };
    let (_, next) = record(2, numbered((1, 2), 1, 1));
    let (report, after) = record(3, numbered((2, 3), next + 5, 1));
    assert_eq!(faults(&report), [fault(WARD, 3, Fault::BehindHole)]);
    let missing = format!("events {next} to {} are in no session", next + 4);
    assert!(
        report.faults[0].to_string().contains(&missing),
        "{report:?}"
    );

    let (report, after) = record(4, numbered((3, 4), after, 1));
    assert_eq!(faults(&report), []);
    let series = &report.series[0];
    assert!(series.is_impaired());
    assert_eq!(series.lost.len(), 1);
    assert!(series.lost[0].contains(&missing), "{series:?}");
    let shown = serde_json::to_value(&report).unwrap();
    let hole = &shown["series"][0]["holes"][0]["missing"];
    assert_eq!(*hole, json!({ "first": next, "last": next + 4 }));
    assert_eq!(shown["series"][0]["claim"]["claim"], "not_complete");

    let (report, _) = record(5, numbered((4, 5), after, 0));
    assert_eq!(faults(&report), [fault(WARD, 5, Fault::NotAPass)]);
    let text = report.faults[0].to_string();
    assert!(text.contains("nothing to check: 0 of "), "{text}");
}
