// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a session has in the store before it ends (FR-280): the record that a kill
//! leaves, the one that replaces it, and the store that refuses it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use rustix::process::Signal;
use serde_json::Value;

use crate::monitoring_support::{HOLDS, Site, WARD, files, json, until};
use crate::monitoring_ward::{Stream, Ward, at};
use crate::tc_monitor_command::assert_refused;

const VIOLATED: &str = "say violation 10 0";

fn runs(site: &Site) -> Vec<PathBuf> {
    files(&site.evidence().join("runs"))
}

/// After the second window the store has one record, with both violations. The stream
/// goes on, so that the kill comes in the middle of the session.
#[trace("FR-280-AC-59", "FR-280-AC-61")]
#[test]
fn tc_2566_010_a_killed_session_leaves_one_record_with_every_violation() {
    let ward = Ward::new();
    ward.site.tell(&[VIOLATED, VIOLATED, HOLDS]);
    let mut live = ward.site.live(&[("--from", &at(0)), ("--to", &at(20))]);
    live.send(&Stream::new(1, 3, 0).text());
    until("the run on the third window", || ward.site.calls() == 3);
    live.signal(Signal::KILL);
    let session = live.wait(&ward.site);
    assert_eq!(session.status, None, "it was killed");
    assert_eq!(runs(&ward.site).len(), 1);
    let document = session.document();
    assert_eq!(document["violations"]["count"], 2);
    // The period that nobody received is not in it.
    assert_eq!(document["windows"], 2);
    assert_eq!(document["ended"], false);
    assert_eq!(session.run()["entries"][0]["outcome"], "fail");
    ward.assert_held_back("undischarged", &["violation that is open"]);
}

#[trace("FR-280-AC-61")]
#[test]
fn tc_2566_011_a_session_that_ends_has_one_record() {
    let ward = Ward::new();
    ward.watch(Stream::new(1, 1, 0), &[]);
    let before = files(&ward.site.evidence());
    let session = ward.told(Stream::new(4, 3, 5), &[VIOLATED, VIOLATED, HOLDS], &[]);
    session.assert_found("violation", &["rule_violated"]);
    assert_eq!(session.document()["violations"]["count"], 2);
    assert_eq!(session.document()["ended"], true);
    let said: Vec<&str> = session.stderr.lines().collect();
    let expected = [
        "violation: window close 6, event 4",
        "violation: window close 9, event 7",
    ];
    assert_eq!(said, expected);
    let after = files(&ward.site.evidence());
    assert_eq!(after.len(), before.len() + 2);
    for file in before {
        assert!(after.contains(&file), "{}", file.display());
    }
}

/// The document of the first record is damaged before the session ends, so that the
/// session does not know it any more and leaves it.
#[trace("FR-280-AC-61")]
#[test]
fn tc_2566_016_a_record_that_stays_beside_the_session_is_named() {
    for as_json in [false, true] {
        let ward = Ward::new();
        let documents = ward.site.evidence().join("analysis-reports").join(WARD);
        let damages = format!(
            "for file in '{}'/*.json; do printf '\\377' > \"$file\"; done; {HOLDS}",
            documents.display()
        );
        let extra: &[(&str, &str)] = if as_json { &[("--json", "")] } else { &[] };
        let session = ward.told(Stream::new(1, 2, 0), &[VIOLATED, &damages], extra);
        session.assert_found("violation", &["rule_violated"]);
        let runs = runs(&ward.site);
        let [left, ended] = runs.as_slice() else {
            panic!("{runs:?}");
        };
        let timestamp = |run: &PathBuf| json(run)["timestamp"].as_str().unwrap().to_owned();
        let (left, ended) = (timestamp(left), timestamp(ended));
        let words = format!("has two records in the suite {WARD}: {left}, ");
        let said = if as_json {
            let shown: Value = serde_json::from_str(&session.stdout).unwrap();
            assert_eq!(shown["document"]["ended"], true);
            &session.stderr
        } else {
            &session.stdout
        };
        assert!(said.contains(&words), "{said}");
        assert!(said.contains(&format!(" and {ended}, which")), "{said}");
        ward.assert_held_back("undischarged", &[&left, &ended]);
    }
}

/// A record that cannot be read stands in the way when the session ends.
#[trace("FR-280-AC-17", "FR-280-AC-61")]
#[test]
fn tc_2566_017_a_refused_final_record_names_the_one_that_the_session_made_before() {
    for as_json in [false, true] {
        let ward = Ward::new();
        let other = ward.site.evidence().join("runs").join(WARD);
        let other = other.join("other.json");
        let blocks = format!("echo '{{' > '{}'; {HOLDS}", other.display());
        let extra: &[(&str, &str)] = if as_json { &[("--json", "")] } else { &[] };
        let session = ward.told(Stream::new(1, 2, 0), &[VIOLATED, &blocks], extra);
        assert_eq!(session.status, Some(1), "{}", session.stderr);
        let document: Value = serde_json::from_str(&session.stdout).unwrap();
        assert_eq!(document["ended"], true);
        let mut runs = runs(&ward.site);
        runs.retain(|run| *run != other);
        let [left] = runs.as_slice() else {
            panic!("{runs:?}");
        };
        let left = json(left)["timestamp"].as_str().unwrap().to_owned();
        let (_, command) = session.stderr.split_once("--timestamp ").unwrap();
        let ended = command.split_whitespace().next().unwrap();
        for words in [
            "nothing was recorded",
            &format!("The store has the record {left}, which this session made before its end."),
            &format!("When {ended} is recorded too, this one session has two records"),
            "One inspection attestation that lists the files of both closes both",
        ] {
            assert!(
                session.stderr.contains(words),
                "{words} is not in {}",
                session.stderr
            );
        }
    }
}

