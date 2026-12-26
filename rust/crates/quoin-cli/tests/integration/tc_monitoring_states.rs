// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What `quoin evidence audit` and `quoin matrix` say of a store with
//! monitoring sessions, over a repository with signed commits (FR-280).
//!
//! The state itself is tested exhaustively in `quoin-evidence`. These are the
//! named sequences that show that both commands follow it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use agent_ix_monitoring_contracts::RESULTS_VALID;
use ix_trace_rs::trace;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_test_support::write_script;
use serde_json::{Value, json};

use crate::monitoring_events::{first_version, placed};
use crate::monitoring_support::{CRITERION, SPEC, Site, WARD, files, json};
use crate::tc_2512_recorded_failures::ACCESS_LOG;

const LAB: &str = "LAB";
const TESTS: &str = "TESTS";
const SIGNED: &str = "owner: close";

const HEALTHY: (&str, &str) = ("healthy", "bound");
const OPEN: (&str, &str) = ("stale-evidence failed-run", "stale");
const NOT_ACCEPTED: (&str, &str) = ("stale-evidence missing-run", "stale");
const NO_PASS: (&str, &str) = ("vacuous-evidence", "suspect");
/// The matrix says this of every criterion while the store binds none.
const UNBOUND: (&str, &str) = ("undischarged", "no run evidence");

/// Finds a valid owner signature on the commits whose subject starts with
/// `owner`.
const VERIFIER: &str = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi
rev=$(sed -n 's/.*"revision":"\([0-9a-f]*\)".*/\1/p')
case "$(git -C '@REPO@' log -1 --format=%s "$rev")" in
owner*) status=signed_valid;;
*) status=unsigned;;
esac
printf '{"protocol":"engineering-assurance.signature-verify-result/v1","kind":"commit","status":"%s","verified_commit_id":"%s","signer":{"mapping":"mapped","principal":"owner@example.invalid"}}\n' "$status" "$rev"
"#;

fn at(day: u8) -> String {
    format!("2026-03-{day:02}T00:00:00Z")
}

fn recorded(day: u8) -> String {
    format!("2026-03-{day:02}T12:00:00.000Z")
}

fn result(name: &str, days: (u8, u8)) -> Value {
    let (_, text) = RESULTS_VALID
        .iter()
        .find(|(valid, _)| *valid == name)
        .unwrap_or_else(|| panic!("no result {name}"));
    let mut result: Value = serde_json::from_str(text).unwrap();
    result["period"] = json!({ "start": at(days.0), "end": at(days.1) });
    result["covered_until"] = json!(at(days.1));
    placed(result, CRITERION)
}

fn unchanged(_: &mut Value) {}

/// Its rule had nothing to check.
fn unwatched(result: &mut Value) {
    result["watched"] = json!({ "count": 0, "unclassified": 0 });
}

fn new_rule(result: &mut Value) {
    result["rule"]["digest"] = json!(format!("sha256:{}", "7".repeat(64)));
}

fn new_rule_stated(result: &mut Value) {
    result["replaces_rule"] = json!([result["rule"]["digest"]]);
    new_rule(result);
}

struct Store {
    site: Site,
}

impl Store {
    fn new() -> Self {
        Self::over(Site::new())
    }

    fn over(site: Site) -> Self {
        let store = Self { site };
        let site = &store.site;
        let repo = site.repo.path().to_str().unwrap();
        write_script(
            &site.tool("engineering-assurance"),
            VERIFIER.replace("@REPO@", repo).as_bytes(),
        )
        .unwrap();
        fs::write(site.tool("allowed_signers"), "fixture\n").unwrap();
        store.git(&["init", "-q"]);
        store.git(&["config", "user.name", "monitoring test"]);
        store.git(&["config", "user.email", "m@example.invalid"]);
        store.git(&["config", "commit.gpgsign", "false"]);
        store.commit("begin");
        store
    }

