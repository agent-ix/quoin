// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-269 acceptance over Quire path families and effective access.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

mod access_modules;

use std::{fmt::Write as _, fs, path::PathBuf, process::Command};

use access_modules::Family;
use ix_trace_rs::trace;
use quoin_core::effective_access::Decision;
use quoin_core::field_lineage::{
    BranchEnd, DeclarationStatus, DestinationBinding, LineageDirection, LineageGap, LineageGapCode,
    LineageLimits, LineageRequest, trace as lineage,
};
use quoin_quire::paths::{
    Address, Corpus, Coverage, QueryMember, ReportStatus, SnapshotDocuments, Truncation, UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

const REPO: &str = "example/lineage";
const ARCH: &str = "agent-ix/spec-objects-architecture";
const SECURITY: &str = "agent-ix/spec-objects-security";
const FIELD: &[&str] = &["data_field"];
const MAPPING: &[&str] = &["field_mapping"];
const LOCATION: &[&str] = &["data_schema", "part", "data_sink"];
const SINK: &[&str] = &["data_sink"];
const CLASS: &[&str] = &["data_classification"];
const DECISION: &[&str] = &["class_reclassification"];
const CONNECTION: &[&str] = &["connection"];

macro_rules! family {
    ($package:expr, $name:literal, $from:expr, $to:expr) => {
        Family {
            package: $package,
            name: $name,
            verb: $name,
            from: $from,
            to: $to,
        }
    };
}

const FAMILIES: &[Family] = &[
    family!(ARCH, "maps_from", MAPPING, FIELD),
    family!(ARCH, "maps_to", MAPPING, FIELD),
    family!(ARCH, "located_in", FIELD, LOCATION),
    family!(
        ARCH,
        "carries",
        &["data_field", "connection", "data_sink"],
        CLASS
    ),
    family!(ARCH, "via_connection", MAPPING, CONNECTION),
    family!(ARCH, "crosses", CONNECTION, &["trust_boundary"]),
    family!(ARCH, "delivers_to", &["part", "connection"], SINK),
    family!(ARCH, "has_reclassification", MAPPING, DECISION),
    family!(SECURITY, "reclassifies_from", DECISION, CLASS),
    family!(SECURITY, "reclassifies_to", DECISION, CLASS),
    family!(SECURITY, "protects", &["control"], CONNECTION),
    family!(ARCH, "scopes_field_lineage", CONNECTION, FIELD),
];

fn addr(id: &str) -> Address {
    Address::new(REPO, id).expect("qualified fixture address")
}

fn snapshot(coverage: Coverage) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: REPO.into(),
            revision: "export-79".into(),
            coverage,
        },
        documents: Vec::new(),
    }
}

fn record(
    source: &mut SnapshotDocuments,
    kind: &str,
    id: &str,
    fields: &str,
    relations: &[(&str, &str)],
) {
    let mut document =
        format!("---\nid: {id}\ntitle: {id}\ntype: {kind}\nobject: {kind}\n{fields}\n");
    if !relations.is_empty() {
        document.push_str("relationships:\n");
        for (verb, target) in relations {
            writeln!(document, "  - {{type: {verb}, target: '{target}'}}").expect("write relation");
        }
    }
    writeln!(document, "---\n# {id}").expect("write fixture");
    source
        .documents
        .push((PathBuf::from(format!("spec/{id}.md")), document));
}

fn field(source: &mut SnapshotDocuments, id: &str, location: &str, classes: &[&str]) {
    let mut relations = vec![("located_in", location)];
    relations.extend(classes.iter().map(|&class| ("carries", class)));
    record(
        source,
        "data_field",
        id,
        &format!("field_path: payload.{id}"),
        &relations,
    );
}

fn mapping(
    source: &mut SnapshotDocuments,
    id: &str,
    from: &str,
    to: &str,
    fields: &str,
    extra: &[(&str, &str)],
) {
    let mut relations = vec![("maps_from", from), ("maps_to", to)];
    relations.extend(extra);
    record(source, "field_mapping", id, fields, &relations);
}

fn corpus(source: SnapshotDocuments) -> Corpus {
    let scratch = tempfile::tempdir().expect("scope directory");
    let modules = access_modules::roots(scratch.path(), FAMILIES)
        .iter()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .expect("module roots");
    Corpus::from_documents(
        &ModuleSelection::Closed(modules),
        &ScopeRoot::open(scratch.path()).expect("scope"),
        vec![source],
    )
    .expect("lineage corpus")
}

