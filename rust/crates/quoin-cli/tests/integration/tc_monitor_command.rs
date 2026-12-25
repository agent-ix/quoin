// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor` against the real binary, with the verdicts that
//! `fsl monitor` gave on the example streams, or that a test states (FR-280).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeSet;
use std::fs;
use std::process::Output;
use std::time::{Duration, Instant};

use agent_ix_monitoring_contracts::{EXAMPLES, Example, REQUEST, RULE};
use ix_trace_rs::trace;
use quoin_evidence::monitoring::Moment;
use rustix::process::Signal;
use serde_json::{Value, json};

use crate::monitoring_support::{
    CRITERION, HOLDS, Session, Site, WARD, example, files, json, split, steps, until,
};

const FROM: &str = "2026-03-02T08:00:00+01:00";
const FIRST_CLOSE: &str = "2026-03-02T08:05:00+01:00";
const SECOND_CLOSE: &str = "2026-03-02T08:10:00+01:00";
const THIRD_CLOSE: &str = "2026-03-02T08:15:00+01:00";
const VIOLATED: &str = "say violation 10 0";

fn violations(session: &Session) -> Vec<&str> {
    session
        .stderr
        .lines()
        .filter(|line| line.starts_with("violation:"))
        .collect()
}

/// A time of a document, to compare with another spelling of it.
fn moment(value: &Value) -> Moment {
    Moment::parse(value.as_str().expect("a time")).expect("a real time")
}

/// The examples that pass and whose stream has nothing of what the rule watches.
const NOTHING_WATCHED: [&str; 2] = ["prompt-without-health", "screen-without-health"];

/// Hold a session and the store against what an example has to report.
pub(crate) fn assert_recorded(site: &Site, example: &Example, session: &Session) {
    let name = example.name;
    let expected = example.expected;
    let (outcome, reasons) = session.found();
    assert_eq!(outcome, expected.outcome, "{name}");
    let reasons: BTreeSet<&str> = reasons.iter().map(String::as_str).collect();
    let stated: BTreeSet<&str> = expected.reasons.iter().copied().collect();
    assert_eq!(reasons, stated, "{name}");

    let document = session.document();
    assert_eq!(document["windows"], expected.windows, "{name}");
    for (member, counts) in [("events", expected.events), ("subjects", expected.subjects)] {
        let counts = json!({ "expected": counts.expected, "seen": counts.seen });
        assert_eq!(document[member], counts, "{name} {member}");
    }
    let gaps: Vec<Value> = expected
        .gaps
        .iter()
        .map(|(first, last)| json!({ "first": first, "last": last }))
        .collect();
    assert_eq!(document["gaps"]["ranges"], json!(gaps), "{name}");
    let positions: Vec<Value> = expected
        .violations
        .iter()
        .map(|(window, event)| json!({ "window_sequence": window, "event_sequence": event }))
        .collect();
    assert_eq!(
        document["violations"]["positions"],
        json!(positions),
        "{name}"
    );
    // Without a window close and a period asked for, the clock says when.
    if example.asked.is_some() || !stated.contains("no_window") {
        for (found, stated) in [
            (&document["period"]["start"], expected.period.0),
            (&document["period"]["end"], expected.period.1),
            (&document["covered_until"], expected.covered_until),
        ] {
            assert_eq!(moment(found), Moment::parse(stated).unwrap(), "{name}");
        }
    }

    let said: Vec<String> = expected
        .violations
        .iter()
        .map(|(window, event)| format!("violation: window close {window}, event {event}"))
        .collect();
    assert_eq!(violations(session), said, "{name}");
    // A pass with nothing to check supports no criterion (FR-280-AC-49).
    let supports = expected.outcome == "pass" && !NOTHING_WATCHED.contains(&name);
    assert_eq!(session.status, Some(i32::from(!supports)), "{name}");
    assert_eq!(
        site.evidence().join("bindings.json").exists(),
        supports,
        "{name}"
    );
    let entry = &session.run()["entries"][0];
    let recorded = match expected.outcome {
        "pass" if supports => "pass",
        "violation" => "fail",
        _ => "skip",
    };
    assert_eq!(entry["outcome"], recorded, "{name}");
    assert_eq!(entry["traceIds"], json!([CRITERION]), "{name}");
    assert_eq!(session.run()["tool"], "fsl monitor 0.3.1", "{name}");
}

