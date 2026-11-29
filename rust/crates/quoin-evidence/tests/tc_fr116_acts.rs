// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The executed-gate, executed-doctest, manual-inspection and waiver acts of
//! FR-116, over what a host would admit.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "the fixture is valid and a panic names the failed step"
)]

use ix_trace_rs::trace;
use quoin_evidence::observation::{DoctestMode, DoctestOutcome, parse_libtest_doctests};
use quoin_evidence::qualify::manual::{
    AdmittedInspection, Signed, Signer, qualify_inspection, waiver_result,
};
use quoin_evidence::qualify::{
    AuditOutcome, Cause, CiAssociation, CiExecution, ExecutionAssociation, HostObservations,
    Qualification, Request, RetainedRun, RunObservation, qualify,
};
use quoin_evidence::types::TrustDecision;
use serde_json::{Value, json};

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const GATE: &str = "FR-038-AC-195";
const IR: &str = "agent-ix/filament-contract-ir";
const EXAMPLE: &str = "src/lib.rs - parse (line 3)";

fn decision(use_decision: &str, tool: (&str, &str)) -> TrustDecision {
    let context = json!({
        "name": tool.0, "version": tool.1, "configuration": "c",
        "validationCorpus": "v", "inputContract": "i", "environment": "e",
    });
    serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "ETD-1",
        "use": {"id": use_decision, "intendedFunction": "test", "permittedDecisions": [use_decision]},
        "decision": "relied-upon",
        "acceptedContext": context,
        "observedContext": context,
        "revalidateOn": ["producer-version", "configuration", "validation-corpus", "input-contract", "environment"],
        "validationEvidence": [{"id": "V-1", "reference": "evidence/v-1"}],
        "limitations": [],
        "owner": "owner",
        "decidedAt": "2026-01-01T00:00:00Z",
    }))
    .expect("trust decision")
}

fn invocation(id: &str, procedure: &str, argv: &[&str], version: &str, result: &str) -> Value {
    json!({
        "id": id, "procedure": procedure, "argv": argv,
        "tool": {"name": "cargo-clippy", "version": version},
        "features": [], "env": {}, "config_sources": [],
        "exit_code": 0, "result": result,
    })
}

fn workspace_lane(result: &str) -> Value {
    invocation(
        "clippy-workspace",
        "make-lint",
        &[
            "cargo",
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--features",
            "conformance-cli",
            "--",
            "-D",
            "warnings",
        ],
        "1.0",
        result,
    )
}

fn model_lane(result: &str) -> Value {
    invocation(
        "clippy-model",
        "make-lint",
        &[
            "cargo",
            "clippy",
            "--locked",
            "-p",
            "filament-contract-model",
            "--",
            "-D",
            "warnings",
        ],
        "1.0",
        result,
    )
}

fn execution(
    project: &str,
    obligation: &str,
    invocations: &[Value],
    doctests: &[Value],
) -> CiExecution {
    let observation = serde_json::from_value(json!({
        "version": 1,
        "job": "gate",
        "selection": {"targets": [
            {"source": "s", "document": "d", "id": obligation, "origin": "criterion"}
        ]},
        "invocations": invocations,
        "doctests": doctests,
    }))
    .expect("predicate");
    CiExecution {
        association: CiAssociation {
            system: "github".to_owned(),
            project: project.to_owned(),
            run: "1".to_owned(),
            attempt: "1".to_owned(),
            job: "gate".to_owned(),
            invocation: invocations
                .first()
                .and_then(|invocation| invocation["id"].as_str())
                .unwrap_or("none")
                .to_owned(),
        },
        workflow_path: ".github/workflows/evidence-observation.yml".to_owned(),
        reference: "refs/heads/main".to_owned(),
        event: "workflow_dispatch".to_owned(),
        dispatcher: "owner1".to_owned(),
        dispatcher_is_owner: true,
        runner_labels: vec!["ubuntu-24.04".to_owned()],
        observation,
    }
}

fn run(obligation: &str, symbol: &str, execution: Option<ExecutionAssociation>) -> RetainedRun {
    RetainedRun {
        file: "runs/unit/2026-01-01.json".to_owned(),
        record: serde_json::from_value(json!({
            "schemaVersion": 1, "suite": "unit", "tool": "fixture",
            "timestamp": "2026-01-01T00:00:00Z",
            "entries": [{"symbol": symbol, "outcome": "pass", "traceIds": [obligation]}],
        }))
        .expect("run record"),
        report: None,
        observation: RunObservation {
            performed_revision: Some(HEAD.to_owned()),
            execution,
            ..RunObservation::default()
        },
    }
}

