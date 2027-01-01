// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "assertions report the fixture step that did not qualify"
)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;

use super::owners as owner;
use super::*;
use crate::ops::design_approval::model::{
    BOARD, COMMON, COMMON_REVISION, Coordinate, MODEL, MODEL_SHA256, Principal, QUOIN, Reference,
    SpecRef,
};
use crate::protocol::canonical_json;
use crate::runtime::RuntimeSettings;

const DATE: &str = "2026-12-31T20:00:00Z";
const FIXTURE_MANIFEST: &str =
    include_str!("../../../../quoin-quire/tests/fixtures/repo/manifest.yaml");
const FIXTURE_REQUIREMENT: &str =
    include_str!("../../../../quoin-quire/tests/fixtures/repo/spec/FR-001-example.md");
const FIXTURE_MATRIX: &str =
    include_str!("../../../../quoin-quire/tests/fixtures/repo/spec/TM-001-matrix.md");

fn reference(kind: &str, issuer: &str, id: &str) -> Reference {
    Reference {
        kind: kind.into(),
        issuer: issuer.into(),
        issued_id: id.into(),
    }
}

fn coordinate(kind: &str, issuer: &str, id: &str) -> Coordinate {
    Coordinate {
        subject: reference(kind, issuer, id),
        revision: "one".into(),
    }
}

fn identity(issuer: &str) -> EventId {
    EventId {
        issuer: issuer.into(),
        event_id: Uuid::new_v4().to_string(),
    }
}

fn principal(id: &str) -> Principal {
    Principal {
        issuer: "ix://test/authority".into(),
        id: id.into(),
    }
}

