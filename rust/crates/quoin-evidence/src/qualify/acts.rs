// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The producer definitions of the executed-gate and executed-doctest acts
//! (FR-116), and the premises each reads from the observed invocations.
//!
//! A definition is Quoin-owned source, never a caller's file: a caller that
//! could write the definition could also write the answer.

use std::collections::BTreeSet;
use std::path::Path;

use ix_trace_rs::implements;

use super::premises::refusal;
use super::{
    Cause, CiExecution, ExecutionAssociation, Premise, Refusal, RunLocator, RunObservation,
    WorkspaceMembers,
};
use crate::observation::{
    DoctestMode, DoctestOutcome, Invocation, InvocationResult, Tool, cargo_features,
};

/// The declared method an executed doctest discharges.
pub const DOCTEST_METHOD: &str = "Test";
/// The invocation procedure of a doctest run.
pub const DOCTEST_PROCEDURE: &str = "doctest";
/// The workflow that produces execution observations.
pub(super) const OBSERVATION_WORKFLOW: &str = ".github/workflows/evidence-observation.yml";
/// The only lint arguments a lane passes to Clippy.
const DENY_WARNINGS: [&str; 2] = ["-D", "warnings"];
/// The `RUSTFLAGS`-style values that change no lint level but deny warnings.
const ADMITTED_RUSTFLAGS: [&str; 4] = ["", "-D warnings", "-Dwarnings", "-D\u{1f}warnings"];

/// The second doctest pass, run only to compare the error codes `compile_fail`
/// examples declare.
pub const DOCTEST_CODES_PROCEDURE: &str = "doctest-error-codes";
/// Variables that put another program in place of the compiler.
const REPLACED_COMPILER: [&str; 6] = [
    "CARGO_BUILD_RUSTC",
    "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    "CARGO_BUILD_RUSTC_WRAPPER",
    "RUSTC",
    "RUSTC_WORKSPACE_WRAPPER",
    "RUSTC_WRAPPER",
];
/// `cargo test --doc` flags that select what is built and print nothing more.
const DOCTEST_SWITCHES: [&str; 10] = [
    "--all",
    "--all-features",
    "--doc",
    "--frozen",
    "--locked",
    "--no-default-features",
    "--no-fail-fast",
    "--offline",
    "--release",
    "--workspace",
];
/// The same, for flags that take a value.
const DOCTEST_OPTIONS: [&str; 10] = [
    "--exclude",
    "--features",
    "--jobs",
    "--manifest-path",
    "--package",
    "--profile",
    "--target-dir",
    "-F",
    "-j",
    "-p",
];

fn set(invocation: &Invocation, name: &str) -> bool {
    invocation
        .env
        .get(name)
        .is_some_and(|value| !value.is_empty())
}

/// Exactly `cargo test --doc` with selection flags. Anything else, `--` and
/// what follows it included, can print a result line an example chose
/// (`--nocapture`, `--show-output`) or run nothing (`--no-run`, `--list`).
#[implements("FR-116-AC-5")]
fn plain_doctest_command(argv: &[String]) -> bool {
    let mut arguments = argv.iter().map(String::as_str);
    let cargo = arguments
        .next()
        .and_then(|program| Path::new(program).file_name());
    let mut arguments = arguments
        .skip_while(|argument| argument.starts_with('+'))
        .peekable();
    if cargo != Some("cargo".as_ref()) || arguments.next() != Some("test") {
        return false;
    }
    let mut documentation = false;
    while let Some(argument) = arguments.next() {
        documentation |= argument == "--doc";
        if DOCTEST_SWITCHES.contains(&argument) {
            continue;
        }
        if DOCTEST_OPTIONS.contains(&argument) {
            if arguments.next().is_none() {
                return false;
            }
        } else if !argument
            .split_once('=')
            .is_some_and(|(name, _)| DOCTEST_OPTIONS.contains(&name))
        {
            return false;
        }
    }
    documentation
}

/// Whether the environment can change what the doctest harness prints or runs.
#[implements("FR-116-AC-5")]
fn rewrites_doctest_output(invocation: &Invocation) -> bool {
    invocation.env.iter().any(|(name, value)| {
        let flags = name.ends_with("RUSTDOCFLAGS") && !ADMITTED_RUSTFLAGS.contains(&value.as_str());
        let uncaptured = name == "RUST_TEST_NOCAPTURE" && value != "0";
        let runner = name.starts_with("CARGO_TARGET_") && name.ends_with("_RUNNER");
        let replaced = REPLACED_COMPILER.contains(&name.as_str())
            || name == "RUSTDOC"
            || name == "CARGO_BUILD_RUSTDOC";
        flags || uncaptured || ((runner || replaced) && !value.is_empty())
    })
}

