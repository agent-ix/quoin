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
    AdmittedInspection, HeldInspection, Signed, SignedInspection, Signer, covers_protocol,
    qualify_inspection, waiver_result,
};
use quoin_evidence::qualify::{
    AuditOutcome, Cause, CiAssociation, CiExecution, ExecutionAssociation, HostObservations,
    Qualification, Request, RetainedRun, RunObservation, qualify,
};
use quoin_evidence::source::{EvidenceSource as _, MemoryEvidence};
use quoin_evidence::store::attested_files;
use quoin_evidence::types::TrustDecision;
use quoin_quire_types::TargetLocus;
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
        reference: "refs/tags/v1.0.0".to_owned(),
        event: "push".to_owned(),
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
        target: None,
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

fn members<const N: usize>(names: [&str; N]) -> std::collections::BTreeSet<String> {
    names.into_iter().map(ToOwned::to_owned).collect()
}

fn host(repository: &str, use_decision: &str, tool: (&str, &str)) -> HostObservations {
    HostObservations {
        selected_head: Some(HEAD.to_owned()),
        repository: Some(repository.to_owned()),
        act_reliance: vec![decision(use_decision, tool)],
        workspace_members: Some(members(["filament-contract-ir", "filament-contract-model"])),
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

/// A doctest invocation as `quoin observe doctest` journals it.
fn doctest_invocation(result: &str) -> Value {
    invocation(
        "doctest",
        "doctest",
        &["cargo", "test", "--doc", "--workspace"],
        "1.0",
        result,
    )
}

/// The second pass that compares declared error codes.
fn error_code_check() -> Value {
    let mut check = invocation(
        "doctest-error-codes",
        "doctest-error-codes",
        &["cargo", "test", "--doc", "--workspace"],
        "1.0",
        "fail",
    );
    check["env"] = json!({"RUSTC_BOOTSTRAP": "1"});
    check
}

fn observed_example(invocations: &[Value], example: &str, case: Value) -> Qualification {
    let ci = execution("agent-ix/quoin", "FR-1-AC-1", invocations, &[case]);
    answer(
        "FR-1-AC-1",
        "Test",
        run(
            "FR-1-AC-1",
            example,
            Some(ExecutionAssociation::Ci(Box::new(ci))),
        ),
        &host(
            "agent-ix/quoin",
            "qualify-doctest-act",
            ("cargo-clippy", "1.0"),
        ),
    )
}

fn doctest(mode: &str, outcome: &str) -> Qualification {
    observed_example(
        &[doctest_invocation("pass"), error_code_check()],
        EXAMPLE,
        json!({"example": EXAMPLE, "mode": mode, "outcome": outcome}),
    )
}

const EXAMPLES: &str = "\
/// ```compile_fail,E0308
/// let a: u8 = \"x\";
/// ```
pub fn right_code() {}
/// ```compile_fail,E0599
/// let a: u8 = \"x\";
/// ```
pub fn wrong_code() {}
/// ```compile_fail
/// let a = 1;
/// ```
pub fn compiles() {}
/// ```ignore
/// let a = 1;
/// ```
pub fn ignored() {}
/// ```no_run
/// let a = 1;
/// ```
pub fn compiled_only() {}
/// ```
/// let a: u8 = \"x\";
/// ```
pub fn does_not_compile() {}
";

/// The real harness over one example of each kind. Only the second pass, under
/// `RUSTC_BOOTSTRAP=1`, sees that the wrong error code is wrong.
#[trace("FR-116-AC-5")]
#[test]
fn a_real_rustdoc_run_separates_the_expected_refusal_from_every_other_state() {
    let directory = tempfile::tempdir().expect("directory");
    std::fs::write(directory.path().join("lib.rs"), EXAMPLES).expect("source");
    let harness = |bootstrap: bool| {
        let mut command = std::process::Command::new("rustdoc");
        command
            .args(["--test", "--edition", "2021", "lib.rs"])
            .env_remove("RUSTC_BOOTSTRAP")
            .current_dir(directory.path());
        if bootstrap {
            command.env("RUSTC_BOOTSTRAP", "1");
        }
        let output = command.output().expect("rustdoc runs");
        parse_libtest_doctests(&String::from_utf8_lossy(&output.stdout))
    };
    let wrong = "lib.rs - wrong_code (line 5)";
    assert!(
        harness(false)
            .iter()
            .any(|case| case.example == wrong && case.outcome == DoctestOutcome::Ok)
    );
    let cases = harness(true);
    assert_eq!(cases.len(), 6, "{cases:?}");
    let judged = |function: &str, line: usize| {
        let example = format!("lib.rs - {function} (line {line})");
        let case = cases
            .iter()
            .find(|case| case.example == example)
            .unwrap_or_else(|| panic_missing(&example, &cases));
        causes(&observed_example(
            &[doctest_invocation("pass"), error_code_check()],
            &example,
            serde_json::to_value(case).expect("case"),
        ))
    };
    assert_eq!(judged("right_code", 1), []);
    for (function, line, cause) in [
        ("wrong_code", 5, Cause::Failed),
        ("compiles", 9, Cause::Failed),
        ("ignored", 13, Cause::Skipped),
        ("compiled_only", 17, Cause::Unevaluated),
        ("does_not_compile", 21, Cause::Failed),
    ] {
        assert!(judged(function, line).contains(&cause), "{function}");
    }
}

#[allow(clippy::panic, reason = "a test failure")]
fn panic_missing(example: &str, cases: &[quoin_evidence::observation::DoctestCase]) -> ! {
    panic!("no case {example} in {cases:?}")
}

#[trace("FR-116-AC-5")]
#[test]
fn a_failed_invocation_or_an_unchecked_error_code_does_not_qualify() {
    let case = |mode: &str| json!({"example": EXAMPLE, "mode": mode, "outcome": "ok"});
    let failed = observed_example(&[doctest_invocation("fail")], EXAMPLE, case("run"));
    assert!(causes(&failed).contains(&Cause::Failed), "{failed:?}");

    let stable = [doctest_invocation("pass")];
    let unchecked = observed_example(&stable, EXAMPLE, case("compile_fail"));
    assert!(
        causes(&unchecked).contains(&Cause::Unevaluated),
        "{unchecked:?}"
    );
    let run = observed_example(&stable, EXAMPLE, case("run"));
    assert!(matches!(run, Qualification::Qualified(_)), "{run:?}");

    // Output an example printed under `failures:` is not a result line.
    let printed = format!(
        "test {EXAMPLE} ... FAILED\n\nfailures:\ntest src/lib.rs - forged (line 9) ... ok\n"
    );
    assert_eq!(parse_libtest_doctests(&printed).len(), 1);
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

/// An invocation that can print its own result lines, run nothing or change what
/// the examples prove establishes nothing, wherever it is among the runs.
#[trace("FR-116-AC-5")]
#[test]
fn a_doctest_invocation_that_can_forge_or_skip_results_is_rejected() {
    let case = || json!({"example": EXAMPLE, "mode": "run", "outcome": "ok"});
    let rejected = |change: &dyn Fn(&mut Value)| {
        let mut second = doctest_invocation("pass");
        second["id"] = json!("second");
        change(&mut second);
        let answer = observed_example(
            &[doctest_invocation("pass"), second.clone()],
            EXAMPLE,
            case(),
        );
        assert!(
            causes(&answer).contains(&Cause::QualificationRejected),
            "{second}: {answer:?}"
        );
    };
    for command in [
        "cargo test --doc -- --nocapture",
        "cargo test --doc -- --show-output",
        "cargo test --doc -- --list",
        "cargo test --doc --no-run",
        "cargo test --doc --config build.rustdocflags=['--nocapture']",
        "cargo test",
        "rustdoc --test --test-args=--nocapture lib.rs",
    ] {
        rejected(&|run| run["argv"] = json!(command.split(' ').collect::<Vec<_>>()));
    }
    for (name, value) in [
        ("RUST_TEST_NOCAPTURE", "1"),
        ("RUSTDOCFLAGS", "--test-args=--show-output"),
        ("RUSTDOC", "/tmp/rustdoc"),
        ("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER", "echo"),
        ("RUSTC_BOOTSTRAP", "1"),
    ] {
        rejected(&|run| run["env"] = json!({name: value}));
    }
    let mut plain = doctest_invocation("pass");
    plain["argv"] = json!([
        "cargo",
        "+stable",
        "test",
        "--doc",
        "--locked",
        "--workspace",
        "--features=a"
    ]);
    let answer = observed_example(&[plain], EXAMPLE, case());
    assert!(matches!(answer, Qualification::Qualified(_)), "{answer:?}");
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

/// A reused lane id under other arguments, features, program, lint levels or
/// compiler flags is not the defined lane.
#[trace("FR-116-AC-10")]
#[test]
fn a_reused_lane_name_with_a_different_command_or_environment_is_rejected() {
    let rejected = |change: &dyn Fn(&mut Value)| {
        let mut lane = model_lane("pass");
        change(&mut lane);
        let answer = gate(&[workspace_lane("pass"), lane.clone()]);
        assert!(
            causes(&answer).contains(&Cause::QualificationRejected),
            "{lane}: {answer:?}"
        );
    };
    let argv = |arguments: &str| -> Value { json!(arguments.split(' ').collect::<Vec<_>>()) };
    for command in [
        "cargo clippy -p filament-contract-ir -- -D warnings",
        "cargo clippy -p filament-contract-model --features extra -- -D warnings",
        "cargo clippy -p filament-contract-model --all-features -- -D warnings",
        "cargo clippy -p filament-contract-model --lib -- -D warnings",
        "cargo clippy -p filament-contract-model -- -D warnings -A clippy::all",
        "cargo clippy -p filament-contract-model -- --cap-lints allow -D warnings",
        "cargo clippy -p filament-contract-model --config x=1 -- -D warnings",
        "cargo clippy -p filament-contract-model",
        "echo clippy -p filament-contract-model -- -D warnings",
    ] {
        rejected(&|lane| lane["argv"] = argv(command));
    }
    for (name, value) in [
        ("RUSTFLAGS", "--cap-lints allow"),
        ("CARGO_ENCODED_RUSTFLAGS", "-Aclippy::all"),
        (
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS",
            "-Awarnings",
        ),
        ("RUSTC_WRAPPER", "sccache"),
        ("RUSTC_WORKSPACE_WRAPPER", "/tmp/wrapper"),
        ("CLIPPY_CONF_DIR", "/tmp/conf"),
    ] {
        rejected(&|lane| lane["env"] = json!({name: value}));
    }
    let mut denying = model_lane("pass");
    denying["env"] = json!({"RUSTFLAGS": "-D warnings", "RUSTDOCFLAGS": "-Awarnings"});
    assert_eq!(causes(&gate(&[workspace_lane("pass"), denying])), []);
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
    let tweaks: [&dyn Fn(&mut CiExecution); 7] = [
        &|ci| ci.workflow_path = ".github/workflows/ci.yml".to_owned(),
        &|ci| ci.event = "schedule".to_owned(),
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
    // No run is invented for a manual act.
    assert!(
        decisions[0]
            .provenance
            .iter()
            .all(|entry| !entry.starts_with("execution:ci:")),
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

/// Findings are per target, and neither a transcribed pass nor an attestation
/// missing its questions, reason or signer qualifies.
#[trace("FR-116-AC-2")]
#[test]
fn an_inspection_is_judged_per_target_and_never_from_a_transcription() {
    let mut two = admitted("pass", owner(), Some(true));
    let mut sibling = two.signed.record.targets[0].clone();
    sibling.target.id = "FR-2-AC-2".to_owned();
    sibling.questions[0].finding = quoin_evidence::qualify::manual::Finding::Fail;
    two.signed.record.targets.push(sibling);
    two.material_current.push(Some(true));
    let facts = host(
        "agent-ix/quoin",
        "qualify-inspection-act",
        ("recorder", "1.0"),
    );
    let judge = |index: usize, record: &AdmittedInspection| {
        qualify_inspection("FR-2-AC-1", Some("Inspection"), &[(record, index)], &facts)
    };
    assert!(matches!(judge(0, &two), Qualification::Qualified(_)));
    assert!(causes(&judge(1, &two)).contains(&Cause::Failed));

    let mut unasked = admitted("pass", owner(), Some(true));
    unasked.signed.record.targets[0].questions.clear();
    assert!(causes(&judge(0, &unasked)).contains(&Cause::Absent));

    let rejected = admitted(
        "pass",
        Signer::Rejected("not an owner".to_owned()),
        Some(true),
    );
    assert!(causes(&judge(0, &rejected)).contains(&Cause::QualificationRejected));

    let mut unread = admitted("pass", owner(), Some(true));
    unread.signed.record.protocol = "quoin.inspection-attestation/v9".to_owned();
    assert_eq!(causes(&judge(0, &unread)), [Cause::Unevaluated]);

    // A retained passing run is a transcription, not an inspection.
    let transcribed = answer(
        "FR-2-AC-1",
        "Inspection",
        run("FR-2-AC-1", "inspected", None),
        &facts,
    );
    assert!(matches!(transcribed, Qualification::NotQualified(_)));

    // The CI-not-applicable reason is one of the stated three.
    assert!(
        serde_json::from_value::<quoin_evidence::qualify::manual::CiNotApplicable>(json!(
            "too-slow"
        ))
        .is_err()
    );
}

const FIRST: &str = "quoin.inspection-attestation/v1";
const SIGNED: &str = "quoin.inspection-attestation/v2";

fn signed_inspection(finding: &str, signer: Signer, current: Option<bool>) -> AdmittedInspection {
    let mut inspection = admitted(finding, signer, current);
    SIGNED.clone_into(&mut inspection.signed.record.protocol);
    inspection
}

/// A host with one decision for each protocol.
fn two_protocols() -> HostObservations {
    let tool = ("recorder", "1.0");
    HostObservations {
        signed_inspection_reliance: Some(decision("qualify-inspection-act", tool)),
        ..host("agent-ix/quoin", "qualify-inspection-act", tool)
    }
}

fn inspected_by(host: &HostObservations, attestations: &[AdmittedInspection]) -> Qualification {
    let pairs = attestations
        .iter()
        .map(|attestation| (attestation, 0))
        .collect::<Vec<_>>();
    qualify_inspection("FR-2-AC-1", Some("Inspection"), &pairs, host)
}

#[trace("FR-116-AC-29", "FR-116-AC-32")]
#[test]
fn an_attestation_with_a_signed_response_is_judged_like_a_first_version_one() {
    let host = two_protocols();
    let passing = signed_inspection("pass", owner(), Some(true));
    let answer = inspected_by(&host, &[passing.clone()]);
    let Qualification::Qualified(decisions) = &answer else {
        panic_with(&answer);
    };
    assert_eq!(decisions[0].actor, "owner@example.invalid");
    assert_eq!(
        causes(&inspected_by(
            &host,
            &[signed_inspection("pass", owner(), Some(false))]
        )),
        [Cause::WrongRevision]
    );
    let uncompared = inspected_by(&host, &[signed_inspection("pass", owner(), None)]);
    let Qualification::NotQualified(refusals) = &uncompared else {
        panic_with(&uncompared);
    };
    assert_eq!(causes(&uncompared), [Cause::Unevaluated]);
    assert!(
        refusals[0].detail.contains("may not be in the history of"),
        "{refusals:?}"
    );

    // A current failure of either protocol is not outvoted by the other.
    for (failing, passing) in [
        (admitted("fail", owner(), Some(true)), passing),
        (
            signed_inspection("fail", owner(), Some(true)),
            admitted("pass", owner(), Some(true)),
        ),
    ] {
        assert!(causes(&inspected_by(&host, &[failing, passing])).contains(&Cause::Failed));
    }
}

#[trace("FR-116-AC-34")]
#[test]
fn a_held_target_is_qualified_by_no_record_and_no_other_target_changes() {
    let passing = [
        admitted("pass", owner(), Some(true)),
        signed_inspection("pass", owner(), Some(true)),
    ];
    let mut host = two_protocols();
    let target = passing[0].signed.record.targets[0].target.clone();
    let hold = |target: TargetLocus| HeldInspection {
        file: "spec/evidence/inspections/failed.json".to_owned(),
        target,
        reason: "no ssh-keygen is on PATH; install OpenSSH".to_owned(),
    };
    host.held_inspections = vec![hold(target.clone())];
    let answer = inspected_by(&host, &passing);
    let Qualification::NotQualified(refusals) = &answer else {
        panic_with(&answer);
    };
    assert_eq!(causes(&answer), [Cause::Unevaluated]);
    let said = "spec/evidence/inspections/failed.json records a failed inspection, so no other record qualifies this target: no ssh-keygen is on PATH; install OpenSSH";
    assert!(refusals[0].detail.contains(said), "{refusals:?}");

    let mut others = [target.clone(), target.clone(), target];
    others[0].id = "FR-2-AC-2".to_owned();
    others[1].document = "other.md".to_owned();
    others[2].source = "other".to_owned();
    for other in others {
        host.held_inspections = vec![hold(other)];
        let answer = inspected_by(&host, &passing);
        assert!(matches!(answer, Qualification::Qualified(_)), "{answer:?}");
    }
}

#[trace("FR-116-AC-37")]
#[test]
fn a_decision_that_names_one_protocol_does_not_cover_the_other() {
    let covered = |member: &str, text: &str| {
        let mut decision =
            serde_json::to_value(decision("qualify-inspection-act", ("recorder", "1.0"))).unwrap();
        *decision.pointer_mut(member).unwrap() = json!(text);
        let decision: TrustDecision = serde_json::from_value(decision).unwrap();
        [FIRST, SIGNED].map(|protocol| covers_protocol(&decision, protocol))
    };
    let (configuration, contract) = (
        "/acceptedContext/configuration",
        "/acceptedContext/inputContract",
    );
    for member in [
        "/use/intendedFunction",
        configuration,
        "/acceptedContext/validationCorpus",
        contract,
    ] {
        assert_eq!(covered(member, FIRST), [true, false], "{member}");
        assert_eq!(covered(member, SIGNED), [false, true], "{member}");
        assert_eq!(covered(member, "neither"), [true, true], "{member}");
        assert_eq!(covered(member, &format!("{FIRST}, {SIGNED}")), [true, true]);
    }
    assert_eq!(
        covered(contract, "inspection attestation V1"),
        [true, false]
    );
    // Only the input contract names a protocol by its version alone.
    assert_eq!(covered(configuration, "recorder v1"), [true, true]);
    assert_eq!(covered(contract, "schema v10"), [true, true]);

    // Without a decision that covers it, a signed attestation is not relied on.
    let mut host = two_protocols();
    host.signed_inspection_reliance = None;
    assert_eq!(
        causes(&inspected_by(
            &host,
            &[signed_inspection("pass", owner(), Some(true))]
        )),
        [Cause::Unevaluated]
    );
    let first = [admitted("pass", owner(), Some(true))];
    assert!(matches!(
        inspected_by(&host, &first),
        Qualification::Qualified(_)
    ));
}

/// Collection keeps the files that an attestation of either protocol lists.
#[trace("FR-116-AC-29")]
#[test]
fn a_signed_attestation_lists_its_material_where_the_store_looks_for_it() {
    let mut record = serde_json::to_value(&admitted("pass", owner(), None).signed.record).unwrap();
    record["protocol"] = json!(SIGNED);
    record["performed_revision"] = json!(HEAD);
    record["targets"][0]["material"] = json!(["spec/evidence/runs/WARD/1.json"]);
    let parsed: SignedInspection = serde_json::from_value(record.clone()).unwrap();
    assert_eq!(parsed.performed_revision, HEAD);
    let mut store = MemoryEvidence::new();
    store
        .write("inspections/a.json", record.to_string().as_bytes())
        .unwrap();
    assert_eq!(
        attested_files(&store)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        ["runs/WARD/1.json"]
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

fn gate_at(tweak: &dyn Fn(&mut CiExecution), members: Option<&[&str]>) -> Vec<Cause> {
    let mut ci = execution(IR, GATE, &[workspace_lane("pass"), model_lane("pass")], &[]);
    tweak(&mut ci);
    let mut host = host(IR, "qualify-gate-act", ("cargo-clippy", "1.0"));
    host.workspace_members =
        members.map(|names| names.iter().map(|name| (*name).to_owned()).collect());
    causes(&answer(
        GATE,
        "Analysis",
        run(
            GATE,
            "make-lint",
            Some(ExecutionAssociation::Ci(Box::new(ci))),
        ),
        &host,
    ))
}

#[trace("FR-116-AC-23")]
#[test]
fn only_a_v_tag_ref_of_the_observation_workflow_is_trusted() {
    let ref_is = |reference: &'static str| {
        gate_at(
            &move |ci| ci.reference = reference.to_owned(),
            Some(&["filament-contract-ir", "filament-contract-model"]),
        )
    };
    // A tag push qualifies; a dispatch run, even on a tag ref, does not.
    assert_eq!(ref_is("refs/tags/v0.40.0"), []);
    assert!(
        gate_at(
            &|ci| {
                ci.reference = "refs/tags/v0.40.0".to_owned();
                ci.event = "workflow_dispatch".to_owned();
            },
            Some(&["filament-contract-ir", "filament-contract-model"]),
        )
        .contains(&Cause::QualificationRejected)
    );
    for reference in [
        "refs/heads/main",
        "refs/heads/feature",
        "refs/pull/12/merge",
        "refs/tags/release-1",
        "refs/tags/",
    ] {
        assert!(
            ref_is(reference).contains(&Cause::QualificationRejected),
            "{reference} must qualify nothing"
        );
    }
    assert!(
        gate_at(
            &|ci| ci.workflow_path = ".github/workflows/build-test.yml".to_owned(),
            Some(&["filament-contract-ir", "filament-contract-model"]),
        )
        .contains(&Cause::QualificationRejected)
    );
}

#[trace("FR-116-AC-25")]
#[test]
fn a_contradiction_is_a_record_conflict_and_a_missing_observation_is_unevaluated() {
    let example = json!({"example": EXAMPLE, "mode": "run", "outcome": "ok"});
    let ci = execution(
        "agent-ix/quoin",
        "FR-1-AC-1",
        &[doctest_invocation("pass"), error_code_check()],
        &[example.clone(), example],
    );
    let conflicting = answer(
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
    );
    assert!(causes(&conflicting).contains(&Cause::RecordConflict));

    // No run, no doctest invocation, and a lane that never ran each leave the
    // act unevaluated, never an aggregate pass.
    let no_run = answer(
        GATE,
        "Analysis",
        run(GATE, "make-lint", None),
        &host(IR, "qualify-gate-act", ("cargo-clippy", "1.0")),
    );
    assert!(causes(&no_run).contains(&Cause::Unevaluated));
    let no_invocation = observed_example(
        &[],
        EXAMPLE,
        json!({"example": EXAMPLE, "mode": "run", "outcome": "ok"}),
    );
    assert!(causes(&no_invocation).contains(&Cause::Unevaluated));
    let one_lane = gate(&[workspace_lane("pass")]);
    assert!(causes(&one_lane).contains(&Cause::Unevaluated));
    assert!(!matches!(one_lane, Qualification::Qualified(_)));
}

#[trace("FR-116-AC-26")]
#[test]
fn the_observed_packages_are_exactly_the_workspace_members_of_the_observed_commit() {
    let both = ["filament-contract-ir", "filament-contract-model"];
    assert_eq!(gate_at(&|_| {}, Some(&both)), []);
    // The workspace lane covers a member added at the observed commit.
    assert_eq!(
        gate_at(
            &|_| {},
            Some(&["filament-contract-ir", "filament-contract-model", "extra"])
        )
        .len(),
        0
    );
    // No members read: unevaluated.
    assert!(gate_at(&|_| {}, None).contains(&Cause::Unevaluated));
    // The model lane names a package the commit does not have.
    assert!(
        gate_at(&|_| {}, Some(&["filament-contract-ir"])).contains(&Cause::QualificationRejected)
    );

    // A doctest run is judged by what its arguments select: one package, by any
    // spelling, leaves the other member unobserved, and a manifest path selects
    // a package nobody can attribute.
    let doctest_with = |extra: &[&str]| {
        let mut run = doctest_invocation("pass");
        let mut argv = vec!["cargo", "test", "--doc"];
        argv.extend_from_slice(extra);
        run["argv"] = json!(argv);
        causes(&observed_example(
            &[run, error_code_check()],
            EXAMPLE,
            json!({"example": EXAMPLE, "mode": "run", "outcome": "ok"}),
        ))
    };
    // No selection covers nothing: the run's working directory is unknown.
    assert!(doctest_with(&[]).contains(&Cause::Unevaluated));
    assert_eq!(doctest_with(&["--all"]), []);
    assert_eq!(doctest_with(&["--workspace"]), []);
    assert_eq!(
        doctest_with(&[
            "-p",
            "filament-contract-ir",
            "--package=filament-contract-model"
        ]),
        []
    );
    for one in [
        &["-p", "filament-contract-ir"][..],
        &["-p=filament-contract-ir"],
        &["--package", "filament-contract-ir"],
        &["--package=filament-contract-ir"],
        &["--workspace", "--exclude", "filament-contract-model"],
        &["--workspace", "--exclude=filament-contract-model"],
        &["--manifest-path", "crates/ir/Cargo.toml"],
        &["--manifest-path=crates/ir/Cargo.toml"],
    ] {
        assert!(
            doctest_with(one).contains(&Cause::Unevaluated),
            "{one:?} observes one member only"
        );
    }
    assert!(
        doctest_with(&["-p=nowhere"]).contains(&Cause::QualificationRejected),
        "a package that is no member"
    );
}

#[trace("FR-116-AC-23", "FR-116-AC-19")]
#[test]
fn a_signed_observation_must_have_selected_the_exact_requested_target() {
    let at = |target: Option<quoin_quire_types::TargetLocus>| {
        let ci = execution(IR, GATE, &[workspace_lane("pass"), model_lane("pass")], &[]);
        let host = host(IR, "qualify-gate-act", ("cargo-clippy", "1.0"));
        causes(&qualify(&Request {
            obligation: GATE,
            declared_method: Some("Analysis"),
            runs: &[run(
                GATE,
                "make-lint",
                Some(ExecutionAssociation::Ci(Box::new(ci))),
            )],
            audit: Some(&AuditOutcome {
                healthy: true,
                details: Vec::new(),
            }),
            target: target.as_ref(),
            host: &host,
        }))
    };
    let locus = |document: &str| quoin_quire_types::TargetLocus {
        source: "s".to_owned(),
        document: document.to_owned(),
        id: GATE.to_owned(),
        origin: "criterion".to_owned(),
        row: None,
        line: None,
    };
    assert_eq!(at(Some(locus("d"))), []);
    assert!(at(Some(locus("other.md"))).contains(&Cause::SelectionMismatch));
}
