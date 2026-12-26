// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Every FR-057 criterion the deleted `tests/intervention.test.ts` carried,
//! restated against this crate.
//!
//! Trace: FR-057-AC-1, FR-057-AC-2, FR-057-AC-3, FR-057-AC-4, FR-057-AC-5
//! Trace: FR-057-AC-6, FR-057-AC-7, FR-057-AC-8, FR-057-AC-9, FR-057-AC-10
//! Trace: FR-057-AC-11, FR-057-CON-1, FR-057-CON-2, FR-057-CON-3
//! Provenance: quoin#479
//!
//! # Why this file exists
//!
//! `tests/intervention.test.ts` is deleted in the same commit as
//! `src/measurement/intervention.ts`, `intervention-report.ts` and
//! `agent-eval-intervention.ts`. Six of its `test` blocks carried
//! FR-057 criteria, several of them four at a time. A corpus-wide agreement gate is not a per-criterion one.
//! This file is: one test per criterion, named by the criterion, so a criterion
//! cannot be lost without a named test disappearing with it.
//!
//! # Where the inputs come from
//!
//! `spec/evidence/interventions/quoin-270-cli-eval-sentinel-contract.json` and
//! the two retained `cli-agent-evals` runs under `spec/evidence/agent-evals/` —
//! committed bytes this test did not write. The temporary repository each test
//! builds is those bytes plus one authored `MeasurementPlan` that governs the
//! definition version the retained record already names. Every refusal case is
//! that committed base case, mutated **here**, in Rust; nothing compares the
//! port against bytes the port produced, and no process is spawned —
//! `tc_479_211` asserts over this crate's own sources that none can be.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use crate::census;
use crate::paths;

use census::rust_files;
use ix_trace_rs::trace;
use paths::fixture_store;

use std::path::{Path, PathBuf};

use quoin_measurement::intervention::record::InterventionExperimentRecord;
use quoin_measurement::intervention::report::CheckedInterventionRecord;
use quoin_measurement::json_bridge::from_serde;
use quoin_measurement::report::{
    build_measurement_report, build_measurement_report_from, render_measurement_report,
    render_measurement_report_json,
};
use quoin_measurement::{
    DiskMeasurement, InterventionIntakeError, InterventionRefusalCode, read_intervention_records,
    read_measurement_collections, write_intervention_record,
};
use serde_json::{Value, json};
use tempfile::TempDir;

// ------------------------------------------------------ the committed inputs

/// The definition version the retained record names, and the one the authored
/// plan below governs.
const DEFINITION_VERSION: &str = "cli-agent-evals.sentinel-contract-v1";

/// The file name the writer chooses for the retained record's identity. The
/// `p-` prefix is `intervention.ts:39-45`'s portable namespace; the retained
/// record predates it (quoin#486).
const PUBLISHED_BASENAME: &str = "p-quoin-270-cli-eval-sentinel-contract.json";

/// The retained record's committed bytes.
fn retained_bytes() -> Vec<u8> {
    let path = fixture_store()
        .join("interventions")
        .join("quoin-270-cli-eval-sentinel-contract.json");
    std::fs::read(&path).unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()))
}

/// `record` as version 2, with the SHA-256 of each of its files in `repo`.
fn version_2(repo: &Path, mut record: Value) -> Value {
    record["schema_version"] = json!(2);
    for entry in record["raw_evidence"].as_array_mut().expect("raw evidence") {
        let path = entry["path"].as_str().expect("a path").to_owned();
        entry["digest"] = json!({ "algorithm": "sha256", "value": file_sha256(repo, &path) });
    }
    record
}

fn file_sha256(repo: &Path, path: &str) -> String {
    let bytes = std::fs::read(repo.join("spec/evidence").join(path)).expect("a readable file");
    quoin_store::reader_digest::sha256_hex_of(bytes.as_slice()).expect("bytes can be read")
}

/// The retained record as JSON.
fn retained_record() -> Value {
    serde_json::from_slice(&retained_bytes()).expect("the retained record is JSON")
}

/// A repository holding the two retained agent-eval runs and one active plan
/// that governs the retained record's definition version.
///
/// Nothing is written into `spec/evidence/interventions/`: every test that
/// needs a retained entry publishes one through the intake under test.
fn governed_repo() -> TempDir {
    let temporary = tempfile::tempdir().expect("a temporary repository");
    let root = temporary.path();
    let assurance = root.join("spec").join("assurance");
    std::fs::create_dir_all(&assurance).expect("the plan directory");
    std::fs::write(
        assurance.join("MP-901.md"),
        format!(
            "---\ntype: MeasurementPlan\nid: MP-901\ntitle: Sentinel contract\nstatus: active\n\
             owner: engineering assurance\nstage: branch-comparison\n\
             metric: intervention.sentinel\ndefinition_version: \"{DEFINITION_VERSION}\"\n\
             ---\n\n# Sentinel contract\n"
        ),
    )
    .expect("the plan is written");

    let evals = root.join("spec").join("evidence").join("agent-evals");
    std::fs::create_dir_all(&evals).expect("the evidence directory");
    let source = fixture_store().join("agent-evals");
    for name in [
        "quoin-270-sentinel-baseline.json",
        "quoin-270-sentinel-treatment.json",
        "quoin-270-sentinel-definition.json",
    ] {
        std::fs::copy(source.join(name), evals.join(name))
            .unwrap_or_else(|error| panic!("{name} is copied: {error}"));
    }
    temporary
}

