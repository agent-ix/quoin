// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 offline scenario and customer export contract tests.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use super::access_modules;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quoin_core::effective_access::{
    AccessDecision, AccessQuery, AccessRequest, Action, CandidateOutcome, Decision, Reason,
};
use quoin_core::entitlement_snapshots::{
    AccessChange, AccountRestriction, AccountStatus, Comparison, Completeness, DRIFT_REPORT_SCHEMA,
    DriftReport, EXPORT_SCHEMA, Finding, Grant, GrantEffect, History, Ingestion, PointReport,
    PreviousPoint, RowChange, Snapshot, SnapshotError, Source, SourceKind, compare,
};
use quoin_jsonschema::SchemaValidator;
use quoin_quire::paths::{
    Address, Corpus, Coverage, Dating, GapCode, Observation, QueryLimits, QueryMember,
    ReportStatus, SnapshotDocuments, UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

const FIXTURES: [(&str, &str); 6] = [
    (
        "directory.json",
        include_str!("../fixtures/entitlement-snapshots/directory.json"),
    ),
    (
        "cloud-0900.json",
        include_str!("../fixtures/entitlement-snapshots/cloud-0900.json"),
    ),
    (
        "cloud-1100.json",
        include_str!("../fixtures/entitlement-snapshots/cloud-1100.json"),
    ),
    (
        "cloud-1200.json",
        include_str!("../fixtures/entitlement-snapshots/cloud-1200.json"),
    ),
    (
        "database.json",
        include_str!("../fixtures/entitlement-snapshots/database.json"),
    ),
    (
        "repository.json",
        include_str!("../fixtures/entitlement-snapshots/repository.json"),
    ),
];
const DIRECTORY: &str = "example/directory";
const CLOUD: &str = "example/cloud";
const DATABASE: &str = "example/database";
const REPOSITORY: &str = "example/repository";
const BEFORE: &str = "2026-12-21T10:00:00Z";
const MID: &str = "2026-12-21T11:00:00Z";
const CAPTURE: &str = "2026-12-21T11:05:00Z";
const AFTER: &str = "2026-12-21T12:00:00Z";

fn at(value: &str) -> UtcTime {
    UtcTime::parse(value).expect("valid fixture time")
}

fn addr(repo: &str, id: &str) -> Address {
    Address::new(repo, id).expect("valid fixture address")
}

fn source(source_kind: SourceKind, authority: &str) -> Source {
    Source {
        source_kind,
        source_authority: authority.to_owned(),
    }
}

fn sources() -> [Source; 4] {
    [
        source(SourceKind::Directory, "cedar-directory"),
        source(SourceKind::CloudIam, "cedar-cloud"),
        source(SourceKind::Database, "cedar-database"),
        source(SourceKind::Repository, "cedar-repository"),
    ]
}

fn fixture(name: &str) -> Snapshot {
    let (_, document) = FIXTURES
        .iter()
        .find(|(file, _)| *file == name)
        .expect("known fixture");
    serde_json::from_str(document).expect("typed export fixture")
}

fn history() -> History {
    let mut history = History::default();
    for (name, _) in FIXTURES {
        assert_eq!(
            history.ingest(fixture(name)).expect("valid export"),
            Ingestion::Added
        );
    }
    history
}

fn roots(scratch: &Path) -> Vec<PathBuf> {
    access_modules::roots(
        scratch,
        &[access_modules::Family {
            package: "agent-ix/spec-objects-governance",
            name: "inventory_distinction",
            verb: "distinguished_from",
            from: &["governed_asset"],
            to: &["governed_asset"],
        }],
    )
}

fn record(
    source: &mut SnapshotDocuments,
    id: &str,
    kind: &str,
    fields: &str,
    relations: &[(&str, &str)],
) {
    let mut yaml = format!("---\nid: {id}\ntitle: {id}\ntype: {kind}\nobject: {kind}\n{fields}\n");
    if !relations.is_empty() {
        yaml.push_str("relationships:\n");
        for (verb, target) in relations {
            use std::fmt::Write as _;
            writeln!(yaml, "  - type: {verb}\n    target: '{target}'").expect("write fixture");
        }
    }
    yaml.push_str("---\n");
    source
        .documents
        .push((PathBuf::from(format!("spec/{id}.md")), yaml));
}

fn member(repo: &str) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: repo.to_owned(),
            revision: "approved-release".to_owned(),
            coverage: Coverage::Complete,
        },
        dating: Dating::Observed(Observation {
            observed_at: at("2026-12-21T09:00:00Z"),
            fresh_until: at("2026-12-22T00:00:00Z"),
        }),
        documents: Vec::new(),
    }
}

fn approved_documents() -> Vec<SnapshotDocuments> {
    let mut directory = member(DIRECTORY);
    record(
        &mut directory,
        "VENDOR",
        "principal",
        "principal_kind: person\naffiliation: external",
        &[],
    );
    let mut cloud = member(CLOUD);
    let mut database = member(DATABASE);
    let mut repository = member(REPOSITORY);
    for member in [&mut cloud, &mut database, &mut repository] {
        record(
            member,
            "CONTROL",
            "asset",
            "tenant: cedar\nasset_type: system",
            &[],
        );
        record(
            member,
            "INVENTORY",
            "governed_asset",
            "asset_kind: system",
            &[],
        );
    }
    record(
        &mut cloud,
        "SECONDARY",
        "asset",
        "tenant: cedar\nasset_type: system",
        &[],
    );
    for (member, verb, end) in [
        (&mut cloud, "read", MID),
        (&mut repository, "review", "2026-12-21T15:00:00Z"),
    ] {
        record(
            member,
            "PERMISSION",
            "permission",
            &format!("tenant: cedar\nverb: {verb}"),
            &[("acts_on", "CONTROL")],
        );
        record(
            member,
            "APPROVED",
            "grant",
            &format!(
                "tenant: cedar\ndecision: allow\nvalidity_interval: {{start: '2026-12-21T09:00:00Z', end: '{end}'}}"
            ),
            &[
                ("granted_to", "ix://example/directory/VENDOR"),
                ("confers_permission", "PERMISSION"),
                ("applies_to_scope", "CONTROL"),
            ],
        );
    }
    vec![directory, cloud, database, repository]
}

struct Setup {
    _scratch: tempfile::TempDir,
    modules: ModuleSelection,
    scope: ScopeRoot,
    approved: Corpus,
}

impl Setup {
    fn new() -> Self {
        Self::with_documents(approved_documents())
    }

    fn with_documents(documents: Vec<SnapshotDocuments>) -> Self {
        let scratch = tempfile::tempdir().expect("test directory");
        let scope = ScopeRoot::open(scratch.path()).expect("open test scope");
        let modules = ModuleSelection::Closed(
            roots(scratch.path())
                .iter()
                .map(ModuleRoot::open)
                .collect::<Result<Vec<_>, _>>()
                .expect("module roots"),
        );
        let approved = Corpus::from_documents(&modules, &scope, documents)
            .expect("module-backed approved releases");
        Self {
            _scratch: scratch,
            modules,
            scope,
            approved,
        }
    }

    fn vendor<'history>(
        &self,
        history: &'history History,
        end: &str,
        begin: &str,
        expected: &[Source],
    ) -> Result<DriftReport<'history>, SnapshotError> {
        self.vendor_cutoffs(
            history,
            [
                (begin, if begin == MID { CAPTURE } else { begin }),
                (end, if end == MID { CAPTURE } else { end }),
            ],
            expected,
        )
    }

    fn vendor_cutoffs<'history>(
        &self,
        history: &'history History,
        points: [(&str, &str); 2],
        expected: &[Source],
    ) -> Result<DriftReport<'history>, SnapshotError> {
        self.vendor_since(&self.approved, history, points, expected)
    }

    /// Compare with an earlier point that has its own approved declarations.
    fn vendor_since<'history>(
        &self,
        earlier: &Corpus,
        history: &'history History,
        [(begin, earlier_cutoff), (end, current_cutoff)]: [(&str, &str); 2],
        expected: &[Source],
    ) -> Result<DriftReport<'history>, SnapshotError> {
        let request = AccessRequest {
            scope: "cedar".to_owned(),
            as_of: at(end),
            query: AccessQuery::FromPrincipal {
                principal: addr(DIRECTORY, "VENDOR"),
            },
            limits: QueryLimits {
                max_depth: 12,
                max_paths: 128,
                max_work: 10_000,
            },
            conditions: Vec::new(),
        };
        compare(
            history,
            &Comparison {
                modules: &self.modules,
                scope: &self.scope,
                sources: expected,
                evaluation: &request,
                known_at: &at(current_cutoff),
                approved: &self.approved,
                previous: Some(PreviousPoint {
                    as_of: &at(begin),
                    known_at: &at(earlier_cutoff),
                    approved: Some(earlier),
                    conditions: &[],
                }),
            },
        )
    }
}