#[trace("FR-280-AC-2", "FR-280-AC-4", "FR-280-AC-5", "FR-280-AC-9")]
#[test]
fn tc_1555_120_every_example_stream_is_recorded_as_it_has_to_be() {
    for example in EXAMPLES {
        let site = Site::new();
        site.tell(&steps(example));
        let mut extra = vec![("--source", example.source)];
        if let Some((from, to)) = example.asked {
            extra.extend([("--from", from), ("--to", to)]);
        }
        let session = site.session(example.stream, &extra);
        assert_recorded(&site, example, &session);
        assert_eq!(site.calls(), example.verdicts.len(), "{}", example.name);
    }
}

#[trace("FR-280-AC-1", "FR-280-AC-11")]
#[test]
fn tc_1555_121_the_same_events_give_the_same_document_live_and_from_a_file() {
    for name in ["complete-asked-exactly", "violation-after-period-asked"] {
        let example = example(name);
        let (from, to) = example.asked.unwrap();
        let period = [("--from", from), ("--to", to)];
        let file = Site::new();
        file.tell(&steps(example));
        let from_file = file.session(example.stream, &period);

        let site = Site::new();
        site.tell(&steps(example));
        let mut live = site.live(&period);
        let (first, rest) = split(example.stream, 3);
        live.send(&first);
        until("the run on the first window", || site.calls() == 1);
        if example.verdicts.len() > 1 {
            live.send(&rest);
        }
        // The stream stays open: the window close ends the session.
        let from_stdin = live.wait(&site);
        from_stdin.assert_found("pass", &[]);
        let bytes = |session: &Session| fs::read(&session.files.as_ref().unwrap().1).unwrap();
        assert_eq!(bytes(&from_stdin), bytes(&from_file), "{name}");

        let goes_on = from_file.stdout.contains("the file goes on");
        assert_eq!(goes_on, name == "violation-after-period-asked");
        assert!(!from_stdin.stdout.contains("goes on"));
    }
}

/// The stream, the steps of the monitor, the period asked for and the reason.
type Undecided<'a> = (&'a str, &'a [&'a str], &'a [(&'a str, &'a str)], &'a str);

#[trace("FR-280-AC-74")]
#[test]
fn tc_2552_002_every_monitor_report_says_what_healthy_does_not_establish() {
    const LIMITS: &str = "Healthy describes evidence present in this project's current store. \
Removed suites and their violations may be absent. Verify the expected suite list, source \
project, revision and collection history independently. Review deletions and check coverage \
end times before relying on this result.";
    let complete = example("complete");
    for json_asked in [false, true] {
        let site = Site::new();
        site.tell(&steps(complete));
        let extra: &[(&str, &str)] = if json_asked { &[("--json", "")] } else { &[] };
        let session = site.session(complete.stream, extra);
        if json_asked {
            let shown: Value = serde_json::from_str(&session.stdout).unwrap();
            assert_eq!(shown["healthy_limits"], LIMITS);
        } else {
            assert!(
                session.stdout.ends_with(&format!("\n\n{LIMITS}\n")),
                "{}",
                session.stdout
            );
        }
    }
}

#[trace("FR-280-AC-4", "FR-280-AC-14")]
#[test]
fn tc_1555_122_nothing_undecided_or_unheard_binds_the_criterion() {
    let complete = example("complete").stream;
    let period: &[(&str, &str)] = &[("--from", FROM), ("--to", SECOND_CLOSE)];
    let undecided = "say pending 0";
    let killed = "kill -9 $$";
    let cases: [Undecided; 8] = [
        ("", &[], &[], "no_window"),
        ("", &[], period, "no_window"),
        (complete, &[HOLDS, undecided], &[], "verdict_undecided"),
        (
            complete,
            &[HOLDS, "say incomplete 22"],
            &[],
            "verdict_undecided",
        ),
        (complete, &[HOLDS, killed], &[], "monitor_failed"),
        (complete, &["say success 10", HOLDS], &[], "monitor_failed"),
        (
            complete,
            &["records=9; say success 0", HOLDS],
            &[],
            "monitor_failed",
        ),
        (complete, &["exit 0", HOLDS], &[], "monitor_failed"),
    ];
    for (stream, steps, extra, reason) in cases {
        let site = Site::new();
        site.tell(steps);
        let session = site.session(stream, extra);
        session.assert_found("incomplete", &[reason]);
        assert_eq!(site.calls(), steps.len(), "{steps:?}");
        assert!(!site.evidence().join("bindings.json").exists());
    }
}

