// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Approval verification types shared with compliance operations (FR-211).

/// The approval member of the `approval-verify` result Quoin reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalVerdict {
    /// The result's `status`.
    pub status: String,
    /// The result's `meaning` array; empty for a status that carries none.
    pub meaning: Vec<String>,
    /// The result's `approver`; absent for a status other than `approved`.
    pub approver: Option<String>,
}

/// What one `approval-verify` call is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalRequest<'a> {
    /// The signed annotated tag, the fact's `approvalRef`.
    pub tag: &'a str,
    /// `<authority>/<set id>/<version>/<clauseId>`.
    pub record_id: &'a str,
    /// `sha256:` and the lowercase hex of the RFC 8785 digest of the fact.
    pub record_digest: &'a str,
}

/// Why an approval verification produced no verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalRefusal {
    /// engineering-assurance refused the allowed-signers file. A usage error.
    AllowedSignersInvalid(String),
    /// engineering-assurance or git is unavailable, or the call was refused
    /// for another reason.
    Unavailable(String),
}

/// Verifies a signed approval. Implemented over engineering-assurance's
/// `approval-verify`; Quoin supplies no implementation that checks a
/// signature itself.
pub trait ApprovalVerifier {
    /// Verify the approval named by `request`.
    ///
    /// # Errors
    /// [`ApprovalRefusal`] when no verdict was produced.
    fn verify(&self, request: &ApprovalRequest<'_>) -> Result<ApprovalVerdict, ApprovalRefusal>;
}
