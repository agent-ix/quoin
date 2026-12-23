// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_signet::statement::{Purpose, digest};
use ix_trace_rs::trace;
use quoin_evidence::qualify::manual::Signer;
use serde_json::{Value, json};

use super::fixture::{
    At, NOW, OWNER, Person, REPOSITORY, attestation, host, person, respond, respond_with,
    target_of, trust,
};
use super::{Evaluation, Expected, SignedResponses, Trust, ssh_keygen};

const FILE: &str = "spec/evidence/inspections/a.json";

fn record(finding: &str) -> Vec<u8> {
    attestation(&"1".repeat(40), "FR-1-AC-1", finding)
        .to_string()
        .into_bytes()
}

fn judge(host: &SignedResponses, bytes: &[u8], response: &[u8]) -> Evaluation {
    host.evaluate(FILE, bytes, &target_of(bytes), response)
}

fn with(person: &Person, change: impl FnOnce(&mut Trust)) -> SignedResponses {
    let mut trust = trust(&[person]);
    change(&mut trust);
    SignedResponses::new(trust).unwrap()
}

#[track_caller]
fn assert_rejected(found: &Evaluation, words: &str) {
    let Evaluation::Rejected(reason) = found else {
        panic!("{words}: {found:?}");
    };
    assert!(reason.contains(words), "{words}: {reason}");
    assert!(matches!(found.signer(), Signer::Rejected(_)));
}

#[track_caller]
fn assert_unevaluated(found: &Evaluation, words: &str) {
    let Evaluation::Unevaluated(reason) = found else {
        panic!("{words}: {found:?}");
    };
    assert!(reason.contains(words), "{words}: {reason}");
    assert!(matches!(found.signer(), Signer::Unavailable(_)));
}

#[trace("FR-116-AC-29")]
#[test]
fn an_enrolled_and_trusted_signer_is_admitted_and_the_reference_names_what_was_checked() {
    let owner = person(OWNER);
    let bytes = record("pass");
    let response = respond(&owner, FILE, &bytes);
    assert_eq!(
        judge(&host(&[&owner]), &bytes, &response).signer(),
        Signer::Admitted {
            actor: OWNER.to_owned(),
            admission_ref: format!(
                "signed-response:{}:key:{}:mode:software",
                digest(&response),
                owner.signer.fingerprint()
            ),
        }
    );
}

#[trace("FR-116-AC-29")]
#[test]
fn both_keys_of_one_person_are_admitted_and_a_repeated_enrollment_is_refused() {
    let (old, new) = (person(OWNER), person(OWNER));
    let host = host(&[&old, &new]);
    let bytes = record("pass");
    for key in [&old, &new] {
        let found = judge(&host, &bytes, &respond(key, FILE, &bytes));
        assert!(matches!(found, Evaluation::Admitted { .. }), "{found:?}");
    }
    let error = SignedResponses::new(trust(&[&old, &old]))
        .err()
        .expect("nothing says which one applies");
    assert!(error.contains("repeats the principal and key"), "{error}");
}

#[trace("FR-116-AC-30")]
#[test]
fn a_malformed_or_altered_response_admits_nobody() {
    let owner = person(OWNER);
    let host = host(&[&owner]);
    let bytes = record("pass");
    let response = respond(&owner, FILE, &bytes);
    for malformed in [&b""[..], b"{", b"{}", &response[..response.len() / 2]] {
        assert_rejected(
            &judge(&host, &bytes, malformed),
            "a.json.signet is not a Signet response",
        );
    }
    let altered = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_slice(&response).unwrap();
        change(&mut value);
        judge(&host, &bytes, value.to_string().as_bytes())
    };
    // The signature of another statement, and a statement changed after it was
    // signed.
    let other: Value = serde_json::from_slice(&respond(&owner, FILE, &record("fail"))).unwrap();
    assert_rejected(
        &altered(&|value| value["signatures"] = other["signatures"].clone()),
        "the response is refused",
    );
    let found = altered(&|value| {
        value["request"]["statement"]["issued_at"] = json!(NOW - 1);
    });
    assert!(matches!(found, Evaluation::Rejected(_)), "{found:?}");
}