/// Whether the error codes of `compile_fail` examples were compared: by nightly
/// runs, or by a second pass of the same command under `RUSTC_BOOTSTRAP=1`. A
/// stable rustdoc passes such an example on any compiler refusal.
#[implements("FR-116-AC-5")]
fn error_codes_checked(runs: &[&Invocation], checks: &[&Invocation]) -> bool {
    let nightly = runs.iter().all(|run| run.tool.version.contains("-nightly"));
    nightly
        || (!checks.is_empty()
            && checks.iter().all(|check| {
                check.result != InvocationResult::Error
                    && check
                        .env
                        .get("RUSTC_BOOTSTRAP")
                        .is_some_and(|value| value == "1")
                    && runs.iter().any(|run| run.argv == check.argv)
            }))
}

/// One required sub-invocation of a gate: `cargo clippy`, exactly the stated
/// arguments and features, then `-- -D warnings`.
#[derive(Debug, PartialEq, Eq)]
pub struct Lane {
    /// The lane's invocation id.
    pub id: &'static str,
    /// Argument runs that must appear, each contiguous.
    pub arguments: &'static [&'static [&'static str]],
    /// Arguments the definition also allows.
    pub optional: &'static [&'static str],
    /// The exact feature selection.
    pub features: &'static [&'static str],
}

/// The approved producer definition of one gate-shaped obligation.
#[derive(Debug, PartialEq, Eq)]
pub struct GateDefinition {
    /// The definition's identity and version.
    pub identity: &'static str,
    /// The repository whose CI runs the gate.
    pub repository: &'static str,
    /// The obligation the gate discharges.
    pub obligation: &'static str,
    /// The invocation procedure naming the gate.
    pub procedure: &'static str,
    /// The workflow whose run observes the gate.
    pub workflow: &'static str,
    /// Every lane that must have run and passed.
    pub lanes: &'static [Lane],
}

/// `make lint` of Contract IR FR-038-AC-195: both warnings-denied Clippy lanes.
pub const IR_MAKE_LINT: GateDefinition = GateDefinition {
    identity: "ir-make-lint/1",
    repository: "agent-ix/filament-contract-ir",
    obligation: "FR-038-AC-195",
    procedure: "make-lint",
    workflow: OBSERVATION_WORKFLOW,
    lanes: &[
        Lane {
            id: "clippy-workspace",
            arguments: &[&["--workspace"], &["--all-targets"]],
            optional: &["--locked"],
            features: &["conformance-cli"],
        },
        Lane {
            id: "clippy-model",
            arguments: &[&["-p", "filament-contract-model"]],
            optional: &["--locked"],
            features: &[],
        },
    ],
};

const GATES: &[&GateDefinition] = &[&IR_MAKE_LINT];

/// Which approved act a passing candidate is judged as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActKind {
    Analysis,
    Gate(&'static GateDefinition),
    Doctest,
}

impl ActKind {
    pub(super) const fn definition(self) -> &'static str {
        match self {
            Self::Analysis => super::PRODUCER_DEFINITION,
            Self::Gate(definition) => definition.identity,
            Self::Doctest => "doctest-act/1",
        }
    }

    /// The FR-093 decision that must permit this act's positive use.
    pub(super) const fn use_decision(self) -> &'static str {
        match self {
            Self::Analysis => super::POSITIVE_USE_DECISION,
            Self::Gate(_) => super::GATE_USE_DECISION,
            Self::Doctest => super::DOCTEST_USE_DECISION,
        }
    }
}

/// The act a candidate is judged as: a gate definition of this repository's
/// obligation, an executed doctest when a Test obligation's run observed
/// documentation examples, otherwise the analysis act, which refuses a method
/// it does not discharge.
pub(super) fn act_kind(
    obligation: &str,
    declared_method: Option<&str>,
    repository: Option<&str>,
    observation: &RunObservation,
) -> ActKind {
    if declared_method == Some(super::ANALYSIS_METHOD)
        && let Some(definition) = GATES.iter().find(|definition| {
            definition.obligation == obligation && repository == Some(definition.repository)
        })
    {
        return ActKind::Gate(definition);
    }
    if declared_method == Some(DOCTEST_METHOD)
        && matches!(
            &observation.execution,
            Some(ExecutionAssociation::Ci(ci)) if !ci.observation.doctests.is_empty()
        )
    {
        return ActKind::Doctest;
    }
    ActKind::Analysis
}

