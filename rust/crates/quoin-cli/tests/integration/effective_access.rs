// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Acceptance tests with fixture or explicitly supplied published module roots.

#![allow(clippy::expect_used, reason = "fixture and result assertions")]

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use ix_trace_rs::trace;
use quoin_core::effective_access::{
    AccessQuery, AccessReport, AccessRequest, Action, AdministrativeAction, ApprovalFinding,
    ApprovalFindingKind, CandidateOutcome, ConditionInput, Decision, Reason, evaluate, review,
};
use quoin_quire::paths::{
    Address, Corpus, Coverage, Dating, GapCode, Observation, Occurrence, QueryLimits, QueryMember,
    ReportStatus, SnapshotDocuments, SnapshotRoot, Truncation, UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

use super::access_modules;

const ID: &str = "example/identity";
const PLANT: &str = "example/facility";
const START: &str = "2026-12-21T09:00:00Z";
const AT: &str = "2026-12-21T10:00:00Z";
const INTERVAL: &str =
    "validity_interval: {start: '2026-12-21T01:00:00-08:00', end: '2026-12-21T11:00:00.000000Z'}";

fn addr(repo: &str, id: &str) -> Address {
    Address::new(repo, id).expect("fixture address")
}

fn record(
    source: &mut SnapshotDocuments,
    kind: &str,
    id: &str,
    fields: &str,
    relations: &[(&str, &str)],
) {
    let mut yaml = format!("---\nid: {id}\ntitle: {id}\ntype: {kind}\nobject: {kind}\n{fields}\n");
    if !relations.is_empty() {
        yaml.push_str("relationships:\n");
        for (verb, target) in relations {
            writeln!(yaml, "  - type: {verb}\n    target: '{target}'").expect("write relation");
        }
    }
    yaml.push_str("---\n");
    source
        .documents
        .push((PathBuf::from(format!("spec/{id}.md")), yaml));
}

fn at(text: &str) -> UtcTime {
    UtcTime::parse(text).expect("fixture time")
}

/// The whole day of the fixture.
fn observation() -> Observation {
    Observation {
        observed_at: at("2026-12-21T00:00:00Z"),
        fresh_until: at("2026-12-22T00:00:00Z"),
    }
}

fn member(repo: &str, coverage: Coverage) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: repo.to_owned(),
            revision: if repo == ID {
                "directory-21"
            } else {
                "facility-7"
            }
            .to_owned(),
            coverage,
        },
        dating: Dating::Observed(observation()),
        documents: Vec::new(),
    }
}

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent fixture changes are combined by scenarios"
)]
struct Facts {
    remove_nested: bool,
    deny: bool,
    end_direct: bool,
    condition: bool,
    cross_tenant: bool,
    approval: Option<&'static str>,
    org_scope: bool,
}

fn fixture(coverage: Coverage, facts: &Facts) -> Vec<SnapshotDocuments> {
    let mut identity = member(ID, coverage);
    let mut plant = member(PLANT, Coverage::Complete);
    for id in ["VENDOR", "OWNER", "ADMIN"] {
        record(
            &mut identity,
            "principal",
            id,
            "principal_kind: person\naffiliation: external",
            &[],
        );
    }
    record(
        &mut identity,
        "organizational_unit",
        "UNIT",
        "unit_kind: department",
        &[],
    );
    record(
        &mut identity,
        "access_group",
        "VENDORS",
        "tenant: cedar",
        &[("owned_by_principal", "OWNER"), ("has_member", "VENDOR")],
    );
    record(
        &mut identity,
        "access_group",
        "DUTY",
        if facts.cross_tenant {
            "tenant: birch"
        } else {
            "tenant: cedar"
        },
        &[("owned_by_principal", "OWNER"), ("has_member", "VENDORS")],
    );
    record(
        &mut plant,
        "asset",
        "TURBINE",
        "tenant: cedar\nasset_type: hardware",
        &[],
    );
    for verb in ["read", "configure", "operate"] {
        record(
            &mut plant,
            "permission",
            &format!("PERM-{verb}"),
            &format!("tenant: cedar\nverb: {verb}"),
            &[("acts_on", "TURBINE")],
        );
    }
    record(
        &mut plant,
        "role",
        "SERVICE",
        "",
        &[("grants", "PERM-configure")],
    );
    record(
        &mut identity,
        "role_assignment",
        "ASSIGNMENT",
        INTERVAL,
        &[
            ("assigned_principal", "DUTY"),
            ("assigned_role", "ix://example/facility/SERVICE"),
            ("applies_to_scope", "ix://example/facility/TURBINE"),
        ],
    );
    grants(&mut identity, facts);
    delegations(&mut identity);
    vec![identity, plant]
}

fn delegations(identity: &mut SnapshotDocuments) {
    for (id, action, verb, target, revoked) in [
        ("ISSUE", "issue_grant", "administers_grant", "DIRECT", ""),
        (
            "REVOKE",
            "revoke_grant",
            "administers_grant",
            "DIRECT",
            "\nrevoked_at: '2026-12-21T10:00:00Z'",
        ),
        (
            "MEMBERSHIP",
            "maintain_membership",
            "administers_membership",
            "DUTY",
            "",
        ),
    ] {
        record(
            identity,
            "delegation",
            id,
            &format!("tenant: cedar\nadministrative_action: {action}\n{INTERVAL}{revoked}"),
            &[
                ("delegated_from", "ASSIGNMENT"),
                ("delegated_to", "ADMIN"),
                ("applies_to_scope", "UNIT"),
                (verb, target),
            ],
        );
    }
}

fn grants(identity: &mut SnapshotDocuments, facts: &Facts) {
    let asset = "ix://example/facility/TURBINE";
    let read = "ix://example/facility/PERM-read";
    if !facts.remove_nested {
        let condition = if facts.condition {
            "\ncondition: approved_ticket"
        } else {
            ""
        };
        let mut relations = vec![
            ("granted_to", "DUTY"),
            ("confers_permission", read),
            (
                "applies_to_scope",
                if facts.org_scope { "UNIT" } else { asset },
            ),
        ];
        if let Some(approval) = facts.approval {
            relations.extend([
                ("approval_participant", "ix://example/identity/VENDOR"),
                ("approval_participant", approval),
            ]);
        }
        record(
            identity,
            "grant",
            "NESTED",
            &format!("tenant: cedar\ndecision: allow\n{INTERVAL}{condition}"),
            &relations,
        );
    }
    let direct = if facts.end_direct {
        "validity_interval: {start: '2026-12-21T09:00:00Z', end: '2026-12-21T09:59:59.999999Z'}"
    } else {
        INTERVAL
    };
    for (id, verb, decision, interval, revoked) in [
        ("DIRECT", read, "allow", direct, ""),
        (
            "COMMAND",
            "ix://example/facility/PERM-operate",
            "allow",
            INTERVAL,
            "\nrevoked_at: '2026-12-21T11:30:00+01:00'",
        ),
        ("DENIAL", read, "deny", INTERVAL, ""),
    ] {
        if id != "DENIAL" || facts.deny {
            record(
                identity,
                "grant",
                id,
                &format!("tenant: cedar\ndecision: {decision}\n{interval}{revoked}"),
                &[
                    ("granted_to", "VENDOR"),
                    ("confers_permission", verb),
                    ("applies_to_scope", asset),
                ],
            );
        }
    }
}

fn corpus(coverage: Coverage, facts: &Facts) -> Corpus {
    load(fixture(coverage, facts))
}

fn load(sources: Vec<SnapshotDocuments>) -> Corpus {
    load_with(sources, false)
}

/// Load the sources, on request with types that refuse unknown and missing keys.
fn load_with(sources: Vec<SnapshotDocuments>, strict: bool) -> Corpus {
    let scratch = tempfile::tempdir().expect("scope");
    let roots = access_modules::roots(scratch.path(), &[]);
    if strict {
        access_modules::strict(&roots);
    }
    load_from(scratch.path(), &roots, sources)
}

fn load_from(scope: &Path, roots: &[PathBuf], sources: Vec<SnapshotDocuments>) -> Corpus {
    let modules = roots
        .iter()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .expect("fixture module roots");
    Corpus::from_documents(
        &ModuleSelection::Closed(modules),
        &ScopeRoot::open(scope).expect("open scope"),
        sources,
    )
    .expect("load module-backed corpus")
}

fn request(query: AccessQuery, at: &str) -> AccessRequest {
    AccessRequest {
        scope: "cedar".to_owned(),
        as_of: self::at(at),
        query,
        limits: QueryLimits {
            max_depth: 16,
            max_paths: 1000,
            max_work: 10000,
        },
        conditions: Vec::new(),
    }
}

fn vendor(at: &str) -> AccessRequest {
    request(
        AccessQuery::FromPrincipal {
            principal: addr(ID, "VENDOR"),
        },
        at,
    )
}

fn decisions(report: &AccessReport) -> BTreeMap<&str, Decision> {
    report
        .decisions
        .iter()
        .filter_map(|entry| {
            if entry.principal == addr(ID, "VENDOR")
                && entry.target == addr(PLANT, "TURBINE")
                && let Action::Operational(action) = &entry.action
            {
                Some((action.as_str(), entry.decision))
            } else {
                None
            }
        })
        .collect()
}

fn occurrence(
    sources: &[SnapshotDocuments],
    repo: &str,
    id: &str,
    verb: &str,
    target: &str,
    family: &str,
) -> Occurrence {
    let path = format!("spec/{id}.md");
    let source = sources
        .iter()
        .find(|source| source.snapshot.repo == repo)
        .expect("authoring member");
    let (_, raw) = source
        .documents
        .iter()
        .find(|(file, _)| file == Path::new(&path))
        .expect("authoring file");
    let declaration = format!("- type: {verb}\n    target: '{target}'");
    let start = raw.find(&declaration).expect("authored edge");
    let package = if repo == ID { "governance" } else { "security" };
    Occurrence {
        repo: repo.to_owned(),
        revision: source.snapshot.revision.clone(),
        path,
        span: [
            u64::try_from(start).expect("start offset"),
            u64::try_from(start + declaration.len()).expect("end offset"),
        ],
        family: format!("agent-ix/spec-objects-{package}:{family}"),
    }
}