#[trace("FR-280-AC-5")]
#[test]
fn tc_1555_123_a_violation_is_said_at_once_and_decides_the_session() {
    let site = Site::new();
    site.tell(&[VIOLATED, HOLDS, HOLDS]);
    let (first, rest) = split(example("empty-window").stream, 3);
    let mut live = site.live(&[("--from", FROM), ("--to", THIRD_CLOSE)]);
    live.send(&first);
    // The second window has not been sent.
    assert_eq!(live.first_words(), "violation: window close 43, event 41\n");
    live.send(&rest);
    let session = live.close(&site);
    session.assert_found("violation", &["rule_violated"]);
    assert_eq!(session.document()["windows"], 3);
    assert_eq!(site.calls(), 3);
    let run = session.run();
    let symbol = format!(
        "fsl-monitor-session:ward-records:AccessIsAudited@{}",
        run["timestamp"].as_str().unwrap()
    );
    assert_eq!(run["entries"][0]["symbol"], symbol);
    assert_eq!(run["entries"][0]["outcome"], "fail");
}

#[trace("FR-280-AC-6")]
#[test]
fn tc_1555_124_a_confirmed_silence_is_shown_as_nothing_observed() {
    let example = example("confirmed-empty");
    let site = Site::new();
    site.tell(&steps(example));
    let session = site.session(example.stream, &[]);
    session.assert_found("nothing_observed", &["no_subject_event"]);
    let outcome = "outcome: nothing observed that the rule is about\n";
    assert!(session.stdout.contains(outcome), "{}", session.stdout);
    assert!(!session.stdout.contains("held in every window"));
    assert!(session.stdout.contains("covered until "));
}

#[trace("FR-280-AC-7")]
#[test]
fn tc_1555_125_a_changed_rule_or_request_ends_the_session_incomplete() {
    let complete = example("complete").stream;
    for file in ["access_logging.fsl", "request.json"] {
        let site = Site::new();
        // During the first run, which then finds a violation.
        let change = format!("echo >> '{}'; {VIOLATED}", site.tool(file).display());
        site.tell(&[change.as_str(), HOLDS]);
        let session = site.session(complete, &[]);
        session.assert_found("incomplete", &["rule_changed"]);
        assert_eq!(violations(&session), Vec::<&str>::new(), "{file}");
        assert_eq!(site.calls(), 1, "{file}");
        // The rest of a file still counts.
        assert_eq!(session.document()["windows"], 2, "{file}");

        // A live session ends there.
        let site = Site::new();
        let change = format!("echo >> '{}'; {HOLDS}", site.tool(file).display());
        site.tell(&[change]);
        let mut live = site.live(&[("--from", FROM), ("--to", SECOND_CLOSE)]);
        live.send(&split(complete, 3).0);
        let (outcome, reasons) = live.wait(&site).found();
        assert_eq!(outcome, "incomplete", "{file}");
        assert!(reasons.contains(&"rule_changed".to_owned()), "{reasons:?}");
    }
}

/// The words on stderr say that the last run and the comparison after it are
/// over.
#[trace("FR-280-AC-7")]
#[test]
fn tc_1555_126_a_change_after_the_last_run_is_found_too() {
    for file in ["access_logging.fsl", "request.json"] {
        let site = Site::new();
        site.tell(&[VIOLATED]);
        let mut live = site.live(&[("--from", FROM), ("--to", SECOND_CLOSE)]);
        live.send(&split(example("complete").stream, 3).0);
        live.first_words();
        let mut changed = fs::read(site.tool(file)).unwrap();
        changed.push(b'\n');
        fs::write(site.tool(file), changed).unwrap();
        let session = live.close(&site);
        let (outcome, reasons) = session.found();
        assert_eq!(outcome, "violation", "{file}");
        assert!(reasons.contains(&"rule_changed".to_owned()), "{reasons:?}");
    }
}

