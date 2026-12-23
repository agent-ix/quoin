// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A monitoring session takes a qualified act away and never gives one
//! (FR-116-AC-28).

use quoin_evidence::monitoring::{Fault, MonitoringReport, SessionFault};
use quoin_evidence::qualify::manual::{AdmittedInspection, Signed, Signer};
use quoin_quire_types::TargetLocus;
use serde_json::json;

use super::{
    AC1, AC2, AC3, Binding, CauseCode, Counted, CoverageMatrixStatus, ExecutionAssociation, HEAD,
    HostObservations, ModuleSelection, Request, RetainedRun, RunObservation, ScopeRequest,
    TrustDecision, admitted, analysis_execution, causes, compute, copy_tree, decision, fixture, fs,
    ids, satisfied_store, status, trace,
};

const EXAMPLE: &str = "src/lib.rs - parse (line 3)";

/// The fixture with the method Inspection on its second criterion.
struct Specs(tempfile::TempDir);

impl Specs {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        copy_tree(&fixture(), directory.path());
        let mut changed = 0;
        for file in fs::read_dir(directory.path().join("spec")).unwrap() {
            let path = file.unwrap().path();
            let text = fs::read_to_string(&path).unwrap();
            let line = "vocabulary shall be consistent. | Analysis |";
            if text.contains(line) {
                changed += 1;
                let inspected = line.replace("Analysis", "Inspection");
                fs::write(path, text.replace(line, &inspected)).unwrap();
            }
        }
        assert_eq!(changed, 1);
        Self(directory)
    }

    fn count(
        &self,
        requested: Vec<String>,
        (runs, bindings): (Vec<RetainedRun>, Vec<Binding>),
        host: HostObservations,
    ) -> Counted {
        let suites: std::collections::BTreeSet<String> = runs
            .iter()
            .map(|run| run.record.suite.as_str().to_owned())
            .collect();
        compute(&Request {
            scope: ScopeRequest {
                scope: ids::ScopeRoot::open(self.0.path()).unwrap(),
                modules: ModuleSelection::Closed(vec![
                    ids::ModuleRoot::open(self.0.path()).unwrap(),
                ]),
            },
            requested_targets: vec![None; requested.len()],
            requested,
            runs,
            bindings,
            injections: Some(Vec::new()),
            mock_inspection_suites: Some(suites.into_iter().collect()),
            uninspected_tests: Vec::new(),
            unbacked_tests: Vec::new(),
            host,
        })
        .unwrap()
    }

    fn target(&self, id: &str) -> TargetLocus {
        let nothing = (Vec::new(), Vec::new());
        let found = self.count(Vec::new(), nothing, HostObservations::default());
        let criterion = found
            .report
            .coverage_matrix
            .iter()
            .flat_map(|requirement| &requirement.criteria)
            .find(|criterion| criterion.id == id)
            .unwrap();
        serde_json::from_value(serde_json::to_value(&criterion.identity).unwrap()).unwrap()
    }
}

