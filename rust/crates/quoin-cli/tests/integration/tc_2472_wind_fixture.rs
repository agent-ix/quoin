// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Publication checks for the offline FR-266 wind reference inputs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_jsonschema::SchemaValidator;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/fixtures/wind-reference/v1"
);
const SCENARIO_SPEC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../spec/functional/FR-266-wind-reference-scenario.md"
));
const REPLAY_SPEC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../spec/functional/FR-267-wind-reference-replay.md"
));

fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().unwrap()
}

fn instant(value: &Value, key: &str) -> OffsetDateTime {
    OffsetDateTime::parse(string(value, key), &Rfc3339).unwrap()
}

fn schema(spec: &str) -> Value {
    let (_, body) = spec.split_once("```json\n").unwrap();
    serde_json::from_str(body.split_once("\n```").unwrap().0).unwrap()
}

fn validate(schema: &Value, input: &Value) {
    let validator =
        SchemaValidator::compile_vendored(Path::new("wind-fixture.schema.json"), schema, &[])
            .unwrap();
    assert!(validator.is_valid(input), "{:?}", validator.errors(input));
}

fn definition(schema: &Value, name: &str) -> Value {
    json!({
        "$schema": schema["$schema"],
        "$defs": schema["$defs"],
        "$ref": format!("#/$defs/{name}")
    })
}

fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

struct Fixture {
    root: PathBuf,
    manifest: Value,
    records: Value,
}

impl Fixture {
    fn load(root: &Path) -> Self {
        let manifest = read(&root.join("manifest.json"));
        let records = read(&root.join(string(&manifest, "records")));
        Self {
            root: root.to_owned(),
            manifest,
            records,
        }
    }

    fn rows(&self) -> &[Value] {
        self.records.as_array().unwrap()
    }

    fn record(&self, id: &str) -> &Value {
        self.rows()
            .iter()
            .find(|row| row["record_id"] == id)
            .unwrap_or_else(|| panic!("missing record {id}"))
    }

    fn artifact(&self, id: &str) -> PathBuf {
        let artifact = array(&self.manifest, "artifacts")
            .iter()
            .find(|item| item["id"] == id)
            .unwrap_or_else(|| panic!("missing artifact {id}"));
        self.root.join(string(artifact, "path"))
    }

    fn case(&self, id: &str) -> &Value {
        array(&self.manifest, "cases")
            .iter()
            .find(|case| case["case_id"] == id)
            .unwrap()
    }

    fn inputs(&self, case: &Value) -> Vec<&Value> {
        array(case, "input_ids")
            .iter()
            .map(|id| self.record(id.as_str().unwrap()))
            .collect()
    }

    fn case_record(&self, case: &Value, id: &str) -> &Value {
        assert!(
            array(case, "input_ids").contains(&json!(id)),
            "{} does not select {id}",
            case["case_id"]
        );
        self.record(id)
    }

    fn expected(&self, case: &Value) -> Value {
        read(
            &self
                .root
                .join("expected")
                .join(format!("{}.json", string(case, "case_id"))),
        )
    }
}

fn artifact_paths(fixture: &Fixture) -> Vec<&str> {
    array(&fixture.manifest, "artifacts")
        .iter()
        .map(|artifact| string(artifact, "path"))
        .collect()
}

fn copy_file(source: &Path, destination: &Path, relative: &str) {
    let path = destination.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::copy(source.join(relative), path).unwrap();
}

fn isolated_copy(source: &Fixture) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    copy_file(&source.root, root.path(), "manifest.json");
    copy_file(
        &source.root,
        root.path(),
        string(&source.manifest, "records"),
    );
    for path in artifact_paths(source) {
        copy_file(&source.root, root.path(), path);
    }
    for case in array(&source.manifest, "cases") {
        copy_file(
            &source.root,
            root.path(),
            &format!("expected/{}.json", string(case, "case_id")),
        );
    }
    copy_file(&source.root, root.path(), "negative-identity.json");
    copy_file(
        &source.root,
        root.path(),
        "expected/public-observations.json",
    );
    root
}

fn check_artifact_paths(fixture: &Fixture) {
    let artifact_ids: BTreeSet<_> = array(&fixture.manifest, "artifacts")
        .iter()
        .map(|artifact| string(artifact, "id"))
        .collect();
    assert_eq!(
        artifact_ids.len(),
        array(&fixture.manifest, "artifacts").len()
    );
    let paths = artifact_paths(fixture);
    assert_eq!(paths.iter().collect::<BTreeSet<_>>().len(), paths.len());
    assert!(!paths.contains(&string(&fixture.manifest, "records")));
    let mut total = fs::metadata(fixture.root.join("records.json"))
        .unwrap()
        .len();
    for relative in paths {
        let path = Path::new(relative);
        assert!(
            path.components()
                .all(|part| matches!(part, Component::Normal(_)))
        );
        let file = fixture.root.join(path);
        let metadata = fs::symlink_metadata(&file).unwrap();
        assert!(metadata.is_file() && metadata.len() <= 8 * 1024 * 1024);
        total += metadata.len();
        assert!(
            file.canonicalize()
                .unwrap()
                .starts_with(fixture.root.canonicalize().unwrap())
        );
    }
    assert!(total <= 64 * 1024 * 1024);
    let ids: BTreeSet<_> = fixture
        .rows()
        .iter()
        .map(|row| string(row, "record_id"))
        .collect();
    assert_eq!(ids.len(), fixture.rows().len());
}

