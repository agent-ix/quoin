// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-270 offline scenario and customer export contract tests.

#![allow(
    clippy::expect_used,
    reason = "fixture preparation and result assertions"
)]

mod access_modules;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quoin_core::effective_access::{
    AccessQuery, AccessRequest, Action, CandidateOutcome, Decision,
};
use quoin_core::entitlement_snapshots::{
    AccessChange, Comparison, Completeness, DriftReport, EXPORT_SCHEMA, Finding, History,
    Ingestion, PreviousPoint, RowChange, Snapshot, SnapshotError, Source, SourceKind, compare,
};
use quoin_jsonschema::SchemaValidator;
use quoin_quire::paths::{
    Address, Corpus, Coverage, QueryLimits, QueryMember, SnapshotDocuments, UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

const FIXTURES: [(&str, &str); 6] = [
    (
        "directory.json",
        include_str!("fixtures/entitlement-snapshots/directory.json"),
    ),
    (
        "cloud-0900.json",
        include_str!("fixtures/entitlement-snapshots/cloud-0900.json"),
    ),
    (
        "cloud-1100.json",
        include_str!("fixtures/entitlement-snapshots/cloud-1100.json"),
    ),
    (
        "cloud-1200.json",
        include_str!("fixtures/entitlement-snapshots/cloud-1200.json"),
    ),
    (
        "database.json",
        include_str!("fixtures/entitlement-snapshots/database.json"),
    ),
    (
        "repository.json",
        include_str!("fixtures/entitlement-snapshots/repository.json"),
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
        let scratch = tempfile::tempdir().expect("test directory");
        let scope = ScopeRoot::open(scratch.path()).expect("open test scope");
        let modules = ModuleSelection::Closed(
            roots(scratch.path())
                .iter()
                .map(ModuleRoot::open)
                .collect::<Result<Vec<_>, _>>()
                .expect("module roots"),
        );
        let approved = Corpus::from_documents(&modules, &scope, approved_documents())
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
                known_at: &at(if end == MID { CAPTURE } else { end }),
                approved: &self.approved,
                previous: Some(PreviousPoint {
                    as_of: &at(begin),
                    known_at: &at(if begin == MID { CAPTURE } else { begin }),
                    approved: &self.approved,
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
    let cloud = [source(SourceKind::CloudIam, "cedar-cloud")];
    for (observation, cutoff, expected) in [
        (BEFORE, AFTER, "cloud-0900"),
        (MID, MID, "cloud-0900"),
        (MID, CAPTURE, "cloud-1100"),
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
        .vendor(&history, AFTER, MID, &sources())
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

    let expected = [
        sources().as_slice(),
        &[source(SourceKind::Directory, "missing-directory")],
    ]
    .concat();
    let missing = setup
        .vendor(&history, AFTER, MID, &expected)
        .expect("missing authority");
    assert!(
        missing
            .current
            .sources
            .iter()
            .any(|source| source.coverage == Coverage::Unavailable)
    );
    assert_eq!(missing.current.configured.absence, Decision::Unknown);
    assert!(
        !missing
            .access_changes
            .iter()
            .any(|delta| delta.change == AccessChange::Removed)
    );
}

#[test]
#[trace("FR-270-AC-6")]
fn cli_returns_offline_evidence_and_rejects_invalid_requests() {
    let scratch = tempfile::tempdir().expect("test request directory");
    let modules = roots(scratch.path());
    let mut members = Vec::new();
    for (index, member) in approved_documents().into_iter().enumerate() {
        let root = format!("approved-{index}");
        for (path, document) in member.documents {
            let path = scratch.path().join(&root).join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("member directory");
            fs::write(path, document).expect("approved fixture");
        }
        members.push(json!({ "snapshot": member.snapshot, "root": root }));
    }
    for (name, content) in FIXTURES {
        fs::write(scratch.path().join(name), content).expect("local customer export");
    }
    let mut request = json!({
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
    let path = scratch.path().join("request.json");
    let run = |request: &Value| {
        fs::write(&path, request.to_string()).expect("local request");
        let mut cli = Command::new(env!("CARGO_BIN_EXE_quoin"));
        cli.arg("entitlement-snapshots").arg("--request").arg(&path);
        for module in &modules {
            cli.arg("--module").arg(module);
        }
        cli.output().expect("run Quoin")
    };
    let output = run(&request);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).expect("entitlement report JSON");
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
    request["known_at"] = json!("unparseable");
    let invalid = run(&request);
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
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
