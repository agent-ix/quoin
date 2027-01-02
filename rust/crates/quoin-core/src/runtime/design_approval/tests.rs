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
use owner::FenceOwner::{
    Agreement, Evidence, Findings, Plan, Policy, Qualification, Subject, Withdrawal,
};
use quoin_test_support::copy_unlinked_executable;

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
    rotation: RefCell<Option<(PathBuf, Value)>>,
    serialized: Cell<bool>,
    visits: Cell<usize>,
    interrupt: bool,
}

impl owner::OwnerSource for Owners {
    fn event(&self, query: &owner::OwnerQuery) -> Result<Option<owner::PeerEvent>, CoreError> {
        Ok(self
            .original
            .borrow()
            .as_ref()
            .map(|original| board_event(query, original)))
    }
    fn compare(
        &self,
        _: &owner::OwnerQuery,
        visit: &mut dyn FnMut(&owner::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        if self.interrupt {
            std::process::exit(75);
        }
        if self.serialized.get() {
            self.visits.set(self.visits.get() + 1);
            if let Some((path, rotated)) = self.rotation.borrow_mut().take() {
                let lock = File::options()
                    .write(true)
                    .open(path.with_extension("json.lock"))
                    .unwrap();
                lock.try_lock()
                    .expect("owner can rotate before the protected M02 comparison");
                write_trusted(&path, canonical_json(&rotated).unwrap());
            }
            visit(&self.current.borrow())?;
        }
        Ok(())
    }
}

#[trace("FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_shared_store_survives_parallel_redelivery_and_interrupted_comparison() {
    const WORKER_MODE: &str = "QUOIN_M02_STORE_WORKER";
    if let Some(path) = std::env::var_os(WORKER_MODE) {
        store_worker(Path::new(&path));
        return;
    }
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let launch = |name: &str, input: &Value, interrupt: bool, board: &Value| {
        let path = fixture.root.path().join(name);
        write_trusted(&path, canonical_json(&json!({
            "enrollment":fixture.enrollment,"uid":fixture.uid,"input":input,"interrupt":interrupt,"board":board
        })).unwrap());
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::tc_m02_shared_store_survives_parallel_redelivery_and_interrupted_comparison"
                )
                .split_once("::")
                .unwrap()
                .1,
                "--ignored",
                "--test-threads=4",
            ])
            .env(WORKER_MODE, &path)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        (path.with_extension("result"), child)
    };
    let submission = fixture.envelope(
        "E016",
        "designer",
        "designer",
        Some(&declaration),
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":[],"contracts":[]}),
    );
    let request = fixture.append(&submission, 2);
    let (_, mut interrupted) = launch("interrupted", &request, true, &Value::Null);
    assert_eq!(interrupted.wait().unwrap().code(), Some(75));
    let receipt = fixture
        .call(
            "design_approval.receipt",
            &json!({"repository":fixture.candidate,
        "subject":fixture.revision,"original":submission["event_id"]}),
        )
        .unwrap();
    assert!(receipt.payload["decision"].is_null());
    let recovered = fixture.moved("design_approval.submit", &request, "M02-T05");
    assert_eq!(recovered["replayed"], false);
    let receipt = fixture
        .call(
            "design_approval.receipt",
            &accepted_locator(&fixture, &recovered),
        )
        .unwrap();
    assert_eq!(receipt.payload["decision"], recovered["decision"]);
    let submission_id = serde_json::from_value(submission["event_id"].clone()).unwrap();
    let original = fixture.prepare_review(&submission_id);
    let locator = fixture.request(&original, 3);
    let board = json!({"event":fixture.owners.original.borrow().as_ref().unwrap(),"submission":submission_id});
    let (first_path, mut first) = launch("first", &locator, false, &board);
    let (second_path, mut second) = launch("second", &locator, false, &board);
    assert!(first.wait().unwrap().success());
    assert!(second.wait().unwrap().success());
    let published = one_publication(&first_path, &second_path);
    let replay = fixture.moved("design_approval.apply", &locator, "M02-T08");
    assert_eq!(replay["decision"], published["decision"]);
    assert_eq!(replay["published_events"], 0);

    let store = Path::new(fixture.authorities["store"].as_str().unwrap());
    fs::remove_file(store.join("state.json")).unwrap();
    assert!(fixture.call("design_approval.submit", &request).is_err());
    assert!(store.join("state.initialized").is_file());
    assert!(!store.join("state.json").exists());
}

