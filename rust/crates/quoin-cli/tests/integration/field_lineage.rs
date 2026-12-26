// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-269 acceptance over Quire path families and effective access.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::{
    collections::BTreeSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use ix_trace_rs::trace;
use quoin_core::effective_access::Decision;
use quoin_core::field_lineage::{
    BranchEnd, DeclarationStatus, DestinationBinding, LineageDirection, LineageGap, LineageGapCode,
    LineageLimits, LineageRequest, trace as lineage,
};
use quoin_quire::paths::{
    Address, Corpus, Coverage, Dating, Direction, GapCode, Observation, QueryMember, ReportStatus,
    SnapshotDocuments, Truncation, UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

use super::access_modules::{self, Family};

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

pub(super) const FAMILIES: &[Family] = &[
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

/// One record's relations, each a verb and the id it names.
type Relations<'a> = &'a [(&'a str, &'a str)];

fn addr(id: &str) -> Address {
    Address::new(REPO, id).expect("qualified fixture address")
}

fn observed(from: &str, until: &str) -> Dating {
    let time = |text| UtcTime::parse(text).expect("fixture time");
    Dating::Observed(Observation {
        observed_at: time(from),
        fresh_until: time(until),
    })
}

fn snapshot(coverage: Coverage) -> SnapshotDocuments {
    SnapshotDocuments {
        snapshot: QueryMember {
            repo: REPO.into(),
            revision: "export-79".into(),
            coverage,
        },
        dating: observed("2026-12-21T00:00:00Z", "2026-12-22T00:00:00Z"),
        documents: Vec::new(),
    }
}

fn record(
    source: &mut SnapshotDocuments,
    kind: &str,
    id: &str,
    fields: &str,
    relations: Relations<'_>,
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
    extra: Relations<'_>,
) {
    let mut relations = vec![("maps_from", from), ("maps_to", to)];
    relations.extend(extra);
    record(source, "field_mapping", id, fields, &relations);
}

fn corpus(source: SnapshotDocuments) -> Corpus {
    corpus_with(source, false)
}

/// Load the source, on request with types that refuse unknown and missing keys.
fn corpus_with(source: SnapshotDocuments, strict: bool) -> Corpus {
    let scratch = tempfile::tempdir().expect("scope directory");
    let roots = access_modules::roots(scratch.path(), FAMILIES);
    if strict {
        access_modules::strict(&roots);
    }
    let modules = roots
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
        "option_type: preventive\nsafeguards: [encrypt-in-transit]",
        &[("protects", "MODEL-LINK")],
    );
    source
}

#[test]
#[trace("FR-269-AC-1")]
fn diagnosis_keeps_classification_through_rename_copy_replication_and_transfer() {
    let source = clinical(Coverage::Complete);
    let report = lineage(
        &corpus(source.clone()),
        &request("DIAGNOSIS", LineageDirection::Downstream),
    )
    .expect("clinical trace");
    for (field, destination) in [
        ("DIAGNOSIS", "STORE"),
        ("REPORT", "STORE"),
        ("B", "BACKUP"),
        ("S", "SCREEN"),
        ("L", "LOG"),
        ("P", "PROMPT"),
    ] {
        assert_eq!(
            report.destinations[&addr(destination)].declaration,
            DeclarationStatus::Declared
        );
        let witness = report.context[&addr(field)]
            .iter()
            .find(|path| {
                path.hops
                    .first()
                    .is_some_and(|hop| hop.step == "located_in")
            })
            .expect("native location witness");
        assert_eq!(witness.root, addr(field));
        assert_eq!(witness.hops.len(), 1);
        let hop = &witness.hops[0];
        assert_eq!(hop.direction, Direction::Forward);
        assert_eq!(hop.reached, addr(destination));
        assert_eq!(
            hop.occurrence.family,
            "agent-ix/spec-objects-architecture:located_in"
        );
        assert_eq!(hop.occurrence.path, format!("spec/{field}.md"));
        assert_eq!(hop.occurrence.revision, source.snapshot.revision);
        let (_, document) = source
            .documents
            .iter()
            .find(|(path, _)| path == Path::new(&hop.occurrence.path))
            .expect("authoring field");
        let [start, end] = hop
            .occurrence
            .span
            .map(|offset| usize::try_from(offset).expect("valid offset"));
        let authored = document.get(start..end).expect("valid location span");
        assert!(authored.contains("type: located_in"));
        assert!(authored.contains(&format!("target: '{destination}'")));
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
                    .any(|edge| Path::new(&edge.occurrence.path).extension() == Some("md".as_ref()))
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
    field(&mut source, "TOTAL", "HISTORIAN", &[]);
    record(
        &mut source,
        "connection",
        "SUPPLIER-LINK",
        "",
        &[
            ("delivers_to", "SUPPLIER"),
            ("scopes_field_lineage", "TOTAL"),
        ],
    );
    let mut substitution = vec![
        ("has_reclassification", "APPROVED"),
        ("via_connection", "SUPPLIER-LINK"),
    ];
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
        &[
            ("has_reclassification", "PROPOSED"),
            ("via_connection", "SUPPLIER-LINK"),
        ],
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
#[trace("FR-269-AC-14")]
fn only_a_control_in_force_on_the_day_of_the_request_is_listed() {
    // The day of the request is 2026-12-21.
    for (stated, listed) in [
        ("", true),
        ("status: approved", true),
        ("status: ' REJECTED '", false),
        ("status: [approved, rejected]", false),
        ("status: ''", false),
        ("validity_interval: {start: '2026-12-21'}", true),
        ("validity_interval: {start: '2026-12-22'}", false),
        ("validity_interval: {start: '2026-12-21T09:00:00Z'}", false),
        (
            "validity_interval: {start: '2026-01-01', end: '2026-12-22'}",
            true,
        ),
        (
            "validity_interval: {start: '2026-01-01', end: '2026-12-21'}",
            false,
        ),
        ("validity_interval: {end: '2027-01-01'}", false),
        ("validity_interval: {start: '2026-01-01 00:00:00Z'}", false),
    ] {
        let mut source = clinical(Coverage::Complete);
        replace(
            &mut source,
            "MODEL-CONTROL",
            "safeguards: [encrypt-in-transit]",
            &format!("safeguards: [encrypt-in-transit]\n{stated}"),
        );
        let report = lineage(
            &corpus(source),
            &request("DIAGNOSIS", LineageDirection::Downstream),
        )
        .expect("clinical trace");
        let expected = listed.then(|| vec![addr("MODEL-CONTROL")]);
        assert_eq!(
            report.controls.get(&addr("MODEL-LINK")),
            expected.as_ref(),
            "{stated}"
        );
        assert_eq!(
            report.records.contains_key(&addr("MODEL-CONTROL")),
            listed,
            "{stated}"
        );
    }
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
        assert_eq!(report.seed_paths.len(), 2);
        for path in &report.seed_paths {
            assert_eq!(path.root, addr("SUPPLIER"));
            assert_eq!(path.hops.len(), 3);
            assert_eq!(path.hops[0].step, "delivers_to");
            assert_eq!(path.hops[0].direction, Direction::Reverse);
            assert_eq!(path.hops[0].reached, addr("SUPPLIER-LINK"));
            assert_eq!(path.hops[1].step, "via_connection");
            assert_eq!(path.hops[1].direction, Direction::Reverse);
            assert_eq!(path.hops[2].step, "maps_to");
            assert_eq!(path.hops[2].reached, addr("TOTAL"));
        }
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
#[trace("FR-269-AC-2")]
fn upstream_sink_accepts_direct_location_and_part_delivery() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "DIRECT-SINK", "datastore", "");
    sink(&mut source, "DELIVERED-SINK", "datastore", "");
    record(
        &mut source,
        "part",
        "DELIVERY-PART",
        "",
        &[("delivers_to", "DELIVERED-SINK")],
    );
    field(&mut source, "DIRECT-FIELD", "DIRECT-SINK", &[]);
    field(&mut source, "PART-FIELD", "DELIVERY-PART", &[]);
    let corpus = corpus(source);
    for (sink, field, steps) in [
        ("DIRECT-SINK", "DIRECT-FIELD", ["located_in"].as_slice()),
        (
            "DELIVERED-SINK",
            "PART-FIELD",
            ["delivers_to", "located_in"].as_slice(),
        ),
    ] {
        let report =
            lineage(&corpus, &request(sink, LineageDirection::Upstream)).expect("upstream sink");
        assert_eq!(report.paths.len(), 1);
        assert_eq!(report.paths[0].source.field, addr(field));
        assert_eq!(report.seed_paths.len(), 1);
        assert_eq!(report.seed_paths[0].root, addr(sink));
        assert_eq!(
            report.seed_paths[0]
                .hops
                .iter()
                .map(|hop| hop.step.as_str())
                .collect::<Vec<_>>(),
            steps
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
#[trace("FR-269-AC-2", "FR-269-AC-3")]
fn unresolved_approval_preserves_an_independent_substitution() {
    let mut source = wind(true);
    let (_, incomplete) = source
        .documents
        .iter_mut()
        .find(|(path, _)| path.ends_with("CONFLICT.md"))
        .expect("second decision fixture");
    *incomplete = incomplete
        .replace("target: 'SERIAL'", "target: 'OPERATOR'")
        .replace("target: 'OTHER'", "target: 'MISSING-CLASS'");
    let report = lineage(
        &corpus(source),
        &request("T7", LineageDirection::Downstream),
    )
    .expect("partial reclassification");
    let hop = &report.paths[0].hops[0];
    assert_eq!(
        hop.target.classifications,
        [addr("FLEET"), addr("OPERATOR")].into()
    );
    assert_eq!(hop.substitutions.len(), 1);
    assert_eq!(
        hop.substitutions.get(&addr("SERIAL")),
        Some(&addr("APPROVED"))
    );
    assert!(report.gaps.contains(&LineageGap {
        code: LineageGapCode::UnresolvedReclassification,
        address: addr("CONFLICT"),
    }));
    assert_eq!(report.status, ReportStatus::Partial);
}

#[test]
#[trace("FR-269-AC-3")]
fn unmapped_connection_retains_the_upstream_delivery_and_coverage_gap() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    sink(&mut source, "RECIPIENT", "outbound_message", "");
    field(&mut source, "SOURCE", "STORE", &[]);
    record(
        &mut source,
        "connection",
        "UNMAPPED",
        "",
        &[
            ("scopes_field_lineage", "SOURCE"),
            ("delivers_to", "RECIPIENT"),
        ],
    );
    let report = lineage(
        &corpus(source),
        &request("RECIPIENT", LineageDirection::Upstream),
    )
    .expect("partial upstream trace");
    assert!(report.paths.is_empty());
    assert_eq!(report.seed_paths, []);
    assert_eq!(report.records[&addr("UNMAPPED")].kind, "connection");
    assert!(report.context[&addr("RECIPIENT")].iter().any(|path| {
        path.hops.first().is_some_and(|hop| {
            hop.step == "delivers_to"
                && hop.direction == Direction::Reverse
                && hop.reached == addr("UNMAPPED")
        })
    }));
    assert!(report.gaps.contains(&LineageGap {
        code: LineageGapCode::MissingConnectionMapping,
        address: addr("UNMAPPED"),
    }));
    assert!(report.gaps.contains(&LineageGap {
        code: LineageGapCode::MissingSeedField,
        address: addr("RECIPIENT"),
    }));
    assert_eq!(report.status, ReportStatus::Partial);
}

#[test]
#[trace("FR-269-AC-3", "FR-269-AC-4")]
fn truncated_mapping_discovery_keeps_delivery_without_a_coverage_gap() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    sink(&mut source, "VENDOR", "datastore", "");
    field(&mut source, "SRC", "STORE", &[]);
    record(
        &mut source,
        "connection",
        "VENDOR-LINK",
        "",
        &[("scopes_field_lineage", "SRC"), ("delivers_to", "VENDOR")],
    );
    record(
        &mut source,
        "field_mapping",
        "BAD-MAP",
        "kind: transfer",
        &[("maps_from", "SRC"), ("via_connection", "VENDOR-LINK")],
    );
    // Quire visits unresolved reverse candidates before following the resolved edge.
    record(
        &mut source,
        "field_mapping",
        "OUTSIDE-MAP",
        "kind: transfer",
        &[("via_connection", "MISSING-CONNECTION")],
    );
    let mut evaluation = request("VENDOR", LineageDirection::Upstream);
    evaluation.limits.max_work = 5;
    let report = lineage(&corpus(source), &evaluation).expect("bounded upstream trace");

    assert_eq!(report.status, ReportStatus::Partial);
    assert!(report.truncation.contains(&Truncation::MaxWork));
    assert!(report.context[&addr("VENDOR")].iter().any(|path| {
        path.hops.first().is_some_and(|hop| {
            hop.step == "delivers_to"
                && hop.direction == Direction::Reverse
                && hop.reached == addr("VENDOR-LINK")
                && hop.occurrence.path == "spec/VENDOR-LINK.md"
        })
    }));
    assert_eq!(report.context[&addr("VENDOR-LINK")], []);
    assert!(!report.gaps.contains(&LineageGap {
        code: LineageGapCode::MissingConnectionMapping,
        address: addr("VENDOR-LINK"),
    }));
}

#[test]
#[trace("FR-269-AC-3")]
fn upstream_sink_locates_malformed_endpoints_on_a_scoped_connection() {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    sink(&mut source, "VENDOR", "datastore", "");
    field(&mut source, "SRC", "STORE", &[]);
    field(&mut source, "DST", "STORE", &[]);
    record(
        &mut source,
        "connection",
        "VENDOR-LINK",
        "",
        &[("scopes_field_lineage", "SRC"), ("delivers_to", "VENDOR")],
    );
    let via = ("via_connection", "VENDOR-LINK");
    let from = ("maps_from", "SRC");
    let to = ("maps_to", "DST");
    let cases: &[(Option<Relations<'_>>, bool)] = &[
        (Some(&[from, via]), false),
        (Some(&[from, via]), true),
        (Some(&[to, via]), true),
        (Some(&[from, ("maps_to", "MISSING"), via]), true),
        (Some(&[from, ("maps_to", "STORE"), via]), true),
        (Some(&[from, to, to, via]), true),
        (None, true),
    ];
    for &(malformed, with_valid) in cases {
        let mut fixture = source.clone();
        if let Some(relations) = malformed {
            record(
                &mut fixture,
                "field_mapping",
                "BAD-MAP",
                "kind: transfer",
                relations,
            );
        }
        if with_valid {
            mapping(
                &mut fixture,
                "GOOD-MAP",
                "SRC",
                "DST",
                "kind: transfer",
                &[via],
            );
        }
        let report = lineage(
            &corpus(fixture),
            &request("VENDOR", LineageDirection::Upstream),
        )
        .expect("upstream sink trace");
        let endpoints: Vec<_> = report
            .gaps
            .iter()
            .filter(|gap| gap.code == LineageGapCode::IncompleteMapping)
            .map(|gap| gap.address.clone())
            .collect();
        assert_eq!(
            endpoints.as_slice(),
            malformed.map(|_| addr("BAD-MAP")).as_slice(),
            "mapping relations {malformed:?} with valid sibling {with_valid}"
        );
        assert!(!report.gaps.contains(&LineageGap {
            code: LineageGapCode::MissingConnectionMapping,
            address: addr("VENDOR-LINK"),
        }));
        assert!(report.context[&addr("VENDOR")].iter().any(|path| {
            path.hops.first().is_some_and(|hop| {
                hop.step == "delivers_to"
                    && hop.direction == Direction::Reverse
                    && hop.reached == addr("VENDOR-LINK")
                    && hop.occurrence.path == "spec/VENDOR-LINK.md"
            })
        }));
        if malformed.is_some() {
            assert_eq!(report.status, ReportStatus::Partial);
            assert!(report.context[&addr("VENDOR-LINK")].iter().any(|path| {
                path.hops.first().is_some_and(|hop| {
                    hop.step == "via_connection"
                        && hop.direction == Direction::Reverse
                        && hop.reached == addr("BAD-MAP")
                        && hop.occurrence.path == "spec/BAD-MAP.md"
                })
            }));
        }
        if with_valid {
            assert_eq!(report.paths.len(), 1);
            assert_eq!(report.paths[0].source.field, addr("SRC"));
            assert_eq!(report.paths[0].hops[0].mapping, addr("GOOD-MAP"));
        } else {
            assert_eq!(report.seed_paths, []);
            assert!(report.paths.is_empty());
        }
    }
}

fn diamond() -> Corpus {
    let mut source = snapshot(Coverage::Complete);
    sink(&mut source, "STORE", "datastore", "");
    for id in ["ROOT", "A", "B", "JOIN", "B1", "B2", "B3", "B4", "B5", "B6"] {
        field(&mut source, id, "STORE", &[]);
    }
    for (id, from, to) in [
        ("RA", "ROOT", "A"),
        ("RB", "ROOT", "B"),
        ("AJ", "A", "JOIN"),
        ("BB1", "B", "B1"),
        ("BB2", "B1", "B2"),
        ("BB3", "B2", "B3"),
        ("BB4", "B3", "B4"),
        ("BB5", "B4", "B5"),
        ("BB6", "B5", "B6"),
        ("BJ", "B6", "JOIN"),
        ("JR", "JOIN", "ROOT"),
    ] {
        mapping(&mut source, id, from, to, "kind: copy", &[]);
    }
    corpus(source)
}

#[test]
#[trace("FR-269-AC-4")]
fn each_diamond_branch_keeps_its_cycle_closing_occurrence_and_bounds() {
    let corpus = diamond();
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
            ["RB", "BB1", "BB2", "BB3", "BB4", "BB5", "BB6", "BJ", "JR"]
                .map(addr)
                .to_vec()
        ]
    );
    request.limits.max_depth = 2;
    let limited = lineage(&corpus, &request).expect("depth limited report");
    assert!(limited.truncation.contains(&Truncation::MaxDepth));
    assert_eq!(limited.status, ReportStatus::Partial);
    assert_eq!(limited.paths.len(), 2);
    assert!(
        limited
            .paths
            .iter()
            .all(|path| path.end == BranchEnd::Bound && path.hops.len() == 2)
    );
}

#[test]
#[trace("FR-269-AC-4")]
fn path_and_work_bounds_retain_the_completed_branch() {
    let corpus = diamond();
    let mut request = request("ROOT", LineageDirection::Downstream);
    let limits = request.limits;
    for (bound, path_count) in [(Truncation::MaxPaths, 1), (Truncation::MaxWork, 2)] {
        request.limits = if bound == Truncation::MaxPaths {
            LineageLimits {
                max_paths: 1,
                ..limits
            }
        } else {
            LineageLimits {
                max_work: 9,
                ..limits
            }
        };
        let limited = lineage(&corpus, &request).expect("bounded trace");
        assert!(limited.truncation.contains(&bound), "missing {bound:?}");
        assert_eq!(limited.status, ReportStatus::Partial);
        assert_eq!(limited.paths.len(), path_count);
        let first = &limited.paths[0];
        assert_eq!(first.end, BranchEnd::Cycle);
        assert_eq!(
            first
                .hops
                .iter()
                .map(|hop| hop.mapping.clone())
                .collect::<Vec<_>>(),
            [addr("RA"), addr("AJ"), addr("JR")]
        );
        if let Some(second) = limited.paths.get(1) {
            assert_eq!(second.end, BranchEnd::Bound);
            assert_eq!(second.hops[0].mapping, addr("RB"));
        }
    }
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
        assert_eq!(denied.allowed_without_declared_path, []);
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
#[trace("FR-269-AC-5")]
fn incomplete_snapshots_keep_unresolved_binding_endpoints_unknown() {
    let mut evaluation = bound_request();
    evaluation.destinations[0].asset = addr("UNRESOLVED-ASSET");
    evaluation.destinations[1].destination = addr("UNRESOLVED-SINK");
    let report = lineage(&corpus(access_fixture(Coverage::Partial)), &evaluation)
        .expect("partial bindings report");
    let sink = &report.destinations[&addr("UNRESOLVED-SINK")];
    assert_eq!(sink.declaration, DeclarationStatus::Unknown);
    assert!(sink.access.is_none());
    assert_eq!(sink.allowed_without_declared_path, []);
    let prompt = &report.destinations[&addr("PROMPT")];
    assert_eq!(prompt.declaration, DeclarationStatus::Declared);
    assert!(prompt.access.is_none());
    assert_eq!(prompt.allowed_without_declared_path, []);
    for unresolved in ["UNRESOLVED-ASSET", "UNRESOLVED-SINK"] {
        assert!(report.gaps.contains(&LineageGap {
            code: LineageGapCode::UnresolvedDestinationBinding,
            address: addr(unresolved),
        }));
    }
}

fn run_cli(scratch: &Path, source: SnapshotDocuments, evaluation: &LineageRequest) -> Output {
    for (path, content) in source.documents {
        let path = scratch.join("member").join(path);
        fs::create_dir_all(path.parent().expect("document parent")).expect("source directory");
        fs::write(path, content).expect("source fixture");
    }
    let path = scratch.join("request.json");
    fs::write(
        &path,
        json!({
            "evaluation": evaluation,
            "members": [{
                "snapshot": source.snapshot,
                "observation": source.dating.observation(),
                "root": "member",
            }],
        })
        .to_string(),
    )
    .expect("write request file");
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command.args(["field-lineage", "--request"]).arg(path);
    for root in access_modules::roots(scratch, FAMILIES) {
        command.arg("--module").arg(root);
    }
    command.output().expect("run Quoin")
}

#[test]
#[trace("FR-269-AC-6")]
fn cli_and_library_return_the_same_report() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    let evaluation = bound_request();
    let output = run_cli(
        scratch.path(),
        access_fixture(Coverage::Complete),
        &evaluation,
    );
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
#[trace("FR-269-AC-5", "FR-269-AC-6")]
fn cli_refuses_a_binding_with_a_missing_endpoint_in_a_complete_snapshot() {
    let scratch = tempfile::tempdir().expect("snapshot directory");
    for (destination, asset) in [("PHANTOM-SINK", "EXTRA-ASSET"), ("EXTRA", "MISSING-ASSET")] {
        let mut evaluation = bound_request();
        evaluation.destinations = vec![DestinationBinding {
            destination: addr(destination),
            asset: addr(asset),
            action: "read".into(),
        }];
        let output = run_cli(
            scratch.path(),
            access_fixture(Coverage::Complete),
            &evaluation,
        );
        assert!(!output.status.success());
        assert_eq!(output.stdout, b"");
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("destination binding endpoint does not resolve in its complete snapshot")
        );
    }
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
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid Quire UTC time"));
}

#[test]
#[trace("FR-269-AC-9")]
fn a_mapping_from_a_record_that_is_not_there_keeps_the_trace_partial() {
    let mut source = wind(false);
    replace(&mut source, "MAP-T8", "target: 'T8'", "target: 'GONE'");
    let report = lineage(
        &corpus(source),
        &request("T7", LineageDirection::Downstream),
    )
    .expect("trace beside a lost source");
    assert_eq!(report.status, ReportStatus::Partial);
    assert!(
        report.path_gaps.iter().any(|gap| {
            gap.code == GapCode::DanglingTarget && gap.reference.as_deref() == Some("GONE")
        }),
        "{:#?}",
        report.path_gaps
    );
}

fn document<'a>(source: &'a mut SnapshotDocuments, id: &str) -> &'a mut String {
    let path = PathBuf::from(format!("spec/{id}.md"));
    let (_, text) = source
        .documents
        .iter_mut()
        .find(|(file, _)| *file == path)
        .expect("fixture declaration");
    text
}