fn unix_ok(command: &mut Command) -> String {
    let output = command.output().expect("launch isolated tool");
    assert!(
        output.status.success(),
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8")
        .trim()
        .into()
}

fn git(path: &Path, args: &[&str]) -> String {
    unix_ok(
        Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1"),
    )
}

fn bare_fixture(path: &Path) {
    fs::create_dir_all(path).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    git(path, &["init", "-q", "-b", "m02"]);
    fs::set_permissions(path.join(".git"), fs::Permissions::from_mode(0o700)).unwrap();
    git(path, &["config", "user.name", "M02 fixture"]);
    git(path, &["config", "user.email", "fixture@example.invalid"]);
}

fn write_trusted(path: &Path, content: impl AsRef<[u8]>) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[derive(Default)]
struct Owners {
    original: RefCell<Option<Value>>,
    current: RefCell<owner::OwnerCut>,
    serialized: Cell<bool>,
    visits: Cell<usize>,
}

impl owner::OwnerSource for Owners {
    fn event(&self, query: &owner::OwnerQuery) -> Result<Option<owner::PeerEvent>, CoreError> {
        Ok(self
            .original
            .borrow()
            .as_ref()
            .map(|original| owner::PeerEvent {
                original: original.clone(),
                revision: query.revision.clone(),
                principal: principal("reviewer"),
                provider_receipt: reference("provider_receipt", BOARD, "original-record"),
            }))
    }
    fn compare(
        &self,
        _: &owner::OwnerQuery,
        visit: &mut dyn FnMut(&owner::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        if self.serialized.get() {
            self.visits.set(self.visits.get() + 1);
            visit(&self.current.borrow())?;
        }
        Ok(())
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    uid: u32,
    candidate: PathBuf,
    command: PathBuf,
    keys: BTreeMap<&'static str, PathBuf>,
    enrollment: PathBuf,
    authorities: Value,
    revision: Revision,
    program: Coordinate,
    owners: Owners,
}

impl Fixture {
    fn new() -> Self {
        let verifier = std::env::var_os("QUOIN_TEST_ENGINEERING_ASSURANCE")
            .map(PathBuf::from)
            .expect("set QUOIN_TEST_ENGINEERING_ASSURANCE to a compatible executable");
        unix_ok(Command::new(&verifier).args(["signature-verify", "--help"]));
        let root = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(Path::new("/tmp").canonicalize().unwrap())
            .unwrap();
        let uid = fs::metadata(root.path()).unwrap().uid();
        let candidate = root.path().join("candidate");
        let command = root.path().join("commands");
        let document = root.path().join("document");
        let module = root.path().join("module");
        let store = root.path().join("state");
        let enrollment = root.path().join("enrollment.json");
        let allowed = root.path().join("allowed-signers");
        let enrolled_verifier = root.path().join("engineering-assurance");
        fs::create_dir(&candidate).unwrap();
        fs::create_dir(&module).unwrap();
        fs::set_permissions(&module, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir(&store).unwrap();
        fs::set_permissions(&store, fs::Permissions::from_mode(0o700)).unwrap();
        fs::copy(verifier, &enrolled_verifier).unwrap();
        fs::set_permissions(&enrolled_verifier, fs::Permissions::from_mode(0o755)).unwrap();
        write_trusted(&module.join("manifest.yaml"), FIXTURE_MANIFEST);
        bare_fixture(&command);
        bare_fixture(&document);
        git(&command, &["config", "gpg.format", "ssh"]);
        fs::create_dir(command.join("inputs")).unwrap();
        fs::create_dir(document.join("spec")).unwrap();
        fs::write(document.join("spec/FR-001-example.md"), FIXTURE_REQUIREMENT).unwrap();
        fs::write(document.join("spec/TM-001-matrix.md"), FIXTURE_MATRIX).unwrap();
        git(&document, &["add", "."]);
        git(&document, &["commit", "-qm", "pin documents"]);
        let revision = Revision {
            specification: SpecRef {
                repository: "agent-ix/m02-fixture".into(),
                specification_id: "S1".into(),
            },
            revision: git(&document, &["rev-parse", "HEAD"]),
        };
        let program = coordinate("program", BOARD, "fixture-program");
        let mut grants = Vec::new();
        let mut keys = BTreeMap::new();
        let mut allowed_lines = Vec::new();
        for (role, actor) in [
            ("spec_steward", "steward"),
            ("planner", "planner"),
            ("designer", "designer"),
            ("owner", "owner"),
        ] {
            let key = root.path().join(format!("{actor}-signing-key"));
            unix_ok(
                Command::new("ssh-keygen")
                    .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                    .arg(&key),
            );
            let public = unix_ok(Command::new("ssh-keygen").args(["-y", "-f"]).arg(&key));
            let signer = format!("{actor}@example.invalid");
            allowed_lines.push(format!("{signer} namespaces=\"git\" {public}\n"));
            keys.insert(actor, key);
            grants.push(json!({
                "signer": signer,
                "principal": principal(actor),
                "role": role,
                "authority": coordinate("grant", QUOIN, actor),
                "subject": revision,
                "revoked": false,
            }));
        }
        write_trusted(&allowed, allowed_lines.concat());
        let authorities = json!({
            "schema": "quoin.m02-enrollment/v1",
            "repository_root": candidate,
            "repository_id": revision.specification.repository,
            "program_revision": program,
            "command_repository": command,
            "command_prefix": "inputs",
            "command_head_ref": "refs/heads/m02",
            "document_repository": document,
            "verifier": enrolled_verifier,
            "allowed_signers": allowed,
            "store": store,
            "modules": [{"root":module,"digest":super::enrollment::module_digest(&module, uid).unwrap()}],
            "approved_model": MODEL,
            "approved_model_sha256": MODEL_SHA256,
            "approved_common_contract": COMMON,
            "approved_common_revision": COMMON_REVISION,
            "clock": reference("clock", QUOIN, "test-clock"),
            "grants": grants,
            "revisions": [{
                "subject": revision,
                "authors": [principal("steward"), principal("designer")],
                "authorship":reference("revision-authorship", QUOIN, "original-author-roster"),
                "scope": {"paths": ["spec"], "exclusions": []},
                "documents": ["spec/FR-001-example.md", "spec/TM-001-matrix.md"],
                "governing_machines": [],
                "boundary_contracts": [],
                "design_assessment": {
                    "subject": revision,
                    "decided_by": principal("reviewer"),
                    "no_further_design": true,
                    "original": reference("design-assessment", QUOIN, "exact-no-further-design"),
                },
            }],
        });
        write_trusted(&enrollment, canonical_json(&authorities).unwrap());
        Self {
            _root: root,
            uid,
            candidate,
            command,
            keys,
            enrollment,
            authorities,
            revision,
            program,
            owners: Owners::default(),
        }
    }

    fn request(&self, original: &EventId, version: u64) -> Value {
        json!({
            "repository": self.candidate,
            "subject": self.revision,
            "original": original,
            "expected_version": version,
        })
    }

    fn envelope(
        &self,
        kind: &str,
        role: &str,
        actor: &str,
        cause: Option<&EventId>,
        body: Value,
    ) -> Value {
        let mut model = coordinate("model_revision", QUOIN, "M02");
        model.revision = MODEL.into();
        json!({
            "event_id": identity(QUOIN), "event_kind": kind, "schema_version":"1",
            "producer": role, "producer_identity": principal(actor),
            "subject_kind":"specification", "subject_id": self.revision.specification,
            "subject_revision": self.revision,
            "occurred_at": {"clock": reference("clock", QUOIN, "test-clock"), "timestamp": DATE},
            "observed_at": DATE,
            "authority_reference": coordinate("grant", QUOIN, actor),
            "model_revision": model, "correlation_id":"test",
            "causation_event_id": cause, "evidence_references": [],
            "program_revision": self.program,
            "payload": body,
        })
    }

    fn declaration(&self, role: &str, brand: Option<&EventId>) -> Value {
        self.envelope("E015", role, if role == "planner" { "planner" } else { "steward" }, brand, json!({
            "occurred_at": DATE, "specification": self.revision.specification, "revision": self.revision,
            "requirements": [{"specification": self.revision.specification, "id": "FR-001"}],
        }))
    }

    fn append(&self, event: &Value, version: u64) -> Value {
        let actor = event["producer_identity"]["id"].as_str().unwrap();
        let key = self.keys.get(actor).unwrap();
        git(
            &self.command,
            &["config", "user.signingkey", key.to_str().unwrap()],
        );
        let path = format!("inputs/{}.json", Uuid::new_v4());
        fs::write(self.command.join(&path), canonical_json(event).unwrap()).unwrap();
        git(&self.command, &["add", &path]);
        git(
            &self.command,
            &["commit", "-q", "-S", "-m", "introduce immutable input"],
        );
        json!({
            "repository": self.candidate, "subject": self.revision,
            "commit": git(&self.command, &["rev-parse", "HEAD"]), "path": path,
            "expected_version": version,
        })
    }

    fn call(&self, operation: &str, value: &Value) -> Result<Response, CoreError> {
        dispatch_embedded(
            operation,
            value,
            &RuntimeSettings::default(),
            &self.enrollment,
            self.uid,
            &self.owners,
        )
    }

    fn moved(&self, operation: &str, value: &Value, expected: &str) -> Value {
        let result = self
            .call(operation, value)
            .unwrap_or_else(|error| panic!("{expected}: {error:?}"));
        assert_eq!(
            result.payload["decision"]["row"], expected,
            "{}",
            result.payload
        );
        result.payload
    }

    fn specify(&self) -> EventId {
        let declaration = self.declaration("spec_steward", None);
        let original: EventId = serde_json::from_value(declaration["event_id"].clone()).unwrap();
        self.moved(
            "design_approval.submit",
            &self.append(&declaration, 0),
            "M02-T01",
        );
        let planning = self.declaration("planner", Some(&original));
        self.moved(
            "design_approval.submit",
            &self.append(&planning, 1),
            "M02-T02",
        );
        original
    }

    fn review(&self, submission: &EventId) {
        let original = identity(BOARD);
        let mut model = coordinate("model_revision", BOARD, "M45");
        model.revision = "afd561e4c1af20fdad5173eed03e8ee83703547b".into();
        let receipt = reference("provider_receipt", BOARD, "original-record");
        self.owners.original.replace(Some(json!({
            "event_id": original, "event_kind": "E191", "schema_version":"1",
            "producer":"reviewer", "producer_identity": principal("reviewer"),
            "subject_kind":"review", "subject_id":{"id":"r1"}, "subject_revision":{"id":"r1","head":self.revision.revision},
            "occurred_at":{"clock":reference("clock", BOARD, "board-clock"),"timestamp":DATE},
            "observed_at":DATE, "authority_reference":coordinate("assignment", BOARD, "assigned-review"),
            "model_revision":model, "correlation_id":"review",
            "causation_event_id":submission, "evidence_references": [], "program_revision":self.program,
            "payload":{"occurred_at":DATE,"review":{"id":"r1"},"exact_head":{"commit":self.revision.revision},
                "method":{"id":"base"},"author":principal("reviewer"),"record_id":receipt},
        })));
        let review = owner::Review {
            id: Uuid::new_v4().to_string(),
            original: original.clone(),
            revision: self.revision.clone(),
            reviewer: principal("reviewer"),
            methods: vec![json!({"id":"base"}).as_object().unwrap().clone()],
            findings: vec![],
        };
        let mut cut = self.owners.current.borrow_mut();
        cut.findings = Some(owner::FindingsReadback {
            revision: self.revision.clone(),
            review_id: review.id.clone(),
            complete_index: coordinate("index", BOARD, "complete-M46"),
            blocking: vec![],
            answers: vec![],
            resubmission: None,
        });
        cut.review = Some(owner::ReviewReadback {
            revision: self.revision.clone(),
            current: Some(review),
            assigned: Some(principal("reviewer")),
            provider_receipt: Some(receipt),
            fence: coordinate("assignment", BOARD, "current-M45"),
            authors: vec![principal("steward"), principal("designer")],
            submission: submission.clone(),
        });
        drop(cut);
        self.owners.serialized.set(true);
        self.moved(
            "design_approval.apply",
            &self.request(&original, 3),
            "M02-T08",
        );
    }

    fn approval_cut(&self) -> owner::ApprovalReadback {
        let scope = owner::PlanScope {
            plan: coordinate("plan", QUOIN, "M70-p1"),
            protected_version: "v1".into(),
            subject: self.revision.clone(),
            pins: vec![reference("pin", QUOIN, &self.revision.revision)],
            policy: coordinate("policy", QUOIN, "governing-policy"),
            agreement: coordinate("agreement", QUOIN, "agreement"),
            cut: "cut-1".into(),
        };
        let original = identity(QUOIN);
        let method = coordinate("method", QUOIN, "base");
        use owner::FenceOwner::{
            Agreement, Evidence, Findings, Plan, Policy, Qualification, Subject, Withdrawal,
        };
        let fences = [
            Plan,
            Agreement,
            Policy,
            Subject,
            Findings,
            Evidence,
            Qualification,
            Withdrawal,
        ]
        .into_iter()
        .map(|fence| (fence, coordinate("fence", QUOIN, &format!("{fence:?}"))))
        .collect::<BTreeMap<_, _>>();
        owner::ApprovalReadback {
            scope: scope.clone(),
            decision: original.clone(),
            original_outbox: original,
            findings: coordinate("findings", BOARD, "all-closed"),
            subject_status: coordinate("status", QUOIN, "live"),
            subject_live: true,
            methods: Some(vec![owner::RequiredMethod {
                method: method.clone(),
                qualification: false,
            }]),
            evidence: vec![owner::MethodEvidence {
                original: identity(QUOIN),
                version: 2,
                scope: scope.clone(),
                method,
                receipt: reference("provider_receipt", QUOIN, "original-E282"),
                references: [
                    json!({"id":"first"}),
                    json!({"id":"duplicate"}),
                    json!({"id":"duplicate"}),
                ]
                .into_iter()
                .map(|value| value.as_object().unwrap().clone())
                .collect(),
                result: owner::EvidenceResult::OriginalV2Accepted,
            }],
            qualification: Some(owner::Qualification::NotRequired {
                scope,
                applicability: reference("record", QUOIN, "no-qualification-required"),
            }),
            adverse: vec![],
            fences,
        }
    }

    fn new_revision(&mut self, specification_id: &str) {
        let document = PathBuf::from(self.authorities["document_repository"].as_str().unwrap());
        git(
            &document,
            &[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "pin a distinct immutable revision",
            ],
        );
        self.revision = Revision {
            specification: SpecRef {
                repository: self.revision.specification.repository.clone(),
                specification_id: specification_id.into(),
            },
            revision: git(&document, &["rev-parse", "HEAD"]),
        };
        let mut entry = self.authorities["revisions"][0].clone();
        entry["subject"] = json!(self.revision);
        entry["design_assessment"]["subject"] = json!(self.revision);
        self.authorities["revisions"]
            .as_array_mut()
            .unwrap()
            .push(entry);
        let mut grants = self.authorities["grants"]
            .as_array()
            .unwrap()
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>();
        for grant in &mut grants {
            grant["subject"] = json!(self.revision);
        }
        self.authorities["grants"]
            .as_array_mut()
            .unwrap()
            .extend(grants);
        fs::write(&self.enrollment, canonical_json(&self.authorities).unwrap()).unwrap();
    }

    fn submit_and_review(&self, declaration: &EventId) {
        let submission = self.envelope("E016", "designer", "designer", Some(declaration),
            json!({"occurred_at":DATE,"design_revision":self.revision,"machines":[],"contracts":[]}));
        self.moved(
            "design_approval.submit",
            &self.append(&submission, 2),
            "M02-T05",
        );
        self.review(&serde_json::from_value(submission["event_id"].clone()).unwrap());
    }

    fn approval_request(&self) -> Value {
        let approval = self.envelope(
            "M02-OwnerApprovalRequested",
            "owner",
            "owner",
            None,
            json!({"occurred_at":DATE,"owner_approval_request_id":Uuid::new_v4(),
                "specification_revision":self.revision,"requested_by":principal("owner")}),
        );
        self.append(&approval, 4)
    }
}

#[trace("FR-311-AC-1", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_signed_steward_and_planner_use_normal_dispatch() {
    let mut fixture = Fixture::new();
    let steward = fixture.declaration("spec_steward", None);
    let original: EventId = serde_json::from_value(steward["event_id"].clone()).unwrap();
    let request = fixture.append(&steward, 0);
    let mut spoof = request.clone();
    spoof["role"] = json!("owner");
    assert_eq!(
        fixture
            .call("design_approval.submit", &spoof)
            .unwrap_err()
            .code,
        CoreErrorCode::BadRequest
    );
    fixture.moved("design_approval.submit", &request, "M02-T01");
    let planner = fixture.declaration("planner", Some(&original));
    let planner_request = fixture.append(&planner, 1);
    let mut wrong_model = planner.clone();
    wrong_model["model_revision"]["revision"] = json!("injected-model");
    assert!(
        fixture
            .call("design_approval.submit", &fixture.append(&wrong_model, 1))
            .is_err()
    );
    fixture.authorities["grants"][1]["revoked"] = json!(true);
    fs::write(
        &fixture.enrollment,
        canonical_json(&fixture.authorities).unwrap(),
    )
    .unwrap();
    assert!(
        fixture
            .call("design_approval.submit", &planner_request)
            .is_err()
    );
    fixture.authorities["grants"][1]["revoked"] = json!(false);
    fs::write(
        &fixture.enrollment,
        canonical_json(&fixture.authorities).unwrap(),
    )
    .unwrap();
    let replay = fixture.moved("design_approval.submit", &request, "M02-T01");
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["published_events"], 0);
    fixture.moved("design_approval.submit", &planner_request, "M02-T02");
    let record = fixture
        .call(
            "design_approval.receipt",
            &json!({"repository":fixture.candidate,
        "subject":fixture.revision,"original":original}),
        )
        .unwrap();
    assert_eq!(
        record.payload["provenance"]["original"],
        canonical_json(&steward).unwrap()
    );
    let mut conflicting = steward;
    conflicting["correlation_id"] = json!("changed");
    assert!(
        fixture
            .call("design_approval.submit", &fixture.append(&conflicting, 2))
            .is_err()
    );
}

#[trace("FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_owner_cut_serializes_native_approval_and_retirement() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let submission = fixture.envelope(
        "E016",
        "designer",
        "designer",
        Some(&declaration),
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":[],"contracts":[]}),
    );
    fixture.moved(
        "design_approval.submit",
        &fixture.append(&submission, 2),
        "M02-T05",
    );
    let submission_id = serde_json::from_value(submission["event_id"].clone()).unwrap();
    fixture.review(&submission_id);
    let approval = fixture.envelope("M02-OwnerApprovalRequested", "owner", "owner", None,
        json!({"occurred_at":DATE,"owner_approval_request_id":Uuid::new_v4(),"specification_revision":fixture.revision,"requested_by":principal("owner")}));
    let approval_request = fixture.append(&approval, 4);
    fixture.owners.current.borrow_mut().approval = Some(fixture.approval_cut());
    fixture.owners.serialized.set(false);
    let pending = fixture
        .call("design_approval.submit", &approval_request)
        .unwrap();
    assert_eq!(pending.payload["rejection"]["status"], "unknown");
    fixture.owners.serialized.set(true);
    let accepted = fixture.moved("design_approval.submit", &approval_request, "M02-T12");
    assert_eq!(
        accepted["decision"]["emitted_events"][0]["event"]["payload"]["acceptance_evidence"],
        json!([{"id":"first"},{"id":"duplicate"},{"id":"duplicate"}])
    );
    let governing =
        json!({"repository":fixture.candidate,"specification":fixture.revision.specification});
    assert_eq!(
        fixture
            .call("design_approval.current", &governing)
            .unwrap()
            .payload["governing"]["phase"],
        "Approved"
    );
    let request = fixture.envelope("M02-OwnerRetirementRequested", "owner", "owner", None,
        json!({"occurred_at":DATE,"owner_retirement_request_id":Uuid::new_v4(),"revision":fixture.revision,
            "disposition":{"withdrawn":{"code":"retracted","detail":"Owner retracted the design"}},
            "requested_by":principal("owner")}));
    let prepared = fixture.moved(
        "design_approval.submit",
        &fixture.append(&request, 5),
        "M02-T17a",
    );
    let prepared_event: EventId = serde_json::from_value(
        prepared["decision"]["emitted_events"][0]["event"]["event_id"].clone(),
    )
    .unwrap();
    let retired = fixture.request(&prepared_event, 6);
    assert_eq!(
        fixture
            .call("design_approval.reconcile", &retired)
            .unwrap()
            .payload["status"],
        "pending"
    );
    fixture.owners.current.borrow_mut().ready = Some(owner::ReadyReadback {
        revision: fixture.revision.clone(),
        complete_index: coordinate("index", BOARD, "complete-M04"),
        cases: ["case-one", "case-two"]
            .into_iter()
            .map(|id| owner::ReadyCase {
                case: reference("case", BOARD, id),
                case_revision: coordinate("case", BOARD, id),
                governing_plan_revision: coordinate("plan", BOARD, "plan-before-retirement"),
            })
            .collect(),
    });
    let retirement = fixture.moved("design_approval.reconcile", &retired, "M02-T17");
    let outputs = retirement["decision"]["emitted_events"].as_array().unwrap();
    assert_eq!(outputs.len(), 3);
    assert_eq!(
        outputs[1]["event"]["payload"]["original_cause"],
        outputs[0]["event"]["event_id"]
    );
    assert_eq!(
        outputs[2]["event"]["payload"]["original_cause"],
        outputs[0]["event"]["event_id"]
    );
    assert_ne!(
        outputs[1]["event"]["event_id"],
        outputs[2]["event"]["event_id"]
    );
    assert!(
        fixture
            .call("design_approval.current", &governing)
            .unwrap()
            .payload["governing"]
            .is_null()
    );
    let replayed = fixture.moved("design_approval.submit", &approval_request, "M02-T12");
    assert_eq!(accepted["decision"], replayed["decision"]);
    assert_eq!(replayed["published_events"], 0);
}

