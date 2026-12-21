// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native rendering for the retained root help contract.
//!
//! Clap owns argument grammar.  Its default root renderer does not preserve
//! the oclif topic/command catalogue that users see before choosing a command,
//! so that small presentation boundary is explicit here.  The catalogue is
//! deliberately checked against the actual Clap command inventory below: it
//! cannot silently become a second, stale command registry.

use std::ffi::OsString;

#[cfg(test)]
use clap::Command;

const DESCRIPTION: &str = "Spec-driven development for Claude Code — author validated, ISO/IEC/IEEE 29148-aligned specs, then plan and build against them.";

const TOPICS: &[(&str, &str)] = &[
    (
        "assurance",
        "Render the assurance case: claim → argument → evidence, from\n                    the store.",
    ),
    (
        "catalog",
        "Inspect the active artifact/object catalog (list, show,\n                    validate).",
    ),
    (
        "change-assurance",
        "Form, retain, and verify change-assurance evidence from\n                    explicit inputs.",
    ),
    (
        "config",
        "Read and store quoin configuration (get, set, edit, doctor).",
    ),
    (
        "evidence",
        "The evidence store — what actually ran, and against which\n                    statement (record, gc, export-test-result).",
    ),
    ("formalize", "Draft and QSL-check a formalization proposal."),
    (
        "formal-rules",
        "Read formal-rule approval state and formalization coverage.",
    ),
    ("graph", "Read-only evidence-graph analysis views."),
    (
        "measurement",
        "Record plan-validated QA measurements as atomic producer\n                    collections.",
    ),
    (
        "module",
        "Install and manage user/community spec modules (list,\n                    install, remove, inspect, doctor, ensure-defaults).",
    ),
    (
        "semantic",
        "Classify every Markdown artifact's Properties form across\n                    corpus roots (FR-074).",
    ),
];

const COMMANDS: &[(&str, &str)] = &[
    (
        "advise",
        "Recommend a verification method for each obligation, from\n                    the catalog.",
    ),
    (
        "anomaly",
        "Check anomaly status history and list the anomalies\n                    that name an id.",
    ),
    (
        "assurance",
        "Render the assurance case: claim → argument → evidence, from\n                    the store.",
    ),
    (
        "catalog",
        "List the active artifact/object catalog modules.",
    ),
    (
        "change-assurance",
        "Form, retain, and verify change-assurance evidence from\n                    explicit inputs.",
    ),
    (
        "class",
        "Report activities required by a requirement's stated software safety class.",
    ),
    (
        "completeness",
        "Report which declared vocabulary values no requirement owns,\n                    and judge the excuses.",
    ),
    ("config", "Read a stored quoin config value."),
    ("design-gate", "Start the Quoin design-gate workflow."),
    (
        "discharge",
        "Partition binding clauses into direct evidence,\n                    dispositions, and open work.",
    ),
    ("dossier", crate::dossier::ABOUT),
    ("effective-access", crate::effective_access::ABOUT),
    ("entitlement-snapshots", crate::entitlement_snapshots::ABOUT),
    ("events", crate::events::ABOUT),
    ("import", crate::reqif_import::ABOUT),
    (
        "evidence",
        "The evidence store — what actually ran, and against which\n                    statement (record, gc, export-test-result).",
    ),
    ("field-lineage", crate::field_lineage::ABOUT),
    ("formalize", "Draft and QSL-check a formalization proposal."),
    (
        "formal-rules",
        "Read formal-rule approval state and formalization coverage.",
    ),
    ("graph", "Read-only evidence-graph analysis views."),
    ("matrix", crate::matrix::ABOUT),
    (
        "measurement",
        "Record and inspect versioned QA measurements.",
    ),
    ("module", crate::module::ABOUT),
    ("observe", crate::observe::ABOUT),
    ("profile", "Evaluate the selected source profile."),
    ("release", crate::release::ABOUT),
    (
        "report",
        "Render QA plans and measurements from the evidence store.",
    ),
    ("review", "Run a composite spec review workflow."),
    ("risk", crate::risk::ABOUT),
    ("risk-summary", crate::risk::SUMMARY_ABOUT),
    ("selftest", crate::selftest::ABOUT),
    ("soup", crate::soup::ABOUT),
    (
        "to-plan",
        "Convert accepted requirements into an implementation plan.",
    ),
    (
        "update",
        "Check for and install the latest published quoin.",
    ),
    (
        "validate",
        "Validate repository QA gates and report located defects.",
    ),
    (
        "validation",
        "Generate a validation report or inspect supplier feature ratings.",
    ),
    (
        "write",
        "Build an authoring pack for spec files an agent is about to\n                    create or edit.",
    ),
];

pub(crate) fn root_usage(version: &str) -> String {
    format!(
        "{DESCRIPTION}\n\nVERSION\n  @agent-ix/quoin/{version}\n\nUSAGE\n  $ quoin [COMMAND]\n\nTOPICS\n{}\n\nCOMMANDS\n{}",
        render_entries(TOPICS),
        render_entries(COMMANDS),
    )
}

/// The retained shell's captured help pages, compiled into the native binary.
///
/// Help is a presentation contract: oclif's paragraphs, wrapping and section
/// order are not derivable from Clap's grammar metadata. The Stage 8 capture is
/// a finite, provenance-bearing record of those pages; keeping it as native
/// data lets Stage 9 remove oclif without replacing one renderer with a second
/// implementation that merely approximates it. Clap still validates every
/// command invocation — this table is consulted only for an exact help route.
const RETAINED_HELP: &str = include_str!("../tests/fixtures/retained-command-help.json");