fn request(seed: &str, direction: LineageDirection) -> LineageRequest {
    LineageRequest {
        scope: "cedar".into(),
        as_of: UtcTime::parse("2026-12-21T10:00:00Z").expect("time"),
        seed: addr(seed),
        direction,
        limits: LineageLimits {
            max_depth: 12,
            max_paths: 100,
            max_work: 10_000,
        },
        destinations: Vec::new(),
        conditions: Vec::new(),
    }
}

fn sink(source: &mut SnapshotDocuments, id: &str, kind: &str, extra: &str) {
    record(
        source,
        "data_sink",
        id,
        &format!("kind: {kind}\nprocessor_agreement: covered\n{extra}"),
        &[],
    );
}

fn clinical(coverage: Coverage) -> SnapshotDocuments {
    let mut source = snapshot(coverage);
    record(
        &mut source,
        "data_classification",
        "HEALTH",
        "regulated_categories: [health]\ncharacteristics: [clinical:diagnosis]",
        &[],
    );
    sink(&mut source, "STORE", "datastore", "");
    field(&mut source, "DIAGNOSIS", "STORE", &["HEALTH"]);
    field(&mut source, "REPORT", "STORE", &[]);
    mapping(
        &mut source,
        "RENAME",
        "DIAGNOSIS",
        "REPORT",
        "kind: transform\noperation: Rename the diagnosis for reporting",
        &[],
    );
    for (field_id, location, kind, operation, extra) in [
        ("B", "BACKUP", "datastore", "replicate", ""),
        ("S", "SCREEN", "ui_screen", "copy", ""),
        ("L", "LOG", "log", "copy", ""),
        (
            "P",
            "PROMPT",
            "llm_prompt",
            "transfer",
            "processor: ClinicalModel\npurpose: [summarize]",
        ),
    ] {
        sink(&mut source, location, kind, extra);
        field(&mut source, field_id, location, &[]);
        let via = [("via_connection", "MODEL-LINK")];
        mapping(
            &mut source,
            &format!("MAP-{field_id}"),
            "REPORT",
            field_id,
            &format!("kind: {operation}"),
            if field_id == "P" { &via } else { &[] },
        );
    }
    record(
        &mut source,
        "connection",
        "MODEL-LINK",
        "",
        &[
            ("crosses", "MODEL-BOUNDARY"),
            ("delivers_to", "PROMPT"),
            ("scopes_field_lineage", "REPORT"),
        ],
    );
    record(
        &mut source,
        "trust_boundary",
        "MODEL-BOUNDARY",
        "trust_level: external",
        &[],
    );
    record(
        &mut source,
        "control",
        "MODEL-CONTROL",
        "safeguards: [encrypt-in-transit]",
        &[("protects", "MODEL-LINK")],
    );
    source
}

#[test]
#[trace("FR-269-AC-1")]
fn diagnosis_keeps_classification_through_rename_copy_replication_and_transfer() {
    let report = lineage(
        &corpus(clinical(Coverage::Complete)),
        &request("DIAGNOSIS", LineageDirection::Downstream),
    )
    .expect("clinical trace");
    for destination in ["STORE", "BACKUP", "SCREEN", "LOG", "PROMPT"] {
        assert_eq!(
            report.destinations[&addr(destination)].declaration,
            DeclarationStatus::Declared
        );
    }
    assert_eq!(report.paths.len(), 4);
    for path in &report.paths {
        assert_eq!(path.source.field, addr("DIAGNOSIS"));
        assert_eq!(path.hops.len(), 2);
        for hop in &path.hops {
            assert_eq!(hop.target.classifications, [addr("HEALTH")].into());
            assert!(
                hop.maps_from
                    .hops
                    .iter()
                    .any(|edge| edge.occurrence.path.ends_with(".md"))
            );
            assert_ne!(hop.maps_from, hop.maps_to);
        }
    }
    assert_eq!(
        report.controls[&addr("MODEL-LINK")],
        [addr("MODEL-CONTROL")]
    );
    assert!(
        report.context[&addr("MODEL-LINK")]
            .iter()
            .flat_map(|path| &path.hops)
            .any(|hop| hop.step == "crosses" && hop.reached == addr("MODEL-BOUNDARY"))
    );
    let prompt = &report.records[&addr("PROMPT")].fields;
    assert_eq!(prompt["processor"], "ClinicalModel");
    assert_eq!(prompt["purpose"], json!(["summarize"]));
}

