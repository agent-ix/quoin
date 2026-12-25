// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor-rule` against the real binary, with flow reports that
//! the Quire engine gives for a model (FR-281). `tc_monitor_sinks_fsl` runs the
//! written rule.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};

use agent_ix_flow_monitor::{Date, Month, generate};
use ix_trace_rs::trace;
use time::OffsetDateTime;

use crate::flow_model;
use crate::monitoring_support::{Site, files};

/// Everything below a directory with its bytes.
fn contents(directory: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    files(directory)
        .into_iter()
        .map(|file| (file.clone(), fs::read(file).unwrap()))
        .collect()
}

/// A repository with a model, and the place of the written rule.
struct Model {
    site: Site,
    report: PathBuf,
    out: PathBuf,
}

impl Model {
    fn new() -> Self {
        let site = Site::new();
        flow_model::write(site.repo.path());
        let model = Self {
            report: site.tool("flow.json"),
            out: site.tool("monitors").join("prompts"),
            site,
        };
        model.report_again();
        model
    }

    /// What `quire relations --flow --json` gives for the model as it is now.
    fn report_again(&self) {
        fs::write(&self.report, flow_model::report(self.site.repo.path())).unwrap();
    }

    fn arguments<'a>(&'a self, report: &'a str, rule: &'a str) -> Vec<&'a str> {
        let out = self.out.to_str().unwrap();
        let mut arguments = vec!["evidence", "monitor-rule", "--flow-report", report];
        arguments.extend(["--rule", rule, "--out", out]);
        arguments
    }

    fn run(&self, rule: &str, more: &[&str]) -> Output {
        let mut arguments = self.arguments(self.report.to_str().unwrap(), rule);
        arguments.extend(more);
        self.site.quoin(&arguments)
    }

    fn write(&self) {
        let output = self.run(flow_model::RULE, &[]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output).1);
    }

    /// The exit code and the names of the files that `--check` names. It changes
    /// nothing.
    #[track_caller]
    fn check(&self) -> (Option<i32>, Vec<&'static str>) {
        let around = self.site.tool("monitors");
        let before = (around.exists(), contents(&around));
        let output = self.run(flow_model::RULE, &["--check"]);
        assert_eq!((around.exists(), contents(&around)), before);
        let (stdout, stderr) = said(&output);
        assert_eq!(stderr, "");
        let named = ["rule.fsl", "request.json"]
            .into_iter()
            .filter(|name| stdout.contains(self.out.join(name).to_str().unwrap()))
            .collect();
        (output.status.code(), named)
    }
}

fn said(output: &Output) -> (String, String) {
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).unwrap();
    (text(&output.stdout), text(&output.stderr))
}

#[trace("FR-281-AC-1")]
#[test]
fn tc_1564_040_the_two_files_are_those_that_the_generator_gives() {
    let model = Model::new();
    let report = fs::read_to_string(&model.report).unwrap();
    let today = OffsetDateTime::now_utc().date();
    let expected = generate(&report, flow_model::RULE, today).unwrap();
    let expected = [
        (
            model.out.join("request.json"),
            expected.request.into_bytes(),
        ),
        (model.out.join("rule.fsl"), expected.rule.into_bytes()),
    ];
    assert!(!model.out.exists());
    let output = model.run(flow_model::RULE, &[]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output).1);
    assert_eq!(contents(&model.out), expected);
    let (stdout, _) = said(&output);
    assert_eq!(stdout.lines().count(), 2, "{stdout}");
    for (file, _) in &expected {
        assert!(stdout.contains(file.to_str().unwrap()), "{stdout}");
    }

    model.write();
    assert_eq!(contents(&model.out), expected);

    // An older pair is replaced, here with the report on stdin.
    for (file, _) in &expected {
        fs::write(file, "older").unwrap();
    }
    let output = model
        .site
        .command(&model.arguments("-", flow_model::RULE))
        .stdin(Stdio::from(fs::File::open(&model.report).unwrap()))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", said(&output).1);
    assert_eq!(contents(&model.out), expected);
}

#[trace("FR-281-AC-2")]
#[test]
fn tc_1564_041_check_names_what_is_missing_or_differs_and_writes_nothing() {
    let model = Model::new();
    let both = vec!["rule.fsl", "request.json"];
    assert_eq!(model.check(), (Some(1), both.clone()));
    model.write();
    assert_eq!(model.check(), (Some(0), vec![]));
    for name in both {
        let file = model.out.join(name);
        let right = fs::read(&file).unwrap();
        let mut wrong = right.clone();
        *wrong.last_mut().unwrap() = b' ';
        fs::write(&file, wrong).unwrap();
        assert_eq!(model.check(), (Some(1), vec![name]), "one byte");
        fs::remove_file(&file).unwrap();
        assert_eq!(model.check(), (Some(1), vec![name]), "missing");
        fs::write(&file, right).unwrap();
    }
    assert_eq!(model.check(), (Some(0), vec![]));

    flow_model::withdraw(model.site.repo.path());
    model.report_again();
    assert_eq!(model.check(), (Some(1), vec!["rule.fsl"]));
    model.write();
    assert_eq!(model.check(), (Some(0), vec![]));
}