/// Submit a candidate through the FR-057 intake.
fn publish(repo: &Path, candidate: &Value) -> Result<PathBuf, InterventionIntakeError> {
    let stored = from_serde(candidate).expect("the candidate crosses the JSON bridge");
    write_intervention_record(repo, &stored)
}

/// Every retained record, as intake reads them back.
fn stored(repo: &Path) -> Vec<InterventionExperimentRecord> {
    read_intervention_records(&DiskMeasurement::new(repo)).expect("the store is readable")
}

/// The refusal a candidate earned, or a panic naming what was accepted instead.
fn refusal(repo: &Path, candidate: &Value, what: &str) -> InterventionIntakeError {
    match publish(repo, candidate) {
        Ok(path) => panic!(
            "{what}: accepted at {}, and the criterion refuses it",
            path.display()
        ),
        Err(error) => error,
    }
}

/// The historical record read through the store and re-serialized from its
/// typed reading is the committed file, byte for byte.
#[trace("NFR-025-AC-3", "NFR-025-M-2")]
#[test]
fn a_stored_intervention_record_reads_and_reserializes_byte_identically() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let path = publish(repo, &retained_record()).expect("the retained record is admissible");
    assert_eq!(std::fs::read(&path).expect("published"), retained_bytes());

    let records = stored(repo);
    assert_eq!(records.len(), 1);
    let typed = serde_json::to_value(&records[0]).expect("the typed record serializes");
    let document = from_serde(&typed).expect("it crosses the bridge");
    assert_eq!(
        quoin_store::canonical_json_bytes(&document).expect("it re-serializes"),
        retained_bytes()
    );
}

/// Where the retained record is published in `repo`.
fn published_path(repo: &Path) -> PathBuf {
    repo.join("spec")
        .join("evidence")
        .join("interventions")
        .join(PUBLISHED_BASENAME)
}

/// The temporaries a killed write would have left beside the published record.
fn leftovers(repo: &Path) -> Vec<String> {
    let directory = repo.join("spec").join("evidence").join("interventions");
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.contains(".tmp-"))
        .collect();
    names.sort();
    names
}

// ----------------------------------------------------------- report reading

/// One `#### …` section of a rendered intervention entry, without its heading.
fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let start = text
        .find(heading)
        .unwrap_or_else(|| panic!("the rendered report has no `{heading}` section"));
    let body = &text[start + heading.len()..];
    let end = [body.find("\n#### "), body.find("\n### ")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(body.len());
    &body[..end]
}

/// The `trust.score` / `quality.score` / `overall.score` scan
/// `intervention.test.ts:389` performs, as a function rather than a regex: the
/// separator is any single character, and the match is case-insensitive.
fn aggregate_score_mention(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    for word in ["trust", "quality", "overall"] {
        let mut from = 0;
        while let Some(offset) = lower.get(from..).and_then(|rest| rest.find(word)) {
            let start = from + offset;
            let after = start + word.len();
            if lower.get(after + 1..after + 6) == Some("score") {
                return lower.get(start..after + 6).map(str::to_owned);
            }
            from = start + 1;
        }
    }
    None
}

// ------------------------------------------------------------- the criteria

/// Valid intake writes one complete canonical record by one atomic
/// same-directory no-replace publication; a concurrent destination cannot be
/// overwritten.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-1")]
#[test]
fn tc_479_200_valid_intake_publishes_once_without_replacing_a_concurrent_writer() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let record = retained_record();

    let path = publish(repo, &record).expect("the retained record is admissible");
    assert_eq!(
        path,
        published_path(repo),
        "the record lands under its identity"
    );
    assert_eq!(
        std::fs::read(&path).expect("the published record is readable"),
        retained_bytes(),
        "the published bytes are the committed canonical bytes, not a re-serialisation"
    );
    assert_eq!(stored(repo).len(), 1, "one publication, one retained entry");
    assert_eq!(
        leftovers(repo),
        Vec::<String>::new(),
        "the same-directory publication left no temporary behind"
    );

    // A concurrent writer that reached the destination first. The publication
    // links into place and never replaces, so what is already there survives.
    let second = governed_repo();
    let concurrent = published_path(second.path());
    std::fs::create_dir_all(concurrent.parent().expect("a parent directory"))
        .expect("the interventions directory");
    std::fs::write(&concurrent, b"{\"written\":\"by another writer\"}\n")
        .expect("the concurrent entry is written");
    let error = refusal(second.path(), &record, "a destination another writer holds");
    assert_eq!(error.code(), InterventionRefusalCode::RecordIdCollision);
    assert_eq!(
        std::fs::read(&concurrent).expect("the concurrent entry is readable"),
        b"{\"written\":\"by another writer\"}\n",
        "the concurrent writer's bytes were not overwritten"
    );
    assert_eq!(
        leftovers(second.path()),
        Vec::<String>::new(),
        "the refused publication left no temporary behind"
    );
}