fn one_publication(first_path: &Path, second_path: &Path) -> Value {
    let result = |path| serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap();
    let first = result(first_path);
    let second = result(second_path);
    let fresh = [&first, &second]
        .into_iter()
        .filter(|value| value["replayed"] == false)
        .collect::<Vec<_>>();
    assert_eq!(fresh.len(), 1, "{first} {second}");
    assert_eq!(fresh[0]["published_events"], 1);
    for outcome in [&first, &second] {
        if outcome["busy"].is_null() {
            assert_eq!(outcome["decision"], fresh[0]["decision"]);
        } else {
            assert_eq!(outcome["busy"], true);
        }
    }
    fresh[0].clone()
}

fn store_worker(path: &Path) {
    let request: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let owners = Owners {
        interrupt: request["interrupt"].as_bool().unwrap(),
        ..Owners::default()
    };
    let operation = if request["board"].is_null() {
        "design_approval.submit"
    } else {
        install_review_fixture(
            &owners,
            request["board"]["event"].clone(),
            &serde_json::from_value(request["input"]["subject"].clone()).unwrap(),
            &serde_json::from_value(request["board"]["submission"].clone()).unwrap(),
        );
        "design_approval.apply"
    };
    let response = dispatch_embedded(
        operation,
        &request["input"],
        &RuntimeSettings::default(),
        Path::new(request["enrollment"].as_str().unwrap()),
        u32::try_from(request["uid"].as_u64().unwrap()).unwrap(),
        &owners,
    )
    .map_or_else(
        |error| {
            assert_eq!(error.context["source"], "M02-state-lock", "{error:?}");
            json!({"busy":true})
        },
        |result| result.payload,
    );
    write_trusted(
        &path.with_extension("result"),
        canonical_json(&response).unwrap(),
    );
}

fn object(value: &Value) -> Object {
    value.as_object().unwrap().clone()
}

fn board_event(query: &owner::OwnerQuery, original: &Value) -> owner::PeerEvent {
    let body = &original["payload"];
    let subject = object(&original["subject_id"]);
    let subject_revision = object(&original["subject_revision"]);
    let provider_receipt = reference("provider_receipt", BOARD, "original-record");
    let review = || owner::OriginalMember {
        raw: object(&body["review"]),
        value: body["review"]["id"].as_str().unwrap().into(),
    };
    let head = |name| owner::OriginalMember {
        raw: object(&body[name]),
        value: body[name]["commit"].as_str().unwrap().into(),
    };
    let finding = || owner::Finding {
        id: serde_json::from_value(body["finding"]["id"].clone()).unwrap(),
        record: object(&body["finding"]),
    };
    let finding_subject = || owner::OriginalMember {
        raw: subject.clone(),
        value: serde_json::from_value(original["subject_id"].clone()).unwrap(),
    };
    let binding = match original["event_kind"].as_str().unwrap() {
        "E191" => owner::BoardBinding::Review {
            review: review(),
            head: head("exact_head"),
            author: owner::OriginalMember {
                raw: object(&body["author"]),
                value: serde_json::from_value(body["author"].clone()).unwrap(),
            },
            receipt: owner::OriginalMember {
                raw: object(&body["record_id"]),
                value: serde_json::from_value(body["record_id"].clone()).unwrap(),
            },
            subject: owner::OriginalMember {
                raw: subject,
                value: original["subject_id"]["id"].as_str().unwrap().into(),
            },
            subject_revision,
        },
        "E192" => owner::BoardBinding::Finding {
            review: review(),
            finding: finding(),
            subject: finding_subject(),
            subject_revision,
        },
        "E194" => owner::BoardBinding::Verification {
            finding: finding(),
            head: head("correction_head"),
            proposal: serde_json::from_value(original["causation_event_id"].clone()).unwrap(),
            subject: finding_subject(),
            subject_revision,
        },
        kind => panic!("unexpected Board fixture kind {kind}"),
    };
    owner::PeerEvent {
        original: original.clone(),
        revision: query.revision.clone(),
        principal: serde_json::from_value(original["producer_identity"].clone()).unwrap(),
        provider_receipt,
        binding,
    }
}

