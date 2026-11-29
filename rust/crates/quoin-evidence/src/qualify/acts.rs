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

/// Whether rustdoc compared the error code a `compile_fail` example declares.
/// A stable rustdoc passes such an example on any compiler refusal; only a
/// nightly one, or one under `RUSTC_BOOTSTRAP=1`, checks the code.
fn checks_error_codes(invocation: &Invocation) -> bool {
    invocation.tool.version.contains("-nightly")
        || invocation
            .env
            .get("RUSTC_BOOTSTRAP")
            .is_some_and(|value| value == "1")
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

/// Whether the environment sets a compiler flag that can change a lint level.
fn overrides_lints(invocation: &Invocation) -> bool {
    invocation.env.iter().any(|(name, value)| {
        name.ends_with("RUSTFLAGS")
            && name != "RUSTDOCFLAGS"
            && !ADMITTED_RUSTFLAGS.contains(&value.as_str())
    })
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
                    "sub-invocation {} ran under compiler flags that change lint levels",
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
    let runs = ci
        .observation
        .invocations
        .iter()
        .filter(|invocation| invocation.procedure == DOCTEST_PROCEDURE)
        .collect::<Vec<_>>();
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
    if invocation
        .argv
        .iter()
        .any(|argument| argument == "--no-run" || argument == "--list")
    {
        refuse(
            Cause::RecordConflict,
            "an example reports ok under arguments that execute nothing".into(),
        );
        return None;
    }
    if case.mode == DoctestMode::CompileFail && !runs.iter().all(|run| checks_error_codes(run)) {
        refuse(
            Cause::Unevaluated,
            format!("the toolchain did not check any error code example {example} declares"),
        );
        return None;
    }
    provenance.push(format!("doctest:{example}"));
    Some(&invocation.tool)
}
