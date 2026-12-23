// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The external configuration delta sealed into an ordinary change record.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use quoin_store::JsonValue;

use super::difference::{ItemDifference, item_differences};
use super::{BaselineManifest, BaselineReference, ItemKind};
use super::{digest, malformed, qualified_id};
use crate::error::{ChangeAssuranceError, Subject};
use crate::ids::ProofId;
use crate::model::json::{Fields, object, require_sorted, require_unique_values};
use crate::model::outcome::Reason;
use crate::model::record::{Definition, SignedApprovalPolicy};

const SUBJECT: Subject = Subject::Record;

/// The before and after content of one changed external item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemChange {
    item_id: String,
    kind: ItemKind,
    before_digest: Option<String>,
    after_digest: Option<String>,
    proof_id: ProofId,
    authorization_id: Option<String>,
}

impl ItemChange {
    #[implements("FR-273-AC-2", "FR-273-AC-7")]
    fn read(value: &JsonValue) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, SUBJECT, "external_configuration.changes")?;
        let mut allowed = vec![
            "item_id",
            "kind",
            "before_digest",
            "after_digest",
            "proof_id",
        ];
        if fields.optional("authorization_id").is_some() {
            allowed.push("authorization_id");
        }
        fields.exact(&allowed)?;
        let before_digest = optional_digest(fields, "before_digest")?;
        let after_digest = optional_digest(fields, "after_digest")?;
        if before_digest == after_digest {
            return Err(malformed(
                SUBJECT,
                "external_configuration change must differ",
            ));
        }
        let authorization_id = fields
            .optional("authorization_id")
            .map(|_| parse_authorization_id(fields.text("authorization_id")?))
            .transpose()?;
        Ok(Self {
            item_id: qualified_id(fields, "item_id")?,
            kind: ItemKind::read(fields)?,
            before_digest,
            after_digest,
            proof_id: ProofId::parse(fields.text("proof_id")?, SUBJECT, "proof_id")?,
            authorization_id,
        })
    }

    #[implements("FR-273-AC-7")]
    fn to_json(&self) -> JsonValue {
        let mut members = vec![
            ("item_id", JsonValue::string(&self.item_id)),
            ("kind", JsonValue::string(self.kind.as_str())),
            (
                "before_digest",
                self.before_digest()
                    .map_or(JsonValue::Null, JsonValue::string),
            ),
            (
                "after_digest",
                self.after_digest()
                    .map_or(JsonValue::Null, JsonValue::string),
            ),
            ("proof_id", JsonValue::string(self.proof_id.as_str())),
        ];
        if let Some(authorization_id) = &self.authorization_id {
            members.push(("authorization_id", JsonValue::string(authorization_id)));
        }
        object(members)
    }

    /// The affected item's qualified identity.
    #[must_use]
    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    /// The item's kind.
    #[must_use]
    pub const fn kind(&self) -> ItemKind {
        self.kind
    }

    /// The prior content digest, absent for an addition.
    #[must_use]
    pub fn before_digest(&self) -> Option<&str> {
        self.before_digest.as_deref()
    }

    /// The candidate content digest, absent for a removal.
    #[must_use]
    pub fn after_digest(&self) -> Option<&str> {
        self.after_digest.as_deref()
    }

    /// The record obligation whose selected proof observes this item.
    #[must_use]
    pub const fn proof_id(&self) -> &ProofId {
        &self.proof_id
    }

    /// The external authorization request identifier linked to this item. It is
    /// a retained reference: this crate does not verify the request it names.
    #[must_use]
    pub fn authorization_id(&self) -> Option<&str> {
        self.authorization_id.as_deref()
    }

    #[implements("FR-273-AC-8")]
    fn without_authorization(&self) -> Self {
        let mut change = self.clone();
        change.authorization_id = None;
        change
    }
}

#[implements("FR-273-AC-7")]
fn parse_authorization_id(text: &str) -> Result<String, ChangeAssuranceError> {
    if !text.is_empty()
        && text.len() <= 256
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"@._:/+-".contains(&byte))
    {
        Ok(text.to_owned())
    } else {
        Err(malformed(SUBJECT, "authorization_id"))
    }
}

fn optional_digest(fields: Fields<'_>, name: &str) -> Result<Option<String>, ChangeAssuranceError> {
    if matches!(fields.value(name)?, JsonValue::Null) {
        Ok(None)
    } else {
        digest(fields, name).map(Some)
    }
}

/// A change record's optional external configuration section.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalConfiguration {
    prior: BaselineReference,
    candidate: BaselineReference,
    changes: Vec<ItemChange>,
}

