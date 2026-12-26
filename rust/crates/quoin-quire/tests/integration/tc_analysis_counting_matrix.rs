// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Additional independent evidence-counting matrix checks.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use std::{collections::BTreeSet, fs, path::Path, path::PathBuf};

use ix_trace_rs::trace;
use quire_rs::coverage::CoverageMatrixStatus;
use quire_rs::evidence::CauseCode;
use quoin_evidence::adapters::parse_differential_report;
use quoin_evidence::qualify::{
    ActorAdmission, CiAssociation, CiExecution, ExecutionAssociation, HostObservations,
    POSITIVE_USE_DECISION, RetainedRun, RunObservation,
};
use quoin_evidence::record::{RecordRequest, record_run_with_analysis_projection};
use quoin_evidence::store::read_bindings;
use quoin_evidence::types::{
    Binding, ProducerContext, RunRecord, TrustDecision, TrustDecisionKind, TrustTrigger, TrustUse,
};
use quoin_evidence::{MemoryEvidence, STORE_SCHEMA_VERSION, SuiteId, TrustDecisionId};
use quoin_quire::coverage::Request as ScopeRequest;
use quoin_quire::evidence::{Outcome as Counted, Request, compute};
use quoin_quire::{ModuleSelection, ids};
use serde_json::Value;

const REPORT: &str = include_str!(
    "../../../../../tests/fixtures/evidence/differential-report-v2/agreement-satisfied.json"
);
const AC1: &str = "FR-001-AC-1";
const AC2: &str = "FR-001-AC-2";
const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const ANALYZER_VERSION: &str = "0.2.1";

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("analysis")
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut pending = vec![root.to_path_buf()];
    let mut snapshot = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                snapshot.push((path.clone(), None));
                pending.push(path);
            } else if kind.is_file() {
                snapshot.push((path.clone(), Some(fs::read(path).unwrap())));
            } else {
                snapshot.push((path, None));
            }
        }
    }
    snapshot.sort_by(|left, right| left.0.cmp(&right.0));
    snapshot
}

fn scope() -> ScopeRequest {
    ScopeRequest {
        scope: ids::ScopeRoot::open(fixture()).unwrap(),
        modules: ModuleSelection::Closed(vec![ids::ModuleRoot::open(fixture()).unwrap()]),
    }
}

fn obligations() -> Vec<quoin_quire_types::Obligation> {
    [AC1, AC2]
        .into_iter()
        .map(|id| quoin_quire_types::Obligation {
            id: id.to_owned(),
            identity: None,
            document: None,
            statement: "stated".to_owned(),
            target_ids: None,
            method: Some("Analysis".to_owned()),
            criticality: None,
            parameters: None,
        })
        .collect()
}

fn decision() -> TrustDecision {
    let context = ProducerContext {
        name: "filament-analyze".to_owned(),
        version: ANALYZER_VERSION.to_owned(),
        configuration: "run-package".to_owned(),
        validation_corpus: "tc-001-captures".to_owned(),
        input_contract: "filament.differential-report/v2".to_owned(),
        environment: "ci".to_owned(),
        adapter: None,
    };
    TrustDecision {
        schema_version: STORE_SCHEMA_VERSION,
        id: TrustDecisionId::parse("ETD-1").unwrap(),
        r#use: TrustUse {
            id: "U-analysis".to_owned(),
            intended_function: "consistency analysis".to_owned(),
            permitted_decisions: vec![POSITIVE_USE_DECISION.to_owned()],
        },
        decision: TrustDecisionKind::ReliedUpon,
        accepted_context: context.clone(),
        observed_context: Some(context),
        revalidate_on: vec![
            TrustTrigger::ProducerVersion,
            TrustTrigger::Configuration,
            TrustTrigger::ValidationCorpus,
            TrustTrigger::InputContract,
            TrustTrigger::Environment,
        ],
        validation_evidence: vec![quoin_evidence::types::TrustEvidenceReference {
            id: "V-1".to_owned(),
            reference: Some("evidence/v-1".to_owned()),
        }],
        limitations: Vec::new(),
        owner: "owner".to_owned(),
        decided_at: "2026-11-13T00:00:00Z".to_owned(),
    }
}

fn admitted() -> HostObservations {
    HostObservations {
        reliance: Some(decision()),
        selected_head: Some(HEAD.to_owned()),
        ..HostObservations::default()
    }
}