fn replace(source: &mut SnapshotDocuments, id: &str, before: &str, after: &str) {
    let text = document(source, id);
    assert!(text.contains(before), "cannot alter {id}: {before}");
    *text = text.replacen(before, after, 1);
}

/// `EXTRA` is a bound destination that no mapping leads to.
fn assert_extra(source: SnapshotDocuments, expected: DeclarationStatus, context: &str) {
    let report = lineage(&corpus(source), &bound_request()).expect("bound trace");
    let extra = &report.destinations[&addr("EXTRA")];
    assert_eq!(extra.declaration, expected, "{context}");
    assert_eq!(
        extra.allowed_without_declared_path.is_empty(),
        expected == DeclarationStatus::Unknown,
        "{context}"
    );
}

#[test]
#[trace("FR-269-AC-7")]
fn field_lineage_cut_mapping_is_not_complete() {
    let mut source = access_fixture(Coverage::Complete);
    assert_extra(source.clone(), DeclarationStatus::Absent, "whole records");
    let text = document(&mut source, "MAP-P");
    text.truncate(text.len() / 2);
    let report = lineage(&corpus(source.clone()), &bound_request()).expect("cut mapping");
    assert_eq!(report.status, ReportStatus::Partial);
    assert_eq!(
        report.destinations[&addr("PROMPT")].declaration,
        DeclarationStatus::Unknown
    );
    assert!(
        report.path_gaps.iter().any(|gap| {
            gap.code == GapCode::PartialSource && gap.reference.as_deref() == Some("spec/MAP-P.md")
        }),
        "{:#?}",
        report.path_gaps
    );
    assert_extra(source, DeclarationStatus::Unknown, "cut mapping");
}