/// Remove the first contiguous `run` from `arguments`.
fn take_run(arguments: &mut Vec<&str>, run: &[&str]) -> bool {
    let found = (!run.is_empty())
        .then(|| {
            arguments
                .windows(run.len())
                .position(|window| window == run)
        })
        .flatten();
    let Some(at) = found else {
        return false;
    };
    arguments.drain(at..at + run.len());
    true
}

/// The invocation is `cargo clippy` with exactly what the lane states: no other
/// program, no further flag and no lint level besides denied warnings.
fn matches_lane(invocation: &Invocation, lane: &Lane) -> bool {
    let argv = &invocation.argv;
    let program = argv
        .first()
        .and_then(|program| Path::new(program).file_name());
    if program != Some("cargo".as_ref()) || invocation.tool.name != "cargo-clippy" {
        return false;
    }
    let Some(separator) = argv.iter().position(|argument| argument == "--") else {
        return false;
    };
    let (cargo, lint) = argv.split_at(separator);
    if !lint.iter().skip(1).eq(DENY_WARNINGS.iter()) {
        return false;
    }
    let mut rest = Vec::new();
    let mut arguments = cargo.iter().skip(1).map(String::as_str);
    if arguments.next() != Some("clippy") {
        return false;
    }
    while let Some(argument) = arguments.next() {
        if argument == "--features" || argument == "-F" {
            // Read by `cargo_features`; its value is not a further argument.
            arguments.next();
        } else if !argument.starts_with("--features=") && !lane.optional.contains(&argument) {
            rest.push(argument);
        }
    }
    let (features, _) = cargo_features(argv);
    lane.arguments.iter().all(|run| take_run(&mut rest, run))
        && rest.is_empty()
        && features.iter().map(String::as_str).collect::<BTreeSet<_>>()
            == lane.features.iter().copied().collect::<BTreeSet<_>>()
}

/// Whether the environment sets a compiler flag that can change a lint level,
/// another compiler or wrapper, or another Clippy configuration.
fn overrides_lints(invocation: &Invocation) -> bool {
    let flags = invocation.env.iter().any(|(name, value)| {
        name.ends_with("RUSTFLAGS")
            && name != "RUSTDOCFLAGS"
            && !ADMITTED_RUSTFLAGS.contains(&value.as_str())
    });
    flags
        || set(invocation, "CLIPPY_CONF_DIR")
        || REPLACED_COMPILER.iter().any(|name| set(invocation, name))
}

const fn result_cause(result: InvocationResult) -> Option<Cause> {
    match result {
        InvocationResult::Pass => None,
        InvocationResult::Fail => Some(Cause::Failed),
        InvocationResult::Error => Some(Cause::Errored),
        InvocationResult::Skipped => Some(Cause::Skipped),
    }
}