struct Fixture {
    root: tempfile::TempDir,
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

fn compatible_verifier() -> PathBuf {
    let verifier = std::env::var_os("QUOIN_TEST_ENGINEERING_ASSURANCE")
        .map(PathBuf::from)
        .expect("set QUOIN_TEST_ENGINEERING_ASSURANCE to a compatible executable");
    unix_ok(Command::new(&verifier).args(["signature-verify", "--help"]));
    verifier
}

impl Fixture {
    fn new() -> Self {
        let verifier = compatible_verifier();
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
        copy_unlinked_executable(&verifier, &enrolled_verifier).unwrap();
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
        let (keys, grants) = fixture_grants(root.path(), &allowed, &revision);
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
            root,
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

    fn receipt(&self, original: &EventId) -> Value {
        self.call(
            "design_approval.receipt",
            &json!({
                "repository":self.candidate,"subject":self.revision,"original":original
            }),
        )
        .unwrap()
        .payload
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
        let mut original = json!({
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
        });
        original["payload"] = body;
        original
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

    fn prepare_review(&self, submission: &EventId) -> EventId {
        let original = identity(BOARD);
        let review_id = Uuid::new_v4().to_string();
        let mut model = coordinate("model_revision", BOARD, "M45");
        model.revision = "35c79953d3a2661d7d2524ff33f8bed0f5478fcb".into();
        let receipt = reference("provider_receipt", BOARD, "original-record");
        let envelope = json!({
            "event_id": original, "event_kind": "E191", "schema_version":"1",
            "producer":"review_authority", "producer_identity": principal("board-review-authority"),
            "subject_kind":"review", "subject_id":{"id":review_id}, "subject_revision":{"id":review_id,"head":self.revision.revision},
            "occurred_at":{"clock":reference("clock", BOARD, "board-clock"),"timestamp":DATE},
            "observed_at":DATE, "authority_reference":coordinate("readback", BOARD, "original-M45-posting"),
            "model_revision":model, "correlation_id":"review",
            "causation_event_id":identity(BOARD), "evidence_references": [], "program_revision":self.program,
            "payload":{"occurred_at":DATE,"review":{"id":review_id},"exact_head":{"commit":self.revision.revision},
                "method":{"id":"base"},"author":principal("reviewer"),"record_id":receipt},
        });
        install_review_fixture(&self.owners, envelope, &self.revision, submission);
        original
    }

    fn review(&self, submission: &EventId) {
        let original = self.prepare_review(submission);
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

    fn mixed_approval_cut(&self) -> owner::ApprovalReadback {
        let mut approval = self.approval_cut();
        let first = &mut approval.evidence[0];
        first.version = 1;
        first.result = owner::EvidenceResult::OriginalV1Sufficient;
        let second_method = coordinate("method", QUOIN, "second");
        approval.evidence.push(owner::MethodEvidence {
            original: identity(QUOIN),
            version: 2,
            scope: approval.scope.clone(),
            method: second_method,
            receipt: reference("provider_receipt", QUOIN, "second-E282"),
            references: vec![object(&json!({"id":"last"}))],
            result: owner::EvidenceResult::OriginalV2Accepted,
        });
        let (methods, indexes, current) = approval.evidence.iter().fold(
            (Vec::new(), Vec::new(), Vec::new()),
            |(mut methods, mut indexes, mut current), evidence| {
                let method = &evidence.method;
                let run = coordinate("run", QUOIN, &method.subject.issued_id);
                methods.push(owner::RequiredMethod {
                    method: method.clone(),
                    qualification: true,
                });
                indexes.push(owner::QualificationIndex {
                    scope: approval.scope.clone(),
                    method: method.clone(),
                    index: coordinate("index", QUOIN, &method.subject.issued_id),
                    latest: run.clone(),
                });
                current.push(owner::QualificationRun {
                    method: method.clone(),
                    run,
                    recorded: identity(QUOIN),
                    basis: identity(QUOIN),
                    custody: reference("receipt", QUOIN, &method.subject.issued_id),
                    scope: approval.scope.clone(),
                    passed: true,
                });
                (methods, indexes, current)
            },
        );
        approval.methods = Some(methods);
        approval.qualification = Some(owner::Qualification::Required {
            scope: approval.scope.clone(),
            latest_indexes: indexes,
            current,
        });
        approval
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
        let submission = self.submit_design(declaration);
        self.review(&submission);
    }

    fn submit_design(&self, declaration: &EventId) -> EventId {
        let submission = self.envelope("E016", "designer", "designer", Some(declaration),
            json!({"occurred_at":DATE,"design_revision":self.revision,"machines":[],"contracts":[]}));
        self.moved(
            "design_approval.submit",
            &self.append(&submission, 2),
            "M02-T05",
        );
        serde_json::from_value(submission["event_id"].clone()).unwrap()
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

fn fixture_grants(
    root: &Path,
    allowed: &Path,
    revision: &Revision,
) -> (BTreeMap<&'static str, PathBuf>, Vec<Value>) {
    let mut grants = Vec::new();
    let mut keys = BTreeMap::new();
    let mut allowed_lines = Vec::new();
    for (role, actor) in [
        ("spec_steward", "steward"),
        ("planner", "planner"),
        ("designer", "designer"),
        ("owner", "owner"),
    ] {
        let key = root.join(format!("{actor}-signing-key"));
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
            "signer":signer,"principal":principal(actor),"role":role,"authority":coordinate("grant",QUOIN,actor),
            "subject":revision,"revoked":false,
        }));
    }
    write_trusted(allowed, allowed_lines.concat());
    (keys, grants)
}

fn install_review_fixture(
    owners: &Owners,
    envelope: Value,
    revision: &Revision,
    submission: &EventId,
) {
    let read = |name: &str| envelope[name].clone();
    let review = owner::Review {
        id: envelope["payload"]["review"]["id"].as_str().unwrap().into(),
        original: serde_json::from_value(read("event_id")).unwrap(),
        revision: revision.clone(),
        reviewer: serde_json::from_value(envelope["payload"]["author"].clone()).unwrap(),
        methods: vec![object(&envelope["payload"]["method"])],
        findings: vec![],
    };
    let receipt =
        serde_json::from_value::<Reference>(envelope["payload"]["record_id"].clone()).unwrap();
    let mut cut = owners.current.borrow_mut();
    cut.findings = Some(owner::FindingsReadback {
        revision: revision.clone(),
        review_id: review.id.clone(),
        complete_index: coordinate("index", BOARD, "complete-M46"),
        blocking: vec![],
        answers: vec![],
        resubmission: None,
    });
    cut.review = Some(owner::ReviewReadback {
        revision: revision.clone(),
        acceptance: Some(owner::ReviewAcceptance {
            review_id: review.id.clone(),
            recorded: review.original.clone(),
            provider: receipt.clone(),
            disposition: coordinate("review-disposition", BOARD, "accepted-review"),
            accepted: true,
        }),
        assigned: Some(review.reviewer.clone()),
        current: Some(review),
        provider_receipt: Some(receipt),
        fence: coordinate("assignment", BOARD, "current-M45"),
        recording: Some(owner::ReviewRecording {
            cause: serde_json::from_value(read("causation_event_id")).unwrap(),
            authority: serde_json::from_value(read("authority_reference")).unwrap(),
        }),
        authors: vec![principal("steward"), principal("designer")],
        submission: submission.clone(),
    });
    owners.original.replace(Some(envelope));
    owners.serialized.set(true);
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
    write_trusted(
        &fixture.command.join(".git/shallow"),
        format!("{}\n", request["commit"].as_str().unwrap()),
    );
    let shallow = fixture
        .call("design_approval.submit", &request)
        .unwrap_err();
    assert_eq!(shallow.context["source"], "signed-input");
    assert!(
        shallow
            .message
            .contains("complete introducing commit and parent provenance"),
        "{shallow:?}"
    );
}

#[trace("FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_owner_cut_serializes_native_approval_and_retirement() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let approval_request = fixture.approval_request();
    let accepted = recover_approval_comparison(&fixture, &approval_request);
    let governing =
        json!({"repository":fixture.candidate,"specification":fixture.revision.specification});
    assert_eq!(
        fixture
            .call("design_approval.current", &governing)
            .unwrap()
            .payload["governing"]["phase"],
        "Approved"
    );
    verify_retirement(&fixture, &governing);
    let replayed = fixture.moved("design_approval.submit", &approval_request, "M02-T12");
    assert_eq!(accepted["decision"], replayed["decision"]);
    assert_eq!(replayed["published_events"], 0);
}

fn recover_approval_comparison(fixture: &Fixture, approval_request: &Value) -> Value {
    let mut approval = fixture.mixed_approval_cut();
    let proof = serde_json::to_value(&approval).unwrap();
    let Some(owner::Qualification::Required { latest_indexes, .. }) = &mut approval.qualification
    else {
        panic!("expected required qualification");
    };
    let selected = std::mem::replace(
        &mut latest_indexes[0].latest,
        coordinate("run", QUOIN, "superseded"),
    );
    fixture.owners.current.borrow_mut().approval = Some(approval);
    fixture.owners.serialized.set(false);
    let pending = fixture
        .call("design_approval.submit", approval_request)
        .unwrap();
    assert_eq!(pending.payload["rejection"]["status"], "unknown");
    fixture.owners.serialized.set(true);
    let stale = fixture
        .call("design_approval.submit", approval_request)
        .unwrap();
    assert_eq!(stale.payload["rejection"]["status"], "unknown");
    let mut cut = fixture.owners.current.borrow_mut();
    let Some(owner::Qualification::Required { latest_indexes, .. }) =
        &mut cut.approval.as_mut().unwrap().qualification
    else {
        panic!("expected required qualification");
    };
    latest_indexes[0].latest = selected;
    let acceptance = cut.review.as_mut().unwrap().acceptance.take();
    drop(cut);
    let unaccepted = fixture
        .call("design_approval.submit", approval_request)
        .unwrap();
    assert_eq!(unaccepted.payload["rejection"]["status"], "unknown");
    fixture
        .owners
        .current
        .borrow_mut()
        .review
        .as_mut()
        .unwrap()
        .acceptance = acceptance;

    let mut rotated = fixture.authorities.clone();
    rotated["grants"][3]["revoked"] = json!(true);
    fixture
        .owners
        .rotation
        .replace(Some((fixture.enrollment.clone(), rotated)));
    let rotation = fixture
        .call("design_approval.submit", approval_request)
        .unwrap_err();
    assert!(format!("{rotation:?}").contains("enrollment changed during"));
    write_trusted(
        &fixture.enrollment,
        canonical_json(&fixture.authorities).unwrap(),
    );
    let accepted = fixture.moved("design_approval.submit", approval_request, "M02-T12");
    assert_eq!(
        accepted["decision"]["emitted_events"][0]["event"]["payload"]["acceptance_evidence"],
        json!([{"id":"first"},{"id":"duplicate"},{"id":"duplicate"},{"id":"last"}])
    );
    let stored = fixture
        .call(
            "design_approval.receipt",
            &accepted_locator(fixture, &accepted),
        )
        .unwrap();
    assert_eq!(stored.payload["decision"]["owner_proof"]["approval"], proof);
    accepted
}

fn accepted_locator(fixture: &Fixture, accepted: &Value) -> Value {
    json!({"repository":fixture.candidate,"subject":fixture.revision,"original":accepted["original"]})
}

#[trace("FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_applicable_original_v2_adverse_needs_no_second_owner_list() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let mut cut = fixture.mixed_approval_cut();
    let original = cut.evidence[1].original.clone();
    cut.evidence[1].result = owner::EvidenceResult::OriginalV2Adverse;
    cut.evidence[1].scope.cut = "irrelevant".into();
    cut.qualification = None;
    let mut owner = fixture.owners.current.borrow_mut();
    owner.approval = Some(cut);
    owner.review = None;
    drop(owner);
    let signed = fixture.approval_request();
    let pending = fixture.call("design_approval.submit", &signed).unwrap();
    assert_eq!(pending.payload["rejection"]["status"], "unknown");
    let mut owner = fixture.owners.current.borrow_mut();
    let cut = owner.approval.as_mut().unwrap();
    cut.evidence[1].scope = cut.scope.clone();
    drop(owner);
    let refused = fixture.moved("design_approval.submit", &signed, "M02-T13");
    assert_eq!(
        refused["decision"]["owner_proof"]["approval"]["evidence"][1]["original"],
        json!(original)
    );
    assert_eq!(refused["decision"]["emitted_events"], json!([]));
}

fn verify_retirement(fixture: &Fixture, governing: &Value) {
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
    for (output, case) in outputs[1..].iter().zip(["case-one", "case-two"]) {
        let event = &output["event"];
        assert_eq!(event["event_id"]["issuer"], QUOIN);
        assert_eq!(
            event["payload"]["case"],
            json!(reference("case", BOARD, case))
        );
        assert_eq!(
            event["payload"]["case_revision"],
            json!(coordinate("case", BOARD, case))
        );
        assert_eq!(event["case_revision"], event["payload"]["case_revision"]);
        assert_eq!(
            event["payload"]["governing_plan_revision"],
            json!(coordinate("plan", BOARD, "plan-before-retirement"))
        );
    }
    assert!(
        fixture
            .call("design_approval.current", governing)
            .unwrap()
            .payload["governing"]
            .is_null()
    );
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
    managed["session_generation"] = Value::Null;
    managed["correlation_id"] = json!("design-gate");
    managed["event_id"] = json!(identity(QUOIN));
    assert_eq!(
        fixture
            .call("design_approval.submit", &fixture.append(&managed, 2))
            .unwrap_err()
            .context["source"],
        "M02-workflow-launch"
    );
    let withdrawal = fixture.envelope("E331", "owner", "owner", Some(&declaration),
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

#[trace("FR-311-AC-1", "FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_preposting_supersession_preserves_the_settled_withdrawal_winner() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let submission = fixture.submit_design(&declaration);
    let mut withdrawal = fixture.envelope("E331", "owner", "owner", None,
        json!({"occurred_at":DATE,"revision":fixture.revision,"reason":{"code":"cancelled","detail":"review scope withdrawn"}}));
    assert!(
        fixture
            .call("design_approval.submit", &fixture.append(&withdrawal, 3))
            .is_err()
    );
    withdrawal["causation_event_id"] = json!(identity(QUOIN));
    assert!(
        fixture
            .call("design_approval.submit", &fixture.append(&withdrawal, 3))
            .is_err()
    );
    withdrawal["causation_event_id"] = json!(submission);
    let original: EventId = serde_json::from_value(withdrawal["event_id"].clone()).unwrap();
    let signed = fixture.append(&withdrawal, 3);
    let admitted = fixture.call("design_approval.submit", &signed).unwrap();
    assert_eq!(admitted.payload["rejection"]["status"], "unknown");
    let source = fixture.receipt(&original);
    let winner = identity(QUOIN);
    let frozen_scope = coordinate("index", QUOIN, "frozen-M70-duties");
    let proof = owner::WithdrawalReadback {
        original: original.clone(),
        revision: fixture.revision.clone(),
        source_digest: source["provenance"]["digest"].as_str().unwrap().into(),
        review: owner::ReviewClosure::Superseded(Box::new(owner::ReviewSupersession {
            admission: coordinate("admission", BOARD, "admitted-before-E191"),
            submission: identity(QUOIN),
            recorded: None,
            original: identity(BOARD),
            provider: reference("receipt", BOARD, "original-E196"),
        })),
        lookup: owner::WithdrawalLookup::Settled {
            scope: Box::new(fixture.approval_cut().scope.with_agreement(
                owner::WithdrawalAgreement::Agreed {
                    record: fixture.approval_cut().scope.agreement,
                    original: identity(QUOIN),
                },
            )),
            first_candidate: winner.clone(),
            source_to_winner: Box::new(owner::WithdrawalWinnerBinding {
                source: original.clone(),
                winner: winner.clone(),
                proof: reference("receipt", QUOIN, "E331-observed-after-frozen-winner"),
            }),
            owner_proofs: vec![reference("receipt", QUOIN, "frozen-duty-discharged")],
            settlement: Box::new(owner::WithdrawalSettlement {
                winner: identity(QUOIN),
                frozen_scope: frozen_scope.clone(),
                receipt: reference("receipt", QUOIN, "final-settlement"),
            }),
            frozen_scope,
        },
    };
    fixture.owners.serialized.set(true);
    fixture.owners.current.borrow_mut().withdrawal = Some(proof);
    let mismatched = fixture
        .call("design_approval.reconcile", &fixture.request(&original, 3))
        .unwrap();
    assert_eq!(mismatched.payload["rejection"]["status"], "unknown");
    let mut cut = fixture.owners.current.borrow_mut();
    let proof = cut.withdrawal.as_mut().unwrap();
    let owner::ReviewClosure::Superseded(closure) = &mut proof.review else {
        panic!("missing original E196")
    };
    closure.submission = submission;
    drop(cut);
    let mismatched = fixture
        .call("design_approval.reconcile", &fixture.request(&original, 3))
        .unwrap();
    assert_eq!(mismatched.payload["rejection"]["status"], "unknown");
    let mut cut = fixture.owners.current.borrow_mut();
    let proof = cut.withdrawal.as_mut().unwrap();
    let owner::WithdrawalLookup::Settled { settlement, .. } = &mut proof.lookup else {
        panic!("missing original settlement")
    };
    settlement.winner = winner.clone();
    let exact = serde_json::to_value(proof).unwrap();
    drop(cut);
    let committed = fixture.moved(
        "design_approval.reconcile",
        &fixture.request(&original, 3),
        "M02-T15d",
    );
    assert_ne!(winner, original);
    assert_eq!(committed["decision"]["owner_proof"], exact);
    let retained = fixture.receipt(&original);
    assert_eq!(retained["decision"]["owner_proof"], exact);
}

#[trace("FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_board_intake_requires_exact_owner_members_and_replays_during_outage() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    let submission = fixture.submit_design(&declaration);
    let original = fixture.prepare_review(&submission);
    fixture
        .owners
        .current
        .borrow_mut()
        .review
        .as_mut()
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .methods = vec![object(&json!({"id":"another-method"}))];
    let locator = fixture.request(&original, 3);
    let mismatched = fixture.call("design_approval.apply", &locator).unwrap();
    assert_eq!(mismatched.payload["rejection"]["status"], "unknown");
    fixture
        .owners
        .current
        .borrow_mut()
        .review
        .as_mut()
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .methods = vec![object(&json!({"id":"base"}))];
    let receipt = fixture.moved("design_approval.apply", &locator, "M02-T08");
    fixture.owners.original.take();
    for operation in ["design_approval.apply", "design_approval.reconcile"] {
        let replay = fixture.moved(operation, &locator, "M02-T08");
        assert_eq!(replay["decision"], receipt["decision"]);
        assert_eq!(replay["published_events"], 0);
    }
}

#[trace("FR-311-AC-3", "FR-311-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_resubmission_reopens_partial_handoffs_with_revised_current_keys() {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let (requested, template, findings) = open_findings(&fixture);
    let correction = fixture.envelope(
        "E016",
        "designer",
        "designer",
        Some(&requested),
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":[],"contracts":[]}),
    );
    let resubmission: EventId = serde_json::from_value(correction["event_id"].clone()).unwrap();
    let signed = fixture.append(&correction, 5);
    let proposal =
        |finding: &owner::Finding, head: &str, revision: &str| owner::VerificationProposal {
            requested: requested.clone(),
            resubmission: resubmission.clone(),
            finding: finding.id.clone(),
            proposal: coordinate("proposal", BOARD, revision),
            original: identity(BOARD),
            applicable_head: head.repeat(40),
        };
    let old = proposal(&findings[0], "a", "obsolete-first-proposal");
    let stale = answer(&old);
    fixture.owners.current.borrow_mut().proposals = vec![old];
    let partial = fixture.call("design_approval.submit", &signed).unwrap();
    assert!(partial.payload["missing_source"].is_string());
    let first = fixture.receipt(&resubmission)["handoffs"][0].clone();
    fixture.owners.current.borrow_mut().proposals = vec![
        proposal(&findings[0], "b", "revised-first-proposal"),
        proposal(&findings[1], "b", "second-proposal"),
    ];
    let exact = fixture
        .call(
            "design_approval.reconcile",
            &fixture.request(&resubmission, 5),
        )
        .unwrap();
    assert!(exact.payload["missing_source"].is_null());
    let recorded = fixture.receipt(&resubmission)["handoffs"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[0], first);
    fixture
        .call(
            "design_approval.reconcile",
            &fixture.request(&resubmission, 5),
        )
        .unwrap();
    assert_eq!(fixture.receipt(&resubmission)["handoffs"], json!(recorded));

