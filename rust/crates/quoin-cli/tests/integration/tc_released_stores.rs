// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Stores that released versions of Quoin wrote, read by this one.
//!
//! `fixtures/released-stores` holds what the released packages of 0.40.1, 0.46.0
//! and 0.53.0 wrote; `cargo run -p quoin-cli --example
//! regenerate_released_stores` writes it anew. The expected states here come
//! from the requirements, not from what a run of this version printed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

#[path = "../released_store_support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;
use support::{MONITOR_RELEASE, RECORDED_SOURCE, RELEASES, SOURCE_TODAY, SPEC, TESTS, results};

const NEXTEST: [&str; 2] = ["entries", "cargo-nextest 0.9.100"];

type Files = BTreeMap<String, Vec<u8>>;

fn files(root: &Path) -> Files {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                found.insert(name.to_owned(), fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// A repository with the source of today and the store `name`.
fn repository(name: &str) -> Fixture {
    let fixture = Fixture::new();
    let root = fixture.repo.path();
    fs::write(root.join("spec/FR-001.md"), SPEC).unwrap();
    fs::write(root.join("tests/t.rs"), SOURCE_TODAY).unwrap();
    let released = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/released-stores")
        .join(name);
    let stored = files(&released);
    assert!(stored.contains_key("bindings.json"), "{name}");
    for (file, bytes) in &stored {
        let path = store(&fixture).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    // A store of an older release has no `suites.md`. A user who upgrades
    // declares the suites in it, or nothing discharges (FR-030-AC-80).
    let mut suites = vec![
        "UNIT", "UNIT-2", "DIFF", "SCAN", "SUITE-1", "SUITE-2", "OLD",
    ];
    suites.extend(["MON", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX"]);
    crate::suite_registry::declare_suites(root, &suites);
    fixture
}

fn store(fixture: &Fixture) -> PathBuf {
    fixture.repo.path().join("spec/evidence")
}

fn rows(report: &Value, list: &str, members: &[&str]) -> Vec<String> {
    let mut found: Vec<String> = report[list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let values: Vec<_> = members
                .iter()
                .map(|member| row[*member].as_str().unwrap_or("-"))
                .collect();
            values.join(" ").replace("FR-001-", "")
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// What the audit says of every criterion.
#[derive(Debug, PartialEq, Eq)]
struct State {
    healthy: Value,
    findings: Vec<String>,
    unevaluated: Vec<String>,
    unbacked: Vec<String>,
    failures: Vec<String>,
}

fn state(fixture: &Fixture) -> State {
    let report = fixture.json();
    assert!(report["healthy"].is_array(), "{report}");
    State {
        healthy: report["healthy"].clone(),
        findings: rows(&report, "findings", &["obligation", "kind"]),
        unevaluated: rows(&report, "unevaluated", &["obligation", "check"]),
        unbacked: rows(
            &report,
            "unbackedTests",
            &["obligation", "symbol", "reason"],
        ),
        failures: rows(&report, "recordedFailures", &["obligation", "suite"]),
    }
}

/// What the requirements give for the store of `release` with the source of
/// today, before any command of this version wrote in it.
fn expected(release: &str) -> State {
    let mut failures = vec!["AC-2 UNIT".to_owned(), "AC-5 DIFF".to_owned()];
    if release == MONITOR_RELEASE {
        failures.push("AC-6 MON".to_owned());
    }
    State {
        // These releases did not say which tests they inspected (FR-032-AC-39).
        healthy: json!([]),
        findings: [
            // Failed in the newest run of its suite (FR-032-AC-34).
            "AC-2 stale-evidence",
            // Every recorded run failed, or none was recorded (FR-032-AC-22, AC-23).
            "AC-5 undischarged",
            "AC-6 undischarged",
        ]
        .map(str::to_owned)
        .to_vec(),
        unevaluated: [
            "AC-1 mocked-confirmation",
            "AC-3 test-origin",
            "AC-4 test-origin",
            "AC-7 test-origin",
        ]
        .map(str::to_owned)
        .to_vec(),
        // The release stored no origin, so this version cannot know whether the
        // tag, the test or the skip mark was there (FR-030-AC-47, AC-71).
        unbacked: [
            "AC-3 kept origin-not-recorded",
            "AC-4 gone origin-not-recorded",
            "AC-7 runs skip-not-recorded",
        ]
        .map(str::to_owned)
        .to_vec(),
        failures,
    }
}

fn run(fixture: &Fixture, arguments: &[&str]) -> Output {
    fixture.quoin(arguments)
}

fn inspect(fixture: &Fixture, suite: &str) {
    let output = run(fixture, &["evidence", "inspect-mocks", "--suite", suite]);
    assert!(output.status.success(), "{output:?}");
}

/// The `record` arguments of one run of `works`, for a command built by hand.
fn record_works(fixture: &Fixture, suite: &str, timestamp: &str) -> Vec<String> {
    let input = fixture.repo.path().join(format!("{suite}.results"));
    fs::write(&input, results(&TESTS[..1], &[])).unwrap();
    [
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        suite,
        "--adapter",
        NEXTEST[0],
        "--tool",
        NEXTEST[1],
        "--timestamp",
        timestamp,
        "--results",
        input.to_str().unwrap(),
    ]
    .map(str::to_owned)
    .to_vec()
}

fn command(fixture: &Fixture, program: &str, arguments: &[String]) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(fixture.repo.path())
        .env("IX_HOME", fixture.home.path())
        .env(
            "GIT_CEILING_DIRECTORIES",
            fixture.repo.path().parent().unwrap(),
        );
    command
}

fn bound(fixture: &Fixture) -> Vec<String> {
    let text = fs::read(store(fixture).join("bindings.json")).unwrap();
    let graph: Value = serde_json::from_slice(&text).unwrap();
    let mut found = Vec::new();
    for binding in graph["bindings"].as_array().unwrap() {
        for symbol in binding["symbols"].as_array().into_iter().flatten() {
            found.push(format!(
                "{} {} {}",
                binding["obligation"].as_str().unwrap(),
                binding["suite"].as_str().unwrap(),
                symbol.as_str().unwrap()
            ));
        }
    }
    found.sort();
    found
}

#[trace(
    "FR-032-AC-1",
    "FR-032-AC-23",
    "FR-032-AC-34",
    "FR-032-AC-39",
    "FR-030-AC-47",
    "FR-030-AC-71"
)]
#[test]
fn a_released_store_reads_as_what_its_release_could_know() {
    for release in RELEASES {
        let fixture = repository(&format!("v{release}"));
        let before = files(&store(&fixture));
        assert_eq!(state(&fixture), expected(release), "{release}");
        let (text, strict) = fixture.text();
        assert_eq!(strict, Some(1), "{release}: {text}");
        assert_eq!(files(&store(&fixture)), before, "{release}");

        // This version's inspection makes AC-1 healthy and changes nothing else.
        inspect(&fixture, "UNIT");
        let mut inspected = expected(release);
        inspected.healthy = json!(["FR-001-AC-1"]);
        inspected.unevaluated.remove(0);
        assert_eq!(state(&fixture), inspected, "{release}");
    }
}

#[trace("FR-030-AC-8", "FR-030-AC-12", "FR-030-AC-56")]
#[test]
fn nothing_in_a_released_store_is_lost_by_recording_and_collecting() {
    for release in RELEASES {
        let fixture = repository(&format!("v{release}"));
        let before = files(&store(&fixture));
        let released = bound(&fixture);
        let runs = results(&TESTS[..1], &[]);
        fixture.record("UNIT-2", 1, NEXTEST, &runs, &[]);
        let mut recorded = released.clone();
        recorded.push("FR-001-AC-1 UNIT-2 works".to_owned());
        recorded.sort();
        assert_eq!(bound(&fixture), recorded, "{release}");
        let after = files(&store(&fixture));
        for (name, bytes) in before.iter().filter(|(name, _)| *name != "bindings.json") {
            assert_eq!(after.get(name), Some(bytes), "{release}: {name}");
        }

        let output = run(&fixture, &["evidence", "gc"]);
        assert!(output.status.success(), "{release}: {output:?}");
        let collected = files(&store(&fixture));
        // The failing run, the run that last passed `holds` and the scan stay.
        for name in before
            .keys()
            .filter(|name| name.starts_with("runs/") || name.starts_with("scans/"))
        {
            assert!(collected.contains_key(name), "{release}: {name}");
        }
        assert_eq!(state(&fixture), expected(release), "{release}");
    }
}

/// A team that runs this version and an older one on one store (PLAT-2568).
#[trace("FR-030-AC-69", "FR-032-AC-33")]
#[test]
fn a_withdrawn_test_stays_withdrawn_after_a_released_version_writes() {
    for release in RELEASES {
        for collected in ["", "-gc"] {
            let name = format!("mixed/v{release}{collected}");
            let fixture = repository(&name);
            let source = fixture.repo.path().join("tests/t.rs");
            let untagged = RECORDED_SOURCE.replacen("#[trace(\"FR-001-AC-1\")]\n", "", 1);
            fs::write(&source, &untagged).unwrap();
            assert_eq!(state(&fixture).healthy, json!([]), "{name}");
            let works = results(&TESTS[..1], &[]);

            // First the suite that only the older version wrote, then the others.
            for (second, suite) in (6..).zip(["OLD", "SUITE-2", "SUITE-1"]) {
                fixture.record(suite, second, NEXTEST, &works, &[]);
                for inspected in ["OLD", "SUITE-1", "SUITE-2"] {
                    inspect(&fixture, inspected);
                }
                let read = state(&fixture);
                assert_eq!(read.healthy, json!([]), "{name} after {suite}: {read:?}");
                let (text, strict) = fixture.text();
                assert_eq!(strict, Some(1), "{name} after {suite}: {text}");
            }

            // The control: with its tag the same test counts.
            fs::write(&source, RECORDED_SOURCE).unwrap();
            fixture.record("SUITE-1", 9, NEXTEST, &works, &[]);
            fixture.record("SUITE-2", 10, NEXTEST, &works, &[]);
            inspect(&fixture, "SUITE-1");
            inspect(&fixture, "SUITE-2");
            let read = state(&fixture);
            assert_eq!(read.healthy, json!(["FR-001-AC-1"]), "{name}: {read:?}");
        }
    }
}

/// `bindings.json` of a released store, changed by hand, by a later version or by
/// a write that did not finish.
fn damaged(stored: &str) -> Vec<(&'static str, String)> {
    let parsed: Value = serde_json::from_str(stored).unwrap();
    let change = |edit: &dyn Fn(&mut Value)| {
        let mut changed = parsed.clone();
        edit(&mut changed);
        serde_json::to_string_pretty(&changed).unwrap()
    };
    vec![
        ("version 0", change(&|it| it["schemaVersion"] = json!(0))),
        ("version 2", change(&|it| it["schemaVersion"] = json!(2))),
        ("version 99", change(&|it| it["schemaVersion"] = json!(99))),
        (
            "version text",
            change(&|it| it["schemaVersion"] = json!("1")),
        ),
        (
            "no version",
            change(&|it| {
                it.as_object_mut().unwrap().remove("schemaVersion");
            }),
        ),
        ("top member", change(&|it| it["signed"] = json!(true))),
        (
            "binding member",
            change(&|it| it["bindings"][0]["provenance"] = json!("x")),
        ),
        (
            "lineage member",
            change(&|it| it["bindings"][0]["lineage"] = json!({"zzz": 1})),
        ),
        ("empty file", String::new()),
        ("half a file", stored[..stored.len() / 2].to_owned()),
        (
            "merge conflict",
            format!("<<<<<<< ours\n{stored}\n=======\n{stored}\n>>>>>>> theirs\n"),
        ),
        (
            "member twice",
            stored.replacen('{', "{\"bindings\": [],", 1),
        ),
        (
            "version twice",
            stored.replacen('{', "{\"schemaVersion\": 2,", 1),
        ),
    ]
}

#[trace("FR-030-AC-70")]
#[test]
fn a_damaged_or_later_bindings_file_is_refused_and_kept() {
    let fixture = repository("v0.53.0");
    let path = store(&fixture).join("bindings.json");
    let stored = fs::read_to_string(&path).unwrap();
    for (case, text) in damaged(&stored) {
        fs::write(&path, text).unwrap();
        let before = files(&store(&fixture));
        // Without `--strict` an audit that can read the store exits 0.
        let audit = run(&fixture, &["evidence", "audit", "--module", "."]);
        let record = record_works(&fixture, "UNIT-2", "2026-12-22T00:00:01Z");
        let record = command(&fixture, env!("CARGO_BIN_EXE_quoin"), &record)
            .output()
            .unwrap();
        // `gc` collects nothing when it cannot read the graph, and names it.
        let gc = run(&fixture, &["evidence", "gc"]);
        let said = String::from_utf8_lossy(&gc.stdout);
        assert!(said.contains("bindings.json"), "{case}: {gc:?}");
        for output in [audit, record] {
            assert!(!output.status.success(), "{case}: {output:?}");
        }
        assert_eq!(fs::read(&path).unwrap(), before["bindings.json"], "{case}");
        let after = files(&store(&fixture));
        for (name, bytes) in &before {
            assert_eq!(after.get(name), Some(bytes), "{case}: {name}");
        }
    }
}

/// The newest run, half written or changed to a form that this version does not
/// know, does not let the older pass stand for it.
#[trace("FR-030-AC-29")]
#[test]
fn a_damaged_newest_run_never_reads_healthy() {
    let newest = "runs/UNIT/2026-12-20T00~3A00~3A02Z.json";
    for release in RELEASES {
        let fixture = repository(&format!("v{release}"));
        let path = store(&fixture).join(newest);
        let stored = fs::read_to_string(&path).unwrap();
        let later = stored.replace("\"schemaVersion\": 1", "\"schemaVersion\": 99");
        assert_ne!(later, stored, "{release}: {stored}");
        for text in [stored[..stored.len() / 2].to_owned(), String::new(), later] {
            fs::write(&path, &text).unwrap();
            // A wrong choice of the newest run would be inspected, and read healthy.
            run(&fixture, &["evidence", "inspect-mocks", "--suite", "UNIT"]);
            let read = state(&fixture);
            assert_eq!(read.healthy, json!([]), "{release}: {read:?}");
            let (report, strict) = fixture.text();
            assert_eq!(strict, Some(1), "{release}: {report}");
            let output = run(&fixture, &["evidence", "gc"]);
            assert_eq!(fs::read_to_string(&path).unwrap(), text, "{output:?}");
            assert!(
                store(&fixture)
                    .join("runs/UNIT/2026-12-20T00~3A00~3A01Z.json")
                    .is_file()
            );
        }
    }
}

/// Wrong clock, repeated input and what a killed writer leaves behind.
#[trace("FR-032-AC-25", "FR-030-AC-22")]
#[test]
fn late_repeated_and_left_over_input_changes_no_verdict() {
    let fixture = repository("v0.53.0");
    let read = state(&fixture);
    for name in [
        ".bindings.json.tmp-999-0",
        "runs/UNIT/.2026-12-20T00~3A00~3A09Z.json.tmp-999-1",
        "runs/UNIT/.tmp-999-2-2026-12-20T00~3A00~3A09Z.json",
    ] {
        fs::write(store(&fixture).join(name), "{\"half").unwrap();
    }
    assert_eq!(state(&fixture), read);

    // A pass of `holds` from a clock that runs behind ends no later failure.
    let late = results(&TESTS[1..2], &[]);
    let input = fixture.repo.path().join("late.results");
    fs::write(&input, late).unwrap();
    let arguments = [
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        "UNIT",
        "--adapter",
        NEXTEST[0],
        "--tool",
        NEXTEST[1],
        "--timestamp",
        "1999-01-01T00:00:00Z",
        "--results",
        input.to_str().unwrap(),
    ];
    run(&fixture, &arguments);
    assert_eq!(state(&fixture), read);

    let once = files(&store(&fixture));
    let output = run(&fixture, &arguments);
    assert_eq!(files(&store(&fixture)), once, "{output:?}");
    assert_eq!(state(&fixture), read);
}

#[trace("FR-030-AC-11", "FR-032-AC-22")]
#[test]
fn hand_edits_and_size_change_no_verdict() {
    let fixture = repository("v0.53.0");
    let read = state(&fixture);
    let path = store(&fixture).join("bindings.json");
    let stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();

    // The same entry twice, as a merge can leave it, and thousands of others.
    let mut edited = stored.clone();
    let bindings = edited["bindings"].as_array_mut().unwrap();
    bindings.push(bindings[0].clone());
    for number in 0..5000 {
        bindings.push(json!({
            "obligation": format!("FR-900-AC-{number}"), "suite": "UNIT", "symbols": ["works"],
        }));
    }
    fs::write(&path, serde_json::to_vec(&edited).unwrap()).unwrap();
    // The entries of criteria that no document states are listed as tests
    // without an origin, and change nothing about the others.
    let mut large = state(&fixture);
    assert_eq!(large.unbacked.len(), read.unbacked.len() + 5000);
    large.unbacked.retain(|row| row.starts_with("AC-"));
    assert_eq!(large, read);

    // An emptied graph leaves no criterion healthy and hides no failure.
    fs::write(&path, r#"{"bindings":[],"schemaVersion":1}"#).unwrap();
    inspect(&fixture, "UNIT");
    let emptied = state(&fixture);
    assert_eq!(emptied.healthy, json!([]), "{emptied:?}");
    assert_eq!(emptied.failures, read.failures, "{emptied:?}");
}

#[trace("FR-030-AC-20")]
#[test]
fn commands_that_write_a_released_store_at_once_lose_no_binding() {
    let fixture = repository("v0.53.0");
    let mut expected = bound(&fixture);
    let suites = ["ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX"];
    let children: Vec<_> = suites
        .iter()
        .map(|suite| {
            let arguments = record_works(&fixture, suite, "2026-12-22T00:00:01Z");
            command(&fixture, env!("CARGO_BIN_EXE_quoin"), &arguments)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in children {
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    expected.extend(suites.map(|suite| format!("FR-001-AC-1 {suite} works")));
    expected.sort();
    assert_eq!(bound(&fixture), expected);
}

/// `prlimit` ends the process at the first byte past the file size limit, as a
/// full disk or a kill in the middle of a write does.
#[cfg(target_os = "linux")]
#[trace("FR-030-AC-21", "FR-030-AC-76")]
#[test]
fn a_write_cut_short_keeps_the_released_store_and_can_be_run_again() {
    let fixture = repository("v0.53.0");
    let before = files(&store(&fixture));
    let released = bound(&fixture);
    let record = record_works(&fixture, "UNIT-2", "2026-12-22T00:00:01Z");
    let run_record = "runs/UNIT-2/2026-12-22T00~3A00~3A01Z.json";
    // A limit between the run record and the longer graph, from the same
    // recording in another copy.
    let copy = repository("v0.53.0");
    let whole = record_works(&copy, "UNIT-2", "2026-12-22T00:00:01Z");
    let output = command(&copy, env!("CARGO_BIN_EXE_quoin"), &whole)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let size = |name: &str| fs::metadata(store(&copy).join(name)).unwrap().len();
    let between = u64::midpoint(size(run_record), size("bindings.json"));
    assert!(size(run_record) < between, "{between}");
    // Nothing fits, then the run record fits and the longer graph does not.
    for limit in [0, between] {
        let mut limited = vec![
            format!("--fsize={limit}"),
            "--core=0".to_owned(),
            env!("CARGO_BIN_EXE_quoin").to_owned(),
        ];
        limited.extend(record.clone());
        let output = command(&fixture, "prlimit", &limited).output().unwrap();
        assert!(!output.status.success(), "{limit}: {output:?}");
        let after = files(&store(&fixture));
        for (name, bytes) in &before {
            assert_eq!(after.get(name), Some(bytes), "{limit}: {name}");
        }
        assert_eq!(state(&fixture).healthy, json!([]), "{limit}");
    }
    assert!(
        store(&fixture)
            .join("runs/UNIT-2/2026-12-22T00~3A00~3A01Z.json")
            .is_file()
    );

    let output = command(&fixture, env!("CARGO_BIN_EXE_quoin"), &record)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let mut resumed = released;
    resumed.push("FR-001-AC-1 UNIT-2 works".to_owned());
    resumed.sort();
    assert_eq!(bound(&fixture), resumed);
}

/// No permission to read or write, and no tool on `PATH`.
#[cfg(unix)]
#[trace("FR-030-AC-70", "FR-032-AC-1")]
#[test]
fn a_store_without_permission_is_refused_and_no_tool_is_needed_to_read_it() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = repository("v0.53.0");
    let read = state(&fixture);
    let audit = ["evidence", "audit", "--module", ".", "--json"].map(str::to_owned);
    let output = command(&fixture, env!("CARGO_BIN_EXE_quoin"), &audit)
        .env("PATH", "")
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        rows(&report, "findings", &["obligation", "kind"]),
        read.findings
    );
    assert_eq!(report["healthy"], read.healthy);

    let path = store(&fixture).join("bindings.json");
    let mode = |mode| fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    // A privileged user reads the file anyway, and then nothing is refused.
    if fs::read(&path).is_err() {
        let output = run(&fixture, &["evidence", "audit", "--module", "."]);
        assert!(!output.status.success(), "{output:?}");
    }
    mode(0o644);

    let folder = |mode| {
        fs::set_permissions(store(&fixture), fs::Permissions::from_mode(mode)).unwrap();
    };
    let before = files(&store(&fixture));
    folder(0o555);
    if fs::write(store(&fixture).join("probe"), "").is_err() {
        let record = record_works(&fixture, "UNIT", "2026-12-22T00:00:01Z");
        let output = command(&fixture, env!("CARGO_BIN_EXE_quoin"), &record)
            .output()
            .unwrap();
        folder(0o755);
        assert!(!output.status.success(), "{output:?}");
        assert_eq!(
            files(&store(&fixture))["bindings.json"],
            before["bindings.json"]
        );
    }
    folder(0o755);
}

/// Where a run of a clock that is set years ahead lands.
const AHEAD: &str = "2099-01-01T00~3A00~3A00Z.json";

/// Store the released record `folder/name` once more, dated 2099, as any version
/// writes it on a machine with that clock.
fn date_ahead(fixture: &Fixture, folder: &str, name: &str) -> PathBuf {
    let folder = store(fixture).join(folder);
    let stored = fs::read_to_string(folder.join(name)).unwrap();
    let mut record: Value = serde_json::from_str(&stored).unwrap();
    record["timestamp"] = json!("2099-01-01T00:00:00Z");
    let path = folder.join(AHEAD);
    fs::write(&path, serde_json::to_string_pretty(&record).unwrap()).unwrap();
    path
}

/// The `record` command of one result of `works` for `suite`, without or with a
/// timestamp.
fn record_of(fixture: &Fixture, outcome_failed: bool, timestamp: Option<&str>) -> Output {
    let input = fixture.repo.path().join("now.results");
    let failed: &[&str] = if outcome_failed { &["works"] } else { &[] };
    fs::write(&input, results(&TESTS[..1], failed)).unwrap();
    let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", "UNIT"];
    arguments.extend(["--adapter", NEXTEST[0], "--tool", NEXTEST[1]]);
    arguments.extend(["--results", input.to_str().unwrap()]);
    if let Some(timestamp) = timestamp {
        arguments.extend(["--timestamp", timestamp]);
    }
    run(fixture, &arguments)
}

fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn audit_said(fixture: &Fixture) -> String {
    said(&run(fixture, &["evidence", "audit", "--module", "."]))
}

fn minutes_ahead(minutes: i64) -> String {
    let at = time::OffsetDateTime::now_utc() + time::Duration::minutes(minutes);
    quoin_cli_support::evidence::canonical_timestamp(at).unwrap()
}

#[trace("FR-030-AC-77")]
#[test]
fn a_pass_dated_ahead_hides_no_later_failure_and_makes_nothing_healthy() {
    for release in RELEASES {
        let fixture = repository(&format!("v{release}"));
        inspect(&fixture, "UNIT");
        assert_eq!(state(&fixture).healthy, json!(["FR-001-AC-1"]), "{release}");
        let released = state(&fixture);
        // The pass of second 1, from a clock that is ahead. The failure of second 2
        // is the later run.
        let ahead = date_ahead(&fixture, "runs/UNIT", "2026-12-20T00~3A00~3A01Z.json");

        let read = state(&fixture);
        assert_eq!(read.healthy, json!([]), "{release}: {read:?}");
        assert_eq!(read.findings, released.findings, "{release}");
        assert_eq!(read.failures, released.failures, "{release}");
        assert!(audit_said(&fixture).contains(AHEAD), "{release}");

        let output = record_of(&fixture, true, None);
        assert!(said(&output).contains(AHEAD), "{release}: {output:?}");
        let failed = state(&fixture);
        assert!(
            failed.failures.contains(&"AC-1 UNIT".to_owned()),
            "{release}: {failed:?}"
        );
        assert_eq!(failed.healthy, json!([]), "{release}: {failed:?}");
        let (text, strict) = fixture.text();
        assert_eq!(strict, Some(1), "{release}: {text}");

        let before = files(&store(&fixture));
        let output = run(&fixture, &["evidence", "gc"]);
        assert!(output.status.success(), "{release}: {output:?}");
        let collected = files(&store(&fixture));
        // The record dated ahead and both real failures stay; the older pass may go.
        let superseded = "runs/UNIT/2026-12-20T00~3A00~3A01Z.json";
        for name in before.keys().filter(|name| name.starts_with("runs/UNIT/")) {
            assert!(
                name == superseded || collected.contains_key(name),
                "{release}: {name}"
            );
        }
        assert_eq!(state(&fixture), failed, "{release}");

        fs::remove_file(ahead).unwrap();
        assert!(!audit_said(&fixture).contains("ahead"), "{release}");
        assert!(
            state(&fixture).failures.contains(&"AC-1 UNIT".to_owned()),
            "{release}"
        );
    }
}

/// The newest record of the other families decides too: a clean scan or inspection
/// dated ahead would answer for every later one.
#[trace("FR-030-AC-77")]
#[test]
fn a_scan_or_inspection_dated_ahead_is_named_and_nothing_reads_healthy() {
    for folder in ["scans/SCAN", "mock-inspections/UNIT"] {
        let fixture = repository("v0.53.0");
        inspect(&fixture, "UNIT");
        let stored = files(&store(&fixture).join(folder));
        date_ahead(&fixture, folder, stored.keys().next_back().unwrap());
        let read = state(&fixture);
        assert_eq!(read.healthy, json!([]), "{folder}: {read:?}");
        let text = audit_said(&fixture);
        assert!(text.contains(&format!("{folder}/{AHEAD}")), "{text}");
    }
}

/// The only criterion that is bound is healthy, so nothing but the record dated
/// ahead can fail `--strict`.
#[trace("FR-030-AC-77")]
#[test]
fn a_pass_recorded_ahead_does_not_keep_strict_green_over_a_failure() {
    let fixture = Fixture::new();
    let root = fixture.repo.path();
    let spec = SPEC.split("| FR-001-AC-2 ").next().unwrap();
    fs::write(root.join("spec/FR-001.md"), spec).unwrap();
    fs::write(root.join("tests/t.rs"), RECORDED_SOURCE).unwrap();
    record_of(&fixture, false, Some("2026-12-20T00:00:01Z"));
    inspect(&fixture, "UNIT");
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(0), "{text}");

    // `record` refuses such a time (FR-030-AC-78), so the file is written.
    date_ahead(&fixture, "runs/UNIT", "2026-12-20T00~3A00~3A01Z.json");
    assert_eq!(state(&fixture).healthy, json!([]));
    assert_eq!(fixture.text().1, Some(1));

    let output = record_of(&fixture, true, None);
    assert!(said(&output).contains(AHEAD), "{output:?}");
    let read = state(&fixture);
    assert_eq!(read.healthy, json!([]), "{read:?}");
    assert_eq!(read.failures, ["AC-1 UNIT"], "{read:?}");
    assert_eq!(fixture.text().1, Some(1));
    let matrix = run(&fixture, &["matrix", "--module", ".", "--json"]);
    let matrix_text = String::from_utf8_lossy(&matrix.stdout);
    assert!(matrix_text.contains("AC-1"), "{matrix:?}");
    assert!(!matrix_text.contains("2099-01-01"), "{matrix_text}");
}

#[trace("FR-030-AC-77")]
#[test]
fn a_run_within_the_clock_skew_counts_like_any_other() {
    let fixture = repository("v0.53.0");
    inspect(&fixture, "UNIT");
    let output = record_of(&fixture, true, Some(&minutes_ahead(3)));
    assert!(!said(&output).contains("ahead"), "{output:?}");
    let failed = state(&fixture);
    assert!(
        failed.failures.contains(&"AC-1 UNIT".to_owned()),
        "{failed:?}"
    );

    record_of(&fixture, false, Some(&minutes_ahead(4)));
    inspect(&fixture, "UNIT");
    let passed = state(&fixture);
    assert_eq!(passed.healthy, json!(["FR-001-AC-1"]), "{passed:?}");
    assert!(!audit_said(&fixture).contains("ahead"));

    // Past the skew `record` refuses (FR-030-AC-78): another machine wrote it.
    let ahead = minutes_ahead(8);
    let name = format!("{}.json", ahead.replace(':', "~3A").replace('.', "~2E"));
    let runs = store(&fixture).join("runs/UNIT");
    let stored = fs::read_dir(&runs).unwrap().next().unwrap().unwrap().path();
    let mut record: Value = serde_json::from_str(&fs::read_to_string(stored).unwrap()).unwrap();
    record["timestamp"] = json!(ahead);
    fs::write(
        runs.join(name),
        serde_json::to_string_pretty(&record).unwrap(),
    )
    .unwrap();
    assert!(audit_said(&fixture).contains("ahead"));
    assert_eq!(state(&fixture).healthy, json!([]));
}