fn check_sources(fixture: &Fixture, validation_schema: &Value) {
    for row in fixture.rows() {
        let source = read(&fixture.artifact(string(row, "artifact_id")));
        match string(row, "kind") {
            "release" => {
                assert_eq!(source["release_id"], row["release_id"]);
                for (digest_field, index) in [("build_digest", 0), ("tested_config_digest", 1)] {
                    let evidence =
                        fixture.artifact(array(&source, "evidence_refs")[index].as_str().unwrap());
                    assert_eq!(
                        sha256(&fs::read(evidence).unwrap()),
                        string(row, digest_field)
                    );
                    assert_eq!(source[digest_field], row[digest_field]);
                }
                assert_eq!(source["requirements"], row["requirements"]);
            }
            "snapshot" => {
                assert_eq!(source["snapshot"], *row);
                let validation = read(&fixture.artifact(string(row, "validation_artifact_id")));
                validate(validation_schema, &validation);
                assert_eq!(validation["snapshot_id"], row["record_id"]);
                for key in ["expected_count", "seen_count", "row_issue_ids"] {
                    assert_eq!(validation[key], row[key]);
                }
                let units = array(&source, "coverage_units");
                assert_eq!(
                    row["expected_count"].as_u64().unwrap(),
                    u64::try_from(units.len()).unwrap()
                );
                let observed = units.iter().filter(|unit| unit["seen"] == true).count();
                assert_eq!(
                    row["seen_count"].as_u64().unwrap(),
                    u64::try_from(observed).unwrap()
                );
            }
            _ => {
                assert!(
                    array(&source, "rows").contains(row),
                    "unbound source row {}",
                    row["record_id"]
                );
                if let Some(snapshot_id) = row.get("snapshot_id").and_then(Value::as_str) {
                    let snapshot = fixture.record(snapshot_id);
                    for key in ["source_id", "site_id", "artifact_id"] {
                        assert_eq!(row[key], snapshot[key]);
                    }
                    assert!(instant(row, "known_at") <= instant(snapshot, "known_at"));
                    if let Some(equipment) = row.get("equipment_id") {
                        assert!(array(snapshot, "equipment_ids").contains(equipment));
                    }
                }
            }
        }
    }
}

fn bound_reference<'a>(
    fixture: &'a Fixture,
    case: &Value,
    decision: &Value,
    id: &str,
    kind: &str,
) -> &'a Value {
    let row = fixture.case_record(case, id);
    assert_eq!(row["kind"], kind, "{id}");
    assert!(
        array(decision, "basis_ids").contains(&json!(id)),
        "{} does not cite {id}",
        decision["decision_id"]
    );
    row
}

fn active_at(interval: &Value, at: OffsetDateTime) -> bool {
    instant(interval, "from") <= at && at < instant(interval, "until")
}

fn check_access_references(fixture: &Fixture, case: &Value, decision: &Value) {
    let Some(access) = decision.get("access") else {
        assert_ne!(decision["kind"], "access");
        return;
    };
    assert_eq!(decision["kind"], "access");
    let subject = &decision["subject"];
    let selected_snapshot = point_snapshot(
        fixture,
        case,
        "access",
        string(subject, "site_id"),
        string(subject, "equipment_id"),
    );
    let as_of = instant(case, "as_of");
    let inputs = fixture.inputs(case);
    let mut active_grants = Vec::new();
    for grant in inputs.iter().copied().filter(|row| {
        row["kind"] == "grant"
            && row["snapshot_id"] == selected_snapshot["record_id"]
            && row["site_id"] == subject["site_id"]
            && row["equipment_id"] == subject["equipment_id"]
            && active_at(&row["interval"], as_of)
    }) {
        let members: Vec<_> = inputs
            .iter()
            .copied()
            .filter(|member| {
                member["kind"] == "membership"
                    && member["group_id"] == grant["group_id"]
                    && member["snapshot_id"] == grant["snapshot_id"]
                    && member["site_id"] == subject["site_id"]
                    && member["actor_id"] == "VENDOR"
                    && active_at(&member["interval"], as_of)
            })
            .collect();
        assert_eq!(members.len(), 1, "member for {}", grant["record_id"]);
        for row in [grant, members[0]] {
            assert!(array(decision, "basis_ids").contains(&row["record_id"]));
            assert_eq!(row["admin_actor_id"], "OP-GROUP-ADMIN");
        }
        active_grants.push(grant["record_id"].clone());
    }
    active_grants.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    assert_eq!(active_grants, array(access, "grant_ids"));
    let configured = if active_grants.is_empty() {
        "absent"
    } else {
        "present"
    };
    assert_eq!(access["configured"], configured);
}