fn act_decision(of_use: &str, tool: (&str, &str)) -> TrustDecision {
    let mut decision = decision(tool, &[]);
    of_use.clone_into(&mut decision.r#use.id);
    decision.r#use.permitted_decisions = vec![of_use.to_owned()];
    decision
}

/// A signed inspection of the second criterion.
fn inspected(target: &TargetLocus) -> HostObservations {
    HostObservations {
        act_reliance: vec![act_decision("qualify-inspection-act", ("recorder", "1.0"))],
        inspections: vec![AdmittedInspection {
            signed: Signed {
                file: "spec/evidence/inspections/a.json".to_owned(),
                commit: Some(HEAD.to_owned()),
                signer: Signer::Admitted {
                    actor: "owner@example.invalid".to_owned(),
                    admission_ref: "signed-commit:abc".to_owned(),
                },
                record: serde_json::from_value(json!({
                    "protocol": "quoin.inspection-attestation/v1",
                    "targets": [{
                        "target": target,
                        "material": ["ci.yml"],
                        "questions": [{ "id": "Q1", "text": "?", "finding": "pass", "note": "" }],
                    }],
                    "procedure": "read",
                    "recording_tool": { "name": "recorder", "version": "1.0" },
                    "ci_not_applicable_reason": "requires-human-judgement",
                }))
                .unwrap(),
            },
            material_current: vec![Some(true)],
        }],
        ..admitted()
    }
}

/// An observed doctest of the third criterion.
fn tested() -> ((Vec<RetainedRun>, Vec<Binding>), HostObservations) {
    let invocation = |id: &str, result: &str, env: serde_json::Value| {
        json!({
            "id": id, "procedure": id, "argv": ["cargo", "test", "--doc", "--workspace"],
            "tool": { "name": "cargo-clippy", "version": "1.0" },
            "features": [], "env": env, "config_sources": [], "exit_code": 0, "result": result,
        })
    };
    let mut ci = analysis_execution("doctest");
    "gate".clone_into(&mut ci.association.job);
    let mut observation = serde_json::to_value(&ci.observation).unwrap();
    observation["job"] = json!("gate");
    observation["invocations"] = json!([
        invocation("doctest", "pass", json!({})),
        invocation(
            "doctest-error-codes",
            "fail",
            json!({ "RUSTC_BOOTSTRAP": "1" })
        ),
    ]);
    observation["doctests"] =
        json!([{ "example": EXAMPLE, "mode": "compile_fail", "outcome": "ok" }]);
    ci.observation = serde_json::from_value(observation).unwrap();
    let run = RetainedRun {
        file: "runs/unit/2026-01-01.json".to_owned(),
        record: serde_json::from_value(json!({
            "schemaVersion": 1, "suite": "unit", "tool": "fixture",
            "timestamp": "2026-01-01T00:00:00Z",
            "entries": [{ "symbol": EXAMPLE, "outcome": "pass", "traceIds": [AC3] }],
        }))
        .unwrap(),
        report: None,
        observation: RunObservation {
            performed_revision: Some(HEAD.to_owned()),
            execution: Some(ExecutionAssociation::Ci(Box::new(ci))),
            ..RunObservation::default()
        },
    };
    let binding =
        serde_json::from_value(json!({ "obligation": AC3, "suite": "unit", "symbols": [EXAMPLE] }))
            .unwrap();
    let host = HostObservations {
        repository: Some("agent-ix/quoin".to_owned()),
        act_reliance: vec![act_decision("qualify-doctest-act", ("cargo-clippy", "1.0"))],
        workspace_members: Some(std::iter::once("quoin".to_owned()).collect()),
        ..admitted()
    };
    ((vec![run], vec![binding]), host)
}

fn monitored(id: &str, fault: Fault) -> MonitoringReport {
    MonitoringReport {
        faults: vec![SessionFault {
            obligation: id.to_owned(),
            suite: "WARD".to_owned(),
            timestamp: Some("2026-03-02T12:00:00.000Z".to_owned()),
            symbol: "fsl-monitor-session:ward-records:AccessIsAudited".to_owned(),
            fault,
            text: "is what the session says".to_owned(),
        }],
        ..MonitoringReport::default()
    }
}

#[trace("FR-116-AC-28")]
#[test]
fn tc_1555_150_a_session_in_a_bad_state_takes_a_qualified_act_away() {
    let specs = Specs::new();
    let analysed = satisfied_store(&[AC1]);
    let evidence = (analysed.runs(), analysed.bindings());
    let (doctest, doctest_host) = tested();
    let target = specs.target(AC2);
    for (method, id, evidence, host) in [
        ("Analysis", AC1, evidence, admitted()),
        (
            "Inspection",
            AC2,
            (Vec::new(), Vec::new()),
            inspected(&target),
        ),
        ("Test", AC3, doctest, doctest_host),
    ] {
        let count = |monitoring: Option<MonitoringReport>| {
            let host = HostObservations {
                monitoring,
                ..host.clone()
            };
            // As in the commands: an inspection comes from its attestation,
            // and no retained run is asked for.
            let requested = if method == "Inspection" {
                Vec::new()
            } else {
                vec![id.to_owned()]
            };
            specs.count(requested, evidence.clone(), host)
        };
        for good in [None, Some(MonitoringReport::default())] {
            let outcome = count(good);
            let found = causes(&outcome);
            let qualified = CoverageMatrixStatus::QualifiedRecord;
            assert_eq!(status(&outcome, id), qualified, "{method}: {found:?}");
        }
        let elsewhere = count(Some(monitored("FR-001-AC-9", Fault::OpenViolation)));
        assert_eq!(
            status(&elsewhere, id),
            CoverageMatrixStatus::QualifiedRecord
        );
        for fault in [
            Fault::OpenViolation,
            Fault::NotAccepted,
            Fault::NotNamed,
            Fault::NotAPass,
            Fault::NoLaterPass,
            Fault::OtherSubject,
            Fault::RuleNotStated,
            Fault::Ahead,
            Fault::BehindHole,
        ] {
            let outcome = count(Some(monitored(id, fault)));
            assert_ne!(
                status(&outcome, id),
                CoverageMatrixStatus::QualifiedRecord,
                "{method} {fault:?}"
            );
            let named = "the session 2026-03-02T12:00:00.000Z of WARD is what the session says";
            assert!(
                causes(&outcome)
                    .iter()
                    .any(|(cause, detail)| *cause == CauseCode::Unevaluated
                        && detail.contains(named)),
                "{method} {fault:?}: {:?}",
                causes(&outcome)
            );
        }
    }

    // Sessions in a good state without an act qualify nothing.
    let host = HostObservations {
        monitoring: Some(MonitoringReport::default()),
        ..admitted()
    };
    let alone = specs.count(vec![AC1.to_owned()], (Vec::new(), Vec::new()), host);
    assert_ne!(status(&alone, AC1), CoverageMatrixStatus::QualifiedRecord);
}
