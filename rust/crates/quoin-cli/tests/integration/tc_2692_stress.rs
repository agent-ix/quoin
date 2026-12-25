// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Odd input, odd order and odd state for the evidence of one criterion
//! (FR-030, FR-032), against the real binary. Every expected state is the one
//! the requirements give; none may read healthy without a standing pass.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::process::Output;

use ix_trace_rs::trace;
use serde_json::{Value, json};

#[cfg(unix)]
use super::monitoring_support::Site;
use super::tc_2692_lifecycle::{ID, Project, RUNNER, healthy, unhealthy};

/// `quoin evidence record` of these results at this time.
fn record_at(project: &Project, time: &str, results: &str) -> Output {
    fs::write(project.path("results.json"), results).unwrap();
    project
        .0
        .quoin(&record_arguments(time, "results.json", "entries"))
}

fn record_arguments<'a>(time: &'a str, results: &'a str, adapter: &'a str) -> Vec<&'a str> {
    let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "SUITE-1"];
    arguments.extend(["--adapter", adapter, "--tool", RUNNER[1]]);
    arguments.extend(["--timestamp", time, "--results", results, "--json"]);
    arguments
}

/// The results of these tests of `tests/a.rs`.
fn results(tests: &[(&str, &str)]) -> String {
    let entries: Vec<Value> = tests
        .iter()
        .map(|(symbol, outcome)| {
            json!({ "symbol": symbol, "outcome": outcome, "path": "tests/a.rs" })
        })
        .collect();
    json!({ "entries": entries }).to_string()
}

fn second(at: u32) -> String {
    format!("2026-12-22T00:00:0{at}Z")
}

fn code(output: &Output) -> Option<i32> {
    output.status.code()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Every file under `spec/evidence` with its bytes.
fn store(project: &Project) -> Vec<(String, Vec<u8>)> {
    let mut folders = vec![project.path("spec/evidence")];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.ends_with("suites.md") {
                let name = path.display().to_string();
                files.push((name, fs::read(path).unwrap()));
            }
        }
    }
    files.sort();
    files
}

/// A run of a tagged test that did not pass carries the tag of a criterion, so
/// it is not a run that can bind nothing (FR-030-AC-33, AC-34).
#[trace("FR-030-AC-33", "FR-030-AC-34")]
#[test]
fn a_tagged_test_that_did_not_pass_is_not_called_unbindable() {
    for outcome in ["fail", "error", "skip"] {
        let project = Project::new();
        let output = record_at(&project, &second(1), &results(&[("unit_case", outcome)]));
        assert_eq!(code(&output), Some(0), "{outcome}: {output:?}");
        assert!(
            !stderr(&output).contains("carries a trace id"),
            "{outcome}: {output:?}"
        );
        let state = project.state();
        assert!(
            !state.healthy && state.exit == Some(1),
            "{outcome}: {state:?}"
        );

        // A test without any tag still is.
        let output = record_at(&project, &second(2), &results(&[("unrelated", outcome)]));
        assert_eq!(code(&output), Some(1), "{outcome}: {output:?}");
        assert!(stderr(&output).contains("carries a trace id"), "{output:?}");
    }
}

/// Input that holds nothing is refused or discharges nothing.
#[trace("FR-030-AC-30", "FR-030-AC-34", "FR-033-AC-19")]
#[test]
fn empty_input_never_discharges() {
    let project = Project::new();
    for (adapter, text) in [
        ("entries", ""),
        ("entries", "{}"),
        ("entries", "[]"),
        ("junit", ""),
        ("junit", "<testsuites>"),
    ] {
        fs::write(project.path("results.json"), text).unwrap();
        let output = project
            .0
            .quoin(&record_arguments(&second(1), "results.json", adapter));
        assert_ne!(code(&output), Some(0), "{adapter} {text:?}: {output:?}");
        assert_eq!(store(&project), [], "{adapter} {text:?}");
    }
    // A results file that is not there is the same refusal.
    let output = project
        .0
        .quoin(&record_arguments(&second(1), "absent.json", "entries"));
    assert_ne!(code(&output), Some(0), "{output:?}");
    assert_eq!(store(&project), []);

    let output = record_at(&project, &second(1), &results(&[]));
    assert_eq!(code(&output), Some(0), "{output:?}");
    project.inspect();
    assert_eq!(project.state(), unhealthy(&["undischarged"], &[], &[1]));
}

