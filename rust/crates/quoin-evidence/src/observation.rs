// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The execution observation a CI job signs (FR-116): its in-toto predicate,
//! shared by the producer (`quoin observe`) and the host that admits it.
//!
//! Pure: nothing here runs a process, reads a file or authenticates anything.
//! Engineering Assurance `execution-observation-verify` authenticates the signed
//! statement that carries this predicate.

use std::collections::BTreeMap;

use quoin_quire_types::TargetLocus;
use serde::{Deserialize, Serialize};

/// The in-toto predicate type of an execution observation.
pub const PREDICATE_TYPE: &str = "application/vnd.agent-ix.execution-observation.v1+json";
/// The predicate version this build writes and reads.
pub const PREDICATE_VERSION: u64 = 1;

/// The signed predicate of one CI job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionObservation {
    /// Always [`PREDICATE_VERSION`].
    pub version: u64,
    /// The producing job id (`GITHUB_JOB`).
    pub job: String,
    /// The targets the job was asked to produce evidence for.
    pub selection: Selection,
    /// Every sub-invocation, in execution order.
    pub invocations: Vec<Invocation>,
    /// Every documentation example the harness reported.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub doctests: Vec<DoctestCase>,
}

/// The exact requested targets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    /// The FR-078 targets, as the owner selection issued them.
    pub targets: Vec<TargetLocus>,
}

/// A program and the version it reported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    /// The program's name.
    pub name: String,
    /// The version it printed when it was observed.
    pub version: String,
}

/// One observed sub-invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    /// The invocation id, unique within one observation.
    pub id: String,
    /// The gate or act this invocation is part of.
    pub procedure: String,
    /// The full argument vector, program first.
    pub argv: Vec<String>,
    /// The program that ran.
    pub tool: Tool,
    /// The Cargo feature selection the arguments state.
    pub features: Vec<String>,
    /// The allowlisted, non-secret environment values.
    pub env: BTreeMap<String, String>,
    /// Repository paths of the configuration read; the commit binds content.
    pub config_sources: Vec<String>,
    /// The process exit code; absent when it never exited normally.
    pub exit_code: Option<i32>,
    /// What the invocation established.
    pub result: InvocationResult,
}

/// The result of one invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InvocationResult {
    /// Exited zero.
    Pass,
    /// Exited nonzero.
    Fail,
    /// Could not run, or ended without an exit code.
    Error,
    /// Not run.
    Skipped,
}

/// One documentation example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoctestCase {
    /// The harness's name for the example, without its mode suffix.
    pub example: String,
    /// How the example was to be executed.
    pub mode: DoctestMode,
    /// What the harness reported.
    pub outcome: DoctestOutcome,
}

/// The execution mode of a documentation example.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctestMode {
    /// Compiled and run.
    Run,
    /// Expected to be refused by the compiler.
    CompileFail,
    /// Compiled only.
    NoRun,
    /// Marked ignored.
    Ignored,
    /// Listed, not compiled or run.
    Discovered,
}

/// The harness result of a documentation example.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctestOutcome {
    /// The example did what its mode requires.
    Ok,
    /// It did not.
    Failed,
    /// The harness did not run it.
    Ignored,
    /// The harness could not evaluate it.
    Error,
    /// Nothing was executed.
    NotRun,
}

/// The Cargo feature selection an argument vector states, and whether it asks
/// for every feature.
#[must_use]
pub fn cargo_features(argv: &[String]) -> (Vec<String>, bool) {
    let mut features = Vec::new();
    let mut all = false;
    let mut arguments = argv.iter();
    while let Some(argument) = arguments.next() {
        // Arguments after `--` belong to the tool Cargo runs.
        if argument == "--" {
            break;
        }
        let value = if argument == "--features" || argument == "-F" {
            arguments.next().map(String::as_str)
        } else {
            argument.strip_prefix("--features=")
        };
        if let Some(value) = value {
            features.extend(
                value
                    .split([',', ' '])
                    .filter(|feature| !feature.is_empty())
                    .map(ToOwned::to_owned),
            );
        } else if argument == "--all-features" {
            all = true;
        }
    }
    (features, all)
}

/// Read the documentation examples from libtest's stable output: result lines
/// `test <example>[ - <mode>] ... ok|FAILED|ignored`, and `<example>: test`
/// listing lines, which establish discovery only. Reading stops at the
/// `failures:` section, which replays what failing examples printed.
#[must_use]
pub fn parse_libtest_doctests(output: &str) -> Vec<DoctestCase> {
    output
        .lines()
        .take_while(|line| line.trim_end() != "failures:")
        .filter_map(parse_doctest_line)
        .collect()
}

fn parse_doctest_line(line: &str) -> Option<DoctestCase> {
    let line = line.trim_end();
    if let Some(rest) = line.strip_prefix("test ") {
        let (name, status) = rest.rsplit_once(" ... ")?;
        // A doctest name carries its source line; other tests are not examples.
        if !name.contains("(line ") {
            return None;
        }
        let (example, mode) = [
            (" - compile fail", DoctestMode::CompileFail),
            (" - compile", DoctestMode::NoRun),
            (" - should panic", DoctestMode::Run),
        ]
        .iter()
        .find_map(|(suffix, mode)| name.strip_suffix(suffix).map(|example| (example, *mode)))
        .unwrap_or((name, DoctestMode::Run));
        let (mode, outcome) = match status {
            "ok" => (mode, DoctestOutcome::Ok),
            "FAILED" => (mode, DoctestOutcome::Failed),
            status if status == "ignored" || status.starts_with("ignored,") => {
                (DoctestMode::Ignored, DoctestOutcome::Ignored)
            }
            _ => (mode, DoctestOutcome::Error),
        };
        return Some(DoctestCase {
            example: example.to_owned(),
            mode,
            outcome,
        });
    }
    let example = line.strip_suffix(": test")?;
    example.contains("(line ").then(|| DoctestCase {
        example: example.to_owned(),
        mode: DoctestMode::Discovered,
        outcome: DoctestOutcome::NotRun,
    })
}