    fn git(&self, arguments: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.site.repo.path())
            .args(arguments)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arguments:?}: {error}");
    }

    fn head(&self) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.site.repo.path())
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, subject: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", subject]);
    }

    fn record(&self, suite: &str, day: u8, adapter: &str, results: &str, extra: &[&str]) {
        self.record_about(CRITERION, (suite, day), adapter, results, extra);
    }

    fn record_about(
        &self,
        criterion: &str,
        (suite, day): (&str, u8),
        adapter: &str,
        results: &str,
        extra: &[&str],
    ) {
        let tool = (
            adapter,
            if adapter == "junit" {
                "junit 1.0.0"
            } else {
                "fsl monitor 0.3.1"
            },
        );
        self.store_run(criterion, (suite, day), tool, results, extra);
        self.inspect(suite, day);
    }

    /// Record without an inspection for mocks.
    fn store_run(
        &self,
        criterion: &str,
        (suite, day): (&str, u8),
        (adapter, tool): (&str, &str),
        results: &str,
        extra: &[&str],
    ) {
        let path = self.site.home.path().join("results");
        fs::write(&path, results).unwrap();
        let timestamp = recorded(day);
        let mut arguments = vec![
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            suite,
            "--adapter",
            adapter,
            "--tool",
            tool,
        ];
        if adapter == "fsl-monitor-session" {
            arguments.extend(["--discharges", criterion]);
        }
        arguments.extend([
            "--timestamp",
            &timestamp,
            "--results",
            path.to_str().unwrap(),
        ]);
        arguments.extend(extra);
        let output = self.site.quoin(&arguments);
        assert!(
            self.run(suite, day).is_file(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Inspect the newest run of a suite for mocks.
    fn inspect(&self, suite: &str, day: u8) -> Value {
        let output = self.site.quoin(&[
            "evidence",
            "inspect-mocks",
            "--suite",
            suite,
            "--timestamp",
            &recorded(day),
            "--json",
        ]);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{error}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Record a session with a shipped result about these days.
    fn session(&self, suite: &str, name: &str, days: (u8, u8), day: u8) -> &Self {
        let result = result(name, days).to_string();
        self.record(suite, day, "fsl-monitor-session", &result, &[]);
        self
    }

    /// Record a pass over the day before `day` whose six events have the numbers from
    /// `first` on.
    fn numbered(&self, day: u8, first: u64, change: impl FnOnce(&mut Value)) -> &Self {
        let mut result = result("pass", (day - 1, day));
        let (start, end) = (at(day - 1), at(day));
        result["span"] = json!({
            "first_sequence": first, "last_sequence": first + 5, "opened": start, "closed": end,
        });
        result["watched"]["first"] = json!(start);
        change(&mut result);
        self.record(WARD, day, "fsl-monitor-session", &result.to_string(), &[]);
        self
    }

    /// Make run and document of a session name another criterion, with the digest that
    /// belongs to it.
    fn rename(&self, suite: &str, day: u8, criterion: &str) {
        let mut document = json(&self.document(suite, day));
        document["criterion"] = json!(criterion);
        let document = document.to_string();
        fs::write(self.document(suite, day), &document).unwrap();
        let mut run = json(&self.run(suite, day));
        let entry = &mut run["entries"][0];
        entry["traceIds"] = json!([criterion]);
        let digest = quoin_store::attachment::sha256_hex(document.as_bytes());
        entry["config"]["session_digest"] = json!(digest);
        fs::write(self.run(suite, day), run.to_string()).unwrap();
    }

    /// Record a run of an ordinary suite that passes.
    fn passing_test(&self, day: u8) -> &Self {
        self.passing_run(TESTS, day)
    }

    fn passing_run(&self, suite: &str, day: u8) -> &Self {
        fs::create_dir_all(self.site.repo.path().join("tests")).unwrap();
        fs::write(
            self.site.repo.path().join("tests/monitoring_pass.rs"),
            "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn monitoring_pass() {}\n",
        )
        .unwrap();
        let results = r#"<testsuite><testcase classname="" name="monitoring_pass"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase></testsuite>"#;
        self.record(suite, day, "junit", results, &[]);
        self
    }

    fn file(&self, family: &str, suite: &str, day: u8) -> PathBuf {
        let file = record_path(family, &SuiteId::new(suite), &recorded(day));
        self.site.evidence().join(file)
    }

    fn run(&self, suite: &str, day: u8) -> PathBuf {
        self.file(RUNS_DIR, suite, day)
    }

    fn document(&self, suite: &str, day: u8) -> PathBuf {
        self.file(ANALYSIS_REPORTS_DIR, suite, day)
    }

    /// Both files of these sessions.
    fn pairs(&self, suite: &str, days: &[u8]) -> Vec<PathBuf> {
        days.iter()
            .flat_map(|day| [self.run(suite, *day), self.document(suite, *day)])
            .collect()
    }

    /// Commit what there is, then an attestation of these files.
    fn attest(&self, material: &[PathBuf], subject: &str) -> &Self {
        let note = "The audit entry was written late.";
        self.attest_as("close.json", note, material, subject)
    }

    fn attest_as(&self, file: &str, note: &str, material: &[PathBuf], subject: &str) -> &Self {
        self.commit("record");
        let material: Vec<&str> = material
            .iter()
            .map(|file| file.strip_prefix(self.site.repo.path()).unwrap())
            .map(|file| file.to_str().unwrap())
            .collect();
        let attestation = json!({
            "protocol": "quoin.inspection-attestation/v1",
            "targets": [{
                "target": {
                    "source": "s", "document": "spec/FR-001.md", "id": CRITERION,
                    "origin": "criterion",
                },
                "material": material,
                "questions": [{
                    "id": "Q1", "text": "Why can it be closed?", "finding": "pass",
                    "note": note,
                }],
            }],
            "procedure": "read",
            "recording_tool": { "name": "recorder", "version": "1.0" },
            "ci_not_applicable_reason": "requires-human-judgement",
        });
        let directory = self.site.evidence().join("inspections");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join(file), attestation.to_string()).unwrap();
        self.commit(subject);
        self
    }

    /// Commit what there is, then remove these files in a commit that nobody
    /// signed.
    fn remove(&self, files: &[PathBuf]) {
        self.commit("record");
        for file in files {
            fs::remove_file(file).unwrap();
        }
        self.commit("remove");
    }

    /// Change the bindings by hand.
    fn rebind(&self, change: impl FnOnce(&mut Vec<Value>)) {
        let path = self.site.evidence().join("bindings.json");
        let mut graph: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(graph["bindings"].as_array_mut().unwrap());
        fs::write(&path, graph.to_string()).unwrap();
    }

    /// Take the bindings to a suite out by hand.
    fn unbind(&self, suite: &str) {
        self.rebind(|bindings| bindings.retain(|binding| binding["suite"] != suite));
    }

    fn read(&self, command: &[&str]) -> Output {
        let path = |name: &str| self.site.tool(name).to_str().unwrap().to_owned();
        let (verifier, signers) = (path("engineering-assurance"), path("allowed_signers"));
        let mut arguments = command.to_vec();
        arguments.extend(["--module", ".", "--engineering-assurance", &verifier]);
        arguments.extend(["--allowed-signers", &signers]);
        self.site.quoin(&arguments)
    }

    fn json(&self, command: &[&str]) -> Value {
        let output = self.read(&[command, &["--json"]].concat());
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)))
    }

    fn audit(&self) -> Value {
        self.json(&["evidence", "audit"])
    }

    fn text(&self) -> String {
        String::from_utf8(self.read(&["evidence", "audit"]).stdout).unwrap()
    }

    /// What the audit and the matrix say of the criterion.
    fn judged(&self) -> (String, String) {
        let audit = self.audit();
        let is_healthy = audit["healthy"] == json!([CRITERION]);
        let findings: Vec<String> = audit["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| {
                let cause = finding["cause"].as_str().unwrap_or_default();
                format!("{} {cause}", finding["kind"].as_str().unwrap())
                    .trim()
                    .to_owned()
            })
            .collect();
        assert_eq!(is_healthy, findings.is_empty(), "{audit}");
        let said = if is_healthy {
            "healthy".to_owned()
        } else {
            findings.join(", ")
        };
        let matrix = self.json(&["matrix"]);
        let criterion = &matrix["requirements"][0]["criteria"][0];
        assert_eq!(criterion["id"], CRITERION);
        (
            said,
            criterion["evidence_status"].as_str().unwrap().to_owned(),
        )
    }

    #[track_caller]
    fn assert_judged(&self, case: &str, expected: (&str, &str)) {
        let (audit, matrix) = self.judged();
        assert_eq!((audit.as_str(), matrix.as_str()), expected, "{case}");
    }

    /// The summary of the one finding.
    fn finding(&self) -> String {
        let audit = self.audit();
        let findings = audit["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1, "{audit}");
        findings[0]["summary"].as_str().unwrap().to_owned()
    }

    /// Both commands stop and say this.
    #[track_caller]
    fn assert_stops(&self, words: &[&str]) {
        for command in [&["evidence", "audit"][..], &["matrix"]] {
            let output = self.read(command);
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{command:?} goes on");
            for part in words {
                assert!(
                    error.contains(part),
                    "{command:?}: {part} is not in {error}"
                );
            }
        }
    }
}

