// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Host admission of an Inspection attestation through the Signet response
//! committed beside it (FR-116, **Signed response**).
//!
//! The receiver supplies the enrollments, the trusted signers, the repository,
//! the `ssh-keygen` and the clock. The response chooses none of them.

use std::ffi::OsStr;

use ix_signet::acceptance::{ReceiverClock, SelectedPolicy, reevaluate};
use ix_signet::enrollment::PublicEnrollment;
use ix_signet::identity::ReceiverEnrollment;
use ix_signet::keys::KeyRole;
use ix_signet::openssh::OpenSsh;
use ix_signet::statement::{Purpose, Response, StatementFields, digest, validate_atom};
use ix_signet::{ErrorCode, ErrorLayer};
use ix_trace_rs::implements;
use quoin_evidence::qualify::manual::{InspectedTarget, Signer};

/// What a host without a Signet enrollment says about a signed attestation.
pub(crate) const NO_ENROLLMENT: &str = "no Signet signer is configured; supply --signet-signer";
/// What it says about an approved response whose window is closed.
pub(crate) const OUTSIDE_WINDOW: &str = "the response is outside its validity window";

/// The statement that admits one attestation file. The request command builds
/// its statement from it, and the reader compares a response with it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Expected {
    /// The obligation with its result, and the file name.
    pub(crate) purpose: Purpose,
    /// The repository the attestation belongs to.
    pub(crate) audience: String,
    /// The digest of the exact file.
    pub(crate) subject_digest: String,
}

impl Expected {
    /// The statement for `file` with `bytes`, which name `target`.
    ///
    /// # Errors
    ///
    /// When the obligation id has a character that the text shown to the signer
    /// cannot state exactly: `FR-1 pass` failing would read `FR-1 pass fail`.
    #[implements("FR-116-AC-31")]
    pub(crate) fn of(
        file: &str,
        bytes: &[u8],
        target: &InspectedTarget,
        repository: &str,
    ) -> Result<Self, String> {
        let id = &target.target.id;
        validate_atom(id).map_err(|_| {
            format!("{file} names the obligation {id:?}, which a signed text cannot state")
        })?;
        let name = file.rsplit('/').next().unwrap_or(file);
        Ok(Self {
            purpose: Purpose::ManualAttestation {
                criterion: format!("{id} {}", target.result().as_str()),
                record_id: name.to_owned(),
            },
            audience: format!("quoin.inspection:{}", repository.to_ascii_lowercase()),
            subject_digest: digest(bytes),
        })
    }
}

/// What this host found about one response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Evaluation {
    /// Approved, trusted and inside its window.
    Admitted {
        /// The enrolled principal.
        actor: String,
        /// The response, the key and the signer mode.
        admission_ref: String,
    },
    /// Approved and trusted, but its window is not open now.
    OutsideWindow,
    /// This host cannot say whether the response holds.
    Unevaluated(String),
    /// The response does not admit the attestation.
    Rejected(String),
}

impl Evaluation {
    /// The signer the qualifier is told about.
    pub(crate) fn signer(&self) -> Signer {
        match self {
            Self::Admitted {
                actor,
                admission_ref,
            } => Signer::Admitted {
                actor: actor.clone(),
                admission_ref: admission_ref.clone(),
            },
            Self::OutsideWindow => Signer::Rejected(OUTSIDE_WINDOW.to_owned()),
            Self::Unevaluated(reason) => Signer::Unavailable(reason.clone()),
            Self::Rejected(reason) => Signer::Rejected(reason.clone()),
        }
    }
}

/// The receiver's trust in signed responses.
pub(crate) struct SignedResponses {
    /// The repository being read, when the caller named it.
    repository: Option<String>,
    enrollments: Vec<PublicEnrollment>,
    /// Why each enrollment that this Signet cannot decode was left out.
    unreadable: Vec<String>,
    /// The bytes of the trusted signers file.
    trusted_signers: Vec<u8>,
    tool: Result<OpenSsh, String>,
    clock: Box<dyn ReceiverClock>,
}