    let mut cut = fixture.owners.current.borrow_mut();
    let current = answer(&cut.proposals[0]);
    let second = answer(&cut.proposals[1]);
    let verification = second.verification.clone();
    let proof = finding_event(
        template,
        "E194",
        &verification,
        &second.proposal_original,
        &findings[1],
        json!({
            "correction_head":{"commit":second.applicable_head},"targeted_tests":[{"id":"original-targeted-test"}]
        }),
    );
    let findings = cut.findings.as_mut().unwrap();
    findings.resubmission = Some(resubmission);
    findings.answers = vec![stale, second];
    drop(cut);
    fixture.owners.original.replace(Some(proof));
    let locator = fixture.request(&verification, 5);
    let rejected = fixture.call("design_approval.apply", &locator).unwrap();
    assert_eq!(rejected.payload["rejection"]["status"], "unknown");
    fixture
        .owners
        .current
        .borrow_mut()
        .findings
        .as_mut()
        .unwrap()
        .answers[0] = current;
    fixture.moved("design_approval.reconcile", &locator, "M02-T11");
}

fn open_findings(fixture: &Fixture) -> (EventId, Value, Vec<owner::Finding>) {
    let review = fixture.owners.original.borrow().clone().unwrap();
    let finding_cause = identity(BOARD);
    let findings = ["first-finding", "second-finding"]
        .into_iter()
        .map(|id| {
            let id = reference("finding", BOARD, id);
            owner::Finding {
                record: object(&json!({"id":id,"detail":"test original required change"})),
                id,
            }
        })
        .collect::<Vec<_>>();
    let openings = [identity(BOARD), identity(BOARD)];
    let mut cut = fixture.owners.current.borrow_mut();
    let acceptance = cut.review.as_mut().unwrap().acceptance.as_mut().unwrap();
    acceptance.accepted = false;
    cut.findings.as_mut().unwrap().blocking = openings
        .iter()
        .zip(&findings)
        .map(|(id, finding)| owner::OpenFinding {
            original: id.clone(),
            cause: finding_cause.clone(),
            finding: finding.clone(),
        })
        .collect();
    drop(cut);
    let first = finding_event(
        review.clone(),
        "E192",
        &openings[0],
        &finding_cause,
        &findings[0],
        json!({
            "review":review["payload"]["review"],"evidence":[{"id":"original-review-evidence"}],"severity":{"id":"blocking"}
        }),
    );
    fixture.owners.original.replace(Some(first));
    let locator = fixture.request(&openings[0], 4);
    let rejected = fixture.call("design_approval.apply", &locator).unwrap();
    assert!(rejected.payload["decision"].is_null());
    fixture
        .owners
        .current
        .borrow_mut()
        .review
        .as_mut()
        .unwrap()
        .acceptance
        .as_mut()
        .unwrap()
        .accepted = true;
    let receipt = fixture.moved("design_approval.apply", &locator, "M02-T10");
    let event = receipt["decision"]["emitted_events"][0]["event"]["event_id"].clone();
    (serde_json::from_value(event).unwrap(), review, findings)
}