fn wind(conflict: bool) -> SnapshotDocuments {
    let mut source = snapshot(Coverage::Complete);
    for (id, characteristic) in [
        ("SERIAL", "industrial:turbine-serial"),
        ("FLEET", "industrial:fleet-count"),
        ("OPERATOR", "industrial:site-confidential"),
        ("OTHER", "industrial:alternate-count"),
    ] {
        record(
            &mut source,
            "data_classification",
            id,
            &format!("characteristics: [{characteristic}]"),
            &[],
        );
    }
    sink(&mut source, "HISTORIAN", "datastore", "");
    sink(
        &mut source,
        "SUPPLIER",
        "outbound_message",
        "processor: SupplierFleetAnalytics\npurpose: [fleet-counts]",
    );
    field(&mut source, "T7", "HISTORIAN", &["SERIAL", "OPERATOR"]);
    field(&mut source, "T8", "HISTORIAN", &["SERIAL"]);
    field(&mut source, "TOTAL", "SUPPLIER", &[]);
    let mut substitution = vec![("has_reclassification", "APPROVED")];
    if conflict {
        substitution.push(("has_reclassification", "CONFLICT"));
    }
    mapping(
        &mut source,
        "MAP-T7",
        "T7",
        "TOTAL",
        "kind: transform\noperation: Count T7",
        &substitution,
    );
    mapping(
        &mut source,
        "MAP-T8",
        "T8",
        "TOTAL",
        "kind: transform\noperation: Count T8",
        &[("has_reclassification", "PROPOSED")],
    );
    for (id, status, target) in [
        ("APPROVED", "approved", "FLEET"),
        ("CONFLICT", "approved", "OTHER"),
        ("PROPOSED", "proposed", "FLEET"),
    ] {
        record(
            &mut source,
            "class_reclassification",
            id,
            &format!(
                "status: {status}\nowner: Fleet steward\nrationale: Check released fleet count\nevidence: [{{reference: fleet-review, revision: review-17}}]"
            ),
            &[("reclassifies_from", "SERIAL"), ("reclassifies_to", target)],
        );
    }
    source
}

#[test]
#[trace("FR-269-AC-2")]
fn supplier_recipient_traces_both_turbines_with_branch_local_reclassification() {
    for conflict in [false, true] {
        let report = lineage(
            &corpus(wind(conflict)),
            &request("SUPPLIER", LineageDirection::Upstream),
        )
        .expect("supplier trace");
        assert_eq!(report.paths.len(), 2);
        assert_eq!(report.seed_paths.len(), 1);
        let t7 = report
            .paths
            .iter()
            .find(|path| path.source.field == addr("T7"))
            .expect("T7 route");
        let t8 = report
            .paths
            .iter()
            .find(|path| path.source.field == addr("T8"))
            .expect("T8 route");
        let t7_hop = t7.hops.first().expect("aggregate T7");
        assert_eq!(
            t7_hop.target.classifications,
            [
                addr(if conflict { "SERIAL" } else { "FLEET" }),
                addr("OPERATOR"),
            ]
            .into()
        );
        assert_eq!(
            t8.hops
                .first()
                .expect("aggregate T8")
                .target
                .classifications,
            [addr("SERIAL")].into()
        );
        assert_eq!(
            t7_hop.substitutions.get(&addr("SERIAL")),
            (!conflict).then(|| addr("APPROVED")).as_ref()
        );
    }
}

