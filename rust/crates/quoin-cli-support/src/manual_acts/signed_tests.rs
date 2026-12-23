// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Attestations with a signed response, in real repositories whose commits are
//! unsigned unless their subject starts with `owner`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::Path;

use ix_signet::statement::digest;
use ix_trace_rs::trace;
use quoin_evidence::qualify::manual::{AdmittedInspection, Signer};
use serde_json::{Value, json};

use super::{ReadInspections, Reader, inspections, records_on_disk};
use crate::analysis_evidence::{SignatureVerifier, git};
use crate::signed_response::fixture::{
    At, NOW, OWNER, Person, attestation, host, person, respond, respond_with, trust,
};
use crate::signed_response::{SignedResponses, ssh_keygen};

const DIRECTORY: &str = "spec/evidence/inspections";
const ID: &str = "FR-1-AC-1";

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

fn run_git(repo: &Path, arguments: &[&str]) -> String {
    let output = git(repo.to_str().unwrap(), arguments).unwrap();
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn verifier(directory: &Path, repo: &Path) -> SignatureVerifier {
    let executable = directory.join("engineering-assurance");
    let script = VERIFIER.replace("@REPO@", repo.to_str().unwrap());
    quoin_test_support::write_script(&executable, script.as_bytes()).unwrap();
    let allowed_signers = directory.join("allowed_signers");
    fs::write(&allowed_signers, "fixture\n").unwrap();
    SignatureVerifier {
        executable,
        allowed_signers,
        gitsign: None,
        staged: None,
    }
}

struct Store {
    repo: tempfile::TempDir,
    tools: tempfile::TempDir,
    owner: Person,
    /// The commit whose material was inspected.
    base: String,
}

impl Store {
    fn new() -> Self {
        let repo = tempfile::tempdir().unwrap();
        run_git(repo.path(), &["init", "-q", "-b", "main"]);
        run_git(repo.path(), &["config", "user.name", "signed test"]);
        run_git(repo.path(), &["config", "user.email", "m@example.invalid"]);
        run_git(repo.path(), &["config", "commit.gpgsign", "false"]);
        let mut store = Self {
            repo,
            tools: tempfile::tempdir().unwrap(),
            owner: person(OWNER),
            base: String::new(),
        };
        store.write("ci.yml", b"before\n");
        store.base = store.commit("begin");
        store
    }

    fn write(&self, file: &str, bytes: &[u8]) {
        let path = self.repo.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.repo.path().join(file)).unwrap();
    }

    fn commit(&self, subject: &str) -> String {
        run_git(self.repo.path(), &["add", "-A"]);
        run_git(
            self.repo.path(),
            &["commit", "-q", "--allow-empty", "-m", subject],
        );
        run_git(self.repo.path(), &["rev-parse", "HEAD"])
    }

    /// Write a record and the response of the owner to it, and return both.
    fn pair(&self, name: &str, record: &Value) -> (Vec<u8>, Vec<u8>) {
        let bytes = record.to_string().into_bytes();
        let response = respond(&self.owner, &file(name), &bytes);
        self.write(&file(name), &bytes);
        self.write(&beside(name), &response);
        (bytes, response)
    }

    fn found(&self, finding: &str) -> Value {
        attestation(&self.base, ID, finding)
    }

    fn clone_to(&self, name: &str, options: &[&str]) -> std::path::PathBuf {
        let target = self.tools.path().join(name);
        let source = format!("file://{}", self.repo.path().display());
        let ends = [source.as_str(), target.to_str().unwrap()];
        run_git(
            self.repo.path(),
            &[&["clone", "-q"], options, &ends].concat(),
        );
        target
    }

    fn try_read(&self, responses: Option<&SignedResponses>) -> Result<ReadInspections, String> {
        read(self.repo.path(), self.tools.path(), responses)
    }

    fn read(&self, responses: Option<&SignedResponses>) -> ReadInspections {
        self.try_read(responses).unwrap()
    }

    /// The error of a read by a host that trusts the owner.
    #[track_caller]
    fn refusal(&self) -> String {
        self.try_read(Some(&host(&[&self.owner])))
            .err()
            .expect("the read is refused")
    }
}