#[trace("FR-311-AC-1", "FR-311-AC-2", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_missing_run_denies_and_pending_e331_remains_visible() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let mut managed = fixture.envelope(
        "E016",
        "designer",
        "designer",
        Some(&declaration),
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":[],"contracts":[]}),
    );
    managed["session_generation"] = json!(coordinate(
        "native_session",
        QUOIN,
        &Uuid::new_v4().to_string()
    ));
    let missing_run = fixture
        .call("design_approval.submit", &fixture.append(&managed, 2))
        .unwrap_err();
    assert_eq!(missing_run.context["source"], "M02-workflow-launch");
    let withdrawal = fixture.envelope("E331", "owner", "owner", None,
        json!({"occurred_at":DATE,"revision":fixture.revision,"reason":{"code":"cancelled","detail":"current scope withdrawn"}}));
    let withdrawal_request = fixture.append(&withdrawal, 2);
    let original: EventId = serde_json::from_value(withdrawal["event_id"].clone()).unwrap();
    let pending = fixture
        .call("design_approval.submit", &withdrawal_request)
        .unwrap();
    assert_eq!(pending.payload["rejection"]["status"], "unknown");
    let receipt = fixture
        .call(
            "design_approval.receipt",
            &json!({
                "repository":fixture.candidate,"subject":fixture.revision,"original":original,
            }),
        )
        .unwrap();
    assert_eq!(
        receipt.payload["provenance"]["original"],
        canonical_json(&withdrawal).unwrap()
    );
    fixture.owners.current.borrow_mut().withdrawal = Some(owner::WithdrawalReadback {
        original: original.clone(),
        revision: fixture.revision.clone(),
        source_digest: receipt.payload["provenance"]["digest"]
            .as_str()
            .unwrap()
            .into(),
        review: owner::ReviewClosure::NoOpenReview(coordinate("index", BOARD, "M45-complete")),
        lookup: owner::WithdrawalLookup::CapturedPending,
    });
    fixture.owners.serialized.set(true);
    let captured = fixture
        .call("design_approval.reconcile", &fixture.request(&original, 2))
        .unwrap();
    assert_eq!(captured.payload["rejection"]["status"], "unknown");
    fixture
        .owners
        .current
        .borrow_mut()
        .withdrawal
        .as_mut()
        .unwrap()
        .lookup = owner::WithdrawalLookup::NoMatch {
        lookup: coordinate("index", QUOIN, "M70-complete"),
        admission_fence: coordinate("fence", QUOIN, "same-admission-fence"),
    };
    let withdrawn = fixture.moved(
        "design_approval.reconcile",
        &fixture.request(&original, 2),
        "M02-T15b",
    );
    assert_eq!(withdrawn["decision"]["emitted_events"], json!([]));
}