fn answer(
    obligation: &str,
    method: &str,
    run: RetainedRun,
    host: &HostObservations,
) -> Qualification {
    qualify(&Request {
        obligation,
        declared_method: Some(method),
        runs: &[run],
        audit: Some(&AuditOutcome {
            healthy: true,
            details: Vec::new(),
        }),
        host,
    })
}

fn causes(answer: &Qualification) -> Vec<Cause> {
    match answer {
        Qualification::Qualified(_) => Vec::new(),
        Qualification::NotQualified(refusals) => {
            refusals.iter().map(|refusal| refusal.cause).collect()
        }
    }
}

fn host(repository: &str, use_decision: &str, tool: (&str, &str)) -> HostObservations {
    HostObservations {
        selected_head: Some(HEAD.to_owned()),
        repository: Some(repository.to_owned()),
        act_reliance: vec![decision(use_decision, tool)],
        ..HostObservations::default()
    }
}

fn gate(lanes: &[Value]) -> Qualification {
    let ci = execution(IR, GATE, lanes, &[]);
    answer(
        GATE,
        "Analysis",
        run(
            GATE,
            "make-lint",
            Some(ExecutionAssociation::Ci(Box::new(ci))),
        ),
        &host(IR, "qualify-gate-act", ("cargo-clippy", "1.0")),
    )
}

#[trace("FR-116-AC-3")]
#[test]
fn the_lint_gate_needs_both_observed_lanes_and_keeps_its_method() {
    let both = gate(&[workspace_lane("pass"), model_lane("pass")]);
    let Qualification::Qualified(decisions) = &both else {
        panic_with(&both);
    };
    assert_eq!(decisions[0].method, "Analysis");

    // A refused gate names no tool, so its reliance is unevaluated beside it.
    assert_eq!(
        causes(&gate(&[workspace_lane("pass")])),
        [Cause::Absent, Cause::Unevaluated]
    );
    assert!(causes(&gate(&[workspace_lane("pass"), model_lane("fail")])).contains(&Cause::Failed));
    assert!(
        causes(&gate(&[workspace_lane("pass"), model_lane("skipped")])).contains(&Cause::Skipped)
    );
    // The workspace lane without its feature is not that lane.
    let mut unfeatured = workspace_lane("pass");
    unfeatured["argv"] = json!([
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings"
    ]);
    assert!(
        causes(&gate(&[unfeatured, model_lane("pass")])).contains(&Cause::QualificationRejected)
    );
}

#[allow(clippy::panic, reason = "a test failure")]
fn panic_with(answer: &Qualification) -> ! {
    panic!("{answer:?}")
}

#[trace("FR-116-AC-4")]
#[test]
fn a_failing_sub_invocation_is_not_masked_by_passing_lanes() {
    let masked = invocation(
        "extra",
        "make-lint",
        &["cargo", "fmt", "--check"],
        "1.0",
        "fail",
    );
    assert_eq!(
        causes(&gate(&[workspace_lane("pass"), model_lane("pass"), masked])),
        [Cause::Failed, Cause::Unevaluated]
    );
}

#[trace("FR-116-AC-10")]
#[test]
fn the_observed_tool_must_match_the_assessed_one_and_missing_observations_stay_unevaluated() {
    let mut other = model_lane("pass");
    other["tool"]["version"] = json!("2.0");
    assert!(
        causes(&gate(&[workspace_lane("pass"), other])).contains(&Cause::QualificationRejected)
    );

    let unobserved = answer(
        GATE,
        "Analysis",
        run(GATE, "make-lint", None),
        &host(IR, "qualify-gate-act", ("cargo-clippy", "1.0")),
    );
    assert_ne!(causes(&unobserved), []);
    assert!(
        causes(&unobserved)
            .iter()
            .all(|cause| *cause == Cause::Unevaluated),
        "{unobserved:?}"
    );
}