#[trace("FR-280-AC-8", "FR-280-AC-10")]
#[test]
fn tc_1555_127_no_content_of_an_event_is_kept_or_said() {
    // Each text of an observation that a person or a record could be found by.
    let marks = ["NURSE-MILLER", "PATIENT-4711", "ACTION-OPEN"];
    let marked = |stream: &str| {
        let mut stream = stream.to_owned();
        for (text, mark) in [("u1", marks[0]), ("r1", marks[1]), ("read", marks[2])] {
            stream = stream.replace(&format!("\"{text}\""), &format!("\"{mark}\""));
        }
        stream
    };
    let complete = marked(example("complete").stream);
    let damaged = complete.replacen("\"kind\":{", "\"NURSE-MILLER\":1,\"kind\":{", 1);
    let long = complete.replacen(marks[1], &format!("{}{}", marks[1], "x".repeat(65536)), 1);
    let blurts = "printf '%s' \"$input\"; printf '%s' \"$input\" >&2; exit 0";
    let refused = |site: &Site| {
        let runs = site.evidence().join("runs").join(WARD);
        format!(
            "mkdir -p '{0}'; echo '{{' > '{0}/other.json'; {HOLDS}",
            runs.display()
        )
    };
    let sites = [
        (damaged, vec![HOLDS.to_owned(); 2], "event_refused"),
        (long, vec![HOLDS.to_owned(); 2], "event_refused"),
        (
            complete.clone(),
            vec![blurts.to_owned(); 2],
            "monitor_failed",
        ),
        (
            complete.clone(),
            vec![VIOLATED.to_owned(); 2],
            "rule_violated",
        ),
        (complete.clone(), Vec::new(), "nothing was recorded"),
    ];
    for (stream, mut steps, expected) in sites {
        assert!(stream.contains(marks[0]) && stream.contains(marks[1]));
        let site = Site::new();
        if steps.is_empty() {
            steps = vec![refused(&site), HOLDS.to_owned()];
        }
        site.tell(&steps);
        let before = files(site.repo.path());
        let session = site.session(&stream, &[]);
        let said = format!("{}{}", session.stdout, session.stderr);
        assert!(said.contains(expected), "{expected} is not in {said}");
        if stream.len() > 65536 {
            assert!(
                said.contains("more than 64 KiB (first at line 1,"),
                "{said}"
            );
        }
        let written: Vec<_> = files(site.repo.path())
            .into_iter()
            .filter(|file| !before.contains(file))
            .collect();
        assert_ne!(written, Vec::<std::path::PathBuf>::new());
        for file in &written {
            assert!(file.starts_with(site.evidence()), "{}", file.display());
        }
        assert_eq!(
            files(&site.home.path().join("tmp")),
            Vec::<std::path::PathBuf>::new()
        );
        for file in written {
            let text = String::from_utf8(fs::read(&file).unwrap()).unwrap();
            for mark in marks {
                assert!(!text.contains(mark), "{mark} is in {}", file.display());
                assert!(!said.contains(mark), "{mark} is in {said}");
            }
        }
    }
}

#[trace("FR-280-AC-10")]
#[test]
fn tc_1555_128_an_endless_output_of_the_monitor_is_cut_off() {
    let site = Site::new();
    site.tell(&["exec cat /dev/zero", HOLDS]);
    let session = site.session(example("complete").stream, &[]);
    session.assert_found("incomplete", &["verdict_undecided"]);
    let limit = "limit reached: a monitor run printed more than 4 MiB (first at window close 43, 1 in all); use shorter windows";
    assert!(session.stdout.contains(limit), "{}", session.stdout);
}

