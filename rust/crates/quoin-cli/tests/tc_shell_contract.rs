// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Observable native-shell contracts that a parser unit test cannot prove.

#![allow(
    clippy::expect_used,
    reason = "test assertions deliberately panic to report a failed command contract"
)]

use std::process::{Command, Output};

use ix_trace_rs::trace;

fn invoke(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .output()
        .expect("the native quoin binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("the native shell emits UTF-8")
}

/// The root help response keeps the retained stdout-only shell contract and
/// advertises the native command inventory, not Clap's synthetic help route.
#[trace("FR-003", "FR-102")]
#[test]
fn tc_1650_root_help_is_a_successful_stdout_catalogue() {
    let output = invoke(&["--help"]);
    assert!(output.status.success(), "stderr: {}", text(&output.stderr));
    assert_eq!(output.stderr.len(), 0);
    let stdout = text(&output.stdout);
    assert!(stdout.starts_with("Spec-driven development for Claude Code"));
    assert!(stdout.contains("VERSION\n  @agent-ix/quoin/"));
    assert!(stdout.contains("USAGE\n  $ quoin [COMMAND]"));
    assert!(stdout.contains("TOPICS\n  assurance"));
    assert!(stdout.contains("COMMANDS\n  advise"));
    assert!(!stdout.contains("help            "));
}

/// No command, and help for a command that does not exist, both print the root
/// usage on stdout.
#[trace("FR-003-AC-1", "FR-003-AC-3")]
#[test]
fn no_command_and_help_for_an_unknown_command_print_the_root_usage() {
    let root = invoke(&["--help"]);
    assert!(root.status.success(), "stderr: {}", text(&root.stderr));
    for arguments in [
        &[][..],
        &["not-a-command", "--help"],
        &["not-a-command", "-h"],
    ] {
        let output = invoke(arguments);
        assert!(output.status.success(), "{arguments:?}");
        assert_eq!(output.stderr.len(), 0, "{arguments:?}");
        assert_eq!(text(&output.stdout), text(&root.stdout), "{arguments:?}");
    }
}

/// A recognised command answers `--help` and `-h` with its own help text.
#[trace("FR-003-AC-2")]
#[test]
fn a_recognised_command_prints_its_own_help() {
    let root = text(&invoke(&["--help"]).stdout);
    for command in [
        "write",
        "catalog",
        "plugin",
        "formalize",
        "review",
        "to-plan",
        "design-gate",
    ] {
        let usage = format!("quoin {command}");
        for flag in ["--help", "-h"] {
            let output = invoke(&[command, flag]);
            assert!(output.status.success(), "{command} {flag}");
            let stdout = text(&output.stdout);
            assert!(stdout.contains(&usage), "{command} {flag}: {stdout}");
            assert_ne!(stdout, root, "{command} {flag}");
        }
    }
}

/// An unknown `plugin` subcommand is refused like any other unknown command.
#[trace("FR-005-AC-3")]
#[test]
fn an_unknown_plugin_subcommand_is_refused_with_usage() {
    let output = invoke(&["plugin", "not-a-command"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.len(), 0);
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("command plugin:not-a-command not found"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: quoin <command> [options]"),
        "{stderr}"
    );
}

/// Unknown command refusals are not parser-success output: they retain exit 2
/// and send the unresolved name and a usable command catalog to stderr.
#[trace("FR-005", "FR-102", "FR-005-AC-1", "FR-102-AC-5")]
#[test]
fn tc_1650_unknown_command_is_a_stderr_refusal_with_the_root_catalogue() {
    let output = invoke(&["not-a-command"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.len(), 0);
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("command not-a-command not found"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: quoin <command> [options]"),
        "{stderr}"
    );
    assert!(
        stderr.contains("validation") && stderr.contains("write"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Run `quoin <command> --help` for details."),
        "{stderr}"
    );
}

/// Oclif reports the entire unresolved command path with colon separators,
/// while excluding flags from that identity.
#[trace("FR-005", "FR-102", "FR-005-AC-2")]
#[test]
fn tc_1650_nested_unknown_command_keeps_the_oclif_path_identity() {
    let output = invoke(&["catalog", "not-a-command", "--format", "json"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stdout.len(), 0);
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("command catalog:not-a-command not found"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: quoin <command> [options]"),
        "{stderr}"
    );
    assert!(
        stderr.contains("validation") && stderr.contains("write"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Run `quoin <command> --help` for details."),
        "{stderr}"
    );
}

/// Every captured invocation is still parsed, and ends with its captured exit
/// status.
#[trace("FR-102-AC-2")]
#[test]
fn every_captured_invocation_keeps_its_exit_status() {
    let capture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/retained-command-help.json"))
            .expect("the capture is JSON");
    let scratch = tempfile::tempdir().expect("scratch directory");
    let mut mismatches = Vec::new();
    let cases = capture
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .expect("captured cases");
    assert_ne!(cases.len(), 0, "the capture holds no case");
    for case in cases {
        let argv = case
            .get("argv")
            .and_then(serde_json::Value::as_array)
            .expect("argv")
            .iter()
            .map(|word| word.as_str().expect("argv word"))
            .collect::<Vec<_>>();
        // A help capture records no status: help succeeds.
        let expected = case
            .get("exit")
            .or_else(|| case.get("status"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(&argv)
            .current_dir(scratch.path())
            .env("HOME", scratch.path())
            .env("IX_HOME", scratch.path().join("ix-home"))
            .env_remove("IX_CONFIG_ROOT")
            .output()
            .expect("the native quoin binary runs");
        if output.status.code().map(i64::from) != Some(expected) {
            mismatches.push(format!(
                "{argv:?}: expected {expected}, got {:?}: {}",
                output.status.code(),
                text(&output.stderr)
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