/// Invalid schema or cross-record integrity input writes nothing and returns
/// `invalid_record` with every failing JSON path and reason.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-2")]
#[test]
fn tc_479_201_every_invalid_record_is_refused_with_its_paths_and_writes_nothing() {
    let base = retained_record();

    // Each case is the committed record with one thing wrong: the first four are
    // schema failures, the last four are the cross-record integrity checks
    // `semanticFindings` owns and JSON Schema cannot state.
    let mut cases: Vec<(&str, Value)> = Vec::new();

    let mut undeclared = base.clone();
    undeclared["unowned"] = json!(true);
    cases.push(("an undeclared member", undeclared));

    for member in ["record_id", "observed_at", "subject", "producer"] {
        let mut missing = base.clone();
        missing
            .as_object_mut()
            .expect("a record object")
            .remove(member)
            .expect("the base case carries it");
        cases.push((member, missing));
    }

    let mut mutable_version = base.clone();
    mutable_version["producer"]["tool_version"] = json!("latest");
    cases.push(("a mutable tool_version", mutable_version));

    let mut duplicate_arm = base.clone();
    duplicate_arm["treatments"][0]["id"] = base["baseline"]["id"].clone();
    cases.push(("a treatment reusing the baseline arm id", duplicate_arm));

    let mut unresolved = base.clone();
    unresolved["changed_variables"][0]["treatment_id"] = json!("no-such-arm");
    cases.push(("a changed variable naming no arm", unresolved));

    let mut wrong_conclusion = base.clone();
    wrong_conclusion["status"] = json!("failed");
    wrong_conclusion["conclusion"]["kind"] = json!("no_effect_observed");
    cases.push((
        "a failed record claiming an observed effect",
        wrong_conclusion,
    ));

    for (what, candidate) in &cases {
        let temporary = governed_repo();
        let repo = temporary.path();
        let error = refusal(repo, candidate, what);
        assert_eq!(
            error.code(),
            InterventionRefusalCode::InvalidRecord,
            "{what}: refused as an invalid record"
        );
        assert!(
            !error.findings().is_empty(),
            "{what}: a refusal with no finding names no failing path"
        );
        for finding in error.findings() {
            assert!(
                finding.starts_with('/'),
                "{what}: `{finding}` is not a JSON path and a reason"
            );
        }
        assert!(
            stored(repo).is_empty(),
            "{what}: the store was written despite the refusal"
        );
        assert!(
            !published_path(repo).exists(),
            "{what}: a record file was created despite the refusal"
        );
    }
}

/// An absent governing plan returns `governing_plan_absent`; a mismatch returns
/// `definition_mismatch`; both write nothing and name the requested, expected
/// and observed definitions that apply.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-3")]
#[test]
fn tc_479_202_an_absent_and_a_mismatched_governing_definition_are_different_refusals() {
    let record = retained_record();

    // No plan at all: the refusal names what was requested and says no active
    // plan exists. A repository with the evidence but no `spec/assurance`.
    let ungoverned = governed_repo();
    std::fs::remove_dir_all(ungoverned.path().join("spec").join("assurance"))
        .expect("the plan directory is removable");
    let absent = refusal(ungoverned.path(), &record, "a repository with no plan");
    assert_eq!(absent.code(), InterventionRefusalCode::GoverningPlanAbsent);
    assert_eq!(
        absent.findings(),
        [format!(
            "requested definition {DEFINITION_VERSION}; no active MeasurementPlan exists"
        )],
        "the refusal names the requested definition"
    );
    assert!(stored(ungoverned.path()).is_empty(), "nothing was written");

    // A plan exists but governs something else: the refusal names expected and
    // observed, which is a different fact from "there is no plan".
    let governed = governed_repo();
    let mut mismatched = record;
    mismatched["producer"]["definition_version"] = json!("different-v1");
    let error = refusal(governed.path(), &mismatched, "a definition no plan governs");
    assert_eq!(error.code(), InterventionRefusalCode::DefinitionMismatch);
    assert_eq!(
        error.findings(),
        [format!(
            "requested definition different-v1; expected one of {DEFINITION_VERSION}; \
             observed different-v1"
        )],
        "the refusal names the expected and the observed definition"
    );
    assert!(stored(governed.path()).is_empty(), "nothing was written");
}

/// Repeating an identical record id and canonical payload is byte-idempotent.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-4")]
#[test]
fn tc_479_203_repeating_an_identical_record_is_byte_idempotent() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let record = retained_record();

    let first = publish(repo, &record).expect("the retained record is admissible");
    let before = std::fs::read(&first).expect("the published record is readable");
    let again = publish(repo, &record).expect("republishing identical bytes is idempotent");

    assert_eq!(first, again, "the repeat lands at the same path");
    assert_eq!(
        std::fs::read(&again).expect("the republished record is readable"),
        before,
        "the repeat did not change a byte"
    );
    assert_eq!(
        before,
        retained_bytes(),
        "and the bytes are the committed ones"
    );
    assert_eq!(stored(repo).len(), 1, "the repeat did not add an entry");
    assert_eq!(
        leftovers(repo),
        Vec::<String>::new(),
        "no temporary was left"
    );
}

/// Reusing a record id for different semantic bytes returns
/// `record_id_collision` without replacing the retained entry.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-5")]
#[test]
fn tc_479_204_a_reused_record_id_with_different_bytes_does_not_replace_the_entry() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let record = retained_record();

    let path = publish(repo, &record).expect("the retained record is admissible");
    let before = std::fs::read(&path).expect("the published record is readable");

    let mut collision = record;
    collision["owner"] = json!("different-owner");
    let error = refusal(repo, &collision, "a reused record id carrying other bytes");
    assert_eq!(error.code(), InterventionRefusalCode::RecordIdCollision);
    assert_eq!(
        error.findings(),
        [format!(
            "{}: record id already exists with different canonical bytes",
            path.display()
        )],
        "the collision names the entry it refused to replace"
    );

    assert_eq!(
        std::fs::read(&path).expect("the retained record is readable"),
        before,
        "the retained entry was not replaced"
    );
    let retained = stored(repo);
    assert_eq!(retained.len(), 1, "the collision added no second entry");
    assert_eq!(
        retained[0].owner, "engineering assurance",
        "the retained entry still carries its own owner"
    );
}

