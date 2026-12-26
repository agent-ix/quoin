// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A repository with one criterion, and a stand-in for `fsl`.
//!
//! The stand-in evaluates no rule. It counts the lines of its input and says
//! what the test tells it to say, for each run in turn.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::time::{Duration, Instant};

use agent_ix_monitoring_contracts::{
    EXAMPLES, Example, READING_REQUEST, READING_RULE, REQUEST, RULE, SINK_EXAMPLES, SinkExample,
    Verdict,
};
use quoin_test_support::write_script;
use serde_json::Value;

pub(crate) const CRITERION: &str = "FR-001-AC-1";
pub(crate) const WARD: &str = "WARD";

pub(crate) const MODULE: &str = r"name: quoin-cli-monitoring-fixture
version: 0.1.0
description: Synthetic module for monitoring session tests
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
/// No source test names the criterion.
pub(crate) const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Audit controls\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | Every watched access is audited. |  |\n";

/// Runs `step-<n>` on its n-th run. `say` prints a summary over the lines read.
const FSL: &str = r#"#!/bin/sh
here='@HERE@'
if [ "$1" = --version ]; then cat "$here/version"; exit 0; fi
input=$(cat; echo .)
records=$(($(printf '%s' "$input" | wc -l)))
say() {
  settled=false; basis=closed-scope; settlement='{"step":"0","trigger":"finish"}'
  if [ -n "$3" ]; then
    settled=true
    settlement='{"step":"0","trigger":"decided","basis":"open-scope","horizon":"now","position":"'"$3"'"}'
  fi
  printf '{"format":"filament.monitor-summary/1","clauses":[{"clause":"@CLAUSE@","settled":%s,"category":"%s","basis":"%s","disposition":{"category":"%s","stage":"evaluate"},"settlement":%s}],"records":%s,"refused":0}\n' "$settled" "$1" "$basis" "$1" "$settlement" "$records"
  exit "$2"
}
echo run >> "$here/calls"
n=$(($(wc -l < "$here/calls")))
[ -f "$here/step-$n" ] || exit 99
. "$here/step-$n"
"#;

pub(crate) const HOLDS: &str = "say success 0";

pub(crate) fn example(name: &str) -> &'static Example {
    EXAMPLES
        .iter()
        .find(|example| example.name == name)
        .unwrap_or_else(|| panic!("no example {name}"))
}

pub(crate) fn sink_example(name: &str) -> &'static SinkExample {
    SINK_EXAMPLES
        .iter()
        .find(|sink| sink.example.name == name)
        .unwrap_or_else(|| panic!("no example {name}"))
}

/// The arguments of a session over the example streams of sink events.
pub(crate) const SINKS: [(&str, &str); 2] = [("--record", "sink-write"), ("--source", "ward-app")];

/// The arguments of a session over streams of readings.
pub(crate) const READINGS: [(&str, &str); 2] =
    [("--record", "reading"), ("--source", "cold-store-2")];

/// One thing that a source of readings sends, or loses.
#[derive(Clone, Copy)]
pub(crate) enum Sent {
    /// A reading with this temperature and alarm.
    Reading(i64, bool),
    Close,
    Fault(&'static str),
    /// An event that uses its number and does not arrive.
    Lost(&'static Sent),
}

/// A stream of readings whose numbers begin at `first`, one minute between events,
/// from `first` minutes after 08:00 on.
pub(crate) fn readings(first: u64, sent: &[Sent]) -> String {
    let time = |minute: u64| format!("2026-03-02T{:02}:{:02}:00Z", 8 + minute / 60, minute % 60);
    let (mut opened, mut events) = (time(first - 1), 0);
    let mut lines = String::new();
    for (number, sent) in (first..).zip(sent) {
        let (sent, is_lost) = match sent {
            Sent::Lost(sent) => (**sent, true),
            sent => (*sent, false),
        };
        let mut event = serde_json::json!({
            "schema": "numbered-reading-event/v1",
            "source": "cold-store-2",
            "sequence": number,
            "time": time(number),
        });
        let sample = |kind: &str, temperature: i64, alarm: bool| {
            serde_json::json!({ "sample": {
                "kind": { "integer": kind },
                "temperature_c": { "integer": temperature.to_string() },
                "alarm": { "boolean": alarm },
            }})
        };
        match sent {
            Sent::Reading(temperature, alarm) => {
                event["observation"] = sample("1", temperature, alarm);
                events += 1;
            }
            Sent::Close => {
                event["observation"] = sample("0", 0, false);
                event["window"] = serde_json::json!({
                    "opened": opened, "events": events, "readings": events,
                });
                opened = time(number);
                events = 0;
            }
            Sent::Fault(cause) => {
                event["observation"] =
                    serde_json::json!({ "sample": { "kind": { "integer": "2" } } });
                event["fault"] = serde_json::json!({ "cause": cause });
            }
            Sent::Lost(_) => unreachable!("one loss at a time"),
        }
        if !is_lost {
            lines.push_str(&event.to_string());
            lines.push('\n');
        }
    }
    lines
}

/// The first `count` lines of a stream, and the rest.
pub(crate) fn split(stream: &str, count: usize) -> (String, String) {
    let lines: Vec<&str> = stream.split_inclusive('\n').collect();
    let (first, rest) = lines.split_at(count);
    (first.concat(), rest.concat())
}

/// What the stand-in says so that each window gets its recorded verdict.
pub(crate) fn steps(example: &Example) -> Vec<String> {
    example
        .verdicts
        .iter()
        .map(|entry| match entry.verdict {
            Verdict::Holds => HOLDS.to_owned(),
            Verdict::Undecided => "say pending 0".to_owned(),
            // A summary that states a refused line.
            Verdict::Refused => r#"say success 0 | sed 's/"refused":0/"refused":1/'"#.to_owned(),
            Verdict::Violated {
                event_sequence: None,
            } => "say violation 10".to_owned(),
            Verdict::Violated {
                event_sequence: Some(event),
            } => format!(
                "say violation 10 {}",
                position(example.stream, entry.window_sequence, event)
            ),
        })
        .collect()
}

/// The place of an event in its window: its distance from the first event that
/// the close counts.
fn position(stream: &str, window: u64, event: u64) -> u64 {
    let close: Value = stream
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["sequence"] == window && line["window"].is_object())
        .expect("the window close");
    event - (window - close["window"]["events"].as_u64().expect("a count"))
}

pub(crate) struct Site {
    pub(crate) repo: tempfile::TempDir,
    pub(crate) home: tempfile::TempDir,
    /// The stand-in and what it is told, the rule and the request.
    pub(crate) tools: tempfile::TempDir,
}

impl Site {
    pub(crate) fn new() -> Self {
        Self::under("access_logging.fsl", RULE, REQUEST)
    }