fn read(
    repo: &Path,
    tools: &Path,
    responses: Option<&SignedResponses>,
) -> Result<ReadInspections, String> {
    let head = run_git(repo, &["rev-parse", "HEAD"]);
    Reader {
        repo: repo.to_str().unwrap(),
        responses,
        selected_head: Some(&head),
    }
    .read(Some(&verifier(tools, repo)))
}

fn file(name: &str) -> String {
    format!("{DIRECTORY}/{name}.json")
}

fn beside(name: &str) -> String {
    format!("{DIRECTORY}/{name}.json.signet")
}

#[track_caller]
fn admitted_by(found: &AdmittedInspection) -> &str {
    match &found.signed.signer {
        Signer::Admitted { admission_ref, .. } => admission_ref,
        other => panic!("{other:?}"),
    }
}

/// What the read says about the only record, and the targets it holds.
#[track_caller]
fn only(read: &ReadInspections) -> (&AdmittedInspection, Vec<&str>) {
    assert_eq!(read.admitted.len(), 1);
    let held = read
        .held
        .iter()
        .map(|held| held.target.id.as_str())
        .collect();
    (&read.admitted[0], held)
}

#[trace("FR-116-AC-29", "FR-116-AC-2")]
#[test]
fn an_unsigned_commit_carries_an_admitted_attestation() {
    let store = Store::new();
    let (_, response) = store.pair("a", &store.found("pass"));
    store.commit("record");
    let read = store.read(Some(&host(&[&store.owner])));
    let (found, held) = only(&read);
    let reference = format!("signed-response:{}:key:", digest(&response));
    assert!(admitted_by(found).starts_with(&reference));
    assert_eq!(found.signed.commit.as_deref(), Some(store.base.as_str()));
    assert_eq!(found.material_current, [Some(true)]);
    assert!(held.is_empty());
}

#[trace("FR-116-AC-29", "FR-116-AC-24")]
#[test]
fn a_first_version_attestation_is_judged_by_its_commit_whatever_is_beside_it() {
    let store = Store::new();
    let mut record = store.found("pass");
    record["protocol"] = json!("quoin.inspection-attestation/v1");
    record.as_object_mut().unwrap().remove("performed_revision");
    let bytes = record.to_string().into_bytes();
    store.write(&file("a"), &bytes);
    store.commit("record");
    let enrolled = host(&[&store.owner]);
    let read_both = || {
        let [without, with] = [None, Some(&enrolled)].map(|responses| store.read(responses));
        assert!(without.held.is_empty() && with.held.is_empty());
        assert_eq!(without.admitted, with.admitted);
        with.admitted
    };
    let unsigned = read_both();
    assert!(!matches!(
        unsigned[0].signed.signer,
        Signer::Admitted { .. }
    ));

    // A valid response over these exact bytes changes nothing.
    let signed_bytes = store.found("pass").to_string().into_bytes();
    let response = respond_with(&store.owner, &file("a"), &signed_bytes, |fields| {
        fields.subject_digest = digest(&bytes);
    });
    store.write(&beside("a"), &response);
    store.commit("respond");
    assert_eq!(read_both(), unsigned);

    store.write(&file("b"), (record.to_string() + "\n").as_bytes());
    let introduced = store.commit("owner: record");
    let read = read_both();
    assert_eq!(admitted_by(&read[1]), format!("signed-commit:{introduced}"));
}

#[trace("FR-116-AC-30")]
#[test]
fn an_absent_or_uncommitted_response_admits_nobody_and_holds_nothing() {
    let store = Store::new();
    let enrolled = host(&[&store.owner]);
    let assert_nobody = |words: &str| {
        let read = store.read(Some(&enrolled));
        let (found, held) = only(&read);
        let Signer::Unavailable(reason) = &found.signed.signer else {
            panic!("{words}: {found:?}");
        };
        assert!(reason.contains(words), "{reason}");
        assert!(held.is_empty());
    };
    let (_, response) = store.pair("a", &store.found("fail"));
    assert_nobody("the attestation is not committed at HEAD");
    store.remove(&beside("a"));
    // A signed commit does not stand in for the response.
    store.commit("owner: record");
    assert_nobody("no signed response is committed");
    store.write(&beside("a"), &response);
    assert_nobody("no signed response is committed");
}

