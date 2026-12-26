// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Canonical inventory of external items and the reference to its exact bytes.

use ix_trace_rs::implements;
use quoin_store::{JsonValue, canonical_bytes, parse_strict_json};

use super::setting::{SystemSetting, setting_item_id};
use super::source::{BaselineSource, SourceCompleteness};
use super::{digest, malformed, qualified_id};
use crate::error::{ChangeAssuranceError, Subject};
use crate::ids::Revision;
use crate::model::json::{Fields, number, object, require_unique_values};
use crate::records::record_digest;

const SUBJECT: Subject = Subject::ExternalBaseline;

/// The kind of configuration item listed by a baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemKind {
    /// An exported device configuration.
    DeviceConfiguration,
    /// A firmware image.
    Firmware,
    /// A patch artifact.
    Patch,
    /// A setting or object of an outside system.
    SystemSetting,
}

impl ItemKind {
    pub(crate) fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        match fields.text("kind")? {
            "device_configuration" => Ok(Self::DeviceConfiguration),
            "firmware" => Ok(Self::Firmware),
            "patch" => Ok(Self::Patch),
            "system_setting" => Ok(Self::SystemSetting),
            _ => Err(malformed(fields.subject(), "kind")),
        }
    }

    /// The manifest and change record spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeviceConfiguration => "device_configuration",
            Self::Firmware => "firmware",
            Self::Patch => "patch",
            Self::SystemSetting => "system_setting",
        }
    }
}

/// An item in a baseline inventory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigurationItem {
    id: String,
    kind: ItemKind,
    digest: String,
    /// Present exactly when `kind` is [`ItemKind::SystemSetting`].
    setting: Option<SystemSetting>,
}

impl ConfigurationItem {
    #[implements("FR-273-AC-1", "FR-294-AC-1")]
    fn read(value: &JsonValue) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, SUBJECT, "items")?;
        let kind = ItemKind::read(fields)?;
        let mut allowed = vec!["item_id", "kind", "digest"];
        if kind == ItemKind::SystemSetting {
            allowed.extend(SystemSetting::REQUIRED);
            allowed.extend(
                SystemSetting::OPTIONAL
                    .into_iter()
                    .filter(|name| fields.optional(name).is_some()),
            );
        }
        fields.exact(&allowed)?;
        Ok(Self {
            id: qualified_id(fields, "item_id")?,
            kind,
            digest: digest(fields, "digest")?,
            setting: (kind == ItemKind::SystemSetting)
                .then(|| SystemSetting::read(fields))
                .transpose()?,
        })
    }

    /// The item of `setting` in the system and environment of `source`.
    pub(super) fn of_setting(
        setting: SystemSetting,
        source: &BaselineSource,
    ) -> Result<Self, ChangeAssuranceError> {
        Ok(Self {
            id: setting_item_id(source.system(), source.environment(), setting.name())?,
            kind: ItemKind::SystemSetting,
            digest: setting.state().digest()?,
            setting: Some(setting),
        })
    }

    /// Refuse a setting whose identity, digest or time is not the one that its
    /// source and state give.
    #[implements("FR-294-AC-1")]
    fn check_setting(&self, source: Option<&BaselineSource>) -> Result<(), ChangeAssuranceError> {
        let Some(setting) = &self.setting else {
            return Ok(());
        };
        let source = source.ok_or_else(|| malformed(SUBJECT, "a system_setting needs a source"))?;
        let derived = Self::of_setting(setting.clone(), source)?;
        if derived.id != self.id {
            return Err(malformed(SUBJECT, "item_id of a system_setting"));
        }
        if derived.digest != self.digest {
            return Err(malformed(SUBJECT, "digest of a system_setting"));
        }
        if setting
            .changed_at()
            .is_some_and(|changed_at| changed_at.is_after(source.captured_at()))
        {
            return Err(malformed(SUBJECT, "changed_at is after captured_at"));
        }
        Ok(())
    }

    fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("item_id", JsonValue::string(&self.id)),
            ("kind", JsonValue::string(self.kind.as_str())),
            ("digest", JsonValue::string(&self.digest)),
        ];
        members.extend(self.setting.iter().flat_map(SystemSetting::members));
        object(members)
    }

    /// The stable qualified identity of the item.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Its kind, fixed for a given item identity.
    #[must_use]
    pub const fn kind(&self) -> ItemKind {
        self.kind
    }

    /// The digest of the external bytes, or of the state of a setting.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The setting, when the item is one.
    #[must_use]
    pub const fn setting(&self) -> Option<&SystemSetting> {
        self.setting.as_ref()
    }
}

/// A validated, ordered baseline for one governed scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaselineManifest {
    pub(super) baseline_id: String,
    pub(super) revision: Revision,
    pub(super) coverage_scope_id: String,
    pub(super) source: Option<BaselineSource>,
    pub(super) items: Vec<ConfigurationItem>,
}

