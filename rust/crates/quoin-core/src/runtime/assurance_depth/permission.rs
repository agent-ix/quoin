// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Runtime source permission request framing and original disposition checks for FR-312.
//! The custody reader uses Runtime's protected original index for the enrolled native
//! tenant and authority. It resolves the winner's full member set, commit, audit and fence.

use std::io::{self, Read, Write};
use std::num::NonZeroU64;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use ix_factory_contracts::{
    Validate,
    codec::{self, RecordProfile},
    error::{ContractError, ErrorCode},
    permission::{
        OriginalGroupPermissionDisposition, PendSourcePermissionDomain,
        ReadOriginalGroupPermissionDisposition, SourcePermissionDomain,
    },
};
use ix_trace_rs::implements;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
pub(super) mod tests;

const PROFILE: RecordProfile = RecordProfile::PermissionGroup;
const MAX_ERROR_BYTES: usize = 16 * 1024;
const PEND_GROUP: u8 = 1;
const READ_ORIGINAL_GROUP: u8 = 2;

/// Result of reading the exact original from the enrolled Runtime deployment.
pub(super) enum Lookup<'a> {
    /// Runtime's committed custody matches the complete original disposition.
    Found(Box<OriginalGroupPermissionDisposition>),
    /// Runtime explicitly reported no original for this exact request.
    Absent(Absent<'a>),
}

/// A qualified absence tied to one exact request and one exchange deadline.
pub(super) struct Absent<'a> {
    enrolled: &'a SourcePermissionDomain,
    request: &'a PendSourcePermissionDomain,
    canonical: &'a [u8],
    deadline: Instant,
}

/// Read the original Runtime disposition through a connector pinned to one enrollment.
/// The parent authenticates the stream against that deployment within `deadline`.
/// The custody reader resolves the owner-qualified original under the same enrollment.
///
/// # Errors
/// Refuses a failed open, ambiguous exchange, bad record or unavailable custody.
#[implements("FR-312-AC-6")]
pub(super) fn read_original<'a>(
    open: impl FnOnce(&SourcePermissionDomain, Instant) -> Result<UnixStream, ContractError>,
    custody: impl FnOnce(
        &ReadOriginalGroupPermissionDisposition,
        Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>,
    deadline: Instant,
    enrolled: &'a SourcePermissionDomain,
    request: &'a PendSourcePermissionDomain,
    canonical: &'a [u8],
) -> Result<Lookup<'a>, ContractError> {
    check_request(enrolled, request, canonical)?;
    let read = codec::encode(&readback(enrolled, request))?;
    remaining(deadline).map_err(|_| unavailable())?;
    let original = match exchange(
        open(enrolled, deadline)?,
        deadline,
        READ_ORIGINAL_GROUP,
        &read,
    ) {
        Err(error) if error.code == ErrorCode::NoRecord => {
            remaining(deadline).map_err(|_| unavailable())?;
            return Ok(Lookup::Absent(Absent {
                enrolled,
                request,
                canonical,
                deadline,
            }));
        }
        result => result?,
    };
    check_binding(custody, deadline, enrolled, request, canonical, &original)?;
    Ok(Lookup::Found(Box::new(original)))
}

/// Preserve Runtime's explicit NoRecord as a one-shot absence that can be
/// consumed only after the writer renews its guarded comparison.
#[implements("FR-312-AC-6")]
pub(super) fn authoritative_absence<'a>(
    enrolled: &'a SourcePermissionDomain,
    request: &'a PendSourcePermissionDomain,
    canonical: &'a [u8],
    deadline: Instant,
) -> Result<Lookup<'a>, ContractError> {
    check_request(enrolled, request, canonical)?;
    remaining(deadline).map_err(|_| unavailable())?;
    Ok(Lookup::Absent(Absent {
        enrolled,
        request,
        canonical,
        deadline,
    }))
}

