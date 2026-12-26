// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An Inspection attestation from its signature request to the matrix (FR-116),
//! with a throwaway software key and the real `ssh-keygen`. `gh` and
//! engineering-assurance are stand-ins.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_test_support::signet::SoftwareSigner;
use quoin_test_support::write_script;
use serde_json::{Value, json};

use crate::monitoring_support::{CRITERION, Site, files, steps};

const OTHER: &str = "FR-001-AC-2";
const REPOSITORY: &str = "agent-ix/example";
const LABEL: &str = "spec/evidence/inspections/label.json";
const SIGNATURE_REQUEST: &str = "inspection-signature-request.json";
const FIRST: &str = "quoin.inspection-attestation/v1";
const SIGNED: &str = "quoin.inspection-attestation/v2";
const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Labels\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The label states the limit. | Inspection |\n| FR-001-AC-2 | The label states the unit. | Inspection |\n";

/// Finds a valid owner signature on the commits whose subject starts with
/// `owner`.
const VERIFIER: &str = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi
rev=$(sed -n 's/.*"revision":"\([0-9a-f]*\)".*/\1/p')
case "$(git -C '@REPO@' log -1 --format=%s "$rev")" in
owner*) status=signed_valid;;
*) status=unsigned;;
esac
printf '{"protocol":"engineering-assurance.signature-verify-result/v1","kind":"commit","status":"%s","verified_commit_id":"%s","signer":{"mapping":"mapped","principal":"owner@example.invalid"}}\n' "$status" "$rev"
"#;

/// Answers for the protected branch `main`, whose commit is in `tip`.
const GH: &str = r#"#!/bin/sh
case "$2" in
*/branches/main) printf '{"protected":true,"commit":{"sha":"%s"}}\n' "$(cat '@HERE@/tip')";;
*) echo '{"default_branch":"main"}';;
esac
"#;

struct Lab {
    site: Site,
    owner: SoftwareSigner,
    /// The commit on the protected branch whose material was inspected.
    base: String,
}