fn check_audit_references(fixture: &Fixture, case: &Value, decision: &Value) {
    let request = array(case, "audit_requests")
        .iter()
        .find(|request| request["decision_id"] == decision["decision_id"]);
    let Some(request) = request else {
        assert!(decision.get("audit").is_none());
        return;
    };
    let audit = &decision["audit"];
    let subject = &decision["subject"];
    assert_eq!(audit["known_at"], case["known_at"]);
    assert_eq!(audit["interval"], request["interval"]);
    for key in ["site_id", "equipment_id"] {
        assert_eq!(request[key], subject[key]);
    }
    let mut snapshots = Vec::new();
    for snapshot in fixture.inputs(case).into_iter().filter(|row| {
        row["kind"] == "snapshot"
            && row["dataset"] == "actions"
            && row["site_id"] == subject["site_id"]
            && array(row, "equipment_ids").contains(&subject["equipment_id"])
            && row["coverage"] == request["interval"]
    }) {
        assert_eq!(snapshot["completeness"], audit["completeness"]);
        assert!(array(decision, "basis_ids").contains(&snapshot["record_id"]));
        snapshots.push(snapshot["record_id"].clone());
    }
    snapshots.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    assert!(
        !snapshots.is_empty(),
        "worked audit case needs its source export"
    );
    assert_eq!(snapshots, array(audit, "snapshot_ids"));
    let mut events = Vec::new();
    for event in fixture.inputs(case).into_iter().filter(|row| {
        row["kind"] == "action_event"
            && array(audit, "snapshot_ids").contains(&row["snapshot_id"])
            && row["site_id"] == subject["site_id"]
            && row["equipment_id"] == subject["equipment_id"]
            && active_at(&audit["interval"], instant(row, "occurred_at"))
    }) {
        assert!(array(decision, "basis_ids").contains(&event["record_id"]));
        events.push(event["record_id"].clone());
    }
    events.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    assert_eq!(events, array(audit, "event_ids"));
}

fn check_clock_references(fixture: &Fixture, case: &Value, decision: &Value) {
    let Some(clock) = decision.get("clock") else {
        assert_ne!(decision["kind"], "advisory");
        return;
    };
    assert_eq!(decision["kind"], "advisory");
    let advisory = bound_reference(
        fixture,
        case,
        decision,
        string(clock, "advisory_record_id"),
        "advisory",
    );
    let review = bound_reference(
        fixture,
        case,
        decision,
        string(clock, "clock_record_id"),
        "advisory_clock",
    );
    let result = bound_reference(
        fixture,
        case,
        decision,
        string(clock, "clock_result_id"),
        "clock_result",
    );
    assert_eq!(review["advisory_record_id"], advisory["record_id"]);
    assert_eq!(result["advisory_record_id"], advisory["record_id"]);
    assert_eq!(result["clock_record_id"], review["record_id"]);
    assert_eq!(result["awareness_at"], advisory["awareness_at"]);
    assert_eq!(result["case_id"], case["case_id"]);
    assert_eq!(result["as_of"], case["as_of"]);
    assert_eq!(result["case_known_at"], case["known_at"]);
    for key in [
        "incident_id",
        "source_pack_id",
        "source_pack_revision",
        "receipt_ids",
    ] {
        assert_eq!(result[key], review[key]);
    }
    assert_eq!(result["receipt_ids"], clock["receipt_ids"]);
    assert_eq!(result["stages"], clock["stages"]);
    for id in array(clock, "receipt_ids") {
        let receipt = bound_reference(
            fixture,
            case,
            decision,
            id.as_str().unwrap(),
            "clock_receipt",
        );
        assert_eq!(receipt["incident_id"], result["incident_id"]);
        assert!(instant(receipt, "sent_at") <= instant(case, "as_of"));
    }
    for stage in array(clock, "stages") {
        if let Some(id) = stage.get("receipt_id") {
            assert!(array(clock, "receipt_ids").contains(id));
            assert_eq!(
                fixture.case_record(case, id.as_str().unwrap())["stage_id"],
                stage["stage_id"]
            );
        }
    }
}

fn check_expected(fixture: &Fixture) {
    let replay_schema = schema(REPLAY_SPEC);
    let mut all_decisions = BTreeSet::new();
    let mut outcomes = BTreeMap::new();
    for case in array(&fixture.manifest, "cases") {
        let expected = fixture.expected(case);
        validate(&replay_schema, &expected);
        for key in ["case_id", "as_of", "known_at"] {
            assert_eq!(expected[key], case[key]);
        }
        let inputs = fixture.inputs(case);
        assert!(
            inputs
                .iter()
                .all(|row| instant(row, "known_at") <= instant(case, "known_at"))
        );
        let case_inputs: BTreeSet<_> = inputs.iter().map(|row| string(row, "record_id")).collect();
        let mut decisions = Vec::new();
        for decision in array(&expected, "decisions") {
            let id = string(decision, "decision_id");
            assert!(all_decisions.insert(id.to_owned()));
            outcomes.insert(id.to_owned(), string(decision, "outcome").to_owned());
            decisions.push(json!(id));
            assert!(
                array(decision, "basis_ids")
                    .iter()
                    .all(|id| case_inputs.contains(id.as_str().unwrap()))
            );
            check_access_references(fixture, case, decision);
            check_audit_references(fixture, case, decision);
            check_clock_references(fixture, case, decision);
            if let Some(id) = decision.get("release_id").and_then(Value::as_str) {
                assert_eq!(fixture.case_record(case, id)["release_id"], id);
            }
            assert_eq!(
                fixture.case_record(case, &format!("ACTOR-{}", string(decision, "owner_id")))["actor_id"],
                decision["owner_id"]
            );
        }
        assert_eq!(decisions, array(case, "expected_decision_ids"));
        assert_eq!(array(&expected, "tools"), Vec::<Value>::new());
    }
    for case in array(&fixture.manifest, "cases") {
        for decision in array(&fixture.expected(case), "decisions") {
            if let Some(prior) = decision.get("previous_decision_id") {
                assert!(all_decisions.contains(prior.as_str().unwrap()));
            }
        }
    }
    assert_eq!(
        outcomes,
        [
            ("WF-D001", "out_of_scope"),
            ("WF-D002", "allowed"),
            ("WF-D003", "residual_access"),
            ("WF-D004", "closed"),
            ("WF-D011", "eligible"),
            ("WF-D012", "withheld"),
            ("WF-D013", "unknown"),
            ("WF-D014", "withheld"),
            ("WF-D021", "confirmed"),
            ("WF-D022", "confirmed"),
            ("WF-D023", "unknown"),
            ("WF-D024", "excluded"),
            ("WF-D031", "eligible"),
            ("WF-D032", "accepted"),
            ("WF-D041", "eligible"),
            ("WF-D051", "excluded"),
        ]
        .into_iter()
        .map(|(id, outcome)| (id.to_owned(), outcome.to_owned()))
        .collect()
    );
}