/// One failure of the criterion's test among 20,000 entries is found, and the
/// same run without it is healthy.
#[trace("FR-030-AC-53", "FR-032-AC-25")]
#[test]
fn a_huge_run_keeps_its_one_failure() {
    for (outcome, is_healthy) in [("fail", false), ("pass", true)] {
        let project = Project::new();
        let names: Vec<String> = (0..20_000).map(|i| format!("other_{i}")).collect();
        let mut tests: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "pass")).collect();
        tests.insert(10_000, ("unit_case", outcome));
        // A pass first, so the failure has a binding to stand against.
        project.record(1, &[("unit_case", "pass")]);
        let output = record_at(&project, &second(2), &results(&tests));
        assert_eq!(code(&output), Some(0), "{}", stderr(&output));
        project.inspect();
        let state = project.state();
        assert_eq!(state.healthy, is_healthy, "{state:?}");
        assert_eq!(state.exit, Some(i32::from(!is_healthy)), "{state:?}");
    }
}

/// A test that one run reports twice, once as failed, has failed, in either
/// order.
#[trace("FR-030-AC-53", "FR-032-AC-25")]
#[test]
fn a_test_reported_twice_with_one_failure_has_failed() {
    for tests in [
        [("unit_case", "pass"), ("unit_case", "fail")],
        [("unit_case", "fail"), ("unit_case", "pass")],
    ] {
        let project = Project::new();
        project.record(1, &tests);
        let state = project.state();
        assert!(!state.healthy && state.exit == Some(1), "{state:?}");
        assert_eq!(state.failures, ["unit_case"], "{state:?}");
    }
}

/// The newest run is the newest by its time, not by the order of recording.
#[trace("FR-030-AC-12", "FR-030-AC-53")]
#[test]
fn runs_recorded_out_of_order_are_read_by_their_time() {
    let project = Project::new();
    project.record(5, &[("unit_case", "pass")]);
    project.record(2, &[("unit_case", "fail")]);
    assert_eq!(project.state(), healthy(&[2, 5]));

    let project = Project::new();
    project.record(5, &[("unit_case", "fail")]);
    record_at(&project, &second(2), &results(&[("unit_case", "pass")]));
    project.inspect();
    let state = project.state();
    assert!(!state.healthy && state.exit == Some(1), "{state:?}");
}

/// Recording again: the same run is no change, other content at its time or
/// another spelling of the time is refused and leaves every byte.
#[trace("FR-030-AC-22", "FR-030-AC-31")]
#[test]
fn a_time_holds_one_run() {
    let project = Project::new();
    let failed = results(&[("unit_case", "fail")]);
    record_at(&project, &second(1), &failed);
    let before = store(&project);
    let again = record_at(&project, &second(1), &failed);
    assert_eq!(code(&again), Some(0), "{again:?}");
    assert_eq!(store(&project), before);

    let passed = results(&[("unit_case", "pass")]);
    for time in [
        second(1),
        "2026-12-22T00:00:01.000Z".to_owned(),
        "2026-12-22T01:00:01+01:00".to_owned(),
        "yesterday".to_owned(),
        String::new(),
    ] {
        let output = record_at(&project, &time, &passed);
        assert_ne!(code(&output), Some(0), "{time}: {output:?}");
        assert_eq!(store(&project), before, "{time}");
    }
}