/// Return a captured retained help page for this exact argv, if it has one.
///
/// The short spelling is a grammar alias for `--help`, even though the capture
/// records only the canonical spelling. Any other shape remains Clap's normal
/// parsing path.
pub(crate) fn retained_help(arguments: &[OsString], version: &str) -> Option<String> {
    let argv = arguments
        .get(1..)?
        .iter()
        .map(|argument| {
            argument
                .to_str()
                .map_or_else(|| "\0".to_owned(), ToOwned::to_owned)
        })
        .map(|argument| {
            if argument == "-h" {
                "--help".to_owned()
            } else {
                argument
            }
        })
        .collect::<Vec<_>>();
    // These workflows now require an explicit installed-skill path. Render
    // their current Clap grammar instead of the historical bundled-flow page.
    if matches!(argv.as_slice(), [name, flag] if matches!(name.as_str(), "formalize" | "review" | "to-plan") && flag == "--help")
    {
        return None;
    }
    // These routes gained current native options after the retained help was
    // captured. Render their Clap metadata so policy inputs are discoverable.
    if matches!(
        argv.as_slice(),
        [command, flag] if command == "matrix" && flag == "--help"
    ) || matches!(
        argv.as_slice(),
        [topic, command, flag]
            if topic == "evidence" && command == "audit" && flag == "--help"
    ) {
        return None;
    }
    let retained = serde_json::from_str::<serde_json::Value>(RETAINED_HELP).ok()?;
    let cases = retained.get("cases")?.as_array()?;
    let page = cases.iter().find(|case| {
        case.get("kind")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|kind| kind == "help")
            && case
                .get("argv")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|recorded| {
                    recorded
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .eq(argv.iter().map(String::as_str))
                })
    })?;
    let stdout = page.get("stdout")?.as_str()?;
    Some(stdout.replace(
        "@agent-ix/quoin/<VERSION>",
        &format!("@agent-ix/quoin/{version}"),
    ))
}

/// The oclif `command_not_found` hook's compact actionable refusal.
pub(crate) fn unknown_command(name: &str) -> String {
    format!(
        " ›   Error: command {name} not found\n ›\n ›   Usage: quoin <command> [options]\n ›\n ›   Commands: advise, anomaly, assurance, catalog, change-assurance, class, completeness, \n ›   config, design-gate, discharge, evidence, formalize, formal-rules, graph, matrix, measurement, module, \n ›   release, report, review, risk, risk-summary, semantic, soup, to-plan, update, validate, validation, write\n ›\n ›   Run `quoin <command> --help` for details."
    )
}

/// Render oclif's aggregate missing-flag refusal from Clap's listed options.
///
/// Clap already determines which required flags are absent; this function owns
/// only the retained shell presentation and stable alphabetical ordering.
pub(crate) fn missing_required_flags(clap_error: &str) -> Option<String> {
    let mut flags = clap_error
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("--"))
        .filter_map(|flag| flag.split_whitespace().next())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    flags.sort_unstable();
    flags.dedup();
    (!flags.is_empty()).then(|| {
        format!(
            " ›   Error: The following errors occurred:\n{}\n ›   See more help with --help",
            flags
                .iter()
                .map(|flag| format!(" ›     Missing required flag {flag}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    })
}

fn render_entries(entries: &[(&str, &str)]) -> String {
    entries
        .iter()
        // Oclif reserves a 17-character command field after the two-space
        // indent, then emits one separating space.  Continuation lines in the
        // retained descriptions therefore begin at column 21 as well.
        .map(|(name, description)| format!("  {name:<17} {description}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
pub(crate) fn assert_catalogue_matches(command: &Command) {
    let mut actual = command
        .get_subcommands()
        .filter(|subcommand| !subcommand.is_hide_set())
        .map(Command::get_name)
        .collect::<Vec<_>>();
    actual.sort_unstable();

    let mut documented = COMMANDS
        .iter()
        .map(|(name, _)| *name)
        .chain(["semantic"])
        .collect::<Vec<_>>();
    documented.sort_unstable();
    assert_eq!(
        documented, actual,
        "root help catalogue must cover native commands"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_1650_root_help_preserves_the_retained_sections_and_version_contract() {
        let rendered = root_usage("0.23.1-test");
        assert!(rendered.starts_with(DESCRIPTION));
        assert!(rendered.contains("VERSION\n  @agent-ix/quoin/0.23.1-test"));
        assert!(rendered.contains("USAGE\n  $ quoin [COMMAND]"));
        assert!(rendered.contains("TOPICS\n  assurance"));
        assert!(rendered.contains("COMMANDS\n  advise"));
    }

    #[test]
    fn tc_1650_missing_flags_use_the_retained_aggregate_refusal() {
        let clap = "error: the following required arguments were not provided:\n  --export <JSON>\n  --premises <JSON>\n  --audit <JSON>\n";
        assert_eq!(
            missing_required_flags(clap),
            Some(
                " ›   Error: The following errors occurred:\n ›     Missing required flag audit\n ›     Missing required flag export\n ›     Missing required flag premises\n ›   See more help with --help".to_owned()
            )
        );
    }
}
