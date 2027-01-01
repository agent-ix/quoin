// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Accessless Runtime source permission exchanges and retained receipt checks for FR-312.

use std::thread::{self, JoinHandle};

use ix_factory_contracts::{
    identity::{QualifiedRef, SubjectRevision},
    permission::{PermissionScope, SourcePermissionKey, canonical_members},
    scope::OriginalEvidence,
};
use ix_trace_rs::trace;

use super::*;

fn reference(id: &str) -> QualifiedRef {
    QualifiedRef {
        kind: "lab".into(),
        issuer: "permission.test".into(),
        issued_id: id.into(),
    }
}

fn revision(id: &str) -> SubjectRevision {
    SubjectRevision {
        subject: reference(id),
        revision: "2".into(),
    }
}

fn evidence(id: &str) -> OriginalEvidence {
    OriginalEvidence {
        source: revision(id),
        bytes: vec![0, 255, 127],
    }
}

fn request() -> PendSourcePermissionDomain {
    PendSourcePermissionDomain {
        operation: reference("original-invalidation"),
        domain: SourcePermissionDomain {
            native_authority: reference("runtime"),
            tenant: reference("tenant"),
            source_authority: revision("quoin"),
            participant: reference("m70"),
            participant_epoch: "replacement".into(),
            domain: revision("plan-family"),
            membership_rule: revision("whole-source"),
            source: revision("plan"),
            scope: evidence("scope"),
        },
        invalidation: evidence("invalidation"),
        causal_input: evidence("cause"),
        previous_owner_revision: "2".into(),
        reason: "withdrawal".into(),
    }
}

fn member(domain: &SourcePermissionDomain) -> SourcePermissionKey {
    SourcePermissionKey {
        participant: domain.participant.clone(),
        participant_epoch: domain.participant_epoch.clone(),
        source: domain.source.clone(),
        guard: revision("method"),
        scope: PermissionScope {
            native_authority: domain.native_authority.clone(),
            tenant: domain.tenant.clone(),
            case: revision("case"),
            assignment: revision("assignment"),
            assignment_epoch: "2".into(),
            native_generation: reference("generation"),
            first_e160: reference("first"),
            intent: reference("effect-intent"),
            admission: reference("admission"),
            transition: revision("transition"),
        },
    }
}

pub(in crate::runtime::assurance_depth) fn original(
    request: &PendSourcePermissionDomain,
) -> OriginalGroupPermissionDisposition {
    let coordinate = |kind: &str| SubjectRevision {
        subject: QualifiedRef {
            kind: kind.into(),
            issuer: request.domain.native_authority.issuer.clone(),
            issued_id: format!(
                "lab:{}:{}",
                request.domain.native_authority.issued_id, request.domain.tenant.issued_id
            ),
        },
        revision: "17".into(),
    };
    OriginalGroupPermissionDisposition {
        operation: request.operation.clone(),
        request_bytes: codec::encode(request).unwrap(),
        domain: request.domain.clone(),
        members: Vec::new(),
        fence: OriginalEvidence {
            source: coordinate("native_source_permission_fence"),
            bytes: vec![17, 0, 255],
        },
        native_commit: coordinate("native_permission_snapshot"),
        audit: OriginalEvidence {
            source: coordinate("native_permission_audit"),
            bytes: vec![255, 0, 17],
        },
    }
}

fn readback(request: &PendSourcePermissionDomain) -> Vec<u8> {
    codec::encode(&ReadOriginalGroupPermissionDisposition {
        operation: request.operation.clone(),
        domain: request.domain.clone(),
    })
    .unwrap()
}

fn header(status: u8, length: usize) -> Vec<u8> {
    let mut bytes = vec![status];
    bytes.extend_from_slice(&u32::try_from(length).unwrap().to_be_bytes());
    bytes
}

pub(in crate::runtime::assurance_depth) fn frame(status: u8, body: &[u8]) -> Vec<u8> {
    let mut bytes = header(status, body.len());
    bytes.extend_from_slice(body);
    bytes
}

pub(in crate::runtime::assurance_depth) fn error_frame(code: ErrorCode) -> Vec<u8> {
    let bytes = serde_json::to_vec(&ContractError::new(code, "synthetic owner result")).unwrap();
    frame(1, &bytes)
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn owner(
    committed: &OriginalGroupPermissionDisposition,
) -> impl Fn(
    &ReadOriginalGroupPermissionDisposition,
    Instant,
) -> Result<OriginalGroupPermissionDisposition, ContractError>
+ '_ {
    move |query, cutoff| {
        assert_eq!(query.operation, committed.operation);
        assert_eq!(query.domain, committed.domain);
        assert!(cutoff > Instant::now());
        Ok(committed.clone())
    }
}