#[trace("FR-116-AC-31")]
#[test]
fn responses_that_change_places_admit_nobody() {
    let store = Store::new();
    let (_, first) = store.pair("a", &store.found("pass"));
    let other = attestation(&store.base, "FR-1-AC-2", "pass");
    let (bytes, second) = store.pair("b", &other);
    store.write(&beside("a"), &second);
    store.write(&beside("b"), &first);
    // A copy of a record with the response of the original.
    store.write(&file("c"), &bytes);
    store.write(&beside("c"), &second);
    store.commit("record");
    let read = store.read(Some(&host(&[&store.owner])));
    assert_eq!(read.admitted.len(), 3);
    for found in &read.admitted {
        let Signer::Rejected(reason) = &found.signed.signer else {
            panic!("{found:?}");
        };
        assert!(reason.contains("not for this attestation"), "{reason}");
    }
}

#[trace("FR-116-AC-32")]
#[test]
fn material_changed_after_the_signed_revision_is_not_current() {
    let store = Store::new();
    store.write("ci.yml", b"after\n");
    store.commit("change the material first");
    store.pair("a", &store.found("fail"));
    store.commit("record");
    let read = store.read(Some(&host(&[&store.owner])));
    let (found, held) = only(&read);
    admitted_by(found);
    assert_eq!(found.material_current, [Some(false)]);
    assert!(held.is_empty(), "the failure was about other material");
}

#[trace("FR-116-AC-32", "FR-116-AC-34")]
#[test]
fn a_revision_that_is_no_full_commit_id_of_the_history_is_not_compared() {
    let store = Store::new();
    run_git(store.repo.path(), &["checkout", "-q", "-b", "side"]);
    store.write("side.txt", b"side\n");
    let aside = store.commit("side");
    run_git(store.repo.path(), &["checkout", "-q", "main"]);
    let enrolled = host(&[&store.owner]);
    let unknown = "1".repeat(40);
    for revision in [
        "HEAD",
        "main",
        "--output=x",
        &store.base[..12],
        &unknown,
        &aside,
    ] {
        for (finding, holds) in [("pass", &[][..]), ("fail", &[ID][..])] {
            store.pair("a", &attestation(revision, ID, finding));
            store.commit("owner: record");
            let read = store.read(Some(&enrolled));
            let (found, held) = only(&read);
            admitted_by(found);
            assert_eq!(found.material_current, [None], "{revision}");
            assert_eq!(held, holds, "{revision} {finding}");
        }
    }
}

#[trace("FR-116-AC-34")]
#[test]
fn a_failure_that_cannot_be_judged_holds_its_target_and_a_pass_does_not() {
    for (finding, holds) in [("fail", &[ID][..]), ("pass", &[][..])] {
        let store = Store::new();
        let bytes = store.found(finding).to_string().into_bytes();
        let response = respond_with(&store.owner, &file("a"), &bytes, |fields| {
            fields.expires_at = Some(NOW + 60);
        });
        store.write(&file("a"), &bytes);
        store.write(&beside("a"), &response);
        store.commit("record");
        let mut without_tool = trust(&[&store.owner]);
        without_tool.tool = ssh_keygen(None);
        let mut later = trust(&[&store.owner]);
        later.clock = Box::new(At(NOW + 3600));
        let hosts = [
            ("no option", None),
            ("no enrollment", Some(host(&[]))),
            ("no tool", Some(SignedResponses::new(without_tool).unwrap())),
            ("expired", Some(SignedResponses::new(later).unwrap())),
        ];
        for (case, responses) in &hosts {
            let read = store.read(responses.as_ref());
            let (found, held) = only(&read);
            assert!(
                !matches!(found.signed.signer, Signer::Admitted { .. }),
                "{case}"
            );
            assert_eq!(held, holds, "{case} {finding}");
        }
        let read = store.read(Some(&host(&[&store.owner])));
        admitted_by(only(&read).0);
        assert!(read.held.is_empty(), "the qualifier judges it itself");

        // The audit reads the same store and does not stop.
        let head = run_git(store.repo.path(), &["rev-parse", "HEAD"]);
        let path = store.repo.path().to_str().unwrap();
        let tools = verifier(store.tools.path(), store.repo.path());
        let audited = inspections(path, Some(&tools), Some(&head)).unwrap();
        assert_eq!(audited.len(), 1);
        assert_eq!(records_on_disk(path).unwrap().0.len(), 1);
    }
}

