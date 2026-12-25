// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence of one criterion over several commands (FR-030, FR-032),
//! against the real binary. Each step states the whole state that the
//! requirements give it, and the state is read after every step.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use super::tc_2512_recorded_failures::Fixture;
#[cfg(unix)]
use super::tc_2543_gc_open_failures::{VERIFIER, rely_on_hand_written};

pub(super) const ID: &str = "FR-001-AC-1";
pub(super) const RUNNER: [&str; 2] = ["entries", "cargo test 1.90.0"];
pub(super) const SOURCE: &str =
    "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn unit_case() {}\n\n#[test]\nfn unrelated() {}\n";

/// What `quoin evidence audit --strict` says of the store, and the runs in it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct State {
    pub(super) exit: Option<i32>,
    pub(super) healthy: bool,
    /// The kind of each finding.
    pub(super) findings: Vec<String>,
    /// The check of each criterion that was not evaluated.
    pub(super) unevaluated: Vec<String>,
    /// The tests of the standing failures.
    pub(super) failures: Vec<String>,
    /// The second of each run file of the suite.
    pub(super) runs: Vec<u32>,
}

/// The healthy criterion, with these runs.
pub(super) fn healthy(runs: &[u32]) -> State {
    State {
        exit: Some(0),
        healthy: true,
        findings: Vec::new(),
        unevaluated: Vec::new(),
        failures: Vec::new(),
        runs: runs.to_vec(),
    }
}

/// A criterion with these findings and standing failures: `--strict` fails.
pub(super) fn unhealthy(findings: &[&str], failures: &[&str], runs: &[u32]) -> State {
    State {
        exit: Some(1),
        healthy: false,
        findings: findings.iter().map(|&kind| kind.to_owned()).collect(),
        failures: failures.iter().map(|&test| test.to_owned()).collect(),
        ..healthy(runs)
    }
}

fn strings(items: &Value, member: &str) -> Vec<String> {
    let items = items.as_array().into_iter().flatten();
    items
        .map(|item| item[member].as_str().unwrap_or("?").to_owned())
        .collect()
}

pub(super) struct Project(pub(super) Fixture);

impl Project {
    pub(super) fn new() -> Self {
        let fixture = Fixture::new();
        fs::write(fixture.repo.path().join("tests/a.rs"), SOURCE).unwrap();
        Self(fixture)
    }

    pub(super) fn path(&self, relative: &str) -> PathBuf {
        self.0.repo.path().join(relative)
    }

    pub(super) fn run_file(&self, at: u32) -> PathBuf {
        self.path(&format!(
            "spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A0{at}Z.json"
        ))
    }

    /// Record a run of these tests at second `at`, and inspect its mocks.
    pub(super) fn record(&self, at: u32, tests: &[(&str, &str)]) {
        let entries: Vec<Value> = tests
            .iter()
            .map(|(symbol, outcome)| {
                json!({ "symbol": symbol, "outcome": outcome, "path": "tests/a.rs" })
            })
            .collect();
        let results = json!({ "entries": entries }).to_string();
        self.0.record("SUITE-1", at, RUNNER, &results, &[]);
        self.inspect();
    }

    pub(super) fn inspect(&self) {
        self.0
            .quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
    }

    pub(super) fn audit(&self) -> Output {
        self.0
            .quoin(&["evidence", "audit", "--module", ".", "--strict", "--json"])
    }

    /// The `member` of each entry of the list `list` of the audit report.
    pub(super) fn audited(&self, list: &str, member: &str) -> Vec<String> {
        let report: Value = serde_json::from_slice(&self.audit().stdout).unwrap();
        strings(&report[list], member)
    }

    /// The one finding is high-severity `stale-evidence` for a suite without a
    /// recorded run (FR-032-AC-3, AC-18).
    fn assert_missing_run(&self, runs: &[u32]) {
        assert_eq!(self.state(), unhealthy(&["stale-evidence"], &[], runs));
        assert_eq!(self.audited("findings", "severity"), ["high"]);
        assert_eq!(self.audited("findings", "cause"), ["missing-run"]);
    }

    pub(super) fn state(&self) -> State {
        let output = self.audit();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        let mut runs: Vec<u32> = fs::read_dir(self.path("spec/evidence/runs/SUITE-1"))
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                name.strip_suffix("Z.json")?
                    .rsplit("~3A")
                    .next()?
                    .parse()
                    .ok()
            })
            .collect();
        runs.sort_unstable();
        State {
            exit: output.status.code(),
            healthy: report["healthy"] == json!([ID]),
            findings: strings(&report["findings"], "kind"),
            unevaluated: strings(&report["unevaluated"], "check"),
            failures: strings(&report["recordedFailures"], "symbol"),
            runs,
        }
    }

    /// The runs that `gc` names, after it ran.
    pub(super) fn gc(&self, extra: &[&str]) -> usize {
        let mut arguments = vec!["evidence", "gc", "--json"];
        arguments.extend(extra);
        let output = self.0.quoin(&arguments);
        assert!(output.status.success(), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        report["deleted"].as_array().unwrap().len()
    }
}

