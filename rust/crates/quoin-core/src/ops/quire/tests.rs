// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `quire` domain, decided against an engine in memory.
//!
//! Every test here substitutes a [`FakeEngine`] for the granted host, so the
//! whole domain — the request shapes, the ceilings, the exit mapping and the
//! two projections — is exercised with no repository on disk. That is the
//! property `tests/tc_library_containment.rs` makes a rule: `ops/quire/` is
//! handed what it may walk and acquires nothing.
//!
//! What a coverage rollup or a classification COMPUTES is `quoin-quire`'s and
//! is pinned there against the engine. What is pinned here is the boundary:
//! that a request reaches those functions unchanged, that a refusal reaches the
//! caller as the status the retained `runQuire` exited with, and that the
//! payload carries the fields — and only the fields — `src/quire/` handed its
//! six callers.
//!
//! Provenance: quoin#502

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use quoin_quire::properties::{
    AcShape, Criterion, Document, Extraction, PropertyShape, Report, Unresolved, UnresolvedReason,
};
use serde_json::{Value, json};

use crate::capabilities::{Capabilities, QuireHost};
use crate::error::CoreErrorCode;
use crate::protocol::Response;

use super::{MAX_SCALAR_BYTES, coverage, design_matrix, properties};

/// What the fake engine was asked, and what it will answer.
///
/// The recorded arguments are half the point: the operation's own contract is
/// that a scope and a module list reach the engine unchanged, and only the host
/// can testify to that.
#[derive(Default)]
struct FakeEngine {
    obligations: Vec<quoin_quire::model::Obligation>,
    diagnostics: Vec<quoin_quire::model::CoverageDiagnostic>,
    matrix: Vec<quoin_quire::model::CoverageMatrixRequirement>,
    implements: Vec<quoin_quire::model::ImplementsRecord>,
    carried_vocabulary: BTreeMap<String, Vec<String>>,
    documents: Vec<Document>,
    unresolved: Vec<Unresolved>,
    failure: Option<quoin_quire::ErrorCode>,
    design_matrix_failure: bool,
    design_result: Option<quoin_quire::design_matrix::DesignMatrix>,
    snapshot: Vec<quoin_quire::coverage::DocumentRead>,
    seen: std::cell::RefCell<Vec<Call>>,
}

/// What one call handed the host.
struct Call {
    scope: PathBuf,
    modules: Vec<PathBuf>,
}

impl FakeEngine {
    fn declined(&self) -> Option<quoin_quire::Error> {
        match self.failure? {
            quoin_quire::ErrorCode::TraceabilityModelUndeclared => {
                Some(quoin_quire::Error::TraceabilityModelUndeclared)
            }
            other => panic!("this double only declines with a code it can construct: {other:?}"),
        }
    }

    fn record(&self, scope: &Path, modules: &[PathBuf]) {
        self.seen.borrow_mut().push(Call {
            scope: scope.to_path_buf(),
            modules: modules.to_vec(),
        });
    }
}

impl QuireHost for FakeEngine {
    fn document_snapshot(
        &self,
        scope: &Path,
    ) -> Result<Vec<quoin_quire::coverage::DocumentRead>, quoin_quire::Error> {
        self.record(scope, &[]);
        Ok(self.snapshot.clone())
    }

    fn unread_documents(&self, _root: &Path) -> Vec<quoin_quire::coverage::DocumentRead> {
        Vec::new()
    }