fn doctest(mode: &str, outcome: &str) -> Qualification {
    let ci = execution(
        "agent-ix/quoin",
        "FR-1-AC-1",
        &[invocation(
            "doctest",
            "doctest",
            &["cargo", "test", "--doc"],
            "1.0",
            "pass",
        )],
        &[json!({"example": EXAMPLE, "mode": mode, "outcome": outcome})],
    );
    answer(
        "FR-1-AC-1",
        "Test",
        run(
            "FR-1-AC-1",
            EXAMPLE,
            Some(ExecutionAssociation::Ci(Box::new(ci))),
        ),
        &host(
            "agent-ix/quoin",
            "qualify-doctest-act",
            ("cargo-clippy", "1.0"),
        ),
    )
}

#[trace("FR-116-AC-5")]
#[test]
fn only_an_executed_example_qualifies_and_each_other_state_keeps_its_cause() {
    for mode in ["run", "compile_fail"] {
        let answer = doctest(mode, "ok");
        assert!(matches!(answer, Qualification::Qualified(_)), "{answer:?}");
        // A compile_fail example that compiled, or was refused with another
        // error code, is reported FAILED by the harness.
        assert_eq!(
            causes(&doctest(mode, "failed")),
            [Cause::Failed, Cause::Unevaluated]
        );
    }
    for (mode, outcome, cause) in [
        ("discovered", "not_run", Cause::Absent),
        ("no_run", "ok", Cause::Unevaluated),
        ("ignored", "ignored", Cause::Skipped),
        ("run", "error", Cause::Errored),
        ("run", "not_run", Cause::Unevaluated),
    ] {
        // The refused example names no tool, so its reliance is unevaluated too.
        assert!(
            causes(&doctest(mode, outcome)).contains(&cause),
            "{mode} {outcome}"
        );
    }
}

#[trace("FR-116-AC-5")]
#[test]
fn libtest_output_distinguishes_every_example_state() {
    let output = "running 6 tests\n\
        test src/lib.rs - a (line 1) ... ok\n\
        test src/lib.rs - b (line 2) - compile fail ... ok\n\
        test src/lib.rs - c (line 3) - compile ... ok\n\
        test src/lib.rs - d (line 4) ... ignored\n\
        test src/lib.rs - e (line 5) ... FAILED\n\
        test unit::not_an_example ... ok\n\
        src/lib.rs - f (line 6): test\n";
    let cases = parse_libtest_doctests(output)
        .into_iter()
        .map(|case| (case.mode, case.outcome))
        .collect::<Vec<_>>();
    assert_eq!(
        cases,
        [
            (DoctestMode::Run, DoctestOutcome::Ok),
            (DoctestMode::CompileFail, DoctestOutcome::Ok),
            (DoctestMode::NoRun, DoctestOutcome::Ok),
            (DoctestMode::Ignored, DoctestOutcome::Ignored),
            (DoctestMode::Run, DoctestOutcome::Failed),
            (DoctestMode::Discovered, DoctestOutcome::NotRun),
        ]
    );
}

#[trace("FR-116-AC-9")]
#[test]
fn a_ci_act_refuses_a_mismatched_or_manual_association() {
    let lanes = [workspace_lane("pass"), model_lane("pass")];
    let qualify_with = |tweak: &dyn Fn(&mut CiExecution)| {
        let mut ci = execution(IR, GATE, &lanes, &[]);
        tweak(&mut ci);
        causes(&answer(
            GATE,
            "Analysis",
            run(
                GATE,
                "make-lint",
                Some(ExecutionAssociation::Ci(Box::new(ci))),
            ),
            &host(IR, "qualify-gate-act", ("cargo-clippy", "1.0")),
        ))
    };
    assert_eq!(qualify_with(&|_| {}), []);
    let tweaks: [&dyn Fn(&mut CiExecution); 5] = [
        &|ci| ci.association.job = "other".to_owned(),
        &|ci| ci.association.invocation = "other".to_owned(),
        &|ci| ci.association.project = "agent-ix/other".to_owned(),
        &|ci| ci.reference = "refs/heads/branch".to_owned(),
        &|ci| ci.dispatcher_is_owner = false,
    ];
    for tweak in tweaks {
        assert!(qualify_with(tweak).contains(&Cause::QualificationRejected));
    }
    let manual = answer(
        GATE,
        "Analysis",
        run(
            GATE,
            "make-lint",
            Some(ExecutionAssociation::Manual {
                attester: "someone".to_owned(),
                reason: "no CI".to_owned(),
            }),
        ),
        &host(IR, "qualify-gate-act", ("cargo-clippy", "1.0")),
    );
    assert!(causes(&manual).contains(&Cause::QualificationRejected));
}