    /// A site for streams of readings, with the shipped rule about a cold store.
    pub(crate) fn for_readings() -> Self {
        Self::under("rule.fsl", READING_RULE, READING_REQUEST)
    }

    /// A site for the example streams of sink events, with the rule of one.
    pub(crate) fn for_sinks(sink: &SinkExample) -> Self {
        Self::under("rule.fsl", sink.rule, sink.request)
    }

    fn under(rule_file: &str, rule: &str, request: &str) -> Self {
        let site = Self {
            repo: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
            tools: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(site.repo.path().join("spec")).unwrap();
        fs::create_dir(site.home.path().join("tmp")).unwrap();
        fs::write(site.repo.path().join("manifest.yaml"), MODULE).unwrap();
        fs::write(site.repo.path().join("spec/FR-001.md"), SPEC).unwrap();
        crate::suite_registry::declare_suites(site.repo.path(), &[WARD, "TESTS", "LAB", "SUITE-9"]);
        fs::write(site.tool(rule_file), rule).unwrap();
        fs::write(site.tool("request.json"), request).unwrap();
        fs::write(site.tool("version"), "0.3.1\n").unwrap();
        let here = site.tools.path().to_str().unwrap();
        let request: Value = serde_json::from_str(request).unwrap();
        let clause = request["request"]["clauses"][0]["name"].as_str().unwrap();
        let script = FSL.replace("@HERE@", here).replace("@CLAUSE@", clause);
        write_script(&site.tool("fsl"), script.as_bytes()).unwrap();
        site
    }

    pub(crate) fn tool(&self, name: &str) -> PathBuf {
        self.tools.path().join(name)
    }

    pub(crate) fn evidence(&self) -> PathBuf {
        self.repo.path().join("spec/evidence")
    }

    /// What the stand-in does on each run from now on.
    pub(crate) fn tell(&self, steps: &[impl AsRef<str>]) {
        let _ = fs::remove_file(self.tool("calls"));
        for (index, step) in steps.iter().enumerate() {
            fs::write(self.tool(&format!("step-{}", index + 1)), step.as_ref()).unwrap();
        }
        let _ = fs::remove_file(self.tool(&format!("step-{}", steps.len() + 1)));
    }

    /// The runs on a window since then.
    pub(crate) fn calls(&self) -> usize {
        fs::read_to_string(self.tool("calls")).map_or(0, |calls| calls.lines().count())
    }

    pub(crate) fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(arguments)
            .current_dir(self.repo.path())
            .env("IX_HOME", self.home.path())
            .env("TMPDIR", self.home.path().join("tmp"))
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.repo.path().parent().unwrap(),
            );
        command
    }

    pub(crate) fn quoin(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().unwrap()
    }

    /// `quoin evidence monitor` with the arguments that a session needs, of
    /// which `extra` can replace each.
    pub(crate) fn monitor(&self, extra: &[(&str, &str)]) -> Command {
        let path = |name: &str| self.tool(name).to_str().unwrap().to_owned();
        let mut given: BTreeMap<&str, String> = BTreeMap::from([
            ("--suite", WARD.to_owned()),
            ("--source", "ward-records".to_owned()),
            ("--discharges", CRITERION.to_owned()),
            ("--request", path("request.json")),
            ("--fsl", path("fsl")),
            ("--module", ".".to_owned()),
        ]);
        for (name, value) in extra {
            given.insert(name, (*value).to_owned());
        }
        let mut arguments = vec!["evidence", "monitor"];
        for (name, value) in &given {
            arguments.push(name);
            // A flag has no value.
            arguments.extend(Some(value.as_str()).filter(|value| !value.is_empty()));
        }
        self.command(&arguments)
    }