/// Recorders that run at once, with `gc` between them, lose no run and no
/// binding.
#[trace("FR-030-AC-20", "FR-030-AC-8")]
#[test]
fn recorders_and_gc_that_run_at_once_lose_nothing() {
    const TESTS: u32 = 8;
    let project = Project::new();
    let source = (1..=TESTS)
        .map(|i| format!("#[trace(\"{ID}\")]\n#[test]\nfn case_{i}() {{}}\n"))
        .collect::<Vec<_>>()
        .concat();
    fs::write(project.path("tests/a.rs"), source).unwrap();
    std::thread::scope(|scope| {
        for i in 1..=TESTS {
            let project = &project;
            scope.spawn(move || {
                let file = format!("results-{i}.json");
                let name = format!("case_{i}");
                fs::write(project.path(&file), results(&[(&name, "pass")])).unwrap();
                let time = second(i);
                let output = project.0.quoin(&record_arguments(&time, &file, "entries"));
                assert_eq!(code(&output), Some(0), "{output:?}");
                project.gc(&[]);
            });
        }
    });
    let text = fs::read_to_string(project.path("spec/evidence/bindings.json")).unwrap();
    let bindings: Value = serde_json::from_str(&text).unwrap();
    let symbols = bindings["bindings"][0]["symbols"].as_array().unwrap();
    assert_eq!(symbols.len(), 8, "{text}");
}

/// A recording stopped between the run and the bindings, or that left a part of
/// a file beside the runs, is completed by recording it again.
#[trace("FR-030-AC-20", "FR-030-AC-13")]
#[test]
fn an_interrupted_recording_is_completed_by_repeating_it() {
    let project = Project::new();
    let passed = results(&[("unit_case", "pass")]);
    record_at(&project, &second(1), &passed);
    fs::remove_file(project.path("spec/evidence/bindings.json")).unwrap();
    // What a killed writer leaves beside the file it was writing.
    let left = project.path("spec/evidence/runs/SUITE-1/.tmp-1-0-run.json");
    fs::write(left, "{\"entries\":[").unwrap();
    let state = project.state();
    assert!(!state.healthy && state.exit == Some(1), "{state:?}");

    let output = record_at(&project, &second(1), &passed);
    assert_eq!(code(&output), Some(0), "{output:?}");
    project.inspect();
    assert_eq!(project.state(), healthy(&[1]));
}

/// A disk that takes no more, stood in for by a file size limit: the recording
/// fails, what was there is unchanged and the same recording works later.
#[cfg(unix)]
#[trace("FR-030-AC-13", "FR-030-AC-31")]
#[test]
fn a_recording_that_cannot_be_written_leaves_the_store_as_it_was() {
    let project = Project::new();
    project.record(1, &[("unit_case", "fail")]);
    let before = store(&project);
    let names: Vec<String> = (0..200).map(|i| format!("other_{i}")).collect();
    let mut tests: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "pass")).collect();
    tests.push(("unit_case", "pass"));
    let large = results(&tests);
    fs::write(project.path("results.json"), &large).unwrap();
    let time = second(2);
    let output = std::process::Command::new("sh")
        .args(["-c", "trap '' XFSZ; ulimit -f 1; exec \"$0\" \"$@\""])
        .arg(env!("CARGO_BIN_EXE_quoin"))
        .args(record_arguments(&time, "results.json", "entries"))
        .current_dir(project.0.repo.path())
        .env("IX_HOME", project.path("home"))
        .env(
            "GIT_CEILING_DIRECTORIES",
            project.0.repo.path().parent().unwrap(),
        )
        .output()
        .unwrap();
    assert_ne!(code(&output), Some(0), "{output:?}");
    assert_eq!(store(&project), before, "{output:?}");

    let output = record_at(&project, &time, &large);
    assert_eq!(code(&output), Some(0), "{output:?}");
    project.inspect();
    assert_eq!(project.state(), healthy(&[1, 2]));
}