/// Never run, passed, failed, not run again and passed again, with `gc` between:
/// a failure stands until its own test passes, and `gc` never changes the answer.
#[trace(
    "FR-030-AC-8",
    "FR-030-AC-53",
    "FR-030-AC-54",
    "FR-030-AC-56",
    "FR-032-AC-5",
    "FR-032-AC-25"
)]
#[test]
fn a_failure_stands_through_gc_until_its_test_passes_again() {
    let project = Project::new();
    assert_eq!(project.state(), unhealthy(&["undischarged"], &[], &[]));

    project.record(1, &[("unit_case", "pass")]);
    assert_eq!(project.state(), healthy(&[1]));

    project.record(2, &[("unit_case", "fail")]);
    let failed = |runs: &[u32]| unhealthy(&["stale-evidence"], &["unit_case"], runs);
    assert_eq!(project.state(), failed(&[1, 2]));
    assert_eq!(project.gc(&[]), 0);
    assert_eq!(project.state(), failed(&[1, 2]));

    // A newer run without the test is no pass of it: the failure still stands.
    project.record(3, &[("unrelated", "pass")]);
    assert_eq!(project.state(), failed(&[1, 2, 3]));
    assert_eq!(project.gc(&[]), 0);
    assert_eq!(project.state(), failed(&[1, 2, 3]));

    project.record(4, &[("unit_case", "pass")]);
    assert_eq!(project.state(), healthy(&[1, 2, 3, 4]));
    assert_eq!(project.gc(&["--dry-run"]), 3);
    assert_eq!(project.state(), healthy(&[1, 2, 3, 4]));
    assert_eq!(project.gc(&[]), 3);
    assert_eq!(project.state(), healthy(&[4]));
    assert_eq!(project.gc(&[]), 0);
}

/// Evidence does not improve because its test, or the tag of the test, is gone,
/// and it counts again when the source holds them again.
#[trace("FR-030-AC-46", "FR-032-AC-33")]
#[test]
fn a_deleted_or_edited_test_withdraws_the_evidence_until_it_is_back() {
    let project = Project::new();
    project.record(1, &[("unit_case", "pass")]);
    assert_eq!(project.state(), healthy(&[1]));
    let edits = [
        ("deleted", "test-removed", None),
        (
            "tag removed",
            "tag-removed",
            Some(SOURCE.replace("#[trace(\"FR-001-AC-1\")]\n", "")),
        ),
        (
            "renamed",
            "test-removed",
            Some(SOURCE.replace("unit_case", "renamed_case")),
        ),
    ];
    for (case, reason, edit) in edits {
        match edit {
            Some(source) => fs::write(project.path("tests/a.rs"), source).unwrap(),
            None => fs::remove_file(project.path("tests/a.rs")).unwrap(),
        }
        // The only stored test is withdrawn, so the criterion is undischarged.
        let withdrawn = unhealthy(&["undischarged"], &[], &[1]);
        assert_eq!(project.state(), withdrawn, "{case}");
        assert_eq!(
            project.audited("unbackedTests", "reason"),
            [reason],
            "{case}"
        );
        assert_eq!(project.gc(&[]), 0, "{case}");
        assert_eq!(project.state(), withdrawn, "{case}: after gc");
        fs::write(project.path("tests/a.rs"), SOURCE).unwrap();
        assert_eq!(project.state(), healthy(&[1]), "{case}: restored");
    }
}