impl BaselineManifest {
    /// Prepare a manifest from an input document. Items are ordered by ID.
    ///
    /// # Errors
    ///
    /// Refuses an invalid field, undeclared field, or repeated item ID.
    #[implements("FR-273-AC-1")]
    pub fn from_json(value: &JsonValue) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, SUBJECT, "baseline")?;
        let mut allowed = vec![
            "schema_version",
            "baseline_id",
            "revision",
            "coverage_scope_id",
            "items",
        ];
        if fields.optional("source").is_some() {
            allowed.push("source");
        }
        fields.exact(&allowed)?;
        fields.equals("schema_version", &number(1)?)?;
        let items = fields
            .array("items", false)?
            .iter()
            .map(ConfigurationItem::read)
            .collect::<Result<Vec<_>, _>>()?;
        let source = fields
            .optional("source")
            .map(|_| BaselineSource::read(fields.nested("source")?))
            .transpose()?;
        Self {
            baseline_id: qualified_id(fields, "baseline_id")?,
            revision: Revision::new(fields.whole_number("revision")?, SUBJECT, "revision")?,
            coverage_scope_id: qualified_id(fields, "coverage_scope_id")?,
            source,
            items,
        }
        .checked()
    }

    /// Order the items by ID, and refuse items that the manifest cannot hold.
    pub(super) fn checked(mut self) -> Result<Self, ChangeAssuranceError> {
        require_unique_values(
            self.items.iter().map(ConfigurationItem::id),
            SUBJECT,
            "item_id",
        )?;
        for item in &self.items {
            item.check_setting(self.source.as_ref())?;
        }
        self.items.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(self)
    }

    /// Read a retained manifest and require its exact canonical bytes.
    ///
    /// # Errors
    ///
    /// Refuses malformed evidence or noncanonical retained bytes.
    #[implements("FR-273-AC-1", "FR-273-AC-2")]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ChangeAssuranceError> {
        let manifest = Self::from_json(&parse_strict_json(bytes)?)?;
        if manifest.canonical_bytes()? != bytes {
            return Err(malformed(SUBJECT, "canonical manifest bytes"));
        }
        Ok(manifest)
    }

    /// Encode the inventory as canonical JSON.
    ///
    /// # Errors
    ///
    /// As [`quoin_store::canonical_bytes`].
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, ChangeAssuranceError> {
        let mut members = vec![
            ("schema_version", number(1)?),
            ("baseline_id", JsonValue::string(&self.baseline_id)),
            ("revision", number(self.revision.get())?),
            (
                "coverage_scope_id",
                JsonValue::string(&self.coverage_scope_id),
            ),
            (
                "items",
                JsonValue::Array(self.items.iter().map(ConfigurationItem::to_json).collect()),
            ),
        ];
        if let Some(source) = &self.source {
            members.push(("source", source.to_json()));
        }
        Ok(canonical_bytes(&object(members))?)
    }

    /// Reference to the canonical manifest.
    ///
    /// # Errors
    ///
    /// As [`Self::canonical_bytes`].
    pub fn reference(&self) -> Result<BaselineReference, ChangeAssuranceError> {
        Ok(BaselineReference {
            baseline_id: self.baseline_id.clone(),
            revision: self.revision,
            digest: record_digest(&self.canonical_bytes()?),
        })
    }

    pub(crate) fn matches_bytes(&self, reference: &BaselineReference, exact_bytes: &[u8]) -> bool {
        self.baseline_id == reference.baseline_id
            && self.revision == reference.revision
            && record_digest(exact_bytes) == reference.digest
    }

    /// The stable identity of the inventory.
    #[must_use]
    pub fn baseline_id(&self) -> &str {
        &self.baseline_id
    }

    /// The revision of the inventory.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// Where the content came from, when the manifest states it.
    #[must_use]
    pub const fn source(&self) -> Option<&BaselineSource> {
        self.source.as_ref()
    }

    /// Whether the source says that items can be missing.
    pub(super) fn is_partial(&self) -> bool {
        self.source()
            .is_some_and(|source| source.completeness() == SourceCompleteness::Partial)
    }

    /// The inventory's qualified coverage scope.
    #[must_use]
    pub fn coverage_scope_id(&self) -> &str {
        &self.coverage_scope_id
    }

    /// Items in strictly ascending identity order.
    #[must_use]
    pub fn items(&self) -> &[ConfigurationItem] {
        &self.items
    }
}

/// The identity, revision and exact byte digest of a baseline manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaselineReference {
    baseline_id: String,
    revision: Revision,
    digest: String,
}

impl BaselineReference {
    pub(crate) fn read(fields: Fields<'_>) -> Result<Self, ChangeAssuranceError> {
        fields.exact(&["baseline_id", "revision", "digest"])?;
        Ok(Self {
            baseline_id: qualified_id(fields, "baseline_id")?,
            revision: Revision::new(
                fields.whole_number("revision")?,
                fields.subject(),
                "revision",
            )?,
            digest: digest(fields, "digest")?,
        })
    }

    pub(crate) fn to_json(&self) -> Result<JsonValue, ChangeAssuranceError> {
        Ok(object(vec![
            ("baseline_id", JsonValue::string(&self.baseline_id)),
            ("revision", number(self.revision.get())?),
            ("digest", JsonValue::string(&self.digest)),
        ]))
    }

    /// The stable identity of the referenced inventory.
    #[must_use]
    pub fn baseline_id(&self) -> &str {
        &self.baseline_id
    }

    /// The referenced inventory revision.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// The digest of the exact manifest bytes.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
