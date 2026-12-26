// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Where the content of a baseline came from, and how far it can be relied on.

use ix_trace_rs::implements;
use quoin_store::JsonValue;
use quoin_store::instant::{Instant, InstantGrammar};

use super::{MAX_SYSTEM_LENGTH, digest, is_segment, malformed};
use crate::error::{ChangeAssuranceError, Subject};
use crate::model::json::{Fields, object};

/// A real instant with an offset, kept as it was written and compared in time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Moment {
    written: Instant,
    epoch_millis: i64,
}

impl Moment {
    /// Read `text`, such as `2026-03-01T10:00:00Z`. `None` for a date without a
    /// time or an offset, and for a day or time that does not exist.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let written = Instant::parse(text, InstantGrammar::CalendarInstant)?;
        let epoch_millis = written.epoch_millis()?;
        Some(Self {
            written,
            epoch_millis,
        })
    }

    pub(super) fn read(fields: Fields<'_>, name: &str) -> Result<Self, ChangeAssuranceError> {
        Self::parse(fields.text(name)?).ok_or_else(|| malformed(fields.subject(), name))
    }

    pub(super) fn read_optional(
        fields: Fields<'_>,
        name: &str,
    ) -> Result<Option<Self>, ChangeAssuranceError> {
        fields
            .optional(name)
            .map(|_| Self::read(fields, name))
            .transpose()
    }

    /// The instant as it was written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.written.as_str()
    }

    /// Whether this instant is later than `other`, whatever their offsets.
    #[must_use]
    pub const fn is_after(&self, other: &Self) -> bool {
        self.epoch_millis > other.epoch_millis
    }
}

/// Whether an export holds everything in the scope of its baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceCompleteness {
    /// Every item of the scope is in the export.
    Complete,
    /// Items can be missing from the export.
    Partial,
}

impl SourceCompleteness {
    /// Read the wire spelling.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "complete" => Some(Self::Complete),
            "partial" => Some(Self::Partial),
            _ => None,
        }
    }

    /// The wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
        }
    }
}

/// The system, environment and export that a baseline was formed from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaselineSource {
    pub(super) system: String,
    pub(super) environment: String,
    pub(super) captured_at: Moment,
    pub(super) fresh_until: Option<Moment>,
    pub(super) completeness: SourceCompleteness,
    pub(super) export_digest: String,
}

impl BaselineSource {
    pub(super) fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        let mut allowed = vec![
            "system",
            "environment",
            "captured_at",
            "completeness",
            "export_digest",
        ];
        if fields.optional("fresh_until").is_some() {
            allowed.push("fresh_until");
        }
        fields.exact(&allowed)?;
        Self {
            system: system_name(fields)?,
            environment: fields.non_empty("environment")?.as_str().to_owned(),
            captured_at: Moment::read(fields, "captured_at")?,
            fresh_until: Moment::read_optional(fields, "fresh_until")?,
            completeness: SourceCompleteness::parse(fields.text("completeness")?)
                .ok_or_else(|| malformed(fields.subject(), "completeness"))?,
            export_digest: digest(fields, "export_digest")?,
        }
        .checked(fields.subject())
    }

    /// Refuse a source whose members contradict each other.
    #[implements("FR-294-AC-1")]
    pub(super) fn checked(self, subject: Subject) -> Result<Self, ChangeAssuranceError> {
        match &self.fresh_until {
            Some(until) if !until.is_after(&self.captured_at) => {
                Err(malformed(subject, "fresh_until is not after captured_at"))
            }
            None if self.completeness == SourceCompleteness::Complete => {
                Err(malformed(subject, "a complete source needs fresh_until"))
            }
            _ => Ok(self),
        }
    }

    pub(super) fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("system", JsonValue::string(&self.system)),
            ("environment", JsonValue::string(&self.environment)),
            ("captured_at", JsonValue::string(self.captured_at.as_str())),
            (
                "completeness",
                JsonValue::string(self.completeness.as_str()),
            ),
            ("export_digest", JsonValue::string(&self.export_digest)),
        ];
        if let Some(until) = &self.fresh_until {
            members.push(("fresh_until", JsonValue::string(until.as_str())));
        }
        object(members)
    }

    /// The outside system.
    #[must_use]
    pub fn system(&self) -> &str {
        &self.system
    }

    /// The tenant or environment of the system.
    #[must_use]
    pub fn environment(&self) -> &str {
        &self.environment
    }

    /// When the export was taken.
    #[must_use]
    pub const fn captured_at(&self) -> &Moment {
        &self.captured_at
    }

    /// The first instant at which the export no longer counts as fresh.
    #[must_use]
    pub const fn fresh_until(&self) -> Option<&Moment> {
        self.fresh_until.as_ref()
    }

    /// Whether the export holds everything in its scope.
    #[must_use]
    pub const fn completeness(&self) -> SourceCompleteness {
        self.completeness
    }

    /// The digest of the exact export file.
    #[must_use]
    pub fn export_digest(&self) -> &str {
        &self.export_digest
    }
}

/// The `system` member: the authority of the item identities of its settings.
pub(super) fn system_name(fields: Fields<'_>) -> Result<String, ChangeAssuranceError> {
    let text = fields.text("system")?;
    if is_segment(text) && text.len() <= MAX_SYSTEM_LENGTH {
        Ok(text.to_owned())
    } else {
        Err(malformed(fields.subject(), "system"))
    }
}