#[trace("FR-116-AC-34", "FR-116-AC-30")]
#[test]
fn a_rejected_failure_or_one_about_other_material_holds_nothing() {
    let store = Store::new();
    store.pair("a", &store.found("fail"));
    store.commit("record");
    let read = store.read(Some(&host(&[&person(OWNER)])));
    let (found, held) = only(&read);
    assert!(matches!(found.signed.signer, Signer::Rejected(_)));
    assert!(held.is_empty(), "a stranger signed it");

    assert_eq!(only(&store.read(None)).1, [ID]);
    store.write("ci.yml", b"after\n");
    store.commit("change the material");
    assert!(only(&store.read(None)).1.is_empty());
}

#[trace("FR-116-AC-34")]
#[test]
fn a_squash_merge_that_drops_the_signed_revision_brings_no_older_pass_back() {
    for (finding, holds) in [("fail", &[ID][..]), ("pass", &[][..])] {
        let store = Store::new();
        store.pair("older", &store.found("pass"));
        store.commit("older pass");
        run_git(store.repo.path(), &["checkout", "-q", "-b", "work"]);
        store.write("work.txt", b"work\n");
        let revision = store.commit("work");
        store.pair("newer", &attestation(&revision, ID, finding));
        store.commit("record");
        run_git(store.repo.path(), &["checkout", "-q", "main"]);
        run_git(store.repo.path(), &["merge", "-q", "--squash", "work"]);
        store.commit("squashed");

        let target = store.clone_to("clone", &["--single-branch", "--branch", "main"]);
        let read = read(&target, store.tools.path(), Some(&host(&[&store.owner]))).unwrap();
        let compared: Vec<_> = read
            .admitted
            .iter()
            .map(|found| (found.signed.file.clone(), found.material_current.clone()))
            .collect();
        assert_eq!(
            compared,
            [
                (file("newer"), vec![None]),
                (file("older"), vec![Some(true)])
            ]
        );
        let held: Vec<_> = read.held.iter().map(|held| &held.target.id).collect();
        assert_eq!(held, holds, "{finding}");
    }
}

#[trace("FR-116-AC-34")]
#[test]
fn a_shallow_clone_admits_nobody_and_still_shows_a_failure() {
    for (finding, holds) in [("fail", &[ID][..]), ("pass", &[][..])] {
        let store = Store::new();
        store.pair("a", &store.found(finding));
        store.commit("record");
        let target = store.clone_to("shallow", &["--depth", "1"]);
        let read = read(&target, store.tools.path(), Some(&host(&[&store.owner]))).unwrap();
        let (found, held) = only(&read);
        let Signer::Unavailable(reason) = &found.signed.signer else {
            panic!("{found:?}");
        };
        assert!(reason.contains("whole history"), "{reason}");
        assert_eq!(held, holds);
    }
}

#[trace("FR-116-AC-35")]
#[test]
fn a_response_missing_or_edited_in_the_checkout_refuses_the_read() {
    let store = Store::new();
    store.pair("a", &store.found("fail"));
    store.commit("record");
    store.write(&beside("a"), b"{}");
    for case in ["edited", "missing"] {
        // Without any enrollment too: the read must not lose the failure.
        for responses in [None, Some(host(&[&store.owner]))] {
            let error = store.try_read(responses.as_ref()).err().expect(case);
            assert!(
                error.contains("a.json.signet is committed at HEAD but missing or edited"),
                "{case}: {error}"
            );
        }
        let _ = fs::remove_file(store.repo.path().join(beside("a")));
    }
}