impl ExternalConfiguration {
    #[implements("FR-273-AC-2", "FR-273-AC-5", "FR-273-AC-7")]
    pub(crate) fn read(
        value: &JsonValue,
        definition: &Definition,
        policy: &SignedApprovalPolicy,
    ) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, SUBJECT, "external_configuration")?;
        fields.exact(&["prior", "candidate", "changes"])?;
        let prior = BaselineReference::read(fields.nested("prior")?)?;
        let candidate = BaselineReference::read(fields.nested("candidate")?)?;
        if prior.baseline_id() != candidate.baseline_id()
            || prior.revision() >= candidate.revision()
        {
            return Err(malformed(
                SUBJECT,
                "external_configuration baseline lineage",
            ));
        }
        if !policy.required {
            return Err(malformed(
                SUBJECT,
                "external_configuration requires signed approval",
            ));
        }
        let changes = fields
            .array("changes", true)?
            .iter()
            .map(ItemChange::read)
            .collect::<Result<Vec<_>, _>>()?;
        require_sorted(
            changes.iter().map(ItemChange::item_id),
            SUBJECT,
            "external item_id",
        )?;
        require_unique_values(
            changes.iter().map(ItemChange::item_id),
            SUBJECT,
            "external item_id",
        )?;
        let proofs = changes.iter().map(|change| change.proof_id.as_str());
        require_unique_values(proofs, SUBJECT, "external proof_id")?;
        let declared: BTreeSet<_> = definition
            .proof_obligations
            .iter()
            .map(|proof| &proof.proof_id)
            .collect();
        if changes
            .iter()
            .any(|change| !declared.contains(&change.proof_id))
        {
            return Err(malformed(
                SUBJECT,
                "external_configuration undeclared proof_id",
            ));
        }
        Ok(Self {
            prior,
            candidate,
            changes,
        })
    }

    #[implements("FR-273-AC-7")]
    pub(crate) fn to_json(&self) -> Result<JsonValue, ChangeAssuranceError> {
        Ok(object(vec![
            ("prior", self.prior.to_json()?),
            ("candidate", self.candidate.to_json()?),
            (
                "changes",
                JsonValue::Array(self.changes.iter().map(ItemChange::to_json).collect()),
            ),
        ]))
    }

    /// The exact prior manifest reference.
    #[must_use]
    pub const fn prior(&self) -> &BaselineReference {
        &self.prior
    }

    /// The exact candidate manifest reference.
    #[must_use]
    pub const fn candidate(&self) -> &BaselineReference {
        &self.candidate
    }

    /// Changed items in ascending identity order.
    #[must_use]
    pub fn changes(&self) -> &[ItemChange] {
        &self.changes
    }

    #[implements("FR-273-AC-8")]
    pub(crate) fn without_authorization_references(&self) -> Self {
        Self {
            prior: self.prior.clone(),
            candidate: self.candidate.clone(),
            changes: self
                .changes
                .iter()
                .map(ItemChange::without_authorization)
                .collect(),
        }
    }

    #[implements("FR-273-AC-2", "FR-294-AC-4", "FR-294-AC-11")]
    pub(crate) fn check_delta(
        &self,
        prior: &BaselineManifest,
        candidate: &BaselineManifest,
    ) -> Result<(), Reason> {
        let sources = prior.source().zip(candidate.source());
        if prior.coverage_scope_id() != candidate.coverage_scope_id()
            || sources.is_some_and(|(before, after)| {
                before.system() != after.system() || before.environment() != after.environment()
            })
        {
            return Err(Reason::ExternalScopeMismatch);
        }
        // A candidate that is not shown to be later says nothing about what the
        // system holds now.
        let shown_later = prior.source().is_none_or(|before| {
            candidate
                .source()
                .is_some_and(|after| after.captured_at().is_after(before.captured_at()))
        });
        let absence_shown = shown_later && !candidate.is_partial();
        let mut declared = self.changes.iter().peekable();
        for difference in item_differences(prior, candidate, absence_shown) {
            let open = match difference {
                ItemDifference::ChangedInBetween { .. } => continue,
                ItemDifference::FirstSeen(_) | ItemDifference::NotSeen(_) => true,
                ItemDifference::Added(_)
                | ItemDifference::Changed { .. }
                | ItemDifference::Removed(_) => false,
            };
            // A partial or old source leaves it open whether this item changed.
            if open
                && declared
                    .peek()
                    .is_none_or(|change| change.item_id() != difference.item_id())
            {
                continue;
            }
            if !declared
                .next()
                .is_some_and(|change| matches_delta(change, &difference))
            {
                return Err(Reason::ExternalDeltaMismatch);
            }
        }
        if declared.next().is_some() {
            return Err(Reason::ExternalDeltaMismatch);
        }
        if prior.is_partial() || candidate.is_partial() || !shown_later {
            return Err(Reason::ExternalCoverageIncomplete);
        }
        Ok(())
    }
}

fn matches_delta(change: &ItemChange, difference: &ItemDifference<'_>) -> bool {
    let kind_agrees = |item: Option<&super::ConfigurationItem>| {
        item.is_none_or(|item| item.kind() == change.kind())
    };
    change.item_id() == difference.item_id()
        && kind_agrees(difference.before())
        && kind_agrees(difference.after())
        && difference.before_digest() == change.before_digest()
        && difference.after_digest() == change.after_digest()
}