fn expected_paths(sources: &[SnapshotDocuments]) -> BTreeMap<&'static str, Vec<Vec<Occurrence>>> {
    let governance = |id, verb, target| occurrence(sources, ID, id, verb, target, verb);
    let security = |id, verb, target, family| occurrence(sources, PLANT, id, verb, target, family);
    let nested = [
        governance("VENDORS", "has_member", "VENDOR"),
        governance("DUTY", "has_member", "VENDORS"),
    ];
    let grant = |id, subject, permission, resource| {
        vec![
            governance(id, "granted_to", subject),
            governance(id, "confers_permission", permission),
            resource,
        ]
    };
    let read = security("PERM-read", "acts_on", "TURBINE", "acts_on");
    let configure = security("PERM-configure", "acts_on", "TURBINE", "acts_on");
    let operate = security("PERM-operate", "acts_on", "TURBINE", "acts_on");
    BTreeMap::from([
        (
            "read",
            vec![
                grant(
                    "DIRECT",
                    "VENDOR",
                    "ix://example/facility/PERM-read",
                    read.clone(),
                ),
                nested
                    .iter()
                    .cloned()
                    .chain(grant(
                        "NESTED",
                        "DUTY",
                        "ix://example/facility/PERM-read",
                        read,
                    ))
                    .collect(),
            ],
        ),
        (
            "configure",
            vec![
                nested
                    .into_iter()
                    .chain([
                        governance("ASSIGNMENT", "assigned_principal", "DUTY"),
                        governance(
                            "ASSIGNMENT",
                            "assigned_role",
                            "ix://example/facility/SERVICE",
                        ),
                        security("SERVICE", "grants", "PERM-configure", "grants_permission"),
                        configure,
                    ])
                    .collect(),
            ],
        ),
        (
            "operate",
            vec![grant(
                "COMMAND",
                "VENDOR",
                "ix://example/facility/PERM-operate",
                operate,
            )],
        ),
    ])
}

fn assert_paths(
    report: &AccessReport,
    paths: &BTreeMap<&str, Vec<Vec<Occurrence>>>,
    reverse: bool,
) {
    for (verb, expected) in paths {
        let decision = report
            .decisions
            .iter()
            .find(|entry| {
                entry.principal == addr(ID, "VENDOR")
                    && entry.target == addr(PLANT, "TURBINE")
                    && entry.action == Action::Operational((*verb).to_owned())
            })
            .expect("decision for vendor, asset and verb");
        let mut actual: Vec<_> = decision
            .candidates
            .iter()
            .map(|candidate| {
                let mut occurrences: Vec<_> = candidate
                    .path
                    .hops
                    .iter()
                    .map(|hop| hop.occurrence.clone())
                    .collect();
                if reverse {
                    occurrences.reverse();
                }
                occurrences
            })
            .collect();
        actual.sort();
        let mut expected = expected.clone();
        expected.sort();
        assert_eq!(actual, expected, "{verb}, reverse={reverse}");
    }
}

#[test]
#[trace("FR-268-AC-1", "FR-268-AC-2")]
fn both_directions_preserve_independent_grants_and_conflicts() {
    let sources = fixture(Coverage::Complete, &Facts::default());
    let expected = expected_paths(&sources);
    let loaded = load(sources);
    let forward = evaluate(&loaded, &vendor(AT)).expect("forward access");
    let reverse = evaluate(
        &loaded,
        &request(
            AccessQuery::ToResource {
                resource: addr(PLANT, "TURBINE"),
            },
            AT,
        ),
    )
    .expect("reverse access");
    assert!(forward.gaps.is_empty(), "{:#?}", forward.gaps);
    assert!(reverse.gaps.is_empty(), "{:#?}", reverse.gaps);
    assert_eq!(
        decisions(&forward),
        BTreeMap::from([
            ("read", Decision::Allow),
            ("configure", Decision::Allow),
            ("operate", Decision::Allow),
        ])
    );
    assert_eq!(decisions(&forward), decisions(&reverse));
    assert_paths(&forward, &expected, false);
    assert_paths(&reverse, &expected, true);

    for (facts, expected) in [
        (
            Facts {
                remove_nested: true,
                ..Facts::default()
            },
            Decision::Allow,
        ),
        (
            Facts {
                deny: true,
                ..Facts::default()
            },
            Decision::Deny,
        ),
    ] {
        let report =
            evaluate(&corpus(Coverage::Complete, &facts), &vendor(AT)).expect("changed grants");
        assert_eq!(decisions(&report).get("read"), Some(&expected));
        assert_eq!(decisions(&report).get("configure"), Some(&Decision::Allow));
    }
}

#[test]
#[trace("FR-268-AC-3", "FR-268-AC-6")]
fn honors_exact_time_boundaries_and_keeps_authority_separate() {
    let loaded = corpus(Coverage::Complete, &Facts::default());
    for (instant, read, operate) in [
        ("2026-12-21T08:59:59Z", Decision::Deny, Decision::Deny),
        (START, Decision::Allow, Decision::Allow),
        ("2026-12-21T10:30:00Z", Decision::Allow, Decision::Deny),
        ("2026-12-21T11:00:00Z", Decision::Deny, Decision::Deny),
    ] {
        let report = evaluate(&loaded, &vendor(instant)).expect("access time");
        assert_eq!(decisions(&report).get("read"), Some(&read), "{instant}");
        assert_eq!(
            decisions(&report).get("operate"),
            Some(&operate),
            "{instant}"
        );
    }
    for (action, target, at, expected) in [
        (
            AdministrativeAction::IssueGrant,
            "DIRECT",
            AT,
            Decision::Allow,
        ),
        (
            AdministrativeAction::RevokeGrant,
            "DIRECT",
            START,
            Decision::Allow,
        ),
        (
            AdministrativeAction::RevokeGrant,
            "DIRECT",
            AT,
            Decision::Deny,
        ),
        (
            AdministrativeAction::MaintainMembership,
            "DUTY",
            AT,
            Decision::Allow,
        ),
        (
            AdministrativeAction::MaintainMembership,
            "DUTY",
            "2026-12-21T11:00:00Z",
            Decision::Deny,
        ),
    ] {
        let report = evaluate(
            &loaded,
            &request(
                AccessQuery::Administrators {
                    target: addr(ID, target),
                    action,
                },
                at,
            ),
        )
        .expect("administrative access");
        assert_eq!(report.decisions.len(), 1, "{report:#?}");
        let entry = report.decisions.first().expect("delegated decision");
        assert_eq!(entry.principal, addr(ID, "ADMIN"));
        assert_eq!(entry.decision, expected, "{action:?} {at} {report:#?}");
        for id in ["ASSIGNMENT", "UNIT"] {
            assert!(
                report
                    .supporting_paths
                    .values()
                    .flatten()
                    .flat_map(|path| &path.hops)
                    .any(|hop| hop.reached == addr(ID, id)),
                "missing {id}"
            );
        }
    }
}

#[test]
#[trace("FR-268-AC-6")]
fn ownership_alone_grants_no_access() {
    let loaded = corpus(Coverage::Complete, &Facts::default());
    let owner = evaluate(
        &loaded,
        &request(
            AccessQuery::FromPrincipal {
                principal: addr(ID, "OWNER"),
            },
            AT,
        ),
    )
    .expect("owner without an operational path");
    assert_eq!(owner.decisions, []);
    assert_eq!(owner.absence, Decision::Deny);
    let ownership_only = evaluate(
        &loaded,
        &request(
            AccessQuery::Administrators {
                target: addr(ID, "VENDORS"),
                action: AdministrativeAction::MaintainMembership,
            },
            AT,
        ),
    )
    .expect("group with an owner and no delegation");
    let subjects: Vec<_> = ownership_only
        .decisions
        .iter()
        .map(|entry| &entry.principal)
        .collect();
    assert!(subjects.is_empty(), "{subjects:?}");
    assert_eq!(ownership_only.absence, Decision::Deny);
}

#[test]
#[trace("FR-268-AC-4", "FR-268-AC-5")]
fn handles_conditions_tenant_isolation_and_incomplete_searches() {
    let loaded = corpus(
        Coverage::Complete,
        &Facts {
            end_direct: true,
            condition: true,
            ..Facts::default()
        },
    );
    let unknown = evaluate(&loaded, &vendor(AT)).expect("opaque condition");
    assert_eq!(decisions(&unknown).get("read"), Some(&Decision::Unknown));
    for (satisfied, expected) in [(true, Decision::Allow), (false, Decision::Deny)] {
        let mut query = vendor(AT);
        query.conditions.push(ConditionInput {
            grant: addr(ID, "NESTED"),
            condition: "approved_ticket".to_owned(),
            satisfied,
        });
        let report = evaluate(&loaded, &query).expect("condition");
        assert_eq!(decisions(&report).get("read"), Some(&expected));
        assert!(
            report
                .decisions
                .iter()
                .flat_map(|entry| &entry.candidates)
                .any(|candidate| candidate.condition == Some(satisfied))
        );
    }
    let cross = evaluate(
        &corpus(
            Coverage::Complete,
            &Facts {
                end_direct: true,
                cross_tenant: true,
                ..Facts::default()
            },
        ),
        &vendor(AT),
    )
    .expect("cross tenant");
    assert_eq!(decisions(&cross).get("read"), Some(&Decision::Deny));
    assert_eq!(decisions(&cross).get("configure"), Some(&Decision::Deny));
    assert!(
        cross
            .decisions
            .iter()
            .flat_map(|entry| &entry.candidates)
            .any(|candidate| candidate.reasons.contains(&Reason::TenantMismatch))
    );

    let partial = evaluate(&corpus(Coverage::Partial, &Facts::default()), &vendor(AT))
        .expect("partial source");
    assert_eq!(partial.absence, Decision::Unknown);
    assert_eq!(decisions(&partial).get("read"), Some(&Decision::Unknown));
    assert!(
        partial
            .gaps
            .iter()
            .any(|gap| gap.code == GapCode::PartialSource)
    );
    assert!(
        partial
            .decisions
            .iter()
            .flat_map(|entry| &entry.candidates)
            .any(|candidate| candidate.outcome == CandidateOutcome::Allow)
    );
    let mut query = vendor(AT);
    query.limits.max_depth = 0;
    let report = evaluate(&loaded, &query).expect("truncated source");
    assert_eq!(report.absence, Decision::Unknown);
    assert!(report.truncation.contains(&Truncation::MaxDepth));
}

#[test]
#[trace("FR-268-AC-8")]
fn verifies_approval_in_authored_order_and_requires_asset_scope() {
    let loaded = corpus(
        Coverage::Complete,
        &Facts {
            end_direct: true,
            approval: Some("ix://example/identity/ADMIN"),
            ..Facts::default()
        },
    );
    let valid = evaluate(&loaded, &vendor(AT)).expect("approval and scope");
    assert_eq!(decisions(&valid).get("read"), Some(&Decision::Allow));
    let support = valid
        .supporting_paths
        .get(&addr(ID, "NESTED"))
        .expect("grant support");
    let approval_order: Vec<_> = support
        .iter()
        .flat_map(|path| &path.hops)
        .filter(|hop| hop.step == "approval")
        .map(|hop| &hop.reached)
        .collect();
    assert_eq!(
        approval_order,
        vec![&addr(ID, "VENDOR"), &addr(ID, "ADMIN")]
    );
    assert!(
        support
            .iter()
            .flat_map(|path| &path.hops)
            .any(|hop| { hop.step == "grant_scope" && hop.reached == addr(PLANT, "TURBINE") })
    );

    for (facts, reason) in [
        (
            Facts {
                end_direct: true,
                approval: Some("ADMIN"),
                ..Facts::default()
            },
            Reason::UnverifiedApproval,
        ),
        (
            Facts {
                end_direct: true,
                approval: Some("ix://EXAMPLE/identity/VENDOR"),
                ..Facts::default()
            },
            Reason::UnverifiedApproval,
        ),
        (
            Facts {
                end_direct: true,
                org_scope: true,
                ..Facts::default()
            },
            Reason::UnverifiedScope,
        ),
    ] {
        let report =
            evaluate(&corpus(Coverage::Complete, &facts), &vendor(AT)).expect("unknown inputs");
        assert_eq!(decisions(&report).get("read"), Some(&Decision::Unknown));
        assert!(
            report
                .decisions
                .iter()
                .flat_map(|entry| &entry.candidates)
                .any(|candidate| candidate.reasons.contains(&reason))
        );
    }
}

