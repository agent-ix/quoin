// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The offline monitor workflow of FR-277 with the real programs: check the
//! log, run `fsl monitor`, compare its exit status, run `quoin evidence
//! record`, and read the store with `dossier assurance`.
//!
//! Needs `--features fsl-monitor-integration` and three variables: `FSL_BIN`,
//! `DOSSIER_BIN`, and `ACCESS_MONITOR_DIR`, the shipped directory that holds the
//! FR-055 `access_logging.fsl` and `request.json`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

mod installed_binary;
#[path = "suite_registry/mod.rs"]
mod suite_registry;

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use agent_ix_monitoring_contracts::{EXAMPLES, Example, FSL_VERSION, REQUEST, RULE, Verdict};
use ix_trace_rs::trace;
use quoin_evidence::adapters::{
    MonitorCategory, is_canonical_semver, monitor_exit_status, read_monitor_summary,
    validate_monitor_log,
};
use quoin_evidence::monitoring::{
    Contracts, Judgement, Limits, Line, Moment, Period, Plan, Record, Session, Window, watches,
};
use serde_json::{Value, json};

const MODULE: &str = r"name: quoin-cli-fsl-monitor-fixture
version: 0.1.0
description: Synthetic module for monitor evidence tests
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
";
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Audit controls\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | Every watched access is audited. |  |\n";
const CRITERION: &str = "FR-001-AC-1";

/// Quoin's own second clause. Every watched access violates it, so one log can
/// satisfy the shipped clause and violate this one.
const MIXED_CLAUSE: &str = r#"
temporal NoWatchedAccess using t over (o: AccessObservation) clock "observations"
  on each (a: AccessObservation) when (a.kind = 0) {
  holds(not Watched(o.classification))
}
"#;

fn required(name: &str) -> PathBuf {
    std::env::var_os(name).map_or_else(|| panic!("{name} must be set to run this test"), Into::into)
}

/// A log of FR-055 observations and its end line. `A`, `H`, `U`, `C` and `X`
/// are an access by a new actor to a watched item, the same access written
/// `Health`, the audit of the latest access, a window close and a line of
/// unknown kind.
fn log(kinds: &str) -> String {
    let mut text = String::new();
    let mut accesses = 0;
    for (position, kind) in kinds.chars().enumerate() {
        accesses += u32::from(matches!(kind, 'A' | 'H'));
        let latest = format!("u{accesses}");
        let (kind, who, class) = match kind {
            'A' => ("0", latest.as_str(), "health"),
            'H' => ("0", latest.as_str(), "Health"),
            'U' => ("1", latest.as_str(), ""),
            'X' => ("3", latest.as_str(), "health"),
            _ => ("2", "", ""),
        };
        let string = |text: &str| json!({ "kind": "string", "text": text });
        let line = json!({
            "observation": { "sample": {
                "kind": { "integer": kind }, "actor": string(who), "item": string(who),
                "action": string("read"), "classification": string(class),
            }},
            "stamp": position.to_string(),
        });
        writeln!(text, "{line}").unwrap();
    }
    text + "{\"end\":true}\n"
}

/// One finished monitor process.
struct Run {
    log: String,
    stdout: String,
    status: i32,
}

impl Run {
    fn summary(&self) -> Value {
        let last = self.stdout.lines().last().expect("monitor output");
        serde_json::from_str(last).expect("summary line")
    }