/// A store that cannot be written or read is never healthy, and nothing of a
/// refused recording stays.
#[cfg(unix)]
#[trace("FR-030-AC-13", "FR-032-AC-3")]
#[test]
fn a_store_without_permission_is_refused_or_unhealthy() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &std::path::Path, mode: u32| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    let project = Project::new();
    project.record(1, &[("unit_case", "pass")]);
    let runs = project.path("spec/evidence/runs/SUITE-1");
    let run = project.run_file(1);
    mode(&run, 0o000);
    // The superuser reads and writes everything: there is nothing to show.
    if fs::read(&run).is_ok() {
        return;
    }
    let state = project.state();
    assert!(!state.healthy && state.exit != Some(0), "{state:?}");
    mode(&run, 0o644);

    let before = store(&project);
    mode(&runs, 0o555);
    let output = record_at(&project, &second(2), &results(&[("unit_case", "fail")]));
    mode(&runs, 0o755);
    assert_ne!(code(&output), Some(0), "{output:?}");
    assert_eq!(store(&project), before);

    for file in ["spec/evidence/bindings.json", "tests/a.rs"] {
        let file = project.path(file);
        mode(&file, 0o000);
        let state = project.state();
        mode(&file, 0o644);
        assert!(
            !state.healthy && state.exit != Some(0),
            "{}: {state:?}",
            file.display()
        );
    }
    assert_eq!(project.state(), healthy(&[1]));
}

/// A run with a time ahead of the clock would count as the newest for ever and
/// hide every later failure, so it is refused (FR-030-AC-78).
#[trace("FR-030-AC-78")]
#[test]
fn a_run_from_a_clock_that_is_ahead_is_refused() {
    let project = Project::new();
    let passed = results(&[("unit_case", "pass")]);
    let output = record_at(&project, "2999-01-01T00:00:00Z", &passed);
    assert_ne!(code(&output), Some(0), "{output:?}");
    assert!(stderr(&output).contains("ahead of"), "{output:?}");
    assert_eq!(store(&project), []);
}

/// Only the tool named `node` reads `classname="test"` as no name; a failure it
/// reports stands.
#[trace("FR-033-AC-43")]
#[test]
fn only_a_tool_named_node_binds_by_the_title() {
    const PASS: &str = r#"<testsuites><testcase name="unit_case" classname="test"/></testsuites>"#;
    const FAIL: &str = r#"<testsuites><testcase name="unit_case" classname="test"><failure message="no"/></testcase></testsuites>"#;
    let record = |project: &Project, tool: &str, at: u32, report: &str| {
        fs::write(project.path("results.xml"), report).unwrap();
        let time = second(at);
        let mut arguments = record_arguments(&time, "results.xml", "junit");
        arguments[9] = tool;
        let output = project.0.quoin(&arguments);
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    for (tool, bound) in [
        ("NODE 24.15.0", json!([ID])),
        ("nodejs 24.15.0", json!([])),
        ("node-tap 21.0.0", json!([])),
    ] {
        let project = Project::new();
        let recorded = record(&project, tool, 1, PASS);
        assert_eq!(recorded["bound"], bound, "{tool}: {recorded}");
    }
    let project = Project::new();
    record(&project, "node 24.15.0", 1, PASS);
    record(&project, "node 24.15.0", 2, FAIL);
    project.inspect();
    let state = project.state();
    assert!(!state.healthy && state.exit == Some(1), "{state:?}");
    assert_eq!(state.failures, ["unit_case"], "{state:?}");
}

/// Without `fsl` an otherwise valid monitoring session is refused, names what is
/// missing and records nothing.
#[cfg(unix)]
#[trace("FR-280-AC-13")]
#[test]
fn a_monitoring_session_without_fsl_records_nothing() {
    let site = Site::new();
    let (events, absent) = (site.tool("events.jsonl"), site.tool("fsl-absent"));
    fs::write(&events, "").unwrap();
    let absent = absent.to_str().unwrap();
    let output = site
        .monitor(&[("--input", events.to_str().unwrap()), ("--fsl", absent)])
        .output()
        .unwrap();
    assert_ne!(code(&output), Some(0), "{output:?}");
    assert!(stderr(&output).contains(absent), "{output:?}");
    assert!(
        crate::suite_registry::holds_only_the_registry(site.repo.path()),
        "{output:?}"
    );
}