#[test]
#[trace("FR-269-AC-3")]
fn malformed_transform_and_unknown_class_are_located_separately() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    field(&mut source, "SOURCE", "STORE", &[]);
    field(&mut source, "SINK", "STORE", &[]);
    mapping(
        &mut source,
        "NO-OP",
        "SOURCE",
        "SINK",
        "kind: transform",
        &[("has_reclassification", "DOES-NOT-EXIST")],
    );
    record(
        &mut source,
        "field_mapping",
        "NO-END",
        "kind: copy",
        &[("maps_from", "SOURCE")],
    );
    record(
        &mut source,
        "connection",
        "NO-MAP",
        "",
        &[("scopes_field_lineage", "SOURCE")],
    );
    let report = lineage(
        &corpus(source),
        &request("SOURCE", LineageDirection::Downstream),
    )
    .expect("partial trace");
    for (code, id) in [
        (LineageGapCode::IncompleteMapping, "NO-END"),
        (LineageGapCode::IncompleteTransform, "NO-OP"),
        (LineageGapCode::UnclassifiedBranch, "SINK"),
        (LineageGapCode::MissingConnectionMapping, "NO-MAP"),
        (LineageGapCode::UnresolvedReclassification, "NO-OP"),
    ] {
        assert!(
            report.gaps.contains(&LineageGap {
                code,
                address: addr(id)
            }),
            "missing {code:?}"
        );
    }
    assert_eq!(report.status, ReportStatus::Partial);

    let mut source = wind(false);
    let (_, approved) = source
        .documents
        .iter_mut()
        .find(|(path, _)| path.ends_with("APPROVED.md"))
        .expect("approval fixture");
    *approved = approved.replace("target: 'FLEET'", "target: 'MISSING-CLASS'");
    let report = lineage(
        &corpus(source),
        &request("T7", LineageDirection::Downstream),
    )
    .expect("unresolved approval trace");
    assert!(report.gaps.contains(&LineageGap {
        code: LineageGapCode::UnresolvedReclassification,
        address: addr("APPROVED"),
    }));
    assert_eq!(
        report.paths[0].hops[0].target.classifications,
        [addr("SERIAL"), addr("OPERATOR")].into()
    );
}

#[test]
#[trace("FR-269-AC-4")]
fn each_diamond_branch_keeps_its_cycle_closing_occurrence_and_bounds() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    for id in ["ROOT", "A", "B", "JOIN"] {
        field(&mut source, id, "STORE", &[]);
    }
    for (id, from, to) in [
        ("RA", "ROOT", "A"),
        ("RB", "ROOT", "B"),
        ("AJ", "A", "JOIN"),
        ("BJ", "B", "JOIN"),
        ("JR", "JOIN", "ROOT"),
    ] {
        mapping(&mut source, id, from, to, "kind: copy", &[]);
    }
    let corpus = corpus(source);
    let mut request = request("ROOT", LineageDirection::Downstream);
    let report = lineage(&corpus, &request).expect("both branches");
    let branches: Vec<_> = report
        .paths
        .iter()
        .map(|path| {
            assert_eq!(path.end, BranchEnd::Cycle);
            path.hops
                .iter()
                .map(|hop| hop.mapping.clone())
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        branches,
        vec![
            vec![addr("RA"), addr("AJ"), addr("JR")],
            vec![addr("RB"), addr("BJ"), addr("JR")]
        ]
    );
    request.limits.max_depth = 2;
    let limited = lineage(&corpus, &request).expect("depth limited report");
    assert!(limited.truncation.contains(&Truncation::MaxDepth));
    assert_eq!(limited.paths.len(), 2);
    assert!(
        limited
            .paths
            .iter()
            .all(|path| path.end == BranchEnd::Bound && path.hops.len() == 2)
    );
}

fn access_fixture(coverage: Coverage) -> SnapshotDocuments {
    let mut source = clinical(coverage);
    sink(&mut source, "EXTRA", "outbound_message", "");
    sink(&mut source, "DENIED-SINK", "outbound_message", "");
    record(
        &mut source,
        "principal",
        "VENDOR",
        "principal_kind: person\naffiliation: external",
        &[],
    );
    for (asset, permission, grant, decision) in [
        ("MODEL-ASSET", "READ-MODEL", "MODEL-GRANT", "allow"),
        ("EXTRA-ASSET", "READ-EXTRA", "EXTRA-GRANT", "allow"),
        ("DENIED-ASSET", "READ-DENIED", "DENIED-GRANT", "deny"),
    ] {
        record(
            &mut source,
            "asset",
            asset,
            "tenant: cedar\nasset_type: software",
            &[],
        );
        record(
            &mut source,
            "permission",
            permission,
            "tenant: cedar\nverb: read",
            &[("acts_on", asset)],
        );
        record(
            &mut source,
            "grant",
            grant,
            &format!(
                "tenant: cedar\ndecision: {decision}\nvalidity_interval: {{start: '2026-12-21T09:00:00Z', end: '2026-12-21T11:00:00Z'}}"
            ),
            &[
                ("granted_to", "VENDOR"),
                ("confers_permission", permission),
                ("applies_to_scope", asset),
            ],
        );
    }
    source
}