#[trace("FR-280-AC-11")]
#[test]
fn tc_1555_129_a_silent_open_stream_ends_after_the_grace() {
    let site = Site::new();
    site.tell(&[HOLDS]);
    let begun = Instant::now();
    // `--to` had passed long before the session began.
    let period = [("--from", FROM), ("--to", SECOND_CLOSE), ("--grace", "1")];
    let mut live = site.live(&period);
    live.send(&split(example("complete").stream, 3).0);
    let session = live.wait(&site);
    session.assert_found("incomplete", &["stream_cut"]);
    assert!(begun.elapsed() >= Duration::from_secs(1));
    assert_eq!(session.document()["windows"], 1);
}

#[trace("FR-280-AC-12")]
#[test]
fn tc_1555_130_an_interrupt_records_the_windows_received() {
    let period = [("--from", FROM), ("--to", SECOND_CLOSE)];
    let complete = example("complete").stream;
    for (signal, lines) in [
        // Between two windows, and after the first event of the second.
        (Signal::INT, 3),
        (Signal::TERM, 4),
        (Signal::HUP, 3),
    ] {
        let site = Site::new();
        site.tell(&[HOLDS]);
        let mut live = site.live(&period);
        live.send(&split(complete, lines).0);
        until("the run on the first window", || site.calls() == 1);
        std::thread::sleep(Duration::from_millis(300));
        live.signal(signal);
        let session = live.wait(&site);
        session.assert_found("incomplete", &["stream_cut"]);
        assert_eq!(session.document()["windows"], 1);
        // Nothing vouches for the event after the last close, so it is no
        // event that was stated and received.
        assert_eq!(session.document()["events"]["seen"], 2);
    }
}

#[trace("FR-280-AC-12")]
#[test]
fn tc_1555_131_the_first_signal_waits_for_the_windows_received_and_the_second_does_not() {
    let period = [("--from", FROM), ("--to", THIRD_CLOSE)];
    let two = example("complete").stream;
    let site = Site::new();
    let go = site.tool("go");
    let slow = format!(
        "while [ ! -f '{}' ]; do sleep 0.05; done; {HOLDS}",
        go.display()
    );
    site.tell(&[slow.as_str(), HOLDS]);
    let mut live = site.live(&period);
    live.send(two);
    until("the slow run", || site.calls() == 1);
    std::thread::sleep(Duration::from_millis(300));
    live.signal(Signal::INT);
    std::thread::sleep(Duration::from_millis(300));
    fs::write(&go, "").unwrap();
    let session = live.wait(&site);
    session.assert_found("incomplete", &["stream_cut"]);
    assert_eq!(session.document()["windows"], 2);
    assert_eq!(site.calls(), 2, "the window that waited is judged");

    let site = Site::new();
    site.tell(&["sleep 300", HOLDS]);
    let begun = Instant::now();
    let mut live = site.live(&period);
    live.send(two);
    until("the endless run", || site.calls() == 1);
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(300));
        live.signal(Signal::INT);
    }
    let session = live.wait(&site);
    let (outcome, reasons) = session.found();
    assert_eq!(outcome, "incomplete");
    assert!(
        reasons.contains(&"monitor_failed".to_owned()),
        "{reasons:?}"
    );
    let words = "window close 43: a second signal stopped the monitoring";
    assert!(session.stdout.contains(words), "{}", session.stdout);
    assert_eq!(site.calls(), 1, "no further run starts");
    assert!(begun.elapsed() < Duration::from_secs(30));
}

/// A refusal says why, runs the monitor on nothing and leaves the store alone. Gives
/// everything that it said.
#[track_caller]
pub(crate) fn assert_refused(site: &Site, extra: &[(&str, &str)], reason: &str) -> String {
    let store = || -> Vec<_> {
        files(&site.evidence())
            .into_iter()
            .map(|file| (fs::read(&file).unwrap(), file))
            .collect()
    };
    let before = store();
    let output = site.monitor(extra).output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{extra:?}");
    assert!(error.contains(reason), "{reason} is not in {error}");
    assert_eq!(site.calls(), 0, "{extra:?}");
    assert_eq!(store(), before, "{extra:?}");
    error.into_owned()
}