#[test]
#[trace("FR-269-AC-5", "FR-293-AC-6")]
fn absent_means_that_the_trace_found_every_destination() {
    let whole = access_fixture(Coverage::Complete);
    let mut cut = whole.clone();
    let text = document(&mut cut, "MAP-P");
    text.truncate(text.len() / 2);
    let mut unattached = whole.clone();
    let source = "  - {type: maps_from, target: 'REPORT'}\n";
    replace(&mut unattached, "MAP-B", source, "");
    let mut shallow = bound_request();
    shallow.limits.max_depth = 1;
    for (name, source, request, expected) in [
        ("whole records", whole.clone(), bound_request(), true),
        ("a source gap", cut, bound_request(), false),
        ("a lineage gap", unattached, bound_request(), false),
        ("a bound", whole, shallow, false),
    ] {
        let report = lineage(&corpus(source), &request).expect("bound trace");
        assert_eq!(report.reaches_every_destination(), expected, "{name}");
        let verdict = report.destinations[&addr("EXTRA")].declaration;
        assert_eq!(verdict == DeclarationStatus::Absent, expected, "{name}");
    }
}

#[test]
#[trace("FR-269-AC-8")]
fn lineage_reports_each_repository_that_it_needs_and_the_request_omits() {
    for (id, verb, target) in [
        ("MAP-P", "via_connection", "MODEL-LINK"),
        ("MODEL-LINK", "delivers_to", "PROMPT"),
        ("MODEL-LINK", "crosses", "MODEL-BOUNDARY"),
        ("DIAGNOSIS", "carries", "HEALTH"),
        ("RENAME", "maps_to", "REPORT"),
    ] {
        let mut source = access_fixture(Coverage::Complete);
        replace(
            &mut source,
            id,
            &format!("{{type: {verb}, target: '{target}'}}"),
            &format!("{{type: {verb}, target: 'ix://example/partners/ELSEWHERE'}}"),
        );
        let report = lineage(&corpus(source.clone()), &bound_request()).expect("omitted member");
        assert_eq!(report.status, ReportStatus::Partial, "{verb}");
        assert!(
            report.path_gaps.iter().any(|gap| {
                gap.code == GapCode::MissingMember
                    && gap.repo.as_deref() == Some("example/partners")
            }),
            "{verb}: {:#?}",
            report.path_gaps
        );
        assert_extra(source, DeclarationStatus::Unknown, verb);
    }
}