fn finding_event(
    mut template: Value,
    kind: &str,
    event: &EventId,
    cause: &EventId,
    finding: &owner::Finding,
    extra: Value,
) -> Value {
    template["event_kind"] = json!(kind);
    template["producer_identity"] = json!(principal(if kind == "E194" {
        "code-lead"
    } else {
        "reviewer"
    }));
    template["event_id"] = json!(event);
    template["causation_event_id"] = json!(cause);
    template["subject_kind"] = json!("finding");
    template["subject_id"] = json!(finding.id);
    template["subject_revision"] = json!({"id":finding.id,"revision":"current-finding"});
    template["model_revision"]["subject"]["issued_id"] = json!("M46");
    let Value::Object(mut body) = extra else {
        panic!("expected the original finding body")
    };
    body.insert("occurred_at".into(), json!(DATE));
    body.insert("finding".into(), json!(finding.record));
    template["payload"] = json!(body);
    template
}

fn answer(proposal: &owner::VerificationProposal) -> owner::FindingAnswer {
    owner::FindingAnswer {
        finding: proposal.finding.clone(),
        proposal: proposal.proposal.clone(),
        proposal_original: proposal.original.clone(),
        applicable_head: proposal.applicable_head.clone(),
        verification: identity(BOARD),
        disposition: identity(BOARD),
        answered: true,
    }
}