/// The admitted CI execution of the analysis act: the observed workflow,
/// dispatcher, runner and the one run-package invocation.
fn analysis_execution(file: &str) -> ExecutionAssociation {
    let invocation = format!("run-package:{file}");
    let targets = [AC1, AC2].map(|id| {
        serde_json::json!({"source": "fixture", "document": "spec", "id": id, "origin": "criterion"})
    });
    let observation = serde_json::from_value(serde_json::json!({
        "version": 1,
        "job": "analysis",
        "selection": {"targets": targets},
        "invocations": [{
            "id": invocation,
            "procedure": "run-package",
            "argv": ["filament-analyze", "run-package", "--z3", "/z3", "--cvc5", "/cvc5",
                "--producer-execute", "/producer", "--output", "report.json"],
            "tool": {"name": "filament-analyze", "version": ANALYZER_VERSION},
            "features": [],
            "env": {},
            "config_sources": [],
            "exit_code": 0,
            "result": "pass"
        }]
    }))
    .unwrap();
    ExecutionAssociation::Ci(Box::new(CiExecution {
        association: CiAssociation {
            system: "github".to_owned(),
            project: "agent-ix/quoin".to_owned(),
            run: "100".to_owned(),
            attempt: "1".to_owned(),
            job: "analysis".to_owned(),
            invocation,
        },
        workflow_path: ".github/workflows/evidence-observation.yml".to_owned(),
        reference: "refs/tags/v1.0.0".to_owned(),
        event: "push".to_owned(),
        dispatcher: "owner-1".to_owned(),
        dispatcher_is_owner: true,
        runner_labels: vec!["ubuntu-24.04".to_owned()],
        observation,
    }))
}

fn admitted_run(file: &str) -> RunObservation {
    RunObservation {
        run_kind: Some("analysis".to_owned()),
        performed_revision: Some(HEAD.to_owned()),
        execution: Some(analysis_execution(file)),
        actor: Some(ActorAdmission {
            actor: "signer-1".to_owned(),
            admission_ref: "admission-7".to_owned(),
            authorized: vec![AC1.to_owned(), AC2.to_owned()],
        }),
        ..RunObservation::default()
    }
}

struct Recorded {
    source: MemoryEvidence,
    report: Value,
    path: String,
}

impl Recorded {
    fn new(discharges: &[&str], suite: &str, timestamp: &str) -> Self {
        let mut source = MemoryEvidence::new();
        let mut result = parse_differential_report(REPORT).unwrap();
        let report = result.analysis_projection.take().unwrap();
        for entry in &mut result.entries {
            entry.trace_ids = Some(discharges.iter().map(|id| (*id).to_owned()).collect());
        }
        let recorded = record_run_with_analysis_projection(
            &mut source,
            &RecordRequest {
                suite: SuiteId::new(suite),
                tool: format!("filament-analyze {ANALYZER_VERSION}"),
                evidence_kind: None,
                lineage: None,
                timestamp: timestamp.to_owned(),
                entries: result.entries,
                source: None,
                measured_suite: None,
            },
            &obligations(),
            &quoin_evidence::origin::SourceState::default(),
            &report,
        )
        .unwrap();
        Self {
            source,
            report,
            path: recorded.run_path,
        }
    }

    fn runs(&self) -> Vec<RetainedRun> {
        use quoin_evidence::EvidenceSource;
        vec![RetainedRun {
            file: self.path.clone(),
            record: serde_json::from_str::<RunRecord>(
                &self.source.read(&self.path).unwrap().unwrap(),
            )
            .unwrap(),
            report: Some(self.report.clone()),
            observation: admitted_run(&self.path),
        }]
    }

    fn bindings(&self) -> Vec<Binding> {
        read_bindings(&self.source).unwrap().bindings
    }
}

fn count(
    runs: Vec<RetainedRun>,
    bindings: Vec<Binding>,
    requested: &[&str],
    host: HostObservations,
) -> Counted {
    let suites: BTreeSet<String> = runs
        .iter()
        .map(|run| run.record.suite.as_str().to_owned())
        .collect();
    compute(&Request {
        scope: scope(),
        requested: requested.iter().map(|id| (*id).to_owned()).collect(),
        requested_targets: vec![None; requested.len()],
        runs,
        bindings,
        unbacked_tests: Vec::new(),
        injections: Some(Vec::new()),
        mock_inspection_suites: Some(suites.into_iter().collect()),
        uninspected_tests: Vec::new(),
        host,
    })
    .unwrap()
}