#[test]
#[trace("FR-266-AC-1")]
fn tc_2472_fixture_matches_the_published_wire_contract_and_opens_sources() {
    let fixture = Fixture::load(Path::new(FIXTURE));
    let scenario_schema = schema(SCENARIO_SPEC);
    validate(&scenario_schema, &fixture.manifest);
    for row in fixture.rows() {
        validate(&definition(&scenario_schema, string(row, "kind")), row);
    }
    validate(&definition(&scenario_schema, "records"), &fixture.records);
    check_artifact_paths(&fixture);
    check_sources(
        &fixture,
        &definition(&scenario_schema, "snapshot_validation"),
    );
    check_expected(&fixture);
    for (id, role, organisation) in [
        ("OP-APPROVER", "approver", "NORTH-OP"),
        ("OP-GROUP-ADMIN", "group_admin", "NORTH-OP"),
        ("VENDOR", "supplier_diagnostician", "MERE-SUP"),
        ("SUP-ISSUER", "issuer", "MERE-SUP"),
        ("OP-REVIEWER", "operator_reviewer", "NORTH-OP"),
        ("INDEP-REVIEWER", "independent_reviewer", "NORTH-OP"),
    ] {
        let actor = fixture.record(&format!("ACTOR-{id}"));
        assert_eq!(actor["actor_id"], id);
        assert_eq!(actor["role"], role);
        assert_eq!(actor["organisation_id"], organisation);
    }
    assert_eq!(fixture.record("ORG-NORTH-OP")["label"], "North Reach Wind");
    assert_eq!(
        fixture.record("ORG-MERE-SUP")["label"],
        "Mere Turbine Works"
    );
    for (site, equipment) in [
        ("LEGACY", "T7"),
        ("NORTH", "T-01"),
        ("NORTH", "T-02"),
        ("SOUTH", "T-03"),
        ("SOUTH", "T-04"),
    ] {
        let row = fixture.record(&format!("EQUIPMENT-{equipment}"));
        assert_eq!(row["equipment_id"], equipment);
        assert_eq!(row["site_id"], site);
    }
    for (id, version) in [("FW-1", "1.0.0"), ("FW-2", "1.1.0"), ("FW-3", "1.1.1")] {
        assert_eq!(fixture.record(id)["version"], version);
    }
}

#[test]
#[trace("FR-266-AC-6")]
fn tc_2472_an_approval_can_be_for_the_supplier_or_for_crew_of_the_operator() {
    let fixture = Fixture::load(Path::new(FIXTURE));
    let approval = definition(&schema(SCENARIO_SPEC), "approval");
    let path = Path::new("wind-fixture.schema.json");
    let validator = SchemaValidator::compile_vendored(path, &approval, &[]).unwrap();
    let accepts = |role: Value| {
        let mut row = fixture.record("A-T7").clone();
        row["grantee_role"] = role;
        validator.is_valid(&row)
    };
    for role in [
        "supplier_diagnostician",
        "group_admin",
        "approver",
        "operator_reviewer",
        "independent_reviewer",
    ] {
        assert!(accepts(json!(role)), "{role} is refused");
    }
    for role in [json!("issuer"), json!("visitor"), json!(""), Value::Null] {
        assert!(!accepts(role.clone()), "{role} is accepted");
    }
}

