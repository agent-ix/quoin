// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retain and verify the evidence for an external configuration change.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "each failed fixture operation needs to identify the missing premise"
)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::trace;
use quoin_core::ops::change_assurance::MAX_EXTERNAL_BASELINE_BYTES;
use quoin_store::attachment::sha256_hex;
use quoin_store::{canonical_bytes, parse_strict_json};
use serde_json::{Value, json};

const ITEM: &str = "owner:device";
const SCOPE: &str = "owner:site";
const BASELINE: &str = "owner:inventory";
const TAG: &str = "external-config-approval";
const PRINCIPAL: &str = "reviewer@example.invalid";

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

fn read_fixture(name: &str) -> Value {
    let directory =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/change-assurance-cli");
    serde_json::from_slice(&fs::read(directory.join(name)).expect("fixture is readable"))
        .expect("fixture is JSON")
}

fn assert_exit(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn json_output(output: &Output, code: i32) -> Value {
    assert_exit(output, code);
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

struct Fixture {
    directory: tempfile::TempDir,
    record_digest: String,
}

impl Fixture {
    fn create() -> Self {
        let directory = tempfile::tempdir().expect("fixture directory");
        let mut fixture = Self {
            directory,
            record_digest: String::new(),
        };
        fs::create_dir(fixture.path("repo")).expect("repository directory");
        fs::write(fixture.path("before-export"), b"rate = 10").expect("outside export");
        fs::write(fixture.path("after-export"), b"rate = 20").expect("outside export");
        let before = digest(&fs::read(fixture.path("before-export")).expect("outside export"));
        let after = digest(&fs::read(fixture.path("after-export")).expect("outside export"));
        let prior = fixture.baseline("prior.json", 1, &before);
        let candidate = fixture.baseline("candidate.json", 2, &after);
        let mut record = read_fixture("record-body.json");
        record["review_workflow"]["signed_approval"] = json!({
            "required": true, "signature_kinds": ["ssh"], "approvers": [PRINCIPAL],
        });
        record["external_configuration"] = json!({
            "prior": prior,
            "candidate": candidate,
            "changes": [{
                "item_id": ITEM, "kind": "device_configuration",
                "before_digest": before, "after_digest": after, "proof_id": "proof-1",
            }],
        });
        fixture.write("record.json", &record);
        let result = json_output(
            &fixture.quoin(&[
                "write-record",
                "--input",
                fixture.path_text("record.json").as_str(),
                "--json",
            ]),
            0,
        );
        fixture.record_digest = result["record_digest"]
            .as_str()
            .expect("stored record digest")
            .to_owned();

        fixture.write("observation.json", &json!({
            "schema_version": 1, "candidate": candidate, "record_digest": fixture.record_digest,
            "coverage_scope_id": SCOPE, "item_id": ITEM, "presence": "present", "observed_digest": after,
        }));
        fixture.write(
            "attestation-body.json",
            &read_fixture("attestation-body.json"),
        );
        let prepared = fixture.quoin(&[
            "prepare-attestation",
            "--input",
            fixture.path_text("attestation-body.json").as_str(),
            "--output",
            fixture.path_text("observation.json").as_str(),
            "--media-type",
            "application/json",
            "--json",
        ]);
        assert_exit(&prepared, 0);
        fs::write(fixture.path("prepared.json"), prepared.stdout).expect("prepared attestation");
        let retained = fixture.quoin(&[
            "intake",
            "--attestation",
            fixture.path_text("prepared.json").as_str(),
            "--output",
            fixture.path_text("observation.json").as_str(),
            "--json",
        ]);
        assert_exit(&retained, 0);

        fixture.write("audits.json", &read_fixture("audits.json"));
        fixture.write("decisions.json", &read_fixture("decisions.json"));
        fixture
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn path_text(&self, name: &str) -> String {
        self.path(name).to_str().expect("UTF-8 path").to_owned()
    }

    fn write(&self, name: &str, value: &Value) {
        fs::write(
            self.path(name),
            serde_json::to_vec(value).expect("JSON encoding"),
        )
        .expect("write fixture");
    }

    fn baseline(&self, filename: &str, revision: u64, value: &str) -> Value {
        let value = json!({
            "schema_version": 1, "baseline_id": BASELINE, "revision": revision,
            "coverage_scope_id": SCOPE, "items": [
                {"item_id": ITEM, "kind": "device_configuration", "digest": value},
            ],
        });
        let canonical = canonical_bytes(
            &parse_strict_json(&serde_json::to_vec(&value).expect("JSON encoding")).expect("JSON"),
        )
        .expect("canonical JSON");
        fs::write(self.path(filename), &canonical).expect("retained baseline");
        json!({"baseline_id": BASELINE, "revision": revision, "digest": digest(&canonical)})
    }

    fn quoin(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_quoin"))
            .current_dir(self.path("repo"))
            .args(["change-assurance"])
            .args(args)
            .output()
            .expect("Quoin runs")
    }

    fn receipt(&self, command: &str, extra: &[&str]) -> Output {
        self.receipt_with(
            command,
            "proof-1=att-1",
            &self.path_text("candidate.json"),
            extra,
        )
    }

    fn receipt_with(
        &self,
        command: &str,
        selection: &str,
        candidate: &str,
        extra: &[&str],
    ) -> Output {
        let mut args = vec![
            command,
            "--record",
            "change-1",
            "--revision",
            "1",
            "--candidate-revision",
            "candidate-1",
            "--select",
            selection,
            "--json",
        ];
        let paths =
            ["decisions.json", "audits.json", "prior.json"].map(|name| self.path_text(name));
        args.extend([
            "--decisions",
            &paths[0],
            "--audits",
            &paths[1],
            "--prior-external-baseline",
            &paths[2],
            "--candidate-external-baseline",
            candidate,
        ]);
        args.extend_from_slice(extra);
        self.quoin(&args)
    }

    fn decision(&self, claim: &Value) {
        let mut history = read_fixture("decisions.json");
        history["events"][0]["payload"]["verified_approval"] = claim.clone();
        self.write("decisions.json", &history);
    }
}

#[trace("FR-273-AC-3", "FR-273-AC-5", "FR-273-AC-6")]
#[test]
fn change_assurance_external_receipt_binds_manifests_and_observation() {
    let fixture = Fixture::create();
    let bare = json_output(&fixture.receipt("receipt", &[]), 1);
    assert_eq!(
        bare["checks"]["review"]["reasons"],
        json!(["approval_missing"])
    );
    assert_eq!(bare["external_configuration"]["check"]["outcome"], "valid");
    fixture.decision(&json!({
        "protocol": "engineering-assurance.approval-verify-result/v1",
        "status": "approved", "tag": TAG, "record_id": "change-1",
        "record_digest": fixture.record_digest, "approver": PRINCIPAL,
        "meaning": ["approved configuration"], "signature_kind": "ssh",
        "signed_at": "2026-08-31T10:20:30Z", "signed_at_source": "tagger_date",
        "trust": {"allowed_signers": "fictional-signers"},
    }));
    let receipt = json_output(&fixture.receipt("receipt", &[]), 0);
    assert_eq!(
        receipt["external_configuration"]["record_digest"],
        fixture.record_digest
    );
    assert_eq!(
        receipt["external_configuration"]["candidate"]["baseline_id"],
        BASELINE
    );
    assert_eq!(
        receipt["external_configuration"]["check"]["outcome"],
        "valid"
    );
    assert_eq!(
        receipt["decision_event"]["claimed_approval"]["approver"],
        PRINCIPAL
    );
    fixture.write("receipt.json", &receipt);
    let stored = fixture.path_text("receipt.json");
    let result = fixture.receipt("verify-receipt", &["--input", &stored]);
    let rederived = json_output(&result, 0);
    assert_eq!(rederived["outcome"], "valid");
    assert_eq!(
        rederived["external_configuration"],
        receipt["external_configuration"]
    );

    fixture.baseline("candidate.json", 2, &digest(b"substituted bytes"));
    let changed = json_output(&fixture.receipt("receipt", &[]), 1);
    assert_eq!(
        changed["external_configuration"]["check"]["reasons"],
        json!(["external_baseline_mismatch"])
    );
    assert_exit(&fixture.receipt("verify-receipt", &["--input", &stored]), 2);

    fs::remove_file(fixture.path("candidate.json")).expect("candidate exists");
    let missing = json_output(&fixture.receipt("receipt", &[]), 1);
    assert_eq!(
        missing["external_configuration"]["check"]["outcome"],
        "incomplete"
    );
    assert_eq!(
        missing["external_configuration"]["check"]["reasons"],
        json!(["external_baseline_missing"])
    );
}

#[trace("FR-068-AC-5", "FR-068-AC-7", "FR-273-AC-3")]
#[test]
fn change_assurance_external_receipt_preserves_an_unavailable_selection() {
    let fixture = Fixture::create();
    let candidate = fixture.path_text("candidate.json");
    let selection = "proof-1=att-missing";
    let receipt = json_output(
        &fixture.receipt_with("receipt", selection, &candidate, &[]),
        1,
    );
    assert_eq!(receipt["outcome"], "incomplete");
    assert_eq!(receipt["proofs"][0]["attestation_id"], "att-missing");
    assert_eq!(
        receipt["proofs"][0]["reasons"],
        json!(["attestation_missing"])
    );
    assert_eq!(
        receipt["external_configuration"]["check"]["reasons"],
        json!(["attestation_missing"])
    );
    fixture.write("receipt.json", &receipt);
    let stored = fixture.path_text("receipt.json");
    let verified = json_output(
        &fixture.receipt_with(
            "verify-receipt",
            selection,
            &candidate,
            &["--input", &stored],
        ),
        1,
    );
    assert_eq!(verified["proofs"], receipt["proofs"]);
    assert_eq!(
        verified["external_configuration"],
        receipt["external_configuration"]
    );
}

#[trace(
    "FR-068-AC-5",
    "FR-068-AC-6",
    "FR-068-AC-7",
    "FR-273-AC-3",
    "FR-273-AC-6"
)]
#[test]
fn change_assurance_external_receipt_distinguishes_manifest_input_failures() {
    let fixture = Fixture::create();
    let candidate = fixture.path("candidate.json");
    fs::remove_file(&candidate).expect("candidate exists");
    fs::create_dir(&candidate).expect("candidate is now inaccessible as a file");
    let receipt = json_output(&fixture.receipt("receipt", &[]), 1);
    assert_eq!(receipt["outcome"], "incomplete");
    assert_eq!(
        receipt["external_configuration"]["check"]["reasons"],
        json!(["external_baseline_missing"])
    );
    fixture.write("receipt.json", &receipt);
    let stored = fixture.path_text("receipt.json");
    let verified = json_output(&fixture.receipt("verify-receipt", &["--input", &stored]), 1);
    assert_eq!(
        verified["external_configuration"],
        receipt["external_configuration"]
    );

    fs::remove_dir(&candidate).expect("candidate is a directory");
    fs::write(&candidate, b"{").expect("candidate is readable but malformed");
    let invalid = json_output(&fixture.receipt("receipt", &[]), 1);
    assert_eq!(invalid["outcome"], "invalid");
    assert_eq!(
        invalid["external_configuration"]["check"]["reasons"],
        json!(["external_baseline_invalid"])
    );
    assert_exit(&fixture.receipt("verify-receipt", &["--input", &stored]), 2);

    fs::File::create(&candidate)
        .expect("candidate exists")
        .set_len(u64::try_from(MAX_EXTERNAL_BASELINE_BYTES + 1).expect("bound fits"))
        .expect("candidate is readable but over the limit");
    let oversized = fixture.receipt("receipt", &[]);
    assert_exit(&oversized, 2);
    assert!(oversized.stdout.is_empty());
    for invalid_path in ["", "-"] {
        let invalid = fixture.receipt_with("receipt", "proof-1=att-1", invalid_path, &[]);
        assert_exit(&invalid, 2);
        assert!(invalid.stdout.is_empty());
    }
}

fn git(fixture: &Fixture, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(fixture.path("repo"))
        .args(args)
        .output()
        .expect("git runs");
    assert_exit(&output, 0);
}

fn approval_result(fixture: &Fixture, trust: &str, record_digest: &str) -> Value {
    let executable = std::env::var_os("QUOIN_TEST_ENGINEERING_ASSURANCE")
        .expect("QUOIN_TEST_ENGINEERING_ASSURANCE names an approval-capable EA executable");
    let request = json!({
        "protocol": "engineering-assurance.approval-verify-request/v1",
        "repository": fixture.path("repo"), "tag": TAG, "record_id": "change-1",
        "record_digest": record_digest, "allowed_signers": fixture.path(trust),
    });
    let mut child = Command::new(executable)
        .args(["approval-verify", "--request", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Engineering Assurance runs");
    child
        .stdin
        .take()
        .expect("approval request stdin")
        .write_all(request.to_string().as_bytes())
        .expect("send approval request");
    let result = child
        .wait_with_output()
        .expect("approval verification result");
    json_output(&result, 0)
}

fn claim_from_approval(result: &Value, allowed_signers: &str) -> Value {
    let mut claim = json!({"trust": {"allowed_signers": allowed_signers}});
    for field in [
        "protocol",
        "tag",
        "record_id",
        "record_digest",
        "status",
        "approver",
        "meaning",
        "signature_kind",
        "signed_at",
        "signed_at_source",
        "signed_at_missing",
    ] {
        if let Some(value) = result.get(field) {
            claim[field] = value.clone();
        }
    }
    claim
}

#[trace("FR-273-AC-5")]
#[test]
#[ignore = "requires the native Engineering Assurance CLI, SSH signing and a configured Git identity"]
fn change_assurance_external_claim_can_be_reverified_with_independent_trust() {
    let fixture = Fixture::create();
    git(&fixture, &["init", "-q", "-b", "main"]);
    git(
        &fixture,
        &[
            "commit",
            "-q",
            "--no-gpg-sign",
            "--allow-empty",
            "-m",
            "fixture",
        ],
    );
    let key = fixture.path_text("fixture-key");
    let keygen = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f", &key])
        .output()
        .expect("ssh-keygen runs");
    assert_exit(&keygen, 0);
    let public = fs::read_to_string(fixture.path("fixture-key.pub")).expect("public key");
    let allowed = format!("{PRINCIPAL} {}", public);
    fs::write(fixture.path("event-signers"), &allowed).expect("event trust");
    fs::write(fixture.path("relying-signers"), allowed).expect("independent trust");
    fs::write(
        fixture.path("unknown-signers"),
        format!("other@example.invalid {}", other_key(&fixture)),
    )
    .expect("a separate trust root");
    let message = format!(
        "Approve the configuration change\n\nApproved-Record-Id: change-1\nApproved-Record-Digest: {}\nSigned-off-meaning: reviewed configuration\n",
        fixture.record_digest
    );
    git(
        &fixture,
        &[
            "-c",
            "gpg.format=ssh",
            "-c",
            &format!("user.signingkey={key}"),
            "tag",
            "-s",
            "-m",
            &message,
            TAG,
        ],
    );
    let approved = approval_result(&fixture, "event-signers", &fixture.record_digest);
    assert_eq!(approved["status"], "approved", "{approved}");
    fixture.decision(&claim_from_approval(
        &approved,
        &fixture.path_text("event-signers"),
    ));
    let receipt = json_output(&fixture.receipt("receipt", &[]), 0);
    let claim = &receipt["decision_event"]["claimed_approval"];
    let confirmed = approval_result(&fixture, "relying-signers", &fixture.record_digest);
    assert_eq!(confirmed["status"], "approved", "{confirmed}");
    for field in [
        "approver",
        "meaning",
        "signature_kind",
        "signed_at",
        "signed_at_source",
        "signed_at_missing",
    ] {
        assert_eq!(
            confirmed.get(field),
            claim.get(field),
            "{field}: {confirmed} / {claim}"
        );
    }
    let unknown = approval_result(&fixture, "unknown-signers", &fixture.record_digest);
    assert_eq!(unknown["status"], "untrusted_signer", "{unknown}");
    let wrong = approval_result(&fixture, "relying-signers", &digest(b"substituted record"));
    assert_eq!(wrong["status"], "wrong_record", "{wrong}");
}

fn other_key(fixture: &Fixture) -> String {
    let path = fixture.path_text("other-key");
    let output = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f", &path])
        .output()
        .expect("ssh-keygen runs");
    assert_exit(&output, 0);
    fs::read_to_string(fixture.path("other-key.pub")).expect("another public key")
}