    /// A session on a file with this text.
    pub(crate) fn session(&self, stream: &str, extra: &[(&str, &str)]) -> Session {
        let input = self.home.path().join("events.jsonl");
        fs::write(&input, stream).unwrap();
        let mut all = vec![("--input", input.to_str().unwrap())];
        all.extend(extra);
        self.finished(&self.monitor(&all).output().unwrap())
    }

    /// A session on stdin that is still open.
    pub(crate) fn live(&self, extra: &[(&str, &str)]) -> Live {
        let mut child = self
            .monitor(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Live {
            stdin: child.stdin.take(),
            child,
        }
    }

    pub(crate) fn finished(&self, output: &Output) -> Session {
        let runs = files(&self.evidence().join("runs").join(WARD));
        let newest = runs.last().map(|run| {
            let name = run.file_name().unwrap();
            let document = self
                .evidence()
                .join("analysis-reports")
                .join(WARD)
                .join(name);
            (run.clone(), document)
        });
        Session {
            status: output.status.code(),
            stdout: String::from_utf8(output.stdout.clone()).unwrap(),
            stderr: String::from_utf8(output.stderr.clone()).unwrap(),
            files: newest,
        }
    }
}

/// Every file below a directory, sorted.
pub(crate) fn files(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![directory.to_owned()];
    while let Some(directory) = open.pop() {
        for entry in fs::read_dir(directory).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

pub(crate) fn json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// A command that has ended, with the newest session of the store.
pub(crate) struct Session {
    pub(crate) status: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    /// The run and the document.
    pub(crate) files: Option<(PathBuf, PathBuf)>,
}

impl Session {
    pub(crate) fn run(&self) -> Value {
        json(&self.files.as_ref().expect("a run").0)
    }

    pub(crate) fn document(&self) -> Value {
        let (_, document) = self
            .files
            .as_ref()
            .unwrap_or_else(|| panic!("nothing recorded: {}{}", self.stdout, self.stderr));
        json(document)
    }

    /// The outcome and the reasons.
    pub(crate) fn found(&self) -> (String, Vec<String>) {
        let document = self.document();
        let reasons = document["reasons"].as_array().unwrap();
        (
            document["outcome"].as_str().unwrap().to_owned(),
            reasons
                .iter()
                .map(|reason| reason.as_str().unwrap().to_owned())
                .collect(),
        )
    }

    #[track_caller]
    pub(crate) fn assert_found(&self, outcome: &str, reasons: &[&str]) {
        let reasons = reasons.iter().map(|reason| (*reason).to_owned()).collect();
        assert_eq!(
            self.found(),
            (outcome.to_owned(), reasons),
            "{}",
            self.stdout
        );
        let expected = i32::from(outcome != "pass");
        assert_eq!(self.status, Some(expected), "{}", self.stderr);
    }

    /// It is complete, and the rule had nothing to check.
    #[track_caller]
    #[cfg(feature = "fsl-monitor-integration")]
    pub(crate) fn assert_unwatched(&self) {
        assert_eq!(self.found(), ("pass".to_owned(), Vec::new()));
        assert_eq!(self.status, Some(1), "{}", self.stderr);
        let words = "the rule had nothing to check";
        assert!(self.stdout.contains(words), "{}", self.stdout);
    }
}

/// A session whose stream is open.
pub(crate) struct Live {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl Live {
    pub(crate) fn send(&mut self, text: &str) {
        let stdin = self.stdin.as_mut().expect("an open stream");
        stdin.write_all(text.as_bytes()).unwrap();
        stdin.flush().unwrap();
    }

    #[cfg(unix)]
    pub(crate) fn signal(&self, signal: rustix::process::Signal) {
        let pid = i32::try_from(self.child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .unwrap();
        rustix::process::kill_process(pid, signal).unwrap();
    }

    /// Close the stream and wait for the end.
    pub(crate) fn close(mut self, site: &Site) -> Session {
        drop(self.stdin.take());
        self.wait(site)
    }

    /// Wait for the end with the stream open.
    pub(crate) fn wait(self, site: &Site) -> Session {
        let Self { child, stdin } = self;
        // `wait_with_output` closes only a stdin that the child still holds.
        let output = child.wait_with_output().unwrap();
        drop(stdin);
        site.finished(&output)
    }

    /// The first line on stderr, while the command is running.
    pub(crate) fn first_words(&mut self) -> String {
        let mut stderr = BufReader::new(self.child.stderr.take().unwrap());
        let mut line = String::new();
        stderr.read_line(&mut line).unwrap();
        assert!(self.child.try_wait().unwrap().is_none(), "it has ended");
        // Keep the pipe open, so that a later line does not fail.
        std::thread::spawn(move || stderr.read_to_end(&mut Vec::new()));
        line
    }
}

/// Wait until something is so.
#[track_caller]
pub(crate) fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < Duration::from_secs(30), "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
