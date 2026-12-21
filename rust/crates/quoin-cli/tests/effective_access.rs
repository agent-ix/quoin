// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Acceptance tests with the published module roots in QUOIN_ACCESS_TEST_MODULE_ROOT.

#![allow(clippy::expect_used, reason = "fixture and result assertions")]

use std::{collections::BTreeMap, fmt::Write as _, fs, path::PathBuf, process::Command};

use ix_trace_rs::trace;
use quoin_core::effective_access::{
    AccessQuery, AccessReport, AccessRequest, Action, AdministrativeAction, CandidateOutcome,
    ConditionInput, Decision, Reason, evaluate,
};
use quoin_quire::paths::{
    Address, Corpus, Coverage, GapCode, QueryLimits, QueryMember, SnapshotDocuments, Truncation,
    UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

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

fn member(repo: &str, coverage: Coverage) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: repo.to_owned(),
            revision: "export-21".to_owned(),
            coverage,
        },
        documents: Vec::new(),
    }
}

#[derive(Default)]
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
            &mut identity,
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
    vec![identity, plant]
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

fn roots() -> Vec<PathBuf> {
    let root = PathBuf::from(
        std::env::var_os("QUOIN_ACCESS_TEST_MODULE_ROOT")
            .expect("stage published modules and set QUOIN_ACCESS_TEST_MODULE_ROOT"),
    );
    [
        "spec_artifacts_iso",
        "spec_artifacts_process",
        "spec_objects_architecture",
        "spec_objects_business",
        "spec_objects_governance",
        "spec_objects_safety",
        "spec_objects_security",
    ]
    .iter()
    .map(|name| root.join(name))
    .collect()
}

fn corpus(coverage: Coverage, facts: &Facts) -> Corpus {
    let scratch = tempfile::tempdir().expect("scope");
    let modules = roots()
        .iter()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .expect("published roots");
    Corpus::from_documents(
        &ModuleSelection::Closed(modules),
        &ScopeRoot::open(scratch.path()).expect("open scope"),
        fixture(coverage, facts),
    )
    .expect("load module-backed corpus")
}

fn request(query: AccessQuery, at: &str) -> AccessRequest {
    AccessRequest {
        scope: "cedar".to_owned(),
        as_of: UtcTime::parse(at).expect("fixture time"),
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

#[test]
#[ignore = "requires the published access modules"]
#[trace("FR-268-AC-1", "FR-268-AC-2")]
fn both_directions_preserve_independent_grants_and_conflicts() {
    let loaded = corpus(Coverage::Complete, &Facts::default());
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
    let read = forward
        .decisions
        .iter()
        .find(|entry| entry.action == Action::Operational("read".to_owned()))
        .expect("read decision");
    assert_eq!(read.candidates.len(), 2);
    assert!(
        read.candidates
            .iter()
            .all(|candidate| candidate.path.hops.iter().all(|hop| {
                let occurrence = &hop.occurrence;
                matches!(occurrence.span, [start, end] if start < end)
                    && occurrence.path.starts_with("spec/")
                    && occurrence.revision == "export-21"
            }))
    );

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
#[ignore = "requires the published access modules"]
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
    assert!(owner.decisions.is_empty());
    assert_eq!(owner.absence, Decision::Deny);
}

#[test]
#[ignore = "requires the published access modules"]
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
#[ignore = "requires the published access modules"]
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
#[ignore = "requires the published access modules"]
#[trace("FR-268-AC-7")]
fn cli_uses_the_same_evaluator_on_named_local_roots() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    let members: Vec<_> = fixture(Coverage::Complete, &Facts::default())
        .into_iter()
        .enumerate()
        .map(|(index, source)| {
            let root = format!("member-{index}");
            for (path, contents) in source.documents {
                let path = scratch.path().join(&root).join(path);
                fs::create_dir_all(path.parent().expect("parent")).expect("source directory");
                fs::write(path, contents).expect("source fixture");
            }
            json!({ "snapshot": source.snapshot, "root": root })
        })
        .collect();
    let path = scratch.path().join("request.json");
    let evaluation = vendor(AT);
    fs::write(
        &path,
        json!({ "evaluation": evaluation, "members": members }).to_string(),
    )
    .expect("write request file");
    let mut cli = Command::new(env!("CARGO_BIN_EXE_quoin"));
    cli.arg("effective-access").arg("--request").arg(&path);
    for root in roots() {
        cli.arg("--module").arg(root);
    }
    let output = cli.output().expect("run Quoin");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let expected = evaluate(&corpus(Coverage::Complete, &Facts::default()), &evaluation)
        .expect("library report");
    assert_eq!(
        actual,
        serde_json::to_value(expected).expect("encode library report")
    );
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
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid Quire UTC time"));
}