#[test]
#[trace("FR-270-AC-1")]
fn export_schema_and_ingestion_agree_on_the_customer_contract() {
    let schema: Value = serde_json::from_str(EXPORT_SCHEMA).expect("schema JSON");
    let validator = SchemaValidator::compile_vendored(
        Path::new("entitlement-snapshot-v1.schema.json"),
        &schema,
        &[],
    )
    .expect("compiled snapshot schema");
    for (name, json) in FIXTURES {
        let document: Value = serde_json::from_str(json).expect("fixture JSON");
        assert!(validator.is_valid(&document), "{name} contract");
        assert_eq!(
            History::default()
                .ingest(fixture(name))
                .expect("valid import"),
            Ingestion::Added
        );
    }
    let directory: Value = serde_json::from_str(FIXTURES.first().expect("directory fixture").1)
        .expect("directory JSON");
    for (field, value) in [
        ("schema", json!("quoin.entitlement-snapshot/v2")),
        ("token", json!("fixture-no-secret")),
        ("captured_at", json!("2026-12-21T09:00:00+00:00")),
        ("source_kind", json!("repository")),
    ] {
        let mut invalid = directory.clone();
        invalid[field] = value;
        assert!(!validator.is_valid(&invalid), "invalid {field}");
        let result = serde_json::from_value(invalid)
            .ok()
            .and_then(|snapshot| History::default().ingest(snapshot).ok());
        assert_eq!(result, None, "import rejected {field}");
    }
    let mut invalid = fixture("directory.json");
    invalid.captured_at = at("2026-12-21T08:59:59Z");
    assert!(matches!(
        History::default().ingest(invalid),
        Err(SnapshotError::InvalidExport(_))
    ));
}

#[test]
#[trace("FR-270-AC-2")]
fn selection_uses_observation_and_capture_times_and_deduplicates_imports() {
    let mut history = history();
    let mut reordered = fixture("directory.json");
    reordered.accounts.reverse();
    reordered.memberships.reverse();
    assert_eq!(
        history.ingest(reordered).expect("repeat"),
        Ingestion::Repeated
    );
    let mut collision = fixture("directory.json");
    collision.completeness = Completeness::Partial;
    assert!(matches!(
        history.ingest(collision),
        Err(SnapshotError::ConflictingExport(_))
    ));
    let mut conflicting_time = fixture("directory.json");
    conflicting_time.export_id = "different-directory-at-0900".to_owned();
    assert!(matches!(
        history.ingest(conflicting_time),
        Err(SnapshotError::ConflictingObservation(_))
    ));
    let mut later_capture = fixture("cloud-1100.json");
    later_capture.export_id = "cloud-1100-corrected".to_owned();
    later_capture.captured_at = at("2026-12-21T11:10:00Z");
    assert_eq!(
        history
            .ingest(later_capture)
            .expect("same observation, later capture"),
        Ingestion::Added
    );
    let mut other_tenant = fixture("cloud-1100.json");
    other_tenant.tenant = "birch".to_owned();
    other_tenant.grants.clear();
    assert_eq!(
        history.ingest(other_tenant).expect("tenant-qualified key"),
        Ingestion::Added
    );
    let mut other_authority = fixture("cloud-1100.json");
    other_authority.source_authority = "cedar-cloud-secondary".to_owned();
    other_authority.grants.clear();
    assert_eq!(
        history
            .ingest(other_authority)
            .expect("source-qualified key"),
        Ingestion::Added
    );
    let cloud = [source(SourceKind::CloudIam, "cedar-cloud")];
    for (observation, cutoff, expected) in [
        (BEFORE, AFTER, "cloud-0900"),
        (MID, MID, "cloud-0900"),
        (MID, CAPTURE, "cloud-1100"),
        (MID, "2026-12-21T11:09:59Z", "cloud-1100"),
        (MID, "2026-12-21T11:10:00Z", "cloud-1100-corrected"),
        (AFTER, AFTER, "cloud-1200"),
    ] {
        let selected = history
            .select("cedar", &cloud, &at(observation), &at(cutoff))
            .expect("select");
        let evidence = selected.first().expect("expected authority");
        assert_eq!(
            evidence.snapshot.expect("eligible export").export_id,
            expected
        );
        assert_eq!(evidence.coverage, Coverage::Complete);
    }
    for (tenant, authority, count) in [
        ("birch", "cedar-cloud", 0),
        ("cedar", "cedar-cloud-secondary", 0),
        ("cedar", "cedar-cloud", 3),
    ] {
        let source = [source(SourceKind::CloudIam, authority)];
        let result = history
            .select(tenant, &source, &at(MID), &at(CAPTURE))
            .expect("isolated population");
        let export = result
            .first()
            .and_then(|row| row.snapshot)
            .expect("eligible observation");
        assert_eq!(export.export_id, "cloud-1100");
        assert_eq!(export.grants.len(), count, "{tenant} {authority}");
    }
}

#[test]
#[trace("FR-270-AC-3", "FR-270-AC-4")]
fn approval_and_configuration_diverge_without_a_policy_commit() {
    let setup = Setup::new();
    let history = history();
    let report = setup
        .vendor(&history, MID, BEFORE, &sources())
        .expect("entitlement report");
    let previous = report.previous.as_ref().expect("earlier point");
    assert_eq!(previous.approved.members, report.current.approved.members);
    assert_eq!(report.current.bindings.len(), 3);
    assert!(
        report
            .current
            .bindings
            .iter()
            .any(|binding| binding.governed_asset == addr(REPOSITORY, "INVENTORY"))
    );
    assert!(
        report
            .current
            .bindings
            .iter()
            .any(|binding| binding.governed_asset == addr(CLOUD, "INVENTORY"))
    );
    let configured = &report.current.configured.decisions;
    let read = configured
        .iter()
        .find(|item| item.action == Action::Operational("read".to_owned()))
        .expect("nested and direct cloud grants");
    assert_eq!(read.target, addr(CLOUD, "CONTROL"));
    assert_eq!(read.decision, Decision::Allow);
    assert!(
        read.candidates
            .iter()
            .any(|candidate| candidate.outcome == CandidateOutcome::Inapplicable)
    );
    assert!(read.candidates.iter().any(|candidate| {
        candidate.outcome == CandidateOutcome::Allow
            && candidate
                .path
                .hops
                .iter()
                .any(|hop| hop.step == "membership")
    }));
    assert!(
        report
            .current
            .grant_origins
            .values()
            .any(|origin| origin.row_id == "cloud-direct-read" && origin.export_id == "cloud-1100")
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::MissingRemoval { access } if access.action == "read"))
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::WidenedPermission { access } if access.action == "operate"))
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::OverdueMembership { edge } if edge.origin.row_id == "vendor-membership"))
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::OrphanedAccount { principal, .. } if principal == &addr(DIRECTORY, "ORPHAN")))
    );
    assert!(
        report
            .row_changes
            .iter()
            .any(|delta| delta.id == "cloud-command" && delta.change == RowChange::Added)
    );
    assert!(
        report
            .access_changes
            .iter()
            .any(|delta| delta.access.action == "operate" && delta.change == AccessChange::Added)
    );
    assert!(
        !report
            .access_changes
            .iter()
            .any(|delta| delta.access.action == "read")
    );
}

#[test]
#[trace("FR-270-AC-3", "FR-270-AC-5")]
fn a_changed_asset_link_cannot_establish_revocation() {
    let setup = Setup::new();
    let mut history = History::default();
    for name in [
        "directory.json",
        "cloud-0900.json",
        "cloud-1100.json",
        "database.json",
        "repository.json",
    ] {
        history.ingest(fixture(name)).expect("source");
    }
    let mut changed = fixture("cloud-1200.json");
    for grant in &mut changed.grants {
        grant.asset.security_asset = addr(CLOUD, "SECONDARY");
    }
    let mut invalid = changed.clone();
    invalid
        .grants
        .first_mut()
        .expect("grant")
        .asset
        .governed_asset = addr(CLOUD, "CONTROL");
    assert!(matches!(
        setup.vendor(
            &{
                let mut history = History::default();
                history.ingest(invalid).expect("export");
                history
            },
            AFTER,
            MID,
            &sources()
        ),
        Err(SnapshotError::InvalidBinding(_))
    ));

    history.ingest(changed).expect("rebound source");
    let report = setup
        .vendor(&history, AFTER, BEFORE, &sources())
        .expect("binding report");
    assert_eq!(report.binding_changes.len(), 1);
    let change = report.binding_changes.first().expect("changed binding");
    assert_eq!(change.before.security_asset, addr(CLOUD, "CONTROL"));
    assert_eq!(change.after.security_asset, addr(CLOUD, "SECONDARY"));
    assert!(
        report
            .access_changes
            .iter()
            .any(|delta| delta.access.action == "read"
                && delta.access.security_asset == addr(CLOUD, "CONTROL")
                && delta.change == AccessChange::RemovalUnproven)
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::WithdrawalUnproven { access } if access.action == "read"
            && access.security_asset == addr(CLOUD, "CONTROL")))
    );
    assert!(
        !report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::MissingRemoval { access } if access.action == "read"))
    );
}