fn field_names(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
#[trace("FR-267-AC-6")]
fn tc_2472_public_example_contains_only_the_approved_labels_and_facts() {
    let fixture = Fixture::load(Path::new(FIXTURE));
    let public = read(&fixture.root.join("expected/public-observations.json"));
    assert_eq!(
        field_names(&public),
        BTreeSet::from([
            "schema_version",
            "scenario_id",
            "fixture_revision",
            "observations"
        ])
    );
    for key in ["schema_version", "scenario_id", "fixture_revision"] {
        assert_eq!(public[key], fixture.manifest[key]);
    }
    let mapping = [
        (
            "Advisory impact confirmed",
            "WIND-FLEET-ADVISORY",
            "WF-D021",
        ),
        ("Advisory impact unknown", "WIND-FLEET-ADVISORY", "WF-D023"),
        ("Maintenance access closed", "WIND-T7-CLOSED", "WF-D004"),
        (
            "Maintenance access expires with residual path",
            "WIND-T7-EXPIRED",
            "WF-D003",
        ),
        ("Read-only rollout matches", "WIND-FLEET-ROLLOUT", "WF-D011"),
        (
            "Rollout requires correction and retest",
            "WIND-FLEET-ROLLOUT",
            "WF-D012",
        ),
        (
            "Rollout with earlier release withheld",
            "WIND-FLEET-ROLLOUT",
            "WF-D014",
        ),
    ];
    let admitted_gaps = [
        "missing_evidence",
        "partial_coverage",
        "stale_inventory",
        "stale_access",
        "conflicting_evidence",
        "retest_required",
    ];
    let observations = array(&public, "observations");
    assert_eq!(observations.len(), mapping.len());
    assert!(
        observations
            .windows(2)
            .all(|rows| string(&rows[0], "label") < string(&rows[1], "label"))
    );
    for (observation, (label, case, decision_id)) in observations.iter().zip(mapping) {
        assert_eq!(
            field_names(observation),
            BTreeSet::from(["label", "outcome", "gap_codes"])
        );
        assert_eq!(observation["label"], label);
        let expected = fixture.expected(fixture.case(case));
        let decision = array(&expected, "decisions")
            .iter()
            .find(|row| row["decision_id"] == decision_id)
            .unwrap();
        assert_eq!(observation["outcome"], decision["outcome"]);
        let gaps: Vec<_> = array(decision, "gap_codes")
            .iter()
            .filter(|code| admitted_gaps.contains(&code.as_str().unwrap()))
            .cloned()
            .collect();
        assert_eq!(observation["gap_codes"], json!(gaps));
        assert!(
            array(observation, "gap_codes")
                .windows(2)
                .all(|codes| codes[0].as_str() < codes[1].as_str())
        );
    }
}

/// Inspect source-scoped mappings for fixture publication. Runtime adapter
/// identity admission and rejected source rows belong to the IT-006 runner.
fn alias_target<'a>(
    rows: &'a [Value],
    source: &str,
    site: &str,
    alias: &str,
    at: &str,
    explicit_equipment: Option<&str>,
) -> Result<&'a str, &'static str> {
    let matches: Vec<_> = rows
        .iter()
        .filter(|row| {
            row["kind"] == "alias"
                && row["mapping_source_id"] == source
                && row["site_id"] == site
                && row["alias"] == alias
                && string(&row["interval"], "from") <= at
                && at < string(&row["interval"], "until")
                && string(row, "known_at") <= at
        })
        .collect();
    let mapping = match matches.as_slice() {
        [] => return Err("identity_unresolved"),
        [mapping] => mapping,
        _ => return Err("identity_conflict"),
    };
    let equipment = string(mapping, "equipment_id");
    let site_has_equipment = rows.iter().any(|row| {
        row["kind"] == "equipment" && row["site_id"] == site && row["equipment_id"] == equipment
    });
    if !site_has_equipment || explicit_equipment.is_some_and(|id| id != equipment) {
        return Err("identity_conflict");
    }
    Ok(equipment)
}

#[test]
#[trace("FR-266-AC-2")]
fn tc_2472_fixture_identity_vectors_reject_conflicting_and_cross_site_joins() {
    let source = Fixture::load(Path::new(FIXTURE));
    let at = "2026-12-21T10:00:00Z";
    assert_eq!(
        alias_target(source.rows(), "INVENTORY-A", "NORTH", "unit-a", at, None),
        Ok("T-01")
    );
    assert_eq!(
        alias_target(source.rows(), "INVENTORY-B", "SOUTH", "unit-a", at, None),
        Ok("T-03")
    );
    assert_eq!(
        source.record("EQUIPMENT-T-01")["label"],
        source.record("EQUIPMENT-T-03")["label"]
    );
    assert_eq!(
        alias_target(source.rows(), "INVENTORY-A", "SOUTH", "unit-a", at, None),
        Err("identity_unresolved")
    );
    assert_eq!(
        alias_target(
            source.rows(),
            "ACCESS",
            "LEGACY",
            "legacy-7",
            at,
            Some("T-03")
        ),
        Err("identity_conflict")
    );
    let vectors = read(&source.root.join("negative-identity.json"));
    for vector in vectors.as_array().unwrap() {
        let root = isolated_copy(&source);
        let copied_fixture = Fixture::load(root.path());
        let mut records = copied_fixture.records.clone();
        records
            .as_array_mut()
            .unwrap()
            .push(vector["record"].clone());
        let source_path = copied_fixture.artifact(string(&vector["record"], "artifact_id"));
        let mut register = read(&source_path);
        register["rows"]
            .as_array_mut()
            .unwrap()
            .push(vector["record"].clone());
        fs::write(&source_path, serde_json::to_vec(&register).unwrap()).unwrap();
        fs::write(
            root.path().join("records.json"),
            serde_json::to_vec(&records).unwrap(),
        )
        .unwrap();
        let mutated = Fixture::load(root.path());
        validate(
            &definition(&schema(SCENARIO_SPEC), "alias"),
            &vector["record"],
        );
        check_sources(
            &mutated,
            &definition(&schema(SCENARIO_SPEC), "snapshot_validation"),
        );
        let query = &vector["query"];
        assert_eq!(
            alias_target(
                mutated.rows(),
                string(query, "source_id"),
                string(query, "site_id"),
                string(query, "alias"),
                string(query, "at"),
                None
            ),
            Err(string(vector, "expected_error")),
            "{}",
            vector["vector_id"]
        );
    }
}