/// Completed, failed, inconclusive and `cause_not_established` records remain
/// independently queryable with their raw-evidence references.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-6")]
#[test]
fn tc_479_205_every_terminal_result_stays_independently_queryable() {
    /// The three terminal statuses the criterion names.
    const STATUSES: [&str; 3] = ["completed", "failed", "inconclusive"];
    /// The retained files the committed record rests on, in path order.
    const PATHS: [&str; 2] = [
        "agent-evals/quoin-270-sentinel-baseline.json",
        "agent-evals/quoin-270-sentinel-treatment.json",
    ];

    let temporary = governed_repo();
    let repo = temporary.path();
    let base = retained_record();

    for (index, status) in STATUSES.iter().enumerate() {
        let mut record = base.clone();
        record["record_id"] = json!(format!("experiment-{index}"));
        record["status"] = json!(status);
        publish(repo, &record)
            .unwrap_or_else(|error| panic!("a {status} record is admissible: {error}"));
    }

    let retained = stored(repo);
    assert_eq!(
        retained.len(),
        STATUSES.len(),
        "each terminal result is retained as its own entry"
    );
    assert!(
        !STATUSES.is_empty(),
        "a census over no statuses measures nothing"
    );
    for (record, status) in retained.iter().zip(STATUSES) {
        assert_eq!(record.status.as_str(), status, "the status is queryable");
        // The conclusion the committed record carries is the terminal one the
        // criterion names beside the three statuses.
        assert_eq!(record.conclusion.kind.as_str(), "cause_not_established");
        let paths: Vec<&str> = record
            .raw_evidence
            .iter()
            .map(|reference| reference.path.as_str())
            .collect();
        assert_eq!(
            paths, PATHS,
            "the {status} record is queryable with its raw-evidence references"
        );
    }
}