#[allow(clippy::too_many_lines, reason = "a table of refusals")]
#[trace("FR-280-AC-13")]
#[test]
fn tc_1555_132_what_cannot_be_recorded_is_refused_before_the_first_event() {
    let site = Site::new();
    let input = site.home.path().join("events.jsonl");
    fs::write(&input, example("complete").stream).unwrap();
    let file = ("--input", input.to_str().unwrap());
    let tool = |name: &str| site.tool(name).to_str().unwrap().to_owned();
    let variant = |name: &str, change: &dyn Fn(&mut Value)| {
        let mut request: Value = serde_json::from_str(REQUEST).unwrap();
        change(&mut request);
        fs::write(site.tool(name), request.to_string()).unwrap();
        tool(name)
    };
    let other_format = variant("format.json", &|request| {
        request["format"] = json!("native-monitor/2");
    });
    let model = variant("model.json", &|request| {
        request["request"]["models"] = json!([{ "file": "model.fsl" }]);
    });
    let library = variant("library.json", &|request| {
        request["request"]["libraries"] = json!([{ "file": "library.fsl" }]);
    });
    let unlisted = variant("unlisted.json", &|request| {
        request["request"]["program"]["also"] = json!("other.fsl");
    });
    let two_clauses = variant("clauses.json", &|request| {
        request["request"]["clauses"] = json!([{ "name": "A" }, { "name": "B" }]);
    });
    let authority = variant("authority.json", &|request| {
        request["request"]["program"]["source"]["authority"] = json!("Agent IX");
    });
    let no_rule = variant("rule.json", &|request| {
        request["request"]["program"]["source"]["file"] = json!("absent.fsl");
    });
    fs::write(site.tool("text.json"), "no JSON").unwrap();
    let (text, absent) = (tool("text.json"), tool("absent"));
    let directory = site.tools.path().to_str().unwrap();

    let period = [("--from", FROM), ("--to", SECOND_CLOSE)];
    let cases: Vec<(Vec<(&str, &str)>, &str)> = vec![
        (vec![file, ("--discharges", "FR-001-AC-9")], "FR-001-AC-9"),
        (
            vec![file, ("--discharges", "FR-001-AC-1,FR-001-AC-2")],
            "exactly one criterion",
        ),
        (vec![file, ("--discharges", ",")], "exactly one criterion"),
        (vec![file, period[1]], "together or not at all"),
        (vec![file, period[0]], "together or not at all"),
        (vec![], "need --from and --to"),
        (vec![("--input", "-")], "need --from and --to"),
        (
            vec![file, ("--from", SECOND_CLOSE), ("--to", FROM)],
            "--to is before --from",
        ),
        (
            vec![file, ("--from", "2026-03-02T08:00:00"), period[1]],
            "no RFC 3339 time",
        ),
        (vec![file, ("--join", "")], "--join is for a stream"),
        (vec![file, ("--grace", "5")], "--grace is for a stream"),
        (
            vec![period[0], period[1], ("--grace", "soon")],
            "no whole number",
        ),
        (vec![file, ("--source", "Ward Records")], "--source"),
        (vec![("--input", absent.as_str())], "no readable file"),
        (vec![("--input", directory)], "no readable file"),
        (vec![file, ("--request", absent.as_str())], "--request"),
        (vec![file, ("--request", text.as_str())], "--request"),
        (
            vec![file, ("--request", other_format.as_str())],
            "native-monitor/1",
        ),
        (vec![file, ("--request", model.as_str())], "a model file"),
        (
            vec![file, ("--request", library.as_str())],
            "a further source file",
        ),
        (
            vec![file, ("--request", unlisted.as_str())],
            "unknown field",
        ),
        (
            vec![file, ("--request", two_clauses.as_str())],
            "one request for each clause",
        ),
        (
            vec![file, ("--request", authority.as_str())],
            "cannot be recorded",
        ),
        (vec![file, ("--request", no_rule.as_str())], "rule file"),
        (vec![file, ("--fsl", absent.as_str())], "--fsl"),
    ];
    for (extra, reason) in cases {
        assert_refused(&site, &extra, reason);
    }
    for version in ["0.4.0-rc.1", "0.3", "0.3.1+build", "fsl 0.3.1", ""] {
        fs::write(site.tool("version"), format!("{version}\n")).unwrap();
        assert_refused(&site, &[file], "no version of three numbers");
    }
    fs::write(site.tool("version"), "0.3.1\n").unwrap();

    // The control: the same arguments without a fault are taken.
    site.tell(&[HOLDS, HOLDS]);
    site.session(example("complete").stream, &[])
        .assert_found("pass", &[]);

    // And now what the suite holds.
    site.tell(&[HOLDS, HOLDS]);
    assert_refused(
        &site,
        &[file, ("--source", "lab-records")],
        "another source",
    );
    let foreign = variant("identity.json", &|request| {
        request["request"]["program"]["source"]["identity"] = json!("orders");
    });
    assert_refused(
        &site,
        &[file, ("--request", foreign.as_str())],
        "another rule",
    );
    let runs = site.evidence().join("runs");
    let unreadable = runs.join(WARD).join("2020-01-01T00~3A00~3A00Z.json");
    fs::write(&unreadable, "{").unwrap();
    assert_refused(&site, &[file], "cannot be read");
    fs::remove_file(unreadable).unwrap();
    fs::create_dir_all(runs.join("TESTS")).unwrap();
    let ordinary = json!({
        "schemaVersion": 1, "suite": "TESTS", "tool": "cargo test",
        "timestamp": "2026-01-01T00:00:00Z", "entries": [],
    });
    fs::write(
        runs.join("TESTS/2026-01-01T00~3A00~3A00Z.json"),
        ordinary.to_string(),
    )
    .unwrap();
    assert_refused(
        &site,
        &[file, ("--suite", "TESTS")],
        "no monitoring session",
    );
    // A damaged document does not stop the monitoring.
    let (_, document) = site.session(example("complete").stream, &[]).files.unwrap();
    fs::write(document, "{").unwrap();
    site.tell(&[HOLDS, HOLDS]);
    site.session(example("complete").stream, &[])
        .assert_found("pass", &[]);
}