/// Facts from the input records, selected by case. These are intentionally
/// fixture facts, so the test makes no claim about a released replay command.
fn point_snapshot<'a>(
    fixture: &'a Fixture,
    case: &Value,
    dataset: &str,
    site: &str,
    equipment: &str,
) -> &'a Value {
    fixture
        .inputs(case)
        .into_iter()
        .filter(|row| {
            row["kind"] == "snapshot"
                && row["dataset"] == dataset
                && row["site_id"] == site
                && array(row, "equipment_ids").contains(&json!(equipment))
                && instant(row, "observed_at") <= instant(case, "as_of")
        })
        .max_by_key(|row| instant(row, "observed_at"))
        .unwrap()
}

fn facts(fixture: &Fixture) -> Value {
    let mut result = BTreeMap::new();
    for case in array(&fixture.manifest, "cases") {
        let mut scope = BTreeMap::new();
        let expected = fixture.expected(case);
        for decision in array(&expected, "decisions") {
            let subject = &decision["subject"];
            let site = string(subject, "site_id");
            let equipment = string(subject, "equipment_id");
            let dataset = if decision["kind"] == "access" {
                "access"
            } else {
                "inventory"
            };
            let snapshot = point_snapshot(fixture, case, dataset, site, equipment);
            let mut children: Vec<_> = fixture
                .inputs(case)
                .into_iter()
                .filter(|row| row["snapshot_id"] == snapshot["record_id"])
                .collect();
            children.sort_by_key(|row| string(row, "record_id"));
            let age = instant(case, "as_of") - instant(snapshot, "observed_at");
            scope.insert(
                string(decision, "decision_id").to_owned(),
                json!({
                    "snapshot": snapshot,
                    "age_seconds": age.whole_seconds(),
                    "children": children,
                }),
            );
        }
        result.insert(string(case, "case_id").to_owned(), scope);
    }
    serde_json::to_value(result).unwrap()
}

fn check_case_path(
    fixture: &Fixture,
    case: &Value,
    grant_id: &str,
    membership_id: &str,
    expected_snapshot: &str,
) {
    let grant = fixture.case_record(case, grant_id);
    let member = fixture.case_record(case, membership_id);
    let selected = point_snapshot(
        fixture,
        case,
        "access",
        string(grant, "site_id"),
        string(grant, "equipment_id"),
    );
    assert_eq!(selected["record_id"], expected_snapshot);
    assert_eq!(grant["kind"], "grant");
    assert_eq!(member["kind"], "membership");
    assert_eq!(grant["snapshot_id"], selected["record_id"]);
    for key in ["snapshot_id", "site_id", "group_id", "admin_actor_id"] {
        assert_eq!(grant[key], member[key]);
    }
    assert_eq!(member["actor_id"], "VENDOR");
    assert!(active_at(&grant["interval"], instant(case, "as_of")));
    assert!(active_at(&member["interval"], instant(case, "as_of")));
}

fn check_retest_inputs(fixture: &Fixture) {
    let case = fixture.case("WIND-FLEET-RETEST");
    let old = fixture.case_record(case, "GRANT-T02-OVERRIDE");
    assert_eq!(old["snapshot_id"], "ACCESS-T-02-INITIAL");
    let inventory = fixture.case_record(case, "INVENTORY-T-02-RETEST");
    let access = point_snapshot(fixture, case, "access", "NORTH", "T-02");
    assert_eq!(access["record_id"], "ACCESS-T-02-RETEST");
    for snapshot in [inventory, access] {
        assert_eq!(snapshot["observed_at"], "2026-12-21T10:30:00Z");
        assert_eq!(snapshot["completeness"], "full");
        assert_eq!(snapshot["site_id"], "NORTH");
        assert_eq!(snapshot["equipment_ids"], json!(["T-02"]));
    }
    let selected_grants: Vec<_> = fixture
        .inputs(case)
        .into_iter()
        .filter(|row| row["kind"] == "grant" && row["snapshot_id"] == access["record_id"])
        .map(|row| string(row, "record_id"))
        .collect();
    assert_eq!(selected_grants, ["GRANT-T02-RETEST"]);
    check_case_path(
        fixture,
        case,
        "GRANT-T02-RETEST",
        "MEMBER-T02-RETEST",
        "ACCESS-T-02-RETEST",
    );
    let observed = fixture.case_record(case, "OBSERVE-T02-RETEST");
    assert_eq!(observed["snapshot_id"], inventory["record_id"]);
    assert_eq!(
        observed["config_digest"],
        fixture.case_record(case, "FW-2")["tested_config_digest"]
    );
    let review = fixture.case_record(case, "REVIEW-T02-RETEST");
    assert_eq!(review["result"], "retested");
    assert_eq!(review["reviewed_at"], case["as_of"]);
    assert_eq!(
        review["snapshot_ids"],
        json!(["ACCESS-T-02-RETEST", "INVENTORY-T-02-RETEST"])
    );
    assert_eq!(review["requirement_ids"], json!(["REQ-BRAKE-VIEW"]));
    assert_eq!(review["release_id"], "FW-2");
    let acceptance = fixture.case("WIND-FLEET-ACCEPTED");
    let accepted = fixture.case_record(acceptance, "REVIEW-T02-ACCEPTED");
    fixture.case_record(acceptance, "REVIEW-T02-RETEST");
    for key in [
        "site_id",
        "equipment_id",
        "actor_id",
        "release_id",
        "snapshot_ids",
        "requirement_ids",
    ] {
        assert_eq!(accepted[key], review[key]);
    }
    assert_eq!(accepted["result"], "accepted");
    assert_eq!(accepted["reviewed_at"], acceptance["as_of"]);
}

