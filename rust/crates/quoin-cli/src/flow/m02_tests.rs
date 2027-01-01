// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "failed fixtures report the exact managed-workflow step"
)]

use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quoin_core::error::CoreError;
use quoin_core::protocol::{Response, canonical_json};
use quoin_core::runtime::RuntimeSettings;
use quoin_core::runtime::design_approval::{
    WorkflowHost, WorkflowRoots, dispatch_embedded,
    owners::{OwnerCut, OwnerQuery, OwnerSource, PeerEvent},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{
    ProcessCommand, command, execute, host_entrypoint, launch_in, launch_locator, provider,
    record_context, run_result, runner,
};

const QUOIN: &str = "ix://agent-ix/quoin";
const MODEL: &str = "faf0023b37873efcadceea966a929a14c99ae77c";
const DATE: &str = "2026-12-31T20:00:00Z";
const MANIFEST: &str = include_str!("../../../quoin-quire/tests/fixtures/repo/manifest.yaml");
const REQUIREMENT: &str =
    include_str!("../../../quoin-quire/tests/fixtures/repo/spec/FR-001-example.md");
const MATRIX: &str = include_str!("../../../quoin-quire/tests/fixtures/repo/spec/TM-001-matrix.md");

struct LocalOwner;
impl OwnerSource for LocalOwner {
    fn event(&self, _: &OwnerQuery) -> Result<Option<PeerEvent>, CoreError> {
        Ok(None)
    }

    fn compare(
        &self,
        _: &OwnerQuery,
        _: &mut dyn FnMut(&OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        Ok(())
    }
}

struct Managed {
    root: tempfile::TempDir,
    candidate: PathBuf,
    home: PathBuf,
    target: PathBuf,
    commands: PathBuf,
    enrollment: PathBuf,
    uid: u32,
    revision: Value,
}

impl Managed {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(Path::new("/tmp").canonicalize().unwrap())
            .unwrap();
        let uid = fs::metadata(root.path()).unwrap().uid();
        let candidate = root.path().join("candidate");
        let home = root.path().join("config");
        let commands = root.path().join("commands");
        let documents = root.path().join("documents");
        let modules = root.path().join("modules");
        let store = root.path().join("state");
        for dir in [&candidate, &home, &modules, &store] {
            fs::create_dir(dir).unwrap();
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        init_repo(&commands);
        init_repo(&documents);
        git(&commands, &["config", "gpg.format", "ssh"]);
        fs::create_dir(commands.join("events")).unwrap();
        fs::create_dir(documents.join("spec")).unwrap();
        fs::create_dir(candidate.join("spec")).unwrap();
        let target = candidate.join("spec/FR-001-example.md");
        fs::write(&target, REQUIREMENT).unwrap();
        fs::write(documents.join("spec/FR-001-example.md"), REQUIREMENT).unwrap();
        fs::write(documents.join("spec/TM-001-matrix.md"), MATRIX).unwrap();
        git(&documents, &["add", "."]);
        git(&documents, &["commit", "-qm", "pin fixture documents"]);
        let revision = json!({
            "specification":{"repository":"agent-ix/managed-m02-fixture","specification_id":"S1"},
            "revision":git(&documents, &["rev-parse","HEAD"])
        });
        let signer_file = root.path().join("allowed-signers");
        let grants = fixture_grants(root.path(), &signer_file, &revision);
        let enrollment = root.path().join("enrollment.json");
        let verifier = root.path().join("engineering-assurance");
        fs::copy(
            std::env::var_os("QUOIN_TEST_ENGINEERING_ASSURANCE")
                .expect("set a compatible verifier path"),
            &verifier,
        )
        .unwrap();
        fs::set_permissions(&verifier, fs::Permissions::from_mode(0o755)).unwrap();
        write_trusted(&modules.join("manifest.yaml"), MANIFEST.as_bytes());
        let document_inventory =
            json!({"manifest.yaml": format!("{:x}", Sha256::digest(MANIFEST))});
        let module_digest = format!(
            "{:x}",
            Sha256::digest(canonical_json(&document_inventory).unwrap())
        );
        write_trusted(&enrollment, canonical_json(&json!({
            "schema":"quoin.m02-enrollment/v1","repository_root":candidate,
            "repository_id":revision["specification"]["repository"],"program_revision":coordinate("program","managed-fixture"),
            "command_repository":commands,"command_prefix":"events","command_head_ref":"refs/heads/m02",
            "document_repository":documents,"verifier":verifier,"allowed_signers":signer_file,"store":store,
            "modules":[{"root":modules,"digest":module_digest}],"approved_model":MODEL,
            "approved_model_sha256":"ab13efe2e388de630aebcbad19a235f648e9ed20a6fc9a53f986f5c2505f7c43",
            "approved_common_contract":"ix://agent-ix/dev-team/FR-020",
            "approved_common_revision":"aba3ce767b18eb268c1bbbb18876d9297d0da7a9",
            "clock":reference("clock","managed-fixture"),
            "grants":grants,"revisions":[{
                "subject":revision,"authors":[principal("spec_steward"),principal("designer")],
                "authorship":reference("authorship","fixture-roster"),
                "scope":{"paths":["spec"],"exclusions":[]},"documents":["spec/FR-001-example.md","spec/TM-001-matrix.md"],
                "governing_machines":[],"boundary_contracts":[],"design_assessment":{
                    "subject":revision,"decided_by":principal("independent_assessor"),"no_further_design":true,
                    "original":reference("design-assessment","fixture-assessment")
                }
            }]
        })).unwrap().as_bytes());
        Self {
            root,
            candidate,
            home,
            target,
            commands,
            enrollment,
            uid,
            revision,
        }
    }

    fn event(&self, kind: &str, role: &str, id: &Value, cause: &Value, body: Value) -> Value {
        let mut model = coordinate("model_revision", "M02");
        model["revision"] = json!(MODEL);
        let mut original = json!({
            "event_id":id,"event_kind":kind,"schema_version":"1","producer":role,"producer_identity":principal(role),
            "subject_kind":"specification","subject_id":self.revision["specification"],"subject_revision":self.revision,
            "occurred_at":{"clock":reference("clock","managed-fixture"),"timestamp":DATE},"observed_at":DATE,
            "authority_reference":coordinate("grant",role),"model_revision":model,"correlation_id":"standalone",
            "causation_event_id":cause,"evidence_references":[],
            "program_revision":coordinate("program","managed-fixture")
        });
        original["payload"] = body;
        original
    }

    fn append(&self, input: &Value, version: u64) -> Value {
        let role = input["producer"].as_str().unwrap();
        let key = self.root.path().join(role);
        git(
            &self.commands,
            &["config", "user.signingkey", key.to_str().unwrap()],
        );
        let path = format!("events/{version}.json");
        fs::write(self.commands.join(&path), canonical_json(input).unwrap()).unwrap();
        git(&self.commands, &["add", &path]);
        git(
            &self.commands,
            &["commit", "-q", "-S", "-m", "introduce signed occurrence"],
        );
        json!({"repository":self.candidate,"subject":self.revision,"commit":git(&self.commands,&["rev-parse","HEAD"]),
            "path":path,"expected_version":version})
    }

    fn dispatch(&self, operation: &str, request: &Value) -> Result<Response, CoreError> {
        dispatch_embedded(
            operation,
            request,
            &RuntimeSettings::default(),
            &self.enrollment,
            self.uid,
            &LocalOwner,
        )
    }

    fn specify(&self) -> Value {
        let body = json!({"occurred_at":DATE,"specification":self.revision["specification"],"revision":self.revision,
            "requirements":[{"specification":self.revision["specification"],"id":"FR-001"}]});
        let declaration = event_id("aae6a513-08ec-4d3a-b49d-2abebf571001");
        let planner = event_id("aae6a513-08ec-4d3a-b49d-2abebf571002");
        for (role, id, cause, version, row) in [
            ("spec_steward", &declaration, &Value::Null, 0, "M02-T01"),
            ("planner", &planner, &declaration, 1, "M02-T02"),
        ] {
            let event = self.event("E015", role, id, cause, body.clone());
            let result = self
                .dispatch("design_approval.submit", &self.append(&event, version))
                .unwrap();
            assert_eq!(result.payload["decision"]["row"], row, "{}", result.payload);
        }
        declaration
    }
}

fn reference(kind: &str, id: &str) -> Value {
    json!({"kind":kind,"issuer":QUOIN,"issued_id":id})
}

fn event_id(id: &str) -> Value {
    json!({"issuer":QUOIN,"event_id":id})
}

fn coordinate(kind: &str, id: &str) -> Value {
    json!({"subject":reference(kind,id),"revision":"fixture-v1"})
}

fn principal(role: &str) -> Value {
    json!({"issuer":"ix://test/managed-workflow","id":role})
}

fn fixture_grants(root: &Path, signer_file: &Path, revision: &Value) -> Vec<Value> {
    let mut signers = String::new();
    let grants = ["spec_steward","planner","designer"].into_iter().map(|role| {
        let key = root.join(role);
        checked(ProcessCommand::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(&key));
        let public = checked(ProcessCommand::new("ssh-keygen").args(["-y", "-f"]).arg(&key));
        let signer = format!("{role}@example.invalid");
        writeln!(&mut signers, "{signer} namespaces=\"git\" {public}").unwrap();
        json!({"signer":signer,"principal":principal(role),"role":role,"authority":coordinate("grant",role),
            "subject":revision,"revoked":false})
    }).collect();
    write_trusted(signer_file, signers.as_bytes());
    grants
}

fn init_repo(root: &Path) {
    fs::create_dir(root).unwrap();
    fs::set_permissions(root, fs::Permissions::from_mode(0o700)).unwrap();
    git(root, &["init", "-q", "-b", "m02"]);
    fs::set_permissions(root.join(".git"), fs::Permissions::from_mode(0o700)).unwrap();
    git(root, &["config", "user.name", "M02 managed test fixture"]);
    git(
        root,
        &["config", "user.email", "m02-fixture@example.invalid"],
    );
}

fn git(root: &Path, args: &[&str]) -> String {
    checked(
        ProcessCommand::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1"),
    )
}

fn checked(command: &mut ProcessCommand) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write_trusted(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn launched(result: Result<String, super::LaunchFailure>) -> String {
    result.unwrap_or_else(|error| match error {
        super::LaunchFailure::Local(message) | super::LaunchFailure::Child(_, message) => {
            panic!("{message}")
        }
    })
}

fn run_data(home: &Path, run_id: &str) -> Value {
    let status = launched(execute(runner(home, "status").arg(run_id)));
    run_result(&status).unwrap_or_else(|_| panic!("invalid runner status: {status}"))["data"]
        .clone()
}

fn evaluate_provider(deployment: &WorkflowHost<'_>, data: &Value, run_id: &str) -> Value {
    let request = json!({
        "protocol":"quoin.workflow-invariants/v1","invariants":["human_acceptance_required"],
        "run":{"instance_id":run_id,"state_version":data["stateVersion"].as_u64().unwrap_or(1),"state":"intake","transition_key":"intake->next"},
        "instance":{"defName":data["defName"],"items":data["items"],"gateConfig":data["gateConfig"]},
        "evaluated_at":DATE
    });
    let mut output = Vec::new();
    let mut errors = Vec::new();
    assert_eq!(
        provider::serve_with(
            canonical_json(&request).unwrap().as_bytes(),
            &mut output,
            &mut errors,
            deployment
        ),
        0,
        "{}",
        String::from_utf8_lossy(&errors)
    );
    serde_json::from_slice::<Value>(&output).unwrap()["outcomes"][0].clone()
}

#[trace("FR-311-AC-2", "FR-311-AC-4")]
#[test]
#[ignore = "requires a compatible signature verifier, ix-flow and its Node host API"]
fn tc_m02_real_review_and_design_gate_recover_managed_launch() {
    for (workflow, skill_name) in [("review", "spec-review"), ("design-gate", "design-gate")] {
        exercise_managed_run(workflow, skill_name);
    }
}

fn exercise_managed_run(workflow: &'static str, skill_name: &str) {
    let fixture = Managed::new();
    let declaration = fixture.specify();
    let skill = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../skills")
        .join(skill_name)
        .canonicalize()
        .unwrap();
    let run_id = "aae6a513-08ec-4d3a-b49d-2abebf571003";
    let source = event_id("aae6a513-08ec-4d3a-b49d-2abebf571004");
    let mut submission = fixture.event(
        "E016",
        "designer",
        &source,
        &declaration,
        json!({"occurred_at":DATE,"design_revision":fixture.revision,"machines":[],"contracts":[]}),
    );
    submission["session_generation"] = coordinate("native_session", run_id);
    submission["correlation_id"] = json!(workflow);
    let signed = fixture.append(&submission, 2);
    let deployment = WorkflowHost::embedded(&fixture.enrollment, fixture.uid);
    let targets = [fixture.target.clone()];
    let arguments = command(workflow)
        .try_get_matches_from([
            workflow,
            "--path",
            skill.to_str().unwrap(),
            "--id",
            run_id,
            "--m02-launch-commit",
            signed["commit"].as_str().unwrap(),
            "--m02-launch-path",
            "events/2.json",
            "--json",
        ])
        .unwrap();
    let locator =
        launch_locator(&arguments).unwrap_or_else(|_| panic!("missing original launch locator"));
    assert!(
        deployment
            .reserve_workflow(
                &fixture.candidate,
                &targets,
                workflow,
                &WorkflowRoots {
                    config: &fixture.home,
                    skill: &skill
                },
                locator
            )
            .unwrap()
    );
    seed_unattached_run(&fixture, workflow, &skill, run_id, &targets);
    let result = evaluate_provider(&deployment, &run_data(&fixture.home, run_id), run_id);
    assert_missing_attachment(&result);
    assert_eq!(
        fixture
            .dispatch("design_approval.submit", &signed)
            .unwrap_err()
            .context["source"],
        "M02-workflow-launch"
    );

    launch_in(
        workflow,
        &arguments,
        &deployment,
        &fixture.candidate,
        &fixture.home,
        &targets,
    )
    .unwrap_or_else(|error| match error {
        super::LaunchFailure::Local(message) | super::LaunchFailure::Child(_, message) => {
            panic!("{message}")
        }
    });
    assert_managed_provider(&fixture, &deployment, run_id);
    let sent = fixture.dispatch("design_approval.submit", &signed).unwrap();
    assert_eq!(sent.payload["decision"]["row"], "M02-T05");
    let receipt = fixture
        .dispatch(
            "design_approval.receipt",
            &json!({"repository":fixture.candidate,
        "subject":fixture.revision,"original":source}),
        )
        .unwrap();
    assert_eq!(receipt.payload["decision"], sent.payload["decision"]);
}

fn seed_unattached_run(
    fixture: &Managed,
    workflow: &str,
    skill: &Path,
    run_id: &str,
    targets: &[PathBuf],
) {
    // The real runner publishes, and this test discards the launch response before attachment.
    drop(launched(execute(
        runner(&fixture.home, "run")
            .arg(workflow)
            .arg("--path")
            .arg(skill)
            .arg("--id")
            .arg(run_id)
            .arg("--target")
            .arg(&fixture.target),
    )));
    let host_entry = (workflow == "design-gate")
        .then(|| host_entrypoint().unwrap_or_else(|_| panic!("missing ix-flow host entrypoint")));
    let context = json!({"id":if workflow == "design-gate" {run_id} else {"quoin-launch-context"},
        "repo_root":fixture.candidate,"config_root":fixture.home,"targets":targets});
    launched(record_context(
        workflow,
        &fixture.home,
        &fixture.candidate,
        run_id,
        &context,
        host_entry.as_deref(),
    ));
}

fn assert_missing_attachment(result: &Value) {
    assert_eq!(result["code"], "WORKFLOW_CONTEXT_INVALID", "{result}");
    assert!(
        result["details"]["message"]
            .as_str()
            .unwrap()
            .contains("exact attached managed workflow binding"),
        "{result}"
    );
}

fn assert_managed_provider(fixture: &Managed, deployment: &WorkflowHost<'_>, run_id: &str) {
    let result = evaluate_provider(deployment, &run_data(&fixture.home, run_id), run_id);
    assert_eq!(
        result,
        json!({"invariant":"human_acceptance_required","status":"passed"})
    );
    let mut outside = run_data(&fixture.home, run_id);
    let context = &mut outside["items"]["quoin_context"][0];
    context["repo_root"] = json!(fixture.commands);
    context["targets"] = json!([fixture.commands.join("events/2.json")]);
    assert_missing_attachment(&evaluate_provider(deployment, &outside, run_id));
}