fn cloud_read<'report>(point: &'report PointReport<'_>) -> &'report AccessDecision {
    point
        .configured
        .decisions
        .iter()
        .find(|decision| {
            decision.target == addr(CLOUD, "CONTROL")
                && decision.action == Action::Operational("read".to_owned())
        })
        .expect("cloud read decision")
}

#[test]
#[trace("FR-270-AC-3")]
fn projection_preserves_the_authored_groups_tenant_boundary() {
    let history = history();
    for (tenant, expected, reason) in [
        ("tenant: birch", Decision::Deny, Reason::TenantMismatch),
        ("", Decision::Unknown, Reason::UnverifiedTenant),
    ] {
        let mut documents = approved_documents();
        let directory = documents
            .iter_mut()
            .find(|member| member.snapshot.repo == DIRECTORY)
            .expect("approved directory");
        record(directory, "OPERATORS", "access_group", tenant, &[]);
        let setup = Setup::with_documents(documents);
        let report = setup
            .vendor(&history, MID, BEFORE, &sources())
            .expect("tenant-qualified evaluation");
        let decision = cloud_read(&report.current);
        assert_eq!(decision.decision, expected);
        assert!(
            decision
                .candidates
                .iter()
                .any(|candidate| candidate.reasons.contains(&reason))
        );
        assert!(
            !report
                .current
                .findings
                .iter()
                .any(|finding| matches!(finding,
            Finding::MissingRemoval { access } if access.action == "read"))
        );
    }
}

#[test]
#[trace("FR-270-AC-4", "FR-270-AC-5")]
fn disabled_and_disputed_accounts_qualify_configured_allowances() {
    let setup = Setup::new();
    let mut history = history();
    let mut disabled = fixture("directory.json");
    disabled.export_id = "directory-disabled".to_owned();
    disabled.effective_at = at(MID);
    disabled.captured_at = at(CAPTURE);
    disabled
        .accounts
        .iter_mut()
        .find(|account| account.principal == addr(DIRECTORY, "VENDOR"))
        .expect("vendor account")
        .status = AccountStatus::Disabled;
    history
        .ingest(disabled)
        .expect("disabled account observation");
    let report = setup
        .vendor(&history, MID, BEFORE, &sources())
        .expect("covered disabled account");
    assert_eq!(
        cloud_read(report.previous.as_ref().expect("earlier point")).decision,
        Decision::Allow
    );
    assert_eq!(cloud_read(&report.current).decision, Decision::Deny);
    assert!(
        cloud_read(&report.current)
            .candidates
            .iter()
            .any(|candidate| candidate.outcome == CandidateOutcome::Allow)
    );
    assert_eq!(
        report
            .current
            .account_restrictions
            .get(&addr(DIRECTORY, "VENDOR")),
        Some(&AccountRestriction::Disabled)
    );
    assert!(
        report
            .access_changes
            .iter()
            .any(|change| change.access.action == "read"
                && change.change == AccessChange::RemovalUnproven)
    );
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::WithdrawalUnproven { access } if access.action == "read"))
    );

    let mut active = fixture("directory.json");
    active.source_authority = "secondary-directory".to_owned();
    history
        .ingest(active)
        .expect("contrary account observation");
    let expected = [
        sources().as_slice(),
        &[source(SourceKind::Directory, "secondary-directory")],
    ]
    .concat();
    let report = setup
        .vendor(&history, MID, BEFORE, &expected)
        .expect("conflicting account states");
    assert_eq!(cloud_read(&report.current).decision, Decision::Unknown);
    assert_eq!(
        report
            .current
            .account_restrictions
            .get(&addr(DIRECTORY, "VENDOR")),
        Some(&AccountRestriction::Uncertain)
    );
    assert!(
        report
            .access_changes
            .iter()
            .any(|change| change.access.action == "read"
                && change.change == AccessChange::RemovalUnproven)
    );
}

#[test]
#[trace("FR-270-AC-5")]
fn revocation_requires_fresh_complete_coverage_and_the_last_path_to_end() {
    let setup = Setup::new();
    let history = history();
    let complete = setup
        .vendor(&history, AFTER, MID, &sources())
        .expect("fresh, complete history");
    assert!(
        complete
            .access_changes
            .iter()
            .any(|delta| delta.access.action == "read" && delta.change == AccessChange::Removed)
    );
    let cloud = complete
        .current
        .sources
        .iter()
        .find(|source| source.source.source_kind == SourceKind::CloudIam)
        .expect("cloud source")
        .snapshot
        .expect("cloud export");
    assert!(
        cloud
            .grants
            .iter()
            .any(|grant| grant.id == "cloud-nested-read" && grant.revoked_at == Some(at(AFTER)))
    );

    for coverage in [Coverage::Partial, Coverage::Stale] {
        let mut covered_history = History::default();
        for name in [
            "directory.json",
            "cloud-1100.json",
            "database.json",
            "repository.json",
        ] {
            covered_history
                .ingest(fixture(name))
                .expect("initial export");
        }
        let mut export = fixture("cloud-1200.json");
        match coverage {
            Coverage::Partial => export.completeness = Completeness::Partial,
            Coverage::Stale => {
                export.captured_at = at("2026-12-21T11:59:58Z");
                export.effective_at = at("2026-12-21T11:59:58Z");
                export.fresh_until = at("2026-12-21T11:59:59Z");
                export
                    .grants
                    .retain(|grant| grant.id != "cloud-nested-read");
            }
            Coverage::Complete | Coverage::Unavailable => unreachable!(),
        }
        covered_history.ingest(export).expect("incomplete evidence");
        let report = setup
            .vendor(&covered_history, AFTER, MID, &sources())
            .expect("qualified evidence");
        assert!(
            report
                .current
                .sources
                .iter()
                .any(|source| source.source.source_kind == SourceKind::CloudIam
                    && source.coverage == coverage)
        );
        assert!(
            report
                .access_changes
                .iter()
                .any(|delta| delta.access.action == "read"
                    && delta.change == AccessChange::RemovalUnproven)
        );
    }
}

#[test]
#[trace("FR-270-AC-5")]
fn omission_cannot_hide_directory_paths_or_prove_removal() {
    let setup = Setup::new();
    let mut history = History::default();
    for name in [
        "cloud-0900.json",
        "cloud-1100.json",
        "database.json",
        "repository.json",
    ] {
        history.ingest(fixture(name)).expect("application export");
    }
    let mut directory = fixture("directory.json");
    directory.captured_at = at(AFTER);
    history.ingest(directory).expect("late directory export");
    let missing = setup
        .vendor_cutoffs(&history, [(BEFORE, AFTER), (MID, CAPTURE)], &sources())
        .expect("missing authority");
    assert_eq!(
        cloud_read(missing.previous.as_ref().expect("earlier point")).decision,
        Decision::Allow
    );
    assert!(
        missing
            .current
            .sources
            .iter()
            .any(|source| source.coverage == Coverage::Unavailable)
    );
    assert_eq!(missing.current.configured.absence, Decision::Unknown);
    assert!(
        missing
            .access_changes
            .iter()
            .any(|delta| delta.access.action == "read"
                && delta.before == Decision::Allow
                && delta.after == Decision::Unknown
                && delta.change == AccessChange::RemovalUnproven)
    );
    let mut without_directory: Vec<_> = sources()
        .into_iter()
        .filter(|source| source.source_kind != SourceKind::Directory)
        .collect();
    assert!(matches!(
        setup.vendor(&history, MID, BEFORE, &without_directory),
        Err(SnapshotError::InvalidQuery(
            "the expected sources must include a directory"
        ))
    ));
    without_directory.push(source(SourceKind::Directory, "unrelated-directory"));
    assert!(matches!(
        setup.vendor(&history, MID, BEFORE, &without_directory),
        Err(SnapshotError::OmittedDirectory { origin, .. })
            if origin.source_authority == "cedar-directory"
    ));
}

