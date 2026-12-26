// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 projection of selected exports into the FR-268 module path vocabulary.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use quoin_quire::paths::{
    Address, Corpus, Coverage, Dating, Observation, QueryMember, SnapshotDocuments, UtcTime,
};
use serde::Serialize;
use serde_json::Value;

use crate::effective_access::{AccessQuery, AccessRequest};

use super::{AssetBinding, Grant, GrantEffect, SnapshotError, Source, SourceEvidence};

const PROJECTED_NAMESPACE: &str = "quoin-entitlements/";

/// The exact export and record represented by a configured grant or membership.
#[derive(Debug, Clone, Serialize)]
pub struct RowOrigin {
    /// The exporting authority and population.
    pub source: Source,
    /// The producer's export ID.
    pub export_id: String,
    /// The producer's row ID.
    pub row_id: String,
}

/// The origin of a projected membership, joined by group and member address.
#[derive(Debug, Serialize)]
pub struct MembershipOrigin {
    /// Parent group.
    pub group: Address,
    /// Direct member.
    pub member: Address,
    /// Export and row underlying the edge.
    pub origin: RowOrigin,
}

pub(super) struct Projection {
    pub(super) documents: Vec<SnapshotDocuments>,
    pub(super) bindings: Vec<AssetBinding>,
    pub(super) grant_origins: BTreeMap<Address, RowOrigin>,
    pub(super) membership_origins: Vec<MembershipOrigin>,
}

#[derive(Serialize)]
struct Relation<'doc> {
    #[serde(rename = "type")]
    kind: &'static str,
    target: &'doc Address,
}

#[derive(Serialize)]
struct Document<'doc> {
    id: &'doc str,
    title: &'doc str,
    #[serde(rename = "type")]
    kind: &'static str,
    object: &'static str,
    relationships: Vec<Relation<'doc>>,
    #[serde(flatten)]
    fields: Fields<'doc>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Fields<'doc> {
    Grant {
        tenant: &'doc str,
        decision: GrantEffect,
        validity_interval: Interval<'doc>,
        #[serde(skip_serializing_if = "Option::is_none")]
        revoked_at: Option<&'doc UtcTime>,
    },
    Permission {
        tenant: &'doc str,
        verb: &'doc str,
    },
    Asset {
        tenant: &'doc str,
    },
    Group {
        #[serde(skip_serializing_if = "Option::is_none")]
        tenant: Option<&'doc str>,
    },
    Principal {},
}

#[derive(Serialize)]
struct Interval<'doc> {
    start: &'doc UtcTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<&'doc UtcTime>,
}

#[derive(Default)]
struct Population<'source> {
    groups: BTreeSet<&'source Address>,
    accounts: BTreeSet<&'source Address>,
    subjects: BTreeSet<&'source Address>,
    edges: BTreeMap<&'source Address, BTreeSet<&'source Address>>,
    membership_origins: Vec<MembershipOrigin>,
}

impl<'source> Population<'source> {
    fn read(evidence: &'source [SourceEvidence<'_>], at: &UtcTime) -> Self {
        let mut population = Self::default();
        for item in evidence {
            let Some(snapshot) = item.snapshot else {
                continue;
            };
            population
                .accounts
                .extend(snapshot.accounts.iter().map(|row| &row.principal));
            for row in &snapshot.memberships {
                population.groups.insert(&row.group);
                population.subjects.insert(&row.member);
                if row.active(at) {
                    population
                        .edges
                        .entry(&row.group)
                        .or_default()
                        .insert(&row.member);
                    population.membership_origins.push(MembershipOrigin {
                        group: row.group.clone(),
                        member: row.member.clone(),
                        origin: origin(item, &snapshot.export_id, &row.id),
                    });
                }
            }
            population
                .subjects
                .extend(snapshot.grants.iter().map(|row| &row.grantee));
        }
        population.subjects.extend(&population.accounts);
        population.subjects.extend(&population.groups);
        population
    }
}

type Documents = BTreeMap<String, SnapshotDocuments>;

