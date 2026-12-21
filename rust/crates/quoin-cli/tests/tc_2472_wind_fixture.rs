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
        }
        assert_eq!(decisions, array(case, "expected_decision_ids"));
        assert!(array(&expected, "tools").is_empty());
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
        let mut records = read(&root.path().join("records.json"));
        records
            .as_array_mut()
            .unwrap()
            .push(vector["record"].clone());
        fs::write(
            root.path().join("records.json"),
            serde_json::to_vec(&records).unwrap(),
        )
        .unwrap();
        let mutated = Fixture::load(root.path());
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

#[test]
#[trace("FR-266-AC-1")]
fn tc_2472_two_isolated_copies_retain_the_same_declared_facts() {
    let source = Fixture::load(Path::new(FIXTURE));
    let first = isolated_copy(&source);
    let second = isolated_copy(&source);
    let facts_first = facts(&Fixture::load(first.path()));
    let facts_second = facts(&Fixture::load(second.path()));
    assert_eq!(
        serde_json_canonicalizer::to_vec(&facts_first).unwrap(),
        serde_json_canonicalizer::to_vec(&facts_second).unwrap()
    );

    let before = &facts_first["WIND-T7-BEFORE"]["WF-D001"];
    let open = &facts_first["WIND-T7-OPEN"]["WF-D002"];
    let expired = &facts_first["WIND-T7-EXPIRED"]["WF-D003"];
    let closed = &facts_first["WIND-T7-CLOSED"]["WF-D004"];
    assert!(array(before, "children").is_empty());
    assert!(array(closed, "children").is_empty());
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

    let fleet = &facts_first["WIND-FLEET-ROLLOUT"];
    assert_eq!(fleet["WF-D013"]["age_seconds"], 901);
    assert_eq!(
        source.record("INSTALL-T-01-INITIAL")["config_digest"],
        source.record("FW-2")["tested_config_digest"]
    );
    assert_ne!(
        source.record("INSTALL-T-02-INITIAL")["config_digest"],
        source.record("FW-2")["tested_config_digest"]
    );
    assert_eq!(
        source.record("GRANT-T02-OVERRIDE")["action"],
        "change_settings"
    );
    assert_eq!(source.record("EV-T02-SETTINGS-DENIED")["event"], "denied");
    assert_eq!(
        source.record("INSTALL-T-04-INITIAL")["installed_digest"],
        source.record("FW-1")["build_digest"]
    );
    assert_eq!(
        source.record("BASELINE-T-04")["expected_release_id"],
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
}

fn git(repo: &Path, arguments: &[&str]) -> Output {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "0")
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
    let mut review = fixture.record("REVIEW-T02-ACCEPTED").clone();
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