#[trace("FR-116-AC-30")]
#[test]
fn a_key_counts_only_when_it_is_enrolled_and_trusted_for_this_purpose() {
    let (owner, stranger) = (person(OWNER), person(OWNER));
    let bytes = record("pass");
    let response = respond(&stranger, FILE, &bytes);
    assert_rejected(
        &judge(&host(&[&owner]), &bytes, &response),
        "the signer is not enrolled",
    );
    let line = stranger.signer.trusted_line("");
    assert_rejected(
        &judge(
            &with(&owner, |trust| trust.trusted_signers.extend(line.bytes())),
            &bytes,
            &response,
        ),
        "the signer is not enrolled",
    );

    let untrusted = "not in the trusted signers file";
    let trusted_as = |line: String| {
        let host = with(&stranger, |trust| trust.trusted_signers = line.into_bytes());
        judge(&host, &bytes, &response)
    };
    assert_rejected(&trusted_as(owner.signer.trusted_line("")), untrusted);
    assert_rejected(&trusted_as(String::new()), untrusted);
    assert_rejected(
        &trusted_as(stranger.signer.trusted_line("namespaces=\"git\" ")),
        untrusted,
    );
    let other_person = stranger.signer.trusted_line("");
    assert_rejected(
        &trusted_as(other_person.replace(OWNER, "other@example.invalid")),
        untrusted,
    );
    let permitted = "namespaces=\"signet.manual-attestation.v2\" ";
    let found = trusted_as(stranger.signer.trusted_line(permitted));
    assert!(matches!(found, Evaluation::Admitted { .. }), "{found:?}");
}

#[trace("FR-116-AC-30")]
#[test]
fn a_change_of_any_member_after_signing_admits_nobody() {
    let owner = person(OWNER);
    let host = host(&[&owner]);
    let signed = attestation(&"1".repeat(40), "FR-1-AC-1", "pass");
    let response = respond(&owner, FILE, signed.to_string().as_bytes());
    let changes: [(&str, Value); 13] = [
        ("/performed_revision", json!("2".repeat(40))),
        ("/targets/0/target/source", json!("t")),
        ("/targets/0/target/document", json!("e")),
        ("/targets/0/target/id", json!("FR-1-AC-2")),
        ("/targets/0/target/origin", json!("authored-row")),
        ("/targets/0/material", json!(["other.yml"])),
        ("/targets/0/questions/0/id", json!("Q2")),
        ("/targets/0/questions/0/text", json!("Really?")),
        ("/targets/0/questions/0/finding", json!("fail")),
        ("/targets/0/questions/0/note", json!("changed")),
        ("/procedure", json!("skim")),
        ("/recording_tool/version", json!("2.0")),
        ("/ci_not_applicable_reason", json!("external-material")),
    ];
    for (member, value) in changes {
        let mut changed = signed.clone();
        *changed.pointer_mut(member).unwrap() = value;
        let found = judge(&host, changed.to_string().as_bytes(), &response);
        assert!(
            matches!(found, Evaluation::Rejected(_)),
            "{member}: {found:?}"
        );
    }
    let spaced = signed.to_string() + "\n";
    assert_rejected(
        &judge(&host, spaced.as_bytes(), &response),
        "it changed after it was signed",
    );
}

#[trace("FR-116-AC-31")]
#[test]
fn a_response_for_another_purpose_repository_record_or_result_admits_nobody() {
    let owner = person(OWNER);
    let host = host(&[&owner]);
    let bytes = record("pass");
    let another = "not for this attestation and result";
    let purposes = [
        Purpose::EaApproval {
            repository: REPOSITORY.to_owned(),
            record_id: "a.json".to_owned(),
        },
        Purpose::ManualAttestation {
            criterion: "FR-1-AC-1 fail".to_owned(),
            record_id: "a.json".to_owned(),
        },
        Purpose::ManualAttestation {
            criterion: "FR-1-AC-2 pass".to_owned(),
            record_id: "a.json".to_owned(),
        },
        Purpose::ManualAttestation {
            criterion: "FR-1-AC-1 pass".to_owned(),
            record_id: "b.json".to_owned(),
        },
    ];
    for purpose in purposes {
        let response = respond_with(&owner, FILE, &bytes, |fields| fields.purpose = purpose);
        assert_rejected(&judge(&host, &bytes, &response), another);
    }
    // The answer to a single-use command, which also has a nonce and an expiry.
    let command = respond_with(&owner, FILE, &bytes, |fields| {
        fields.purpose = Purpose::CliApproval {
            command: "quoin matrix".to_owned(),
            working_directory: "/work".to_owned(),
        };
        fields.nonce = Some("0123456789abcdef0123456789abcdef".to_owned());
        fields.expires_at = Some(NOW + 60);
    });
    assert_rejected(&judge(&host, &bytes, &command), another);

    let elsewhere = respond_with(&owner, FILE, &bytes, |fields| {
        fields.audience = "quoin.inspection:agent-ix/other".to_owned();
    });
    assert_rejected(&judge(&host, &bytes, &elsewhere), "another repository");

    // The same bytes under another name are another record.
    let response = respond(&owner, FILE, &bytes);
    let copied = host.evaluate(
        "spec/evidence/inspections/b.json",
        &bytes,
        &target_of(&bytes),
        &response,
    );
    assert_rejected(&copied, another);
}