#[implements("FR-268-AC-26", "FR-270-AC-3", "FR-270-AC-5", "FR-270-AC-6")]
pub(super) fn project(
    approved: &Corpus,
    evidence: &[SourceEvidence<'_>],
    request: &AccessRequest,
) -> Result<Projection, SnapshotError> {
    let mut documents = Documents::new();
    let mut resources = BTreeSet::new();
    let mut population = Population::read(evidence, &request.as_of);
    match &request.query {
        AccessQuery::FromPrincipal { principal } => {
            population.subjects.insert(principal);
        }
        AccessQuery::ToResource { resource } => {
            resources.insert(resource);
        }
        AccessQuery::Administrators { .. } => {
            return Err(SnapshotError::InvalidQuery(
                "entitlement queries must be operational",
            ));
        }
    }
    for subject in &population.subjects {
        check_customer_address(subject)?;
        let authored = approved.record(subject);
        let kind = authored.and_then(quoin_quire::paths::Record::kind);
        let group = population.groups.contains(subject) || kind == Some("access_group");
        if (group && (population.accounts.contains(subject) || kind == Some("principal")))
            || kind.is_some_and(|kind| !matches!(kind, "access_group" | "principal"))
        {
            return Err(SnapshotError::SubjectConflict((*subject).clone()));
        }
        let mut age = None;
        let (kind, fields) = if group {
            let tenant = if let Some(record) = authored {
                age = Some(ApprovedAge::of(approved, subject.repo()));
                record.fields.get("tenant").and_then(Value::as_str)
            } else {
                Some(request.scope.as_str())
            };
            ("access_group", Fields::Group { tenant })
        } else {
            ("principal", Fields::Principal {})
        };
        let links = population
            .edges
            .get(subject)
            .into_iter()
            .flatten()
            .map(|member| Relation {
                kind: "has_member",
                target: member,
            })
            .collect();
        add_customer_document(&mut documents, subject, kind, fields, links, age)?;
    }

    let mut bindings = Bindings::default();
    let mut grant_origins = BTreeMap::new();
    for (index, item) in evidence.iter().enumerate() {
        let repo = format!("{PROJECTED_NAMESPACE}source-{index}");
        let snapshot = item.snapshot;
        let mut member = source_member(&repo, item);
        if let Some(snapshot) = snapshot {
            for (index, row) in snapshot.grants.iter().enumerate() {
                bindings.add(approved, &request.scope, &row.asset)?;
                resources.insert(&row.asset.security_asset);
                let grant = add_grant(&mut member, index, row, &request.scope)?;
                grant_origins.insert(grant, origin(item, &snapshot.export_id, &row.id));
            }
        }
        documents.insert(repo, member);
    }
    for resource in resources {
        check_customer_address(resource)?;
        let record = approved.record(resource);
        let tenant = match record {
            Some(record) if record.kind() == Some("asset") => {
                record.fields.get("tenant").and_then(Value::as_str)
            }
            _ => None,
        };
        if let Some(tenant) = tenant {
            add_customer_document(
                &mut documents,
                resource,
                "asset",
                Fields::Asset { tenant },
                Vec::new(),
                Some(ApprovedAge::of(approved, resource.repo())),
            )?;
        }
    }
    Ok(Projection {
        documents: documents.into_values().collect(),
        bindings: bindings
            .governed
            .into_iter()
            .map(|(governed_asset, security_asset)| AssetBinding {
                governed_asset,
                security_asset,
            })
            .collect(),
        grant_origins,
        membership_origins: population.membership_origins,
    })
}

#[derive(Default)]
struct Bindings {
    governed: BTreeMap<Address, Address>,
    security: BTreeMap<Address, Address>,
}

impl Bindings {
    fn add(
        &mut self,
        catalog: &Corpus,
        tenant: &str,
        pair: &AssetBinding,
    ) -> Result<(), SnapshotError> {
        let governed = &pair.governed_asset;
        let security = &pair.security_asset;
        check_customer_address(governed)?;
        check_customer_address(security)?;
        let correct_governed = catalog
            .record(governed)
            .is_some_and(|record| record.kind() == Some("governed_asset"));
        let correct_security = catalog.record(security).is_some_and(|record| {
            record.kind() == Some("asset")
                && record.fields.get("tenant").and_then(Value::as_str) == Some(tenant)
        });
        if !correct_governed || !correct_security {
            return Err(SnapshotError::InvalidBinding(pair.clone()));
        }
        if self
            .governed
            .get(governed)
            .is_some_and(|existing| existing != security)
            || self
                .security
                .get(security)
                .is_some_and(|existing| existing != governed)
        {
            return Err(SnapshotError::ConflictingBinding(pair.clone()));
        }
        self.governed.insert(governed.clone(), security.clone());
        self.security.insert(security.clone(), governed.clone());
        Ok(())
    }
}

fn origin(evidence: &SourceEvidence<'_>, export_id: &str, row_id: &str) -> RowOrigin {
    RowOrigin {
        source: evidence.source.clone(),
        export_id: export_id.to_owned(),
        row_id: row_id.to_owned(),
    }
}

fn check_customer_address(address: &Address) -> Result<(), SnapshotError> {
    if address.repo().starts_with(PROJECTED_NAMESPACE) {
        return Err(SnapshotError::ReservedAddress(address.clone()));
    }
    Ok(())
}

fn add_grant(
    member: &mut SnapshotDocuments,
    index: usize,
    row: &Grant,
    tenant: &str,
) -> Result<Address, SnapshotError> {
    let permission_id = format!("permission-{index}");
    let grant_id = format!("grant-{index}");
    let permission = generated_address(member, &permission_id)?;
    let grant = generated_address(member, &grant_id)?;
    let resource = &row.asset.security_asset;
    add_document(
        member,
        &permission_id,
        "permission",
        Fields::Permission {
            tenant,
            verb: &row.action,
        },
        vec![Relation {
            kind: "acts_on",
            target: resource,
        }],
    )?;
    add_document(
        member,
        &grant_id,
        "grant",
        Fields::Grant {
            tenant,
            decision: row.decision,
            validity_interval: Interval {
                start: &row.effective_at,
                end: row.expires_at.as_ref(),
            },
            revoked_at: row.revoked_at.as_ref(),
        },
        vec![
            Relation {
                kind: "granted_to",
                target: &row.grantee,
            },
            Relation {
                kind: "confers_permission",
                target: &permission,
            },
            Relation {
                kind: "applies_to_scope",
                target: resource,
            },
        ],
    )?;
    Ok(grant)
}

fn generated_address(member: &SnapshotDocuments, id: &str) -> Result<Address, SnapshotError> {
    Address::new(&member.snapshot.repo, id).ok_or(SnapshotError::InvalidProjection)
}

/// The empty member of a source, dated by the export that was selected.
fn source_member(repo: &str, item: &SourceEvidence<'_>) -> SnapshotDocuments {
    let revision = item
        .snapshot
        .map_or("unavailable", |snapshot| &snapshot.export_id);
    let observation = item.snapshot.map(|snapshot| Observation {
        observed_at: snapshot.effective_at.clone(),
        fresh_until: snapshot.fresh_until.clone(),
    });
    member(repo, revision, item.coverage, observation.into())
}

fn member(repo: &str, revision: &str, coverage: Coverage, dating: Dating) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: repo.to_owned(),
            revision: revision.to_owned(),
            coverage,
        },
        dating,
        documents: Vec::new(),
    }
}