/// Submit the exact request after the parent has refreshed the guarded comparison.
/// Runtime #303 closes the lookup stream after sending `NoRecord`, so `open` must
/// authenticate a fresh stream to the same enrollment within the original deadline.
///
/// # Errors
/// Refuses a failed open, ambiguous exchange, bad record or unavailable custody.
#[implements("FR-312-AC-6")]
#[expect(
    clippy::needless_pass_by_value,
    reason = "consume explicit absence once to prevent repeated pend"
)]
pub(super) fn pend_absent(
    absent: Absent<'_>,
    open: impl FnOnce(&SourcePermissionDomain, Instant) -> Result<UnixStream, ContractError>,
    custody: impl FnOnce(
        &ReadOriginalGroupPermissionDisposition,
        Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>,
) -> Result<OriginalGroupPermissionDisposition, ContractError> {
    let Absent {
        enrolled,
        request,
        canonical,
        deadline,
    } = absent;
    remaining(deadline).map_err(|_| unavailable())?;
    let original = exchange(open(enrolled, deadline)?, deadline, PEND_GROUP, canonical)?;
    check_binding(custody, deadline, enrolled, request, canonical, &original)?;
    Ok(original)
}

/// Recheck a retained Runtime disposition against the exact enrolled request.
///
/// # Errors
/// Refuses malformed records, unavailable custody or any difference from the Runtime original.
#[implements("FR-312-AC-6")]
pub(super) fn check_original(
    custody: impl FnOnce(
        &ReadOriginalGroupPermissionDisposition,
        Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>,
    deadline: Instant,
    enrolled: &SourcePermissionDomain,
    request: &PendSourcePermissionDomain,
    canonical: &[u8],
    original: &OriginalGroupPermissionDisposition,
) -> Result<(), ContractError> {
    check_request(enrolled, request, canonical)?;
    original.validate()?;
    check_binding(custody, deadline, enrolled, request, canonical, original)
}

fn readback(
    enrolled: &SourcePermissionDomain,
    request: &PendSourcePermissionDomain,
) -> ReadOriginalGroupPermissionDisposition {
    ReadOriginalGroupPermissionDisposition {
        operation: request.operation.clone(),
        domain: enrolled.clone(),
    }
}

fn check_request(
    enrolled: &SourcePermissionDomain,
    request: &PendSourcePermissionDomain,
    canonical: &[u8],
) -> Result<(), ContractError> {
    if &request.domain != enrolled {
        return Err(mismatched(
            "permission request differs from enrolled domain",
        ));
    }
    if codec::encode(request)? != canonical {
        return Err(mismatched(
            "permission request differs from its retained bytes",
        ));
    }
    Ok(())
}

fn check_binding(
    custody: impl FnOnce(
        &ReadOriginalGroupPermissionDisposition,
        Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>,
    deadline: Instant,
    enrolled: &SourcePermissionDomain,
    request: &PendSourcePermissionDomain,
    canonical: &[u8],
    original: &OriginalGroupPermissionDisposition,
) -> Result<(), ContractError> {
    if &original.domain != enrolled
        || original.operation != request.operation
        || original.request_bytes != canonical
    {
        return Err(mismatched(
            "permission disposition differs from the original request",
        ));
    }
    // Runtime's family includes retained participants across revisions and epochs.
    if original.members.iter().any(|member| {
        member.source.subject != enrolled.source.subject
            || member.scope.native_authority != enrolled.native_authority
            || member.scope.tenant != enrolled.tenant
    }) {
        return Err(mismatched(
            "permission disposition contains a foreign source member",
        ));
    }
    let commit = &original.native_commit;
    if !commit
        .revision
        .parse::<NonZeroU64>()
        .is_ok_and(|sequence| sequence.to_string() == commit.revision)
    {
        return Err(mismatched(
            "permission disposition has an invalid native sequence",
        ));
    }
    for (coordinate, kind) in [
        (commit, "native_permission_snapshot"),
        (&original.fence.source, "native_source_permission_fence"),
        (&original.audit.source, "native_permission_audit"),
    ] {
        if coordinate.subject.kind != kind
            || coordinate.subject.issuer != enrolled.native_authority.issuer
            || coordinate.subject.issued_id != commit.subject.issued_id
            || coordinate.revision != commit.revision
        {
            return Err(mismatched(
                "permission disposition does not bind one native commit",
            ));
        }
    }
    // Runtime owns the namespace, audit and fence formats. Resolve the
    // committed original by its enrolled operation key before comparing proof bytes.
    remaining(deadline).map_err(|_| unavailable())?;
    let committed = custody(&readback(enrolled, request), deadline)?;
    if &committed != original {
        return Err(mismatched(
            "permission disposition differs from Runtime's committed custody",
        ));
    }
    remaining(deadline).map_err(|_| unavailable())?;
    Ok(())
}

fn mismatched(message: &'static str) -> ContractError {
    ContractError::new(ErrorCode::MismatchedPins, message)
}

fn unreadable(message: &'static str) -> ContractError {
    ContractError::new(ErrorCode::Unreadable, message)
}

fn unavailable() -> ContractError {
    ContractError::new(
        ErrorCode::Unavailable,
        "source permission channel unavailable",
    )
}

#[implements("FR-312-AC-6")]
fn exchange(
    stream: UnixStream,
    deadline: Instant,
    selector: u8,
    request: &[u8],
) -> Result<OriginalGroupPermissionDisposition, ContractError> {
    if request.is_empty() || request.len() > PROFILE.request_payload_limit() {
        return Err(ContractError::new(
            ErrorCode::InvalidInput,
            "invalid source permission request length",
        ));
    }
    let mut stream = TimedStream { stream, deadline };
    let length = u32::try_from(request.len()).map_err(|_| unreadable("invalid request length"))?;
    stream.write_all(&[selector]).map_err(|_| unavailable())?;
    stream
        .write_all(&length.to_be_bytes())
        .map_err(|_| unavailable())?;
    stream.write_all(request).map_err(|_| unavailable())?;

    let mut status = [0];
    stream.read_exact(&mut status).map_err(|_| unavailable())?;
    let bound = match status {
        [0] => PROFILE.response_payload_limit(),
        [1] => MAX_ERROR_BYTES,
        _ => return Err(unreadable("invalid source permission response status")),
    };
    let mut length = [0; 4];
    stream.read_exact(&mut length).map_err(|_| unavailable())?;
    let length = usize::try_from(u32::from_be_bytes(length))
        .map_err(|_| unreadable("invalid source permission response length"))?;
    if length == 0 || length > bound {
        return Err(unreadable("invalid source permission response length"));
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).map_err(|_| unavailable())?;
    remaining(deadline).map_err(|_| unavailable())?;

    if status == [1] {
        let error: ContractError = serde_json::from_slice(&bytes)
            .map_err(|_| unreadable("invalid source permission error"))?;
        if serde_json::to_vec(&error).map_err(|_| unreadable("invalid source permission error"))?
            != bytes
        {
            return Err(unreadable("noncanonical source permission error"));
        }
        return Err(error);
    }
    let original: OriginalGroupPermissionDisposition = codec::decode(&bytes)?;
    if codec::encode(&original)? != bytes {
        return Err(unreadable("noncanonical source permission disposition"));
    }
    remaining(deadline).map_err(|_| unavailable())?;
    Ok(original)
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(remaining)
}

struct TimedStream {
    stream: UnixStream,
    deadline: Instant,
}

impl Read for TimedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream
            .set_read_timeout(Some(remaining(self.deadline)?))?;
        self.stream.read(buf)
    }
}

impl Write for TimedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream
            .set_write_timeout(Some(remaining(self.deadline)?))?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}