#[test]
#[trace("FR-268-AC-7")]
fn cli_uses_the_same_evaluator_on_named_local_roots() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    let evaluation = vendor(AT);
    let output = run_cli(
        scratch.path(),
        fixture(Coverage::Complete, &Facts::default()),
        "",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let loaded = corpus(Coverage::Complete, &Facts::default());
    let expected = review(
        &loaded,
        evaluate(&loaded, &evaluation).expect("library report"),
    );
    assert_eq!(
        actual,
        serde_json::to_value(expected).expect("encode library report")
    );
}

/// Write `sources` as local snapshots and run `quoin effective-access` on them.
/// The root of each snapshot is `below` in its repository.
fn run_cli(scratch: &Path, sources: Vec<SnapshotDocuments>, below: &str) -> std::process::Output {
    let members: Vec<_> = sources
        .into_iter()
        .enumerate()
        .map(|(index, source)| {
            let root = format!("member-{index}");
            for (path, contents) in source.documents {
                let path = scratch.join(&root).join(path);
                fs::create_dir_all(path.parent().expect("parent")).expect("source directory");
                fs::write(path, contents).expect("source fixture");
            }
            json!({
                "snapshot": source.snapshot,
                "observation": source.dating.observation(),
                "root": format!("{root}/{below}"),
            })
        })
        .collect();
    let path = scratch.join("request.json");
    fs::write(
        &path,
        json!({ "evaluation": vendor(AT), "members": members }).to_string(),
    )
    .expect("write request file");
    let mut cli = Command::new(env!("CARGO_BIN_EXE_quoin"));
    cli.arg("effective-access").arg("--request").arg(&path);
    for root in access_modules::roots(scratch, &[]) {
        cli.arg("--module").arg(root);
    }
    cli.output().expect("run Quoin")
}

#[test]
#[trace("FR-268-AC-31")]
fn a_record_that_lost_its_frontmatter_is_named_and_prose_elsewhere_is_none() {
    let prose = "# Grant\n\nThe vendor reads the telemetry.\n";
    for lost in ["", " \n\t\n", prose] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit_whole(&mut sources, "DIRECT", lost);
        let report = evaluate(&load(sources.clone()), &vendor(AT)).expect("lost record");
        assert_unread(&report, "spec/DIRECT.md");

        let scratch = tempfile::tempdir().expect("snapshot directory");
        let output = run_cli(scratch.path(), sources, "");
        let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
        assert_eq!(actual.get("status"), Some(&json!("partial")), "{lost:?}");
        let gaps = actual
            .get("gaps")
            .map_or_else(String::new, Value::to_string);
        assert!(gaps.contains("partial_source"), "{lost:?}: {gaps}");
        assert!(gaps.contains("spec/DIRECT.md"), "{lost:?}: {gaps}");
    }

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let identity = sources.first_mut().expect("identity export");
    identity
        .documents
        .push((PathBuf::from("docs/notes.md"), prose.to_owned()));
    let report = evaluate(&load(sources), &vendor(AT)).expect("prose outside the records");
    assert!(is_complete(&report), "{:#?}", report.gaps);
}

#[test]
#[trace("FR-268-AC-31")]
fn a_lost_record_is_named_when_the_snapshot_root_is_spec() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let prose = "# Grant\n\nThe vendor reads the telemetry.\n";
    edit_whole(&mut sources, "DIRECT", prose);
    for source in &mut sources {
        for (path, contents) in &mut source.documents {
            if contents == prose {
                *path = PathBuf::from("spec/grants/DIRECT.md");
            }
        }
    }
    let identity = sources.first_mut().expect("identity export");
    identity
        .documents
        .push((PathBuf::from("spec/README.md"), "# Access\n".to_owned()));

    let scratch = tempfile::tempdir().expect("snapshot directory");
    let output = run_cli(scratch.path(), sources, "spec");
    let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    assert_eq!(actual.get("status"), Some(&json!("partial")));
    let gaps = actual
        .get("gaps")
        .map_or_else(String::new, Value::to_string);
    assert!(gaps.contains("partial_source"), "{gaps}");
    assert!(gaps.contains("grants/DIRECT.md"), "{gaps}");
    assert!(!gaps.contains("README.md"), "{gaps}");
}

/// Replace the whole text of the record `id`.
fn edit_whole(sources: &mut [SnapshotDocuments], id: &str, text: &str) {
    let path = PathBuf::from(format!("spec/{id}.md"));
    let (_, raw) = sources
        .iter_mut()
        .flat_map(|source| &mut source.documents)
        .find(|(file, _)| *file == path)
        .expect("fixture declaration");
    text.clone_into(raw);
}

#[test]
#[trace("FR-268-AC-7")]
fn cli_declines_an_invalid_request_without_a_report() {
    let scratch = tempfile::tempdir().expect("request directory");
    let path = scratch.path().join("request.json");
    fs::write(
        &path,
        r#"{"evaluation":{"scope":"cedar","as_of":"yesterday"},"members":[]}"#,
    )
    .expect("write request file");
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .arg("effective-access")
        .arg("--request")
        .arg(path)
        .arg("--module")
        .arg(scratch.path())
        .output()
        .expect("run Quoin");
    assert!(!output.status.success());
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid Quire UTC time"));
}

fn edit(sources: &mut [SnapshotDocuments], repo: &str, id: &str, before: &str, after: &str) {
    let path = PathBuf::from(format!("spec/{id}.md"));
    let source = sources
        .iter_mut()
        .find(|source| source.snapshot.repo == repo)
        .expect("fixture member");
    let (_, raw) = source
        .documents
        .iter_mut()
        .find(|(file, _)| *file == path)
        .expect("fixture declaration");
    assert!(raw.contains(before), "cannot alter {id}: {before}");
    *raw = raw.replacen(before, after, 1);
}

fn has_reason(report: &AccessReport, reason: &Reason) -> bool {
    report
        .decisions
        .iter()
        .flat_map(|entry| &entry.candidates)
        .any(|candidate| {
            candidate.outcome == CandidateOutcome::Unknown && candidate.reasons.contains(reason)
        })
}

#[test]
#[trace("FR-268-AC-3", "FR-268-AC-4")]
fn refuses_malformed_tenant_and_timestamp_inputs() {
    for (before, after, reason) in [
        (
            "tenant: cedar",
            "tenant: \"cedar\\nother\"",
            Reason::UnverifiedTenant,
        ),
        (
            "2026-12-21T01:00:00-08:00",
            "2026-12-21T01:00:00.1234567-08:00",
            Reason::InvalidTime,
        ),
        (
            "2026-12-21T11:00:00.000000Z",
            "2026-12-21T11:00:60Z",
            Reason::InvalidTime,
        ),
        (
            "relationships:",
            "revoked_at: '2026-12-21T10:30:00.1234567Z'\nrelationships:",
            Reason::InvalidTime,
        ),
    ] {
        let mut sources = fixture(
            Coverage::Complete,
            &Facts {
                remove_nested: true,
                ..Facts::default()
            },
        );
        edit(&mut sources, ID, "DIRECT", before, after);
        let report = evaluate(&load(sources), &vendor(AT)).expect("malformed decision input");
        assert_eq!(
            decisions(&report).get("read"),
            Some(&Decision::Unknown),
            "{after}"
        );
        assert!(has_reason(&report, &reason), "{after}: {reason:?}");
        assert_eq!(decisions(&report).get("configure"), Some(&Decision::Allow));
    }
}

#[test]
#[trace("FR-268-AC-3", "FR-268-AC-6")]
fn requires_validity_for_roles_and_the_assignments_that_source_delegations() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    edit(&mut sources, ID, "ASSIGNMENT", INTERVAL, "");
    let loaded = load(sources);
    let operational = evaluate(&loaded, &vendor(AT)).expect("undated operational assignment");
    assert_eq!(
        decisions(&operational).get("configure"),
        Some(&Decision::Unknown)
    );
    assert!(has_reason(&operational, &Reason::InvalidTime));
    let administrative = evaluate(
        &loaded,
        &request(
            AccessQuery::Administrators {
                target: addr(ID, "DIRECT"),
                action: AdministrativeAction::IssueGrant,
            },
            AT,
        ),
    )
    .expect("undated delegation source assignment");
    let candidate = administrative
        .decisions
        .first()
        .expect("retained delegation");
    assert_eq!(candidate.principal, addr(ID, "ADMIN"));
    assert_eq!(candidate.decision, Decision::Unknown);
    assert!(has_reason(&administrative, &Reason::InvalidTime));
}

#[test]
#[trace("FR-268-AC-5")]
fn path_budget_applies_to_each_constituent_traversal() {
    let mut sources = fixture(
        Coverage::Complete,
        &Facts {
            remove_nested: true,
            ..Facts::default()
        },
    );
    let identity = sources
        .iter_mut()
        .find(|source| source.snapshot.repo == ID)
        .expect("directory export");
    identity
        .documents
        .retain(|(path, _)| path != Path::new("spec/COMMAND.md"));
    let mut query = vendor(AT);
    query.limits.max_paths = 1;
    let report = evaluate(&load(sources), &query).expect("per-traversal budget");
    assert_eq!(report.request.limits.max_paths, 1);
    assert_eq!(
        decisions(&report),
        BTreeMap::from([("read", Decision::Allow), ("configure", Decision::Allow)])
    );
    assert_eq!(
        report
            .decisions
            .iter()
            .map(|entry| entry.candidates.len())
            .sum::<usize>(),
        2
    );
    assert!(report.truncation.is_empty(), "{:?}", report.truncation);
    assert_eq!(report.absence, Decision::Deny);
}

#[test]
#[trace("FR-268-AC-9")]
fn rejects_multiple_authored_grant_recipients_or_permissions() {
    for (verb, target) in [
        ("granted_to", "ADMIN"),
        ("confers_permission", "ix://example/facility/PERM-configure"),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(
            &mut sources,
            ID,
            "DIRECT",
            "relationships:",
            &format!("relationships:\n  - type: {verb}\n    target: '{target}'"),
        );
        let report = evaluate(&load(sources), &vendor(AT)).expect("invalid grant cardinality");
        assert_eq!(
            decisions(&report).get("read"),
            Some(&Decision::Unknown),
            "{verb}"
        );
        assert!(has_reason(&report, &Reason::InvalidGrant), "{verb}");
        if verb == "confers_permission" {
            assert_eq!(
                decisions(&report).get("configure"),
                Some(&Decision::Unknown)
            );
        }
    }
}