#[test]
#[trace("FR-269-AC-8")]
fn a_rejected_reclassification_needs_no_further_repository() {
    for (status, expected) in [
        ("rejected", DeclarationStatus::Absent),
        ("approved", DeclarationStatus::Unknown),
    ] {
        let mut source = access_fixture(Coverage::Complete);
        replace(
            &mut source,
            "RENAME",
            "relationships:\n",
            "relationships:\n  - {type: has_reclassification, target: 'DECISION'}\n",
        );
        record(
            &mut source,
            "class_reclassification",
            "DECISION",
            &format!(
                "status: {status}\nowner: Data steward\nrationale: Aggregated\nevidence: [{{reference: review, revision: r1}}]"
            ),
            &[
                ("reclassifies_from", "HEALTH"),
                ("reclassifies_to", "ix://example/partners/PUBLIC"),
            ],
        );
        assert_extra(source, expected, status);
    }
}

#[test]
#[trace("FR-269-AC-9")]
fn a_mapping_without_a_source_leaves_no_destination_absent() {
    let mut source = access_fixture(Coverage::Complete);
    replace(
        &mut source,
        "MAP-B",
        "  - {type: maps_from, target: 'REPORT'}\n",
        "",
    );
    let report = lineage(&corpus(source.clone()), &bound_request()).expect("unattached mapping");
    assert!(report.gaps.contains(&LineageGap {
        code: LineageGapCode::IncompleteMapping,
        address: addr("MAP-B"),
    }));
    assert_extra(source, DeclarationStatus::Unknown, "unattached mapping");
}