#[trace("FR-281-AC-3")]
#[test]
fn tc_1564_042_a_rule_that_cannot_be_written_is_refused_and_leaves_the_files() {
    let model = Model::new();
    model.write();
    let written = contents(&model.out);
    let refused = |rule: &str, cause: &str| {
        for more in [&[][..], &["--check"]] {
            let output = model.run(rule, more);
            let (stdout, stderr) = said(&output);
            assert_eq!(output.status.code(), Some(1), "{cause}");
            assert_eq!(stdout, "", "{cause}");
            assert!(stderr.contains(cause), "{cause} is not in {stderr}");
            assert_eq!(contents(&model.out), written, "{cause}");
        }
    };
    refused("no-such-rule", "has no rule \"no-such-rule\"");
    refused(flow_model::CONNECTION_RULE, "and not data_sink alone");
    flow_model::repeat_an_id(model.site.repo.path());
    model.report_again();
    refused(flow_model::RULE, "more than one data_sink has the id");
    fs::write(&model.report, "{}").unwrap();
    refused(flow_model::RULE, "no quire.flow-report/v1");
    fs::write(&model.report, b"\xff").unwrap();
    refused(flow_model::RULE, "no UTF-8 text");
    fs::remove_file(&model.report).unwrap();
    refused(flow_model::RULE, "cannot read");

    // A refusal makes no directory either.
    let other = Model::new();
    assert_eq!(other.run("no-such-rule", &[]).status.code(), Some(1));
    assert!(!other.site.tool("monitors").exists());
}

/// A file that is there and cannot be read is no difference to report.
#[trace("FR-281-AC-3")]
#[test]
fn tc_1564_043_check_refuses_a_file_that_it_cannot_read() {
    let model = Model::new();
    fs::create_dir_all(model.out.join("rule.fsl")).unwrap();
    let output = model.run(flow_model::RULE, &["--check"]);
    let (stdout, stderr) = said(&output);
    assert_eq!((output.status.code(), stdout.as_str()), (Some(1), ""));
    assert!(stderr.contains("cannot read"), "{stderr}");
}

/// Neither file is replaced when the other one cannot be.
#[trace("FR-281-AC-3")]
#[test]
fn tc_1564_045_a_directory_in_the_place_of_a_file_is_refused_before_a_write() {
    for (taken, other) in [("request.json", "rule.fsl"), ("rule.fsl", "request.json")] {
        let model = Model::new();
        fs::create_dir_all(model.out.join(taken)).unwrap();
        fs::write(model.out.join(other), "older").unwrap();
        let output = model.run(flow_model::RULE, &[]);
        let (stdout, stderr) = said(&output);
        assert_eq!((output.status.code(), stdout.as_str()), (Some(1), ""));
        let cause = format!("{taken} is a directory");
        assert!(stderr.contains(&cause), "{stderr}");
        let older = (model.out.join(other), b"older".to_vec());
        assert_eq!(contents(&model.out), [older]);
        assert!(model.out.join(taken).is_dir());
        assert_eq!(fs::read_dir(&model.out).unwrap().count(), 2);
    }
}

/// The two files of a directory, as the command writes and the crate gives them.
fn expected(model: &Model, on: Date) -> Vec<(PathBuf, Vec<u8>)> {
    let report = fs::read_to_string(&model.report).unwrap();
    let files = generate(&report, flow_model::RULE, on).unwrap();
    vec![
        (model.out.join("request.json"), files.request.into_bytes()),
        (model.out.join("rule.fsl"), files.rule.into_bytes()),
    ]
}

#[trace("FR-281-AC-6")]
#[test]
fn tc_1564_046_the_evaluation_date_decides_which_controls_are_in_force() {
    let model = Model::new();
    flow_model::protect(
        model.site.repo.path(),
        r#"{start: "2026-03-01", end: "2026-09-01"}"#,
    );
    model.report_again();
    let day = |month, day| Date::from_calendar_date(2026, month, day).unwrap();
    let in_force = expected(&model, day(Month::March, 1));
    let ended = expected(&model, day(Month::September, 1));
    assert_ne!(in_force, ended);

    for (date, files) in [("2026-09-01", &ended), ("2026-03-01", &in_force)] {
        let output = model.run(flow_model::RULE, &["--evaluation-date", date]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output).1);
        assert_eq!(&contents(&model.out), files, "{date}");
    }
    let output = model.run(
        flow_model::RULE,
        &["--check", "--evaluation-date", "2026-09-01"],
    );
    let (stdout, stderr) = said(&output);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stdout.contains("rule.fsl"), "{stdout}");

    for date in ["today", "2026-02-30", "2026-9-1", "2026-09-01T12:00:00Z"] {
        for more in [&[][..], &["--check"]] {
            let mut arguments = vec!["--evaluation-date", date];
            arguments.extend(more);
            let output = model.run(flow_model::RULE, &arguments);
            let (stdout, stderr) = said(&output);
            assert_eq!(
                (output.status.code(), stdout.as_str()),
                (Some(1), ""),
                "{date}"
            );
            assert!(stderr.contains("no date as YYYY-MM-DD"), "{stderr}");
            assert_eq!(contents(&model.out), in_force, "{date}");
        }
    }
}

#[trace("FR-281-AC-6")]
#[test]
fn tc_1564_047_without_an_evaluation_date_the_day_is_today() {
    // Each interval is far from today on the side that it is about.
    for (validity, in_force) in [
        (r#"{start: "2000-01-01"}"#, true),
        (r#"{start: "2000-01-01", end: "2001-01-01"}"#, false),
    ] {
        let model = Model::new();
        flow_model::protect(model.site.repo.path(), validity);
        model.report_again();
        let today = expected(&model, OffsetDateTime::now_utc().date());
        let long_ago = Date::from_calendar_date(2000, Month::June, 1).unwrap();
        assert_eq!(today == expected(&model, long_ago), in_force, "{validity}");
        model.write();
        assert_eq!(contents(&model.out), today, "{validity}");
    }
}