#[test]
#[trace("FR-268-AC-26")]
fn approved_records_decide_only_the_points_that_their_observation_covers() {
    let history = history();
    let configured = |report: &DriftReport<'_>| {
        serde_json::to_value(&report.current.configured).expect("configured report")
    };
    let setup = Setup::new();
    let covered = setup
        .vendor(&history, MID, BEFORE, &sources())
        .expect("covered points");
    assert_eq!(covered.current.approved.status, ReportStatus::Complete);
    let access = &covered.current.configured;
    assert_eq!(access.status, ReportStatus::Complete, "{:#?}", access.gaps);
    assert!(
        access
            .observations
            .contains_key("quoin-entitlements/source-0")
    );

    let ended = Dating::Observed(Observation {
        observed_at: at("2026-12-21T09:00:00Z"),
        fresh_until: at(MID),
    });
    for (dating, code, is_earlier_known) in [
        (Dating::NotStated, GapCode::MissingField, false),
        (ended, GapCode::StaleSource, true),
    ] {
        let mut documents = approved_documents();
        for member in &mut documents {
            member.dating = dating.clone();
        }
        let setup = Setup::with_documents(documents);
        let report = setup
            .vendor(&history, MID, BEFORE, &sources())
            .expect("uncovered approvals");
        let approved = &report.current.approved;
        assert_eq!(approved.absence, Decision::Unknown, "{code:?}");
        assert_eq!(approved.status, ReportStatus::Partial, "{code:?}");
        assert!(
            approved
                .decisions
                .iter()
                .all(|entry| entry.decision == Decision::Unknown),
            "{code:?}"
        );
        for repo in [DIRECTORY, CLOUD, DATABASE, REPOSITORY] {
            assert!(
                approved
                    .gaps
                    .iter()
                    .any(|gap| gap.code == code && gap.repo.as_deref() == Some(repo)),
                "{code:?}: {:#?}",
                approved.gaps
            );
        }
        let earlier = &report.previous.as_ref().expect("earlier point").approved;
        assert_eq!(
            earlier.status == ReportStatus::Complete,
            is_earlier_known,
            "{code:?}: {:#?}",
            earlier.gaps
        );
        // The approved records give the assets their tenant.
        let access = &report.current.configured;
        assert_eq!(access.absence, Decision::Unknown, "{code:?}");
        assert_eq!(access.status, ReportStatus::Partial, "{code:?}");
        assert_ne!(configured(&report), configured(&covered), "{code:?}");
        assert!(
            access
                .gaps
                .iter()
                .any(|gap| gap.code == code && gap.repo.as_deref() == Some(CLOUD)),
            "{code:?}: {:#?}",
            access.gaps
        );
    }
}

#[test]
#[trace("FR-268-AC-26")]
fn an_approved_tenant_of_unknown_or_past_age_decides_no_configured_access() {
    let history = history();
    let ended = Dating::Observed(Observation {
        observed_at: at("2026-12-21T09:00:00Z"),
        fresh_until: at(MID),
    });
    for (dating, coverage) in [
        (Some(Dating::NotStated), Coverage::Complete),
        (Some(ended), Coverage::Complete),
        (None, Coverage::Stale),
    ] {
        for tenant in ["tenant: cedar", "tenant: birch"] {
            let mut documents = approved_documents();
            let directory = documents
                .iter_mut()
                .find(|member| member.snapshot.repo == DIRECTORY)
                .expect("approved directory");
            record(directory, "OPERATORS", "access_group", tenant, &[]);
            directory.snapshot.coverage = coverage;
            if let Some(dating) = dating.clone() {
                directory.dating = dating;
            }
            let setup = Setup::with_documents(documents);
            let report = setup
                .vendor(&history, MID, BEFORE, &sources())
                .expect("a group of unknown age");
            let access = &report.current.configured;
            let case = format!("{tenant} {coverage:?} {dating:?}");
            assert_eq!(access.status, ReportStatus::Partial, "{case}");
            assert_eq!(access.absence, Decision::Unknown, "{case}");
            assert_eq!(
                cloud_read(&report.current).decision,
                Decision::Unknown,
                "{case}"
            );
            assert!(
                access
                    .gaps
                    .iter()
                    .any(|gap| gap.repo.as_deref() == Some(DIRECTORY)),
                "{case}: {:#?}",
                access.gaps
            );
        }
    }
}

struct CliFixture {
    scratch: tempfile::TempDir,
    modules: Vec<PathBuf>,
    request: Value,
}

/// Write approved members below `directory`, and give the request's list of them.
fn write_members(directory: &Path, name: &str, documents: Vec<SnapshotDocuments>) -> Vec<Value> {
    let mut members = Vec::new();
    for (index, member) in documents.into_iter().enumerate() {
        let root = format!("{name}-{index}");
        for (path, document) in member.documents {
            let path = directory.join(&root).join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("member directory");
            fs::write(path, document).expect("approved fixture");
        }
        members.push(json!({
            "snapshot": member.snapshot,
            "observation": member.dating.observation(),
            "root": root,
        }));
    }
    members
}

impl CliFixture {
    fn new() -> Self {
        Self::with_documents(approved_documents())
    }

    fn with_documents(documents: Vec<SnapshotDocuments>) -> Self {
        let scratch = tempfile::tempdir().expect("test request directory");
        let modules = roots(scratch.path());
        let members = write_members(scratch.path(), "approved", documents);
        for (name, content) in FIXTURES {
            fs::write(scratch.path().join(name), content).expect("local customer export");
        }
        let request = json!({
            "evaluation": {
                "scope": "cedar", "as_of": MID,
                "query": { "kind": "from_principal", "principal": "ix://example/directory/VENDOR" },
                "limits": { "max_depth": 12, "max_paths": 128, "max_work": 10000 }
            },
            "known_at": CAPTURE,
            "approved_members": members,
            "exports": FIXTURES.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            "sources": sources(),
            "previous": { "as_of": BEFORE, "known_at": BEFORE }
        });
        Self {
            scratch,
            modules,
            request,
        }
    }

    fn run(&self) -> std::process::Output {
        let path = self.scratch.path().join("request.json");
        fs::write(&path, self.request.to_string()).expect("local request");
        let mut cli = Command::new(env!("CARGO_BIN_EXE_quoin"));
        cli.arg("entitlement-snapshots").arg("--request").arg(&path);
        for module in &self.modules {
            cli.arg("--module").arg(module);
        }
        cli.output().expect("run Quoin")
    }

    /// Give the earlier point approved members of its own.
    fn since(&mut self, documents: Vec<SnapshotDocuments>) {
        let members = write_members(self.scratch.path(), "earlier", documents);
        self.request["previous"]["approved_members"] = json!(members);
    }

    fn add_export(&mut self, name: &str, snapshot: &Snapshot) {
        self.write_export(name, snapshot);
        let exports = self.request["exports"].as_array_mut();
        exports.expect("exports").push(json!(name));
    }

    fn replace_head_export(&self, snapshot: &Snapshot) {
        self.write_export("cloud-1200.json", snapshot);
    }

    fn write_export(&self, name: &str, snapshot: &Snapshot) {
        let bytes = serde_json::to_vec(snapshot).expect("encode snapshot observation");
        fs::write(self.scratch.path().join(name), bytes).expect("write export");
    }
}

fn report_validator() -> SchemaValidator {
    let contract: Value = serde_json::from_str(DRIFT_REPORT_SCHEMA).expect("report schema JSON");
    let export: Value = serde_json::from_str(EXPORT_SCHEMA).expect("export schema JSON");
    let export_uri = export["$id"]
        .as_str()
        .expect("export schema URI")
        .to_owned();
    SchemaValidator::compile_vendored(
        Path::new("entitlement-drift-v1.schema.json"),
        &contract,
        &[(&export_uri, export)],
    )
    .expect("compiled release evidence schema")
}

fn read_release_report(output: &std::process::Output, validator: &SchemaValidator) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).expect("entitlement report JSON");
    assert!(validator.is_valid(&report), "v1 release evidence contract");
    report
}

fn json_read_change(report: &Value) -> &Value {
    report["access_changes"]
        .as_array()
        .expect("access changes")
        .iter()
        .find(|change| {
            change["access"]["security_asset"] == "ix://example/cloud/CONTROL"
                && change["access"]["action"] == "read"
        })
        .expect("cloud read transition")
}

#[test]
#[trace("FR-270-AC-6")]
fn cli_returns_offline_evidence_and_rejects_invalid_requests() {
    let mut cli = CliFixture::new();
    let validator = report_validator();
    let report = read_release_report(&cli.run(), &validator);
    assert_eq!(report["schema"], "quoin.entitlement-drift/v1");
    assert_eq!(
        report["current"]["approved"]["schema"],
        "quoin.effective-access/v1"
    );
    let origins = report["current"]["grant_origins"]
        .as_object()
        .expect("mapped sources");
    assert!(origins.values().any(
        |origin| origin["row_id"] == "cloud-direct-read" && origin["export_id"] == "cloud-1100"
    ));
    assert!(
        report["current"]["configured"]["decisions"]
            .as_array()
            .expect("configured decisions")
            .iter()
            .any(|item| item["action"]["value"] == "read"
                && item["candidates"]
                    .as_array()
                    .is_some_and(|paths| paths.len() >= 2))
    );
    cli.request["evaluation"]["as_of"] = json!(AFTER);
    cli.request["known_at"] = json!(AFTER);
    let complete = read_release_report(&cli.run(), &validator);
    let removed = json_read_change(&complete);
    assert_eq!(removed["change"], "removed");
    assert_eq!(removed["before"], "allow");
    assert_eq!(removed["after"], "deny");
    assert_eq!(removed["governed_asset"], "ix://example/cloud/INVENTORY");

    let mut partial = fixture("cloud-1200.json");
    partial.completeness = Completeness::Partial;
    cli.replace_head_export(&partial);
    let unknown = read_release_report(&cli.run(), &validator);
    let unproven = json_read_change(&unknown);
    assert_eq!(unproven["change"], "removal_unproven");
    assert_eq!(unproven["after"], "unknown");
    assert!(
        unknown["current"]["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|finding| {
                finding["kind"] == "withdrawal_unproven" && finding["access"]["action"] == "read"
            })
    );

    let mut rebound = fixture("cloud-1200.json");
    for grant in &mut rebound.grants {
        grant.asset.security_asset = addr(CLOUD, "SECONDARY");
    }
    cli.replace_head_export(&rebound);
    let changed = read_release_report(&cli.run(), &validator);
    let unproven = json_read_change(&changed);
    assert_eq!(unproven["change"], "removal_unproven");
    assert!(unproven["governed_asset"].is_null());
    let binding = changed["binding_changes"]
        .as_array()
        .and_then(|changes| changes.first())
        .expect("changed pair");
    assert_eq!(
        binding["before"]["security_asset"],
        "ix://example/cloud/CONTROL"
    );
    assert_eq!(
        binding["after"]["security_asset"],
        "ix://example/cloud/SECONDARY"
    );

    cli.request["known_at"] = json!("unparseable");
    let invalid = cli.run();
    assert!(!invalid.status.success());
    assert_eq!(invalid.stdout, b"");
    let schema = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["entitlement-snapshots", "--schema"])
        .output()
        .expect("schema command");
    assert!(
        schema.status.success(),
        "{}",
        String::from_utf8_lossy(&schema.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&schema.stdout).expect("CLI schema"),
        serde_json::from_str::<Value>(EXPORT_SCHEMA).expect("vendored schema")
    );
}

