// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The customer export types for FR-270.

use std::fmt;

use quoin_quire::paths::{Address, UtcTime};
use serde::{Deserialize, Serialize};

use crate::effective_access::{read_address, read_time};

/// The JSON Schema for customer entitlement exports.
pub const EXPORT_SCHEMA: &str = include_str!("../../schemas/entitlement-snapshot-v1.schema.json");

/// The accepted schema identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaVersion {
    /// One dated entitlement export.
    #[serde(rename = "quoin.entitlement-snapshot/v1")]
    V1,
}

/// An authority's coverage of the entitlement population it exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    /// The export covers its authority's population.
    Complete,
    /// The export carries some observations with gaps.
    Partial,
}

/// The kind of system that owns the exported records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// Account and group membership data.
    Directory,
    /// Cloud service access grants.
    CloudIam,
    /// Database access grants.
    Database,
    /// Repository access grants.
    Repository,
}

impl SourceKind {
    /// The kind as an export and a request spell it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::CloudIam => "cloud_iam",
            Self::Database => "database",
            Self::Repository => "repository",
        }
    }
}

/// An expected evidence source, within one requested tenant.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Stable customer-supplied identity of the system of record.
    pub source_authority: String,
    /// The population the authority exports.
    pub source_kind: SourceKind,
}

impl fmt::Display for Source {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.source_kind.as_str();
        write!(formatter, "{} ({kind})", self.source_authority)
    }
}

/// Dated customer export, validated during import into the entitlement history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// Contract version.
    pub schema: SchemaVersion,
    /// Stable export identity within the tenant and source.
    pub export_id: String,
    /// Tenant observed by the producer.
    pub tenant: String,
    /// Stable identity of the system of record.
    pub source_authority: String,
    /// Kind of entitlement population.
    pub source_kind: SourceKind,
    /// Time at which the population was observed.
    #[serde(deserialize_with = "read_time")]
    pub effective_at: UtcTime,
    /// Time at which the observation became available.
    #[serde(deserialize_with = "read_time")]
    pub captured_at: UtcTime,
    /// Exclusive end of the period in which the observation can prove coverage.
    #[serde(deserialize_with = "read_time")]
    pub fresh_until: UtcTime,
    /// The producer's claim about the observation's coverage.
    pub completeness: Completeness,
    /// Account state observations from a directory.
    pub accounts: Vec<Account>,
    /// Membership observations from a directory.
    pub memberships: Vec<Membership>,
    /// Entitlements observed in an application.
    pub grants: Vec<Grant>,
}

impl Snapshot {
    pub(super) fn source(&self) -> Source {
        Source {
            source_authority: self.source_authority.clone(),
            source_kind: self.source_kind,
        }
    }
}

/// The kind of configured account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    /// An account for a person.
    Person,
    /// An account for a service.
    Service,
}

/// An authority's configured account state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    /// An enabled account.
    Active,
    /// A disabled account.
    Disabled,
    /// An account the directory reports as having no current owner.
    Orphaned,
}

/// An account observed by a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    /// Qualified principal.
    #[serde(deserialize_with = "read_address")]
    pub principal: Address,
    /// Person or service.
    pub kind: AccountKind,
    /// Source-declared account state.
    pub status: AccountStatus,
}

/// One dated membership edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Membership {
    /// Source-native identity, stable between observations.
    pub id: String,
    /// Qualified parent access group.
    #[serde(deserialize_with = "read_address")]
    pub group: Address,
    /// Qualified principal or nested access group.
    #[serde(deserialize_with = "read_address")]
    pub member: Address,
    /// Start of the configured membership.
    #[serde(deserialize_with = "read_time")]
    pub effective_at: UtcTime,
    /// Exclusive end observed by the directory.
    #[serde(
        default,
        deserialize_with = "optional_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub revoked_at: Option<UtcTime>,
    /// When maintenance or review was expected to end the membership.
    #[serde(
        default,
        deserialize_with = "optional_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub expected_until: Option<UtcTime>,
}

impl Membership {
    pub(super) fn active(&self, at: &UtcTime) -> bool {
        &self.effective_at <= at && self.revoked_at.as_ref().is_none_or(|end| at < end)
    }
}

/// The inventory identity and the access resource used to evaluate it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetBinding {
    /// Qualified Governance inventory item.
    #[serde(deserialize_with = "read_address")]
    pub governed_asset: Address,
    /// Qualified Security asset in the same tenant.
    #[serde(deserialize_with = "read_address")]
    pub security_asset: Address,
}

/// The grant decision as configured by the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantEffect {
    /// An allowance.
    Allow,
    /// An explicit denial.
    Deny,
}

/// An application grant with its original lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    /// Source-native identity, stable between observations.
    pub id: String,
    /// Qualified principal or access group.
    #[serde(deserialize_with = "read_address")]
    pub grantee: Address,
    /// Access and inventory asset identities.
    pub asset: AssetBinding,
    /// Exact Security permission verb.
    pub action: String,
    /// Configured grant disposition.
    pub decision: GrantEffect,
    /// Start of the configured grant.
    #[serde(deserialize_with = "read_time")]
    pub effective_at: UtcTime,
    /// Exclusive observed revocation.
    #[serde(
        default,
        deserialize_with = "optional_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub revoked_at: Option<UtcTime>,
    /// Exclusive scheduled expiry.
    #[serde(
        default,
        deserialize_with = "optional_time",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_at: Option<UtcTime>,
}

impl Grant {
    pub(super) fn active(&self, at: &UtcTime) -> bool {
        &self.effective_at <= at
            && self.revoked_at.as_ref().is_none_or(|end| at < end)
            && self.expires_at.as_ref().is_none_or(|end| at < end)
    }
}

fn optional_time<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<UtcTime>, D::Error> {
    read_time(input).map(Some)
}