#[trace("FR-116-AC-35", "FR-116-AC-21")]
#[test]
fn an_unsigned_commit_cannot_remove_or_rewrite_either_file_of_an_approved_pair() {
    let changes: [(&str, &dyn Fn(&Store)); 5] = [
        ("both", &|store| {
            store.remove(&file("a"));
            store.remove(&beside("a"));
        }),
        ("the record", &|store| store.remove(&file("a"))),
        ("the response", &|store| store.remove(&beside("a"))),
        ("the record rewritten", &|store| {
            store.write(&file("a"), store.found("pass").to_string().as_bytes());
        }),
        ("both rewritten", &|store| {
            store.pair("a", &store.found("pass"));
        }),
    ];
    for (case, change) in changes {
        let store = Store::new();
        let (record, response) = store.pair("a", &store.found("fail"));
        store.commit("record");
        change(&store);
        let removed = store.commit("tidy");
        let error = store.refusal();
        assert!(
            error.contains(&format!("a.json: commit {removed} removed or rewrote")),
            "{case}: {error}"
        );

        store.write(&file("a"), &record);
        store.write(&beside("a"), &response);
        store.commit("owner: restore");
        admitted_by(only(&store.read(Some(&host(&[&store.owner])))).0);

        change(&store);
        store.commit("owner: withdraw");
        store.read(Some(&host(&[&store.owner])));
    }
}

/// Each later commit on its own removes a file that then stood alone.
#[trace("FR-116-AC-35")]
#[test]
fn a_pair_removed_in_steps_is_still_removed() {
    let store = Store::new();
    let (record, response) = store.pair("a", &store.found("fail"));
    store.commit("record");
    store.remove(&beside("a"));
    store.commit("drop the response");
    store.remove(&file("a"));
    store.commit("drop the record");
    assert!(store.refusal().contains("removed or rewrote"));
    store.write(&file("a"), &record);
    store.commit("add the record");
    store.remove(&file("a"));
    store.write(&beside("a"), &response);
    store.commit("change it for the response");
    store.remove(&beside("a"));
    store.commit("drop the response again");
    assert!(store.refusal().contains("removed or rewrote"));
}

#[trace("FR-116-AC-35")]
#[test]
fn a_pair_past_its_expiry_is_still_an_approved_one() {
    let store = Store::new();
    let bytes = store.found("fail").to_string().into_bytes();
    let response = respond_with(&store.owner, &file("a"), &bytes, |fields| {
        fields.issued_at = NOW - 6000;
        fields.expires_at = Some(NOW - 3600);
    });
    store.write(&file("a"), &bytes);
    store.write(&beside("a"), &response);
    store.commit("record");
    store.remove(&file("a"));
    store.commit("tidy");
    assert!(store.refusal().contains("removed or rewrote"));
}

#[trace("FR-116-AC-35")]
#[test]
fn a_pair_that_is_not_approved_can_be_removed_and_one_that_cannot_be_judged_holds() {
    let store = Store::new();
    store.pair("a", &store.found("fail"));
    store.commit("plant");
    store.remove(&file("a"));
    store.remove(&beside("a"));
    let removed = store.commit("tidy");

    // Somebody whom this host does not know signed it.
    let stranger = store.read(Some(&host(&[&person(OWNER)])));
    assert!(stranger.admitted.is_empty() && stranger.held.is_empty());

    // Nobody can say who signed it.
    let unknown = store.read(None);
    assert!(unknown.admitted.is_empty());
    assert_eq!(unknown.held.len(), 1);
    assert_eq!(unknown.held[0].target.id, ID);
    assert_eq!(unknown.held[0].file, file("a"));
    let reason = &unknown.held[0].reason;
    assert!(
        reason.contains(&format!("commit {removed} removed it")),
        "{reason}"
    );

    // A pass that cannot be judged holds nothing.
    let store = Store::new();
    store.pair("a", &store.found("pass"));
    store.commit("record");
    store.remove(&file("a"));
    store.commit("tidy");
    assert!(store.read(None).held.is_empty());
}

#[trace("FR-116-AC-2")]
#[test]
fn a_signed_attestation_states_exactly_one_target() {
    let store = Store::new();
    let mut record = store.found("pass");
    let target = record["targets"][0].clone();
    for targets in [json!([]), json!([target, target])] {
        record["targets"] = targets;
        store.write(&file("a"), record.to_string().as_bytes());
        store.commit("record");
        let error = store.refusal();
        assert!(error.contains("needs exactly one target"), "{error}");
    }
}
