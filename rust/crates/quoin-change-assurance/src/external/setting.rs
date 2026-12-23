// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! One setting of an outside system: its state, and what the system says about
//! who changed it.

use ix_trace_rs::implements;
use quoin_store::{JsonValue, canonical_bytes, parse_strict_json_str};

use super::source::Moment;
use super::{SETTING_ID_DIGITS, digest, malformed};
use crate::error::ChangeAssuranceError;
use crate::model::json::{Fields, object};
use crate::records::record_digest;

/// The item identity of `setting` in one environment of `system`.
///
/// # Errors
///
/// As [`quoin_store::canonical_bytes`].
#[implements("FR-294-AC-1")]
pub fn setting_item_id(
    system: &str,
    environment: &str,
    setting: &str,
) -> Result<String, ChangeAssuranceError> {
    let named = object(vec![
        ("environment", JsonValue::string(environment)),
        ("setting", JsonValue::string(setting)),
    ]);
    let digits = quoin_store::attachment::sha256_hex(&canonical_bytes(&named)?);
    Ok(format!(
        "{system}:{}",
        digits.chars().take(SETTING_ID_DIGITS).collect::<String>()
    ))
}

/// What a setting is set to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettingContent {
    /// A value that the export gave as text.
    Text(String),
    /// The JSON text of a value that the export gave as another JSON type.
    Json(String),
    /// The digest of a value that the export does not show.
    ExportDigest(String),
}

/// The controlled state of a setting. Its digest is the digest of the item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingState {
    pub(super) content: SettingContent,
    pub(super) version: Option<String>,
}

impl SettingState {
    fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        let mut allowed = Vec::new();
        for name in ["value", "value_format", "export_digest", "version"] {
            if fields.optional(name).is_some() {
                allowed.push(name);
            }
        }
        fields.exact(&allowed)?;
        let subject = fields.subject();
        let content = match (
            fields.optional("value"),
            fields.optional("value_format"),
            fields.optional("export_digest"),
        ) {
            (Some(_), None, None) => SettingContent::Text(fields.text("value")?.to_owned()),
            (Some(_), Some(_), None) => {
                let text = fields.text("value")?;
                if fields.text("value_format")? != "json" {
                    return Err(malformed(subject, "value_format"));
                }
                match parse_strict_json_str(text)? {
                    JsonValue::String(_) => return Err(malformed(subject, "value_format")),
                    _ => SettingContent::Json(text.to_owned()),
                }
            }
            (None, None, Some(_)) => SettingContent::ExportDigest(digest(fields, "export_digest")?),
            _ => {
                return Err(malformed(
                    subject,
                    "state needs exactly one of value and export_digest",
                ));
            }
        };
        Ok(Self {
            content,
            version: optional_text(fields, "version")?,
        })
    }

    fn to_json(&self) -> JsonValue {
        let mut members = match &self.content {
            SettingContent::Text(text) => vec![("value", JsonValue::string(text))],
            SettingContent::Json(text) => vec![
                ("value", JsonValue::string(text)),
                ("value_format", JsonValue::string("json")),
            ],
            SettingContent::ExportDigest(digest) => {
                vec![("export_digest", JsonValue::string(digest))]
            }
        };
        if let Some(version) = &self.version {
            members.push(("version", JsonValue::string(version)));
        }
        object(members)
    }

    pub(super) fn digest(&self) -> Result<String, ChangeAssuranceError> {
        Ok(record_digest(&canonical_bytes(&self.to_json())?))
    }

    /// What the setting is set to.
    #[must_use]
    pub const fn content(&self) -> &SettingContent {
        &self.content
    }

    /// The version that the vendor gives.
    #[must_use]
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }
}

/// The members that only a `system_setting` item has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemSetting {
    pub(super) name: String,
    pub(super) state: SettingState,
    pub(super) changed_by: Option<String>,
    pub(super) approved_by: Option<String>,
    pub(super) changed_at: Option<Moment>,
}

impl SystemSetting {
    pub(super) const REQUIRED: [&'static str; 2] = ["setting", "state"];
    pub(super) const OPTIONAL: [&'static str; 3] = ["changed_by", "approved_by", "changed_at"];

    pub(super) fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        Ok(Self {
            name: fields.non_empty("setting")?.as_str().to_owned(),
            state: SettingState::read(fields.nested("state")?)?,
            changed_by: optional_text(fields, "changed_by")?,
            approved_by: optional_text(fields, "approved_by")?,
            changed_at: Moment::read_optional(fields, "changed_at")?,
        })
    }

    pub(super) fn members(&self) -> Vec<(&'static str, JsonValue)> {
        let mut members = vec![
            ("setting", JsonValue::string(&self.name)),
            ("state", self.state.to_json()),
        ];
        let stated = [
            ("changed_by", self.changed_by()),
            ("approved_by", self.approved_by()),
            ("changed_at", self.changed_at().map(Moment::as_str)),
        ];
        for (name, value) in stated {
            if let Some(value) = value {
                members.push((name, JsonValue::string(value)));
            }
        }
        members
    }

    /// The setting or object, as the outside system names it.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The controlled state.
    #[must_use]
    pub const fn state(&self) -> &SettingState {
        &self.state
    }

    /// Who changed the setting, as the outside system states it.
    #[must_use]
    pub fn changed_by(&self) -> Option<&str> {
        self.changed_by.as_deref()
    }

    /// Who approved the change, as the outside system states it. It is not
    /// verified, and it is not the approval of a change record.
    #[must_use]
    pub fn approved_by(&self) -> Option<&str> {
        self.approved_by.as_deref()
    }

    /// When the setting was changed, as the outside system states it.
    #[must_use]
    pub const fn changed_at(&self) -> Option<&Moment> {
        self.changed_at.as_ref()
    }
}

/// The text of an optional member, which is not empty when it is there.
pub(super) fn optional_text(
    fields: Fields<'_>,
    name: &str,
) -> Result<Option<String>, ChangeAssuranceError> {
    match fields.optional(name) {
        None => Ok(None),
        Some(value) => match value.as_str() {
            Some(text) if !text.is_empty() => Ok(Some(text.to_owned())),
            _ => Err(malformed(fields.subject(), name)),
        },
    }
}
