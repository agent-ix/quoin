// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Live help contracts that remain useful independently of the retained-shell captures.

#![allow(
    clippy::expect_used,
    reason = "test assertions deliberately panic to report a broken help contract"
)]

use ix_trace_rs::trace;
use std::process::{Command, Output};

fn invoke(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .output()
        .expect("the native quoin binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("the native shell emits UTF-8")
}

/// `quoin update --help` describes the release-manifest path the code takes,
/// not an npm registry install.
#[trace("FR-022", "FR-102")]
#[test]
fn tc_373_update_help_describes_the_release_manifest_not_an_npm_install() {
    let output = invoke(&["update", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = text(&output.stdout);
    assert!(help.contains("release manifest"), "{help}");
    assert!(help.contains("node_modules"), "{help}");
    assert!(!help.contains("npm install -g to upgrade"), "{help}");
    assert!(!help.contains("registry.npmjs.org"), "{help}");
}

/// The record help describes the collection format and points at the worked example.
#[trace("FR-061", "FR-102")]
#[test]
fn tc_1050_measurement_record_help_describes_the_collection_format() {
    let output = invoke(&["measurement", "record", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = text(&output.stdout);
    for literal in [
        "collectionId",
        "verificationStack",
        "observations",
        "population",
        "sourceState",
        "docs/measurement-walkthrough.md",
    ] {
        assert!(
            help.contains(literal),
            "help must mention {literal}: {help}"
        );
    }
}

/// Both suite producers are advertised and expose their inputs through the evidence routes.
#[trace("FR-102-AC-8")]
#[test]
fn evidence_help_exposes_both_suite_producers() {
    let evidence = invoke(&["evidence", "--help"]);
    assert_eq!(evidence.status.code(), Some(0));
    let help = text(&evidence.stdout);
    for (producer, flags) in [
        ("suite-context", &["--suite", "--nextest-list", "--out"][..]),
        (
            "retain-suite",
            &["--run", "--context", "--matrix", "--out"][..],
        ),
    ] {
        assert!(help.contains(producer), "{producer} missing from {help}");
        let output = invoke(&["evidence", producer, "--help"]);
        assert_eq!(output.status.code(), Some(0), "{producer}");
        let help = text(&output.stdout);
        for flag in flags {
            assert!(help.contains(flag), "{producer} help omits {flag}: {help}");
        }
    }
}

/// The monitor is advertised with its arguments and what its exit code means.
#[trace("FR-280-AC-4")]
#[test]
fn tc_1555_152_evidence_help_describes_the_monitor() {
    let help = text(&invoke(&["evidence", "--help"]).stdout);
    assert!(help.contains("monitor"), "{help}");
    let output = invoke(&["evidence", "monitor", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = text(&output.stdout);
    for literal in [
        "--suite",
        "--source",
        "--request",
        "--discharges",
        "--record",
        "access, sink-write",
        "--input",
        "--join",
        "--from",
        "--to",
        "--grace",
        "--fsl",
        "--replaces-rule",
        "Exit code 0 is a recorded pass in which the rule had something to check.",
    ] {
        assert!(help.contains(literal), "help omits {literal}: {help}");
    }
}

#[trace("FR-281-AC-5")]
#[test]
fn tc_1564_044_evidence_help_describes_the_monitor_rule() {
    let help = text(&invoke(&["evidence", "--help"]).stdout);
    assert!(help.contains("quoin evidence monitor-rule"), "{help}");
    let output = invoke(&["evidence", "monitor-rule", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = text(&output.stdout);
    for literal in [
        "--flow-report <FILE>",
        "--rule <NAME>",
        "--out <DIR>",
        "--check",
        "--evaluation-date <YYYY-MM-DD>",
        "Exit code 0: the files were written or, with --check, are up to date.",
        "Exit code 1: with --check, a file is missing or differs",
    ] {
        assert!(help.contains(literal), "help omits {literal}: {help}");
    }
}