impl Lab {
    fn new() -> Self {
        let site = Site::new();
        let here = site.tools.path().to_str().unwrap().to_owned();
        let repo = site.repo.path().to_str().unwrap().to_owned();
        for (name, script) in [
            ("engineering-assurance", VERIFIER.replace("@REPO@", &repo)),
            ("gh", GH.replace("@HERE@", &here)),
        ] {
            write_script(&site.tool(name), script.as_bytes()).unwrap();
        }
        let owner = SoftwareSigner::create(site.tools.path(), "owner", "owner@example.invalid");
        let owner = owner.unwrap();
        fs::write(site.tool("allowed_signers"), owner.trusted_line("")).unwrap();
        fs::write(site.tool("signer.json"), owner.enrollment_file().unwrap()).unwrap();
        let mut lab = Self {
            site,
            owner,
            base: String::new(),
        };
        lab.git(&["init", "-q", "-b", "main"]);
        for (name, value) in [
            ("user.name", "inspection test"),
            ("user.email", "m@example.invalid"),
            ("commit.gpgsign", "false"),
        ] {
            lab.git(&["config", name, value]);
        }
        lab.write("spec/FR-001.md", SPEC);
        lab.write("docs/label.txt", "Limit: 60 C\n");
        lab.base = lab.commit("begin");
        lab.protect(&lab.base);
        let decision = lab.site.tool("trust.json");
        fs::write(&decision, trust_decision().to_string()).unwrap();
        lab.ok(&[
            "evidence",
            "trust",
            "--decision",
            decision.to_str().unwrap(),
        ]);
        lab.commit("owner: rely on written inspections");
        lab
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.site.repo.path())
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{arguments:?}: {error}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, subject: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", subject]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// Say that the protected branch is at this commit.
    fn protect(&self, commit: &str) {
        fs::write(self.site.tool("tip"), commit).unwrap();
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.site.repo.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Run quoin where `gh` is the stand-in.
    fn quoin(&self, arguments: &[&str]) -> Output {
        let path = std::env::var_os("PATH").unwrap();
        let search =
            std::iter::once(self.site.tools.path().to_owned()).chain(std::env::split_paths(&path));
        self.site
            .command(arguments)
            .env("PATH", std::env::join_paths(search).unwrap())
            .output()
            .unwrap()
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.quoin(arguments);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{arguments:?}: {error}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn tool(&self, name: &str) -> String {
        self.site.tool(name).to_str().unwrap().to_owned()
    }

    fn request(&self, file: &str, changed: &[(&str, &str)]) -> Output {
        let mut given = BTreeMap::from([
            ("--attestation", file.to_owned()),
            ("--github-repository", REPOSITORY.to_owned()),
            ("--signer", self.tool("signer.json")),
            ("--output", self.tool(SIGNATURE_REQUEST)),
        ]);
        for (name, value) in changed {
            given.insert(name, (*value).to_owned());
        }
        let mut arguments = vec!["evidence", "request-signature"];
        for (name, value) in &given {
            arguments.extend([name, value.as_str()]);
        }
        self.quoin(&arguments)
    }

    /// Request a signature for a committed record, sign and commit the response.
    fn sign(&self, file: &str) -> String {
        let _ = fs::remove_file(self.site.tool(SIGNATURE_REQUEST));
        let output = self.request(file, &[]);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{error}");
        let request = fs::read(self.site.tool(SIGNATURE_REQUEST)).unwrap();
        let response = self.owner.respond_to(&request).unwrap();
        fs::write(
            self.site.repo.path().join(format!("{file}.signet")),
            response,
        )
        .unwrap();
        self.commit("respond");
        String::from_utf8(output.stdout).unwrap()
    }

    /// The status of each criterion and the whole matrix as text.
    fn matrix(&self, extra: &[&str]) -> (BTreeMap<String, Vec<String>>, String) {
        let (verifier, signers) = (
            self.tool("engineering-assurance"),
            self.tool("allowed_signers"),
        );
        let mut arguments = vec!["matrix", "--module", ".", "--json"];
        arguments.extend(["--engineering-assurance", &verifier]);
        arguments.extend(["--allowed-signers", &signers]);
        arguments.extend(["--github-repository", REPOSITORY]);
        arguments.extend(extra);
        let text = self.ok(&arguments);
        let matrix: Value = serde_json::from_str(&text).unwrap();
        let statuses = matrix["requirements"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|requirement| requirement["criteria"].as_array().unwrap())
            .map(|criterion| {
                let statuses = criterion["analysis_evidence"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|entry| entry["status"].as_str().unwrap().to_owned())
                    .collect();
                (criterion["id"].as_str().unwrap().to_owned(), statuses)
            })
            .collect();
        (statuses, text)
    }

    /// Every file of the specification with its bytes.
    fn specification(&self) -> Vec<(PathBuf, Vec<u8>)> {
        files(&self.site.repo.path().join("spec"))
            .into_iter()
            .map(|file| (file.clone(), fs::read(file).unwrap()))
            .collect()
    }

    fn record(&self, finding: &str) -> Value {
        let mut record = attestation(CRITERION, finding);
        record["protocol"] = json!(SIGNED);
        record["performed_revision"] = json!(self.base);
        record
    }
}

fn attestation(id: &str, finding: &str) -> Value {
    json!({
        "protocol": FIRST,
        "targets": [{
            "target": {
                "source": "acceptance-criterion", "document": "spec/FR-001.md", "id": id,
                "origin": "authored-row",
            },
            "material": ["docs/label.txt"],
            "questions": [{
                "id": "Q1", "text": "Does the label state it?", "finding": finding,
                "note": "States 60 C.",
            }],
        }],
        "procedure": "label review",
        "recording_tool": { "name": "hand-written", "version": "1" },
        "ci_not_applicable_reason": "requires-human-judgement",
    })
}

/// It names no protocol, so it covers both.
fn trust_decision() -> Value {
    let context = json!({
        "name": "hand-written", "version": "1", "configuration": "none",
        "validationCorpus": "checklist", "inputContract": "checklist",
        "environment": "workstation",
    });
    json!({
        "schemaVersion": 1,
        "id": "ETD-1",
        "use": {
            "id": "qualify-inspection-act",
            "intendedFunction": "Record findings",
            "permittedDecisions": ["qualify-inspection-act"],
        },
        "decision": "relied-upon",
        "acceptedContext": context,
        "observedContext": context,
        "revalidateOn": [
            "producer-version", "configuration", "validation-corpus",
            "input-contract", "environment",
        ],
        "validationEvidence": [{ "id": "V-1", "reference": "docs/checklist.md" }],
        "limitations": [],
        "owner": "owner@example.invalid",
        "decidedAt": "2026-01-01T00:00:00Z",
    })
}

#[trace("FR-116-AC-36", "FR-116-AC-29")]
#[test]
fn a_requested_signature_qualifies_the_criterion_it_shows() {
    let lab = Lab::new();
    let mut record = lab.record("pass");
    record["procedure"] = json!("label\u{1b}[2J review\nresult: fail");
    lab.write(LABEL, &record.to_string());
    lab.commit("record");
    let before = lab.specification();
    let output = lab.request(LABEL, &[]);
    assert!(output.status.success(), "request failed: {output:?}");
    let shown = String::from_utf8(output.stdout).unwrap();
    assert_eq!(lab.specification(), before, "the store is only read");
    for line in [
        "obligation: \"FR-001-AC-1\"",
        "document: \"spec/FR-001.md\"",
        "method: Inspection",
        "result: pass",
        &format!("performed revision: {}", lab.base),
        r#"procedure: "label\u{1b}[2J review\nresult: fail""#,
        "material: \"docs/label.txt\"",
        "question \"Q1\": \"Does the label state it?\"",
        "  finding: pass",
        "  note: \"States 60 C.\"",
    ] {
        assert!(shown.lines().any(|found| found == line), "{line}: {shown}");
    }
    assert!(shown.contains("\ndigest: sha256:"), "{shown}");
    assert!(!shown.contains("warning:"), "{shown}");

    let written = fs::read(lab.site.tool(SIGNATURE_REQUEST)).unwrap();
    let again = lab.request(LABEL, &[]);
    assert_ne!(again.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert_eq!(fs::read(lab.site.tool(SIGNATURE_REQUEST)).unwrap(), written);

    let signer = lab.tool("signer.json");
    let enrolled = ["--signet-signer", signer.as_str()];
    let unsigned = lab.matrix(&enrolled);
    assert_ne!(unsigned.0[CRITERION], ["qualified-record"]);
    assert!(unsigned.1.contains("no signed response is committed"));
    lab.sign(LABEL);
    assert_eq!(lab.matrix(&enrolled).0[CRITERION], ["qualified-record"]);
    let (statuses, text) = lab.matrix(&[]);
    assert_ne!(statuses[CRITERION], ["qualified-record"]);
    assert!(text.contains("no Signet signer is configured; supply --signet-signer"));

    // A name that a signing helper cannot show.
    let long = format!("spec/evidence/inspections/{}.json", "long-".repeat(12));
    lab.write(&long, &lab.record("pass").to_string());
    lab.commit("record");
    assert!(lab.sign(&long).contains("warning: "));
    assert_eq!(
        lab.matrix(&enrolled).0[CRITERION],
        ["qualified-record", "qualified-record"]
    );
}

#[trace("FR-116-AC-34")]
#[test]
fn a_failure_that_this_host_cannot_check_takes_only_its_own_criterion_away() {
    let lab = Lab::new();
    for (file, id) in [("first", CRITERION), ("second", OTHER)] {
        lab.write(
            &format!("spec/evidence/inspections/{file}.json"),
            &attestation(id, "pass").to_string(),
        );
    }
    lab.commit("owner: record");
    let qualified = ["qualified-record"];
    let (statuses, _) = lab.matrix(&[]);
    assert_eq!(statuses[CRITERION], qualified);
    assert_eq!(statuses[OTHER], qualified);

    lab.write(LABEL, &lab.record("fail").to_string());
    lab.commit("record");
    lab.sign(LABEL);
    let (statuses, text) = lab.matrix(&[]);
    assert_ne!(statuses[CRITERION], qualified);
    assert_eq!(statuses[OTHER], qualified);
    assert!(text.contains("label.json records a failed inspection, so no other record qualifies"));
    let signer = lab.tool("signer.json");
    let (statuses, text) = lab.matrix(&["--signet-signer", &signer]);
    assert_ne!(statuses[CRITERION], qualified);
    assert_eq!(statuses[OTHER], qualified);
    assert!(text.contains("\"failed\""), "{text}");
}

/// The audit judges sessions and checks no response, so a signed attestation
/// that nobody can check neither stops nor changes it.
#[trace("FR-116-AC-34")]
#[test]
fn an_audit_of_a_store_with_a_session_is_not_changed_by_a_signed_attestation() {
    let lab = Lab::new();
    let example = agent_ix_monitoring_contracts::EXAMPLES
        .iter()
        .find(|example| example.expected.outcome == "pass" && example.asked.is_none())
        .unwrap();
    lab.site.tell(&steps(example));
    let session = lab
        .site
        .session(example.stream, &[("--source", example.source)]);
    assert_eq!(session.status, Some(0), "{}", session.stderr);
    lab.commit("session");
    let audit = || {
        let output = lab.quoin(&[
            "evidence",
            "audit",
            "--module",
            ".",
            "--json",
            "--engineering-assurance",
            &lab.tool("engineering-assurance"),
            "--allowed-signers",
            &lab.tool("allowed_signers"),
        ]);
        let audit: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        assert!(audit["monitoringSessions"][0].is_object(), "{audit}");
        (output.status.code(), audit)
    };
    let before = audit();
    lab.write(LABEL, &lab.record("fail").to_string());
    lab.commit("record");
    lab.sign(LABEL);
    assert_eq!(audit(), before);
}

#[trace("FR-116-AC-36")]
#[test]
fn a_record_that_no_response_could_admit_gets_no_request() {
    let lab = Lab::new();
    let refused = |changed: &[(&str, &str)], words: &str| {
        let output = lab.request(LABEL, changed);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_ne!(output.status.code(), Some(0), "{words}: {output:?}");
        assert!(error.contains(words), "{words}: {output:?}");
        assert!(!lab.site.tool(SIGNATURE_REQUEST).exists(), "{words}");
    };
    let good = lab.record("pass");
    let commit_with = |change: &dyn Fn(&mut Value)| {
        let mut record = good.clone();
        change(&mut record);
        lab.write(LABEL, &record.to_string());
        lab.commit("record");
    };

    lab.write(LABEL, &good.to_string());
    refused(&[], "is not committed at HEAD with these bytes");
    lab.commit("record");
    lab.write(LABEL, &(good.to_string() + "\n"));
    refused(&[], "is not committed at HEAD with these bytes");
    commit_with(&|record| {
        record["protocol"] = json!(FIRST);
        record.as_object_mut().unwrap().remove("performed_revision");
    });
    refused(&[], "is not a quoin.inspection-attestation/v2 file");
    commit_with(&|record| record["targets"][0]["questions"] = json!([]));
    refused(&[], "records no question or no examined material");
    commit_with(&|record| record["targets"][0]["material"] = json!([]));
    refused(&[], "records no question or no examined material");
    commit_with(&|record| record["targets"][0]["target"]["id"] = json!("FR-001 pass"));
    refused(&[], "which a signed text cannot state");
    commit_with(&|record| record["performed_revision"] = json!("main"));
    refused(&[], "is not in the history of the protected branch main");

    // A commit of a branch, which a squash merge would drop.
    let aside = lab.commit("work");
    commit_with(&|record| record["performed_revision"] = json!(aside));
    refused(&[], "is not in the history of the protected branch main");
    // A commit of the protected branch that HEAD does not have.
    lab.git(&["checkout", "-q", "-b", "ahead", &lab.base]);
    let ahead = lab.commit("merged later");
    lab.git(&["checkout", "-q", "main"]);
    lab.protect(&ahead);
    commit_with(&|record| record["performed_revision"] = json!(ahead));
    refused(&[], "is not in the history of HEAD");
    lab.protect(&lab.base);

    commit_with(&|_| {});
    lab.write("docs/label.txt", "Limit: 80 C\n");
    refused(&[], "the material of");
    lab.commit("change the label");
    refused(&[], "the material of");
    lab.write("docs/label.txt", "Limit: 60 C\n");
    lab.commit("restore the label");

    let inside = lab.site.evidence().join(SIGNATURE_REQUEST);
    refused(
        &[("--output", inside.to_str().unwrap())],
        "is in the evidence store",
    );
    assert!(!inside.exists());
    refused(
        &[("--signer", &lab.tool("allowed_signers"))],
        "is not a Signet enrollment",
    );
    refused(&[("--base-branch", "work")], "is not the default branch");
    for elsewhere in [
        "docs/label.txt",
        "spec/evidence/inspections/a/b.json",
        "spec/evidence/inspections/../inspections/label.json",
    ] {
        refused(
            &[("--attestation", elsewhere)],
            "is not spec/evidence/inspections/<name>.json",
        );
    }

    // Nothing else was wrong with it.
    lab.sign(LABEL);
}