/// `FR-1 pass` failing would read `FR-1 pass fail`, as `FR-1` would with a
/// result that is not one.
#[trace("FR-116-AC-31")]
#[test]
fn an_obligation_that_the_signed_text_cannot_state_has_no_statement() {
    let owner = person(OWNER);
    let response = respond(&owner, FILE, &record("pass"));
    for id in ["FR-1 pass", "FR-1\n", "FR-\u{202e}1", ""] {
        let bytes = attestation(&"1".repeat(40), id, "pass").to_string();
        let target = target_of(bytes.as_bytes());
        let error = Expected::of(FILE, bytes.as_bytes(), &target, REPOSITORY).unwrap_err();
        assert!(error.contains("cannot state"), "{error}");
        assert_rejected(
            &judge(&host(&[&owner]), bytes.as_bytes(), &response),
            "cannot state",
        );
    }
}

#[trace("FR-116-AC-33")]
#[test]
fn only_a_stated_window_limits_when_a_response_is_read() {
    let owner = person(OWNER);
    let bytes = record("pass");
    let read_at = |clock: u64, response: &[u8]| {
        let host = with(&owner, |trust| trust.clock = Box::new(At(clock)));
        judge(&host, &bytes, response)
    };
    let endless = respond(&owner, FILE, &bytes);
    for clock in [NOW, NOW + 20 * 31_536_000] {
        let found = read_at(clock, &endless);
        assert!(matches!(found, Evaluation::Admitted { .. }), "{found:?}");
    }
    let expiring = respond_with(&owner, FILE, &bytes, |fields| {
        fields.expires_at = Some(NOW + 60);
    });
    assert!(matches!(
        read_at(NOW + 1, &expiring),
        Evaluation::Admitted { .. }
    ));
    for found in [
        read_at(NOW + 3600, &expiring),
        read_at(NOW - 3600, &endless),
    ] {
        assert_eq!(found, Evaluation::OutsideWindow);
        assert_eq!(
            found.signer(),
            Signer::Rejected("the response is outside its validity window".to_owned())
        );
    }
}

#[trace("FR-116-AC-34")]
#[test]
fn what_this_host_cannot_check_is_unevaluated_and_not_rejected() {
    let owner = person(OWNER);
    let bytes = record("pass");
    let response = respond(&owner, FILE, &bytes);
    let read = |change: &dyn Fn(&mut Trust)| judge(&with(&owner, change), &bytes, &response);
    assert_unevaluated(
        &read(&|trust| trust.repository = None),
        "--github-repository is needed",
    );
    assert_unevaluated(
        &read(&|trust| trust.enrollments.clear()),
        "no Signet signer is configured",
    );
    assert_unevaluated(
        &read(&|trust| trust.tool = ssh_keygen(None)),
        "no ssh-keygen is on PATH",
    );

    // A tool that does not know the type of the key.
    let old = tempfile::tempdir().unwrap();
    let tool = old.path().join("ssh-keygen");
    quoin_test_support::write_script(
        &tool,
        b"#!/bin/sh\necho 'unknown key type ed25519' >&2\nexit 255\n",
    )
    .unwrap();
    let search = std::env::join_paths([old.path()]).unwrap();
    assert_unevaluated(
        &read(&|trust| trust.tool = ssh_keygen(Some(&search))),
        "cannot be checked with this ssh-keygen",
    );
}

#[trace("FR-116-AC-34")]
#[test]
fn an_undecodable_enrollment_changes_only_records_that_no_other_one_matches() {
    let (owner, stranger) = (person(OWNER), person("other@example.invalid"));
    let host = with(&owner, |trust| {
        let newer = br#"{"version":99,"principal":"other@example.invalid","keys":[]}"#;
        trust
            .enrollments
            .insert(0, ("newer.json".to_owned(), newer.to_vec()));
    });
    let bytes = record("pass");
    let found = judge(&host, &bytes, &respond(&owner, FILE, &bytes));
    assert!(matches!(found, Evaluation::Admitted { .. }), "{found:?}");
    assert_unevaluated(
        &judge(&host, &bytes, &respond(&stranger, FILE, &bytes)),
        "newer.json cannot be read",
    );
}

/// A relative entry would let the repository that is read supply the tool.
#[trace("FR-116-AC-34")]
#[test]
fn the_tool_is_never_searched_in_a_relative_directory() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("ssh-keygen"), "").unwrap();
    let found = |entries: &[&std::path::Path]| {
        ssh_keygen(Some(&std::env::join_paths(entries).unwrap())).map(|tool| tool.path().to_owned())
    };
    let expected = directory.path().join("ssh-keygen").canonicalize().unwrap();
    assert_eq!(
        found(&["".as_ref(), ".".as_ref(), directory.path()]),
        Ok(expected)
    );
    let working = std::env::current_dir().unwrap();
    let up = "../".repeat(working.components().count());
    let relative = format!("{up}{}", directory.path().display());
    assert!(std::path::Path::new(&relative).join("ssh-keygen").is_file());
    assert!(found(&[relative.as_ref()]).is_err());
}