#[test]
#[trace("FR-268-AC-9")]
fn rejects_malformed_typed_permission_declarations() {
    for (before, after, valid_verb) in [
        (
            "relationships:",
            "relationships:\n  - type: acts_on\n    target: 'SECOND'",
            true,
        ),
        ("relationships:", "resource: legacy\nrelationships:", true),
        ("verb: read", "verb: 'read data'", false),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let plant = sources
            .iter_mut()
            .find(|source| source.snapshot.repo == PLANT)
            .expect("facility export");
        record(
            plant,
            "asset",
            "SECOND",
            "tenant: cedar\nasset_type: hardware",
            &[],
        );
        edit(&mut sources, PLANT, "PERM-read", before, after);
        let report = evaluate(&load(sources), &vendor(AT)).expect("invalid typed permission");
        assert!(has_reason(&report, &Reason::InvalidPermission), "{after}");
        if valid_verb {
            assert_eq!(
                decisions(&report).get("read"),
                Some(&Decision::Unknown),
                "{after}"
            );
        } else {
            assert_eq!(report.absence, Decision::Unknown);
            assert!(
                report
                    .decisions
                    .iter()
                    .any(|entry| entry.action == Action::Unspecified
                        && entry.decision == Decision::Unknown)
            );
        }
    }
}

const OUTSIDE: &str = "example/partners";

fn turbine(at: &str) -> AccessRequest {
    request(
        AccessQuery::ToResource {
            resource: addr(PLANT, "TURBINE"),
        },
        at,
    )
}

fn relation(verb: &str, target: &str) -> String {
    format!("type: {verb}\n    target: '{target}'")
}

fn is_complete(report: &AccessReport) -> bool {
    report.status == ReportStatus::Complete
        && report.gaps.is_empty()
        && report.absence == Decision::Deny
}

fn assert_unknown(report: &AccessReport, context: &str) {
    assert_eq!(report.absence, Decision::Unknown, "{context}");
    assert_eq!(report.status, ReportStatus::Partial, "{context}");
    assert!(
        report
            .decisions
            .iter()
            .all(|entry| entry.decision != Decision::Allow),
        "{context}"
    );
}

/// The references of the gaps of one kind at one repository.
fn references<'a>(report: &'a AccessReport, code: GapCode, repo: &str) -> Vec<&'a str> {
    report
        .gaps
        .iter()
        .filter(|gap| gap.code == code && gap.repo.as_deref() == Some(repo))
        .filter_map(|gap| gap.reference.as_deref())
        .collect()
}

fn assert_outside(report: &AccessReport, repo: &str, author: &str, context: &str) {
    assert_unknown(report, context);
    assert!(
        report
            .gaps
            .iter()
            .any(|gap| gap.code == GapCode::MissingMember && gap.repo.as_deref() == Some(repo)),
        "{context}: {:#?}",
        report.gaps
    );
    let prefix = format!("ix://{repo}/");
    assert!(
        report.gaps.iter().any(|gap| {
            gap.code == GapCode::DanglingTarget
                && gap
                    .reference
                    .as_deref()
                    .is_some_and(|target| target.starts_with(&prefix))
                && gap
                    .occurrence
                    .as_ref()
                    .is_some_and(|at| at.path == format!("spec/{author}.md"))
        }),
        "{context}: {:#?}",
        report.gaps
    );
}

#[test]
#[trace("FR-268-AC-10")]
fn effective_access_omitted_member_is_not_complete() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    assert!(is_complete(
        &evaluate(&load(sources.clone()), &vendor(AT)).expect("every member")
    ));
    sources.retain(|source| source.snapshot.repo == ID);
    let report = evaluate(&load(sources), &vendor(AT)).expect("facility left out");
    assert_eq!(report.decisions, []);
    assert_outside(&report, PLANT, "DIRECT", "facility left out");
}

#[test]
#[trace("FR-268-AC-10", "FR-268-AC-11")]
fn a_reference_to_an_unnamed_repository_is_a_gap_where_the_query_needs_it() {
    let cases = [
        (ID, "DIRECT", "granted_to", "VENDOR", true),
        (ID, "DUTY", "has_member", "VENDORS", true),
        (
            ID,
            "DIRECT",
            "confers_permission",
            "ix://example/facility/PERM-read",
            true,
        ),
        (
            ID,
            "ASSIGNMENT",
            "assigned_role",
            "ix://example/facility/SERVICE",
            true,
        ),
        // Seen from the turbine, the target of a permission is the turbine or
        // another asset.
        (PLANT, "PERM-read", "acts_on", "TURBINE", false),
    ];
    for (repo, id, verb, target, from_resource) in cases {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(
            &mut sources,
            repo,
            id,
            &relation(verb, target),
            &relation(verb, &format!("ix://{OUTSIDE}/ELSEWHERE")),
        );
        let loaded = load(sources);
        let forward = evaluate(&loaded, &vendor(AT)).expect("from the vendor");
        assert_outside(&forward, OUTSIDE, id, verb);
        let reverse = evaluate(&loaded, &turbine(AT)).expect("to the turbine");
        if from_resource {
            assert_outside(&reverse, OUTSIDE, id, verb);
        } else {
            assert!(is_complete(&reverse), "{verb}: {:#?}", reverse.gaps);
        }
    }
}

/// A change of the fixture that names an unnamed repository without need.
type Harmless = (&'static str, fn(&mut Vec<SnapshotDocuments>));

#[test]
#[trace("FR-268-AC-11")]
fn a_reference_that_the_query_does_not_need_leaves_the_answer_complete() {
    fn unread_permission(sources: &mut [SnapshotDocuments]) {
        edit(
            sources,
            ID,
            "DIRECT",
            &relation("confers_permission", "ix://example/facility/PERM-read"),
            &relation("confers_permission", "ix://example/partners/PERM-read"),
        );
    }
    let cases: [Harmless; 7] = [
        ("group owner", |sources| {
            edit(
                sources,
                ID,
                "DUTY",
                &relation("owned_by_principal", "OWNER"),
                &relation("owned_by_principal", "ix://example/partners/OWNER"),
            );
        }),
        ("other tenant", |sources| {
            unread_permission(sources);
            edit(sources, ID, "DIRECT", "tenant: cedar", "tenant: birch");
        }),
        ("expired", |sources| {
            unread_permission(sources);
            edit(
                sources,
                ID,
                "DIRECT",
                "2026-12-21T11:00:00.000000Z",
                "2026-12-21T09:30:00Z",
            );
        }),
        ("revoked", |sources| {
            unread_permission(sources);
            edit(
                sources,
                ID,
                "DIRECT",
                "relationships:",
                "revoked_at: '2026-12-21T10:00:00Z'\nrelationships:",
            );
        }),
        ("false condition", |sources| {
            unread_permission(sources);
            edit(
                sources,
                ID,
                "DIRECT",
                "relationships:",
                "condition: approved_ticket\nrelationships:",
            );
        }),
        ("further scope", |sources| {
            edit(
                sources,
                ID,
                "DIRECT",
                "relationships:",
                "relationships:\n  - type: applies_to_scope\n    target: 'ix://example/partners/SITE'",
            );
        }),
        ("group without a grant", |sources| {
            let identity = sources.first_mut().expect("identity export");
            record(
                identity,
                "access_group",
                "IDLE",
                "tenant: cedar",
                &[
                    ("owned_by_principal", "OWNER"),
                    ("has_member", "ix://example/partners/CREW"),
                ],
            );
        }),
    ];
    for (name, change) in cases {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        change(&mut sources);
        let loaded = load(sources);
        for mut query in [vendor(AT), turbine(AT)] {
            query.conditions.push(ConditionInput {
                grant: addr(ID, "DIRECT"),
                condition: "approved_ticket".to_owned(),
                satisfied: false,
            });
            let report = evaluate(&loaded, &query).expect("complete sources");
            assert!(is_complete(&report), "{name}: {:#?}", report.gaps);
        }
    }
}

#[test]
#[trace("FR-268-AC-10", "FR-268-AC-11")]
fn a_scope_of_another_asset_rules_a_grant_out_for_the_queried_asset_only() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let plant = sources.last_mut().expect("facility export");
    record(plant, "asset", "PUMP", "tenant: cedar", &[]);
    for (verb, before, after) in [
        ("applies_to_scope", "TURBINE", "ix://example/facility/PUMP"),
        (
            "confers_permission",
            "PERM-read",
            "ix://example/partners/PERM-read",
        ),
    ] {
        edit(
            &mut sources,
            ID,
            "DIRECT",
            &relation(verb, &format!("ix://example/facility/{before}")),
            &relation(verb, after),
        );
    }
    let loaded = load(sources);
    let reverse = evaluate(&loaded, &turbine(AT)).expect("to the turbine");
    assert!(is_complete(&reverse), "{:#?}", reverse.gaps);
    let forward = evaluate(&loaded, &vendor(AT)).expect("from the vendor");
    assert_outside(&forward, OUTSIDE, "DIRECT", "the pump is in question too");
}

fn cut(sources: &mut [SnapshotDocuments], id: &str, end: impl Fn(usize) -> usize) {
    let path = PathBuf::from(format!("spec/{id}.md"));
    let (_, raw) = sources
        .iter_mut()
        .flat_map(|source| &mut source.documents)
        .find(|(file, _)| *file == path)
        .expect("fixture declaration");
    raw.truncate(end(raw.len()));
}

fn assert_unread(report: &AccessReport, file: &str) {
    assert_unknown(report, file);
    assert_eq!(references(report, GapCode::PartialSource, ID), [file]);
    let member = report
        .members
        .iter()
        .find(|member| member.repo == ID)
        .expect("identity member");
    assert_eq!(member.coverage, Coverage::Partial);
}

#[test]
#[trace("FR-268-AC-12")]
fn effective_access_cut_record_is_not_complete() {
    let ends: [fn(usize) -> usize; 6] = [
        |_| 0,
        |_| 1,
        |_| 3,
        |_| 12,
        |length| length / 2,
        |length| length - 2,
    ];
    for end in ends {
        let only_direct = Facts {
            remove_nested: true,
            ..Facts::default()
        };
        let mut sources = fixture(Coverage::Complete, &only_direct);
        cut(&mut sources, "DIRECT", end);
        let report = evaluate(&load(sources), &vendor(AT)).expect("cut allow grant");
        assert_unread(&report, "spec/DIRECT.md");
        assert_eq!(decisions(&report).get("read"), None);

        let denied = Facts {
            deny: true,
            ..Facts::default()
        };
        let mut sources = fixture(Coverage::Complete, &denied);
        cut(&mut sources, "DENIAL", end);
        let report = evaluate(&load(sources), &vendor(AT)).expect("cut deny grant");
        assert_unread(&report, "spec/DENIAL.md");
        assert_eq!(decisions(&report).get("read"), Some(&Decision::Unknown));
    }
}