/// A run file that was cut leaves its suite without a newest run, also beside an
/// older pass and after a new record; removing the cut file recovers. Removing
/// every run leaves the binding without evidence.
#[trace("FR-030-AC-13", "FR-030-AC-29", "FR-032-AC-3", "FR-032-AC-18")]
#[test]
fn a_cut_run_keeps_the_suite_unhealthy_until_it_is_removed() {
    let project = Project::new();
    project.record(1, &[("unit_case", "pass")]);
    project.record(2, &[("unit_case", "pass")]);
    assert_eq!(project.state(), healthy(&[1, 2]));

    let file = project.run_file(2);
    let whole = fs::read(&file).unwrap();
    fs::write(&file, &whole[..whole.len() / 2]).unwrap();
    // The suite has no newest run, not the older pass (FR-030-AC-13).
    project.assert_missing_run(&[1, 2]);
    assert_eq!(project.gc(&[]), 0);
    project.assert_missing_run(&[1, 2]);

    // The suite takes no new run beside a file it cannot read.
    let results = json!({ "entries": [{ "symbol": "unit_case", "outcome": "pass" }] });
    fs::write(project.path("results.json"), results.to_string()).unwrap();
    let record = || {
        project.0.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--tool",
            RUNNER[1],
            "--timestamp",
            "2026-12-22T00:00:03Z",
            "--results",
            "results.json",
        ])
    };
    let refused = record();
    assert_ne!(refused.status.code(), Some(0), "{refused:?}");
    project.assert_missing_run(&[1, 2]);

    fs::remove_file(&file).unwrap();
    let recorded = record();
    assert_eq!(recorded.status.code(), Some(0), "{recorded:?}");
    project.inspect();
    assert_eq!(project.state(), healthy(&[1, 3]));

    for at in [1, 3] {
        fs::remove_file(project.run_file(at)).unwrap();
    }
    project.assert_missing_run(&[]);
}

/// The store files under `spec/evidence`.
fn store_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
        if entry.path().is_dir() {
            store_files(&entry.path(), found);
        } else {
            found.push(entry.path());
        }
    }
    found.sort();
}

type Damage = (&'static str, fn(&Path, &[u8]));

const DAMAGES: [Damage; 10] = [
    ("deleted", |file, _| fs::remove_file(file).unwrap()),
    ("emptied", |file, _| fs::write(file, b"").unwrap()),
    ("cut in half", |file, whole| {
        fs::write(file, &whole[..whole.len() / 2]).unwrap();
    }),
    ("cut before its last brace", |file, whole| {
        let brace = whole.iter().rposition(|&byte| byte == b'}').unwrap();
        fs::write(file, &whole[..brace]).unwrap();
    }),
    ("not JSON", |file, _| {
        fs::write(file, b"<<<<<<< HEAD\n").unwrap();
    }),
    ("not UTF-8", |file, _| {
        fs::write(file, [0xff, 0xfe, 0x7b]).unwrap();
    }),
    ("an empty object", |file, _| fs::write(file, b"{}").unwrap()),
    ("an empty list", |file, _| fs::write(file, b"[]").unwrap()),
    ("null", |file, _| fs::write(file, b"null").unwrap()),
    ("a folder", |file, _| {
        fs::remove_file(file).unwrap();
        fs::create_dir(file).unwrap();
    }),
];

/// Every damage of every file of a healthy and of a failing store. The only
/// damaged stores that are healthy are passing ones that lost the whole of a
/// record that nothing reads: the older run, or the mock inspection of it. A lost
/// newest run leaves a run that the newest mock inspection does not speak for.
#[trace("FR-030-AC-13", "FR-030-AC-16", "FR-030-AC-29")]
#[test]
fn no_damaged_store_reads_healthy() {
    // The outcome of the newest of the two runs.
    for second in ["pass", "fail"] {
        let project = Project::new();
        project.record(1, &[("unit_case", "pass")]);
        project.record(2, &[("unit_case", second)]);
        let evidence = project.path("spec/evidence");
        let mut files = Vec::new();
        store_files(&evidence, &mut files);
        files.retain(|file| !file.ends_with("suites.md"));
        // Two runs, the inspections of both and the bindings.
        assert_eq!(files.len(), 5, "{files:?}");
        let older = files
            .iter()
            .find(|file| file.starts_with(evidence.join("mock-inspections")))
            .unwrap();
        for file in &files {
            let whole = fs::read(file).unwrap();
            for (name, damage) in DAMAGES {
                damage(file, &whole);
                let state = project.state();
                let case = format!("{second}: {} {name}: {state:?}", file.display());
                // A folder in the place of a record file is no record, as a deletion.
                let gone = name == "deleted" || name == "a folder";
                let unread = *file == project.run_file(1) || file == older;
                if second == "pass" && gone && unread {
                    assert!(state.healthy, "{case}");
                } else {
                    assert!(!state.healthy && state.exit != Some(0), "{case}");
                }
                if file.is_dir() {
                    fs::remove_dir(file).unwrap();
                }
                fs::write(file, &whole).unwrap();
            }
        }
        let restored = project.state();
        assert_eq!(restored.healthy, second == "pass", "{restored:?}");
    }
}

/// The Node.js test runner writes `classname="test"` on every case. Recorded as
/// `node`, a pass binds the criterion by the tag of its test and exits 0; another
/// tool keeps the class name, and the run binds nothing.
#[trace("FR-033-AC-43", "FR-030-AC-33")]
#[test]
fn a_node_report_binds_by_the_title_of_the_test() {
    const REPORT: &str =
        r#"<testsuites><testcase name="unit_case" classname="test"/></testsuites>"#;
    for (tool, symbol, exit) in [
        ("node 24.15.0", "unit_case", 0),
        ("some-runner 1.0.0", "test::unit_case", 1),
    ] {
        let project = Project::new();
        let results = project.path("results.xml");
        fs::write(&results, REPORT).unwrap();
        let output = project.0.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            "SUITE-1",
            "--adapter",
            "junit",
            "--tool",
            tool,
            "--results",
            "results.xml",
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(exit), "{tool}: {output:?}");
        let recorded: Value = serde_json::from_slice(&output.stdout).unwrap();
        let bound = if exit == 0 { json!([ID]) } else { json!([]) };
        assert_eq!(recorded["bound"], bound, "{tool}: {recorded}");
        let audit = project.state();
        let text = fs::read_to_string(project.path("spec/evidence/bindings.json"));
        assert_eq!(
            text.is_ok_and(|text| text.contains(symbol)),
            exit == 0,
            "{tool}: {audit:?}"
        );
    }
}