/// The receiver's own inputs of [`SignedResponses::new`].
pub(crate) struct Trust {
    /// Each enrollment file by name, with its bytes.
    pub(crate) enrollments: Vec<(String, Vec<u8>)>,
    /// The bytes of the trusted signers file.
    pub(crate) trusted_signers: Vec<u8>,
    /// The repository being read, as `owner/name`.
    pub(crate) repository: Option<String>,
    /// The `ssh-keygen` to verify with, or why there is none.
    pub(crate) tool: Result<OpenSsh, String>,
    /// The clock that a validity window is compared with.
    pub(crate) clock: Box<dyn ReceiverClock>,
}

impl SignedResponses {
    /// Read the enrollments. One that this Signet cannot decode, a newer one for
    /// instance, leaves only its own records unevaluated.
    ///
    /// # Errors
    ///
    /// When two enrollments have the same principal and primary key: nothing says
    /// which of them applies.
    #[implements("FR-116-AC-29", "FR-116-AC-34")]
    pub(crate) fn new(trust: Trust) -> Result<Self, String> {
        let mut enrollments = Vec::<PublicEnrollment>::new();
        let mut unreadable = Vec::new();
        for (name, bytes) in trust.enrollments {
            match PublicEnrollment::decode(&bytes) {
                Ok(enrollment) => {
                    if enrollments.iter().any(|other| same_key(other, &enrollment)) {
                        return Err(format!(
                            "the Signet enrollment {name} repeats the principal and key of another one"
                        ));
                    }
                    enrollments.push(enrollment);
                }
                Err(error) => {
                    unreadable.push(format!(
                        "the Signet enrollment {name} cannot be read: {error}"
                    ));
                }
            }
        }
        Ok(Self {
            repository: trust.repository,
            enrollments,
            unreadable,
            trusted_signers: trust.trusted_signers,
            tool: trust.tool,
            clock: trust.clock,
        })
    }

    /// Judge the response `response` for the attestation `file` with `bytes`,
    /// which names `target`.
    #[implements("FR-116-AC-29", "FR-116-AC-30")]
    pub(crate) fn evaluate(
        &self,
        file: &str,
        bytes: &[u8],
        target: &InspectedTarget,
        response: &[u8],
    ) -> Evaluation {
        self.judge(file, bytes, target, response)
            .unwrap_or_else(|stopped| stopped)
    }

    /// The checks in order; the first that fails is the answer. No process runs
    /// before the statement is known to be about this attestation.
    #[implements("FR-116-AC-30", "FR-116-AC-31", "FR-116-AC-33")]
    fn judge(
        &self,
        file: &str,
        bytes: &[u8],
        target: &InspectedTarget,
        response: &[u8],
    ) -> Result<Evaluation, Evaluation> {
        let rejected = |reason: &str| Evaluation::Rejected(reason.to_owned());
        let repository = self.repository.as_deref().ok_or_else(|| {
            Evaluation::Unevaluated(
                "--github-repository is needed to check a signed response".to_owned(),
            )
        })?;
        let expected =
            Expected::of(file, bytes, target, repository).map_err(Evaluation::Rejected)?;
        let response_digest = digest(response);
        let response = Response::decode(response).map_err(|error| {
            Evaluation::Rejected(format!("{file}.signet is not a Signet response: {error}"))
        })?;
        let fields = response.request().statement().fields();
        if fields.purpose != expected.purpose {
            return Err(rejected(
                "the response is not for this attestation and result",
            ));
        }
        if fields.audience != expected.audience {
            return Err(rejected("the response is for another repository"));
        }
        if fields.subject_digest != expected.subject_digest {
            return Err(Evaluation::Rejected(format!(
                "the signed digest is not the digest of {file}; it changed after it was signed"
            )));
        }
        let enrollment = self.enrollment(fields)?;
        let tool = self
            .tool
            .as_ref()
            .map_err(|reason| Evaluation::Unevaluated(reason.clone()))?;
        let receiver = ReceiverEnrollment::from_public(enrollment, enrollment.allowed_signers())
            .map_err(|error| stopped(&error))?;
        let policy = SelectedPolicy::built_in().map_err(|error| stopped(&error))?;
        let verdict = reevaluate(
            &response,
            &receiver,
            &policy,
            &expected.audience,
            self.clock.as_ref(),
            tool,
        )
        .map_err(|error| stopped(&error))?;
        if let Some(refusal) = verdict.refusal() {
            return Err(Evaluation::Rejected(format!(
                "the response is refused: {refusal}"
            )));
        }
        self.trusted(&response, enrollment, tool)?;
        if !verdict.window_open() {
            return Ok(Evaluation::OutsideWindow);
        }
        let primary = enrollment.keys().primary();
        Ok(Evaluation::Admitted {
            actor: enrollment.principal().to_owned(),
            admission_ref: format!(
                "signed-response:{response_digest}:key:{}:mode:{}",
                primary.fingerprint,
                primary.mode.as_str()
            ),
        })
    }

