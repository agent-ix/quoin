// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! External configuration metadata shared by change verification and release evidence.

mod baseline;
mod change;
pub(crate) mod observation;

use crate::error::{ChangeAssuranceError, FieldFailure, Subject};
use crate::ids::MAX_IDENTITY_LENGTH;
use crate::model::attestation::is_sha256_digest;
use crate::model::json::Fields;

pub use self::baseline::{BaselineManifest, BaselineReference, ConfigurationItem, ItemKind};
pub use self::change::{ExternalConfiguration, ItemChange};

/// Protocol used to derive the Signet subject digest for an external change.
pub const EXTERNAL_AUTHORIZATION_SUBJECT_PROTOCOL: &str = "quoin.external-authorization-subject/v1";

fn malformed(subject: Subject, field: &str) -> ChangeAssuranceError {
    ChangeAssuranceError::shape(subject, FieldFailure::malformed(field))
}

fn qualified_id(fields: Fields<'_>, field: &str) -> Result<String, ChangeAssuranceError> {
    parse_qualified_id(fields.text(field)?, fields.subject(), field)
}

fn parse_qualified_id(
    text: &str,
    subject: Subject,
    field: &str,
) -> Result<String, ChangeAssuranceError> {
    fn segment(text: &str) -> bool {
        text.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    }

    if text.len() <= MAX_IDENTITY_LENGTH
        && text
            .split_once(':')
            .is_some_and(|(authority, local)| segment(authority) && segment(local))
    {
        Ok(text.to_owned())
    } else {
        Err(malformed(subject, field))
    }
}

pub(crate) fn digest(fields: Fields<'_>, field: &str) -> Result<String, ChangeAssuranceError> {
    let text = fields.text(field)?;
    if is_sha256_digest(text) {
        Ok(text.to_owned())
    } else {
        Err(malformed(fields.subject(), field))
    }
}
