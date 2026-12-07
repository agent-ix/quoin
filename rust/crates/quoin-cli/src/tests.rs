// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Unit tests for the binary root: routing, help and exit rendering.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures may panic"
)]
use super::*;
use ix_trace_rs::trace;

/// Routes with required inputs that must still render help before validation.
const NATIVE_OWNED_ROUTES: &[&str] = &[
    "quoin advise",
    "quoin anomaly",
    "quoin anomaly check",
    "quoin anomaly refs",
    "quoin anomaly report",
    "quoin assurance",
    "quoin catalog",
    "quoin catalog list",
    "quoin catalog methods",
    "quoin catalog show",
    "quoin catalog validate",
    "quoin change-assurance",
    "quoin change-assurance intake",
    "quoin change-assurance prepare-attestation",
    "quoin change-assurance receipt",
    "quoin change-assurance record-digest",
    "quoin change-assurance recover",
    "quoin change-assurance schema",
    "quoin change-assurance verify-receipt",
    "quoin change-assurance write-record",
    "quoin class",
    "quoin class obligations",
    "quoin completeness",
    "quoin config",
    "quoin config doctor",
    "quoin config edit",
    "quoin config get",
    "quoin config set",
    "quoin design-gate",
    "quoin discharge",
    "quoin dossier",
    "quoin dossier check",
    "quoin dossier export",
    "quoin dossier generate",
    "quoin evidence",
    "quoin evidence approval-subject",
    "quoin evidence audit",
    "quoin evidence export-test-result",
    "quoin evidence facts-from-mappings",
    "quoin evidence gc",
    "quoin evidence inspect-mocks",
    "quoin evidence record",
    "quoin evidence record-composed-proof",
    "quoin evidence record-customer-artifact",
    "quoin evidence record-discharge",
    "quoin evidence record-experiment",
    "quoin evidence record-operational",
    "quoin evidence trust",
    "quoin formal-rules",
    "quoin formal-rules coverage",
    "quoin formal-rules status",
    "quoin formalize",
    "quoin graph",
    "quoin graph change-impact",
    "quoin graph fan-out",
    "quoin matrix",
    "quoin measurement",
    "quoin measurement attach",
    "quoin measurement campaign",
    "quoin measurement campaign run",
    "quoin measurement intervention",
    "quoin measurement operational-release",
    "quoin measurement record",
    "quoin measurement verify",
    "quoin module",
    "quoin module ensure-defaults",
    "quoin module inspect",
    "quoin module install",
    "quoin module list",
    "quoin module remove",
    "quoin plugin",
    "quoin plugin ensure-defaults",
    "quoin plugin inspect",
    "quoin plugin install",
    "quoin plugin list",
    "quoin plugin remove",
    "quoin profile",
    "quoin profile evaluate",
    "quoin release",
    "quoin release snapshot",
    "quoin report",
    "quoin review",
    "quoin risk",
    "quoin risk advise",
    "quoin risk discrepancies",
    "quoin risk-summary",
    "quoin semantic",
    "quoin semantic sweep",
    "quoin selftest",
    "quoin soup",
    "quoin soup promote",
    "quoin soup report",
    "quoin to-plan",
    "quoin update",
    "quoin validate",
    "quoin workflow-invariants",
    "quoin write",
];

#[trace("FR-062", "FR-102")]
#[test]
fn tc_373_graph_without_a_view_keeps_the_retained_description() {
    let response = run([OsString::from("quoin"), OsString::from("graph")])
        .expect("the retained parent command renders");
    assert_eq!(
        response
            .payload
            .get("rendered")
            .and_then(serde_json::Value::as_str),
        Some(GRAPH_DESCRIPTION)
    );
}