    /// The enrollment of the principal and primary key that the statement names.
    /// The statement only selects one the receiver holds already.
    #[implements("FR-116-AC-29", "FR-116-AC-34")]
    fn enrollment(&self, fields: &StatementFields) -> Result<&PublicEnrollment, Evaluation> {
        let primary = fields
            .signers
            .iter()
            .find(|signer| signer.role == KeyRole::Primary)
            .map(|signer| signer.fingerprint.as_str());
        let found = self.enrollments.iter().find(|enrollment| {
            enrollment.principal() == fields.principal
                && Some(enrollment.keys().primary().fingerprint.as_str()) == primary
        });
        if let Some(enrollment) = found {
            return Ok(enrollment);
        }
        Err(if let Some(unreadable) = self.unreadable.first() {
            Evaluation::Unevaluated(unreadable.clone())
        } else if self.enrollments.is_empty() {
            Evaluation::Unevaluated(NO_ENROLLMENT.to_owned())
        } else {
            Evaluation::Rejected("the signer is not enrolled".to_owned())
        })
    }

    /// Check the primary signature again, under the trusted signers file. An
    /// enrollment says how a key signs; this file alone says whose keys count.
    #[implements("FR-116-AC-30")]
    fn trusted(
        &self,
        response: &Response,
        enrollment: &PublicEnrollment,
        tool: &OpenSsh,
    ) -> Result<(), Evaluation> {
        let primary = enrollment.keys().primary();
        let untrusted = || {
            Evaluation::Rejected(
                "the signing key is not in the trusted signers file for this principal and purpose"
                    .to_owned(),
            )
        };
        let signature = response
            .signatures()
            .iter()
            .find(|entry| entry.role == KeyRole::Primary)
            .ok_or_else(untrusted)?;
        let payload = response
            .request()
            .signing_bytes()
            .map_err(|error| stopped(&error))?;
        let recognized = tool
            .recognize(primary.key_type)
            .map_err(|error| stopped(&error))?;
        let verified = tool
            .verify_raw(
                &payload,
                signature.signature.as_bytes(),
                response.request().statement().fields().purpose.namespace(),
                enrollment.principal(),
                &primary.fingerprint,
                &recognized,
                &self.trusted_signers,
            )
            .map_err(|error| stopped(&error))?;
        if verified.signature_valid && verified.principal_trusted {
            Ok(())
        } else {
            Err(untrusted())
        }
    }
}

fn same_key(one: &PublicEnrollment, other: &PublicEnrollment) -> bool {
    one.principal() == other.principal()
        && one.keys().primary().fingerprint == other.keys().primary().fingerprint
}

/// A tool that is missing, too old or did not answer says nothing about the
/// response; any other refusal does.
#[implements("FR-116-AC-34")]
fn stopped(error: &ix_signet::Error) -> Evaluation {
    if error.layer == ErrorLayer::Tool
        || matches!(error.code, ErrorCode::Unavailable | ErrorCode::Timeout)
    {
        Evaluation::Unevaluated(format!(
            "the signature cannot be checked with this ssh-keygen: {error}"
        ))
    } else {
        Evaluation::Rejected(format!("the response is refused: {error}"))
    }
}

/// The first `ssh-keygen` of a `PATH` value. A relative entry is passed over: it
/// would let the repository being read supply the program.
///
/// # Errors
///
/// When no absolute entry holds one.
#[implements("FR-116-AC-34")]
pub(crate) fn ssh_keygen(path: Option<&OsStr>) -> Result<OpenSsh, String> {
    let name = format!("ssh-keygen{}", std::env::consts::EXE_SUFFIX);
    path.into_iter()
        .flat_map(std::env::split_paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(&name))
        .find(|file| file.is_file())
        .and_then(|file| OpenSsh::new(&file).ok())
        .ok_or_else(|| "no ssh-keygen is on PATH; install OpenSSH".to_owned())
}

#[cfg(all(test, unix))]
pub(crate) mod fixture;
#[cfg(all(test, unix))]
mod tests;