#[test]
#[trace("FR-268-AC-12")]
fn a_record_without_an_id_is_a_gap_and_prose_is_none() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    edit(&mut sources, ID, "DIRECT", "id: DIRECT\n", "");
    let report = evaluate(&load(sources), &vendor(AT)).expect("grant without an id");
    assert_unread(&report, "spec/DIRECT.md");

    for unread in [
        "\0".repeat(512),
        "---\ntype: grant\n---\n\n## Relationships\n\n| Verb | Target |\n| --- | --- |\n| granted_to | VENDOR |\n"
            .to_owned(),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let identity = sources.first_mut().expect("identity export");
        let path = PathBuf::from("spec/DENIAL.md");
        identity.documents.push((path, unread.clone()));
        let report = evaluate(&load(sources), &vendor(AT)).expect("unread record");
        assert_unknown(&report, &unread);
        assert_eq!(references(&report, GapCode::PartialSource, ID), ["spec/DENIAL.md"]);
    }

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let identity = sources.first_mut().expect("identity export");
    identity.documents.push((
        PathBuf::from("README.md"),
        "# Directory export\n\nExported every night.\n".to_owned(),
    ));
    let report = evaluate(&load(sources), &vendor(AT)).expect("export with a README");
    assert!(is_complete(&report), "{:#?}", report.gaps);
    assert_eq!(decisions(&report).get("read"), Some(&Decision::Allow));
}

#[test]
#[trace("FR-268-AC-5")]
fn two_records_with_one_id_leave_the_answer_unknown() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let identity = sources.first_mut().expect("identity export");
    let (_, copy) = identity
        .documents
        .iter()
        .find(|(path, _)| path.ends_with("DIRECT.md"))
        .cloned()
        .expect("direct grant");
    identity
        .documents
        .push((PathBuf::from("spec/COPY.md"), copy));
    let report = evaluate(&load(sources), &vendor(AT)).expect("duplicate grant");
    assert_unknown(&report, "duplicate grant");
    assert!(
        report
            .gaps
            .iter()
            .any(|gap| gap.code == GapCode::AmbiguousNode),
        "{:#?}",
        report.gaps
    );
}

/// Write the fixture as local repositories `member-0` and `member-1`, and give the
/// query over them.
#[cfg(unix)]
fn local(scratch: &Path, facts: &Facts) -> impl Fn() -> AccessReport + use<> {
    let mut members = Vec::new();
    for (index, source) in fixture(Coverage::Complete, facts).into_iter().enumerate() {
        let root = scratch.join(format!("member-{index}"));
        for (path, contents) in source.documents {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("source directory");
            fs::write(path, contents).expect("source fixture");
        }
        members.push(SnapshotRoot {
            observation: source.dating.observation().cloned(),
            snapshot: source.snapshot,
            root: Some(root),
        });
    }
    let modules = access_modules::roots(scratch, &[])
        .iter()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .expect("module roots");
    let selection = ModuleSelection::Closed(modules);
    let scope = ScopeRoot::open(scratch).expect("scope");
    move || {
        let corpus = Corpus::open(&selection, &scope, members.clone()).expect("local corpus");
        evaluate(&corpus, &vendor(AT)).expect("local snapshot")
    }
}

/// A mounted Kubernetes `ConfigMap`: each file is a link into a hidden folder.
#[cfg(unix)]
#[test]
#[trace("FR-268-AC-13")]
fn a_link_to_a_record_that_was_not_loaded_is_a_gap() {
    use std::os::unix::fs::symlink;

    let denied = Facts {
        deny: true,
        ..Facts::default()
    };
    for (id, facts) in [("DIRECT", Facts::default()), ("DENIAL", denied)] {
        let scratch = tempfile::tempdir().expect("snapshot directory");
        // An export can stand in the work tree of a repository.
        fs::create_dir(scratch.path().join(".git")).expect("repository around the snapshot");
        let report = local(scratch.path(), &facts);
        let root = scratch.path().join("member-0");
        let (file, hidden) = (format!("spec/{id}.md"), root.join("..data"));
        fs::create_dir(&hidden).expect("hidden folder");
        fs::rename(root.join(&file), hidden.join(format!("{id}.md"))).expect("move the record");
        symlink(format!("../..data/{id}.md"), root.join(&file)).expect("link to the record");
        let linked = report();
        assert_unknown(&linked, id);
        assert_eq!(
            references(&linked, GapCode::PartialSource, ID),
            [file.as_str()]
        );

        fs::remove_file(root.join(&file)).expect("remove the link");
        symlink("..data", root.join("data")).expect("link to the folder");
        let linked = report();
        assert_unknown(&linked, id);
        assert_eq!(references(&linked, GapCode::PartialSource, ID), ["data"]);
    }
}

#[cfg(unix)]
#[test]
#[trace("FR-268-AC-12", "FR-268-AC-13")]
fn a_local_snapshot_names_each_path_that_its_load_passes_over() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let scratch = tempfile::tempdir().expect("snapshot directory");
    let report = local(scratch.path(), &Facts::default());
    let identity = scratch.path().join("member-0");

    let elsewhere = scratch.path().join("elsewhere");
    fs::create_dir(&elsewhere).expect("directory outside the root");
    symlink("DIRECT.md", identity.join("spec/ALIAS.md")).expect("link inside the root");
    symlink("spec", identity.join("records")).expect("link to a loaded folder");
    for prose in [
        identity.join("README.markdown"),
        identity.join("CHANGELOG.MD"),
        elsewhere.join("NOTES.md"),
    ] {
        fs::write(prose, "# Directory export\n\nExported every night.\n").expect("prose");
    }
    symlink(elsewhere.join("NOTES.md"), identity.join("NOTES.md")).expect("link to prose");
    let inside = report();
    assert!(is_complete(&inside), "{:#?}", inside.gaps);

    fs::write(elsewhere.join("LINKED.md"), "---\nid: LINKED\n---\n").expect("linked record");
    symlink(&elsewhere, identity.join("more")).expect("directory link");
    symlink(elsewhere.join("LINKED.md"), identity.join("spec/LINKED.md")).expect("file link");
    fs::write(identity.join("spec/BYTES.md"), [0xff, 0xfe, 0x00]).expect("unreadable record");
    fs::write(
        identity.join("spec/OTHER.markdown"),
        "---\nid: OTHER\n---\n",
    )
    .expect("record with another extension");
    let locked = identity.join("locked");
    fs::create_dir(&locked).expect("folder");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("lock the folder");
    // Root can list every folder.
    let is_locked = fs::read_dir(&locked).is_err();
    let outside = report();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).expect("unlock the folder");
    assert_unknown(&outside, "paths that were passed over");
    let mut expected = vec![
        "more",
        "records",
        "spec/BYTES.md",
        "spec/LINKED.md",
        "spec/OTHER.markdown",
    ];
    if is_locked {
        expected.insert(0, "locked");
    }
    assert_eq!(references(&outside, GapCode::PartialSource, ID), expected);
}