/// The bound clinical trace with a reclassification and a delivering part, so
/// that it passes every type that lineage reads.
fn whole_trace() -> SnapshotDocuments {
    let mut source = access_fixture(Coverage::Complete);
    replace(
        &mut source,
        "RENAME",
        "relationships:\n",
        "relationships:\n  - {type: has_reclassification, target: 'DECISION'}\n",
    );
    record(
        &mut source,
        "class_reclassification",
        "DECISION",
        "status: approved\nowner: Data steward\nrationale: Aggregated\nevidence: [{reference: review, revision: r1}]",
        &[
            ("reclassifies_from", "HEALTH"),
            ("reclassifies_to", "PUBLIC"),
        ],
    );
    record(
        &mut source,
        "data_classification",
        "PUBLIC",
        "regulated_categories: [none]\ncharacteristics: [public:aggregate]",
        &[],
    );
    record(
        &mut source,
        "part",
        "GATEWAY",
        "",
        &[("delivers_to", "BACKUP")],
    );
    field(&mut source, "G", "GATEWAY", &[]);
    mapping(&mut source, "MAP-G", "REPORT", "G", "kind: copy", &[]);
    source
}

#[test]
#[trace("FR-269-AC-10")]
fn each_type_that_a_trace_passes_is_checked_for_misspelled_keys_and_relations() {
    let whole = lineage(&corpus_with(whole_trace(), true), &bound_request()).expect("trace");
    assert!(whole.path_gaps.is_empty(), "{:#?}", whole.path_gaps);
    assert_eq!(
        whole.destinations[&addr("EXTRA")].declaration,
        DeclarationStatus::Absent
    );

    for (id, before, after, place) in [
        (
            "REPORT",
            "{type: located_in",
            "{typ: located_in",
            "relationships[0].typ",
        ),
        ("REPORT", "field_path:", "note: x\nfield_path:", "note"),
        (
            "MAP-B",
            "{type: maps_to",
            "{typ: maps_to",
            "relationships[1].typ",
        ),
        (
            "MAP-B",
            "{type: maps_from",
            "{type: maps_form",
            "relationships: maps_form",
        ),
        ("MAP-B", "kind:", "note: x\nkind:", "note"),
        (
            "MODEL-LINK",
            "{type: delivers_to",
            "{typ: delivers_to",
            "relationships[1].typ",
        ),
        (
            "MODEL-LINK",
            "{type: scopes_field_lineage",
            "{type: scope_field_lineage",
            "relationships: scope_field_lineage",
        ),
        (
            "BACKUP",
            "kind:",
            "audience_role: [nurse]\nkind:",
            "audience_role",
        ),
        (
            "GATEWAY",
            "{type: delivers_to",
            "{typ: delivers_to",
            "relationships[0].typ",
        ),
        ("DECISION", "status:", "note: x\nstatus:", "note"),
    ] {
        let mut source = whole_trace();
        replace(&mut source, id, before, after);
        let report = lineage(&corpus_with(source, true), &bound_request()).expect("faulty trace");
        let expected = format!("spec/{id}.md: {place}");
        assert!(
            report.path_gaps.iter().any(|gap| {
                gap.code == GapCode::InvalidDeclaration
                    && gap.reference.as_deref() == Some(expected.as_str())
            }),
            "{expected}: {:#?}",
            report.path_gaps
        );
        assert_eq!(report.status, ReportStatus::Partial, "{expected}");
        assert_eq!(
            report.destinations[&addr("EXTRA")].declaration,
            DeclarationStatus::Unknown,
            "{expected}"
        );
    }
}