/// The report renders conclusion statements as claims and measured effects plus
/// raw references as evidence.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-7")]
#[test]
fn tc_479_206_conclusions_render_as_claims_and_measurements_as_evidence() {
    /// The conclusion the committed record states, verbatim.
    const STATEMENT: &str = "The retained agent-evaluation runs show no observed pass-rate \
                             difference; this adapter does not establish causality.";
    /// The one measured effect, as `intervention-report.ts:76-80` writes it.
    const EFFECT_LINE: &str = "- standalone-detector/agent-eval.ea-001.pass-rate: baseline 0.5, \
                               treatment 0.5, effect 0 fraction";
    /// The first raw reference, as `intervention-report.ts:82-86` writes it.
    const RAW_LINE: &str = "- agent-evals/quoin-270-sentinel-baseline.json — \
                            application/json";

    let temporary = governed_repo();
    let repo = temporary.path();
    publish(repo, &version_2(repo, retained_record())).expect("the retained record is admissible");

    let report = build_measurement_report(
        &DiskMeasurement::new(repo),
        repo,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("the report builds over the retained record");
    let human = render_measurement_report(&report).expect("the report renders");
    let json: Value = serde_json::from_str(
        &render_measurement_report_json(&report).expect("the JSON view renders"),
    )
    .expect("the JSON view is JSON");

    let claims = section(&human, "#### Claims");
    assert!(
        claims.contains(STATEMENT),
        "the conclusion statement is the claim: {claims:?}"
    );

    let evidence = section(&human, "#### Evidence");
    assert!(
        evidence.contains(EFFECT_LINE),
        "the measured effect is evidence: {evidence:?}"
    );
    assert!(
        evidence.contains(RAW_LINE),
        "the raw reference is evidence: {evidence:?}"
    );
    assert!(
        !evidence.contains(STATEMENT),
        "the conclusion is a claim, not evidence"
    );
    assert!(
        !claims.contains(EFFECT_LINE) && !claims.contains(RAW_LINE),
        "a measured effect and a raw reference are evidence, not claims"
    );

    let entry = &json["interventions"][0];
    assert_eq!(
        entry["claims"],
        json!([STATEMENT]),
        "the JSON view carries the conclusion statement and nothing else as a claim"
    );
    assert_eq!(
        entry["evidence"]["measured_effects"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "the JSON view carries the measured effect under evidence"
    );
    assert_eq!(
        entry["evidence"]["raw_evidence"][0]["media_type"],
        json!("application/json"),
        "the JSON view carries the raw reference under evidence"
    );
}

/// Uncontrolled or unknown interactions and confounders render as
/// counterevidence; declared gaps render separately beside owner and actions.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-8")]
#[test]
fn tc_479_207_open_qualifiers_render_as_counterevidence_and_gaps_render_apart() {
    /// The three open qualifiers the committed record declares, in the order
    /// `buildInterventionReport` sorts them: kind, then description.
    const COUNTEREVIDENCE: [&str; 3] = [
        "- confounder: session state and model-side nondeterminism between sequential runs \
         (unknown)",
        "- confounder: the treatment timeout followed omission of the required final sentinel \
         after the task result was written (uncontrolled)",
        "- interaction: live agent behavior and tool-selection order (uncontrolled)",
    ];

    let temporary = governed_repo();
    let repo = temporary.path();
    let base = retained_record();
    publish(repo, &base).expect("the retained record is admissible");

    let report = build_measurement_report(
        &DiskMeasurement::new(repo),
        repo,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("the report builds");
    let human = render_measurement_report(&report).expect("the report renders");

    let counterevidence = section(&human, "#### Counterevidence");
    for line in COUNTEREVIDENCE {
        assert!(
            counterevidence.contains(line),
            "an open qualifier is missing from counterevidence: {line}"
        );
    }
    assert!(
        !COUNTEREVIDENCE.is_empty(),
        "a counterevidence census over nothing measures nothing"
    );

    // Gaps, owner and actions are their own sections beside it, and no gap
    // leaked into the counterevidence list.
    let gaps_section = section(&human, "#### Gaps");
    let declared_gaps = base["gaps"].as_array().expect("the record declares gaps");
    for gap in declared_gaps {
        let gap = gap.as_str().expect("a gap is text");
        assert!(
            gaps_section.contains(gap),
            "a declared gap is missing: {gap}"
        );
        assert!(
            !counterevidence.contains(gap),
            "a gap rendered as counterevidence: {gap}"
        );
    }
    assert_eq!(
        section(&human, "#### Owner").trim(),
        "engineering assurance",
        "the owner is its own section"
    );
    let actions = section(&human, "#### Actions");
    for action in base["actions"]
        .as_array()
        .expect("the record declares actions")
    {
        let action = action.as_str().expect("an action is text");
        assert!(
            actions.contains(action),
            "a declared action is missing: {action}"
        );
        assert!(
            !gaps_section.contains(action),
            "an action rendered as a gap: {action}"
        );
    }

    // The mirror case: a qualifier that *was* controlled is not counterevidence,
    // so the list above is a disposition test and not a copy of two fields.
    let controlled = governed_repo();
    let mut closed = base;
    closed["interactions"][0]["disposition"] = json!("controlled");
    closed["confounders"][0]["disposition"] = json!("controlled");
    closed["confounders"][1]["disposition"] = json!("not_applicable");
    publish(controlled.path(), &closed).expect("a record with closed qualifiers is admissible");
    let closed_report = build_measurement_report(
        &DiskMeasurement::new(controlled.path()),
        controlled.path(),
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("the report builds");
    assert_eq!(
        section(
            &render_measurement_report(&closed_report).expect("the report renders"),
            "#### Counterevidence"
        )
        .trim(),
        "No declared counterevidence.",
        "a controlled or inapplicable qualifier is not counterevidence"
    );
}

/// Neither human nor JSON output contains an aggregate trust, confidence or
/// quality score derived from experiment records.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-9", "FR-057-CON-2")]
#[test]
fn tc_479_208_no_view_computes_an_aggregate_trust_or_quality_score() {
    let temporary = governed_repo();
    let repo = temporary.path();
    publish(repo, &version_2(repo, retained_record())).expect("the retained record is admissible");

    let report = build_measurement_report(
        &DiskMeasurement::new(repo),
        repo,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("the report builds");
    let human = render_measurement_report(&report).expect("the report renders");
    let rendered_json = render_measurement_report_json(&report).expect("the JSON view renders");

    // The scan itself has to be able to fire, or it measures nothing.
    assert_eq!(
        aggregate_score_mention("the overall score was 0.9"),
        Some("overall score".to_owned()),
        "the scan does not detect the thing it is looking for"
    );

    for (view, text) in [("human", &human), ("json", &rendered_json)] {
        assert_eq!(
            aggregate_score_mention(text),
            None,
            "the {view} view states an aggregate score"
        );
    }

    // The JSON view carries the record's own `attribution_confidence` nowhere
    // above the record: there is no report-level confidence member.
    let json: Value = serde_json::from_str(&rendered_json).expect("the JSON view is JSON");
    for member in ["trust", "confidence", "quality", "score"] {
        assert!(
            json.as_object()
                .expect("a report object")
                .get(member)
                .is_none(),
            "the report object states a top-level `{member}`"
        );
    }
}

/// Re-rendering an unchanged store is byte-identical, and the human and JSON
/// views expose the same claims, evidence, counterevidence, gaps, owners and
/// actions.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-10")]
#[test]
fn tc_479_209_a_reordered_store_renders_byte_identically_in_both_views() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let base = version_2(repo, retained_record());

    // Three retained records, so the projection has an order to get wrong.
    let mut records = Vec::new();
    for (index, observed_at) in [
        "2026-08-30T17:54:41.378Z",
        "2026-08-29T09:00:00.000Z",
        "2026-08-31T23:59:59.999Z",
    ]
    .into_iter()
    .enumerate()
    {
        let mut record = base.clone();
        record["record_id"] = json!(format!("experiment-{index}"));
        record["observed_at"] = json!(observed_at);
        publish(repo, &record).expect("each record is admissible");
        records.push(record);
    }
    let read_back = stored(repo);
    assert_eq!(read_back.len(), 3, "three retained records");

    let built = |records: &[InterventionExperimentRecord]| {
        let source = DiskMeasurement::new(repo);
        let checked: Vec<CheckedInterventionRecord> = records
            .iter()
            .map(|record| CheckedInterventionRecord::check(&source, record.clone()))
            .collect();
        build_measurement_report_from(
            repo,
            &[],
            &[],
            &checked,
            &[],
            &quoin_measurement::IntakeOrder::none(),
        )
    };
    // Every ordering of the store's input renders the same bytes: the report is
    // a function of what is retained, not of the order it arrived in.
    let expected_human = render_measurement_report(&built(&read_back).expect("the report builds"))
        .expect("the report renders");
    let expected_json =
        render_measurement_report_json(&built(&read_back).expect("the report builds"))
            .expect("the JSON view renders");

    // Anti-vacuity: permutation-invariance alone is satisfied by a renderer
    // that emits the same empty string for every ordering. Anchor the expected
    // bytes to literals first, so the loop below compares against a report that
    // is known to say something, and to say it in one deterministic order.
    assert!(
        expected_human.contains("### experiment-0\n")
            && expected_human.contains("### experiment-1\n")
            && expected_human.contains("### experiment-2\n"),
        "the human view must carry a heading per retained record"
    );
    let headings: Vec<&str> = expected_human
        .match_indices("### experiment-")
        .map(|(at, _)| &expected_human[at + 4..at + 16])
        .collect();
    assert_eq!(
        headings,
        vec!["experiment-1", "experiment-0", "experiment-2"],
        "the retained records render in observation order, oldest first"
    );

    let mut orderings = 0_usize;
    for first in 0..3 {
        for second in 0..3 {
            for third in 0..3 {
                let order = [first, second, third];
                if order
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != 3
                {
                    continue;
                }
                let permuted: Vec<InterventionExperimentRecord> = order
                    .iter()
                    .map(|index| read_back[*index].clone())
                    .collect();
                let report = built(&permuted).expect("the report builds");
                assert_eq!(
                    render_measurement_report(&report).expect("the report renders"),
                    expected_human,
                    "ordering {order:?} changed the rendered report"
                );
                assert_eq!(
                    render_measurement_report_json(&report).expect("the JSON view renders"),
                    expected_json,
                    "ordering {order:?} changed the JSON view"
                );
                orderings += 1;
            }
        }
    }
    assert_eq!(orderings, 6, "every ordering of three records is tried");
    views_agree(&expected_human, &expected_json);
}

/// The two views expose the same six things, entry for entry.
fn views_agree(expected_human: &str, expected_json: &str) {
    let json: Value = serde_json::from_str(expected_json).expect("the JSON view is JSON");
    let entries = json["interventions"].as_array().expect("the JSON entries");
    assert_eq!(entries.len(), 3, "the JSON view carries every entry");
    for entry in entries {
        let record_id = entry["record_id"].as_str().expect("a record id");
        let start = expected_human
            .find(&format!("### {record_id}\n"))
            .unwrap_or_else(|| panic!("the human view has no entry for {record_id}"));
        let rendered = &expected_human[start..];
        let texts = |member: &str| -> Vec<String> {
            entry[member]
                .as_array()
                .unwrap_or_else(|| panic!("{record_id}: {member} is a list"))
                .iter()
                .map(|item| item.as_str().expect("text").to_owned())
                .collect()
        };
        for claim in texts("claims") {
            assert!(
                section(rendered, "#### Claims").contains(&claim),
                "{record_id}: {claim}"
            );
        }
        for gap in texts("gaps") {
            assert!(
                section(rendered, "#### Gaps").contains(&gap),
                "{record_id}: {gap}"
            );
        }
        for action in texts("actions") {
            assert!(
                section(rendered, "#### Actions").contains(&action),
                "{record_id}: {action}"
            );
        }
        assert_eq!(
            section(rendered, "#### Owner").trim(),
            entry["owner"].as_str().expect("an owner"),
            "{record_id}: the owner"
        );
        let counterevidence = section(rendered, "#### Counterevidence");
        let declared = entry["counterevidence"]
            .as_array()
            .expect("counterevidence");
        assert_eq!(declared.len(), 3, "{record_id}: the open qualifiers");
        for item in declared {
            assert!(
                counterevidence.contains(item["description"].as_str().expect("a description")),
                "{record_id}: counterevidence"
            );
        }
        let evidence = section(rendered, "#### Evidence");
        for raw in entry["evidence"]["raw_evidence"]
            .as_array()
            .expect("raw evidence")
        {
            assert!(
                evidence.contains(raw["path"].as_str().expect("a path")),
                "{record_id}: raw evidence"
            );
        }
    }
}

/// Unsafe, missing or wrong-sized raw evidence returns
/// `raw_evidence_mismatch`, identifies each mismatch, and writes no record.
///
/// Provenance: quoin#479
#[trace("FR-057-AC-11")]
#[test]
fn tc_479_210_every_raw_evidence_disagreement_is_named_and_writes_nothing() {
    let base = retained_record();
    let mut cases: Vec<(&str, Value, Vec<&str>)> = Vec::new();

    let mut escape = base.clone();
    escape["raw_evidence"][0]["path"] = json!("../outside.json");
    cases.push((
        "a path leaving the store",
        escape,
        vec!["/raw_evidence/0/path"],
    ));

    let mut unnormalised = base.clone();
    unnormalised["raw_evidence"][0]["path"] =
        json!("agent-evals/./quoin-270-sentinel-baseline.json");
    cases.push((
        "a path that is not normalised",
        unnormalised,
        vec!["/raw_evidence/0/path"],
    ));

    let mut absent = base.clone();
    absent["raw_evidence"][1]["path"] = json!("agent-evals/never-retained.json");
    cases.push((
        "a path naming no retained file",
        absent,
        vec!["/raw_evidence/1/path"],
    ));

    // Both at once, on different references: each mismatch is identified, not
    // just the first.
    let mut both = base;
    both["raw_evidence"][0]["path"] = json!("agent-evals/never-retained-0.json");
    both["raw_evidence"][1]["path"] = json!("agent-evals/never-retained-1.json");
    cases.push((
        "two absent paths together",
        both,
        vec!["/raw_evidence/0/path", "/raw_evidence/1/path"],
    ));

    for (what, candidate, expected) in &cases {
        let temporary = governed_repo();
        let repo = temporary.path();
        let error = refusal(repo, candidate, what);
        assert_eq!(
            error.code(),
            InterventionRefusalCode::RawEvidenceMismatch,
            "{what}: refused as a raw-evidence mismatch"
        );
        assert_eq!(
            error.findings().len(),
            expected.len(),
            "{what}: each mismatch is identified once: {:?}",
            error.findings()
        );
        for pointer in expected {
            assert!(
                error
                    .findings()
                    .iter()
                    .any(|finding| finding.starts_with(pointer)),
                "{what}: no finding identifies {pointer}: {:?}",
                error.findings()
            );
        }
        assert!(stored(repo).is_empty(), "{what}: the store was written");
        assert!(
            !published_path(repo).exists(),
            "{what}: a record file was created"
        );
    }
}

/// Quoin does not execute an experiment or producer while recording or
/// reporting evidence.
///
/// Provenance: quoin#479
#[trace("FR-057-CON-1")]
#[test]
fn tc_479_211_the_intervention_modules_reach_for_no_process_or_network() {
    /// What no intervention module may reach for. `intervention.test.ts:404`
    /// scanned for `node:child_process` and `fetch(`; these are the Rust
    /// spellings of the same two capabilities, plus the filesystem, which the
    /// intervention layer also does not own — reads go through
    /// [`quoin_measurement::source::MeasurementSource`].
    const FORBIDDEN: [&str; 7] = [
        "std::process",
        "std::net",
        "std::fs",
        "Command::new",
        "TcpStream",
        "reqwest",
        "include_str!",
    ];

    let modules = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("intervention");
    for path in rust_files(&modules) {
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{}: unreadable: {error}", path.display()));
        for needle in FORBIDDEN {
            assert!(
                !text.contains(needle),
                "{}: an intervention module reaches for `{needle}`",
                path.display()
            );
        }
    }
}

/// Existing measurement collections and pre-experiment evidence remain readable
/// without migration.
///
/// Provenance: quoin#479
#[trace("FR-057-CON-3")]
#[test]
fn tc_479_212_an_empty_intervention_store_preserves_measurement_reporting() {
    // A repository that has never held an intervention: the store reads as
    // empty rather than refusing, and the report still builds.
    let temporary = governed_repo();
    let repo = temporary.path();
    assert!(
        !repo
            .join("spec")
            .join("evidence")
            .join("interventions")
            .exists(),
        "this case needs a repository with no interventions directory"
    );
    let report = build_measurement_report(
        &DiskMeasurement::new(repo),
        repo,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("a report builds over a store with no interventions");
    assert!(
        report.interventions.is_empty(),
        "there is nothing to report"
    );
    assert!(
        render_measurement_report(&report)
            .expect("the report renders")
            .contains("# QA measurement report"),
        "measurement reporting is preserved"
    );

    // Pre-experiment evidence: the committed fixture tree's `delta` repository
    // holds a measurement collection authored before intervention records
    // existed, and no interventions directory at all. It is read as it stands.
    let legacy = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("portfolio-tree")
        .join("delta");
    let source = DiskMeasurement::new(&legacy);
    let collections =
        read_measurement_collections(&source).expect("the pre-experiment collections are readable");
    assert_eq!(
        collections.len(),
        1,
        "the legacy repository's collection is read without migration"
    );
    assert!(
        read_intervention_records(&source)
            .expect("a repository with no interventions directory reads as empty")
            .is_empty(),
        "there is no intervention evidence to read"
    );
    let legacy_report =
        build_measurement_report(&source, &legacy, &quoin_measurement::IntakeOrder::none())
            .expect("the legacy repository still reports");
    assert!(
        !legacy_report.current.is_empty(),
        "the legacy measurement rows survive an empty intervention store"
    );
    assert!(
        legacy_report.current[0].observation.is_some(),
        "the legacy observation is still readable"
    );
}

// ------------------------------------- PLAT-2720: raw evidence of an intervention

const BASELINE: &str = "agent-evals/quoin-270-sentinel-baseline.json";
const RECORD_ID: &str = "quoin-270-cli-eval-sentinel-contract";
const UNCONFIRMED: &str =
    "record quoin-270-cli-eval-sentinel-contract makes no claim: its raw evidence is not confirmed";

/// The intervention entry of the report on `repo`.
fn intervention_entry(repo: &Path) -> Value {
    let report = build_measurement_report(
        &DiskMeasurement::new(repo),
        repo,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("the report builds");
    let json: Value = serde_json::from_str(
        &render_measurement_report_json(&report).expect("the JSON view renders"),
    )
    .expect("the JSON view is JSON");
    assert_eq!(json["interventions"].as_array().map(Vec::len), Some(1));
    json["interventions"][0].clone()
}

fn texts(entry: &Value, member: &str) -> Vec<String> {
    entry[member]
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("text").to_owned())
        .collect()
}

/// A deleted and a changed raw-evidence file remove the claim of an
/// intervention, and a gap names the record and the file.
#[trace("FR-057-AC-12")]
#[test]
fn tc_2720_a_deleted_or_changed_raw_file_removes_the_intervention_claim() {
    let deleted = governed_repo();
    let repo = deleted.path();
    let record = version_2(repo, retained_record());
    publish(repo, &record).expect("the version-2 record is admissible");
    let declared = texts(&intervention_entry(repo), "gaps");
    assert_eq!(texts(&intervention_entry(repo), "claims").len(), 1);
    let before = file_sha256(repo, BASELINE);
    std::fs::remove_file(repo.join("spec/evidence").join(BASELINE)).unwrap();
    let entry = intervention_entry(repo);
    assert_eq!(texts(&entry, "claims"), Vec::<String>::new());
    let mut expected = declared.clone();
    expected.push(UNCONFIRMED.to_owned());
    expected.push(format!(
        "record {RECORD_ID}: raw evidence file {BASELINE} cannot be checked (retained evidence \
         file is absent: {BASELINE}); digest in the record: sha256 {before}; digest of the \
         file: none; what to do: make the recorded file readable under spec/evidence, or \
         import the evidence again from its source system"
    ));
    assert_eq!(texts(&entry, "gaps"), expected);
    assert_eq!(
        entry["evidence"]["measured_effects"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "the measured effects stay"
    );

    let changed = governed_repo();
    let repo = changed.path();
    publish(repo, &version_2(repo, retained_record())).expect("admissible");
    let path = repo.join("spec/evidence").join(BASELINE);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{text}\n")).unwrap();
    let after = file_sha256(repo, BASELINE);
    let entry = intervention_entry(repo);
    assert_eq!(texts(&entry, "claims"), Vec::<String>::new());
    let mut expected = declared;
    expected.push(UNCONFIRMED.to_owned());
    expected.push(format!(
        "record {RECORD_ID}: raw evidence file {BASELINE} does not have the digest in the \
         record; digest in the record: sha256 {before}; digest of the file: sha256 {after}; \
         what to do: restore the recorded file, or import the evidence again from its source \
         system"
    ));
    assert_eq!(texts(&entry, "gaps"), expected);
}

/// A version-1 intervention record holds no digest: it is still read, carries
/// no claim, and its gaps say how to get the claim back.
#[trace("FR-057-AC-12")]
#[test]
fn tc_2720_a_version_1_intervention_record_makes_no_claim() {
    let temporary = governed_repo();
    let repo = temporary.path();
    publish(repo, &retained_record()).expect("a version-1 record is still admissible");
    let entry = intervention_entry(repo);
    assert_eq!(texts(&entry, "claims"), Vec::<String>::new());
    let gaps = texts(&entry, "gaps");
    assert!(gaps.iter().any(|gap| gap == UNCONFIRMED), "{gaps:?}");
    assert!(
        gaps.iter().any(|gap| gap
            == &format!(
                "record {RECORD_ID}: raw evidence file {BASELINE} cannot be compared, because \
                 the record holds no digest; digest in the record: none; what to do: import the \
                 evidence again from its source system, as a version 2 intervention record"
            )),
        "{gaps:?}"
    );
}

/// Intake refuses a version-2 record whose file does not have the digest of
/// its entry, and writes nothing.
#[trace("FR-057-AC-13")]
#[test]
fn tc_2720_intake_refuses_a_file_without_the_digest_of_its_entry() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let mut record = version_2(repo, retained_record());
    record["raw_evidence"][0]["digest"]["value"] = json!("0".repeat(64));
    let error = refusal(repo, &record, "a file without the digest of its entry");
    assert_eq!(error.code(), InterventionRefusalCode::RawEvidenceMismatch);
    assert!(
        error
            .findings()
            .iter()
            .any(|finding| finding.starts_with("/raw_evidence/0/path: ")
                && finding.contains("does not have the digest of its entry")),
        "{:?}",
        error.findings()
    );
    assert!(stored(repo).is_empty(), "intake wrote nothing");
}

/// The version-2 schema: a digest on each entry, each path once; version 1
/// refuses a digest.
#[trace("FR-056-AC-11")]
#[test]
fn tc_2720_the_version_2_intervention_schema_requires_a_digest_on_each_entry() {
    let temporary = governed_repo();
    let repo = temporary.path();
    let valid = version_2(repo, retained_record());
    let typed = quoin_measurement::validate_intervention_record(&valid)
        .expect("a version-2 record is admitted");
    assert_eq!(typed.schema_version, 2);
    assert!(
        typed
            .raw_evidence
            .iter()
            .all(|entry| entry.digest.is_some())
    );

    let refused = |candidate: &Value, what: &str| {
        let error = quoin_measurement::validate_intervention_record(candidate)
            .err()
            .unwrap_or_else(|| panic!("{what} is admitted"));
        assert_eq!(
            error.code(),
            InterventionRefusalCode::InvalidRecord,
            "{what}"
        );
        error
    };
    let mut no_digest = valid.clone();
    no_digest["raw_evidence"][0]
        .as_object_mut()
        .unwrap()
        .remove("digest");
    refused(&no_digest, "a version-2 entry without a digest");

    let mut repeated = valid.clone();
    let first = repeated["raw_evidence"][0].clone();
    repeated["raw_evidence"].as_array_mut().unwrap().push(first);
    let error = refused(&repeated, "a version-2 record that names one path twice");
    assert!(
        error.findings().iter().any(|finding| finding
            == "/raw_evidence/2/path: names the same file as /raw_evidence/0/path"),
        "{:?}",
        error.findings()
    );

    let mut version_1 = valid;
    version_1["schema_version"] = json!(1);
    refused(&version_1, "a version-1 entry with a digest");
}