/// One sequence and what both commands have to say after it.
type Case = (&'static str, fn(&Store), (&'static str, &'static str));

#[allow(clippy::too_many_lines, reason = "a table of sequences")]
#[trace(
    "FR-280-AC-18",
    "FR-280-AC-19",
    "FR-280-AC-20",
    "FR-280-AC-23",
    "FR-280-AC-25",
    "FR-280-AC-26",
    "FR-280-AC-29",
    "FR-280-AC-49",
    "FR-280-AC-51",
    "FR-280-AC-53",
    "FR-032-AC-51",
    "FR-032-AC-53",
    "FR-030-AC-46",
    "FR-030-AC-52",
    "FR-115-AC-26"
)]
#[test]
fn tc_1555_140_the_audit_and_the_matrix_follow_the_state_of_the_sessions() {
    let cases: [Case; 32] = [
        (
            "a pass",
            |store| {
                store.session(WARD, "pass", (1, 2), 2);
            },
            HEALTHY,
        ),
        (
            "a later pass does not close a violation",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
            },
            OPEN,
        ),
        (
            "neither does one in another suite",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(LAB, "pass", (2, 3), 3);
            },
            OPEN,
        ),
        (
            "a violation alone",
            |store| {
                store.session(WARD, "violation", (1, 2), 2);
            },
            UNBOUND,
        ),
        (
            "a closed violation with a later pass",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                store.attest(&store.pairs(WARD, &[2]), SIGNED);
            },
            HEALTHY,
        ),
        (
            "one closed before the later pass",
            |store| {
                store.session(WARD, "violation", (1, 2), 2);
                store.attest(&store.pairs(WARD, &[2]), SIGNED);
                store.session(WARD, "pass", (2, 3), 3);
            },
            HEALTHY,
        ),
        (
            "a closed violation without a later pass",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "violation", (2, 3), 3);
                store.attest(&store.pairs(WARD, &[3]), SIGNED);
            },
            NO_PASS,
        ),
        (
            "a closed violation with a pass of the same period",
            |store| {
                store
                    .session(WARD, "violation", (1, 3), 3)
                    .session(WARD, "pass", (1, 3), 4);
                store.attest(&store.pairs(WARD, &[3]), SIGNED);
            },
            NO_PASS,
        ),
        (
            "a closed violation with a pass in another suite only",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(LAB, "pass", (2, 3), 3);
                store.attest(&store.pairs(WARD, &[2]), SIGNED);
            },
            NO_PASS,
        ),
        (
            "a closing that nobody signed",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                store.attest(&store.pairs(WARD, &[2]), "close");
            },
            OPEN,
        ),
        (
            "a closing that lists the run alone",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                store.attest(&[store.run(WARD, 2)], SIGNED);
            },
            OPEN,
        ),
        (
            "the run alone when the document was missing",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                fs::remove_file(store.document(WARD, 2)).unwrap();
                store.attest(&[store.run(WARD, 2)], SIGNED);
            },
            // Nobody can tell what the pass follows.
            NO_PASS,
        ),
        (
            "a document that was removed after the closing",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                store.attest(&store.pairs(WARD, &[2]), SIGNED);
                store.remove(&[store.document(WARD, 2)]);
            },
            OPEN,
        ),
        (
            "a run that was listed alone while its document was there",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                store.attest(&[store.run(WARD, 2)], SIGNED);
                store.remove(&[store.document(WARD, 2)]);
            },
            OPEN,
        ),
        (
            "a newer incomplete session",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "incomplete", (2, 3), 3);
            },
            NO_PASS,
        ),
        (
            "and a pass after it",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "incomplete", (2, 3), 3);
                store.session(WARD, "pass", (3, 4), 4);
            },
            HEALTHY,
        ),
        (
            "an older period that passes later",
            |store| {
                store
                    .session(WARD, "incomplete", (3, 4), 4)
                    .session(WARD, "pass", (1, 2), 5);
            },
            NO_PASS,
        ),
        (
            "a period that had not come yet",
            |store| {
                store.session(WARD, "pass", (1, 9), 4);
            },
            NO_PASS,
        ),
        (
            "nothing observed, beside a test that passes",
            |store| {
                store
                    .passing_test(2)
                    .session(WARD, "nothing-observed", (1, 2), 3);
            },
            NO_PASS,
        ),
        (
            "a pass beside a test that passes",
            |store| {
                store.passing_test(2).session(WARD, "pass", (1, 2), 3);
            },
            HEALTHY,
        ),
        (
            "a source that was switched off, beside another that goes on",
            |store| {
                store
                    .session(WARD, "violation", (1, 2), 2)
                    .session(WARD, "incomplete", (2, 3), 3);
                store.session(LAB, "pass", (1, 5), 5);
                store.attest(&store.pairs(WARD, &[2, 3]), SIGNED);
            },
            NO_PASS,
        ),
        (
            "the same after a person removed the files of its sessions",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "incomplete", (2, 3), 3);
                store.session(LAB, "pass", (1, 5), 5);
                store.remove(&store.pairs(WARD, &[2, 3]));
            },
            NOT_ACCEPTED,
        ),
        (
            "an ordinary run in the place of the only session",
            |store| {
                store.session(WARD, "pass", (1, 2), 2);
                store.remove(&store.pairs(WARD, &[2]));
                store.passing_run(WARD, 3);
            },
            NOT_ACCEPTED,
        ),
        (
            "and its binding",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "incomplete", (2, 3), 3);
                store.session(LAB, "pass", (1, 5), 5);
                store.unbind(WARD);
                store.remove(&store.pairs(WARD, &[2, 3]));
            },
            HEALTHY,
        ),
        (
            "a changed document",
            |store| {
                store
                    .session(WARD, "pass", (1, 2), 2)
                    .session(WARD, "pass", (2, 3), 3);
                let mut changed = result("pass", (1, 2));
                changed["windows"] = json!(7);
                fs::write(store.document(WARD, 2), changed.to_string()).unwrap();
            },
            NOT_ACCEPTED,
        ),
        (
            "events that no session received",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 20, unchanged)
                    .session(LAB, "pass", (3, 4), 4);
            },
            NO_PASS,
        ),
        (
            "and a session that follows",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 20, unchanged)
                    .numbered(4, 26, unchanged);
            },
            HEALTHY,
        ),
        (
            "a changed rule that nobody states",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 7, new_rule)
                    .session(LAB, "pass", (3, 4), 4);
            },
            NO_PASS,
        ),
        (
            "a changed rule that is stated",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 7, new_rule_stated);
            },
            HEALTHY,
        ),
        (
            "another rule in another suite",
            |store| {
                store
                    .numbered(2, 1, new_rule)
                    .session(LAB, "pass", (3, 4), 4);
            },
            HEALTHY,
        ),
        (
            "nothing to check in the newest session",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 7, unwatched)
                    .session(LAB, "pass", (3, 4), 4);
            },
            NO_PASS,
        ),
        (
            "nothing to check in an older one",
            |store| {
                store
                    .numbered(2, 1, unchanged)
                    .numbered(3, 7, unwatched)
                    .numbered(4, 13, unchanged);
            },
            HEALTHY,
        ),
    ];
    // Every case is judged before the test fails, so that it names them all.
    let mut wrong = Vec::new();
    for (case, act, (audit, matrix)) in cases {
        let store = Store::new();
        act(&store);
        let judged = store.judged();
        if judged != (audit.to_owned(), matrix.to_owned()) {
            wrong.push((case, judged));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[trace(
    "FR-280-AC-18",
    "FR-280-AC-19",
    "FR-280-AC-22",
    "FR-280-AC-24",
    "FR-032-AC-52",
    "FR-030-AC-51"
)]
#[test]
fn tc_1555_141_the_report_names_the_session_and_who_closed_it() {
    let store = Store::new();
    assert!(store.audit().get("monitoringSessions").is_none());
    assert!(!store.text().contains("Monitoring sessions"));
    store
        .session(WARD, "violation", (1, 2), 2)
        .session(WARD, "pass", (2, 3), 3)
        .session(WARD, "pass", (3, 4), 4);
    let finding = store.finding();
    for part in [WARD, "2026-03-02T12:00:00.000Z"] {
        assert!(finding.contains(part), "{part} is not in {finding}");
    }
    let open = "Monitoring sessions:\n- FR-001-AC-1 WARD 2026-03-02T12:00:00.000Z: violation, open, covered until 2026-03-02T00:00:00Z\n- FR-001-AC-1 WARD 2026-03-04T12:00:00.000Z: held in every window of this session, covered until 2026-03-04T00:00:00Z\n";
    let text = store.text();
    assert!(text.contains(open), "{text}");
    assert!(!text.contains("Recorded failures"), "{text}");
    let audit = store.audit();
    let failures = audit["recordedFailures"].as_array().unwrap();
    assert_eq!(failures.len(), 1, "{audit}");
    assert_eq!(failures[0]["timestamp"], "2026-03-02T12:00:00.000Z");

    store.attest(&store.pairs(WARD, &[2]), SIGNED);
    let audit = store.audit();
    assert!(audit.get("recordedFailures").is_none(), "{audit}");
    let sessions = audit["monitoringSessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    let violation = &sessions[0]["violation"];
    assert_eq!(violation["state"], "closed");
    assert_eq!(violation["closed_by"], "owner@example.invalid");
    assert_eq!(violation["record"], "spec/evidence/inspections/close.json");
    assert_eq!(
        violation["notes"],
        json!(["The audit entry was written late."])
    );
    assert_eq!(sessions[0]["session"], result("violation", (1, 2)));
    let day = &violation["closed_at"].as_str().unwrap()[..10];
    let closed = format!("violation, closed by owner@example.invalid on {day}, covered until");
    assert!(store.text().contains(&closed), "{}", store.text());

    // Collection removes no session, and so no gap between two of them appears.
    let before = files(&store.site.evidence());
    let output = store.site.quoin(&["evidence", "gc", "--json"]);
    let collected: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(collected["deleted"], json!([]), "{collected}");
    assert_eq!(files(&store.site.evidence()), before);
}

/// A reader that cannot check who closed a violation shows it as open, and so
/// does one that no longer finds the attestation.
#[trace("FR-280-AC-20")]
#[test]
fn tc_1555_142_a_closing_that_cannot_be_checked_leaves_the_violation_open() {
    let store = Store::new();
    store
        .session(WARD, "violation", (1, 2), 2)
        .session(WARD, "pass", (2, 3), 3);
    // The second one corrects the first, which stays in the store.
    let closed = store.pairs(WARD, &[2]);
    store.attest_as("a1.json", " ", &closed, SIGNED);
    store.attest(&closed, SIGNED);
    store.assert_judged("with a verifier and the whole history", HEALTHY);
    let command = ["evidence", "audit", "--module", ".", "--json"];
    let faulty = ["a1.json", "its question Q1 has an empty note"];
    let assert_open = |case: &str, output: &Output, why: &[&[&str]]| {
        let audit: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{case}: {}", String::from_utf8_lossy(&output.stderr)));
        assert_eq!(audit["healthy"], json!([]), "{case}");
        assert_eq!(audit["findings"][0]["kind"], "stale-evidence", "{case}");
        assert_eq!(audit["findings"][0]["cause"], "failed-run", "{case}");
        let shown = &audit["monitoringSessions"][0];
        assert_eq!(shown["violation"]["state"], "open", "{case}");
        // One line for each attestation, in the order of the files.
        let lines: Vec<&str> = shown["error"].as_str().unwrap().lines().collect();
        assert_eq!(lines.len(), why.len(), "{case}: {lines:?}");
        for (line, words) in lines.iter().zip(why) {
            assert!(
                words.iter().all(|word| line.contains(word)),
                "{case}: {lines:?}"
            );
        }
    };
    assert_open(
        "without a verifier",
        &store.site.quoin(&command),
        &[
            &faulty,
            &["close.json", "no signature verifier is configured"],
        ],
    );

    // Everything is as it was, and only the history is short.
    let shallow = store.site.repo.path().join(".git/shallow");
    let head = store.head();
    fs::write(&shallow, format!("{head}\n")).unwrap();
    assert_open(
        "in a shallow clone",
        &store.read(&["evidence", "audit", "--json"]),
        &[
            &faulty,
            &["close.json", "git fetch --unshallow", "fetch-depth: 0"],
        ],
    );
    let text = store.text();
    for file in ["a1.json", "close.json"] {
        let line = format!("\n  - spec/evidence/inspections/{file} closes nothing here: ");
        assert!(text.contains(&line), "{text}");
    }
    store.assert_judged("in a shallow clone", OPEN);
    fs::remove_file(&shallow).unwrap();
    store.assert_judged("with the whole history again", HEALTHY);

    // An unsigned commit removes the attestation.
    store.remove(&[store.site.evidence().join("inspections/close.json")]);
    store.assert_stops(&["close.json", "removed or rewrote a signed record"]);
    assert_open(
        "removed, without a verifier",
        &store.site.quoin(&command),
        &[&faulty],
    );
    fs::write(&shallow, format!("{}\n", store.head())).unwrap();
    store.assert_judged("removed, in a shallow clone", OPEN);
}

#[trace("FR-280-AC-16", "FR-280-AC-17", "FR-280-AC-30")]
#[test]
fn tc_1555_143_a_store_that_could_hide_a_violation_stops_both_commands() {
    let store = Store::new();
    store.session(WARD, "violation", (1, 2), 2);
    let run = json(&store.run(WARD, 2));
    fs::remove_file(store.run(WARD, 2)).unwrap();
    let words = [
        "quoin evidence record --adapter fsl-monitor-session --suite WARD",
        "--timestamp 2026-03-02T12:00:00.000Z",
    ];
    store.assert_stops(&words);
    // The command it names completes the pair.
    let document = fs::read_to_string(store.document(WARD, 2)).unwrap();
    store.record(WARD, 2, "fsl-monitor-session", &document, &[]);
    assert_eq!(json(&store.run(WARD, 2)), run);
    store.assert_judged("repaired", UNBOUND);

    // The document says which criterion a run that cannot be read was about. Version 1
    // of it does not.
    let store = Store::new();
    store
        .session(WARD, "pass", (1, 2), 2)
        .session(WARD, "violation", (2, 3), 3);
    fs::write(store.run(WARD, 3), "{").unwrap();
    store.assert_judged("an unreadable run beside its document", OPEN);
    let store = Store::new();
    let old = first_version(result("violation", (1, 2))).to_string();
    store.record(WARD, 2, "fsl-monitor-session", &old, &[]);
    fs::write(store.run(WARD, 2), "{").unwrap();
    store.assert_stops(&[WARD, "2026-03-02T12"]);

    let store = Store::new();
    store.session(WARD, "pass", (1, 2), 2);
    let renamed = SPEC.replace(CRITERION, "FR-001-AC-2");
    fs::write(store.site.repo.path().join("spec/FR-001.md"), renamed).unwrap();
    store.assert_stops(&[WARD, "2026-03-02T12:00:00.000Z", CRITERION]);
}

#[trace("FR-280-AC-27", "FR-030-AC-46", "FR-030-AC-52")]
#[test]
fn tc_1555_144_a_session_binds_a_criterion_without_a_test_and_stays_bound() {
    let store = Store::new();
    store.session(WARD, "pass", (1, 2), 2);
    let bindings = store.site.evidence().join("bindings.json");
    let bound = fs::read(&bindings).unwrap();
    assert!(String::from_utf8_lossy(&bound).contains(CRITERION));
    for (name, day) in [("incomplete", 3), ("violation", 4), ("nothing-observed", 5)] {
        store.session(WARD, name, (day - 1, day), day);
        assert_eq!(fs::read(&bindings).unwrap(), bound, "{name}");
    }

    // An ordinary run is no session, so the suite does not take it.
    let before = files(&store.site.evidence());
    let log = store.site.home.path().join("log");
    let results = store.site.home.path().join("results");
    fs::write(&log, ACCESS_LOG).unwrap();
    fs::write(
        &results,
        json!({
            "format": "filament.monitor-summary/1", "records": 2, "refused": 0,
            "clauses": [{
                "clause": "A", "settled": false, "category": "success", "basis": "closed-scope",
                "disposition": { "category": "success", "stage": "evaluate" },
                "settlement": { "step": "0", "trigger": "finish" },
            }],
        })
        .to_string(),
    )
    .unwrap();
    let output = store.site.quoin(&[
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        WARD,
        "--adapter",
        "fsl-monitor",
        "--tool",
        "fsl monitor 0.3.1",
        "--log",
        log.to_str().unwrap(),
        "--results",
        results.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("holds monitoring sessions"), "{error}");
    assert_eq!(files(&store.site.evidence()), before);
}

/// The two stores differ in the digest of the lines, or in their number.
#[trace("FR-280-AC-44")]
#[test]
fn tc_2466_031_other_lines_of_a_session_with_a_window_give_the_same_state_matrix_and_binding() {
    let other_digest: fn(&mut Value) = |result| {
        result["lines"]["digest"] = json!(format!("sha256:{}", "9".repeat(64)));
    };
    let more: fn(&mut Value) = |result| {
        let lines = result["lines"]["count"].as_u64().unwrap();
        result["lines"]["count"] = json!(lines + 90);
    };
    for (case, first, expected) in [("no hole", 7, HEALTHY), ("a hole", 20, NO_PASS)] {
        let store = Store::new();
        let evidence = store.site.evidence();
        // The lines in both documents, and everything that is shown apart from them.
        let shown = |change: fn(&mut Value)| {
            store.numbered(2, 1, change).numbered(3, first, change);
            store.assert_judged(case, expected);
            let lines = [2, 3].map(|day| json(&store.document(WARD, day))["lines"].take());
            let mut audit = store.audit();
            for session in audit["monitoringSessions"].as_array_mut().unwrap() {
                assert_ne!(session["session"]["lines"].take(), Value::Null, "{case}");
            }
            let matrix = store.json(&["matrix"]);
            let bindings = fs::read_to_string(evidence.join("bindings.json")).unwrap();
            fs::remove_dir_all(&evidence).unwrap();
            crate::suite_registry::declare_suites(store.site.repo.path(), &[WARD]);
            (lines, (audit, matrix, bindings))
        };
        let (lines, rest) = shown(unchanged);
        for change in [other_digest, more] {
            let (other_lines, other_rest) = shown(change);
            for (other, one) in other_lines.iter().zip(&lines) {
                assert_ne!(other, one, "{case}");
            }
            assert_eq!(other_rest, rest, "{case}");
        }
    }
}

/// The specification has two criteria here, and each is looked at by itself.
#[trace("FR-280-AC-29", "FR-032-AC-53")]
#[test]
fn tc_1555_145_a_binding_to_sessions_about_another_criterion_does_not_count() {
    const OTHER: &str = "FR-001-AC-2";
    let store = Store::new();
    let spec = format!("{SPEC}| {OTHER} | Every watched change is audited. |  |\n");
    fs::write(store.site.repo.path().join("spec/FR-001.md"), spec).unwrap();
    // The audit and the matrix for one criterion, with the summary.
    let judged = |id: &str| {
        let audit = store.audit();
        let is_healthy = audit["healthy"].as_array().unwrap().contains(&json!(id));
        let of_it: Vec<&Value> = audit["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|finding| finding["obligation"] == id)
            .collect();
        assert_eq!(is_healthy, of_it.is_empty(), "{audit}");
        let matrix = store.json(&["matrix"]);
        let criteria = matrix["requirements"][0]["criteria"].as_array().unwrap();
        let row = criteria.iter().find(|row| row["id"] == id).unwrap();
        let mut said = vec![row["evidence_status"].as_str().unwrap().to_owned()];
        for finding in of_it {
            said.extend(
                ["kind", "cause", "summary"]
                    .map(|member| finding[member].as_str().unwrap_or_default().to_owned()),
            );
        }
        said
    };
    let assert_does_not_count = |case: &str| {
        let said = judged(OTHER);
        assert_eq!(said.len(), 4, "{case}: {said:?}");
        assert_eq!(
            said[..3],
            ["stale", "stale-evidence", "missing-run"],
            "{case}"
        );
        for part in [WARD, "2026-03-03T12:00:00.000Z", CRITERION] {
            assert!(said[3].contains(part), "{case}: {part} is not in {said:?}");
        }
        assert_eq!(judged(CRITERION), ["bound"], "{case}");
    };

    store
        .session(WARD, "pass", (1, 2), 2)
        .session(WARD, "pass", (2, 3), 3);
    let lab = placed(result("pass", (1, 4)), OTHER).to_string();
    store.record_about(OTHER, (LAB, 4), "fsl-monitor-session", &lab, &[]);
    assert_eq!(judged(OTHER), ["bound"]);
    store.rebind(|bindings| {
        let ward = bindings.iter().find(|binding| binding["suite"] == WARD);
        let mut other = ward.unwrap().clone();
        other["obligation"] = json!(OTHER);
        bindings.push(other);
    });
    assert_does_not_count("a binding that somebody wrote");

    // The suite as a merge of two branches leaves it: one session names each.
    store.rename(WARD, 2, OTHER);
    assert_eq!(judged(OTHER), ["bound"]);
    assert_eq!(judged(CRITERION), ["bound"]);
    store.remove(&store.pairs(WARD, &[2]));
    assert_does_not_count("the files are removed and the binding stays");
    store.rebind(|bindings| {
        bindings.retain(|binding| binding["suite"] != WARD || binding["obligation"] != OTHER);
    });
    assert_eq!(judged(OTHER), ["bound"], "without the binding");
    assert_eq!(judged(CRITERION), ["bound"], "without the binding");
}

/// The id in the run is not the only thing that says what a session is about.
#[trace("FR-280-AC-69", "FR-280-AC-70", "FR-280-AC-71")]
#[test]
fn tc_2566_070_a_session_is_about_the_criterion_that_its_document_names() {
    const OTHER: &str = "FR-001-AC-2";
    let with_two = || {
        let store = Store::new();
        let spec = format!("{SPEC}| {OTHER} | Every watched change is audited. |  |\n");
        fs::write(store.site.repo.path().join("spec/FR-001.md"), spec).unwrap();
        store
            .session(WARD, "pass", (1, 2), 2)
            .session(WARD, "violation", (2, 3), 3)
            .session(WARD, "pass", (3, 4), 4)
            .session(WARD, "pass", (4, 5), 5);
        store
    };
    let rename_run = |store: &Store| {
        let mut run = json(&store.run(WARD, 3));
        run["entries"][0]["traceIds"] = json!([OTHER]);
        fs::write(store.run(WARD, 3), run.to_string()).unwrap();
    };
    // Both criteria are held back, and the finding names both ids.
    let store = with_two();
    rename_run(&store);
    let audit = store.audit();
    assert_eq!(audit["healthy"], json!([]), "{audit}");
    let sessions = audit["monitoringSessions"].to_string();
    for part in ["/entries/0/traceIds", CRITERION, OTHER] {
        assert!(sessions.contains(part), "{part} is not in {sessions}");
    }
    let held_back = |audit: &Value, id: &str| {
        let findings = audit["findings"].as_array().unwrap();
        let mut of_it = findings
            .iter()
            .filter(|finding| finding["obligation"] == id);
        of_it.any(|finding| {
            let summary = finding["summary"].as_str().unwrap();
            summary.contains("a violation that is open")
        })
    };
    assert!(
        held_back(&audit, CRITERION) && held_back(&audit, OTHER),
        "{audit}"
    );

    // Version 1 of the document cannot say that the run was changed.
    let store = with_two();
    let old = first_version(result("violation", (2, 3))).to_string();
    fs::remove_file(store.run(WARD, 3)).unwrap();
    fs::remove_file(store.document(WARD, 3)).unwrap();
    let tool = ("fsl-monitor-session", "fsl monitor 0.3.1");
    store.store_run(CRITERION, (WARD, 3), tool, &old, &[]);
    rename_run(&store);
    let audit = store.audit();
    assert!(
        held_back(&audit, CRITERION) && held_back(&audit, OTHER),
        "{audit}"
    );
    assert!(
        audit.to_string().contains("so it counts for each"),
        "{audit}"
    );

    // `quoin evidence record` does not record it for another one either.
    let store = with_two();
    let before = files(&store.site.evidence());
    let results = store.site.home.path().join("results");
    fs::write(&results, result("pass", (5, 6)).to_string()).unwrap();
    let mut command = vec!["evidence", "record", "--module", ".", "--suite", LAB];
    command.extend(["--adapter", "fsl-monitor-session", "--discharges", OTHER]);
    command.extend(["--tool", "fsl monitor 0.3.1"]);
    command.extend(["--results", results.to_str().unwrap()]);
    let output = store.site.quoin(&command);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{error}");
    for part in [CRITERION, OTHER] {
        assert!(error.contains(part), "{part} is not in {error}");
    }
    assert_eq!(files(&store.site.evidence()), before);
}

/// A session is no result of a test function: no source file answers for it,
/// and it answers for no test.
#[trace(
    "FR-280-AC-31",
    "FR-032-AC-39",
    "FR-032-AC-40",
    "FR-032-AC-41",
    "FR-032-AC-42"
)]
#[test]
fn tc_1555_146_an_inspection_for_mocks_has_no_test_of_a_session_to_read() {
    let store = Store::new();
    let write = |path: &str, text: &str| {
        let path = store.site.repo.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    // The stand-in shares its words with the criterion.
    let stand_in = "#[test]\nfn access() {\n    FakeAccess::audited();\n}\n";
    write("tests/ward.rs", stand_in);
    let session = |days: (u8, u8), day: u8| {
        let result = result("pass", days).to_string();
        let tool = ("fsl-monitor-session", "fsl monitor 0.3.1");
        store.store_run(CRITERION, (WARD, day), tool, &result, &[]);
    };
    // The suites whose mocks are not known, and the healthy criteria.
    let judged = || {
        let audit = store.audit();
        assert_eq!(audit["findings"], json!([]), "{audit}");
        let checks = audit["unevaluated"].as_array().unwrap().iter();
        let checks = checks.map(|check| {
            assert_eq!(check["check"], "mocked-confirmation");
            assert_eq!(check["obligation"], CRITERION);
            check["suites"].clone()
        });
        (checks.collect::<Vec<_>>(), audit["healthy"].clone())
    };
    let healthy = (Vec::new(), json!([CRITERION]));

    session((1, 2), 2);
    assert_eq!(judged(), (vec![json!([WARD])], json!([])), "no inspection");
    let inspected = store.inspect(WARD, 2);
    let tests = json!({ "run": recorded(2), "inspected": [], "notInspected": [] });
    assert_eq!(inspected["tests"], tests);
    assert_eq!(inspected["injections"][0]["symbol"], "access");
    assert_eq!(judged(), healthy, "one inspection");
    session((2, 3), 3);
    assert_eq!(judged(), healthy, "a later session, not inspected again");

    // The test of another suite is in a language that is not read.
    write("tests/ward_test.c", "void test_audit(void) { check(); }\n");
    let xml = format!(
        "<testsuite name=\"w\"><testcase classname=\"ward_test\" name=\"test_audit\"><properties>\
         <property name=\"trace\" value=\"{CRITERION}\"/></properties></testcase></testsuite>"
    );
    let results = store.site.home.path().join("junit.xml");
    fs::write(&results, xml).unwrap();
    let output = store.site.quoin(&[
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        TESTS,
        "--adapter",
        "junit",
        "--tool",
        "unity 2.6.1",
        "--timestamp",
        &recorded(4),
        "--results",
        results.to_str().unwrap(),
    ]);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    store.inspect(TESTS, 4);
    assert_eq!(judged(), (vec![json!([TESTS])], json!([])), "a C test");
}

/// What a session over readings says, in the summary, the audit and the matrix.
mod readings_sessions {
    use std::fs;

    use agent_ix_monitoring_contracts::{READING_EXAMPLES, READING_RULE};
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::{HEALTHY, OPEN, SIGNED, Store};
    use crate::monitoring_support::{
        HOLDS, READINGS, Sent, Session, Site, WARD, files, readings, steps,
    };
    use crate::tc_monitor_command::assert_refused;

    use Sent::{Close, Fault, Lost, Reading};

    const WARM: Sent = Reading(9, true);
    const VIOLATION: &str = "say violation 10 0";
    const NO_PASS: (&str, &str) = ("vacuous-evidence", "suspect");

    fn over_readings() -> Store {
        Store::over(Site::for_readings())
    }

    /// Record a session with the command and inspect it for mocks.
    fn record(store: &Store, stream: &str, verdicts: &[&str]) -> Session {
        store.site.tell(verdicts);
        let session = store.site.session(stream, &READINGS);
        let (run, _) = session
            .files
            .as_ref()
            .unwrap_or_else(|| panic!("{}{}", session.stdout, session.stderr));
        let timestamp = super::json(run)["timestamp"].as_str().unwrap().to_owned();
        let inspected = store.site.quoin(&[
            "evidence",
            "inspect-mocks",
            "--suite",
            WARD,
            "--timestamp",
            &timestamp,
        ]);
        assert!(inspected.status.success());
        session
    }

    /// Stream, verdicts, outcome, reasons, exit code, then the audit and the matrix
    /// without and with an earlier session that held.
    type Row = (
        &'static [Sent],
        &'static [&'static str],
        &'static str,
        &'static [&'static str],
        [(&'static str, &'static str); 2],
    );

    const STALE: (&str, &str) = OPEN;
    const NONE: (&str, &str) = ("undischarged", "no run evidence");
    const SUSPECT: (&str, &str) = NO_PASS;

    #[trace("FR-292-AC-3")]
    #[test]
    fn tc_2815_003_what_a_person_sees() {
        let cut: &[&str] = &["stream_cut"];
        let mismatch: &[&str] = &["window_mismatch"];
        let rows: &[Row] = &[
            (&[WARM, Close], &[HOLDS], "pass", &[], [HEALTHY, HEALTHY]),
            (
                &[Reading(9, false), Close],
                &[VIOLATION],
                "violation",
                &["rule_violated"],
                [NONE, STALE],
            ),
            (
                &[WARM, Lost(&WARM), Close, WARM, Close],
                &[HOLDS],
                "incomplete",
                &["sequence_gap"],
                [NONE, SUSPECT],
            ),
            (
                &[WARM, Close, Lost(&WARM), Lost(&Close), WARM, Close],
                &[HOLDS, HOLDS],
                "incomplete",
                &["sequence_gap", "window_mismatch"],
                [NONE, SUSPECT],
            ),
            (
                &[WARM, Close, Fault("late"), WARM, Close],
                &[HOLDS, HOLDS],
                "incomplete",
                mismatch,
                [NONE, SUSPECT],
            ),
            (
                &[WARM, Close, Fault("cancelled")],
                &[HOLDS],
                "incomplete",
                cut,
                [NONE, SUSPECT],
            ),
            (
                &[Close, Fault("killed")],
                &[HOLDS],
                "incomplete",
                cut,
                [NONE, SUSPECT],
            ),
            (
                &[Fault("killed")],
                &[],
                "incomplete",
                &["stream_cut", "no_window"],
                [NONE, SUSPECT],
            ),
            (
                &[Close, Close],
                &[HOLDS, HOLDS],
                "nothing_observed",
                &["no_subject_event"],
                [NONE, SUSPECT],
            ),
            (
                &[Reading(4, false), Close],
                &[HOLDS],
                "pass",
                &[],
                [NONE, SUSPECT],
            ),
        ];
        for (index, (sent, verdicts, outcome, reasons, judged)) in rows.iter().enumerate() {
            for (earlier, judged) in [false, true].into_iter().zip(judged) {
                let case = format!("row {index}, earlier {earlier}");
                let store = over_readings();
                let first = if earlier {
                    record(&store, &readings(1, &[WARM, Close]), &[HOLDS])
                        .assert_found("pass", &[]);
                    store.assert_judged(&case, HEALTHY);
                    3
                } else {
                    1
                };
                let session = record(&store, &readings(first, sent), verdicts);
                assert_eq!(session.found().0, *outcome, "{case}");
                assert_eq!(session.found().1, *reasons, "{case}");
                // Nothing to check is exit 1 as well.
                let is_support = *judged == HEALTHY;
                assert_eq!(session.status, Some(i32::from(!is_support)), "{case}");
                store.assert_judged(&case, *judged);
            }
        }
    }

    #[trace("FR-292-AC-8")]
    #[test]
    fn tc_2815_008_the_words_of_a_session_over_readings() {
        let cases: &[(&[Sent], &[&str], &str)] = &[
            (
                &[WARM, Close],
                &[HOLDS],
                "held in every window of this session",
            ),
            (
                &[Reading(4, false), Close],
                &[HOLDS],
                "complete, but the rule had nothing to check: 0 of 1 readings meet the condition that it watches",
            ),
            (
                &[Close],
                &[HOLDS],
                "nothing observed that the rule is about",
            ),
            (
                &[WARM, Close, Fault("cancelled")],
                &[HOLDS],
                "incomplete: stream_cut; the source states: cancelled",
            ),
            (
                &[Reading(9, false), Close, Fault("limit"), Fault("no_end")],
                &[VIOLATION],
                "violation, open; reasons: rule_violated, stream_cut; the source states: limit, no_end",
            ),
        ];
        for (sent, verdicts, words) in cases {
            let store = over_readings();
            let session = record(&store, &readings(1, sent), verdicts);
            let line = format!("  outcome: {words}\n");
            assert!(session.stdout.contains(&line), "{}", session.stdout);
            let stated = session.document()["subjects"]["expected"].clone();
            for line in [
                format!("  readings received: {stated} of {stated} stated\n"),
                "  readings that the rule had to check: ".to_owned(),
            ] {
                assert!(session.stdout.contains(&line), "{}", session.stdout);
            }
            let text = store.text();
            assert!(text.contains(&format!("{words}, ")), "{words}: {text}");
            let audit = store.audit();
            let item = &audit["monitoringSessions"][0];
            assert_eq!(item["events"]["record"], "reading", "{item}");
            let faults = &session.document()["faults"];
            if faults == &json!([]) {
                assert_eq!(item["events"].get("faults"), None, "{item}");
            } else {
                assert_eq!(item["events"]["faults"], *faults, "{item}");
            }
            if words.starts_with("incomplete") || words.starts_with("violation") {
                let finding = store.finding();
                assert!(finding.contains(words), "{words}: {finding}");
            }
        }
    }

    #[trace("FR-292-AC-10")]
    #[test]
    fn tc_2815_010_a_session_follows_stands_behind_a_hole_and_is_closed() {
        let store = over_readings();
        record(&store, &readings(1, &[WARM, Close]), &[HOLDS]);
        record(&store, &readings(3, &[WARM, Close]), &[HOLDS]);
        store.assert_judged("follows", HEALTHY);
        record(&store, &readings(9, &[WARM, Close]), &[HOLDS]);
        store.assert_judged("behind a hole", NO_PASS);

        let store = over_readings();
        let violated = record(
            &store,
            &readings(1, &[Reading(9, false), Close]),
            &[VIOLATION],
        );
        let (run, document) = violated.files.clone().unwrap();
        record(&store, &readings(3, &[WARM, Close]), &[HOLDS]);
        store.assert_judged("open", OPEN);
        store.attest(&[run, document], SIGNED);
        store.assert_judged("closed", HEALTHY);
        assert!(
            store
                .text()
                .contains("violation, closed by owner@example.invalid on ")
        );
        assert!(store.text().contains("; reasons: rule_violated, "));
    }

    #[trace("FR-292-AC-9")]
    #[test]
    fn tc_2815_009_a_rule_without_a_line_about_readings_is_refused_first() {
        let line = "// watches AlarmWhenWarm: readings with temperature_c at least 8";
        assert!(READING_RULE.contains(line));
        for (other, words) in [
            ("", "no `watches` line says"),
            (
                "// watches AlarmWhenWarm: any category",
                "is about categories",
            ),
            (
                "// watches AlarmWhenWarm: readings with temperature_c atleast 8",
                "is no watches line",
            ),
        ] {
            let site = Site::for_readings();
            fs::write(site.tool("rule.fsl"), READING_RULE.replace(line, other)).unwrap();
            let input = site.home.path().join("events.jsonl");
            fs::write(&input, readings(1, &[WARM, Close])).unwrap();
            let mut extra = READINGS.to_vec();
            extra.push(("--input", input.to_str().unwrap()));
            let error = assert_refused(&site, &extra, words);
            for form in [
                "// watches AlarmWhenWarm: any reading",
                "// watches AlarmWhenWarm: readings with ",
            ] {
                let form = form.replace("AlarmWhenWarm", "");
                assert!(
                    error.contains(form.split_once(": ").unwrap().1),
                    "{form}: {error}"
                );
            }
        }
        // A rule about readings is none for accesses.
        let site = Site::for_readings();
        let input = site.home.path().join("events.jsonl");
        fs::write(&input, readings(1, &[WARM, Close])).unwrap();
        let extra = [("--input", input.to_str().unwrap())];
        assert_refused(&site, &extra, "is about readings");
    }

    #[trace("FR-292-AC-1")]
    #[test]
    fn tc_2815_011_every_example_is_the_same_from_a_file_and_from_stdin() {
        let asked = [
            ("--from", "2026-03-02T08:00:00+01:00"),
            ("--to", "2026-03-02T10:00:00+01:00"),
        ];
        for example in READING_EXAMPLES {
            let mut extra = READINGS.to_vec();
            let file = Site::for_readings();
            file.tell(&steps(example));
            let plain = file.session(example.stream, &extra);
            assert_eq!(
                plain.found().0,
                example.expected.outcome,
                "{}",
                example.name
            );
            assert_eq!(
                plain.document()["faults"],
                json!(example.expected.faults),
                "{}",
                example.name
            );

            extra.extend(asked);
            let file = Site::for_readings();
            file.tell(&steps(example));
            let from_file = file.session(example.stream, &extra);
            let site = Site::for_readings();
            site.tell(&steps(example));
            let mut live = site.live(&extra);
            live.send(example.stream);
            let from_stdin = live.close(&site);
            let comparable = |session: &Session| -> Value { session.document() };
            assert_eq!(
                comparable(&from_file),
                comparable(&from_stdin),
                "{}",
                example.name
            );
        }
    }

    #[trace("FR-292-AC-12")]
    #[test]
    fn tc_2815_012_no_name_or_value_of_a_reading_leaves_the_session() {
        let store = over_readings();
        let stream = readings(1, &[WARM, Close]).replacen(
            r#""alarm":"#,
            r#""zz_marked_name":{"integer":"987654321"},"alarm":"#,
            1,
        );
        let session = record(&store, &stream, &[HOLDS]);
        session.assert_found("pass", &[]);
        let mut shown = vec![session.stdout, session.stderr, store.text()];
        shown.push(store.audit().to_string());
        shown.extend(
            files(&store.site.evidence())
                .iter()
                .map(|file| String::from_utf8_lossy(&fs::read(file).unwrap()).into_owned()),
        );
        for text in shown {
            assert!(!text.contains("zz_marked_name"), "{text}");
            assert!(!text.contains("987654321"), "{text}");
        }
    }

    const PERIOD: [(&str, &str); 4] = [
        READINGS[0],
        READINGS[1],
        ("--from", "2026-03-02T08:00:00Z"),
        ("--to", "2026-03-02T08:02:00Z"),
    ];

    #[trace("FR-292-AC-13")]
    #[test]
    fn tc_2815_013_a_session_with_a_period_takes_the_faults_after_its_end() {
        let goes_on = "the file goes on";
        for (rest, reasons) in [
            (&[WARM, Close][..], &[][..]),
            (&[Fault("late"), WARM, Close], &["stream_cut"]),
            (&[Lost(&Fault("late")), WARM, Close], &["sequence_gap"]),
        ] {
            let stream = readings(1, &[&[WARM, Close], rest].concat());
            let store = over_readings();
            store.site.tell(&[HOLDS]);
            let session = store.site.session(&stream, &PERIOD);
            let outcome = if reasons.is_empty() {
                "pass"
            } else {
                "incomplete"
            };
            session.assert_found(outcome, reasons);
            assert!(session.stdout.contains(goes_on), "{}", session.stdout);
        }
        // Only faults follow: all of the file is of the session.
        let store = over_readings();
        store.site.tell(&[HOLDS]);
        let stream = readings(1, &[WARM, Close, Fault("late")]);
        let session = store.site.session(&stream, &PERIOD);
        session.assert_found("incomplete", &["stream_cut"]);
        assert!(!session.stdout.contains(goes_on), "{}", session.stdout);
    }

    #[trace("FR-292-AC-14")]
    #[test]
    fn tc_2815_014_a_refused_reading_fails_the_monitor_and_a_violation_stays() {
        let refused = r#"sed 's/"refused":0/"refused":1/'"#;
        for (verdict, outcome, reasons) in [
            (
                format!("say success 0 | {refused}"),
                "incomplete",
                &["monitor_failed"][..],
            ),
            (
                format!("say violation 10 0 | {refused}; exit 10"),
                "violation",
                &["rule_violated", "monitor_failed"],
            ),
        ] {
            let store = over_readings();
            let stream = readings(1, &[WARM, Close]);
            let session = record(&store, &stream, &[&verdict]);
            session.assert_found(outcome, reasons);
        }
    }

    /// `fsl` does not count a refused line in the position it names, so the
    /// stored event is the one of the line that broke the rule. Each output is
    /// what `fsl` 0.3.1 printed for its window.
    #[trace("FR-292-AC-14")]
    #[test]
    fn tc_2815_016_a_violation_beside_a_refused_reading_names_the_reading() {
        let cases = [
            (
                include_str!("testdata/refused-then-violation.jsonl"),
                [WARM, WARM, Reading(9, false), Close],
                0,
                3,
            ),
            (
                include_str!("testdata/violation-then-refused.jsonl"),
                [WARM, Reading(9, false), WARM, Close],
                2,
                2,
            ),
        ];
        for (printed, sent, refused, broke) in cases {
            let store = over_readings();
            store
                .site
                .tell(&[&format!("cat <<'END'\n{printed}END\nexit 10")]);
            let stream: String = readings(1, &sent)
                .split_inclusive('\n')
                .enumerate()
                .map(|(line, text)| {
                    if line == refused {
                        text.replacen(r#""alarm":{"boolean":true},"#, "", 1)
                    } else {
                        text.to_owned()
                    }
                })
                .collect();
            let session = store.site.session(&stream, &READINGS);
            session.assert_found("violation", &["rule_violated", "monitor_failed"]);
            assert_eq!(
                session.document()["violations"]["positions"],
                json!([{ "window_sequence": 4, "event_sequence": broke }])
            );
        }
    }
}

#[trace("FR-290-AC-17")]
#[test]
fn a_suite_holds_sessions_or_coverage_records_and_never_both() {
    const REPORT: &str = "SF:src/lib.rs\nDA:1,1\nend_of_record\n";
    let store = Store::new();
    let report = store.site.home.path().join("lcov.info");
    fs::write(&report, REPORT).unwrap();
    let coverage = |suite: &str, day: u8| {
        store.site.quoin(&[
            "evidence",
            "record",
            "--module",
            ".",
            "--suite",
            suite,
            "--tool",
            "lcov 2.3.1",
            "--timestamp",
            &recorded(day),
            "--results",
            report.to_str().unwrap(),
        ])
    };
    store.session(WARD, "pass", (1, 2), 2);
    let refused = coverage(WARD, 3);
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{error}");
    assert!(error.contains("session"), "{error}");
    assert!(
        !store
            .site
            .repo
            .path()
            .join("spec/evidence/coverage")
            .exists()
    );

    assert!(coverage("SUITE-9", 3).status.success());
    let document = store.site.home.path().join("results");
    fs::write(&document, result("pass", (1, 2)).to_string()).unwrap();
    let refused = store.site.quoin(&[
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        "SUITE-9",
        "--adapter",
        "fsl-monitor-session",
        "--tool",
        "fsl monitor 0.3.1",
        "--discharges",
        CRITERION,
        "--timestamp",
        &recorded(4),
        "--results",
        document.to_str().unwrap(),
    ]);
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{error}");
    assert!(error.contains("no monitoring session"), "{error}");
    assert!(
        !store
            .site
            .repo
            .path()
            .join("spec/evidence/runs/SUITE-9")
            .exists()
    );
}