#[trace("FR-062", "FR-102")]
#[test]
fn tc_1650_graph_grammar_preserves_the_required_and_repeatable_flags() {
    let matches = command()
        .try_get_matches_from([
            "quoin",
            "graph",
            "change-impact",
            "--export",
            "export.json",
            "--premises",
            "premises.json",
            "--audit",
            "audit.json",
            "--requirement",
            "FR-001",
            "--requirement",
            "FR-002",
            "--relation",
            "requires",
            "--json",
        ])
        .expect("the retained graph grammar parses");
    let (_, graph) = matches.subcommand().expect("graph command");
    let (view, arguments) = graph.subcommand().expect("graph view");
    assert_eq!(view, "change-impact");
    assert_eq!(
        request(arguments, view).expect("request"),
        serde_json::json!({
            "repo": ".",
            "export_path": "export.json",
            "premises_path": "premises.json",
            "audit_path": "audit.json",
            "json": true,
            "requirements": ["FR-001", "FR-002"],
            "relations": ["requires"],
        }),
    );
}

#[trace("FR-062", "FR-102")]
#[test]
fn tc_1650_missing_a_required_graph_input_is_refused_by_the_shell() {
    let error = command().try_get_matches_from([
        "quoin",
        "graph",
        "fan-out",
        "--export",
        "export.json",
        "--premises",
        "premises.json",
    ]);
    assert!(error.is_err());
}

#[trace("FR-016", "FR-062")]
#[test]
fn tc_373_version_requests_keep_the_bare_native_version_surface() {
    for argument in ["--version", "-v", "version"] {
        assert!(is_version_request(&[
            OsString::from("quoin"),
            OsString::from(argument)
        ]));
    }
    assert!(!is_version_request(&[
        OsString::from("quoin"),
        OsString::from("validate")
    ]));
    assert!(
        !build_version().is_empty(),
        "the native version is always present"
    );
}

#[test]
fn tc_1650_root_help_uses_the_native_command_inventory() {
    assert!(is_root_help_request(&[
        OsString::from("quoin"),
        OsString::from("--help")
    ]));
    assert!(!is_root_help_request(&[
        OsString::from("quoin"),
        OsString::from("catalog"),
        OsString::from("--help"),
    ]));
    assert!(is_root_help_request(&[OsString::from("quoin")]));
    help::assert_catalogue_matches(&command());
    assert!(root_usage().contains("class             Report activities required by a requirement's stated software safety class."));
    assert!(root_usage().contains("USAGE\n  $ quoin [COMMAND]"));
}

#[trace("FR-003", "FR-102")]
#[test]
fn tc_1650_help_is_a_successful_stdout_response_not_a_parse_failure() {
    for arguments in [
        vec![OsString::from("quoin"), OsString::from("--help")],
        vec![
            OsString::from("quoin"),
            OsString::from("config"),
            OsString::from("get"),
            OsString::from("--help"),
        ],
    ] {
        let help = run(arguments).expect_err("clap returns a display response");
        assert_eq!(help.exit, 0);
        assert_eq!(help.stream, ShellOutput::Stdout);
        assert!(help.message.contains("Usage:"));
    }
}

#[trace("FR-003", "FR-102")]
#[test]
fn tc_1650_every_native_command_path_accepts_help_before_required_inputs() {
    for route in NATIVE_OWNED_ROUTES {
        let arguments = route
            .split_whitespace()
            .map(OsString::from)
            .chain(std::iter::once(OsString::from("--help")));
        let help = run(arguments)
            .expect_err("every retained route renders help before validating required inputs");
        assert_eq!(help.exit, 0, "{route}");
        assert_eq!(help.stream, ShellOutput::Stdout, "{route}");
        assert!(!help.message.trim().is_empty(), "{route}");
    }
}

#[trace("FR-016", "FR-062")]
#[test]
fn tc_373_global_config_flags_are_accepted_after_a_command_path() {
    let matches = command()
        .try_get_matches_from([
            "quoin",
            "catalog",
            "list",
            "--config-root",
            "/tmp/ix",
            "--no-project-config",
        ])
        .expect("retained global flags parse after subcommands");
    let invocation = invocation::Invocation::from_matches(&matches);
    assert_eq!(
        invocation.config_root().map(std::path::PathBuf::as_path),
        Some(std::path::Path::new("/tmp/ix"))
    );
    assert!(invocation.no_project_config());
}