    fn coverage(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::coverage::Outcome, quoin_quire::Error> {
        self.record(scope, modules);
        if let Some(error) = self.declined() {
            return Err(error);
        }
        let mut report = quire_report();
        report.obligations.clone_from(&self.obligations);
        report.diagnostics.clone_from(&self.diagnostics);
        report.coverage_matrix.clone_from(&self.matrix);
        report
            .carried_vocabulary
            .clone_from(&self.carried_vocabulary);
        Ok(quoin_quire::coverage::Outcome {
            report,
            declared_ids: BTreeSet::new(),
            // A corpus notice is not carried (only source warnings are); a
            // double that emitted none could not distinguish "dropped" from
            // "never there".
            notices: vec![quoin_quire::Notice {
                kind: quoin_quire::NoticeKind::Corpus,
                message: "an advisory nobody has ever been shown".to_owned(),
                path: None,
            }],
            source_symbols: Vec::new(),
            nested_tests: Vec::new(),
            test_claims: Vec::new(),
            unread: Vec::new(),
            recognition: quoin_quire_types::Recognition::default(),
            documents: Vec::new(),
        })
    }

    fn advise_inputs(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::advise::Inputs, quoin_quire::Error> {
        self.record(scope, modules);
        let mut report = quire_report();
        report.obligations.clone_from(&self.obligations);
        report.diagnostics.clone_from(&self.diagnostics);
        report.coverage_matrix.clone_from(&self.matrix);
        report
            .carried_vocabulary
            .clone_from(&self.carried_vocabulary);
        Ok(quoin_quire::advise::Inputs {
            coverage: quoin_quire::coverage::Outcome {
                report,
                declared_ids: BTreeSet::new(),
                notices: Vec::new(),
                source_symbols: Vec::new(),
                nested_tests: Vec::new(),
                test_claims: Vec::new(),
                unread: Vec::new(),
                recognition: quoin_quire_types::Recognition::default(),
                documents: self.snapshot.clone(),
            },
            properties: quoin_quire::properties::Outcome {
                report: quoin_quire::properties::Report {
                    documents: self.documents.clone(),
                    engine: None,
                },
                unresolved: self.unresolved.clone(),
                notices: Vec::new(),
            },
        })
    }

    fn design_join(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::model::RelationReport, quoin_quire::Error> {
        self.record(scope, modules);
        Ok(quoin_quire::model::RelationReport {
            relations: vec![],
            errors: vec![],
            flow: None,
            repeated_keys: vec![],
            unread_documents: vec![],
            unread_sources: vec![],
        })
    }

    fn design_matrix(
        &self,
        scope: &Path,
        modules: &[PathBuf],
    ) -> Result<quoin_quire::design_matrix::Outcome, quoin_quire::Error> {
        self.record(scope, modules);
        if self.design_matrix_failure {
            return Err(quoin_quire::Error::DesignMatrixUnknownRelation {
                name: "unlisted".to_owned(),
            });
        }
        if let Some(error) = self.declined() {
            return Err(error);
        }
        let mut report = quire_report();
        report.obligations.clone_from(&self.obligations);
        report.diagnostics.clone_from(&self.diagnostics);
        report.implements.clone_from(&self.implements);
        report.coverage_matrix.clone_from(&self.matrix);
        report
            .carried_vocabulary
            .clone_from(&self.carried_vocabulary);
        Ok(quoin_quire::design_matrix::Outcome {
            report,
            design_matrix: self.design_result.clone().unwrap_or_else(|| {
                quoin_quire::design_matrix::DesignMatrix {
                    entries: vec![],
                    errors: vec![],
                    unread_documents: vec![],
                    unread_sources: vec![],
                }
            }),
            notices: Vec::new(),
            source_symbols: Vec::new(),
            test_claims: Vec::new(),
            unread: Vec::new(),
            recognition: quoin_quire_types::Recognition::default(),
        })
    }

    fn properties(
        &self,
        scope: &Path,
        modules: &[PathBuf],
        _documents: &[String],
    ) -> Result<quoin_quire::properties::Outcome, quoin_quire::Error> {
        self.record(scope, modules);
        if let Some(error) = self.declined() {
            return Err(error);
        }
        Ok(quoin_quire::properties::Outcome {
            report: Report {
                documents: self.documents.clone(),
                engine: None,
            },
            unresolved: self.unresolved.clone(),
            notices: Vec::new(),
        })
    }
}

/// `quire.design_matrix` carries the design payload and is a registered operation.
///
/// Provenance: PLAT-1590
#[trace("FR-165-AC-18")]
#[test]
fn design_matrix_is_registered_and_keeps_coverage_available() {
    let engine = FakeEngine::default();
    assert!(crate::dispatch::OPERATIONS.contains(&"quire.design_matrix"));
    let grant = Capabilities::with_quire(&engine);
    let design =
        crate::dispatch::dispatch("quire.design_matrix", &json!({ "scope": "/repo" }), &grant)
            .unwrap();
    let coverage =
        crate::dispatch::dispatch("quire.coverage", &json!({ "scope": "/repo" }), &grant).unwrap();
    assert_eq!(design.outcome.code(), coverage.outcome.code());
    assert_eq!(design.payload["coverage_matrix"], json!([]));
    assert_eq!(design.payload["design_matrix_errors"], json!([]));
    assert_eq!(
        coverage.payload.get("design_matrix"),
        None,
        "quire.coverage keeps its existing shape"
    );
}

/// Provenance: PLAT-2045.
#[trace("NFR-011-M-2")]
#[test]
fn advise_inputs_returns_both_axes_from_its_single_host_call() {
    let engine = FakeEngine {
        documents: vec![Document {
            document: "spec/FR-001.md".to_owned(),
            archetype: "FR".to_owned(),
            criteria: Vec::new(),
        }],
        ..FakeEngine::default()
    };
    assert!(crate::dispatch::OPERATIONS.contains(&"quire.advise_inputs"));
    let response = crate::dispatch::dispatch(
        "quire.advise_inputs",
        &json!({ "scope": "/repo", "modules": ["/module"] }),
        &Capabilities::with_quire(&engine),
    )
    .expect("advise inputs response");

    assert_eq!(response.payload["coverage"]["obligations"], json!([]));
    assert_eq!(response.payload["properties"]["shapes"], json!({}));
    let calls = engine.seen.borrow();
    assert_eq!(calls.len(), 1, "advise inputs performs one host Spec load");
    assert_eq!(calls[0].scope, PathBuf::from("/repo"));
    assert_eq!(calls[0].modules, [PathBuf::from("/module")]);
}

#[trace("NFR-011-M-2")]
#[test]
fn document_snapshot_returns_the_host_selected_paths_and_read_results() {
    let engine = FakeEngine {
        snapshot: vec![
            quoin_quire::coverage::DocumentRead {
                path: PathBuf::from("/repo/spec/FR-001.md"),
                content: Some("requirement bytes".to_owned()),
                error: None,
            },
            quoin_quire::coverage::DocumentRead {
                path: PathBuf::from("/repo/spec/FR-002.md"),
                content: None,
                error: Some("permission denied".to_owned()),
            },
        ],
        ..FakeEngine::default()
    };
    assert!(crate::dispatch::OPERATIONS.contains(&"quire.document_snapshot"));
    let response = crate::dispatch::dispatch(
        "quire.document_snapshot",
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap();

    assert_eq!(
        response.payload,
        json!({
            "documents": [
                {"path":"/repo/spec/FR-001.md", "content":"requirement bytes"},
                {"path":"/repo/spec/FR-002.md", "error":"permission denied"}
            ]
        })
    );
    let calls = engine.seen.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].scope, PathBuf::from("/repo"));
    assert_eq!(calls[0].modules, [] as [PathBuf; 0]);
}

/// Partial design results preserve dropped-relation errors beside valid entries.
#[trace("FR-165-AC-21")]
#[test]
fn design_matrix_preserves_errors_alongside_valid_sibling_entries() {
    let entry = quoin_quire::design_matrix::DesignMatrixEntry {
        document: "spec/FR-001.md".to_owned(),
        repo: None,
        id: None,
        criticality: None,
        carried: None,
        criteria: vec![],
        design: None,
    };
    let error = quoin_quire::design_matrix::DroppedRelation {
        module: "modules/design".to_owned(),
        item: "semantic-link".to_owned(),
        reason: "unavailable relation implementation".to_owned(),
    };
    let engine = FakeEngine {
        design_result: Some(quoin_quire::design_matrix::DesignMatrix {
            entries: vec![entry.clone()],
            errors: vec![error.clone()],
            unread_documents: vec![],
            unread_sources: vec![],
        }),
        ..FakeEngine::default()
    };
    let response = design_matrix(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap();

    assert_eq!(response.payload["coverage_matrix"], json!([entry]));
    assert_eq!(response.payload["design_matrix_errors"], json!([error]));
}

/// The marks on production code cross in the engine's own spelling, and no mark
/// leaves no member.
#[trace("FR-115-AC-36")]
#[test]
fn design_matrix_carries_the_marks_on_production_code() {
    let marks = vec![quoin_quire::model::ImplementsRecord {
        path: "src/lamp.c".to_owned(),
        symbol: "lamp_start".to_owned(),
        trace_id: "FR-001-AC-1".to_owned(),
        form: "c-implements-comment".to_owned(),
    }];
    let payload_of = |implements| {
        let engine = FakeEngine {
            implements,
            ..FakeEngine::default()
        };
        let request = json!({ "scope": "/repo" });
        design_matrix(&request, &Capabilities::with_quire(&engine))
            .unwrap()
            .payload
    };
    let expected = serde_json::to_value(&marks).unwrap();
    assert_eq!(payload_of(marks)["implements"], expected);
    assert!(payload_of(Vec::new()).get("implements").is_none());
}

#[trace("FR-205-AC-8")]
#[test]
fn design_matrix_rejects_the_coverage_only_formalization_identity_flag() {
    let error = design_matrix(
        &json!({
            "scope":"/repo",
            "include_formalization_identities":true
        }),
        &Capabilities::none(),
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.context["op"], "quire.design_matrix");
}

/// An undeclared relation is refused with its named cause and no matrix payload.
///
/// Provenance: PLAT-1590
#[trace("FR-165-AC-17")]
#[test]
fn design_matrix_undeclared_relation_is_a_named_refusal() {
    let engine = FakeEngine {
        design_matrix_failure: true,
        ..FakeEngine::default()
    };
    let error = design_matrix(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.outcome().code(), 2);
    assert_eq!(error.context["reason"], "design-matrix-failed");
    assert!(error.message.contains("unlisted"));
}

/// Other operation failures retain coverage's request, host, and error mappings.
///
/// Provenance: PLAT-1590
#[trace("FR-165-AC-19")]
#[test]
fn design_matrix_uses_coverage_request_and_host_taxonomy() {
    let engine = FakeEngine::default();
    let oversized = design_matrix(
        &json!({ "scope": "/repo", "modules": ["/".repeat(MAX_SCALAR_BYTES + 1)] }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap_err();
    assert_eq!(oversized.code, CoreErrorCode::Refused);
    assert_eq!(oversized.outcome().code(), 2);
    assert_eq!(oversized.context["op"], "quire.design_matrix");
    let coverage_error = coverage(
        &json!({ "scope": "/repo", "modules": ["/".repeat(MAX_SCALAR_BYTES + 1)] }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap_err();
    assert_eq!(
        (oversized.code, oversized.outcome().code()),
        (coverage_error.code, coverage_error.outcome().code())
    );

    let missing_host =
        design_matrix(&json!({ "scope": "/repo" }), &Capabilities::none()).unwrap_err();
    let coverage_missing_host =
        coverage(&json!({ "scope": "/repo" }), &Capabilities::none()).unwrap_err();
    assert_eq!(missing_host.code, coverage_missing_host.code);
    assert_eq!(missing_host.outcome().code(), 4);
}

/// An empty engine report. `CoverageReport` is `Default`, and every field this
/// boundary does not carry stays at it.
fn quire_report() -> quoin_quire::model::CoverageReport {
    quoin_quire::model::CoverageReport::default()
}

/// One engine obligation, with every optional field populated.
fn obligation() -> quoin_quire::model::Obligation {
    quoin_quire::model::Obligation {
        source: "acceptance-criterion".to_owned(),
        id: "FR-001-AC-1".to_owned(),
        document: "spec/FR-001.md".to_owned(),
        statement: "The command reports coverage.".to_owned(),
        method: Some("Test".to_owned()),
        parameters: BTreeMap::from([("threshold".to_owned(), "0.9".to_owned())]),
        criticality: Some("high".to_owned()),
        target_ids: vec!["TC-1249".to_owned()],
    }
}

/// The same obligation with both collections empty.
fn bare_obligation() -> quoin_quire::model::Obligation {
    quoin_quire::model::Obligation {
        method: None,
        parameters: BTreeMap::new(),
        criticality: None,
        target_ids: Vec::new(),
        id: "FR-001-AC-2".to_owned(),
        ..obligation()
    }
}

fn diagnostic() -> quoin_quire::model::CoverageDiagnostic {
    quoin_quire::model::CoverageDiagnostic {
        declaration: "acceptance-criterion".to_owned(),
        reason: "uncatalogued-verification-method".to_owned(),
        message: "the method is not in the catalog".to_owned(),
        path: Some("spec/FR-001.md".to_owned()),
        line: Some(20),
        value: Some("Inspection".to_owned()),
        guidance: None,
    }
}

/// One classified criterion. `row_id` is the only field the projection reads
/// besides `property`, so the rest are filled once and never varied.
fn criterion(row_id: Option<&str>, property: PropertyShape) -> Criterion {
    Criterion {
        row_id: row_id.map(str::to_owned),
        statement: "The command reports coverage.".to_owned(),
        line: Some(20),
        shape: AcShape::Assertion,
        property,
        extractable: true,
        extraction: Extraction::Extractable,
        domain: None,
        precondition: None,
        oracle: None,
        signals: Vec::new(),
        obligation: None,
    }
}

fn document(criteria: Vec<Criterion>) -> Document {
    Document {
        document: "spec/FR-001.md".to_owned(),
        archetype: "FR".to_owned(),
        criteria,
    }
}

fn payload(response: &Response) -> &Value {
    &response.payload
}

/// `quire.coverage` carries the engine's obligations, and an empty collection
/// stays the absence it was on the wire.
///
/// Provenance: quoin#502
#[trace("FR-099")]
#[test]
fn coverage_projects_the_obligations_the_engine_derived() {
    let engine = FakeEngine {
        obligations: vec![obligation(), bare_obligation()],
        diagnostics: vec![diagnostic()],
        ..FakeEngine::default()
    };
    let request = json!({ "scope": "/repo", "modules": ["/modules/quoin"] });
    let response = coverage(&request, &Capabilities::with_quire(&engine)).unwrap();

    assert_eq!(response.outcome.code(), 0);
    let obligations = payload(&response)["obligations"].as_array().unwrap();
    assert_eq!(obligations.len(), 2);
    assert!(
        payload(&response).get("formalization_identities").is_none(),
        "default coverage output remains unchanged"
    );
    assert_eq!(obligations[0]["id"], "FR-001-AC-1");
    assert_eq!(obligations[0]["target_ids"], json!(["TC-1249"]));
    assert_eq!(obligations[0]["parameters"]["threshold"], "0.9");
    assert!(
        obligations[1].get("target_ids").is_none(),
        "an empty target list must serialise as an absent key, as quire emits it"
    );
    assert!(
        obligations[1].get("parameters").is_none(),
        "an empty parameter map must serialise as an absent key, not as `{{}}`"
    );

    let diagnostics = payload(&response)["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["reason"], "uncatalogued-verification-method");
    assert_eq!(diagnostics[0]["value"], "Inspection");
}

/// FR-205 opts into Quire's exact authored identity without changing default coverage payloads.
#[trace("FR-205-AC-8")]
#[test]
fn coverage_can_expose_authored_identity_only_when_requested() {
    let engine = FakeEngine {
        obligations: vec![obligation()],
        ..FakeEngine::default()
    };
    let request = json!({
        "scope":"/repo",
        "include_formalization_identities":true
    });
    let response = coverage(&request, &Capabilities::with_quire(&engine)).unwrap();
    assert_eq!(
        payload(&response)["formalization_identities"],
        json!([{
            "source":"acceptance-criterion",
            "document":"spec/FR-001.md",
            "id":"FR-001-AC-1"
        }])
    );
}

/// One engine `coverage_matrix` entry covering every status and an ignored
/// and a non-ignored binder.
fn engine_matrix() -> Vec<quoin_quire::model::CoverageMatrixRequirement> {
    use quoin_quire::model::{
        CoverageMatrixBinder, CoverageMatrixClaimReason, CoverageMatrixCriterion,
        CoverageMatrixRequirement, CoverageMatrixStatus, CoverageMatrixUnbackedClaim,
    };
    let binder = |ignored, gated| CoverageMatrixBinder {
        path: "tests/a.rs".to_owned(),
        line: 7,
        column: 4,
        qualified_name: "tc_1_a".to_owned(),
        kind: "function".to_owned(),
        ignored,
        gated,
    };
    let criterion = |id: &str, method: Option<&str>, binders, status| CoverageMatrixCriterion {
        id: id.to_owned(),
        statement: "The command reports coverage.".to_owned(),
        method: method.map(str::to_owned),
        binders,
        unbacked_claims: if id == "FR-001-AC-2" {
            vec![CoverageMatrixUnbackedClaim {
                reason: CoverageMatrixClaimReason::UnmarkedTraceId,
                id: "FR-001-AC-2".to_owned(),
                path: "tests/a.rs".to_owned(),
                line: 12,
                symbol: "tests::tc_1_a".to_owned(),
            }]
        } else {
            Vec::new()
        },
        record_binders: None,
        identity: None,
        status,
    };
    vec![CoverageMatrixRequirement {
        document: "spec/FR-001.md".to_owned(),
        criticality: None,
        carried: None,
        criteria: vec![
            criterion(
                "FR-001-AC-0",
                Some("Test"),
                Vec::new(),
                CoverageMatrixStatus::QualifiedRecord,
            ),
            criterion(
                "FR-001-AC-1",
                Some("Test"),
                vec![binder(false, false)],
                CoverageMatrixStatus::Tagged,
            ),
            criterion(
                "FR-001-AC-2",
                None,
                Vec::new(),
                CoverageMatrixStatus::Untagged,
            ),
            criterion(
                "FR-001-AC-3",
                Some("Test"),
                vec![binder(true, false)],
                CoverageMatrixStatus::TaggedByIgnoredTest,
            ),
            criterion(
                "FR-001-AC-4",
                Some("Inspection"),
                Vec::new(),
                CoverageMatrixStatus::MethodWithoutSymbol,
            ),
            criterion(
                "FR-001-AC-5",
                Some("Test"),
                Vec::new(),
                CoverageMatrixStatus::Retired,
            ),
            criterion(
                "FR-001-AC-6",
                Some("Inspection"),
                Vec::new(),
                CoverageMatrixStatus::InspectionRecord,
            ),
            criterion(
                "FR-001-AC-7",
                Some("Test"),
                vec![binder(false, true)],
                CoverageMatrixStatus::Gated,
            ),
        ],
    }]
}

/// `quire.coverage` carries `coverage_matrix` in the engine's own spelling:
/// the projection equals the engine's `Serialize` output minus `statement`,
/// so a renamed field or status in quire-rs fails here rather than reading
/// as an empty or wrong column downstream. An empty matrix stays absent.
#[trace("FR-115-AC-7", "FR-115-AC-45")]
#[test]
fn coverage_projects_the_engine_matrix_in_its_own_spelling() {
    let engine = FakeEngine {
        matrix: engine_matrix(),
        ..FakeEngine::default()
    };
    let response = coverage(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap();

    let mut expected = serde_json::to_value(engine_matrix()).unwrap();
    for criterion in expected[0]["criteria"].as_array_mut().unwrap() {
        criterion.as_object_mut().unwrap().remove("statement");
        criterion["test_case_binders"] = json!([]);
    }
    assert_eq!(payload(&response)["coverage_matrix"], expected);
    assert_eq!(
        expected[0]["criteria"][3]["status"],
        "tagged-by-ignored-test"
    );
    assert_eq!(expected[0]["criteria"][7]["status"], "gated");
    assert_eq!(expected[0]["criteria"][7]["binders"][0]["gated"], true);

    let empty = FakeEngine::default();
    let response = coverage(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&empty),
    )
    .unwrap();
    assert!(
        payload(&response).get("coverage_matrix").is_none(),
        "an empty matrix is omitted, as quire omits it"
    );
}

/// `quire.coverage` carries what a document states under each declared carried
/// name, and the ordered vocabulary of each, exactly as the engine reports
/// them: the class floors (FR-160) read both and hold neither.
#[trace("FR-160-AC-8", "FR-160-AC-9")]
#[test]
fn coverage_carries_the_stated_values_and_the_vocabulary_as_written() {
    let mut matrix = engine_matrix();
    matrix[0].carried = json!({ "class": "class-2" }).as_object().cloned();
    let engine = FakeEngine {
        matrix,
        carried_vocabulary: BTreeMap::from([(
            "class".to_owned(),
            vec!["class-1".to_owned(), "class-2".to_owned()],
        )]),
        ..FakeEngine::default()
    };
    let response = coverage(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap();
    assert_eq!(
        payload(&response)["coverage_matrix"][0]["carried"],
        json!({ "class": "class-2" })
    );
    assert_eq!(
        payload(&response)["carried_vocabulary"],
        json!({ "class": ["class-1", "class-2"] })
    );
}

/// The scope and module roots reach the engine as the caller spelled them.
///
/// Provenance: quoin#502
#[trace("FR-099")]
#[test]
fn the_request_reaches_the_engine_unchanged() {
    let engine = FakeEngine::default();
    let request = json!({ "scope": "/repo", "modules": ["/m/one", "/m/two"] });
    coverage(&request, &Capabilities::with_quire(&engine)).unwrap();

    let seen = engine.seen.borrow();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].scope, PathBuf::from("/repo"));
    assert_eq!(
        seen[0].modules,
        vec![PathBuf::from("/m/one"), PathBuf::from("/m/two")]
    );
}

/// An absent `modules` is ambient discovery, and reaches the host as the empty
/// list that says so rather than as a refusal.
///
/// Provenance: quoin#502
#[trace("FR-099")]
#[test]
fn an_absent_module_list_is_ambient_discovery() {
    let engine = FakeEngine::default();
    let response = coverage(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    );
    assert_eq!(response.unwrap().outcome.code(), 0);
    assert_eq!(engine.seen.borrow()[0].modules.len(), 0);
}

/// `quire.properties` answers with the shape MAP `quoin advise` built by hand,
/// keyed on the obligation id, and skips a criterion that has no id to key on.
///
/// Provenance: quoin#502
#[test]
fn properties_answers_with_the_shape_map_keyed_on_the_obligation_id() {
    let engine = FakeEngine {
        documents: vec![document(vec![
            criterion(Some("FR-001-AC-1"), PropertyShape::RoundTrip),
            criterion(None, PropertyShape::Invariant),
            criterion(Some("FR-001-AC-2"), PropertyShape::ErrorCase),
        ])],
        unresolved: vec![Unresolved {
            document: "spec/assets/logo.md".to_owned(),
            reason: UnresolvedReason::ArchetypeUndeclared,
        }],
        ..FakeEngine::default()
    };
    let request = json!({ "scope": "/repo", "documents": ["spec/FR-001.md"] });
    let response = properties(&request, &Capabilities::with_quire(&engine)).unwrap();

    let shapes = &payload(&response)["shapes"];
    assert_eq!(shapes["FR-001-AC-1"]["property"], "round-trip");
    assert_eq!(shapes["FR-001-AC-1"]["archetype"], "FR");
    assert_eq!(shapes["FR-001-AC-2"]["property"], "error-case");
    assert_eq!(
        shapes.as_object().unwrap().len(),
        2,
        "a criterion with no row_id has no obligation to offer a shape for"
    );
    assert_eq!(
        payload(&response)["unresolved"],
        json!(["spec/assets/logo.md"]),
        "a document that resolved to no archetype is reported, not raised"
    );
}

/// An unresolved document is a partial result and not a failure — the exit
/// status `runQuireAllowFailure` existed to swallow (agent-ix/quoin#103).
///
/// Provenance: quoin#502
#[trace("FR-031-AC-11")]
#[test]
fn an_unresolved_document_is_a_clean_partial_answer() {
    let engine = FakeEngine {
        documents: vec![document(vec![criterion(
            Some("FR-001-AC-1"),
            PropertyShape::Example,
        )])],
        unresolved: vec![Unresolved {
            document: "spec/assets/plan.md".to_owned(),
            reason: UnresolvedReason::ArchetypeUnknown {
                archetype: "Sketch".to_owned(),
            },
        }],
        ..FakeEngine::default()
    };
    let response = properties(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .expect("a partial classification is an answer");
    assert_eq!(response.outcome.code(), 0);
    assert_eq!(payload(&response)["shapes"].as_object().unwrap().len(), 1);
}

/// An engine refusal reaches the caller as exit 2, naming the rule that
/// declined — which is the whole of what "quire exited 1" could not say
/// (quoin#106).
///
/// Provenance: quoin#502
#[trace("FR-099")]
#[test]
fn an_engine_refusal_names_the_rule_that_declined() {
    let engine = FakeEngine {
        failure: Some(quoin_quire::ErrorCode::TraceabilityModelUndeclared),
        ..FakeEngine::default()
    };
    let error = coverage(
        &json!({ "scope": "/repo" }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.outcome().code(), 2);
    assert_eq!(error.context["op"], "quire.coverage");
    assert_eq!(error.context["quire_code"], "QQ-1020");
}

/// A misspelled member is refused rather than silently dropped (rust-style §11).
///
/// Provenance: quoin#502
#[test]
fn an_unknown_member_is_refused() {
    let engine = FakeEngine::default();
    let error = coverage(
        &json!({ "scope": "/repo", "module": ["/m/one"] }),
        &Capabilities::with_quire(&engine),
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::BadRequest);
    assert_eq!(error.outcome().code(), 3);
    assert!(
        engine.seen.borrow().is_empty(),
        "a request that does not parse must not reach the engine"
    );
}

/// Every path is bounded before any walk begins, on both operations and on
/// every repeated field.
///
/// Provenance: quoin#502
#[test]
fn an_oversized_path_is_refused_before_any_walk() {
    let engine = FakeEngine::default();
    let grant = Capabilities::with_quire(&engine);
    let oversized = "/".repeat(MAX_SCALAR_BYTES + 1);

    let error = coverage(&json!({ "scope": "/repo", "modules": [oversized] }), &grant).unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.context["field"], "modules");
    assert_eq!(error.context["limit_bytes"], MAX_SCALAR_BYTES.to_string());

    let error = properties(
        &json!({ "scope": "/repo", "documents": [oversized] }),
        &grant,
    )
    .unwrap_err();
    assert_eq!(error.code, CoreErrorCode::Refused);
    assert_eq!(error.context["field"], "documents");

    assert!(
        engine.seen.borrow().is_empty(),
        "a refused request must not reach the engine"
    );
}

/// A build that dispatched a quire operation without granting a host is a build
/// fault (4), never a refusal aimed at the caller (2).
///
/// Provenance: quoin#502
#[test]
fn a_missing_grant_is_an_internal_fault() {
    for (op, result) in [
        (
            "quire.coverage",
            coverage(&json!({ "scope": "/repo" }), &Capabilities::none()),
        ),
        (
            "quire.properties",
            properties(&json!({ "scope": "/repo" }), &Capabilities::none()),
        ),
    ] {
        let error = result.unwrap_err();
        assert_eq!(error.code, CoreErrorCode::Io);
        assert_eq!(error.outcome().code(), 4);
        assert_eq!(error.context["op"], op);
    }
}