    fn categories(&self) -> Vec<String> {
        let summary = self.summary();
        let clauses = summary["clauses"].as_array().expect("clauses");
        clauses
            .iter()
            .map(|clause| clause["category"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The exit status FSL FR-285 derives from every final clause category.
    fn expected_status(&self) -> i32 {
        let categories: Vec<MonitorCategory> = self
            .categories()
            .iter()
            .map(|category| MonitorCategory::from_code(category))
            .collect();
        monitor_exit_status(&categories).expect("at least one clause")
    }

    fn whole_log_passed(&self) -> bool {
        let summary = self.summary();
        // The kinds that `log` writes for an access.
        let accesses = self.log.matches(r#""kind":{"integer":"0"}"#).count();
        self.status == 0
            && accesses > 0
            && summary["refused"] == 0
            && summary["records"] == self.log.lines().count()
            && self
                .categories()
                .iter()
                .all(|category| category == "success")
    }
}

/// A repository with one criterion, and a scratch directory outside it.
struct Workflow {
    repo: tempfile::TempDir,
    scratch: tempfile::TempDir,
}

impl Workflow {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        fs::write(repo.path().join("manifest.yaml"), MODULE).unwrap();
        fs::create_dir(repo.path().join("spec")).unwrap();
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).unwrap();
        suite_registry::declare_suites(repo.path(), &["access-log"]);
        let scratch = tempfile::tempdir().unwrap();
        Self { repo, scratch }
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(self.repo.path())
            .env("IX_HOME", self.scratch.path())
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            );
        command
    }

    /// Check the log, and only then run the monitor on it.
    fn monitor(&self, request: &Path, log: &str) -> Result<Run, String> {
        validate_monitor_log(log).map_err(|error| error.to_string())?;
        let input = self.scratch.path().join("records.jsonl");
        fs::write(&input, log).unwrap();
        let output = self
            .command(&required("FSL_BIN"))
            .arg("monitor")
            .arg(request)
            .arg("--input")
            .arg(input)
            .args(["--format", "json"])
            .output()
            .expect("fsl monitor starts");
        Ok(Run {
            log: log.to_owned(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            status: output.status.code().expect("fsl monitor exits"),
        })
    }

    /// Record a run whose exit status agrees with its categories, under the
    /// version the executable prints; return the response and the stored run.
    fn record(&self, run: &Run, timestamp: &str) -> Result<(Value, Value), String> {
        let expected = run.expected_status();
        if run.status != expected {
            return Err(format!("exit status {} is not {expected}", run.status));
        }
        let log = self.scratch.path().join("records.jsonl");
        let results = self.scratch.path().join("summary.json");
        fs::write(&log, &run.log).unwrap();
        fs::write(&results, &run.stdout).unwrap();
        let recorded = self
            .command(&installed_binary::quoin_binary())
            .args(["evidence", "record", "--module", ".", "--json"])
            .args(["--suite", "access-log", "--adapter", "fsl-monitor"])
            .args(["--tool", &tool(), "--discharges", CRITERION])
            .args(["--timestamp", timestamp, "--log"])
            .arg(log)
            .arg("--results")
            .arg(results)
            .output()
            .expect("quoin evidence record starts");
        if !recorded.status.success() {
            return Err(String::from_utf8(recorded.stderr).unwrap());
        }
        let response = json_output(&recorded);
        let path = self
            .repo
            .path()
            .join(response["run_path"].as_str().unwrap());
        let stored = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        Ok((response, stored))
    }

    /// What `dossier assurance --json` says about the one criterion.
    fn assurance(&self) -> Value {
        let output = self
            .command(&required("DOSSIER_BIN"))
            .args(["assurance", "--module", ".", "--claim-type", "FR"])
            .args(["--json", "--no-project-config"])
            .output()
            .expect("dossier assurance starts");
        let criterion = json_output(&output)["claims"][0]["children"][0].clone();
        assert_eq!(criterion["id"], CRITERION);
        criterion
    }

    fn evidence(&self) -> PathBuf {
        self.repo.path().join("spec/evidence")
    }
}

fn json_output(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The exact tool identity: `fsl monitor` and the version `fsl` prints.
fn tool() -> String {
    let output = Command::new(required("FSL_BIN"))
        .arg("--version")
        .output()
        .expect("fsl --version starts");
    let text = String::from_utf8(output.stdout).unwrap();
    let version = text.lines().next().unwrap_or_default();
    assert!(is_canonical_semver(version), "{text}");
    format!("fsl monitor {version}")
}

fn shipped_request() -> PathBuf {
    required("ACCESS_MONITOR_DIR").join("request.json")
}

fn entry(clause: &str, outcome: &str) -> Value {
    json!({
        "symbol": format!("fsl-monitor:{clause}"), "outcome": outcome, "traceIds": [CRITERION]
    })
}

/// FR-055 cases 2 and 1, in that order, in a fresh store. After the failure
/// `dossier` shows the criterion open; it does not name the failed entry.
#[trace("FR-277-AC-1", "FR-277-AC-2", "FR-277-AC-6", "FR-277-AC-7")]
#[test]
fn a_violation_is_kept_unbound_and_a_later_success_supports_the_criterion() {
    let workflow = Workflow::new();
    let failing = workflow.monitor(&shipped_request(), &log("AC")).unwrap();
    assert_eq!(failing.status, 10);
    assert!(!failing.whole_log_passed());
    let (response, failed) = workflow.record(&failing, "2026-12-22T00:00:00Z").unwrap();
    assert_eq!(response["bound"], json!([]));
    assert_eq!(failed["tool"], tool());
    assert_eq!(failed["entries"], json!([entry("AccessIsAudited", "fail")]));

    // An empty mock inspection leaves the run itself as the only open question.
    let inspected = workflow
        .command(&installed_binary::quoin_binary())
        .args(["evidence", "inspect-mocks", "--suite", "access-log"])
        .args(["--timestamp", "2026-12-22T00:00:30Z", "--json"])
        .output()
        .expect("quoin evidence inspect-mocks starts");
    json_output(&inspected);
    let criterion = workflow.assurance();
    assert_eq!(criterion["status"], "open");
    assert_eq!(criterion["evidence"], Value::Null);

    let passing = workflow.monitor(&shipped_request(), &log("AUC")).unwrap();
    assert!(passing.whole_log_passed());
    let (response, passed) = workflow.record(&passing, "2026-12-22T00:01:00Z").unwrap();
    assert_eq!(response["bound"], json!([CRITERION]));
    assert_eq!(passed["entries"], json!([entry("AccessIsAudited", "pass")]));
    let criterion = workflow.assurance();
    assert_eq!(criterion["status"], "supported");
    assert_eq!(
        criterion["evidence"]["suites"],
        json!([{ "suite": "access-log", "at": "2026-12-22T00:01:00Z" }])
    );

    let runs = workflow.evidence().join("runs/access-log");
    let kept: Vec<Value> = fs::read_dir(runs)
        .unwrap()
        .map(|file| serde_json::from_slice(&fs::read(file.unwrap().path()).unwrap()).unwrap())
        .collect();
    assert_eq!(kept.len(), 2);
    assert!(kept.contains(&failed), "the earlier failure is retained");
}

/// FR-055 case 5 exits 0 and is no pass; case 16 reaches a monitor limit.
#[trace("FR-277-AC-3", "FR-277-AC-4", "FR-277-AC-7")]
#[test]
fn pending_and_incomplete_runs_are_recorded_and_are_no_pass() {
    let workflow = Workflow::new();
    let pending = workflow.monitor(&shipped_request(), &log("A")).unwrap();
    assert_eq!(pending.status, 0);
    assert!(!pending.whole_log_passed());
    let (response, stored) = workflow.record(&pending, "2026-12-22T00:00:00Z").unwrap();
    assert_eq!(stored["entries"], json!([]));
    assert_eq!(response["bound"], json!([]));
    let unrepresented = &response["unrepresented"];
    assert_eq!(unrepresented.as_array().map(Vec::len), Some(1));
    assert_eq!(unrepresented[0]["symbol"], "fsl-monitor:AccessIsAudited");
    assert_eq!(unrepresented[0]["state"], "pending");

    let long = log(&format!("{}C", "AU".repeat(50)).repeat(2));
    let incomplete = workflow.monitor(&shipped_request(), &long).unwrap();
    assert_eq!(incomplete.status, 22);
    assert!(!incomplete.whole_log_passed());
    let (response, stored) = workflow
        .record(&incomplete, "2026-12-22T00:01:00Z")
        .unwrap();
    assert_eq!(
        stored["entries"],
        json!([entry("AccessIsAudited", "error")])
    );
    assert_eq!(response["bound"], json!([]));
}

/// A log with a window close, with or without an audit: `fsl` exits 0 with
/// `success`, and `quoin` keeps a skip, binds nothing and exits 1. A log without
/// events: the shipped rule stays `pending`, which binds nothing too.
/// Provenance: PLAT-2609
#[trace("FR-277-AC-9", "FR-277-AC-10")]
#[test]
fn a_log_without_an_access_is_no_pass() {
    let workflow = Workflow::new();
    let empty = workflow.monitor(&shipped_request(), &log("")).unwrap();
    assert_eq!(empty.status, 0);
    assert_eq!(empty.categories(), ["pending"]);
    assert!(!empty.whole_log_passed());
    let (response, stored) = workflow.record(&empty, "2026-12-22T00:00:00Z").unwrap();
    assert_eq!(stored["entries"], json!([]));
    assert_eq!(response["bound"], json!([]));

    for kinds in ["C", "UC"] {
        let workflow = Workflow::new();
        let run = workflow.monitor(&shipped_request(), &log(kinds)).unwrap();
        assert_eq!(run.status, 0, "{kinds:?}");
        assert_eq!(run.categories(), ["success"], "{kinds:?}");
        assert!(!run.whole_log_passed(), "{kinds:?}");
        let error = workflow.record(&run, "2026-12-22T00:00:00Z").unwrap_err();
        assert!(error.contains("nothing observed"), "{kinds:?}: {error}");
        let stored = workflow
            .evidence()
            .join("runs/access-log/2026-12-22T00~3A00~3A00Z.json");
        let stored: Value = serde_json::from_slice(&fs::read(stored).unwrap()).unwrap();
        assert_eq!(
            stored["entries"],
            json!([entry("AccessIsAudited", "skip")]),
            "{kinds:?}"
        );
        let bindings = fs::read(workflow.evidence().join("bindings.json")).unwrap();
        let bindings: Value = serde_json::from_slice(&bindings).unwrap();
        assert_eq!(bindings["bindings"], json!([]), "{kinds:?}");
    }
}

/// FR-055 case 6: the monitor refuses a line, exits 0 and reports `success`.
#[trace("FR-277-AC-5", "FR-277-AC-7")]
#[test]
fn a_run_that_refused_a_line_records_nothing() {
    let workflow = Workflow::new();
    let run = workflow.monitor(&shipped_request(), &log("AXUC")).unwrap();
    assert_eq!(run.status, 0);
    assert_eq!(run.categories(), ["success"]);
    assert!(!run.whole_log_passed());
    let refusal = workflow.record(&run, "2026-12-22T00:00:00Z").unwrap_err();
    assert!(refusal.contains("refused is not 0"), "{refusal}");
    assert!(!workflow.evidence().exists());
}

/// A run whose status disagrees with its categories never reaches `quoin`.
#[trace("FR-277-AC-7")]
#[test]
fn a_status_that_disagrees_with_the_categories_records_nothing() {
    let workflow = Workflow::new();
    let mut run = workflow.monitor(&shipped_request(), &log("AC")).unwrap();
    run.status = 0;
    let refusal = workflow.record(&run, "2026-12-22T00:00:00Z").unwrap_err();
    assert_eq!(refusal, "exit status 0 is not 10");
    assert!(!workflow.evidence().exists());

    run.status = 10;
    workflow.record(&run, "2026-12-22T00:00:00Z").unwrap();
    assert!(workflow.evidence().exists());
}

/// FR-055 case 15: the monitor would write the checkpoint file beside the
/// request if it ran.
#[trace("FR-277-AC-7")]
#[test]
fn a_control_line_is_refused_before_the_monitor_runs() {
    let workflow = Workflow::new();
    let scratch = workflow.scratch.path();
    for name in ["access_logging.fsl", "request.json"] {
        fs::copy(
            required("ACCESS_MONITOR_DIR").join(name),
            scratch.join(name),
        )
        .unwrap();
    }
    let checkpoint = log("AUC").replace(
        "{\"end\":true}",
        "{\"checkpoint\":\"rel.json\"}\n{\"end\":true}",
    );
    let refusal = workflow
        .monitor(&scratch.join("request.json"), &checkpoint)
        .err()
        .expect("case 15 is refused");
    assert!(refusal.contains("\"checkpoint\""), "{refusal}");
    assert!(!scratch.join("rel.json").exists());
    assert!(!workflow.evidence().exists());
}

/// FR-055 case 19: the monitor alone reports `success` and exits 0, because the
/// rule does not watch `Health`.
#[trace("FR-277-AC-5", "FR-277-AC-7")]
#[test]
fn an_unknown_category_is_refused_before_the_monitor_runs() {
    let workflow = Workflow::new();
    let refusal = workflow
        .monitor(&shipped_request(), &log("HC"))
        .err()
        .expect("case 19 is refused");
    assert!(
        refusal.contains("line 1 classification \"Health\""),
        "{refusal}"
    );
    assert!(!workflow.scratch.path().join("records.jsonl").exists());
    assert!(!workflow.evidence().exists());
}

/// The shipped rule and one more clause over one log: a pass and a failure.
#[trace("FR-277-AC-7", "FR-277-AC-8")]
#[test]
fn a_mixed_run_keeps_both_clauses_and_is_no_whole_log_pass() {
    let workflow = Workflow::new();
    let shipped = required("ACCESS_MONITOR_DIR");
    let rule = fs::read_to_string(shipped.join("access_logging.fsl")).unwrap();
    let mut request: Value = serde_json::from_slice(&fs::read(shipped_request()).unwrap()).unwrap();
    request["request"]["clauses"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "NoWatchedAccess" }));
    let mixed = workflow.scratch.path().join("request.json");
    fs::write(&mixed, request.to_string()).unwrap();
    fs::write(
        workflow.scratch.path().join("access_logging.fsl"),
        rule + MIXED_CLAUSE,
    )
    .unwrap();

    let run = workflow.monitor(&mixed, &log("AUC")).unwrap();
    assert_eq!(run.categories(), ["success", "violation"]);
    assert_eq!(run.status, 10);
    assert!(!run.whole_log_passed());
    let (_, stored) = workflow.record(&run, "2026-12-22T00:00:00Z").unwrap();
    assert_eq!(
        stored["entries"],
        json!([
            entry("AccessIsAudited", "pass"),
            entry("NoWatchedAccess", "fail")
        ])
    );
}

/// The verdict that `fsl monitor` gives on a window now, as the examples
/// record it.
fn verdict_now(request: &Path, window: &Window<'_>) -> Verdict {
    let mut child = Command::new(required("FSL_BIN"))
        .arg("monitor")
        .arg(request)
        .args(["--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("fsl monitor starts");
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(window.log().as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let output = String::from_utf8(output.stdout).unwrap();
    let clauses = read_monitor_summary(&output, window.log_lines()).expect("a summary");
    let [clause] = clauses.as_slice() else {
        panic!("one clause");
    };
    match clause.category {
        MonitorCategory::Success => Verdict::Holds,
        MonitorCategory::Violation => Verdict::Violated {
            // The log holds the events of the window, the close and an end line.
            event_sequence: clause.position.map(|position| {
                let events = u64::try_from(window.log_lines()).unwrap() - 2;
                window.sequence() - events + position
            }),
        },
        _ => Verdict::Undecided,
    }
}

fn plan(example: &Example) -> Plan {
    let moment = |text| Moment::parse(text).expect("a real time");
    Plan {
        record: Record::access(),
        watches: watches(RULE, "AccessIsAudited")
            .expect("a well-formed line")
            .expect("a line for the clause"),
        source: example.source.to_owned(),
        asked: example.asked.map(|(start, end)| Period {
            start: moment(start),
            end: moment(end),
        }),
        join: false,
        limits: Limits::default(),
    }
}

/// The verdicts that every other test takes as recorded are those of the
/// monitor, and the command comes to the same outcome with it.
#[trace("FR-280-AC-3")]
#[test]
fn the_recorded_verdicts_of_the_example_streams_are_those_of_the_monitor() {
    assert_eq!(tool(), format!("fsl monitor {FSL_VERSION}"));
    let contracts = Contracts::load().unwrap();
    let mut windows = 0;
    for example in EXAMPLES {
        let workflow = Workflow::new();
        let request = workflow.scratch.path().join("request.json");
        fs::write(&request, REQUEST).unwrap();
        fs::write(workflow.scratch.path().join("access_logging.fsl"), RULE).unwrap();
        let mut session = Session::new(&contracts, plan(example));
        let mut found = Vec::new();
        for line in example.stream.lines() {
            session.line(Line::Bytes(line.as_bytes()), &mut |window| {
                found.push((window.sequence(), verdict_now(&request, window)));
                Judgement::Undecided(None)
            });
        }
        let recorded: Vec<(u64, Verdict)> = example
            .verdicts
            .iter()
            .map(|entry| (entry.window_sequence, entry.verdict))
            .collect();
        assert_eq!(found, recorded, "{}", example.name);
        windows += found.len();

        let input = workflow.scratch.path().join("events.jsonl");
        fs::write(&input, example.stream).unwrap();
        let mut command = workflow.command(&installed_binary::quoin_binary());
        command
            .args(["evidence", "monitor", "--module", ".", "--json"])
            .args(["--suite", "access-log", "--source", example.source])
            .args(["--discharges", CRITERION, "--request"])
            .arg(&request)
            .arg("--fsl")
            .arg(required("FSL_BIN"))
            .arg("--input")
            .arg(input);
        if let Some((from, to)) = example.asked {
            command.args(["--from", from, "--to", to]);
        }
        let output = command.output().expect("quoin evidence monitor starts");
        let error = String::from_utf8_lossy(&output.stderr);
        let shown: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}: {error}", example.name));
        assert_eq!(
            shown["document"]["outcome"], example.expected.outcome,
            "{}",
            example.name
        );
        let positions: Vec<Value> = example
            .expected
            .violations
            .iter()
            .map(|(window, event)| json!({ "window_sequence": window, "event_sequence": event }))
            .collect();
        assert_eq!(
            shown["document"]["violations"]["positions"],
            json!(positions),
            "{}",
            example.name
        );
    }
    assert!(windows > 0);
}