fn unexpected_custody(
    _: &ReadOriginalGroupPermissionDisposition,
    _: Instant,
) -> Result<OriginalGroupPermissionDisposition, ContractError> {
    panic!("invalid or absent frame has no original custody to check")
}

fn require_original(
    mut open: impl FnMut(Instant) -> Result<UnixStream, ContractError>,
    custody: impl Fn(
        &ReadOriginalGroupPermissionDisposition,
        Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>,
    cutoff: Instant,
    enrolled: &SourcePermissionDomain,
    request: &PendSourcePermissionDomain,
    canonical: &[u8],
) -> Result<OriginalGroupPermissionDisposition, ContractError> {
    let mut connect = |domain: &SourcePermissionDomain, deadline| {
        assert_eq!(domain, enrolled);
        assert_eq!(deadline, cutoff);
        open(deadline)
    };
    match read_original(&mut connect, &custody, cutoff, enrolled, request, canonical)? {
        Lookup::Found(original) => Ok(*original),
        Lookup::Absent(absent) => pend_absent(absent, connect, custody),
    }
}

fn scripted(selector: u8, request: &[u8], reply: Vec<u8>) -> (UnixStream, JoinHandle<()>) {
    let expected = frame(selector, request);
    let (client, mut peer) = UnixStream::pair().expect("synthetic permission peer");
    let worker = thread::spawn(move || {
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut actual = vec![0; expected.len()];
        peer.read_exact(&mut actual)
            .expect("complete request frame");
        assert_eq!(actual, expected);
        peer.write_all(&reply).expect("write synthetic response");
    });
    (client, worker)
}

#[test]
#[trace("FR-312-AC-6")]
fn original_lookup_preserves_old_and_replacement_members_without_a_pend() {
    let request = request();
    let mut original = original(&request);
    let current = member(&request.domain);
    let mut earlier = current.clone();
    earlier.participant = reference("old-participant");
    earlier.participant_epoch = "old-epoch".into();
    earlier.source.revision = "1".into();
    original.members = canonical_members(&[current, earlier]).unwrap();
    let reply = frame(0, &codec::encode(&original).unwrap());
    let (socket, worker) = scripted(2, &readback(&request), reply);
    let mut socket = Some(socket);
    let cutoff = deadline();
    let returned = require_original(
        |passed| {
            assert_eq!(passed, cutoff);
            Ok(socket.take().expect("one lookup"))
        },
        owner(&original),
        cutoff,
        &request.domain,
        &request,
        &original.request_bytes,
    );
    worker.join().unwrap();
    assert_eq!(returned.unwrap(), original);
}

#[test]
#[trace("FR-312-AC-6")]
fn closed_no_record_lookup_allows_one_fresh_pend_with_an_empty_family_fence() {
    let request = request();
    let original = original(&request);
    let (read, reader) = scripted(2, &readback(&request), error_frame(ErrorCode::NoRecord));
    let (pend, writer) = scripted(
        1,
        &original.request_bytes,
        frame(0, &codec::encode(&original).unwrap()),
    );
    let cutoff = deadline();
    let mut sockets = [read, pend].into_iter();
    let returned = require_original(
        |passed| {
            assert_eq!(passed, cutoff);
            Ok(sockets.next().expect("one lookup and one pend"))
        },
        owner(&original),
        cutoff,
        &request.domain,
        &request,
        &original.request_bytes,
    );
    reader.join().unwrap();
    writer.join().unwrap();
    assert_eq!(returned.unwrap(), original);
    assert!(sockets.next().is_none());
}

#[test]
#[trace("FR-312-AC-6")]
fn failed_pend_open_holds_after_one_lookup_and_one_open_attempt() {
    let request = request();
    let canonical = codec::encode(&request).unwrap();
    let (read, reader) = scripted(2, &readback(&request), error_frame(ErrorCode::NoRecord));
    let cutoff = deadline();
    let mut read = Some(read);
    let mut calls = 0;
    let result = require_original(
        |passed| {
            assert_eq!(passed, cutoff);
            calls += 1;
            read.take().ok_or_else(unavailable)
        },
        unexpected_custody,
        cutoff,
        &request.domain,
        &request,
        &canonical,
    );
    reader.join().unwrap();
    assert_eq!(result.unwrap_err().code, ErrorCode::Unavailable);
    assert_eq!(calls, 2);
}

#[test]
#[trace("FR-312-AC-6")]
fn a_connector_error_cannot_authorize_a_pend() {
    let request = request();
    let canonical = codec::encode(&request).unwrap();
    let mut calls = 0;
    let result = require_original(
        |_| {
            calls += 1;
            Err(ContractError::new(
                ErrorCode::NoRecord,
                "connector did not open",
            ))
        },
        unexpected_custody,
        deadline(),
        &request.domain,
        &request,
        &canonical,
    );
    assert_eq!(result.unwrap_err().code, ErrorCode::NoRecord);
    assert_eq!(calls, 1);
}

#[test]
#[trace("FR-312-AC-6")]
fn lost_pend_reply_holds_and_the_next_attempt_recovers_by_read_only() {
    let request = request();
    let original = original(&request);
    let reply = frame(0, &codec::encode(&original).unwrap());
    let (read, reader) = scripted(2, &readback(&request), error_frame(ErrorCode::NoRecord));
    let (pend, writer) = scripted(1, &original.request_bytes, reply[..6].to_vec());
    let mut sockets = [read, pend].into_iter();
    let result = require_original(
        |_| Ok(sockets.next().expect("no retry after the truncated reply")),
        unexpected_custody,
        deadline(),
        &request.domain,
        &request,
        &original.request_bytes,
    );
    reader.join().unwrap();
    writer.join().unwrap();
    assert_eq!(result.unwrap_err().code, ErrorCode::Unavailable);
    assert!(sockets.next().is_none());

    let (read, reader) = scripted(2, &readback(&request), reply);
    let mut read = Some(read);
    let result = require_original(
        |_| Ok(read.take().expect("only the recovery lookup")),
        owner(&original),
        deadline(),
        &request.domain,
        &request,
        &original.request_bytes,
    );
    reader.join().unwrap();
    assert_eq!(result.unwrap(), original);
}

#[test]
#[trace("FR-312-AC-6")]
fn malformed_or_unsupported_readback_holds_without_pend() {
    let request = request();
    let original = original(&request);
    let bytes = codec::encode(&original).unwrap();
    let noncanonical_success = [&b" "[..], bytes.as_slice()].concat();
    let noncanonical_missing = br#"{ "code":"no_record","message":"absent","context":{} }"#;
    let unknown_error_field =
        br#"{"code":"no_record","message":"absent","context":{},"extra":true}"#;
    for (reply, code) in [
        (vec![3], ErrorCode::Unreadable),
        (header(0, 0), ErrorCode::Unreadable),
        (
            header(0, codec::MAX_GROUP_RESPONSE_BYTES + 1),
            ErrorCode::Unreadable,
        ),
        (header(1, 16_385), ErrorCode::Unreadable),
        (frame(0, &noncanonical_success), ErrorCode::Unreadable),
        (
            frame(0, br#"{"version":2,"record":{}}"#),
            ErrorCode::UnsupportedVersion,
        ),
        (frame(1, noncanonical_missing), ErrorCode::Unreadable),
        (frame(1, unknown_error_field), ErrorCode::Unreadable),
        (
            error_frame(ErrorCode::UnsupportedBoundary),
            ErrorCode::UnsupportedBoundary,
        ),
        (error_frame(ErrorCode::Unavailable), ErrorCode::Unavailable),
        (
            error_frame(ErrorCode::Unauthorized),
            ErrorCode::Unauthorized,
        ),
    ] {
        let (read, reader) = scripted(2, &readback(&request), reply);
        let mut read = Some(read);
        let returned = require_original(
            |_| Ok(read.take().expect("held reply cannot trigger a pend")),
            unexpected_custody,
            deadline(),
            &request.domain,
            &request,
            &original.request_bytes,
        );
        reader.join().unwrap();
        assert_eq!(returned.unwrap_err().code, code);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn absolute_deadline_refuses_an_expired_attempt_and_a_stalled_frame() {
    let request = request();
    let canonical = codec::encode(&request).unwrap();
    let result = require_original(
        |_| panic!("expired attempt cannot open a channel"),
        unexpected_custody,
        Instant::now(),
        &request.domain,
        &request,
        &canonical,
    );
    assert_eq!(result.unwrap_err().code, ErrorCode::Unavailable);

    let (client, mut peer) = UnixStream::pair().unwrap();
    peer.write_all(&header(0, 2)).unwrap();
    peer.write_all(b"{").unwrap();
    let mut client = Some(client);
    let result = require_original(
        |_| Ok(client.take().expect("only the stalled lookup")),
        unexpected_custody,
        Instant::now() + Duration::from_millis(300),
        &request.domain,
        &request,
        &canonical,
    );
    assert_eq!(result.unwrap_err().code, ErrorCode::Unavailable);
    assert!(client.is_none());
}

#[test]
#[trace("FR-312-AC-6")]
fn enrolled_domain_and_canonical_bytes_are_checked_before_open() {
    let request = request();
    let canonical = codec::encode(&request).unwrap();
    let mut wrong_domain = request.domain.clone();
    wrong_domain.participant_epoch = "another-epoch".into();
    for (domain, bytes) in [
        (&wrong_domain, canonical.as_slice()),
        (&request.domain, b"{}".as_slice()),
    ] {
        let result = require_original(
            |_| panic!("a mismatched request cannot open a channel"),
            unexpected_custody,
            deadline(),
            domain,
            &request,
            bytes,
        );
        assert_eq!(result.unwrap_err().code, ErrorCode::MismatchedPins);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn canonical_reply_for_a_different_request_cannot_trigger_a_pend() {
    let request = request();
    let canonical = codec::encode(&request).unwrap();
    let mut other_operation = request.clone();
    other_operation.operation = reference("other-operation");
    let mut other_bytes = request.clone();
    other_bytes.reason = "other-reason".into();
    let mut other_domain = request.clone();
    other_domain.domain.source_authority.revision = "foreign".into();
    for other in [other_operation, other_bytes, other_domain] {
        let reply = frame(0, &codec::encode(&original(&other)).unwrap());
        let (read, reader) = scripted(2, &readback(&request), reply);
        let mut read = Some(read);
        let result = require_original(
            |_| Ok(read.take().expect("mismatch cannot trigger a pend")),
            unexpected_custody,
            deadline(),
            &request.domain,
            &request,
            &canonical,
        );
        reader.join().unwrap();
        assert_eq!(result.unwrap_err().code, ErrorCode::MismatchedPins);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn retained_receipt_refuses_foreign_and_duplicate_members() {
    let request = request();
    let mut original = original(&request);
    let member = member(&request.domain);
    original.members = vec![member.clone()];
    let committed = original.clone();
    let check = |original: &OriginalGroupPermissionDisposition| {
        check_original(
            owner(&committed),
            deadline(),
            &request.domain,
            &request,
            &committed.request_bytes,
            original,
        )
    };
    check(&original).unwrap();

    let mut foreign_source = member.clone();
    foreign_source.source.subject = reference("unrelated-plan");
    original.members = vec![foreign_source];
    assert_eq!(
        check(&original).unwrap_err().code,
        ErrorCode::MismatchedPins
    );

    let mut foreign_tenant = member.clone();
    foreign_tenant.scope.tenant = reference("other-tenant");
    original.members = vec![foreign_tenant];
    assert_eq!(check(&original).unwrap_err().code, ErrorCode::InvalidInput);

    let mut foreign_authority = member.clone();
    foreign_authority.scope.native_authority = reference("other-runtime");
    original.members = vec![foreign_authority];
    assert_eq!(check(&original).unwrap_err().code, ErrorCode::InvalidInput);

    original.members = vec![member.clone(), member];
    assert_eq!(check(&original).unwrap_err().code, ErrorCode::InvalidInput);
}

#[test]
#[trace("FR-312-AC-6")]
fn retained_receipt_requires_one_positive_native_coordinate_across_proofs() {
    let request = request();
    let original = original(&request);
    let committed = original.clone();
    let check = |original: &OriginalGroupPermissionDisposition| {
        check_original(
            owner(&committed),
            deadline(),
            &request.domain,
            &request,
            &committed.request_bytes,
            original,
        )
    };
    check(&original).unwrap();

    let mut wrong_kind = original.clone();
    wrong_kind.fence.source.subject.kind = "different-fence".into();
    let mut wrong_issuer = original.clone();
    wrong_issuer.audit.source.subject.issuer = "another-authority".into();
    let mut wrong_instance = original.clone();
    wrong_instance.audit.source.subject.issued_id = "another-native-instance".into();
    let mut wrong_sequence = original.clone();
    wrong_sequence.fence.source.revision = "18".into();
    let mut zero = original;
    zero.native_commit.revision = "0".into();
    zero.fence.source.revision = "0".into();
    zero.audit.source.revision = "0".into();
    for invalid in [
        wrong_kind,
        wrong_issuer,
        wrong_instance,
        wrong_sequence,
        zero,
    ] {
        assert_eq!(check(&invalid).unwrap_err().code, ErrorCode::MismatchedPins);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn same_issuer_substitutions_fail_live_and_retained_custody_checks() {
    let request = request();
    let committed = original(&request);

    // Each candidate passes the shared structural codec and retains the same issuer.
    let mut foreign_namespace = committed.clone();
    foreign_namespace.native_commit.subject.issued_id = "lab:runtime:other-tenant".into();
    foreign_namespace.fence.source.subject.issued_id = "lab:runtime:other-tenant".into();
    foreign_namespace.audit.source.subject.issued_id = "lab:runtime:other-tenant".into();
    let mut foreign_audit = committed.clone();
    foreign_audit.audit.bytes = b"different original audit".to_vec();
    let mut foreign_fence = committed.clone();
    foreign_fence.fence.bytes = b"different empty family fence".to_vec();
    let mut foreign_family = committed.clone();
    foreign_family.members.push(member(&request.domain));
    for candidate in [
        foreign_namespace,
        foreign_audit,
        foreign_fence,
        foreign_family,
    ] {
        let reply = frame(0, &codec::encode(&candidate).unwrap());
        let (socket, peer) = scripted(2, &readback(&request), reply);
        let mut socket = Some(socket);
        let live = require_original(
            |_| {
                Ok(socket
                    .take()
                    .expect("substitution must hold after the lookup"))
            },
            owner(&committed),
            deadline(),
            &request.domain,
            &request,
            &committed.request_bytes,
        );
        peer.join().unwrap();
        assert_eq!(live.unwrap_err().code, ErrorCode::MismatchedPins);
        let retained = check_original(
            owner(&committed),
            deadline(),
            &request.domain,
            &request,
            &committed.request_bytes,
            &candidate,
        );
        assert_eq!(retained.unwrap_err().code, ErrorCode::MismatchedPins);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn successful_wire_frame_with_missing_owner_custody_holds_without_a_pend() {
    let request = request();
    let candidate = original(&request);
    let reply = frame(0, &codec::encode(&candidate).unwrap());
    for code in [ErrorCode::UnsupportedBoundary, ErrorCode::NoRecord] {
        let (socket, peer) = scripted(2, &readback(&request), reply.clone());
        let mut socket = Some(socket);
        let custody = |_: &ReadOriginalGroupPermissionDisposition, _| {
            Err(ContractError::new(code, "qualified custody unavailable"))
        };
        let live = require_original(
            |_| {
                Ok(socket
                    .take()
                    .expect("missing custody must hold after the lookup"))
            },
            custody,
            deadline(),
            &request.domain,
            &request,
            &candidate.request_bytes,
        );
        peer.join().unwrap();
        assert_eq!(live.unwrap_err().code, code);
        let retained = check_original(
            custody,
            deadline(),
            &request.domain,
            &request,
            &candidate.request_bytes,
            &candidate,
        );
        assert_eq!(retained.unwrap_err().code, code);
    }
}

#[test]
#[trace("FR-312-AC-6")]
fn pend_acknowledgement_must_match_the_committed_empty_family_fence() {
    let request = request();
    let committed = original(&request);
    let mut substituted = committed.clone();
    substituted.fence.bytes = b"another operation's fence".to_vec();
    let reply = frame(0, &codec::encode(&substituted).unwrap());
    let (read, reader) = scripted(2, &readback(&request), error_frame(ErrorCode::NoRecord));
    let (pend, writer) = scripted(1, &committed.request_bytes, reply);
    let mut sockets = [read, pend].into_iter();
    let result = require_original(
        |_| {
            Ok(sockets
                .next()
                .expect("mismatched acknowledgement cannot trigger a retry"))
        },
        owner(&committed),
        deadline(),
        &request.domain,
        &request,
        &committed.request_bytes,
    );
    reader.join().unwrap();
    writer.join().unwrap();
    assert_eq!(result.unwrap_err().code, ErrorCode::MismatchedPins);
    assert!(sockets.next().is_none());
}