/// `cloud-1200.json` with one allowed read, as another export.
fn still_allowed(export_id: &str) -> Snapshot {
    let mut export = fixture("cloud-1200.json");
    export_id.clone_into(&mut export.export_id);
    export
        .grants
        .retain(|grant| grant.id == "cloud-direct-read");
    export.grants.first_mut().expect("read grant").revoked_at = None;
    export
}

/// The ways in which a request can leave an export out, with the refusal.
fn exports_without_a_part() -> [(Snapshot, &'static str); 4] {
    let mut unlisted = still_allowed("cloud-b-1200");
    "cedar-cloud-b".clone_into(&mut unlisted.source_authority);
    let mut other_kind = still_allowed("cloud-as-database");
    other_kind.source_kind = SourceKind::Database;
    let mut directory = fixture("directory.json");
    "cedar-directory-b".clone_into(&mut directory.source_authority);
    let mut tenant = still_allowed("cloud-birch");
    "birch".clone_into(&mut tenant.tenant);
    [
        (
            unlisted,
            "unlisted_entitlement_source: export cloud-b-1200 of cedar-cloud-b (cloud_iam) is not of one of the sources: add the source to `sources`",
        ),
        (
            other_kind,
            "unlisted_entitlement_source: export cloud-as-database of cedar-cloud (database) is not of one of the sources: add the source to `sources`",
        ),
        (
            directory,
            "omitted_entitlement_directory: export directory-0900 of cedar-directory-b (directory) is not of one of the sources: add the source to `sources`",
        ),
        (
            tenant,
            "foreign_entitlement_export: export cloud-birch of cedar-cloud (cloud_iam) is of tenant birch: use one request for each tenant",
        ),
    ]
}

#[test]
#[trace("FR-270-AC-7", "FR-270-AC-8")]
fn an_export_without_a_part_in_the_evaluation_is_refused() {
    let setup = Setup::new();
    let mut answers = Vec::new();
    for (export, refusal) in exports_without_a_part() {
        let mut history = history();
        history.ingest(export).expect("valid export");
        let answer = match setup.vendor(&history, AFTER, BEFORE, &sources()) {
            Err(error) if error.to_string().starts_with(refusal) => continue,
            Err(error) => error.to_string(),
            Ok(report) => {
                let mut changes = report.access_changes.iter();
                let read = changes.find(|delta| delta.access.action == "read");
                format!("a report with read {:?}", read.map(|delta| delta.change))
            }
        };
        answers.push((refusal, answer));
    }
    assert!(
        answers.is_empty(),
        "{answers:#?}: exports without the expected refusal"
    );
}

#[test]
#[trace("FR-270-AC-7", "FR-270-AC-8")]
fn cli_refuses_an_unlisted_export_that_still_allows_the_access() {
    for (export, refusal) in exports_without_a_part() {
        let mut cli = CliFixture::new();
        cli.request["evaluation"]["as_of"] = json!(AFTER);
        cli.request["known_at"] = json!(AFTER);
        cli.add_export("left-out.json", &export);
        let output = cli.run();
        let message = String::from_utf8_lossy(&output.stderr);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "", "{refusal}");
        assert!(!output.status.success(), "{refusal}");
        assert!(message.contains(refusal), "{refusal}: {message}");
    }

    let mut cli = CliFixture::new();
    cli.request["evaluation"]["as_of"] = json!(AFTER);
    cli.request["known_at"] = json!(AFTER);
    let [(export, _), ..] = exports_without_a_part();
    cli.add_export("cloud-b.json", &export);
    let named = cli.request["sources"].as_array_mut().expect("sources");
    named.push(json!({ "source_authority": "cedar-cloud-b", "source_kind": "cloud_iam" }));
    let output = cli.run();
    let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
    let of_read = |list: &Value, members: &[&str]| {
        let rows = list.as_array().expect("list").iter();
        rows.filter(|row| row["access"]["action"] == "read")
            .map(|row| members.iter().map(|name| row[*name].clone()).collect())
            .collect::<Vec<Value>>()
    };
    assert_eq!(
        of_read(&report["current"]["findings"], &["kind"]),
        [json!(["widened_permission"]), json!(["missing_removal"])]
    );
    // The added source has no export at the earlier point, which is unknown.
    assert_eq!(
        of_read(&report["access_changes"], &["before", "after", "change"]),
        [json!(["unknown", "allow", "decision_changed"])]
    );
}

#[test]
#[trace("FR-270-AC-6", "FR-270-AC-7")]
fn cli_refuses_a_request_that_it_would_read_in_part() {
    let source = json!({ "source_authority": "cedar-cloud", "source_kind": "cloud_iam" });
    let member = json!({ "repo": "example/empty", "revision": "1", "coverage": "complete" });
    for (pointer, name, value, refusal) in [
        ("", "source", json!([]), "unknown field"),
        ("/evaluation", "tenant", json!("cedar"), "unknown field"),
        ("/evaluation/query", "asset", json!("x"), "unknown field"),
        ("/previous", "sources", json!([]), "unknown field"),
        ("/previous", "exports", json!([]), "unknown field"),
        (
            "/sources",
            "-",
            source,
            "tenant, sources or knowledge cutoff",
        ),
        (
            "/approved_members",
            "-",
            json!({ "snapshot": member }),
            "invalid_snapshot: example/empty",
        ),
    ] {
        let mut cli = CliFixture::new();
        match cli.request.pointer_mut(pointer).expect("request member") {
            Value::Array(list) => list.push(value),
            parent => parent[name] = value,
        }
        let output = cli.run();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{pointer} {name}");
        assert_eq!(output.stdout, b"", "{pointer} {name}");
        assert!(message.contains(refusal), "{pointer} {name}: {message}");
    }
}

#[test]
#[trace("FR-270-AC-9")]
fn an_older_observation_than_the_previous_one_proves_no_removal() {
    let setup = Setup::new();
    let mut history = History::default();
    // The export of 12:00 is later than both points, and no error.
    for name in [
        "directory.json",
        "cloud-1200.json",
        "database.json",
        "repository.json",
    ] {
        history.ingest(fixture(name)).expect("source");
    }
    let mut ended = still_allowed("cloud-0900");
    ended.effective_at = at("2026-12-21T09:00:00Z");
    ended.captured_at = ended.effective_at.clone();
    ended.grants.clear();
    history.ingest(ended).expect("observation without access");
    let mut allowed = still_allowed("cloud-0930");
    allowed.effective_at = at("2026-12-21T09:30:00Z");
    allowed.captured_at = at("2026-12-21T11:30:00Z");
    history.ingest(allowed).expect("later one with access");

    // The earlier point knows the export of 09:30. The current one does not.
    let report = setup
        .vendor_cutoffs(&history, [(BEFORE, AFTER), (MID, CAPTURE)], &sources())
        .expect("report");
    let selected = |point: &PointReport<'_>| {
        let mut sources = point.sources.iter();
        let cloud = sources.find(|row| row.source.source_kind == SourceKind::CloudIam);
        let export = cloud.and_then(|row| row.snapshot).expect("cloud export");
        export.export_id.clone()
    };
    assert_eq!(selected(&report.current), "cloud-0900");
    assert_eq!(
        selected(report.previous.as_ref().expect("earlier point")),
        "cloud-0930"
    );
    let changes: Vec<_> = report
        .access_changes
        .iter()
        .map(|delta| (delta.access.action.as_str(), delta.change))
        .collect();
    assert_eq!(changes, [("read", AccessChange::RemovalUnproven)]);
    let rows: Vec<_> = report
        .row_changes
        .iter()
        .map(|delta| (delta.id.as_str(), delta.change))
        .collect();
    assert_eq!(rows, [("cloud-direct-read", RowChange::RemovalUnproven)]);
    assert!(
        report
            .current
            .findings
            .iter()
            .any(|finding| matches!(finding,
        Finding::WithdrawalUnproven { access } if access.action == "read"))
    );
}