#[trace("FR-280-AC-15")]
#[test]
fn tc_1555_133_a_session_that_joins_counts_from_the_next_close() {
    let complete = example("complete").stream;
    let site = Site::new();
    site.tell(&[HOLDS]);
    let period = [
        ("--from", FIRST_CLOSE),
        ("--to", SECOND_CLOSE),
        ("--join", ""),
    ];
    let mut live = site.live(&period);
    // It joins in the middle of the first window.
    live.send(&split(complete, 1).1);
    let session = live.wait(&site);
    session.assert_found("pass", &[]);
    let document = session.document();
    assert_eq!(document["windows"], 1);
    assert_eq!(document["events"], json!({ "expected": 2, "seen": 2 }));

    let site = Site::new();
    site.tell(&[HOLDS, HOLDS]);
    let mut live = site.live(&period[..2]);
    live.send(&split(complete, 1).1);
    let (outcome, reasons) = live.wait(&site).found();
    assert_eq!(outcome, "incomplete", "{reasons:?}");
}

/// Record a document as the command says that printed it.
fn record_by_hand(site: &Site, document: &[u8], tool: &str, timestamp: &str) -> Output {
    let results = site.home.path().join("document");
    fs::write(&results, document).unwrap();
    let mut command = vec!["evidence", "record", "--module", "."];
    command.extend(["--adapter", "fsl-monitor-session", "--suite", WARD]);
    command.extend(["--discharges", CRITERION, "--timestamp", timestamp]);
    command.extend(["--tool", tool, "--results", results.to_str().unwrap()]);
    site.quoin(&command)
}