fn check_t7_facts(source: &Fixture, facts: &Value) {
    let before = &facts["WIND-T7-BEFORE"]["WF-D001"];
    let open = &facts["WIND-T7-OPEN"]["WF-D002"];
    let expired = &facts["WIND-T7-EXPIRED"]["WF-D003"];
    let closed = &facts["WIND-T7-CLOSED"]["WF-D004"];
    assert_eq!(array(before, "children"), Vec::<Value>::new());
    assert_eq!(array(closed, "children"), Vec::<Value>::new());
    assert_eq!(open["snapshot"]["observed_at"], "2026-02-10T09:00:00Z");
    assert_eq!(expired["snapshot"]["observed_at"], "2026-02-10T11:00:00Z");
    assert_eq!(closed["snapshot"]["observed_at"], "2026-02-10T11:15:00Z");
    assert_eq!(
        source.record("A-T7")["interval"],
        json!({"from":"2026-02-10T09:00:00Z","until":"2026-02-10T11:00:00Z"})
    );
    assert_eq!(source.record("G-T7")["approval_ids"], json!(["A-T7"]));
    assert_eq!(
        source.record("G-RESIDUAL")["group_id"],
        "RESIDUAL-DIAGNOSTICS"
    );
    assert_eq!(
        source.record("G-RESIDUAL")["admin_actor_id"],
        "OP-GROUP-ADMIN"
    );
    assert_eq!(source.record("AUDIT-T7-EXPIRED")["completeness"], "partial");
    assert_eq!(source.record("ACCESS-T7-CLOSED")["completeness"], "full");
    check_case_path(
        source,
        source.case("WIND-T7-OPEN"),
        "G-T7",
        "M-T7",
        "ACCESS-T7-OPEN",
    );
    check_case_path(
        source,
        source.case("WIND-T7-EXPIRED"),
        "G-RESIDUAL",
        "M-RESIDUAL",
        "ACCESS-T7-EXPIRED",
    );
    for id in [
        "G-RESIDUAL",
        "M-RESIDUAL",
        "ACCESS-T7-EXPIRED",
        "ACCESS-T7-CLOSED",
    ] {
        source.case_record(source.case("WIND-T7-CLOSED"), id);
    }
    let open_case = source.case("WIND-T7-OPEN");
    for id in [
        "AUDIT-T7-OPEN",
        "EV-T7-HIST-ATTEMPT",
        "EV-T7-HIST-EXEC",
        "EV-T7-SUP-ATTEMPT",
        "EV-T7-SUP-EXEC",
        "EV-T7-DISPATCH-ATTEMPT",
        "EV-T7-DISPATCH-DENIED",
    ] {
        source.case_record(open_case, id);
    }
    assert_eq!(
        source.case_record(open_case, "EV-T7-HIST-EXEC")["recipient"],
        "HISTORIAN"
    );
    assert_eq!(
        source.case_record(open_case, "EV-T7-SUP-EXEC")["recipient"],
        "SUPPLIER-ANALYTICS"
    );
    assert_eq!(
        source.case_record(open_case, "EV-T7-DISPATCH-DENIED")["event"],
        "denied"
    );
    source.case_record(source.case("WIND-T7-EXPIRED"), "AUDIT-T7-EXPIRED");
}

fn check_fleet_facts(source: &Fixture, facts: &Value) {
    let fleet = &facts["WIND-FLEET-ROLLOUT"];
    let rollout = source.case("WIND-FLEET-ROLLOUT");
    assert_eq!(fleet["WF-D013"]["age_seconds"], 901);
    assert_eq!(
        source.case_record(rollout, "INSTALL-T-01-INITIAL")["config_digest"],
        source.case_record(rollout, "FW-2")["tested_config_digest"]
    );
    assert_ne!(
        source.case_record(rollout, "INSTALL-T-02-INITIAL")["config_digest"],
        source.case_record(rollout, "FW-2")["tested_config_digest"]
    );
    assert_eq!(
        source.case_record(rollout, "GRANT-T02-OVERRIDE")["action"],
        "change_settings"
    );
    check_case_path(
        source,
        rollout,
        "GRANT-T02-OVERRIDE",
        "MEMBER-T02-OVERRIDE",
        "ACCESS-T-02-INITIAL",
    );
    assert_eq!(
        source.case_record(rollout, "EV-T02-SETTINGS-DENIED")["event"],
        "denied"
    );
    source.case_record(rollout, "EV-T02-SETTINGS-ATTEMPT");
    source.case_record(rollout, "AUDIT-T-02");
    assert_eq!(
        source.case_record(rollout, "INSTALL-T-04-INITIAL")["installed_digest"],
        source.case_record(rollout, "FW-1")["build_digest"]
    );
    assert_eq!(
        source.case_record(rollout, "BASELINE-T-04")["expected_release_id"],
        "FW-2"
    );
    assert_eq!(
        source.record("OBSERVE-T02-RETEST")["config_digest"],
        source.record("FW-2")["tested_config_digest"]
    );
    assert_eq!(
        source.record("INSTALL-T01-ROLLBACK")["previous_instance_id"],
        source.record("INSTALL-T-01-INITIAL")["instance_id"]
    );
    assert_eq!(
        source.record("INSTALL-T01-ROLLBACK")["installed_digest"],
        source.record("INSTALL-T-01-FW1")["installed_digest"]
    );
    assert_eq!(
        source.record("BASELINE-T-01-ROLLBACK")["expected_release_id"],
        "FW-1"
    );
    assert_eq!(
        source.record("INSTALL-T02-CORRECTED")["installed_digest"],
        source.record("FW-3")["build_digest"]
    );
    assert_eq!(
        source.record("ADV-FW-2-INITIAL")["affected_release_ids"],
        json!(["FW-2"])
    );
    assert_eq!(
        source.record("ADV-FW-2-CORRECTED")["supersedes_id"],
        "ADV-FW-2-INITIAL"
    );
    assert_eq!(
        source.record("CLOCK-RESULT-INITIAL")["stages"][0]["status"],
        "due"
    );
    assert_eq!(
        source.record("CLOCK-RESULT-CORRECTED")["stages"][0]["status"],
        "sent_on_time"
    );
    assert_eq!(source.record("RECEIPT-EARLY")["recipient"], "LOCAL-STUB");
    check_retest_inputs(source);
}