/// The approved declarations with these directory groups and their tenants.
fn with_groups(groups: &[(&str, &str)]) -> Setup {
    Setup::with_documents(documents_with(groups))
}

fn documents_with(groups: &[(&str, &str)]) -> Vec<SnapshotDocuments> {
    let mut documents = approved_documents();
    let mut members = documents.iter_mut();
    let directory = members.find(|member| member.snapshot.repo == DIRECTORY);
    let directory = directory.expect("approved directory");
    for (group, tenant) in groups {
        // The published type requires the owner. Ownership gives no access.
        let owner = [("owned_by_principal", "VENDOR")];
        record(directory, group, "access_group", tenant, &owner);
    }
    documents
}

/// The changes of the read access from 10:00 to 11:00, and whether its
/// withdrawal is unproven. Its approval ends at 11:00.
fn read_loss(earlier: &Setup, current: &Setup, history: &History) -> (Vec<AccessChange>, bool) {
    let points = [(BEFORE, BEFORE), (MID, CAPTURE)];
    let report = current
        .vendor_since(&earlier.approved, history, points, &sources())
        .expect("report");
    let changes = report
        .access_changes
        .iter()
        .filter(|delta| delta.access.action == "read")
        .map(|delta| delta.change)
        .collect();
    let mut findings = report.current.findings.iter();
    let withdrawal = findings.any(|finding| {
        matches!(finding, Finding::WithdrawalUnproven { access } if access.action == "read")
    });
    (changes, withdrawal)
}

#[test]
#[trace("FR-270-AC-10")]
fn a_group_that_moves_to_another_tenant_proves_no_removal() {
    let cedar = with_groups(&[("OPERATORS", "tenant: cedar")]);
    let birch = with_groups(&[("OPERATORS", "tenant: birch")]);
    let history = history();
    // The direct grant ends at the current point. That of the group goes on.
    assert_eq!(
        read_loss(&cedar, &birch, &history),
        (vec![AccessChange::RemovalUnproven], true)
    );
    assert_eq!(
        read_loss(&birch, &birch, &history),
        (vec![AccessChange::Removed], false)
    );
}

#[test]
#[trace("FR-270-AC-10")]
fn a_moved_group_with_a_new_grant_proves_no_removal() {
    let mut history = History::default();
    for (name, _) in FIXTURES {
        let mut export = fixture(name);
        if name == "cloud-0900.json" {
            export
                .grants
                .retain(|grant| grant.id != "cloud-nested-read");
        }
        history.ingest(export).expect("valid export");
    }
    let birch = with_groups(&[("OPERATORS", "tenant: birch")]);
    // Without an approved record, the group is of the requested tenant.
    for earlier in [with_groups(&[("OPERATORS", "tenant: cedar")]), Setup::new()] {
        assert_eq!(
            read_loss(&earlier, &birch, &history),
            (vec![AccessChange::RemovalUnproven], true)
        );
    }
}

#[test]
#[trace("FR-270-AC-10")]
fn a_moved_group_beside_one_without_a_tenant_proves_no_removal() {
    let earlier = with_groups(&[("OPERATORS", "tenant: cedar")]);
    let current = with_groups(&[("OPERATORS", "tenant: birch"), ("VENDORS", "")]);
    assert_eq!(
        read_loss(&earlier, &current, &history()),
        (vec![AccessChange::RemovalUnproven], true)
    );
}

/// A request without earlier approved members. The direct grant of the read access has
/// ended. The grant to `OPERATORS`, now a group of another tenant, goes on.
fn left_through_a_foreign_group() -> CliFixture {
    CliFixture::with_documents(documents_with(&[("OPERATORS", "tenant: birch")]))
}

fn read_withdrawal_is_unproven(report: &Value) -> bool {
    let findings = report["current"]["findings"].as_array();
    findings.expect("findings").iter().any(|finding| {
        finding["kind"] == "withdrawal_unproven" && finding["access"]["action"] == "read"
    })
}

#[test]
#[trace("FR-270-AC-13")]
fn cli_proves_no_loss_through_a_foreign_group_without_earlier_approved_members() {
    let output = left_through_a_foreign_group().run();
    let report = read_release_report(&output, &report_validator());
    assert_eq!(
        json_read_change(&report)["change"],
        "removal_unproven",
        "the group can have been of the evaluated tenant at the earlier point"
    );
    assert!(read_withdrawal_is_unproven(&report));

    let message = read_advice(&output);
    assert!(message.contains("it is not proven that"), "{message}");
}

/// The message of the only diagnostic, which is about the read access.
fn read_advice(output: &std::process::Output) -> String {
    let advice: Value = serde_json::from_slice(&output.stderr).expect("diagnostics on stderr");
    let advice = advice.as_array().expect("a list of diagnostics");
    assert_eq!(advice.len(), 1, "{advice:?}");
    assert_eq!(advice[0]["code"], "earlier_approved_members_needed");
    assert_eq!(
        advice[0]["context"],
        json!({
            "principal": "ix://example/directory/VENDOR",
            "security_asset": "ix://example/cloud/CONTROL",
            "action": "read"
        })
    );
    let message = advice[0]["message"].as_str().expect("a message");
    assert!(message.contains("another tenant"), "{message}");
    assert!(
        message.contains("give previous.approved_members"),
        "{message}"
    );
    message.to_owned()
}

#[test]
#[trace("FR-270-AC-13")]
fn cli_reads_the_loss_from_earlier_approved_members_or_from_ended_grants() {
    let validator = report_validator();
    for (tenant, change, is_unproven) in [
        ("tenant: cedar", "removal_unproven", true),
        ("tenant: birch", "removed", false),
    ] {
        let mut cli = left_through_a_foreign_group();
        cli.since(documents_with(&[("OPERATORS", tenant)]));
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        assert_eq!(json_read_change(&report)["change"], change, "{tenant}");
        assert_eq!(read_withdrawal_is_unproven(&report), is_unproven);
        assert_eq!(output.stderr, b"", "{tenant}");
    }

    // Revoked at the current point, as the direct grant is.
    let cli = left_through_a_foreign_group();
    let mut export = fixture("cloud-1100.json");
    grant(&mut export, "cloud-nested-read").revoked_at = Some(at(MID));
    cli.write_export("cloud-1100.json", &export);
    let output = cli.run();
    let report = read_release_report(&output, &validator);
    assert_eq!(json_read_change(&report)["change"], "removed");
    assert!(!read_withdrawal_is_unproven(&report));
    assert_eq!(output.stderr, b"");
}

/// A request without earlier approved members. The read access has one grant, to
/// `OPERATORS`, now a group of another tenant. It is active at the earlier point and
/// revoked at the current one.
fn only_through_a_foreign_group() -> CliFixture {
    with_only_nested_read(left_through_a_foreign_group())
}

/// Leave only the grant to `OPERATORS` for the read access, and end it between the points.
fn with_only_nested_read(cli: CliFixture) -> CliFixture {
    for name in ["cloud-0900.json", "cloud-1100.json"] {
        let mut export = fixture(name);
        export
            .grants
            .retain(|grant| grant.id != "cloud-direct-read");
        if name == "cloud-1100.json" {
            grant(&mut export, "cloud-nested-read").revoked_at = Some(at(MID));
        }
        cli.write_export(name, &export);
    }
    cli
}

/// How the read access changed, if the report shows a change.
fn read_change(report: &Value) -> Option<&Value> {
    let changes = report["access_changes"].as_array().expect("access changes");
    let mut changes = changes.iter();
    let change = changes.find(|change| change["access"]["action"] == "read")?;
    Some(&change["change"])
}

#[test]
#[trace("FR-270-AC-14")]
fn cli_names_an_earlier_access_that_it_cannot_judge() {
    let validator = report_validator();
    let output = only_through_a_foreign_group().run();
    let report = read_release_report(&output, &validator);
    assert_eq!(read_change(&report), None);
    assert!(!read_withdrawal_is_unproven(&report));
    let message = read_advice(&output);
    assert!(message.contains("at the previous point"), "{message}");

    for (tenant, change) in [
        ("tenant: cedar", Some(&json!("removed"))),
        ("tenant: birch", None),
    ] {
        let mut cli = only_through_a_foreign_group();
        cli.since(documents_with(&[("OPERATORS", tenant)]));
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        assert_eq!(read_change(&report), change, "{tenant}");
        assert_eq!(output.stderr, b"", "{tenant}");
    }
}

