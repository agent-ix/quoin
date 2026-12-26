// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Signed Inspection attestations and the trust of a host, for tests. The keys
//! are throwaway software keys and the real `ssh-keygen` signs and verifies.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_signet::acceptance::ReceiverClock;
use ix_signet::openssh::OpenSsh;
use ix_signet::statement::{PROTOCOL_VERSION, Profile, Request, Statement, StatementFields};
use quoin_evidence::qualify::manual::{InspectedTarget, SignedInspection};
use quoin_test_support::signet::{SoftwareSigner, ssh_keygen};
use serde_json::{Value, json};

use super::{Expected, SignedResponses, Trust};

pub(crate) const REPOSITORY: &str = "agent-ix/quoin";
/// When the tests sign and, unless they say otherwise, read.
pub(crate) const NOW: u64 = 1_800_000_000;
pub(crate) const OWNER: &str = "owner@example.invalid";

/// A clock that stands still.
pub(crate) struct At(pub(crate) u64);

impl ReceiverClock for At {
    fn now(&self) -> ix_signet::Result<u64> {
        Ok(self.0)
    }
}

/// A person in a directory that lives as long as the key.
pub(crate) struct Person {
    pub(crate) signer: SoftwareSigner,
    _directory: tempfile::TempDir,
}

pub(crate) fn person(principal: &str) -> Person {
    let directory = tempfile::tempdir().unwrap();
    Person {
        signer: SoftwareSigner::create(directory.path(), "key", principal).unwrap(),
        _directory: directory,
    }
}

/// A host that enrolled and trusts these people.
pub(crate) fn trust(people: &[&Person]) -> Trust {
    Trust {
        enrollments: people
            .iter()
            .enumerate()
            .map(|(index, person)| {
                let file = person.signer.enrollment_file().unwrap();
                (format!("{index}.json"), file)
            })
            .collect(),
        trusted_signers: people
            .iter()
            .map(|person| person.signer.trusted_line(""))
            .collect::<String>()
            .into_bytes(),
        repository: Some(REPOSITORY.to_owned()),
        tool: Ok(OpenSsh::new(&ssh_keygen().unwrap()).unwrap()),
        clock: Box::new(At(NOW)),
    }
}

pub(crate) fn host(people: &[&Person]) -> SignedResponses {
    SignedResponses::new(trust(people)).unwrap()
}

/// An attestation of `ci.yml` for one obligation.
pub(crate) fn attestation(revision: &str, id: &str, finding: &str) -> Value {
    json!({
        "protocol": "quoin.inspection-attestation/v2",
        "performed_revision": revision,
        "targets": [{
            "target": {"source": "s", "document": "d", "id": id, "origin": "criterion"},
            "material": ["ci.yml"],
            "questions": [{"id": "Q1", "text": "?", "finding": finding, "note": ""}],
        }],
        "procedure": "read",
        "recording_tool": {"name": "recorder", "version": "1.0"},
        "ci_not_applicable_reason": "requires-human-judgement",
    })
}

pub(crate) fn target_of(bytes: &[u8]) -> InspectedTarget {
    let record: SignedInspection = serde_json::from_slice(bytes).unwrap();
    record.target().unwrap().clone()
}

/// The response of `person` to the statement for a file, after `change`.
pub(crate) fn respond_with(
    person: &Person,
    file: &str,
    bytes: &[u8],
    change: impl FnOnce(&mut StatementFields),
) -> Vec<u8> {
    let expected = Expected::of(file, bytes, &target_of(bytes), REPOSITORY).unwrap();
    let mut fields = StatementFields {
        version: PROTOCOL_VERSION,
        purpose: expected.purpose,
        audience: expected.audience,
        subject_digest: expected.subject_digest,
        principal: person.signer.enrollment().principal().to_owned(),
        signers: person.signer.enrollment().signers(),
        request_id: "test-1".to_owned(),
        nonce: None,
        issued_at: NOW,
        expires_at: None,
    };
    change(&mut fields);
    let statement = Statement::try_from(fields).unwrap();
    let request = Request::new(statement, Profile::FullV2).unwrap();
    person.signer.respond(request).unwrap()
}

pub(crate) fn respond(person: &Person, file: &str, bytes: &[u8]) -> Vec<u8> {
    respond_with(person, file, bytes, |_| {})
}