#[trace("FR-005", "FR-062")]
#[test]
fn tc_373_unknown_commands_name_the_input_and_keep_the_refusal_status() {
    let error = run([OsString::from("quoin"), OsString::from("bogus")])
        .expect_err("unknown command is refused");
    assert_eq!(error.exit, EXIT_UNKNOWN_COMMAND);
    assert!(
        error.message.contains("command bogus not found"),
        "{}",
        error.message
    );
    assert!(
        error.message.contains("Usage: quoin <command> [options]"),
        "{}",
        error.message
    );
    assert!(
        error
            .message
            .contains("Run `quoin <command> --help` for details."),
        "{}",
        error.message
    );
}

#[trace("FR-005", "FR-102")]
#[test]
fn tc_1650_command_failures_keep_the_retained_error_envelope() {
    let error = ShellError::command("write requires <repo_dir>");
    assert_eq!(error.exit, EXIT_COMMAND_FAILURE);
    assert_eq!(error.stream, ShellOutput::Stderr);
    assert_eq!(error.message, "    Error: write requires <repo_dir>");
}

#[trace("FR-062", "FR-102")]
#[test]
fn tc_1650_graph_refusals_keep_the_core_exit_taxonomy() {
    let response = run([
        OsString::from("quoin"),
        OsString::from("graph"),
        OsString::from("fan-out"),
        OsString::from("--export"),
        OsString::from("missing-export.json"),
        OsString::from("--premises"),
        OsString::from("missing-premises.json"),
        OsString::from("--audit"),
        OsString::from("missing-audit.json"),
    ])
    .expect("the parsed shell request reaches the graph operation");
    assert_eq!(response.outcome, Outcome::Refused);
    assert_eq!(response.outcome.code(), 2);
    assert_eq!(response.diagnostics.len(), 1);
}

/// FR-191: only a dossier response marks its report as printable at a status
/// that carries no payload; another command's refusal stays silent on stdout.
#[trace("FR-191")]
#[test]
fn only_a_marked_response_prints_its_report_at_a_failure_status() {
    let marked = serde_json::json!({ "rendered": "{}", (dossier::FAILURE_REPORT): true });
    assert!(is_failure_report(&marked));
    assert!(!is_failure_report(&serde_json::json!({ "rendered": "x" })));
    assert!(!is_failure_report(&serde_json::Value::Null));
    assert!(!is_failure_report(
        &serde_json::json!({ (dossier::FAILURE_REPORT): false })
    ));
}

/// Whether `page` names `word` as a whole token.
fn names(page: &str, word: &str) -> bool {
    page.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|token| token == word)
}

/// What the help page of `command` leaves out, for it and every visible
/// command below it.
fn omissions(command: &Command, route: &mut Vec<String>, found: &mut Vec<String>) {
    let argv = std::iter::once("quoin")
        .chain(route.iter().map(String::as_str))
        .chain(["--help"])
        .map(OsString::from)
        .collect::<Vec<_>>();
    // A route with no captured page is rendered by Clap, which lists its own
    // grammar.
    if let Some(page) = help::retained_help(&argv, "0.0.0")
        && !route.is_empty()
    {
        for argument in command.get_arguments() {
            if let Some(long) = argument.get_long()
                && !argument.is_hide_set()
                && !argument.is_global_set()
                && !matches!(long, "help" | "version")
                && !names(&page, &format!("--{long}"))
            {
                found.push(format!("quoin {} --{long}", route.join(" ")));
            }
        }
        for child in command.get_subcommands() {
            if !child.is_hide_set() && !names(&page, child.get_name()) {
                found.push(format!("quoin {} {}", route.join(" "), child.get_name()));
            }
        }
    }
    for child in command.get_subcommands() {
        if !child.is_hide_set() {
            route.push(child.get_name().to_owned());
            omissions(child, route, found);
            route.pop();
        }
    }
}