#[trace("FR-311-AC-3", "FR-311-AC-5")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_same_specification_reapproval_refuses_and_distinct_successor_retires() {
    let mut fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    fixture.owners.current.borrow_mut().approval = Some(fixture.approval_cut());
    let accepted = fixture.moved(
        "design_approval.submit",
        &fixture.approval_request(),
        "M02-T12",
    );
    let original_governing: EventId = serde_json::from_value(
        accepted["decision"]["emitted_events"][0]["event"]["event_id"].clone(),
    )
    .unwrap();
    let approved_revision = fixture.revision.clone();

    fixture.new_revision("S1");
    let revise = fixture.declaration("spec_steward", Some(&original_governing));
    fixture.moved(
        "design_approval.submit",
        &fixture.append(&revise, 5),
        "M02-T18",
    );
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    fixture.owners.current.borrow_mut().approval = Some(fixture.approval_cut());
    let refused = fixture.moved(
        "design_approval.submit",
        &fixture.approval_request(),
        "M02-T13",
    );
    assert_eq!(refused["decision"]["emitted_events"], json!([]));

    fixture.new_revision("S2");
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    fixture.owners.current.borrow_mut().approval = Some(fixture.approval_cut());
    fixture.moved(
        "design_approval.submit",
        &fixture.approval_request(),
        "M02-T12",
    );
    let successor = fixture.revision.specification.clone();
    fixture.revision = approved_revision;
    let retirement = fixture.envelope("M02-OwnerRetirementRequested", "owner", "owner", None,
        json!({"occurred_at":DATE,"owner_retirement_request_id":Uuid::new_v4(),"revision":fixture.revision,
            "requested_by":principal("owner"),"disposition":{"successor":successor}}));
    let prepared = fixture.moved(
        "design_approval.submit",
        &fixture.append(&retirement, 6),
        "M02-T16a",
    );
    let local: EventId = serde_json::from_value(
        prepared["decision"]["emitted_events"][0]["event"]["event_id"].clone(),
    )
    .unwrap();
    fixture.owners.current.borrow_mut().ready = Some(owner::ReadyReadback {
        revision: fixture.revision.clone(),
        complete_index: coordinate("index", BOARD, "complete-M04-zero-cases"),
        cases: Vec::new(),
    });
    let retired = fixture.moved(
        "design_approval.reconcile",
        &fixture.request(&local, 7),
        "M02-T16",
    );
    let outputs = retired["decision"]["emitted_events"].as_array().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        outputs[0]["event"]["payload"]["disposition"]["successor"],
        json!(successor)
    );
    let successor_governing = fixture
        .call(
            "design_approval.current",
            &json!({
                "repository":fixture.candidate,"specification":successor,
            }),
        )
        .unwrap();
    assert_eq!(
        successor_governing.payload["governing"]["phase"],
        "Approved"
    );
}