#[trace("FR-280-AC-17", "FR-280-AC-43", "FR-280-AC-71")]
#[test]
fn tc_1555_134_a_document_that_the_store_refused_is_printed_and_recorded_later() {
    let complete = example("complete").stream;
    let site = Site::new();
    let runs = site.evidence().join("runs").join(WARD);
    let other = runs.join("other.json");
    let refusing = format!(
        "mkdir -p '{}'; echo '{{' > '{}'; {HOLDS}",
        runs.display(),
        other.display()
    );
    site.tell(&[refusing.as_str(), HOLDS]);
    let output = {
        let input = site.home.path().join("events.jsonl");
        fs::write(&input, complete).unwrap();
        let input = input.to_str().unwrap();
        site.monitor(&[("--input", input)]).output().unwrap()
    };
    assert_eq!(output.status.code(), Some(1));
    let mut stored = files(&site.evidence());
    stored.retain(|file| !file.ends_with("suites.md"));
    assert_eq!(stored, std::slice::from_ref(&other), "nothing is stored");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let repair = "quoin evidence record --adapter fsl-monitor-session --suite WARD --discharges FR-001-AC-1 --timestamp ";
    let (_, command) = stderr
        .split_once(repair)
        .unwrap_or_else(|| panic!("no repair command in {stderr}"));
    let timestamp = command.split_whitespace().next().unwrap();
    let document: Value = serde_json::from_slice(&output.stdout).expect("the document alone");
    assert_eq!(document["outcome"], "pass");
    fs::remove_file(other).unwrap();

    let record = |document: &[u8], tool: &str| record_by_hand(&site, document, tool, timestamp);
    // What the command would not have written is refused.
    for (pointer, value, named) in [
        (
            "/covered_until",
            json!("2026-03-02T07:00:00Z"),
            "/covered_until: ",
        ),
        ("/lines/count", json!(1), "/lines/count: "),
    ] {
        let mut broken = document.clone();
        *broken.pointer_mut(pointer).unwrap() = value;
        let refused = record(broken.to_string().as_bytes(), "fsl monitor 0.3.1");
        let error = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success(), "{pointer}");
        assert!(error.contains(named), "{named} is not in {error}");
    }
    let refused = record(&output.stdout, "fsl monitor 0.3.2");
    assert!(!refused.status.success());
    let mut stored = files(&site.evidence());
    stored.retain(|file| !file.ends_with("suites.md"));
    assert_eq!(stored, Vec::<std::path::PathBuf>::new());

    let recorded = record(&output.stdout, "fsl monitor 0.3.1");
    let error = String::from_utf8_lossy(&recorded.stderr);
    assert!(recorded.status.success(), "{error}");
    let stored = site.finished(&recorded);
    assert_eq!(stored.document(), document);

    // The same pair as that of a session that was stored at once.
    site.tell(&[HOLDS, HOLDS]);
    let direct = site.session(complete, &[]);
    let (run, stored_document) = direct.files.clone().unwrap();
    let bytes = fs::read(&stored_document).unwrap();
    let expected = json(&run);
    let timestamp = expected["timestamp"].as_str().unwrap();
    fs::remove_file(&run).unwrap();
    fs::remove_file(&stored_document).unwrap();
    record_by_hand(&site, &bytes, "fsl monitor 0.3.1", timestamp);
    assert_eq!(json(&run), expected);
    assert_eq!(fs::read(&stored_document).unwrap(), bytes);
}

#[trace("FR-280-AC-4", "FR-280-AC-7")]
#[test]
fn tc_1555_135_the_json_output_names_both_files_and_holds_the_document() {
    let site = Site::new();
    site.tell(&[HOLDS, HOLDS]);
    let session = site.session(example("complete").stream, &[("--json", "")]);
    let shown: Value = serde_json::from_str(&session.stdout).unwrap();
    assert_eq!(shown["document"], session.document());
    let (run, document) = session.files.clone().unwrap();
    for (member, file) in [("run_path", run), ("document_path", document)] {
        let path = site.repo.path().join(shown[member].as_str().unwrap());
        assert_eq!(path.canonicalize().unwrap(), file.canonicalize().unwrap());
    }
    // The digests are those of the two files that were given.
    let rule = &shown["document"]["rule"];
    for (member, text) in [("digest", RULE), ("request_digest", REQUEST)] {
        let digest = quoin_store::attachment::sha256_hex(text.as_bytes());
        assert_eq!(rule[member], format!("sha256:{digest}"));
    }
}