#[trace("FR-102-AC-8")]
#[test]
fn every_help_page_names_every_visible_option_and_subcommand() {
    let mut found = Vec::new();
    omissions(&command(), &mut Vec::new(), &mut found);
    assert!(found.is_empty(), "help omits:\n{}", found.join("\n"));
}

/// Whether `command`, or a command below it, takes `--flag`.
fn takes(command: &Command, flag: &str) -> bool {
    matches!(flag, "help" | "version")
        || command
            .get_arguments()
            .any(|argument| argument.get_long() == Some(flag))
        || command.get_subcommands().any(|child| takes(child, flag))
}

/// The `--flag` names in `text`, without their dashes.
fn flags(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter_map(|token| token.strip_prefix("--"))
        .filter(|flag| !flag.is_empty())
}

/// The flags a captured page offers as this command's own: everything in its
/// usage, and the flag each line of a flag list starts with.
fn offered(page: &str) -> Vec<&str> {
    let mut section = "";
    let mut offered = Vec::new();
    for line in page.lines() {
        if !line.is_empty() && !line.starts_with(' ') {
            section = line;
        }
        if section == "USAGE" {
            offered.extend(flags(line));
        } else if section.ends_with("FLAGS") && line.trim_start().starts_with('-') {
            offered.extend(flags(line).take(1));
        }
    }
    offered
}

/// The reverse of the check above: a captured page may not outlive the grammar.
/// Prose may name another command's flag, so it is checked against the whole
/// grammar; what the page offers is checked against its own command.
#[trace("FR-102-AC-8", "FR-102-CON-3")]
#[test]
fn every_captured_help_route_and_flag_exists_in_the_grammar() {
    let capture: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/retained-command-help.json"))
            .expect("the help capture is JSON");
    let mut grammar = command();
    grammar.build();
    let mut served = 0;
    let mut stale = Vec::new();
    for case in capture
        .get("cases")
        .and_then(serde_json::Value::as_array)
        .expect("cases")
    {
        if case["kind"] != "help" {
            continue;
        }
        let words = case["argv"]
            .as_array()
            .expect("argv")
            .iter()
            .map(|word| word.as_str().expect("argv word"))
            .collect::<Vec<_>>();
        let argv = std::iter::once("quoin")
            .chain(words.iter().copied())
            .map(OsString::from)
            .collect::<Vec<_>>();
        let Some(page) = help::retained_help(&argv, "0.0.0") else {
            continue;
        };
        served += 1;
        let route = words
            .iter()
            .take_while(|word| **word != "--help")
            .try_fold(&grammar, |node, word| node.find_subcommand(word));
        let Some(node) = route else {
            stale.push(format!("no command for {words:?}"));
            continue;
        };
        for flag in offered(&page) {
            if !takes(node, flag) {
                stale.push(format!("{words:?} offers --{flag}"));
            }
        }
        for flag in flags(&page) {
            if !takes(&grammar, flag) {
                stale.push(format!("{words:?} names --{flag}"));
            }
        }
    }
    assert!(served > 0, "the capture serves help pages");
    assert!(stale.is_empty(), "stale help:\n{}", stale.join("\n"));
}

#[trace("FR-102-AC-8")]
#[test]
fn evidence_record_help_lists_every_adapter_name() {
    let mut grammar = command();
    let record = grammar
        .find_subcommand_mut("evidence")
        .and_then(|evidence| evidence.find_subcommand_mut("record"))
        .expect("evidence record is registered");
    let help = record.render_help().to_string();
    for adapter in quoin_evidence::adapters::adapter_names() {
        assert!(names(&help, adapter), "{adapter} missing from:\n{help}");
    }
}

#[trace("FR-102-AC-8")]
#[test]
fn soup_help_lists_the_vex_export() {
    let soup = command();
    let soup = soup.find_subcommand("soup").expect("soup is registered");
    let vex = soup.find_subcommand("vex").expect("vex is registered");
    assert!(!vex.is_hide_set());
}