fn admitted(finding: &str, signer: Signer, current: Option<bool>) -> AdmittedInspection {
    AdmittedInspection {
        signed: Signed {
            file: "spec/evidence/inspections/a.json".to_owned(),
            commit: Some(HEAD.to_owned()),
            signer,
            record: serde_json::from_value(json!({
                "protocol": "quoin.inspection-attestation/v1",
                "targets": [{
                    "target": {"source": "s", "document": "d", "id": "FR-2-AC-1", "origin": "criterion"},
                    "material": [".github/workflows/ci.yml"],
                    "questions": [{"id": "Q1", "text": "?", "finding": finding, "note": ""}],
                }],
                "procedure": "read the workflow",
                "recording_tool": {"name": "recorder", "version": "1.0"},
                "ci_not_applicable_reason": "requires-human-judgement",
            }))
            .expect("attestation"),
        },
        material_current: vec![current],
    }
}

fn owner() -> Signer {
    Signer::Admitted {
        actor: "owner@example.invalid".to_owned(),
        admission_ref: "signed-commit:abc".to_owned(),
    }
}

fn inspect(method: &str, attestations: &[AdmittedInspection]) -> Qualification {
    let pairs = attestations
        .iter()
        .map(|attestation| (attestation, 0))
        .collect::<Vec<_>>();
    qualify_inspection(
        "FR-2-AC-1",
        Some(method),
        &pairs,
        &host(
            "agent-ix/quoin",
            "qualify-inspection-act",
            ("recorder", "1.0"),
        ),
    )
}

#[trace("FR-116-AC-2", "FR-116-AC-9")]
#[test]
fn a_signed_current_inspection_qualifies_with_its_attester_and_reason() {
    let answer = inspect("Inspection", &[admitted("pass", owner(), Some(true))]);
    let Qualification::Qualified(decisions) = &answer else {
        panic_with(&answer);
    };
    assert_eq!(decisions[0].actor, "owner@example.invalid");
    assert!(
        decisions[0].provenance.contains(
            &"execution:manual:owner@example.invalid:requires-human-judgement".to_owned()
        ),
        "{decisions:?}"
    );

    assert_eq!(causes(&inspect("Inspection", &[])), [Cause::Unevaluated]);
    assert!(
        causes(&inspect("Test", &[admitted("pass", owner(), Some(true))]))
            .contains(&Cause::QualificationRejected)
    );
    let unsigned = Signer::Unavailable("unsigned".to_owned());
    assert_eq!(
        causes(&inspect(
            "Inspection",
            &[admitted("pass", unsigned, Some(true))]
        )),
        [Cause::Unevaluated]
    );
    assert_eq!(
        causes(&inspect(
            "Inspection",
            &[admitted("pass", owner(), Some(false))]
        )),
        [Cause::WrongRevision]
    );
    // A current failing finding is not outvoted by a passing attestation.
    assert!(
        causes(&inspect(
            "Inspection",
            &[
                admitted("pass", owner(), Some(true)),
                admitted("fail", owner(), Some(true)),
            ]
        ))
        .contains(&Cause::Failed)
    );
}

#[trace("FR-116-AC-17")]
#[test]
fn an_admitted_waiver_is_waived_and_never_a_pass() {
    let waiver = |signer| Signed {
        file: "spec/evidence/waivers/w.json".to_owned(),
        commit: Some(HEAD.to_owned()),
        signer,
        record: serde_json::from_value(json!({
            "protocol": "quoin.waiver/v1",
            "obligation": "FR-2-AC-1",
            "target": {"source": "s", "document": "d", "id": "FR-2-AC-1", "origin": "criterion"},
            "approval_ref": "APR-1",
            "reason": "not applicable this release",
        }))
        .expect("waiver"),
    };
    assert_eq!(waiver_result(&waiver(owner())).cause, Cause::Waived);
    assert_eq!(
        waiver_result(&waiver(Signer::Rejected("unmapped".to_owned()))).cause,
        Cause::Unevaluated
    );
}