#[test]
#[trace("FR-268-AC-14")]
fn a_record_with_an_unknown_or_missing_key_is_not_judged_as_if_it_were_whole() {
    let recipient = format!("  - {}\n", relation("granted_to", "VENDOR"));
    let member = relation("has_member", "VENDORS");
    let misspelled = relation("has_members", "VENDORS");
    for (id, before, after, place) in [
        (
            "DIRECT",
            "decision: allow",
            "decision: allow\nconditions: approved_ticket",
            "conditions",
        ),
        (
            "DIRECT",
            recipient.as_str(),
            "",
            "relationships: granted_to",
        ),
        ("DIRECT", "tenant: cedar\n", "", "tenant"),
        (
            "DUTY",
            member.as_str(),
            misspelled.as_str(),
            "relationships: has_members",
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(&mut sources, ID, id, before, after);
        let loaded = load_with(sources, true);
        for query in [vendor(AT), turbine(AT)] {
            let report = evaluate(&loaded, &query).expect("faulty record");
            assert_unknown(&report, place);
            assert_eq!(
                references(&report, GapCode::InvalidDeclaration, ID),
                [format!("spec/{id}.md: {place}")]
            );
        }
    }

    // A fault of one allow leaves an explicit deny in force.
    let denied = Facts {
        deny: true,
        ..Facts::default()
    };
    let mut sources = fixture(Coverage::Complete, &denied);
    edit(
        &mut sources,
        ID,
        "DIRECT",
        "tenant: cedar",
        "tenant: cedar\nconditions: none",
    );
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("deny beside a fault");
    assert_eq!(decisions(&report).get("read"), Some(&Decision::Deny));
}

/// Whether a gap names the place in the record.
fn names_fault(report: &AccessReport, repo: &str, id: &str, place: &str) -> bool {
    let expected = format!("spec/{id}.md: {place}");
    references(report, GapCode::InvalidDeclaration, repo).contains(&expected.as_str())
}

#[test]
#[trace("FR-268-AC-14")]
fn each_type_that_a_path_passes_is_checked_for_misspelled_keys_and_relations() {
    let interval = "validity_interval:";
    let noted = "ticket: CHG-1\nvalidity_interval:";
    for (repo, id, before, after, place) in [
        (
            ID,
            "DIRECT",
            "type: granted_to",
            "typ: granted_to",
            "relationships[0].typ",
        ),
        (
            ID,
            "DUTY",
            "type: has_member",
            "typ: has_member",
            "relationships[1].typ",
        ),
        (
            ID,
            "ASSIGNMENT",
            "type: assigned_role",
            "typ: assigned_role",
            "relationships[1].typ",
        ),
        (ID, "ASSIGNMENT", interval, noted, "ticket"),
        (
            PLANT,
            "SERVICE",
            "type: grants",
            "typ: grants",
            "relationships[0].typ",
        ),
        (
            PLANT,
            "SERVICE",
            "target:",
            "taget:",
            "relationships[0].taget",
        ),
        (PLANT, "SERVICE", "relationships:", "links:", "links"),
        (
            PLANT,
            "SERVICE",
            "type: grants",
            "type: confers_permission",
            "relationships: confers_permission",
        ),
        (
            PLANT,
            "PERM-configure",
            "type: acts_on",
            "typ: acts_on",
            "relationships[0].typ",
        ),
        (
            PLANT,
            "PERM-configure",
            "verb: configure",
            "verb: configure\nconditions: approved_ticket",
            "conditions",
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(&mut sources, repo, id, before, after);
        let loaded = load_with(sources, true);
        for query in [vendor(AT), turbine(AT)] {
            let report = evaluate(&loaded, &query).expect("faulty record");
            let context = format!("{id}: {place}");
            assert_unknown(&report, &context);
            assert!(
                names_fault(&report, repo, id, place),
                "{context}: {:#?}",
                report.gaps
            );
        }
    }
}

#[test]
#[trace("FR-268-AC-14")]
fn a_delegation_is_checked_for_misspelled_keys_and_relations() {
    for (before, after, place) in [
        (
            "type: delegated_to",
            "typ: delegated_to",
            "relationships[1].typ",
        ),
        (
            "type: administers_grant",
            "type: administer_grant",
            "relationships: administer_grant",
        ),
        (
            "validity_interval:",
            "ticket: CHG-1\nvalidity_interval:",
            "ticket",
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(&mut sources, ID, "ISSUE", before, after);
        let query = AccessQuery::Administrators {
            target: addr(ID, "DIRECT"),
            action: AdministrativeAction::IssueGrant,
        };
        let report =
            evaluate(&load_with(sources, true), &request(query, AT)).expect("faulty delegation");
        assert_unknown(&report, place);
        assert!(
            names_fault(&report, ID, "ISSUE", place),
            "{place}: {:#?}",
            report.gaps
        );
    }
}

#[test]
#[trace("FR-268-AC-14")]
fn a_key_that_a_module_of_the_project_declares_is_no_fault() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    edit(
        &mut sources,
        ID,
        "DIRECT",
        "decision: allow",
        "decision: allow\nticket: CHG-1",
    );
    let undeclared = evaluate(&load_with(sources.clone(), true), &vendor(AT)).expect("access");
    assert_unknown(&undeclared, "ticket");
    assert!(names_fault(&undeclared, ID, "DIRECT", "ticket"));

    let scratch = tempfile::tempdir().expect("scope");
    let mut roots = access_modules::roots(scratch.path(), &[]);
    access_modules::strict(&roots);
    roots.push(access_modules::own_key(scratch.path(), "ticket"));
    let loaded = load_from(scratch.path(), &roots, sources);
    let declared = evaluate(&loaded, &vendor(AT)).expect("access");
    assert!(is_complete(&declared), "{:#?}", declared.gaps);
    assert_eq!(decisions(&declared).get("read"), Some(&Decision::Allow));
}

#[test]
#[trace("FR-268-AC-16")]
fn relations_in_a_body_table_are_named_as_not_read() {
    for (id, rows) in [
        (
            "DIRECT",
            [
                ("granted_to", "VENDOR"),
                ("confers_permission", "ix://example/facility/PERM-read"),
                ("applies_to_scope", "ix://example/facility/TURBINE"),
            ],
        ),
        (
            "ASSIGNMENT",
            [
                ("assigned_principal", "DUTY"),
                ("assigned_role", "ix://example/facility/SERVICE"),
                ("applies_to_scope", "ix://example/facility/TURBINE"),
            ],
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let path = PathBuf::from(format!("spec/{id}.md"));
        let (_, raw) = sources
            .iter_mut()
            .flat_map(|source| &mut source.documents)
            .find(|(file, _)| *file == path)
            .expect("fixture declaration");
        let (head, _) = raw.split_once("relationships:\n").expect("relations");
        let mut table = format!(
            "{head}---\n\n## Relationships\n\n| Name | Verb | Target | Multiplicity |\n| --- | --- | --- | --- |\n"
        );
        for (verb, target) in rows {
            writeln!(table, "| {verb} | {verb} | {target} | 1 |").expect("write row");
        }
        *raw = table;
        let loaded = load_with(sources, true);
        for query in [vendor(AT), turbine(AT)] {
            let report = evaluate(&loaded, &query).expect("relations in the body");
            assert_unknown(&report, id);
            assert_eq!(
                references(&report, GapCode::PartialSource, ID),
                [format!(
                    "spec/{id}.md: relations stand in a body table, which this query does not read"
                )]
            );
            let none: [&str; 0] = [];
            assert_eq!(references(&report, GapCode::InvalidDeclaration, ID), none);
        }
    }
}

#[test]
#[trace("FR-268-AC-16")]
fn a_body_table_that_repeats_the_frontmatter_is_no_gap() {
    let table = "\n## Relationships\n\n| Name | Verb | Target |\n| --- | --- | --- |\n\
                 | to | granted_to | VENDOR |\n\
                 | what | confers_permission | ix://example/facility/PERM-read |\n\
                 | where | `applies_to_scope` | `ix://example/facility/TURBINE` |\n";
    let approver = "| who | approval_participant | OWNER |\n";
    for (text, expected) in [(table.to_owned(), 0), (format!("{table}{approver}"), 1)] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let (_, raw) = sources
            .iter_mut()
            .flat_map(|source| &mut source.documents)
            .find(|(file, _)| file.ends_with("DIRECT.md"))
            .expect("direct grant");
        raw.push_str(&text);
        let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("grant with a table");
        let gaps = references(&report, GapCode::PartialSource, ID);
        assert_eq!(gaps.len(), expected, "{gaps:?}");
        assert_eq!(is_complete(&report), expected == 0, "{:#?}", report.gaps);
    }
}

#[test]
#[trace("FR-268-AC-17")]
fn a_fault_counts_only_where_the_query_can_come_to_the_record() {
    let keyed = |kind: &'static str, fields: &str, relations: &[(&'static str, &'static str)]| {
        (
            kind,
            format!("{fields}\nconditions: none"),
            relations.to_vec(),
        )
    };
    let read = "ix://example/facility/PERM-read";
    let asset = "ix://example/facility/TURBINE";
    for ((kind, fields, relations), misspelled) in [
        (keyed("role", "", &[("grants", read)]), false),
        (
            keyed(
                "permission",
                "tenant: cedar\nverb: inspect",
                &[("acts_on", asset)],
            ),
            false,
        ),
        (
            keyed(
                "grant",
                &format!("tenant: cedar\ndecision: allow\n{INTERVAL}"),
                &[
                    ("granted_to", "ADMIN"),
                    ("confers_permission", read),
                    ("applies_to_scope", asset),
                ],
            ),
            false,
        ),
        (("role", String::new(), vec![("grants", read)]), true),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let identity = sources.first_mut().expect("identity export");
        record(identity, kind, "SPARE", &fields, &relations);
        if misspelled {
            edit(&mut sources, ID, "SPARE", "type: grants", "typ: grants");
        }
        let place = if misspelled {
            "relationships[0].typ"
        } else {
            "conditions"
        };
        let loaded = load_with(sources, true);
        let elsewhere = evaluate(&loaded, &vendor(AT)).expect("access of the vendor");
        assert!(is_complete(&elsewhere), "{kind}: {:#?}", elsewhere.gaps);
        assert_eq!(decisions(&elsewhere).get("read"), Some(&Decision::Allow));
        let reached = evaluate(&loaded, &turbine(AT)).expect("access to the turbine");
        assert_unknown(&reached, kind);
        assert!(
            names_fault(&reached, ID, "SPARE", place),
            "{kind}: {:#?}",
            reached.gaps
        );
    }
}

#[test]
#[trace("FR-268-AC-14")]
fn a_declared_key_and_a_fault_that_the_query_does_not_meet_are_no_gap() {
    let owner = format!("  - {}\n", relation("owned_by_principal", "OWNER"));
    for (id, before, after) in [
        (
            "DIRECT",
            "relationships:",
            "description: Read access\ntags: [vendor]\nrelationships:",
        ),
        ("DUTY", owner.as_str(), ""),
        (
            "DIRECT",
            "2026-12-21T11:00:00.000000Z'}",
            "2026-12-21T09:30:00Z'}\nconditions: approved_ticket",
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(&mut sources, ID, id, before, after);
        let loaded = load_with(sources, true);
        for query in [vendor(AT), turbine(AT)] {
            let report = evaluate(&loaded, &query).expect("complete sources");
            assert!(is_complete(&report), "{after}: {:#?}", report.gaps);
        }
    }
}

/// The answers about the vendor and about the turbine after one edit.
fn assert_fault(repo: &str, id: &str, before: &str, after: &str, place: &str) {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    edit(&mut sources, repo, id, before, after);
    let loaded = load_with(sources, true);
    for query in [vendor(AT), turbine(AT)] {
        let report = evaluate(&loaded, &query).expect("faulty record");
        assert_unknown(&report, after);
        assert!(
            names_fault(&report, repo, id, place),
            "{after}: {:#?}",
            report.gaps
        );
    }
}

#[test]
#[trace("FR-268-AC-17")]
fn a_relation_written_as_a_key_counts_although_nothing_leads_to_the_record() {
    let member = format!("  - {}\n", relation("has_member", "VENDORS"));
    for (key, place) in [
        (
            "has_member: ['ix://example/identity/VENDORS']",
            "has_member",
        ),
        ("has_member: [VENDORS]", "has_member"),
        ("has_members: [VENDORS]", "has_members"),
        ("links: {has_member: [VENDORS]}", "links"),
        ("people: 'VENDORS, ADMIN'", "people"),
        ("members: [vendors]", "members"),
        ("members: [Turbine crew]", "members"),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(
            &mut sources,
            ID,
            "VENDORS",
            "title: VENDORS",
            "title: Turbine crew",
        );
        edit(&mut sources, ID, "DUTY", &member, "");
        let keyed = format!("tenant: cedar\n{key}");
        edit(&mut sources, ID, "DUTY", "tenant: cedar", &keyed);
        let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("group");
        assert_unknown(&report, key);
        assert!(
            names_fault(&report, ID, "DUTY", place),
            "{key}: {:#?}",
            report.gaps
        );
    }
    assert_fault(
        PLANT,
        "SERVICE",
        &format!(
            "relationships:\n  - {}",
            relation("grants", "PERM-configure")
        ),
        "grants: ['ix://example/facility/PERM-configure']",
        "grants",
    );
}

#[test]
#[trace("FR-268-AC-14")]
fn an_entry_without_a_type_is_a_reference_only_where_the_type_has_one() {
    for (repo, id, verb, target) in [
        (ID, "DUTY", "has_member", "VENDORS"),
        (PLANT, "SERVICE", "grants", "PERM-configure"),
        (PLANT, "PERM-configure", "acts_on", "TURBINE"),
    ] {
        let index = usize::from(id == "DUTY");
        assert_fault(
            repo,
            id,
            &relation(verb, target),
            &format!("target: '{target}'"),
            &format!("relationships[{index}].type"),
        );
    }
    assert_fault(
        ID,
        "DIRECT",
        "relationships:",
        "relationships:\n  - target: 'OWNER'",
        "relationships[0].type",
    );
    assert_fault(
        PLANT,
        "SERVICE",
        "type: grants",
        "type: references",
        "relationships[0].target",
    );

    for entry in [
        "target: 'SPARE'".to_owned(),
        relation("references", "SPARE"),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let plant = sources.last_mut().expect("facility export");
        record(plant, "role", "SPARE", "", &[("grants", "PERM-read")]);
        let referring = format!("relationships:\n  - {entry}");
        edit(&mut sources, PLANT, "SERVICE", "relationships:", &referring);
        let loaded = load_with(sources, true);
        for query in [vendor(AT), turbine(AT)] {
            let report = evaluate(&loaded, &query).expect("role with a reference");
            assert!(is_complete(&report), "{entry}: {:#?}", report.gaps);
        }
    }
}

#[test]
#[trace("FR-268-AC-14")]
fn a_known_relation_counts_only_if_a_path_can_lead_to_its_target() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let plant = sources.last_mut().expect("facility export");
    record(plant, "FR", "FR-12", "", &[]);
    let satisfies = format!("relationships:\n  - {}", relation("satisfies", "FR-12"));
    edit(&mut sources, PLANT, "SERVICE", "relationships:", &satisfies);
    let loaded = load_with(sources, true);
    for query in [vendor(AT), turbine(AT)] {
        let report = evaluate(&loaded, &query).expect("role that satisfies a requirement");
        assert!(is_complete(&report), "{:#?}", report.gaps);
    }
    for (repo, id, before, verb, target) in [
        (PLANT, "SERVICE", "grants", "satisfies", "PERM-configure"),
        (ID, "VENDORS", "has_member", "contains", "VENDOR"),
    ] {
        assert_fault(
            repo,
            id,
            &relation(before, target),
            &relation(verb, target),
            &format!("relationships: {verb}"),
        );
    }
}

#[test]
#[trace("FR-268-AC-20")]
fn a_key_that_stands_twice_is_a_gap() {
    let member = format!("  - {}\n", relation("has_member", "VENDORS"));
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    edit(&mut sources, ID, "DUTY", &member, "");
    let twice = format!("relationships:\n{member}relationships:");
    edit(&mut sources, ID, "DUTY", "relationships:", &twice);
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("two blocks");
    assert_unknown(&report, "two blocks");
    let place = "relationships stands more than once";
    assert!(
        names_fault(&report, ID, "DUTY", place),
        "{:#?}",
        report.gaps
    );

    for (before, after, place) in [
        (
            "decision: allow",
            "decision: deny\ndecision: allow",
            "decision",
        ),
        ("type: grant\n", "type: grant\ntype: grant\n", "type"),
        (
            "- type: granted_to",
            "- type: confers_permission\n    type: granted_to",
            "relationships[0].type",
        ),
    ] {
        let place = format!("{place} stands more than once");
        assert_fault(ID, "DIRECT", before, after, &place);
    }
}

#[test]
#[trace("FR-268-AC-21")]
fn a_principal_that_names_its_access_itself_is_a_gap() {
    let last = "affiliation: external";
    let entry = format!(
        "{last}\nrelationships:\n  - {}",
        relation("member_of", "DUTY")
    );
    for (after, place) in [
        (format!("{last}\nmember_of: [DUTY]"), "member_of"),
        (entry, "relationships: member_of"),
    ] {
        assert_fault(ID, "VENDOR", last, &after, place);
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let identity = sources.first_mut().expect("identity export");
        let fields = format!("principal_kind: person\n{after}");
        record(identity, "principal", "GUEST", &fields, &[]);
        let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("another principal");
        assert!(is_complete(&report), "{:#?}", report.gaps);
    }

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let suspended = format!("{last}\nsuspended: true");
    edit(&mut sources, ID, "VENDOR", last, &suspended);
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("key of no relation");
    assert!(is_complete(&report), "{:#?}", report.gaps);
}

#[test]
#[trace("FR-268-AC-19")]
fn a_record_of_a_module_that_is_not_loaded_names_the_relation() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let plant = sources.last_mut().expect("facility export");
    record(
        plant,
        "turbine_note",
        "N-1",
        "",
        &[("categorizes", "TURBINE")],
    );
    let report = evaluate(&load_with(sources.clone(), true), &vendor(AT)).expect("no module");
    assert_unknown(&report, "record of an unknown type");
    let place = "relationships: categorizes (no loaded module defines this relation: correct it, or load its module)";
    assert!(
        names_fault(&report, PLANT, "N-1", place),
        "{:#?}",
        report.gaps
    );

    let scratch = tempfile::tempdir().expect("scope");
    let mut roots = access_modules::roots(scratch.path(), &[]);
    access_modules::strict(&roots);
    roots.push(access_modules::own_type(
        scratch.path(),
        "turbine_note",
        "categorizes",
    ));
    let loaded = load_from(scratch.path(), &roots, sources);
    let report = evaluate(&loaded, &vendor(AT)).expect("with the module");
    assert!(is_complete(&report), "{:#?}", report.gaps);
}