#[test]
#[trace("FR-270-AC-14")]
fn cli_gives_no_advice_on_an_earlier_access_that_is_closed_anyway() {
    let revoked: EditGrants = |export| {
        grant(export, "cloud-nested-read").revoked_at = Some(at("2026-12-21T09:00:00Z"));
    };
    let denied: EditGrants = |export| {
        let mut denial = grant(export, "cloud-nested-read").clone();
        "cloud-deny-read".clone_into(&mut denial.id);
        denial.grantee = addr(DIRECTORY, "VENDOR");
        denial.decision = GrantEffect::Deny;
        export.grants.push(denial);
    };
    let denied_to_group: EditGrants = |export| {
        let mut denial = grant(export, "cloud-nested-read").clone();
        "cloud-deny-operators".clone_into(&mut denial.id);
        denial.decision = GrantEffect::Deny;
        export.grants.push(denial);
    };
    let as_denial: EditGrants = |export| {
        grant(export, "cloud-nested-read").decision = GrantEffect::Deny;
    };
    let disabled: EditGrants = |export| {
        for account in &mut export.accounts {
            account.status = AccountStatus::Disabled;
        }
    };
    let validator = report_validator();
    for (what, name, edit) in [
        ("the grant was revoked", "cloud-0900.json", revoked),
        ("a denial applied", "cloud-0900.json", denied),
        (
            "a denial goes through the same group",
            "cloud-0900.json",
            denied_to_group,
        ),
        ("the grant is a denial", "cloud-0900.json", as_denial),
        ("the account was disabled", "directory.json", disabled),
    ] {
        let cli = only_through_a_foreign_group();
        let text = fs::read(cli.scratch.path().join(name)).expect("export");
        let mut export = serde_json::from_slice(&text).expect("snapshot");
        edit(&mut export);
        cli.write_export(name, &export);
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        assert_eq!(read_change(&report), None, "{what}");
        assert_eq!(output.stderr, b"", "{what}");
    }
}

/// The vendor is in `VENDORS`, and `VENDORS` is in `OPERATORS`. Both are now groups of
/// another tenant. A denial to one of them stands beside an allowance to the other.
#[test]
#[trace("FR-270-AC-14")]
fn cli_names_an_earlier_access_only_if_no_denial_shares_its_foreign_groups() {
    let validator = report_validator();
    for (allowed, denied, is_named) in [
        // If only `VENDORS` was of the evaluated tenant, the access was open.
        ("VENDORS", "OPERATORS", true),
        ("OPERATORS", "VENDORS", false),
    ] {
        let cli = with_only_nested_read(CliFixture::with_documents(documents_with(&[
            ("OPERATORS", "tenant: birch"),
            ("VENDORS", "tenant: birch"),
        ])));
        let mut export = fixture("cloud-0900.json");
        export
            .grants
            .retain(|grant| grant.id != "cloud-direct-read");
        let mut denial = grant(&mut export, "cloud-nested-read").clone();
        "cloud-deny-read".clone_into(&mut denial.id);
        denial.grantee = addr(DIRECTORY, denied);
        denial.decision = GrantEffect::Deny;
        grant(&mut export, "cloud-nested-read").grantee = addr(DIRECTORY, allowed);
        export.grants.push(denial);
        cli.write_export("cloud-0900.json", &export);
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        assert_eq!(read_change(&report), None, "{denied}");
        if is_named {
            let message = read_advice(&output);
            assert!(message.contains("at the previous point"), "{message}");
        } else {
            assert_eq!(output.stderr, b"", "{denied}");
        }
    }
}

/// A change of one export.
type EditGrants = fn(&mut Snapshot);

fn grant<'export>(export: &'export mut Snapshot, id: &str) -> &'export mut Grant {
    let mut grants = export.grants.iter_mut();
    grants.find(|grant| grant.id == id).expect("cloud grant")
}

/// Deny the read access to the vendor from 10:30 on.
fn deny_read(export: &mut Snapshot) {
    let mut denial = grant(export, "cloud-direct-read").clone();
    "cloud-deny-read".clone_into(&mut denial.id);
    denial.decision = GrantEffect::Deny;
    denial.effective_at = at("2026-12-21T10:30:00Z");
    denial.revoked_at = None;
    export.grants.push(denial);
}

#[test]
#[trace("FR-270-AC-12")]
fn a_denial_an_expiry_or_a_later_start_proves_a_removal() {
    let cedar = with_groups(&[("OPERATORS", "tenant: cedar")]);
    let birch = with_groups(&[("OPERATORS", "tenant: birch")]);
    let removed = (vec![AccessChange::Removed], false);
    let unproven = (vec![AccessChange::RemovalUnproven], true);
    let deny: EditGrants = deny_read;
    let expire: EditGrants = |export| {
        for id in ["cloud-direct-read", "cloud-nested-read"] {
            let grant = grant(export, id);
            grant.revoked_at = None;
            grant.expires_at = Some(at(MID));
        }
    };
    let start_later: EditGrants = |export| {
        grant(export, "cloud-nested-read").effective_at = at("2026-12-21T11:00:01Z");
    };
    let revoke_denial: EditGrants = |export| {
        deny_read(export);
        grant(export, "cloud-deny-read").revoked_at = Some(at(MID));
    };
    for (what, edit, current, expected) in [
        ("an active denial", deny, &cedar, &removed),
        ("an active denial, moved group", deny, &birch, &removed),
        ("an expiry", expire, &cedar, &removed),
        ("a later start", start_later, &cedar, &removed),
        (
            "a revoked denial, moved group",
            revoke_denial,
            &birch,
            &unproven,
        ),
    ] {
        let mut history = History::default();
        for (name, _) in FIXTURES {
            let mut export = fixture(name);
            if name == "cloud-1100.json" {
                edit(&mut export);
            }
            history.ingest(export).expect("valid export");
        }
        assert_eq!(&read_loss(&cedar, current, &history), expected, "{what}");
    }
}

#[test]
#[trace("FR-270-AC-11")]
fn cli_names_an_export_that_its_times_leave_out() {
    let mut cli = CliFixture::new();
    let mut ended = fixture("cloud-1100.json");
    ended.grants.retain(|grant| grant.id == "cloud-direct-read");
    cli.write_export("cloud-1100.json", &ended);
    let mut correction = still_allowed("cloud-1100-corrected");
    correction.effective_at = at(MID);
    correction.captured_at = at("2026-12-21T11:10:00Z");
    cli.add_export("cloud-1100-corrected.json", &correction);
    let left_out = |report: &Value| -> Vec<Value> {
        let findings = report["current"]["findings"].as_array().expect("findings");
        findings
            .iter()
            .filter(|finding| finding["kind"] == "export_not_used")
            .cloned()
            .collect()
    };
    let named = |export_id: &str, reason: &str| {
        json!({
            "kind": "export_not_used",
            "source": { "source_authority": "cedar-cloud", "source_kind": "cloud_iam" },
            "export_id": export_id,
            "reason": reason
        })
    };
    let later = named("cloud-1200", "effective_after_as_of");

    let validator = report_validator();
    let report = read_release_report(&cli.run(), &validator);
    assert_eq!(json_read_change(&report)["change"], "removed");
    assert_eq!(
        left_out(&report),
        [
            named("cloud-1100-corrected", "captured_after_known_at"),
            later.clone()
        ]
    );

    cli.request["known_at"] = json!("2026-12-21T11:10:00Z");
    let report = read_release_report(&cli.run(), &validator);
    assert_eq!(left_out(&report), [later]);
    let mut findings = report["current"]["findings"]
        .as_array()
        .expect("findings")
        .iter();
    assert!(findings.any(|finding| {
        finding["kind"] == "missing_removal" && finding["access"]["action"] == "read"
    }));
}

#[test]
#[trace("FR-270-AC-15", "FR-270-AC-16")]
fn cli_names_a_withdrawal_that_later_approved_members_cannot_judge() {
    let validator = report_validator();
    for is_ended_by_exports in [false, true] {
        for (observed_at, is_judged) in [("2026-12-21T09:00:00Z", true), (MID, false)] {
            let mut documents = approved_documents();
            for member in &mut documents {
                member.dating = Dating::Observed(Observation {
                    observed_at: at(observed_at),
                    fresh_until: at("2026-12-22T00:00:00Z"),
                });
            }
            let cli = CliFixture::with_documents(documents);
            if is_ended_by_exports {
                let mut export = fixture("cloud-1100.json");
                grant(&mut export, "cloud-nested-read").revoked_at = Some(at(MID));
                cli.write_export("cloud-1100.json", &export);
            }
            let case = format!("{observed_at} ended: {is_ended_by_exports}");
            let output = cli.run();
            let report = read_release_report(&output, &validator);
            let findings = report["current"]["findings"].as_array();
            let is_missing = findings.expect("findings").iter().any(|finding| {
                finding["kind"] == "missing_removal" && finding["access"]["action"] == "read"
            });
            assert_eq!(is_missing, is_judged && !is_ended_by_exports, "{case}");
            let expected = if is_judged {
                json!([])
            } else {
                unjudged_read("withdrawal_unjudged")
            };
            assert_eq!(unjudged(&report), &expected, "{case}");
            if is_judged {
                assert_eq!(output.stderr, b"", "{case}");
                continue;
            }
            let advice: Value =
                serde_json::from_slice(&output.stderr).expect("diagnostics on stderr");
            let advice = advice.as_array().expect("a list of diagnostics");
            assert_eq!(advice.len(), 1, "{case}: {advice:?}");
            assert_eq!(advice[0]["code"], "earlier_approved_members_needed");
            assert_eq!(
                advice[0]["context"],
                json!({
                    "principal": "ix://example/directory/VENDOR",
                    "security_asset": "ix://example/cloud/CONTROL",
                    "action": "read"
                })
            );
            let message = advice[0]["message"].as_str().expect("a message");
            assert!(message.contains("was withdrawn"), "{message}");
            assert!(
                message.contains("give previous.approved_members"),
                "{message}"
            );
        }
    }
}