fn status(outcome: &Counted, id: &str) -> CoverageMatrixStatus {
    outcome
        .report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == id)
        .unwrap()
        .status
}

#[trace("FR-153-CON-2")]
#[test]
fn counting_uses_supplied_record_projection_and_leaves_inputs_untouched() {
    let recorded = Recorded::new(&[AC1], "analysis-suite", "2026-11-13T00:00:00Z");
    let before_record = recorded.runs()[0].record.clone();
    let before_bindings = recorded.bindings();
    let fixture_before = snapshot_tree(&fixture());

    let outcome = count(recorded.runs(), recorded.bindings(), &[AC1], admitted());

    assert_eq!(status(&outcome, AC1), CoverageMatrixStatus::QualifiedRecord);
    assert_eq!(recorded.runs()[0].record, before_record);
    assert_eq!(recorded.bindings(), before_bindings);
    assert_eq!(snapshot_tree(&fixture()), fixture_before);
}

#[trace("FR-184-AC-19")]
#[test]
fn ordinary_analysis_projection_without_formal_rule_selection_is_eligible() {
    let recorded = Recorded::new(&[AC1], "analysis-suite", "2026-11-13T00:00:00Z");
    assert!(recorded.report.get("formal_rule_selection").is_none());

    let outcome = count(recorded.runs(), recorded.bindings(), &[AC1], admitted());

    assert_eq!(status(&outcome, AC1), CoverageMatrixStatus::QualifiedRecord);
    assert!(
        outcome
            .report
            .evidence_results
            .as_ref()
            .unwrap()
            .iter()
            .all(|result| result.cause != CauseCode::QualificationRejected)
    );
}

#[trace("FR-153-AC-5", "NFR-033-M-2")]
#[test]
fn requested_result_order_does_not_change_per_criterion_status() {
    let first = Recorded::new(&[AC1], "analysis-suite-a", "2026-11-13T00:00:00Z");
    let second = Recorded::new(&[AC1], "analysis-suite-b", "2026-11-14T00:00:00Z");
    let first_run = first.runs().remove(0);
    let second_run = second.runs().remove(0);
    let mut bindings = first.bindings();
    bindings.extend(second.bindings());

    let forward = count(
        vec![first_run.clone(), second_run.clone()],
        bindings.clone(),
        &[AC1],
        admitted(),
    );
    let reverse = count(vec![second_run, first_run], bindings, &[AC1], admitted());

    assert_eq!(status(&forward, AC1), status(&reverse, AC1));
    assert_eq!(
        forward.report.evidence_results,
        reverse.report.evidence_results
    );
}

#[trace("FR-153-AC-8", "NFR-033-M-3")]
#[test]
fn healthy_audit_alone_does_not_supply_a_positive_analysis_decision() {
    let recorded = Recorded::new(&[AC1], "analysis-suite", "2026-11-13T00:00:00Z");
    let audit = quoin_auditor::audit(&quoin_auditor::AuditInput {
        obligations: obligations()
            .into_iter()
            .filter(|obligation| obligation.id == AC1)
            .collect(),
        bindings: recorded.bindings(),
        runs: recorded.runs().into_iter().map(|run| run.record).collect(),
        injections: Some(Vec::new()),
        mock_inspection_suites: Some(vec!["analysis-suite".to_owned()]),
        uninspected_tests: Vec::new(),
        ..quoin_auditor::AuditInput::default()
    })
    .unwrap();
    assert!(audit.findings.is_empty(), "{:?}", audit.findings);
    assert!(audit.healthy.contains(&AC1.to_owned()), "{audit:?}");
    let outcome = count(
        recorded.runs(),
        recorded.bindings(),
        &[AC1],
        HostObservations::default(),
    );

    assert_ne!(status(&outcome, AC1), CoverageMatrixStatus::QualifiedRecord);
    assert!(
        outcome
            .report
            .record_binders
            .as_ref()
            .unwrap()
            .iter()
            .all(|binder| binder.target.id != AC1)
    );
    assert!(
        outcome
            .report
            .evidence_results
            .as_ref()
            .unwrap()
            .iter()
            .any(|result| result.cause == CauseCode::Unevaluated)
    );
}