#[test]
#[trace("FR-268-AC-17")]
fn a_permission_that_names_no_asset_counts_in_a_query_from_an_asset() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let plant = sources.last_mut().expect("facility export");
    let fields = "tenant: cedar\nverb: inspect\nresource: turbine";
    record(plant, "permission", "PERM-inspect", fields, &[]);
    let loaded = load_with(sources, true);
    let elsewhere = evaluate(&loaded, &vendor(AT)).expect("access of the vendor");
    assert!(is_complete(&elsewhere), "{:#?}", elsewhere.gaps);
    let report = evaluate(&loaded, &turbine(AT)).expect("access to the turbine");
    assert_unknown(&report, "permission without an asset");
    assert!(
        names_fault(&report, PLANT, "PERM-inspect", "relationships: acts_on"),
        "{:#?}",
        report.gaps
    );
}

#[test]
#[trace("FR-268-AC-19")]
fn a_record_of_an_unknown_type_or_with_a_shared_id_hides_no_relation() {
    let typed = "type: access_group\nobject: access_group";
    let untyped = "type: acces_group\nobject: acces_group";
    for misspelled in [false, true] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        edit(&mut sources, ID, "DUTY", typed, untyped);
        if misspelled {
            let (before, after) = ("type: has_member", "typ: has_member");
            edit(&mut sources, ID, "DUTY", before, after);
        }
        let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("unknown type");
        assert_unknown(&report, untyped);
        assert_eq!(
            names_fault(
                &report,
                ID,
                "DUTY",
                "relationships[1] (no loaded module defines the type of this record: correct it, or load its module)"
            ),
            misspelled,
            "{:#?}",
            report.gaps
        );
    }

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let identity = sources.first_mut().expect("identity export");
    record(identity, "note", "N-1", "", &[("follows", "N-2")]);
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("record of no type");
    assert!(is_complete(&report), "{:#?}", report.gaps);

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let relations = [("owned_by_principal", "OWNER"), ("has_member", "VENDORS")];
    let identity = sources.first_mut().expect("identity export");
    record(
        identity,
        "access_group",
        "SPARE",
        "tenant: cedar",
        &relations,
    );
    let (path, copy) = identity.documents.last().cloned().expect("spare group");
    let copy = (path.with_file_name("COPY.md"), copy);
    edit(
        &mut sources,
        ID,
        "SPARE",
        "type: has_member",
        "typ: has_member",
    );
    let identity = sources.first_mut().expect("identity export");
    identity.documents.push((
        copy.0,
        copy.1.replace("type: has_member", "typ: has_member"),
    ));
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("shared id");
    assert_unknown(&report, "shared id");
    assert!(names_fault(&report, ID, "SPARE", "relationships[1].typ"));
    assert!(names_fault(&report, ID, "COPY", "relationships[1].typ"));
}

#[test]
#[trace("FR-268-AC-15")]
fn a_grant_that_nobody_or_its_beneficiary_approved_is_named_beside_the_access() {
    let findings = |approval, at| {
        let loaded = corpus(
            Coverage::Complete,
            &Facts {
                approval,
                ..Facts::default()
            },
        );
        let report = evaluate(&loaded, &vendor(at)).expect("access");
        assert_eq!(decisions(&report).get("read"), Some(&Decision::Allow));
        review(&loaded, report).approval_findings
    };
    let unapproved = |id| ApprovalFinding {
        grant: addr(ID, id),
        kind: ApprovalFindingKind::NoApprover,
        approver: None,
    };
    assert_eq!(
        findings(None, AT),
        [
            unapproved("COMMAND"),
            unapproved("DIRECT"),
            unapproved("NESTED")
        ]
    );
    // The command grant is revoked by then, and the approver gets no access.
    assert_eq!(
        findings(Some("ix://example/identity/ADMIN"), "2026-12-21T10:30:00Z"),
        [unapproved("DIRECT")]
    );

    let mut sources = fixture(
        Coverage::Complete,
        &Facts {
            approval: Some("ix://example/identity/ADMIN"),
            ..Facts::default()
        },
    );
    edit(
        &mut sources,
        ID,
        "VENDORS",
        "relationships:",
        "relationships:\n  - type: has_member\n    target: 'ADMIN'",
    );
    let loaded = load(sources);
    let report = evaluate(&loaded, &vendor(AT)).expect("approver in a nested group");
    assert_eq!(decisions(&report).get("read"), Some(&Decision::Allow));
    assert!(
        review(&loaded, report)
            .approval_findings
            .contains(&ApprovalFinding {
                grant: addr(ID, "NESTED"),
                kind: ApprovalFindingKind::ApprovedByBeneficiary,
                approver: Some(addr(ID, "ADMIN")),
            })
    );
}

/// The fixture with a grant and a deny, and the identity records as `dating`
/// states their age.
fn dated(dating: Dating) -> Corpus {
    let mut sources = fixture(
        Coverage::Complete,
        &Facts {
            deny: true,
            ..Facts::default()
        },
    );
    sources
        .iter_mut()
        .find(|source| source.snapshot.repo == ID)
        .expect("identity records")
        .dating = dating;
    load(sources)
}

fn assert_undecided(report: &AccessReport, context: &str) {
    assert_unknown(report, context);
    assert!(
        report
            .decisions
            .iter()
            .all(|entry| entry.decision == Decision::Unknown),
        "{context}"
    );
    let outcomes: Vec<_> = report
        .decisions
        .iter()
        .flat_map(|entry| &entry.candidates)
        .map(|candidate| candidate.outcome)
        .collect();
    for outcome in [CandidateOutcome::Allow, CandidateOutcome::Deny] {
        assert!(outcomes.contains(&outcome), "{context}: {outcomes:?}");
    }
}

#[test]
#[trace("FR-268-AC-22")]
fn an_answer_holds_only_for_the_time_that_the_observation_covers() {
    let window = Observation {
        observed_at: at("2026-12-21T09:30:00Z"),
        fresh_until: at("2026-12-21T10:30:00Z"),
    };
    let loaded = dated(Dating::Observed(window.clone()));
    for time in ["2026-12-21T09:30:00Z", "2026-12-21T10:29:59Z"] {
        let report = evaluate(&loaded, &vendor(time)).expect("covered time");
        assert!(is_complete(&report), "{time}: {:#?}", report.gaps);
        assert_eq!(decisions(&report).get("read"), Some(&Decision::Deny));
        assert_eq!(decisions(&report).get("configure"), Some(&Decision::Allow));
        assert_eq!(
            report.observations,
            BTreeMap::from([
                (ID.to_owned(), window.clone()),
                (PLANT.to_owned(), observation()),
            ])
        );
    }
    for time in [
        "2026-12-21T09:29:59Z",
        "2026-12-21T10:30:00Z",
        "2026-12-21T10:59:59Z",
    ] {
        let report = evaluate(&loaded, &vendor(time)).expect("uncovered time");
        assert_undecided(&report, time);
        assert_eq!(
            references(&report, GapCode::StaleSource, ID),
            [format!(
                "directory-21: observed at 2026-12-21T09:30:00Z, fresh until \
                 2026-12-21T10:30:00Z, asked for {time}"
            )]
        );
        assert_eq!(
            references(&report, GapCode::StaleSource, PLANT),
            Vec::<&str>::new()
        );
        let coverage: Vec<_> = report
            .members
            .iter()
            .map(|member| member.coverage)
            .collect();
        assert_eq!(coverage, [Coverage::Complete, Coverage::Stale]);
    }
}