/// A signed inspection of a run and a document qualifies its criterion while both
/// are as they were when it was signed: `gc` keeps the run, an edit of the
/// document or of the run withdraws the act, and restoring the file restores it.
#[cfg(unix)]
#[trace("FR-030-AC-55")]
#[test]
fn an_attested_run_stops_qualifying_while_its_material_is_edited() {
    let project = Project::new();
    let repo = project.0.repo.path();
    let tools = tempfile::tempdir().unwrap();
    let (verifier, signers) = (tools.path().join("verify"), tools.path().join("signers"));
    quoin_test_support::write_script(&verifier, VERIFIER.as_bytes()).unwrap();
    fs::write(&signers, "fixture\n").unwrap();
    let spec = fs::read_to_string(project.path("spec/FR-001.md")).unwrap();
    let spec = spec.replace("| It works. |  |", "| It works. | Inspection |");
    fs::write(project.path("spec/FR-001.md"), spec).unwrap();
    fs::write(project.path("design.md"), "The pump stops.\n").unwrap();
    let git = |arguments: &[&str]| {
        let mut command = std::process::Command::new("git");
        command
            .arg("-C")
            .arg(repo)
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        for setting in [
            "user.name=t",
            "user.email=t@example.invalid",
            "commit.gpgsign=false",
        ] {
            command.args(["-c", setting]);
        }
        assert!(command.args(arguments).status().unwrap().success());
    };
    let commit = || {
        git(&["add", "-A"]);
        git(&["commit", "-q", "--allow-empty", "-m", "step"]);
    };
    let qualified = || {
        let output = project.0.quoin(&[
            "matrix",
            "--module",
            ".",
            "--json",
            "--engineering-assurance",
            verifier.to_str().unwrap(),
            "--allowed-signers",
            signers.to_str().unwrap(),
        ]);
        let matrix: Value = serde_json::from_slice(&output.stdout).unwrap();
        matrix["requirements"][0]["criteria"][0]["analysis_evidence"][0]["status"].clone()
    };

    git(&["init", "-q"]);
    project.record(1, &[("unit_case", "pass")]);
    rely_on_hand_written(&project.0, tools.path());
    commit();
    let run = "spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json";
    let attestation = json!({
        "protocol": "quoin.inspection-attestation/v1",
        "targets": [{
            "target": {
                "source": "acceptance-criterion", "document": "spec/FR-001.md", "id": ID,
                "origin": "authored-row",
            },
            "material": [run, "design.md"],
            "questions": [{ "id": "Q1", "text": "Complete?", "finding": "pass", "note": "yes" }],
        }],
        "procedure": "read",
        "recording_tool": { "name": "hand-written", "version": "1" },
        "ci_not_applicable_reason": "requires-human-judgement",
    });
    fs::create_dir_all(project.path("spec/evidence/inspections")).unwrap();
    let file = project.path("spec/evidence/inspections/one.json");
    fs::write(file, attestation.to_string()).unwrap();
    commit();
    assert_eq!(qualified(), "qualified-record");

    project.record(2, &[("unit_case", "pass")]);
    commit();
    assert_eq!(project.gc(&[]), 0);
    assert_eq!(qualified(), "qualified-record");

    for material in ["design.md", run] {
        let whole = fs::read_to_string(project.path(material)).unwrap();
        fs::write(project.path(material), format!("{whole} ")).unwrap();
        assert_eq!(qualified(), "wrong-revision", "{material} edited");
        commit();
        assert_eq!(qualified(), "wrong-revision", "{material} committed");
        assert_eq!(project.gc(&[]), 0, "{material}");
        fs::write(project.path(material), whole).unwrap();
        commit();
        assert_eq!(qualified(), "qualified-record", "{material} restored");
    }
}
