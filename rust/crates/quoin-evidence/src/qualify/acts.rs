// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The producer definitions of the executed-gate and executed-doctest acts
//! (FR-116), and the premises each reads from the observed invocations.
//!
//! A definition is Quoin-owned source, never a caller's file: a caller that
//! could write the definition could also write the answer.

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

/// One required sub-invocation of a gate.
#[derive(Debug, PartialEq, Eq)]
pub struct Lane {
    /// The lane's invocation id.
    pub id: &'static str,
    /// Argument runs that must appear, each contiguous.
    pub arguments: &'static [&'static [&'static str]],
    /// Arguments that must not appear.
    pub forbidden: &'static [&'static str],
    /// Features that must be selected explicitly.
    pub features: &'static [&'static str],
    /// Whether the lane must select no feature at all.
    pub feature_free: bool,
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
    /// Every lane that must have run and passed.
    pub lanes: &'static [Lane],
}

/// `make lint` of Contract IR FR-038-AC-195: both warnings-denied Clippy lanes.
pub const IR_MAKE_LINT: GateDefinition = GateDefinition {
    identity: "ir-make-lint/1",
    repository: "agent-ix/filament-contract-ir",
    obligation: "FR-038-AC-195",
    procedure: "make-lint",
    lanes: &[
        Lane {
            id: "clippy-workspace",
            arguments: &[
                &["clippy"],
                &["--workspace"],
                &["--all-targets"],
                &["-D", "warnings"],
            ],
            forbidden: &[],
            features: &["conformance-cli"],
            feature_free: false,
        },
        Lane {
            id: "clippy-model",
            arguments: &[
                &["clippy"],
                &["-p", "filament-contract-model"],
                &["-D", "warnings"],
            ],
            forbidden: &["--workspace"],
            features: &[],
            feature_free: true,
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

fn contains_run(argv: &[String], run: &[&str]) -> bool {
    !run.is_empty()
        && argv.windows(run.len()).any(|window| {
            window
                .iter()
                .zip(run)
                .all(|(argument, wanted)| argument == wanted)
        })
}

fn matches_lane(invocation: &Invocation, lane: &Lane) -> bool {
    let argv = &invocation.argv;
    let (features, all) = cargo_features(argv);
    lane.arguments.iter().all(|run| contains_run(argv, run))
        && !argv
            .iter()
            .any(|argument| lane.forbidden.contains(&argument.as_str()))
        && lane
            .features
            .iter()
            .all(|feature| features.iter().any(|selected| selected == feature))
        && (!lane.feature_free || (features.is_empty() && !all))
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
                        "invocation {} lacks a required argument or feature selection",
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
    let Some(invocation) = ci
        .observation
        .invocations
        .iter()
        .find(|invocation| invocation.procedure == DOCTEST_PROCEDURE)
    else {
        refuse(
            Cause::Unevaluated,
            "no doctest invocation was observed".into(),
        );
        return None;
    };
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
    provenance.push(format!("doctest:{example}"));
    Some(&invocation.tool)
}