#[test]
#[trace("FR-268-AC-23")]
fn an_answer_without_an_observation_says_that_the_age_was_not_checked() {
    let report = evaluate(&dated(Dating::NotStated), &vendor(AT)).expect("no observation");
    assert_undecided(&report, "no observation");
    assert_eq!(
        references(&report, GapCode::MissingField, ID),
        ["directory-21: no observation is stated, so its age was not checked"]
    );
    assert_eq!(
        references(&report, GapCode::MissingField, PLANT),
        Vec::<&str>::new()
    );
    assert!(!report.observations.contains_key(ID));

    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let mut archive = member("example/archive", Coverage::Unavailable);
    archive.dating = Dating::NotStated;
    sources.push(archive);
    let report = evaluate(&load(sources), &vendor(AT)).expect("unavailable member");
    assert_unknown(&report, "unavailable member");
    let codes: Vec<_> = report.gaps.iter().map(|gap| gap.code).collect();
    assert_eq!(codes, [GapCode::MissingMember]);
}

#[test]
#[trace("FR-268-AC-24")]
fn an_observation_without_a_duration_or_with_one_time_is_refused() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    fs::create_dir(scratch.path().join("member")).expect("member directory");
    let path = scratch.path().join("request.json");
    let modules = access_modules::roots(scratch.path(), &[]);
    let run = |observation: Value| {
        let request = json!({
            "evaluation": vendor(AT),
            "members": [{
                "snapshot": { "repo": ID, "revision": "directory-21", "coverage": "complete" },
                "observation": observation,
                "root": "member",
            }],
        });
        fs::write(&path, request.to_string()).expect("request file");
        let mut cli = Command::new(env!("CARGO_BIN_EXE_quoin"));
        cli.arg("effective-access").arg("--request").arg(&path);
        for root in &modules {
            cli.arg("--module").arg(root);
        }
        cli.output().expect("run Quoin")
    };
    let covering = run(json!({ "observed_at": START, "fresh_until": "2026-12-21T11:00:00Z" }));
    assert!(
        covering.status.success(),
        "{}",
        String::from_utf8_lossy(&covering.stderr)
    );
    for (observation, reason) in [
        (
            json!({ "observed_at": AT, "fresh_until": AT }),
            "invalid_snapshot",
        ),
        (
            json!({ "observed_at": AT, "fresh_until": START }),
            "invalid_snapshot",
        ),
        (json!({ "observed_at": START }), "fresh_until"),
        (json!({ "fresh_until": AT }), "observed_at"),
        (
            json!({ "observed_at": START, "fresh_until": AT, "max_age": 1 }),
            "max_age",
        ),
    ] {
        let output = run(observation.clone());
        assert!(!output.status.success(), "{observation}");
        assert_eq!(output.stdout, b"", "{observation}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(reason), "{observation}: {error}");
    }
}

/// One more grant to read the turbine, with its own recipient.
fn grant_to(sources: &mut [SnapshotDocuments], id: &str, recipient: &str, interval: &str) {
    let identity = sources.first_mut().expect("identity export");
    record(
        identity,
        "grant",
        id,
        &format!("tenant: cedar\ndecision: allow\n{interval}"),
        &[
            ("granted_to", recipient),
            ("confers_permission", "ix://example/facility/PERM-read"),
            ("applies_to_scope", "ix://example/facility/TURBINE"),
        ],
    );
}

fn named(report: &AccessReport, kind: &str, repo: &str, reference: &str) -> bool {
    let report = serde_json::to_value(report).expect("report as JSON");
    let entry = json!({ "kind": kind, "repo": repo, "reference": reference });
    report
        .get("not_applied")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|entries| entries.contains(&entry))
}

#[test]
#[trace("FR-268-AC-27")]
fn effective_access_from_a_principal_names_a_grant_to_an_unknown_id() {
    // The principal in question, and a group of which it is a member.
    for recipient in ["VENDRO", "VENDRS"] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        grant_to(&mut sources, "TYPO", recipient, INTERVAL);
        let report = evaluate(&load(sources), &vendor(AT)).expect("misspelled recipient");
        assert_eq!(report.absence, Decision::Unknown, "{recipient}");
        assert_eq!(report.status, ReportStatus::Partial, "{recipient}");
        let place = format!("spec/TYPO.md: granted_to: {recipient}");
        assert_eq!(
            references(&report, GapCode::DanglingTarget, ID),
            [recipient]
        );
        assert!(named(&report, "unknown_target", ID, &place), "{recipient}");
    }
}

#[test]
#[trace("FR-268-AC-28")]
fn a_relation_to_a_record_that_is_not_there_keeps_the_answer_partial() {
    let ended = "validity_interval: {start: '2026-12-21T01:00:00Z', end: '2026-12-21T02:00:00Z'}";
    for (recipient, interval, asked) in [
        // A removed principal, also in a grant that has ended.
        ("GONE", INTERVAL, "VENDOR"),
        ("GONE", ended, "VENDOR"),
        // A mistyped number.
        ("P-71", INTERVAL, "P-17"),
        ("P-1", INTERVAL, "P-17"),
        // The asked id in another form.
        ("ix://example/VENDOR", INTERVAL, "VENDOR"),
        ("identity/VENDOR", INTERVAL, "VENDOR"),
        ("example/identity/VENDOR", INTERVAL, "VENDOR"),
        ("ix://example/identity/VENDOR/", INTERVAL, "VENDOR"),
        ("ix://example/identity/VENDOR.md", INTERVAL, "VENDOR"),
        ("ix://example/identity/VENDOR#1", INTERVAL, "VENDOR"),
        ("ix:/example/identity/VENDOR", INTERVAL, "VENDOR"),
        ("IX://example/identity/VENDOR", INTERVAL, "VENDOR"),
        ("[[VENDOR]]", INTERVAL, "VENDOR"),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        record(
            sources.first_mut().expect("identity export"),
            "principal",
            "P-17",
            "principal_kind: person\naffiliation: external",
            &[],
        );
        // The grant stands in a member that holds no principal.
        grant_to(sources.split_at_mut(1).1, "OLD", recipient, interval);
        let query = request(
            AccessQuery::FromPrincipal {
                principal: addr(ID, asked),
            },
            AT,
        );
        let report = evaluate(&load(sources), &query).expect("recipient without a record");
        assert_eq!(report.absence, Decision::Unknown, "{recipient}");
        assert_eq!(report.status, ReportStatus::Partial, "{recipient}");
        assert!(
            references(&report, GapCode::DanglingTarget, PLANT).contains(&recipient),
            "{recipient}: {:#?}",
            report.gaps
        );
        let place = format!("spec/OLD.md: granted_to: {recipient}");
        assert!(
            named(&report, "unknown_target", PLANT, &place),
            "{recipient}"
        );
    }
}

#[test]
#[trace("FR-268-AC-28")]
fn a_missing_record_is_named_beside_a_loaded_record_of_the_same_id() {
    let loaded = "ix://example/identity/VENDOR";
    let missing = "ix://example/facility/VENDOR";
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    record(
        sources.first_mut().expect("identity export"),
        "access_group",
        "BOTH",
        "tenant: cedar",
        &[
            ("owned_by_principal", "OWNER"),
            ("has_member", loaded),
            ("has_member", missing),
        ],
    );
    let report = evaluate(&load(sources), &vendor(AT)).expect("one member without a record");
    assert_eq!(report.status, ReportStatus::Partial);
    assert!(references(&report, GapCode::DanglingTarget, ID).contains(&missing));
    let place = format!("spec/BOTH.md: has_member: {missing}");
    assert!(named(&report, "unknown_target", ID, &place));
    let place = format!("spec/BOTH.md: has_member: {loaded}");
    assert!(!named(&report, "unknown_target", ID, &place));
}

#[test]
#[trace("FR-268-AC-29")]
fn a_reference_that_quire_resolves_is_not_named_as_not_applied() {
    let recipient = "ix://example/VENDOR";
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    grant_to(&mut sources, "SHORT", recipient, INTERVAL);
    let report = evaluate(&load(sources), &vendor(AT)).expect("resolved reference");
    assert!(is_complete(&report), "{:#?}", report.gaps);
    let place = format!("spec/SHORT.md: granted_to: {recipient}");
    assert!(!named(&report, "unknown_target", ID, &place));
}

#[test]
#[trace("FR-268-AC-30")]
fn a_query_from_an_asset_keeps_a_relation_to_a_record_that_is_not_there() {
    for (kind, verb, missing) in [
        (
            "grant",
            "confers_permission",
            "ix://example/facility/PERM-gone",
        ),
        (
            "role_assignment",
            "assigned_role",
            "ix://example/facility/ROLE-gone",
        ),
    ] {
        let mut sources = fixture(Coverage::Complete, &Facts::default());
        let to = if kind == "grant" {
            "granted_to"
        } else {
            "assigned_principal"
        };
        record(
            sources.first_mut().expect("identity export"),
            kind,
            "LOST",
            &format!("tenant: cedar\ndecision: allow\n{INTERVAL}"),
            &[
                (to, "VENDOR"),
                (verb, missing),
                ("applies_to_scope", "ix://example/facility/TURBINE"),
            ],
        );
        let report = evaluate(&load(sources), &turbine(AT)).expect("missing target");
        assert_eq!(report.status, ReportStatus::Partial, "{verb}");
        assert_eq!(report.absence, Decision::Unknown, "{verb}");
        assert!(
            references(&report, GapCode::DanglingTarget, ID).contains(&missing),
            "{verb}: {:#?}",
            report.gaps
        );
        let place = format!("spec/LOST.md: {verb}: {missing}");
        assert!(named(&report, "unknown_target", ID, &place), "{verb}");
    }
}

#[test]
#[trace("FR-268-AC-29")]
fn what_the_answer_does_not_apply_is_named_and_changes_nothing() {
    let mut sources = fixture(Coverage::Complete, &Facts::default());
    let last = "affiliation: external";
    let suspended = format!("{last}\nsuspended: true");
    edit(&mut sources, ID, "VENDOR", last, &suspended);
    let kind = "asset_type: hardware";
    let retired = format!("{kind}\ndecommissioned: true");
    edit(&mut sources, PLANT, "TURBINE", kind, &retired);
    let identity = sources.first_mut().expect("identity export");
    let (_, text) = identity
        .documents
        .iter_mut()
        .find(|(path, _)| path.ends_with("VENDOR.md"))
        .expect("vendor record");
    text.push_str("\n## Memberships\n\n- DUTY\n\n```\nUNIT\n```\n");
    let report = evaluate(&load_with(sources, true), &vendor(AT)).expect("unapplied text");
    assert!(is_complete(&report), "{:#?}", report.gaps);
    for (kind, repo, reference) in [
        ("unread_key", ID, "spec/VENDOR.md: suspended"),
        ("unread_key", PLANT, "spec/TURBINE.md: decommissioned"),
        ("unread_body", ID, "spec/VENDOR.md: DUTY"),
    ] {
        assert!(named(&report, kind, repo, reference), "{reference}");
    }
    assert!(!named(&report, "unread_body", ID, "spec/VENDOR.md: UNIT"));
}