#[test]
#[trace("FR-269-AC-10")]
fn a_misspelled_scope_of_a_connection_that_no_mapping_uses_is_a_gap() {
    let mut source = access_fixture(Coverage::Complete);
    record(
        &mut source,
        "connection",
        "SPARE-LINK",
        "",
        &[("scope_field_lineage", "REPORT")],
    );
    let report = lineage(&corpus_with(source, true), &bound_request()).expect("trace");
    assert!(
        report.path_gaps.iter().any(|gap| {
            gap.code == GapCode::InvalidDeclaration
                && gap.reference.as_deref()
                    == Some("spec/SPARE-LINK.md: relationships: scope_field_lineage")
        }),
        "{:#?}",
        report.path_gaps
    );
}

#[test]
#[trace("FR-269-AC-10")]
fn a_record_of_another_type_that_scopes_a_field_is_a_gap() {
    let mut source = access_fixture(Coverage::Complete);
    record(
        &mut source,
        "conection",
        "SPARE-LINK",
        "",
        &[("scopes_field_lineage", "REPORT")],
    );
    let report = lineage(&corpus_with(source, true), &bound_request()).expect("trace");
    assert!(
        report.path_gaps.iter().any(|gap| {
            gap.code == GapCode::TypeMismatch
                && gap.reference.as_deref() == Some("spec/SPARE-LINK.md: scopes_field_lineage")
        }),
        "{:#?}",
        report.path_gaps
    );
    assert_eq!(report.status, ReportStatus::Partial);
}