/// A record that cannot be read stands in the way during the first window.
#[trace("FR-280-AC-62")]
#[test]
fn tc_2566_012_a_violation_that_is_not_stored_is_said_and_stored_later() {
    let ward = Ward::new();
    let other = ward.site.evidence().join("runs").join(WARD);
    let other = other.join("other.json");
    let blocks = format!("echo '{{' > '{}'; {VIOLATED}", other.display());
    let clears = format!("rm '{}'; {HOLDS}", other.display());
    let session = ward.told(Stream::new(1, 2, 0), &[&blocks, &clears], &[]);
    session.assert_found("violation", &["rule_violated"]);
    let said: Vec<&str> = session.stderr.lines().collect();
    let [violation, stored] = said.as_slice() else {
        panic!("{said:?}");
    };
    let start = "violation: window close 3, event 1; not stored: ";
    assert!(violation.starts_with(start), "{violation}");
    assert!(violation.contains("cannot be read"), "{violation}");
    assert_eq!(*stored, "stored: window close 3");
    assert_eq!(runs(&ward.site).len(), 1);
}

/// The tolerance is for a busy host.
#[trace("FR-280-AC-62")]
#[test]
fn tc_2566_013_a_store_that_is_held_does_not_hold_the_line_back() {
    let ward = Ward::new();
    let go = ward.site.tool("go");
    let waits = format!(
        "while [ ! -f '{}' ]; do sleep 0.05; done; {VIOLATED}",
        go.display()
    );
    ward.site.tell(&[waits.as_str(), HOLDS]);
    let mut live = ward.site.live(&[("--from", &at(0)), ("--to", &at(10))]);
    live.send(&Stream::new(1, 1, 0).text());
    until("the run on the window", || ward.site.calls() == 1);
    let held = fs::File::open(ward.site.evidence()).unwrap();
    held.lock().unwrap();
    let begun = Instant::now();
    fs::write(go, "").unwrap();
    let said = live.first_words();
    let waited = begun.elapsed();
    assert!(waited < Duration::from_secs(12), "{waited:?}");
    let start = "violation: window close 3, event 1; not stored: ";
    assert!(said.starts_with(start), "{said}");
    assert!(said.contains("another command writes"), "{said}");
    drop(held);
    live.send(&Stream::new(4, 1, 5).text());
    let session = live.wait(&ward.site);
    session.assert_found("violation", &["rule_violated"]);
    assert_eq!(runs(&ward.site).len(), 1);
}

#[trace("FR-280-AC-13", "FR-280-AC-63")]
#[test]
fn tc_2566_014_a_store_that_takes_no_file_is_refused_and_a_refusal_makes_no_directory() {
    let ward = Ward::new();
    let site = &ward.site;
    let input = site.home.path().join("events.jsonl");
    fs::write(&input, Stream::new(1, 1, 0).text()).unwrap();
    let file = ("--input", input.to_str().unwrap());
    let absent = site.tool("absent");
    for (extra, reason) in [
        (("--discharges", "FR-001-AC-9"), "FR-001-AC-9"),
        (("--input", absent.to_str().unwrap()), "no readable file"),
        (("--replaces-rule", "sha256:12"), "64 lower-case"),
    ] {
        assert_refused(site, &[file, extra], reason);
        assert!(
            crate::suite_registry::holds_only_the_registry(site.repo.path()),
            "{reason}"
        );
    }

    let documents = site.evidence().join("analysis-reports");
    fs::create_dir_all(&documents).unwrap();
    fs::set_permissions(&documents, Permissions::from_mode(0o555)).unwrap();
    // The superuser can write there all the same.
    if fs::write(documents.join("tried"), "").is_err() {
        assert_refused(site, &[file], "analysis-reports/WARD");
    }
    fs::set_permissions(&documents, Permissions::from_mode(0o755)).unwrap();

    // What a trial leaves behind when it is killed is no session.
    let runs = site.evidence().join("runs").join(WARD);
    fs::create_dir_all(&runs).unwrap();
    fs::write(runs.join(".trial-1"), "trial").unwrap();
    ward.watch(Stream::new(1, 1, 0), &[])
        .assert_found("pass", &[]);
    // Neither is a suite whose first session has begun and stored nothing yet.
    for family in ["runs", "analysis-reports"] {
        fs::create_dir(site.evidence().join(family).join("LAB")).unwrap();
    }
    let audit = ward.assert_healthy();
    assert_eq!(audit["monitoringSessions"].as_array().unwrap().len(), 1);
    assert_eq!(audit["monitoringSeries"].as_array().unwrap().len(), 1);
    let (_, matrix) = ward.matrix();
    assert!(matrix.to_string().contains(r#""evidence_status":"bound""#));
}