/// The accesses that the report itself calls unjudged.
fn unjudged(report: &Value) -> &Value {
    &report["unjudged_accesses"]
}

fn unjudged_read(reason: &str) -> Value {
    json!([{
        "access": {
            "principal": "ix://example/directory/VENDOR",
            "security_asset": "ix://example/cloud/CONTROL",
            "action": "read"
        },
        "reason": reason
    }])
}

#[test]
#[trace("FR-270-AC-16")]
fn cli_report_lists_the_accesses_that_it_cannot_judge() {
    let validator = report_validator();
    for (cli, reason) in [
        (left_through_a_foreign_group(), "loss_unproven"),
        (only_through_a_foreign_group(), "previous_access_unjudged"),
    ] {
        let report = read_release_report(&cli.run(), &validator);
        assert_eq!(unjudged(&report), &unjudged_read(reason));
        let mut without = report.clone();
        without
            .as_object_mut()
            .expect("report")
            .remove("unjudged_accesses");
        assert!(!validator.is_valid(&without), "the schema requires it");
    }

    let mut cli = only_through_a_foreign_group();
    cli.since(documents_with(&[("OPERATORS", "tenant: cedar")]));
    let report = read_release_report(&cli.run(), &validator);
    assert_eq!(unjudged(&report), &json!([]));

    let mut cli = left_through_a_foreign_group();
    cli.request
        .as_object_mut()
        .expect("request")
        .remove("previous");
    let report = read_release_report(&cli.run(), &validator);
    assert_eq!(unjudged(&report), &json!([]));
}

#[test]
#[trace("FR-270-AC-17")]
fn cli_names_a_late_correction_of_the_previous_point() {
    let mut cli = CliFixture::new();
    let mut correction = fixture("cloud-0900.json");
    correction.export_id = "cloud-0900-corrected".to_owned();
    correction.captured_at = at("2026-12-21T11:10:00Z");
    cli.add_export("cloud-0900-corrected.json", &correction);
    cli.request["known_at"] = json!("2026-12-21T11:10:00Z");

    let report = read_release_report(&cli.run(), &report_validator());
    let findings = report["previous"]["findings"].as_array().expect("findings");
    let named: Vec<&Value> = findings
        .iter()
        .filter(|finding| finding["kind"] == "export_not_used")
        .collect();
    assert_eq!(
        named,
        [&json!({
            "kind": "export_not_used",
            "source": { "source_authority": "cedar-cloud", "source_kind": "cloud_iam" },
            "export_id": "cloud-0900-corrected",
            "reason": "captured_after_known_at"
        })]
    );
}

/// Tracked by PLAT-3552: a hundred unapproved accesses gave an empty list of findings.
#[test]
#[trace("FR-270-AC-18")]
fn cli_names_an_evaluation_that_a_limit_cut_short() {
    let stopped = |point: &Value| -> Vec<Value> {
        let findings = point["findings"].as_array().expect("findings").iter();
        findings
            .filter(|finding| finding["kind"] == "evaluation_stopped")
            .cloned()
            .collect()
    };
    let validator = report_validator();
    let mut cli = CliFixture::new();
    let enough = cli.run();
    let report = read_release_report(&enough, &validator);
    assert_eq!(stopped(&report["current"]), Vec::<Value>::new());
    assert_eq!(stopped(&report["previous"]), Vec::<Value>::new());
    assert!(!String::from_utf8_lossy(&enough.stderr).contains("cut short"));

    cli.request["evaluation"]["limits"]["max_work"] = json!(1);
    let output = cli.run();
    let report = read_release_report(&output, &validator);
    for point in ["current", "previous"] {
        assert_eq!(
            stopped(&report[point]),
            [
                json!({"kind": "evaluation_stopped", "evaluation": "approved", "limits": ["max_work"]}),
                json!({"kind": "evaluation_stopped", "evaluation": "configured", "limits": ["max_work"]}),
            ],
            "{point}"
        );
    }
    let advice = String::from_utf8_lossy(&output.stderr);
    for point in ["current", "previous"] {
        let line = format!("the configured access of the {point} point is cut short at max_work");
        assert!(advice.contains(&line), "{advice}");
    }
    assert!(advice.contains("raise evaluation.limits"), "{advice}");
}

/// Tracked by PLAT-3552: a partial, an old and a missing export of an application gave
/// an empty list of findings and no word.
#[test]
#[trace("FR-270-AC-19")]
fn cli_names_a_source_without_a_fresh_and_complete_export() {
    let validator = report_validator();
    let not_covered = |cli: &CliFixture| {
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        let findings = report["current"]["findings"]
            .as_array()
            .expect("findings")
            .clone();
        let found: Vec<Value> = (findings.into_iter())
            .filter(|finding| finding["kind"] == "source_not_covered")
            .collect();
        (found, String::from_utf8_lossy(&output.stderr).into_owned())
    };
    let whole = CliFixture::new();
    let (found, said) = not_covered(&whole);
    assert_eq!(found, Vec::<Value>::new());
    assert!(!said.contains("does not cover"), "{said}");

    let (name, text) = FIXTURES.last().expect("an export");
    let export: Value = serde_json::from_str(text).expect("JSON");
    let source = json!({
        "source_authority": export["source_authority"], "source_kind": export["source_kind"],
    });
    let mut partial = export.clone();
    partial["completeness"] = json!("partial");
    let mut old = export.clone();
    old["fresh_until"] = json!(MID);
    for (changed, coverage, words) in [
        (Some(partial), "partial", "is partial"),
        (Some(old), "stale", "is too old"),
        (None, "unavailable", "the request has no export of it"),
    ] {
        let mut cli = CliFixture::new();
        if let Some(changed) = &changed {
            fs::write(cli.scratch.path().join(name), changed.to_string()).expect("export");
        } else {
            let exports = cli.request["exports"].as_array_mut().expect("exports");
            exports.retain(|listed| listed != name);
        }
        let (found, said) = not_covered(&cli);
        let mut expected = json!({
            "kind": "source_not_covered", "source": source, "coverage": coverage,
        });
        if changed.is_some() {
            expected["export_id"] = export["export_id"].clone();
        }
        assert_eq!(found, [expected], "{coverage}");
        assert!(
            said.contains("does not cover") && said.contains(words),
            "{said}"
        );
    }
}

/// Tracked by PLAT-3552: an unapproved access that stands in a partial export was in
/// no finding, only the source was.
#[test]
#[trace("FR-270-AC-20")]
fn cli_names_an_access_beyond_approval_that_stands_in_a_partial_or_old_export() {
    let validator = report_validator();
    let of_kind = |cli: &CliFixture, kind: &str| {
        let output = cli.run();
        let report = read_release_report(&output, &validator);
        let findings = report["current"]["findings"].as_array().expect("findings");
        let named = findings.iter().filter(|finding| finding["kind"] == kind);
        let named: Vec<_> = named.map(|finding| finding["access"].clone()).collect();
        (named, String::from_utf8_lossy(&output.stderr).into_owned())
    };
    let whole = CliFixture::new();
    let (beyond, _) = of_kind(&whole, "widened_permission");
    assert_ne!(beyond, Vec::<Value>::new());
    let (open, _) = of_kind(&whole, "widening_unproven");
    assert_eq!(open, Vec::<Value>::new(), "each export is whole");

    let (name, text) = FIXTURES.last().expect("an export");
    for (member, value) in [
        ("completeness", json!("partial")),
        ("fresh_until", json!(MID)),
    ] {
        let mut export: Value = serde_json::from_str(text).expect("JSON");
        export[member] = value;
        let cli = CliFixture::new();
        fs::write(cli.scratch.path().join(name), export.to_string()).expect("export");
        assert_eq!(of_kind(&cli, "widened_permission").0, Vec::<Value>::new());
        let (open, said) = of_kind(&cli, "widening_unproven");
        for access in &beyond {
            assert!(open.contains(access), "{member}: {open:?}");
        }
        assert!(said.contains("is widening_unproven"), "{said}");
    }
}