/// Every required lane ran under its required arguments and features, and every
/// sub-invocation of the gate passed. Returns the observed tool.
#[implements("FR-116-AC-3", "FR-116-AC-4", "FR-116-AC-10")]
pub(super) fn gate_premises<'a>(
    definition: &GateDefinition,
    ci: Option<&'a CiExecution>,
    members: Option<&WorkspaceMembers>,
    locator: &RunLocator,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<&'a Tool> {
    let premise = Premise::ToolAndConfiguration;
    let mut refuse = |cause, reason: String| {
        refusals.push(refusal(cause, premise, locator, &reason));
    };
    let Some(ci) = ci else {
        refuse(
            Cause::Unevaluated,
            "no observed gate invocation exists for this record".into(),
        );
        return None;
    };
    let invocations = ci
        .observation
        .invocations
        .iter()
        .filter(|invocation| invocation.procedure == definition.procedure)
        .collect::<Vec<_>>();
    let mut sound = true;
    for (index, invocation) in invocations.iter().enumerate() {
        if invocations
            .iter()
            .skip(index + 1)
            .any(|other| other.id == invocation.id && other.argv != invocation.argv)
        {
            sound = false;
            refuse(
                Cause::QualificationRejected,
                format!(
                    "invocation id {} is reused with different arguments",
                    invocation.id
                ),
            );
        }
        if let Some(cause) = result_cause(invocation.result) {
            sound = false;
            refuse(
                cause,
                format!("sub-invocation {} did not pass", invocation.id),
            );
        }
        if overrides_lints(invocation) {
            sound = false;
            refuse(
                Cause::QualificationRejected,
                format!(
                    "sub-invocation {} ran under flags, a wrapper or a configuration that change what is linted",
                    invocation.id
                ),
            );
        }
    }
    let mut tool = None::<&Tool>;
    for lane in definition.lanes {
        let Some(matched) = invocations
            .iter()
            .find(|invocation| matches_lane(invocation, lane))
        else {
            sound = false;
            if invocations
                .iter()
                .any(|invocation| invocation.id == lane.id)
            {
                refuse(
                    Cause::QualificationRejected,
                    format!(
                        "invocation {} is not the defined cargo clippy command and feature selection",
                        lane.id
                    ),
                );
            } else {
                refuse(
                    Cause::Absent,
                    format!("required lane {} was not executed", lane.id),
                );
            }
            continue;
        };
        if tool.is_some_and(|tool| *tool != matched.tool) {
            sound = false;
            refuse(
                Cause::QualificationRejected,
                "the lanes ran under different tool versions".into(),
            );
        }
        tool = Some(&matched.tool);
        provenance.push(format!("lane:{}:{}", lane.id, matched.argv.join(" ")));
    }
    if sound && !workspace_covered(members, &invocations, locator, refusals) {
        sound = false;
    }
    if !sound {
        return None;
    }
    tool
}

/// The candidate entry's example was compiled and executed and did what its
/// mode requires. Returns the observed tool.
#[implements("FR-116-AC-5")]
pub(super) fn doctest_premises<'a>(
    ci: Option<&'a CiExecution>,
    members: Option<&WorkspaceMembers>,
    locator: &RunLocator,
    provenance: &mut Vec<String>,
    refusals: &mut Vec<Refusal>,
) -> Option<&'a Tool> {
    let premise = Premise::ToolAndConfiguration;
    let mut refuse = |cause, reason: String| {
        refusals.push(refusal(cause, premise, locator, &reason));
    };
    let Some(ci) = ci else {
        refuse(
            Cause::Unevaluated,
            "no observed doctest invocation exists for this record".into(),
        );
        return None;
    };
    let example = &locator.entry;
    let mut cases = ci
        .observation
        .doctests
        .iter()
        .filter(|case| &case.example == example);
    let Some(case) = cases.next() else {
        refuse(
            Cause::Absent,
            format!("the harness reported no example {example}"),
        );
        return None;
    };
    if cases.next().is_some() {
        refuse(
            Cause::RecordConflict,
            format!("the harness reported example {example} more than once"),
        );
        return None;
    }
    let not_executed = match (case.mode, case.outcome) {
        (_, DoctestOutcome::Failed) => Some((Cause::Failed, "failed")),
        (_, DoctestOutcome::Error) => Some((Cause::Errored, "errored")),
        (DoctestMode::Ignored, _) | (_, DoctestOutcome::Ignored) => {
            Some((Cause::Skipped, "was ignored"))
        }
        (DoctestMode::Discovered, _) => Some((Cause::Absent, "was only discovered")),
        (DoctestMode::NoRun, _) => Some((Cause::Unevaluated, "was compiled only (no_run)")),
        (_, DoctestOutcome::NotRun) => Some((Cause::Unevaluated, "was not run")),
        (DoctestMode::Run | DoctestMode::CompileFail, DoctestOutcome::Ok) => None,
    };
    if let Some((cause, what)) = not_executed {
        refuse(cause, format!("example {example} {what}"));
        return None;
    }
    let observed = |procedure: &str| {
        ci.observation
            .invocations
            .iter()
            .filter(|invocation| invocation.procedure == procedure)
            .collect::<Vec<_>>()
    };
    let runs = observed(DOCTEST_PROCEDURE);
    let checks = observed(DOCTEST_CODES_PROCEDURE);
    let Some(invocation) = runs.first().copied() else {
        refuse(
            Cause::Unevaluated,
            "no doctest invocation was observed".into(),
        );
        return None;
    };
    if let Some(cause) = runs.iter().find_map(|run| result_cause(run.result)) {
        refuse(cause, "the doctest invocation did not pass".into());
        return None;
    }
    if runs
        .iter()
        .chain(&checks)
        .any(|run| !plain_doctest_command(&run.argv) || rewrites_doctest_output(run))
    {
        refuse(
            Cause::QualificationRejected,
            "a doctest invocation is not a plain cargo test --doc whose output only the harness writes"
                .into(),
        );
        return None;
    }
    if runs.iter().any(|run| set(run, "RUSTC_BOOTSTRAP")) {
        refuse(
            Cause::QualificationRejected,
            "the examples ran under RUSTC_BOOTSTRAP, which changes what they prove".into(),
        );
        return None;
    }
    if case.mode == DoctestMode::CompileFail && !error_codes_checked(&runs, &checks) {
        refuse(
            Cause::Unevaluated,
            format!("the toolchain did not check any error code example {example} declares"),
        );
        return None;
    }
    if !workspace_covered(members, &runs, locator, refusals) {
        return None;
    }
    provenance.push(format!("doctest:{example}"));
    Some(&invocation.tool)
}