#[test]
#[trace("FR-269-AC-10")]
fn a_key_of_a_mapping_that_the_trace_does_not_reach_is_no_gap() {
    let mut source = access_fixture(Coverage::Complete);
    field(&mut source, "OTHER", "STORE", &[]);
    field(&mut source, "OTHER-COPY", "STORE", &[]);
    mapping(
        &mut source,
        "MAP-OTHER",
        "OTHER",
        "OTHER-COPY",
        "kind: copy\nnote: x",
        &[],
    );
    let report = lineage(&corpus_with(source, true), &bound_request()).expect("trace");
    assert!(report.path_gaps.is_empty(), "{:#?}", report.path_gaps);
}

#[test]
#[trace("FR-269-AC-12")]
fn a_trace_declares_nothing_for_a_time_that_its_records_do_not_cover() {
    let request = bound_request();
    let covered = lineage(&corpus(access_fixture(Coverage::Complete)), &request).expect("trace");
    assert_eq!(covered.path_gaps, BTreeSet::new());
    assert!(covered.observations.contains_key(REPO));
    for (dating, code, reference) in [
        (
            observed("2026-12-21T09:00:00Z", "2026-12-21T10:00:00Z"),
            GapCode::StaleSource,
            "export-79: observed at 2026-12-21T09:00:00Z, fresh until 2026-12-21T10:00:00Z, \
             asked for 2026-12-21T10:00:00Z",
        ),
        (
            Dating::NotStated,
            GapCode::MissingField,
            "export-79: no observation is stated, so its age was not checked",
        ),
    ] {
        let mut source = access_fixture(Coverage::Complete);
        source.dating = dating;
        let report = lineage(&corpus(source), &request).expect("trace of old records");
        assert_eq!(report.status, ReportStatus::Partial, "{reference}");
        assert!(
            report.path_gaps.iter().any(|gap| {
                gap.code == code
                    && gap.repo.as_deref() == Some(REPO)
                    && gap.reference.as_deref() == Some(reference)
            }),
            "{reference}: {:#?}",
            report.path_gaps
        );
        assert_eq!(report.paths.len(), covered.paths.len(), "{reference}");
        for (address, destination) in &report.destinations {
            assert_eq!(
                destination.declaration,
                DeclarationStatus::Unknown,
                "{address}"
            );
            assert_eq!(destination.allowed_without_declared_path, []);
            let access = destination
                .access
                .iter()
                .flat_map(|report| &report.decisions);
            for decision in access {
                assert_eq!(decision.decision, Decision::Unknown, "{address}");
            }
        }
    }
}