#[trace("FR-311-AC-3", "FR-311-AC-5")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m02_real_quire_coverage_requires_machine_and_contract_links() {
    let mut fixture = Fixture::new();
    let document = PathBuf::from(fixture.authorities["document_repository"].as_str().unwrap());
    let module = PathBuf::from(fixture.authorities["modules"][0]["root"].as_str().unwrap());
    let manifest = FIXTURE_MANIFEST.replace("traceability:", r"  - name: state_machine
    defaults: {id_pattern: 'M-{next:03d}'}
  - name: boundary_contract
    defaults: {id_pattern: 'BC-{next:03d}'}
edge_types:
  governs_design: {description: 'Machine design coverage', category: traceability}
  binds_boundary: {description: 'Contract design coverage', category: traceability}
traceability:
  required_relations:
    - {name: machine-coverage, from: FR, edges: [governs_design], to: [state_machine], direction: outgoing, check: missing-machine}
    - {name: contract-coverage, from: FR, edges: [binds_boundary], to: [boundary_contract], direction: outgoing, check: missing-contract}
  design_relations: [machine-coverage, contract-coverage]");
    write_trusted(&module.join("manifest.yaml"), &manifest);
    fixture.authorities["modules"][0]["digest"] =
        json!(enrollment::module_digest(&module, fixture.uid).unwrap());
    fs::write(
        document.join("spec/M-001.md"),
        "---\nid: M-001\ntype: state_machine\ntitle: Fixture machine\n---\n# Fixture machine\n",
    )
    .unwrap();
    fs::write(document.join("spec/BC-001.md"), "---\nid: BC-001\ntype: boundary_contract\ntitle: Fixture contract\n---\n# Fixture contract\n").unwrap();
    let requirement_path = "spec/FR-001-example.md";
    let requirement = FIXTURE_REQUIREMENT.replacen("\n---\n", "\nrelationships:\n  - {type: governs_design, target: M-001}\n  - {type: binds_boundary, target: BC-001}\n---\n", 1);
    fs::write(document.join(requirement_path), requirement).unwrap();
    git(&document, &["add", "."]);
    git(
        &document,
        &["commit", "-qm", "pin linked machine and boundary contract"],
    );
    fixture.new_revision("S1-design");
    let contract = SpecRef {
        repository: fixture.revision.specification.repository.clone(),
        specification_id: "BC-001".into(),
    };
    let enrolled = &mut fixture.authorities["revisions"][1];
    enrolled["governing_machines"] = json!([{"id":"M-001","path":"spec/M-001.md","relation":"machine-coverage","related_from":requirement_path}]);
    enrolled["boundary_contracts"] = json!([{"subject":contract,"path":"spec/BC-001.md","relation":"contract-coverage","related_from":requirement_path}]);
    write_trusted(
        &fixture.enrollment,
        canonical_json(&fixture.authorities).unwrap(),
    );
    let declaration = fixture.specify();
    let mut submission = fixture.envelope("E016", "designer", "designer", Some(&declaration),
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":["M-001"],"contracts":[]}));
    let incomplete = fixture
        .call("design_approval.submit", &fixture.append(&submission, 2))
        .unwrap();
    assert_eq!(
        incomplete.payload["rejection"]["status"], "blocked",
        "{}",
        incomplete.payload
    );
    submission["event_id"] = json!(identity(QUOIN));
    submission["payload"]["contracts"] = json!([contract]);
    fixture.moved(
        "design_approval.submit",
        &fixture.append(&submission, 2),
        "M02-T05",
    );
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

#[path = "tests/assessment.rs"]
mod assessment;