/// The package selection the arguments before `--` state.
#[derive(Default)]
struct Selection {
    named: BTreeSet<String>,
    excluded: BTreeSet<String>,
    workspace: bool,
    /// A `--manifest-path`, which selects whichever package that manifest
    /// belongs to.
    manifest: bool,
}

fn selection(argv: &[String]) -> Selection {
    let mut found = Selection::default();
    let mut arguments = argv
        .iter()
        .map(String::as_str)
        .take_while(|argument| *argument != "--");
    while let Some(argument) = arguments.next() {
        match argument {
            "--workspace" | "--all" => found.workspace = true,
            "-p" | "--package" => found.named.extend(arguments.next().map(ToOwned::to_owned)),
            "--exclude" => found
                .excluded
                .extend(arguments.next().map(ToOwned::to_owned)),
            "--manifest-path" => {
                found.manifest = true;
                arguments.next();
            }
            other => {
                if other.starts_with("--manifest-path=") {
                    found.manifest = true;
                } else if let Some(name) = other
                    .strip_prefix("--package=")
                    .or_else(|| other.strip_prefix("-p="))
                    .or_else(|| {
                        other
                            .strip_prefix("-p")
                            .filter(|name| !name.starts_with('-'))
                    })
                {
                    found.named.insert(name.to_owned());
                } else if let Some(name) = other.strip_prefix("--exclude=") {
                    found.excluded.insert(name.to_owned());
                }
            }
        }
    }
    found
}

/// The members one `cargo` invocation covers: `--workspace` means every member;
/// no selection means the default members; `-p` names one; `--exclude` removes
/// one. A `--manifest-path` selects a package this reader cannot attribute, so it
/// covers none.
fn covered_packages(argv: &[String], members: &WorkspaceMembers) -> BTreeSet<String> {
    let found = selection(argv);
    if found.manifest && !found.workspace {
        return BTreeSet::new();
    }
    let selected = if found.workspace || found.named.is_empty() {
        if found.workspace {
            members.all.clone()
        } else {
            members.default.clone()
        }
    } else {
        found.named
    };
    selected.difference(&found.excluded).cloned().collect()
}

/// The invocations observed exactly the workspace members of the observed
/// commit: no package outside them, and none of them left unobserved.
#[implements("FR-116-AC-26")]
fn workspace_covered(
    members: Option<&WorkspaceMembers>,
    invocations: &[&Invocation],
    locator: &RunLocator,
    refusals: &mut Vec<Refusal>,
) -> bool {
    let premise = Premise::ToolAndConfiguration;
    let Some(members) = members else {
        refusals.push(refusal(
            Cause::Unevaluated,
            premise,
            locator,
            "the workspace members at the observed commit were not read",
        ));
        return false;
    };
    let mut observed = BTreeSet::new();
    for invocation in invocations {
        observed.extend(covered_packages(&invocation.argv, members));
        if let Some(name) = selection(&invocation.argv)
            .named
            .iter()
            .find(|name| !members.all.contains(*name))
        {
            refusals.push(refusal(
                Cause::QualificationRejected,
                premise,
                locator,
                &format!("package {name} is not a workspace member at the observed commit"),
            ));
            return false;
        }
    }
    let unobserved = members
        .all
        .difference(&observed)
        .cloned()
        .collect::<Vec<_>>();
    if unobserved.is_empty() {
        return true;
    }
    refusals.push(refusal(
        Cause::Unevaluated,
        premise,
        locator,
        &format!(
            "workspace members with no observation: {}",
            unobserved.join(", ")
        ),
    ));
    false
}