#[test]
#[trace("FR-266-AC-1")]
fn tc_2472_two_isolated_copies_retain_the_same_declared_facts() {
    let source = Fixture::load(Path::new(FIXTURE));
    let first = isolated_copy(&source);
    let second = isolated_copy(&source);
    let first_fixture = Fixture::load(first.path());
    let second_fixture = Fixture::load(second.path());
    let facts_first = facts(&first_fixture);
    let facts_second = facts(&second_fixture);
    assert_eq!(
        serde_json_canonicalizer::to_vec(&facts_first).unwrap(),
        serde_json_canonicalizer::to_vec(&facts_second).unwrap()
    );
    for (fixture, facts) in [
        (&first_fixture, &facts_first),
        (&second_fixture, &facts_second),
    ] {
        check_t7_facts(fixture, facts);
        check_fleet_facts(fixture, facts);
        check_expected(fixture);
    }
}

fn git(repo: &Path, arguments: &[&str]) -> Output {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "0")
        .env_remove("GIT_CONFIG_PARAMETERS")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
#[trace("FR-266-AC-1")]
fn tc_2472_operator_review_bundle_binds_the_canonical_review_to_its_own_signer() {
    let fixture = Fixture::load(Path::new(FIXTURE));
    let case = fixture.case("WIND-FLEET-ACCEPTED");
    let approval = &case["operator_approval"];
    let bundle = fixture.artifact(string(approval, "repository_bundle_artifact_id"));
    let signers = fixture.artifact(string(approval, "allowed_signers_artifact_id"));
    let mut review = fixture.case_record(case, "REVIEW-T02-ACCEPTED").clone();
    let tag = review
        .as_object_mut()
        .unwrap()
        .remove("approval_tag")
        .unwrap();
    let tag = tag.as_str().unwrap();
    for key in ["snapshot_ids", "requirement_ids"] {
        review[key]
            .as_array_mut()
            .unwrap()
            .sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    }
    let canonical = serde_json_canonicalizer::to_vec(&review).unwrap();
    let digest = sha256(&canonical);
    assert_eq!(
        digest,
        "sha256:b3bea8aa3b104c6807c97d09e876df43efaa55905937e612bb8619013dda5a25"
    );
    let repository = tempfile::tempdir().unwrap();
    git(
        repository.path(),
        &["-c", "init.defaultBranch=main", "init", "-q"],
    );
    let tag_ref = format!("refs/tags/{tag}:refs/tags/{tag}");
    git(
        repository.path(),
        &["fetch", "--no-tags", bundle.to_str().unwrap(), &tag_ref],
    );
    let signer_config = format!("gpg.ssh.allowedSignersFile={}", signers.display());
    let verified = git(
        repository.path(),
        &[
            "-c",
            "gpg.format=ssh",
            "-c",
            &signer_config,
            "verify-tag",
            tag,
        ],
    );
    assert!(
        String::from_utf8_lossy(&verified.stderr)
            .contains("Good \"git\" signature for OP-REVIEWER")
    );
    let annotation = git(repository.path(), &["cat-file", "-p", tag]);
    let annotation = String::from_utf8(annotation.stdout).unwrap();
    assert!(annotation.contains("Approved-Record-Id: REVIEW-T02-ACCEPTED\n"));
    assert!(annotation.contains(&format!("Approved-Record-Digest: {digest}\n")));
    assert!(annotation.contains("Signed-off-meaning: wind-site-rollout-accepted\n"));
    let file = git(repository.path(), &["show", &format!("{tag}:review.json")]);
    assert_eq!(file.stdout, canonical);
}

#[test]
#[trace("FR-266-AC-1")]
fn tc_2472_operator_review_isolated_from_inherited_git_config() {
    // Run the real verification test in a child with poisoned Git config.
    // The child uses the same fixture and resolves trust from its own file.
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tc_2472_wind_fixture::tc_2472_operator_review_bundle_binds_the_canonical_review_to_its_own_signer",
            "--test-threads=4",
        ])
        .env(
            "GIT_CONFIG_PARAMETERS",
            "'gpg.ssh.program'='/usr/bin/false'",
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}