/// What is known about the age of the approved member of a repository.
struct ApprovedAge {
    dating: Dating,
    is_stale: bool,
}

impl ApprovedAge {
    fn of(approved: &Corpus, repo: &str) -> Self {
        let is_stale = |member: &QueryMember| member.coverage == Coverage::Stale;
        Self {
            dating: approved.observations().remove(repo).into(),
            is_stale: approved
                .members()
                .iter()
                .any(|member| member.repo == repo && is_stale(member)),
        }
    }
}

/// Add a record of a customer repository. A record that takes its tenant from an
/// approved record is only as current as that record.
#[implements("FR-268-AC-26")]
fn add_customer_document(
    documents: &mut Documents,
    address: &Address,
    kind: &'static str,
    fields: Fields<'_>,
    links: Vec<Relation<'_>>,
    age: Option<ApprovedAge>,
) -> Result<(), SnapshotError> {
    let repo = address.repo();
    let target = documents.entry(repo.to_owned()).or_insert_with(|| {
        // The age of the exports behind these records is that of their sources.
        let dating = Dating::MadeForTheQuery;
        member(repo, "entitlement-projection", Coverage::Complete, dating)
    });
    if let Some(age) = age {
        target.dating = age.dating;
        if age.is_stale {
            target.snapshot.coverage = target.snapshot.coverage.max(Coverage::Stale);
        }
    }
    let id = local_id(address).ok_or(SnapshotError::InvalidProjection)?;
    add_document(target, &id, kind, fields, links)
}

fn add_document(
    member: &mut SnapshotDocuments,
    id: &str,
    kind: &'static str,
    fields: Fields<'_>,
    relationships: Vec<Relation<'_>>,
) -> Result<(), SnapshotError> {
    let doc = Document {
        id,
        title: id,
        kind,
        object: kind,
        relationships,
        fields,
    };
    let json = serde_json::to_string(&doc)?;
    let path = PathBuf::from(format!("spec/record-{}.md", member.documents.len()));
    member.documents.push((path, format!("---\n{json}\n---\n")));
    Ok(())
}

fn local_id(address: &Address) -> Option<String> {
    let (_, encoded) = address.as_str().rsplit_once('/')?;
    let mut bytes = encoded.bytes();
    let mut decoded = Vec::with_capacity(encoded.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digits = [bytes.next()?, bytes.next()?];
            decoded.push(u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
}