#[test]
#[trace("FR-269-AC-13")]
fn field_lineage_names_a_control_whose_protects_cannot_be_read() {
    let trace_of = |source| lineage(&corpus_with(source, true), &bound_request()).expect("trace");
    let whole = trace_of(access_fixture(Coverage::Complete));
    assert!(whole.path_gaps.is_empty(), "{:#?}", whole.path_gaps);
    assert_eq!(whole.controls[&addr("MODEL-LINK")], [addr("MODEL-CONTROL")]);

    for (before, after, place) in [
        (
            "{type: protects",
            "{type: protect",
            "relationships: protect",
        ),
        ("{type: protects", "{typ: protects", "relationships[0].typ"),
    ] {
        let mut source = access_fixture(Coverage::Complete);
        replace(&mut source, "MODEL-CONTROL", before, after);
        let report = trace_of(source);
        let expected = format!("spec/MODEL-CONTROL.md: {place}");
        assert!(
            report.path_gaps.iter().any(|gap| {
                gap.code == GapCode::InvalidDeclaration
                    && gap.reference.as_deref() == Some(expected.as_str())
            }),
            "{expected}: {:#?}",
            report.path_gaps
        );
        assert_eq!(report.status, ReportStatus::Partial, "{expected}");
        assert_eq!(
            report.destinations[&addr("EXTRA")].declaration,
            DeclarationStatus::Absent,
            "{expected}"
        );
    }

    let mut source = access_fixture(Coverage::Complete);
    record(
        &mut source,
        "contol",
        "SPARE-CONTROL",
        "",
        &[("protects", "MODEL-LINK")],
    );
    let report = trace_of(source);
    assert!(
        report.path_gaps.iter().any(|gap| {
            gap.code == GapCode::TypeMismatch
                && gap.reference.as_deref() == Some("spec/SPARE-CONTROL.md: protects")
        }),
        "{:#?}",
        report.path_gaps
    );

    let mut source = access_fixture(Coverage::Complete);
    record(&mut source, "connection", "SPARE-LINK", "", &[]);
    record(
        &mut source,
        "control",
        "SPARE-CONTROL",
        "option_type: preventive\nsafeguards: [encrypt-in-transit]",
        &[("protects", "SPARE-LINK")],
    );
    let report = trace_of(source);
    assert!(report.path_gaps.is_empty(), "{:#?}", report.path_gaps);
}
