// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An Inspection attestation with a signed response names its obligation by id
//! alone, so the id must state one selected row (FR-116-AC-31).

use quoin_evidence::qualify::manual::{AdmittedInspection, Signed, Signer};
use quoin_quire_types::TargetLocus;
use serde_json::json;

use super::{
    AC2, CauseCode, Counted, HEAD, HostObservations, ModuleSelection, Request, ScopeRequest,
    TrustDecision, admitted, causes, compute, copy_tree, counted, decision, fixture, fs, ids,
    trace,
};

const FIRST: &str = "quoin.inspection-attestation/v1";
const SIGNED: &str = "quoin.inspection-attestation/v2";

/// The fixture with the method Inspection on its second criterion, and another
/// document whose only row has the same id when it is `shared`.
fn specs(shared: bool) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    copy_tree(&fixture(), directory.path());
    for file in fs::read_dir(directory.path().join("spec")).unwrap() {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        let line = "vocabulary shall be consistent. | Analysis |";
        let inspected = line.replace("Analysis", "Inspection");
        fs::write(path, text.replace(line, &inspected)).unwrap();
    }
    if shared {
        fs::write(
            directory.path().join("spec/FR-009-other.md"),
            format!("---\nid: FR-009\ntype: FR\ntitle: Same id\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| {AC2} | Another criterion has the same id. | Inspection |\n"),
        )
        .unwrap();
    }
    directory
}

fn count(specs: &tempfile::TempDir, host: HostObservations) -> Counted {
    compute(&Request {
        scope: ScopeRequest {
            scope: ids::ScopeRoot::open(specs.path()).unwrap(),
            modules: ModuleSelection::Closed(vec![ids::ModuleRoot::open(specs.path()).unwrap()]),
        },
        requested: Vec::new(),
        requested_targets: Vec::new(),
        runs: Vec::new(),
        bindings: Vec::new(),
        unbacked_tests: Vec::new(),
        injections: Some(Vec::new()),
        mock_inspection_suites: Some(Vec::new()),
        uninspected_tests: Vec::new(),
        host,
    })
    .unwrap()
}

fn target(specs: &tempfile::TempDir) -> TargetLocus {
    let found = count(specs, HostObservations::default());
    let criterion = found
        .report
        .coverage_matrix
        .iter()
        .flat_map(|requirement| &requirement.criteria)
        .find(|criterion| criterion.id == AC2)
        .unwrap();
    serde_json::from_value(serde_json::to_value(&criterion.identity).unwrap()).unwrap()
}

fn relied() -> TrustDecision {
    let of_use = "qualify-inspection-act";
    let mut decision = decision(("recorder", "1.0"), &[]);
    of_use.clone_into(&mut decision.r#use.id);
    decision.r#use.permitted_decisions = vec![of_use.to_owned()];
    decision
}

fn inspected(protocol: &str, finding: &str, target: &TargetLocus) -> HostObservations {
    HostObservations {
        act_reliance: vec![relied()],
        signed_inspection_reliance: Some(relied()),
        inspections: vec![AdmittedInspection {
            signed: Signed {
                file: "spec/evidence/inspections/a.json".to_owned(),
                commit: Some(HEAD.to_owned()),
                signer: Signer::Admitted {
                    actor: "owner@example.invalid".to_owned(),
                    admission_ref: "admitted".to_owned(),
                },
                record: serde_json::from_value(json!({
                    "protocol": protocol,
                    "targets": [{
                        "target": target,
                        "material": ["ci.yml"],
                        "questions": [{ "id": "Q1", "text": "?", "finding": finding, "note": "" }],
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

#[trace("FR-116-AC-31")]
#[test]
fn a_signed_pass_of_an_id_that_two_rows_state_is_unevaluated() {
    for shared in [false, true] {
        let specs = specs(shared);
        let target = target(&specs);
        let judged =
            |protocol: &str, finding: &str| count(&specs, inspected(protocol, finding, &target));
        // The commit signature covers the whole file, document and row included.
        let first = judged(FIRST, "pass");
        assert_eq!(counted(&first), 1, "{:?}", causes(&first));

        let signed = judged(SIGNED, "pass");
        let found = causes(&signed);
        assert_eq!(counted(&signed), usize::from(!shared), "{found:?}");
        let ambiguous = found.iter().any(|(cause, detail)| {
            *cause == CauseCode::Unevaluated && detail.contains("more than one selected row")
        });
        assert_eq!(ambiguous, shared, "{found:?}");

        let failed = causes(&judged(SIGNED, "fail"));
        assert!(
            failed.iter().any(|(cause, _)| *cause == CauseCode::Failed),
            "{failed:?}"
        );
    }
}