fn bound_request() -> LineageRequest {
    let mut evaluation = request("DIAGNOSIS", LineageDirection::Downstream);
    evaluation.destinations = [
        ("PROMPT", "MODEL-ASSET"),
        ("EXTRA", "EXTRA-ASSET"),
        ("DENIED-SINK", "DENIED-ASSET"),
    ]
    .into_iter()
    .map(|(destination, asset)| DestinationBinding {
        destination: addr(destination),
        asset: addr(asset),
        action: "read".into(),
    })
    .collect();
    evaluation
}

#[test]
#[trace("FR-269-AC-5")]
fn compares_allowed_destinations_and_retains_access_gaps() {
    let request = bound_request();
    for coverage in [Coverage::Complete, Coverage::Partial] {
        let report =
            lineage(&corpus(access_fixture(coverage)), &request).expect("destination joins");
        let extra = &report.destinations[&addr("EXTRA")];
        let partial = coverage == Coverage::Partial;
        assert_eq!(
            extra.declaration,
            if partial {
                DeclarationStatus::Unknown
            } else {
                DeclarationStatus::Absent
            }
        );
        let access = extra.access.as_ref().expect("extra access");
        assert_eq!(
            access.decisions[0].decision,
            if partial {
                Decision::Unknown
            } else {
                Decision::Allow
            }
        );
        assert_eq!(
            extra.allowed_without_declared_path,
            if partial {
                Vec::new()
            } else {
                vec![addr("VENDOR")]
            }
        );
        let denied = &report.destinations[&addr("DENIED-SINK")];
        assert!(denied.allowed_without_declared_path.is_empty());
        assert_eq!(
            denied.access.as_ref().expect("denied access").decisions[0].decision,
            Decision::Deny
        );
        let prompt = &report.destinations[&addr("PROMPT")];
        assert_eq!(prompt.declaration, DeclarationStatus::Declared);
        assert_eq!(
            prompt.access.as_ref().expect("prompt access").decisions[0].target,
            addr("MODEL-ASSET")
        );
        assert_eq!(
            prompt.access.as_ref().expect("prompt access").request.as_of,
            request.as_of
        );
        for missing in ["BACKUP", "SCREEN", "LOG", "STORE"] {
            assert!(report.destinations[&addr(missing)].access.is_none());
            assert!(report.gaps.contains(&LineageGap {
                code: LineageGapCode::MissingAccessBinding,
                address: addr(missing),
            }));
        }
    }
}

#[test]
#[trace("FR-269-AC-6")]
fn cli_and_library_return_the_same_report() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    let source = access_fixture(Coverage::Complete);
    for (path, content) in source.documents {
        let path = scratch.path().join("member").join(path);
        fs::create_dir_all(path.parent().expect("document parent")).expect("source directory");
        fs::write(path, content).expect("source fixture");
    }
    let evaluation = bound_request();
    let path = scratch.path().join("request.json");
    fs::write(
        &path,
        json!({
            "evaluation": evaluation,
            "members": [{ "snapshot": source.snapshot, "root": "member" }],
        })
        .to_string(),
    )
    .expect("write request file");
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command.args(["field-lineage", "--request"]).arg(path);
    for root in access_modules::roots(scratch.path(), FAMILIES) {
        command.arg("--module").arg(root);
    }
    let output = command.output().expect("run Quoin");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: Value = serde_json::from_slice(&output.stdout).expect("JSON report");
    let expected =
        lineage(&corpus(access_fixture(Coverage::Complete)), &evaluation).expect("library report");
    assert_eq!(
        actual,
        serde_json::to_value(expected).expect("encode library report")
    );
}

#[test]
#[trace("FR-269-AC-6")]
fn cli_rejects_invalid_request_without_a_report() {
    let scratch = tempfile::tempdir().expect("request directory");
    let path = scratch.path().join("request.json");
    fs::write(
        &path,
        r#"{"evaluation":{"scope":"cedar","as_of":"yesterday"},"members":[]}"#,
    )
    .expect("write request file");
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["field-lineage", "--request"])
        .arg(path)
        .arg("--module")
        .arg(scratch.path())
        .output()
        .expect("run Quoin");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid Quire UTC time"));
}
