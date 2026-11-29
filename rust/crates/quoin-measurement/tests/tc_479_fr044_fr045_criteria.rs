// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Every FR-044 and FR-045 acceptance criterion the deleted
//! `tests/measurement.test.ts` and `tests/portfolio-report.test.ts` carried,
//! restated against this crate, plus the FR-067-AC-8 assertion that
//! `tests/measurement-store-results.test.ts` holds.
//!
//! Trace: FR-044-AC-1, FR-044-AC-2, FR-044-AC-3, FR-044-AC-4, FR-044-AC-13
//! Trace: FR-045-AC-1, FR-045-AC-2, FR-045-AC-3, FR-045-AC-4
//! Trace: FR-067-AC-8
//! Provenance: quoin#479
//!
//! # Why this file exists
//!
//! `src/measurement/` is deleted at cutover and its tests go with it.
//! `tc_473_reporting.rs` already proves this crate writes the retained
//! TypeScript's bytes over the committed fixture tree, but it is tagged
//! `FR-100-AC-4` — a byte-for-byte agreement gate is not a per-criterion one,
//! and a criterion whose only tagged home is a file about to be deleted is a
//! criterion that leaves no test behind. This file is that home: one test per
//! criterion, named by the criterion, so a criterion cannot be lost without a
//! named test disappearing with it.
//!
//! # Where the inputs come from
//!
//! `tests/fixtures/portfolio-tree/` — the committed tree, not a shape this
//! file invented. Its
//! seven repositories already state every population FR-045 names: a current
//! store (`alpha`), an empty one (`bravo`), an absent one (`charlie`), a stale
//! one (`delta`), an unreadable collection (`golf`), a location that is not a
//! directory (`echo-not-a-directory`) and a location that does not exist
//! (`zulu-does-not-exist`). Where a criterion needs an input the tree does not
//! hold — an intake refusal, a corpus-oriented root `assurance` layout, a
//! definition that moved between two collections — the base case is taken from
//! the tree and mutated **here**, in Rust, exactly as
//! `tc_480_fr066_criteria.rs` does. Constructing an input to exercise a
//! refusal path is not a fixture tautology: nothing below compares this
//! crate's output against bytes this file asked this crate to produce.
//!
//! No node process is spawned; `tc_468_boundary.rs` asserts none can be.
//!
//! # Two TypeScript assertions carried no criterion tag
//!
//! `tests/measurement.test.ts:131` and `:154` — the toolchain-identity refusal
//! and the historical-envelope split — are load-bearing and were untagged.
//! Neither `verificationStack` nor the read-only historical envelope is named
//! in any FR-044 criterion's text: AC-1's member census predates schema v2, and
//! the historical half is stated only in FR-045's **Constraints**, which are
//! not criteria. Both are restated below under `FR-044-AC-1`, the criterion
//! that owns *what a collection must carry for the write to be admitted*,
//! because that is the decision each one makes. Each test's doc comment says
//! so; the criterion text is a gap worth closing in the spec, not here.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use quoin_measurement::error::MeasurementErrorCode;
use quoin_measurement::json_bridge::from_serde;
use quoin_measurement::plans::{PlanLoadOptions, load_measurement_plans};
use quoin_measurement::portfolio::{
    PORTFOLIO_STALE_AFTER_DAYS, PortfolioCollectionSnapshot, PortfolioRepositoryReport,
    RepositoryStatus, StoreState, build_portfolio_report, build_portfolio_report_from_collections,
    render_portfolio_report, render_portfolio_report_json,
};
use quoin_measurement::report::{
    build_measurement_report, render_measurement_report, render_measurement_report_json,
};
use quoin_measurement::source::DiskMeasurement;
use quoin_measurement::store::{
    measurements_root, read_measurement_collection_results, write_measurement_collection,
};
use quoin_measurement::types::collection::{MeasurementCollection, VerificationStackAttestation};
use quoin_measurement::types::comparison::{ComparisonReasonCode, ComparisonStatus};
use quoin_measurement::types::ids::NonEmptyText;
use quoin_measurement::types::observation::{MeasurementObservation, MeasurementPopulation};
use quoin_measurement::types::plan::MeasurementPlan;
use quoin_measurement::{compare_measurement_collections, validate};
use quoin_store::JsonValue;
use serde_json::{Value, json};

// ------------------------------------------------------- the committed tree

/// The fixture tree's absolute root in this checkout.
///
/// Unresolved, for `tc_473_reporting.rs`'s reason: the capture's paths came
/// from node's lexical `path.resolve`, and `canonicalize` would follow
/// symlinks it cannot.
fn tree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("portfolio-tree")
}

/// One repository of the committed tree.
fn repo_in_tree(name: &str) -> PathBuf {
    tree().join(name)
}

/// The seven locations the capture was taken over, in its own order.
fn every_location() -> Vec<PathBuf> {
    [
        "golf",
        "delta",
        "alpha",
        "bravo",
        "charlie",
        "echo-not-a-directory",
        "zulu-does-not-exist",
    ]
    .iter()
    .map(|name| repo_in_tree(name))
    .collect()
}

/// One repository's entry in a portfolio report, by name.
fn repository<'a>(
    report: &'a quoin_measurement::PortfolioReport,
    name: &str,
) -> &'a PortfolioRepositoryReport {
    report
        .repositories
        .iter()
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("the portfolio omitted `{name}`"))
}

/// One committed collection, read back as the JSON it is stored as.
fn stored_json(repository_name: &str, collection: &str) -> Value {
    let path = repo_in_tree(repository_name)
        .join("spec")
        .join("evidence")
        .join("measurements")
        .join(format!("{collection}.json"));
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
    serde_json::from_str(&text).expect("a committed collection is JSON")
}

/// Admit a JSON document as a historical stored collection.
fn admit(value: &Value) -> MeasurementCollection {
    let stored = from_serde(value).expect("the document crosses the JSON bridge");
    validate::stored_measurement_collection(&stored)
        .unwrap_or_else(|error| panic!("the document is an admissible collection: {error}"))
}

// ------------------------------------------------- a new collection, minted

/// The `MeasurementPlan` `tests/measurement.test.ts:24-51` authored.
const PLAN: &str = "---\n\
id: MP-001\n\
title: Example metric\n\
type: MeasurementPlan\n\
status: active\n\
owner: test\n\
stage: branch-comparison\n\
metric: quality.example\n\
definition_version: quality.example-v1\n\
---\n\
\n\
# Example metric\n";

/// A repository holding that plan and nothing else.
fn planned_repository() -> tempfile::TempDir {
    let temporary = tempfile::tempdir().expect("a temporary directory");
    let assurance = temporary.path().join("spec").join("assurance");
    std::fs::create_dir_all(&assurance).expect("the assurance root is creatable");
    std::fs::write(assurance.join("MP-001.md"), PLAN).expect("the plan is writable");
    temporary
}

/// The plans that repository authors.
fn authored_plans(root: &Path) -> Vec<MeasurementPlan> {
    load_measurement_plans(&DiskMeasurement::new(root), PlanLoadOptions::default())
        .expect("the authored plan loads")
}

/// The complete schema-v2 collection `tests/measurement.test.ts:71-122` built,
/// restated member for member so a member the intake check stops requiring is
/// visible as a test that stops failing.
fn new_collection_json() -> Value {
    json!({
        "schemaVersion": 2,
        "collectionId": "run-001",
        "subject": "fixture",
        "scope": { "cases": 1 },
        "toolIdentity": "fixture producer",
        "toolVersion": "fixture 1 (engine a1)",
        "timestamp": "2026-08-26T00:00:00.000Z",
        "environment": { "runner": "test" },
        "verificationStack": {
            "schemaVersion": "verification-stack-attestation-v1",
            "buildProfile": "release",
            "capabilities": ["fixture.capability"],
            "artifacts": ["config"],
        },
        "observations": [
            {
                "metric": "quality.example",
                "planId": "MP-001",
                "definitionVersion": "quality.example-v1",
                "state": "measured",
                "value": 0.5,
                "unit": "fraction",
                "shape": "ratio",
                "population": {
                    "examined": 2,
                    "matched": 1,
                    "complete": true,
                    "identity": ["a", "b"],
                },
            },
        ],
        "rawEvidence": { "payload": [1, 2] },
    })
}

/// Delete `value` at a path of member names, panicking if it is not there.
///
/// A numeric step indexes an array, so an observation's own members can be
/// named without a second helper.
fn delete_at(value: &mut Value, path: &[&str]) {
    let Some((last, parents)) = path.split_last() else {
        panic!("an empty path deletes nothing");
    };
    let mut cursor = value;
    for step in parents {
        cursor = match step.parse::<usize>() {
            Ok(index) => cursor.get_mut(index).unwrap_or_else(|| {
                panic!("the base case has no `[{index}]` on the way to `{last}`")
            }),
            Err(_) => cursor
                .get_mut(*step)
                .unwrap_or_else(|| panic!("the base case has no `{step}` on the way to `{last}`")),
        };
    }
    let object = cursor
        .as_object_mut()
        .unwrap_or_else(|| panic!("`{last}`'s parent is not an object"));
    assert!(
        object.remove(*last).is_some(),
        "the base case carries no `{last}` to delete"
    );
}

/// The "including changed definitions" half of FR-045-AC-3, called from
/// `tc_479_015`.
///
/// The committed pair does not move a definition, so `delta`'s collection is
/// re-dated and re-versioned here to make one that does — base case from the
/// capture, mutation in Rust.
fn a_definition_move_reaches_the_portfolio() {
    let before = admit(&stored_json("delta", "d-2025-11"));
    let mut drifted = stored_json("delta", "d-2025-11");
    drifted["collectionId"] = json!("d-2026-01");
    drifted["timestamp"] = json!("2026-01-01T00:00:00.000Z");
    drifted["observations"][0]["definitionVersion"] = json!("2");
    let after = admit(&drifted);
    let report = build_portfolio_report_from_collections(&[PortfolioCollectionSnapshot {
        root: repo_in_tree("delta"),
        collections: vec![before, after],
    }]);
    let comparison = repository(&report, "delta")
        .comparison
        .as_ref()
        .expect("the drifted pair is still compared");
    let row = comparison
        .observations
        .iter()
        .find(|row| row.metric == "finding_recall")
        .expect("the drifted metric is still a row");
    assert_eq!(row.status, ComparisonStatus::Incomparable);
    assert_eq!(row.delta, None, "a changed definition withdraws the delta");
    assert!(
        row.reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::DefinitionChanged),
        "the portfolio must state the definition move, got {:?}",
        row.reasons
            .iter()
            .map(|reason| reason.code)
            .collect::<Vec<_>>()
    );
}

// ------------------------------------------------------------- the gates

/// An observation whose metric no authored `MeasurementPlan` governs is
/// refused by name rather than stored as an untyped number.
///
/// FR-044-AC-1: "Every observation resolves to an active plan or the write is
/// refused naming the metric."
///
/// Provenance: quoin#479
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_001_an_unplanned_observation_is_refused_naming_the_metric() {
    let candidate = from_serde(&new_collection_json()).expect("the candidate crosses the bridge");

    let refusal = validate::measurement_collection(&candidate, &[])
        .expect_err("a metric with no authored plan is refused");
    assert_eq!(refusal.code(), MeasurementErrorCode::CollectionInvalid);
    let message = refusal.to_string();
    assert!(
        message.contains("quality.example"),
        "the refusal must name the metric it refused; it said {message:?}"
    );
    assert!(
        message.contains("has no MeasurementPlan") && message.contains("record refused"),
        "the refusal must say the record is refused for want of a plan; it said {message:?}"
    );

    // The same candidate, under the plan the repository actually authors, is
    // admitted — so the refusal above is the plan's absence and not a second
    // defect in the document.
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());
    assert_eq!(plans.len(), 1, "the fixture repository authors one plan");
    let admitted = validate::measurement_collection(&candidate, &plans)
        .expect("the governed candidate is admissible");
    assert_eq!(admitted.collection_id.as_str(), "run-001");
    assert_eq!(admitted.observations.len(), 1);

    // A plan that is not active, and a plan at a different definition version,
    // are each their own refusal rather than a silent admission.
    let mut retired = plans.clone();
    retired[0].status = quoin_measurement::types::plan::LifecycleStatus::Retired;
    assert!(
        validate::measurement_collection(&candidate, &retired)
            .expect_err("a retired plan governs nothing")
            .to_string()
            .contains("not active"),
        "a retired plan must be refused as retired"
    );
    let mut moved = plans;
    moved[0].definition_version = quoin_measurement::types::ids::NonEmptyText::parse(
        "quality.example-v2",
        MeasurementErrorCode::PlanInvalid,
        "definition_version",
    )
    .expect("a non-empty definition version");
    assert!(
        validate::measurement_collection(&candidate, &moved)
            .expect_err("a definition that moved is refused")
            .to_string()
            .contains("does not match"),
        "an observation at a definition the plan no longer states must be refused"
    );
}

/// A drafted successor plan for a metric does not shadow the active plan:
/// recording keeps resolving to the active one (PLAT-271).
///
/// FR-044-AC-1: "Every observation resolves to an active plan or the write is
/// refused naming the metric."
///
/// Provenance: quoin#300
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_001a_a_proposed_successor_does_not_shadow_the_active_plan() {
    let candidate = from_serde(&new_collection_json()).expect("the candidate crosses the bridge");
    let temporary = planned_repository();
    let active = authored_plans(temporary.path());
    assert_eq!(active.len(), 1, "the fixture repository authors one plan");

    let mut draft = active[0].clone();
    draft.id = quoin_measurement::types::ids::NonEmptyText::parse(
        "MP-999",
        MeasurementErrorCode::PlanInvalid,
        "id",
    )
    .expect("a non-empty plan id");
    draft.status = quoin_measurement::types::plan::LifecycleStatus::Proposed;

    for plans in [
        vec![active[0].clone(), draft.clone()],
        vec![draft.clone(), active[0].clone()],
    ] {
        validate::measurement_collection(&candidate, &plans)
            .expect("the active plan governs; a proposed successor is not consulted");
    }
}

/// Every member FR-044-AC-1 names is required, one at a time.
///
/// FR-044-AC-1: "A collection carries schema and collection identity, subject,
/// scope, tool identity/version, timestamp, source
/// revision, environment, observations with definition version and units, and
/// attached raw evidence."
///
/// Provenance: quoin#479
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_002_every_member_the_criterion_names_is_required() {
    /// The eleven members the criterion enumerates, each named the way the
    /// wire spells it. A numeric step indexes the observation list.
    const REQUIRED: [&[&str]; 10] = [
        &["schemaVersion"],
        &["collectionId"],
        &["subject"],
        &["scope"],
        &["toolIdentity"],
        &["toolVersion"],
        &["timestamp"],
        &["environment"],
        &["observations"],
        &["rawEvidence"],
    ];

    /// The two members the criterion names *inside* an observation.
    const REQUIRED_IN_OBSERVATION: [&[&str]; 2] = [
        &["observations", "0", "definitionVersion"],
        &["observations", "0", "unit"],
    ];

    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    // The positive control. Without it a mutation loop proves only that a
    // broken base case is refused fourteen times.
    let base = new_collection_json();
    validate::measurement_collection(
        &from_serde(&base).expect("the base case crosses the bridge"),
        &plans,
    )
    .expect("the unmutated base case is admissible");

    for path in REQUIRED.iter().chain(REQUIRED_IN_OBSERVATION.iter()) {
        let mut mutated = base.clone();
        delete_at(&mut mutated, path);
        let refusal = validate::measurement_collection(
            &from_serde(&mutated).expect("the mutated case crosses the bridge"),
            &plans,
        )
        .err()
        .unwrap_or_else(|| panic!("a collection with no `{}` was admitted", path.join(".")));
        assert_eq!(
            refusal.code(),
            MeasurementErrorCode::CollectionInvalid,
            "`{}` must be refused as an invalid collection",
            path.join(".")
        );
    }
}

/// A new collection must state a build profile, and the stated profile is
/// kept as stated rather than forced to `release`.
///
/// Provenance: quoin#479, PLAT-930, PLAT-164
#[trace("FR-044-AC-14")]
#[test]
fn tc_479_003_a_new_collection_states_its_true_build_profile() {
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    for profile in ["debug", "release", "undeclared"] {
        let mut candidate = new_collection_json();
        candidate["verificationStack"]["buildProfile"] = json!(profile);
        let admitted = validate::measurement_collection(
            &from_serde(&candidate).expect("the case crosses the bridge"),
            &plans,
        )
        .unwrap_or_else(|error| panic!("a {profile} profile was refused: {error}"));
        let stack = admitted.verification_stack.expect("the stack is kept");
        assert_eq!(
            stack
                .build_profile
                .map(quoin_measurement::types::collection::BuildProfile::as_str),
            Some(profile)
        );
    }

    for profile in [Some("instrumented-ish"), None] {
        let mut drifted = new_collection_json();
        match profile {
            Some(value) => {
                drifted["verificationStack"]["buildProfile"] = Value::String(value.to_owned());
            }
            None => delete_at(&mut drifted, &["verificationStack", "buildProfile"]),
        }
        let refusal = validate::measurement_collection(
            &from_serde(&drifted).expect("the drifted case crosses the bridge"),
            &plans,
        )
        .err()
        .unwrap_or_else(|| panic!("a {profile:?} build profile was admitted"));
        assert!(
            refusal.to_string().contains("buildProfile"),
            "{profile:?}: the refusal must name buildProfile; it said {refusal}"
        );
    }
}

/// Two independent defects in the intake's own checks — beyond
/// `verificationStack` — are also both named by one call.
///
/// PLAT-929: a non-release build and an unplanned metric are unrelated facts
/// about one candidate; fixing the build profile alone must not require a
/// second submission to learn about the unplanned metric.
///
/// Provenance: PLAT-929
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_020_a_missing_build_profile_and_an_unplanned_metric_are_both_named_in_one_refusal() {
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    let mut candidate = new_collection_json();
    delete_at(&mut candidate, &["verificationStack", "buildProfile"]);
    candidate["observations"][0]["metric"] = json!("quality.unplanned");
    let refusal = validate::measurement_collection(
        &from_serde(&candidate).expect("the candidate crosses the bridge"),
        &plans,
    )
    .expect_err("a missing build profile and an unplanned metric are each refused");
    assert_eq!(refusal.code(), MeasurementErrorCode::CollectionInvalid);
    assert!(
        refusal
            .findings()
            .iter()
            .any(|finding| finding.contains("buildProfile must be stated")),
        "the one refusal must name the build profile defect, got {:?}",
        refusal.findings()
    );
    assert!(
        refusal
            .findings()
            .iter()
            .any(|finding| finding.contains("quality.unplanned")
                && finding.contains("has no MeasurementPlan")),
        "the SAME refusal must also name the unplanned metric, not just the build profile; \
         got {:?}",
        refusal.findings()
    );
}

/// A `verificationStack` defect that fails the stack's own parse (as opposed
/// to one merely holding a wrong-but-well-formed value, `tc_479_020`'s case)
/// must not swallow every collection-level check below it.
///
/// PLAT-929: an evaluator who fixed a malformed `artifacts` list (which refuses
/// inside `stack::verification_stack` itself, not merely inside
/// `measurement_collection`'s own checks) and resubmitted, only to be told an
/// unplanned metric was ALSO wrong, is the exact two-round-trip failure this
/// closes — the outer collection-vs-stack boundary accumulates too, not just
/// each side of it on its own (review finding #5(a) on quoin#580).
///
/// Provenance: PLAT-929
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_022_a_stack_parse_defect_and_an_unplanned_metric_are_both_named_in_one_refusal() {
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    let mut candidate = new_collection_json();
    candidate["verificationStack"]["artifacts"] = json!(["config", "config"]);
    candidate["observations"][0]["metric"] = json!("quality.unplanned");
    let refusal = validate::measurement_collection(
        &from_serde(&candidate).expect("the candidate crosses the bridge"),
        &plans,
    )
    .expect_err("a duplicated artifact and an unplanned metric are each refused");
    assert_eq!(refusal.code(), MeasurementErrorCode::CollectionInvalid);
    assert!(
        refusal
            .findings()
            .iter()
            .any(|finding| finding.contains("artifacts")),
        "the one refusal must name the stack's own defect, got {:?}",
        refusal.findings()
    );
    assert!(
        refusal
            .findings()
            .iter()
            .any(|finding| finding.contains("quality.unplanned")
                && finding.contains("has no MeasurementPlan")),
        "the SAME refusal must also name the unplanned metric, not just the stack defect; \
         got {:?}",
        refusal.findings()
    );
}

/// Two malformed `capabilities` entries are two findings, and each names its
/// own index, so the refusal says which entries to fix rather than repeating
/// one generic sentence.
///
/// PLAT-943: `capabilities()` accumulated (PLAT-931) but its per-entry message
/// did not say which entry, unlike the sibling stack checks.
///
/// Provenance: PLAT-943
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_023_each_malformed_capability_is_named_by_its_index() {
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    let mut candidate = new_collection_json();
    candidate["verificationStack"]["capabilities"] = json!(["ok.capability", "", 7]);
    let refusal = validate::measurement_collection(
        &from_serde(&candidate).expect("the candidate crosses the bridge"),
        &plans,
    )
    .expect_err("empty and non-string capabilities are refused");
    let findings = refusal.findings();
    assert!(
        findings
            .iter()
            .any(|finding| finding.contains("capabilities[1]")),
        "the empty entry must be named by its index, got {findings:?}"
    );
    assert!(
        findings
            .iter()
            .any(|finding| finding.contains("capabilities[2]")),
        "the non-string entry must be named by its index, got {findings:?}"
    );
    assert!(
        !findings
            .iter()
            .any(|finding| finding.contains("capabilities[0]")),
        "the valid entry must not be named, got {findings:?}"
    );
}

/// Historical evidence stays readable after the attestation grew members it
/// does not carry, while intake still requires them.
///
/// `tests/measurement.test.ts:154`, which carried no criterion tag. The
/// property is stated in FR-045's **Constraints** — "Historical collections are
/// structurally validated but remain readable" — and Constraints are not
/// criteria, so it has no criterion of its own. It is tagged FR-044-AC-1 for
/// the same reason as `tc_479_003`: the split it asserts is exactly the split
/// between the stored envelope and what AC-1 requires for a write.
///
/// Provenance: quoin#479
#[trace("FR-044-AC-1")]
#[test]
fn tc_479_004_historical_evidence_reads_before_the_profile_field() {
    let temporary = planned_repository();
    let plans = authored_plans(temporary.path());

    let mut historical = new_collection_json();
    delete_at(&mut historical, &["verificationStack", "buildProfile"]);
    let stored = from_serde(&historical).expect("the historical case crosses the bridge");

    let read_back = validate::stored_measurement_collection(&stored)
        .expect("retained evidence stays readable after the attestation grew");
    assert_eq!(read_back.collection_id.as_str(), "run-001");
    let stack = read_back
        .verification_stack
        .as_ref()
        .expect("the attestation it does carry is still parsed");
    assert!(
        stack.build_profile.is_none(),
        "the absent member must read as absent, not as an invented default"
    );

    assert!(
        validate::measurement_collection(&stored, &plans)
            .expect_err("the same document is not admissible as a NEW collection")
            .to_string()
            .contains("buildProfile must be stated for new collections"),
        "intake must still require what the historical read forgives"
    );

    // The 48 retained schema-v1 collections are the population this split
    // exists for: they carry no attestation at all and must still read.
    let v1 = admit(&stored_json("delta", "d-2025-11"));
    assert_eq!(v1.schema_version, 1);
    assert!(
        v1.verification_stack.is_none(),
        "a schema-v1 collection carries no attestation and is still readable"
    );
}

/// A stored JSON value as `serde_json` holds it.
fn plain(value: &JsonValue) -> Value {
    let bytes = quoin_store::canonical_json_bytes(value).expect("it serializes");
    serde_json::from_slice(&bytes).expect("canonical bytes are JSON")
}

/// The members that are stated; an absent one is not written.
fn stated<const N: usize>(members: [(&str, Option<Value>); N]) -> Value {
    Value::Object(
        members
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?)))
            .collect(),
    )
}

/// The document a typed observation states. The patterns name every field, so
/// a new one does not compile until it is written here.
fn observation_document(observation: &MeasurementObservation) -> Value {
    let MeasurementObservation {
        metric,
        plan_id,
        definition_version,
        state,
        value,
        unit,
        shape,
        population,
        dimensions,
        reason,
        interval,
    } = observation;
    let population = population.as_ref().map(|population| {
        let MeasurementPopulation {
            examined,
            matched,
            complete,
            repetitions,
            identity,
            unmodelled,
        } = population;
        let mut document = stated([
            ("examined", examined.map(|count| json!(count))),
            ("matched", matched.map(|count| json!(count))),
            ("complete", complete.map(|flag| json!(flag))),
            ("repetitions", repetitions.as_ref().map(plain)),
            ("identity", identity.as_ref().map(plain)),
        ]);
        for (name, member) in unmodelled {
            document[name.as_str()] = plain(member);
        }
        document
    });
    let dimensions = dimensions.stated_entries().map(|entries| {
        Value::Object(
            entries
                .iter()
                .map(|(name, member)| (name.clone(), plain(member)))
                .collect(),
        )
    });
    stated([
        ("metric", Some(json!(metric.as_str()))),
        ("planId", Some(json!(plan_id.as_str()))),
        (
            "definitionVersion",
            Some(json!(definition_version.as_str())),
        ),
        ("state", Some(json!(state.as_str()))),
        ("value", value.map(|value| json!(value))),
        ("unit", Some(json!(unit.as_str()))),
        ("shape", Some(json!(shape.as_str()))),
        ("population", population),
        ("dimensions", dimensions),
        ("reason", reason.as_ref().map(|reason| json!(reason))),
        ("interval", interval.as_ref().map(plain)),
    ])
}

/// The document a typed collection states, every field named as above.
fn collection_document(collection: &MeasurementCollection) -> Value {
    let MeasurementCollection {
        schema_version,
        collection_id,
        subject,
        scope,
        tool_identity,
        tool_version,
        timestamp,
        environment,
        verification_stack,
        observations,
        raw_evidence,
    } = collection;
    let stack = verification_stack.as_ref().map(|stack| {
        let VerificationStackAttestation {
            build_profile,
            capabilities,
            artifacts,
            unverified_artifacts,
            protected_apparatus,
        } = stack;
        let capabilities: Vec<&str> = capabilities.iter().map(NonEmptyText::as_str).collect();
        stated([
            (
                "schemaVersion",
                Some(json!("verification-stack-attestation-v1")),
            ),
            (
                "buildProfile",
                build_profile.map(|profile| json!(profile.as_str())),
            ),
            ("capabilities", Some(json!(capabilities))),
            ("artifacts", Some(json!(artifacts))),
            (
                "unverifiedArtifacts",
                (!unverified_artifacts.is_empty()).then(|| json!(unverified_artifacts)),
            ),
            (
                "protectedApparatus",
                (!protected_apparatus.is_empty()).then(|| json!(protected_apparatus)),
            ),
        ])
    });
    stated([
        ("schemaVersion", Some(json!(schema_version))),
        ("collectionId", Some(json!(collection_id.as_str()))),
        ("subject", Some(json!(subject.as_str()))),
        ("scope", Some(plain(scope))),
        ("toolIdentity", Some(json!(tool_identity.as_str()))),
        ("toolVersion", Some(json!(tool_version.as_str()))),
        ("timestamp", Some(json!(timestamp.as_str()))),
        (
            "environment",
            Some(plain(&JsonValue::Object(environment.clone()))),
        ),
        ("verificationStack", stack),
        (
            "observations",
            Some(observations.iter().map(observation_document).collect()),
        ),
        ("rawEvidence", Some(plain(raw_evidence))),
    ])
}

/// A collection read through the store and re-serialized from its typed
/// reading is the stored file, byte for byte.
#[trace("NFR-025-AC-3", "NFR-025-M-2")]
#[test]
fn a_stored_collection_reads_and_reserializes_byte_identically() {
    let temporary = planned_repository();
    let root = temporary.path();
    let mut document = new_collection_json();
    document["observations"][0]["dimensions"] = json!({ "suite": "unit" });
    document["observations"][0]["population"]["exclusions"] = json!(["c"]);
    let candidate = from_serde(&document).expect("the candidate crosses the bridge");
    let path = write_measurement_collection(root, &candidate).expect("the collection is published");
    let stored = std::fs::read(&path).expect("the published collection is readable");

    let collections =
        quoin_measurement::store::read_measurement_collections(&DiskMeasurement::new(root))
            .expect("the store reads");
    assert_eq!(collections.len(), 1);
    let rewritten =
        from_serde(&collection_document(&collections[0])).expect("it crosses the bridge");
    assert_eq!(
        quoin_store::canonical_json_bytes(&rewritten).expect("it re-serializes"),
        stored
    );
}

/// One producer invocation lands atomically, an identical republication is
/// idempotent, and an invalid one leaves no collection behind.
///
/// FR-044-AC-2: "A producer invocation lands by one same-directory atomic
/// rename after validation. A partial or invalid invocation leaves no
/// collection, and writing identical bytes for the same id is idempotent."
///
/// Provenance: quoin#479
#[trace("FR-044-AC-2")]
#[test]
fn tc_479_005_a_collection_lands_atomically_and_an_identical_rewrite_is_idempotent() {
    let temporary = planned_repository();
    let root = temporary.path();
    let candidate = from_serde(&new_collection_json()).expect("the candidate crosses the bridge");

    let path = write_measurement_collection(root, &candidate).expect("the collection is published");
    let before = std::fs::read(&path).expect("the published collection is readable");
    assert!(!before.is_empty(), "an empty file is not a collection");

    // Read-back is the same collection, through the store's own reader.
    let source = DiskMeasurement::new(root);
    let collections =
        quoin_measurement::store::read_measurement_collections(&source).expect("the store reads");
    assert_eq!(collections.len(), 1, "one invocation, one collection");
    assert_eq!(collections[0].collection_id.as_str(), "run-001");

    // Identical bytes for the same id are idempotent: same path, same bytes.
    let again = write_measurement_collection(root, &candidate)
        .expect("an identical republication is idempotent");
    assert_eq!(again, path, "the same id must resolve to the same file");
    assert_eq!(
        std::fs::read(&path).expect("the collection is still readable"),
        before,
        "an idempotent republication must not rewrite the bytes"
    );

    // Differing bytes for the same id are a named collision, not an overwrite.
    let mut clashing = new_collection_json();
    clashing["observations"][0]["value"] = json!(0.75);
    let refusal = write_measurement_collection(
        root,
        &from_serde(&clashing).expect("the clashing case crosses the bridge"),
    )
    .expect_err("differing bytes under one id are refused");
    assert_eq!(refusal.code(), MeasurementErrorCode::CollectionIdCollision);
    assert_eq!(
        std::fs::read(&path).expect("the collection survives the refusal"),
        before,
        "a refused write must not have touched the retained bytes"
    );

    // An invalid invocation leaves nothing behind at all.
    let mut invalid = new_collection_json();
    invalid["collectionId"] = json!("run-002");
    invalid["observations"][0]["metric"] = json!("quality.unplanned");
    let refusal = write_measurement_collection(
        root,
        &from_serde(&invalid).expect("the invalid case crosses the bridge"),
    )
    .expect_err("an unplanned observation is refused before anything is written");
    assert_eq!(refusal.code(), MeasurementErrorCode::CollectionInvalid);
    let names: Vec<String> = std::fs::read_dir(measurements_root(root))
        .expect("the store directory is listable")
        .map(|entry| {
            entry
                .expect("a store entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        vec!["run-001.json".to_owned()],
        "a refused invocation must leave no partial collection; the store holds {names:?}"
    );
}

/// Write `artifacts` into an otherwise admissible collection under `root`.
fn publish_with_artifacts(
    root: &Path,
    artifacts: Value,
) -> Result<PathBuf, quoin_measurement::MeasurementError> {
    let mut candidate = new_collection_json();
    candidate["verificationStack"]["artifacts"] = artifacts;
    write_measurement_collection(
        root,
        &from_serde(&candidate).expect("the candidate crosses the bridge"),
    )
}

/// Every collection file the store holds under `root`.
fn stored_collections(root: &Path) -> Vec<String> {
    let store = measurements_root(root);
    if !store.exists() {
        return Vec::new();
    }
    std::fs::read_dir(store)
        .expect("the store is readable")
        .map(|entry| {
            entry
                .expect("a store entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// An artifact name that is not a safe repository-relative path refuses the
/// publish, naming the artifact, and leaves no collection behind. Before
/// PLAT-969 each of these was skipped and the record was admitted with its
/// digest unchecked.
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_001_an_unsafe_artifact_name_refuses_the_publish_naming_it() {
    let temporary = planned_repository();
    let root = temporary.path();
    for name in [
        "../outside",
        "/etc/hostname",
        "dist//quoin",
        "dist\\quoin",
        "./dist",
    ] {
        let refusal = publish_with_artifacts(root, json!([name]))
            .expect_err("an unsafe artifact name is refused");
        assert_eq!(
            refusal.code(),
            MeasurementErrorCode::ArtifactNameUnsafe,
            "{name}: {refusal}"
        );
        assert!(
            refusal
                .to_string()
                .contains(&format!("verificationStack.artifacts.{name}")),
            "the refusal must name the artifact; it said {refusal}"
        );
    }
    assert_eq!(stored_collections(root), Vec::<String>::new());
}

/// A name that resolves to an entry under the repository which cannot be
/// digested refuses the publish, naming the artifact and the path. A
/// directory and a symlink are both entries the bounded regular-file read declines;
/// before PLAT-969 each was skipped and the record admitted unchecked.
///
/// Two vacuous rewrites of the guard this test also has to catch: pinning
/// `reach_local_artifact`'s early return to `.is_err()` rather than
/// `.is_err_and(|e| e.kind() == NotFound)`, and swapping the
/// `symlink_metadata` check for `!path.exists()`. Both pass every case above,
/// because none of them produces a filesystem error *other* than `NotFound`
/// for the early-return check to over-match, and none puts a symlink where
/// `path.exists()`'s target-following would disagree with `symlink_metadata`.
/// `Makefile/x` (a regular file used as a directory, `ENOTDIR`) and a
/// mode-000 parent directory (`EACCES`) are errors the mutant's `.is_err()`
/// wrongly treats as absence; a dangling symlink is an entry `path.exists()`
/// wrongly treats as absent because its *target* is missing, even though the
/// link itself is there and `symlink_metadata` sees it.
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_002_an_artifact_that_exists_but_cannot_be_digested_refuses_the_publish() {
    let temporary = planned_repository();
    let root = temporary.path();
    std::fs::create_dir_all(root.join("dist/quoin")).expect("the directory fixture");
    std::fs::write(root.join("target.bin"), b"artifact bytes").expect("the link target");
    std::os::unix::fs::symlink(root.join("target.bin"), root.join("linked.bin"))
        .expect("the symlink fixture");
    std::fs::write(root.join("Makefile"), b"a regular file, not a directory")
        .expect("the Makefile fixture");
    std::os::unix::fs::symlink(root.join("does-not-exist.bin"), root.join("dangling.bin"))
        .expect("the dangling symlink fixture");

    for name in [
        "dist/quoin",
        "linked.bin",
        // `Makefile` is a regular file, so treating it as a directory to
        // reach `x` fails with `ENOTDIR`, not `NotFound`.
        "Makefile/x",
        // The link itself exists (`symlink_metadata` sees it); only its
        // target is missing.
        "dangling.bin",
    ] {
        let refusal = publish_with_artifacts(root, json!([name]))
            .expect_err("an entry that cannot be digested is refused");
        assert_eq!(
            refusal.code(),
            MeasurementErrorCode::ArtifactUnreadable,
            "{name}: {refusal}"
        );
        let said = refusal.to_string();
        assert!(
            said.contains(&format!("verificationStack.artifacts.{name}")),
            "the refusal must name the artifact; it said {said}"
        );
        assert!(
            said.contains(&root.join(name).display().to_string()),
            "the refusal must name the path; it said {said}"
        );
    }

    // A parent directory intake cannot search into it (mode 000) fails the
    // same way — skipped when running as root, where the permission bit does
    // not block traversal and the case cannot be exercised.
    let restricted_dir = root.join("restricted");
    std::fs::create_dir_all(&restricted_dir).expect("the restricted directory fixture");
    std::fs::write(restricted_dir.join("artifact.bin"), b"secret bytes")
        .expect("the restricted file fixture");
    std::fs::set_permissions(&restricted_dir, std::fs::Permissions::from_mode(0o000))
        .expect("the restricted directory's permissions");
    let running_as_root = std::fs::symlink_metadata(restricted_dir.join("artifact.bin")).is_ok();
    if running_as_root {
        std::fs::set_permissions(&restricted_dir, std::fs::Permissions::from_mode(0o755))
            .expect("permissions restored so the temp dir can be cleaned up");
    } else {
        let name = "restricted/artifact.bin";
        let refusal = publish_with_artifacts(root, json!([name]))
            .expect_err("a name behind an unsearchable directory is refused");
        assert_eq!(
            refusal.code(),
            MeasurementErrorCode::ArtifactUnreadable,
            "{name}: {refusal}"
        );
        let said = refusal.to_string();
        assert!(
            said.contains(&format!("verificationStack.artifacts.{name}")),
            "the refusal must name the artifact; it said {said}"
        );
        std::fs::set_permissions(&restricted_dir, std::fs::Permissions::from_mode(0o755))
            .expect("permissions restored so the temp dir can be cleaned up");
    }

    assert_eq!(stored_collections(root), Vec::<String>::new());
}

/// A symlink anywhere before an artifact name's final component refuses the
/// publish naming the symlinked component, whether or not the link's own
/// target exists. Before PLAT-969 F3, only the final component was checked:
/// a symlinked directory earlier in the path was followed, so `dist ->
/// /elsewhere` digested a file outside the repository and `dist -> /missing`
/// `lstat`-ed as `NotFound` and passed as a label.
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_004_a_symlinked_path_component_refuses_before_digest_or_label() {
    let temporary = planned_repository();
    let root = temporary.path();

    // `dist` points at a real directory outside `root`, holding a file that
    // would digest happily if the link were followed.
    let elsewhere = tempfile::tempdir().expect("an external directory");
    std::fs::write(
        elsewhere.path().join("quoin"),
        b"not this repository's bytes",
    )
    .expect("the external file");
    std::os::unix::fs::symlink(elsewhere.path(), root.join("dist"))
        .expect("the live symlinked component");

    let refusal = publish_with_artifacts(root, json!(["dist/quoin"]))
        .expect_err("a live symlinked component is refused, not followed");
    assert_eq!(refusal.code(), MeasurementErrorCode::ArtifactUnreadable);
    let said = refusal.to_string();
    assert!(
        said.contains("verificationStack.artifacts.dist/quoin"),
        "the refusal must name the artifact; it said {said}"
    );
    assert!(
        said.contains("`dist`"),
        "the refusal must name the symlinked component; it said {said}"
    );

    // `stray` points nowhere at all: before the fix this labelled the name
    // (admitted on shape) because the lookup failed with `NotFound`.
    std::os::unix::fs::symlink(root.join("nowhere"), root.join("stray"))
        .expect("the dangling symlinked component");

    let refusal = publish_with_artifacts(root, json!(["stray/quoin"]))
        .expect_err("a dangling symlinked component is refused, not admitted as a label");
    assert_eq!(refusal.code(), MeasurementErrorCode::ArtifactUnreadable);
    let said = refusal.to_string();
    assert!(
        said.contains("verificationStack.artifacts.stray/quoin"),
        "the refusal must name the artifact; it said {said}"
    );
    assert!(
        said.contains("`stray`"),
        "the refusal must name the symlinked component; it said {said}"
    );

    assert_eq!(stored_collections(root), Vec::<String>::new());
}

/// The owner's ruling on PLAT-969: a `verificationStack.artifacts` name with
/// no local filesystem entry stays admitted as a label — quoin does not
/// require every declared artifact to be locally reachable — but the write
/// never leaves that fact unstated. Every label lands in the stored
/// collection's `unverifiedArtifacts`, sorted; a digested name never does;
/// and a collection with nothing unverified states nothing, not an empty
/// array.
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_005_a_label_lands_in_unverified_artifacts_and_a_digested_name_does_not() {
    let temporary = planned_repository();
    let root = temporary.path();
    std::fs::create_dir_all(root.join("dist")).expect("the artifact dir");
    std::fs::write(root.join("dist/quoin"), b"artifact bytes").expect("the digested artifact");

    let path = publish_with_artifacts(root, json!(["dist/quoin", "no-such-file", "another-label"]))
        .expect("a digested artifact beside two labels is admitted");

    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(&path).expect("the published collection is readable"),
    )
    .expect("the published collection is JSON");
    assert_eq!(
        stored["verificationStack"]["unverifiedArtifacts"],
        json!(["another-label", "no-such-file"]),
        "unverifiedArtifacts must hold every label, sorted, and never a digested name \
         (`dist/quoin` here); got {stored}"
    );

    // A second collection with nothing unverified states nothing: not an
    // empty `unverifiedArtifacts` array, an absent member.
    let mut all_digested = new_collection_json();
    all_digested["collectionId"] = json!("run-002");
    all_digested["verificationStack"]["artifacts"] = json!(["dist/quoin"]);
    let path = write_measurement_collection(
        root,
        &from_serde(&all_digested).expect("the all-digested case crosses the bridge"),
    )
    .expect("an all-digested collection is admitted");
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(&path).expect("the second collection is readable"),
    )
    .expect("the second collection is JSON");
    assert!(
        stored["verificationStack"]
            .as_object()
            .expect("verificationStack is an object")
            .get("unverifiedArtifacts")
            .is_none(),
        "a collection with nothing unverified must state nothing, not an empty array; got {stored}"
    );
}

/// `quoin report` shows every artifact a collection's owner ruling admitted
/// but could not verify, beside that collection's provenance — in the
/// rendered text and in the JSON view alike (PLAT-969).
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_006_the_report_shows_an_unverified_artifact_next_to_its_provenance() {
    let temporary = planned_repository();
    let root = temporary.path();
    publish_with_artifacts(root, json!(["no-such-file"]))
        .expect("a label-only artifact is admitted");

    let source = DiskMeasurement::new(root);
    let report = build_measurement_report(&source, root, &quoin_measurement::IntakeOrder::none())
        .expect("the report builds");

    let rendered = render_measurement_report(&report).expect("the report renders");
    assert!(
        rendered.contains("not found locally: no-such-file"),
        "the rendered report must show the unverified artifact next to the collection's \
         provenance; it rendered:\n{rendered}"
    );

    let json_text = render_measurement_report_json(&report).expect("the JSON report renders");
    let parsed: Value = serde_json::from_str(&json_text).expect("the JSON view is JSON");
    let unverified = parsed["current"]
        .as_array()
        .expect("current is an array")
        .iter()
        .find_map(|row| row["collection"]["unverifiedArtifacts"].as_array())
        .unwrap_or_else(|| panic!("no row's collection states unverifiedArtifacts in {parsed}"));
    assert_eq!(unverified, &vec![json!("no-such-file")]);
}

/// A publish whose every artifact is a readable local file with a matching
/// digest, beside a label with no local entry, is admitted and lands.
///
/// Provenance: PLAT-969
#[trace("FR-044-AC-13")]
#[test]
fn tc_969_003_a_publish_whose_every_local_artifact_is_readable_is_admitted() {
    let temporary = planned_repository();
    let root = temporary.path();
    std::fs::create_dir_all(root.join("dist")).expect("the artifact dir");
    std::fs::write(root.join("dist/quoin"), b"artifact bytes").expect("the first artifact");
    std::fs::write(root.join("Makefile"), b"").expect("the second artifact");

    let written = publish_with_artifacts(root, json!(["dist/quoin", "Makefile", "config"]))
        .expect("readable, matching artifacts are admitted");
    assert!(written.is_file(), "{} was not written", written.display());
    assert_eq!(stored_collections(root), vec!["run-001.json".to_owned()]);
}

/// A moved definition blocks the delta, and so does an incomplete population.
///
/// FR-044-AC-3: "Comparison refuses changed definitions and incomplete
/// populations with actionable reasons […]".
///
/// Provenance: quoin#479
#[trace("FR-044-AC-3")]
#[test]
fn tc_479_006_a_moved_definition_refuses_a_delta_and_an_incomplete_population_does_too() {
    let before = admit(&new_collection_json());
    let mut after_json = new_collection_json();
    after_json["collectionId"] = json!("run-002");
    after_json["observations"][0]["definitionVersion"] = json!("quality.example-v2");
    after_json["observations"][0]["value"] = json!(0.75);
    let after = admit(&after_json);

    let rows =
        compare_measurement_collections(&before, &after, &[]).expect("the two collections compare");
    assert_eq!(rows.len(), 1, "one slice on each side is one compared row");
    let row = &rows[0];
    assert_eq!(row.status, ComparisonStatus::Incomparable);
    assert_eq!(row.delta, None, "a blocked row carries no delta");
    assert_eq!(
        row.reasons
            .iter()
            .map(|reason| reason.code)
            .collect::<Vec<_>>(),
        vec![ComparisonReasonCode::DefinitionChanged],
        "the cause must be named"
    );
    let said = row
        .reasons
        .iter()
        .map(|reason| reason.message.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        said.contains("quality.example"),
        "the reasons must be actionable — they said {said:?}"
    );
    assert!(
        row.reasons.iter().all(|reason| reason.blocking),
        "a definition move blocks; it is not advisory"
    );

    // The third refusal the criterion names, on its own: an incomplete
    // population blocks even when the definition agrees.
    let mut incomplete = new_collection_json();
    incomplete["collectionId"] = json!("run-003");
    incomplete["observations"][0]["population"]["complete"] = json!(false);
    let rows = compare_measurement_collections(&before, &admit(&incomplete), &[])
        .expect("the incomplete pair compares");
    assert_eq!(rows[0].status, ComparisonStatus::Incomparable);
    assert_eq!(rows[0].delta, None);
    assert!(
        rows[0]
            .reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::IncompletePopulation),
        "an incomplete population must name itself, got {:?}",
        rows[0]
            .reasons
            .iter()
            .map(|reason| reason.code)
            .collect::<Vec<_>>()
    );
}

/// Population movement is reported beside the delta, and nothing is graded.
///
/// FR-044-AC-3: "[…] surfaces tool and population movement […] and emits no
/// quality verdict or severity."
///
/// Provenance: quoin#479
#[trace("FR-044-AC-3")]
#[test]
fn tc_479_007_population_movement_sits_beside_the_delta_and_nothing_is_graded() {
    let before = admit(&new_collection_json());
    let mut after_json = new_collection_json();
    after_json["collectionId"] = json!("run-002");
    after_json["observations"][0]["value"] = json!(0.75);
    after_json["observations"][0]["population"] = json!({
        "examined": 4,
        "matched": 3,
        "complete": true,
        "identity": ["a", "b", "c", "d"],
    });
    let after = admit(&after_json);

    let rows =
        compare_measurement_collections(&before, &after, &[]).expect("the two collections compare");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.status, ComparisonStatus::Comparable);
    assert_eq!(
        row.delta,
        Some(0.25),
        "a population change warns beside the delta rather than withdrawing it"
    );
    assert!(
        row.reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::PopulationChanged),
        "the movement must be stated, got {:?}",
        row.reasons
            .iter()
            .map(|reason| reason.code)
            .collect::<Vec<_>>()
    );
    assert!(
        row.reasons
            .iter()
            .filter(|reason| reason.code == ComparisonReasonCode::PopulationChanged)
            .all(|reason| !reason.blocking),
        "a population change is context, not a block"
    );

    // The tool half of "tool and population movement", on its own.
    let mut retooled = new_collection_json();
    retooled["collectionId"] = json!("run-003");
    retooled["toolVersion"] = json!("fixture 2 (engine a2)");
    let rows = compare_measurement_collections(&before, &admit(&retooled), &[])
        .expect("the retooled pair compares");
    assert!(
        rows[0]
            .reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::ToolChanged),
        "a moved tool version must be surfaced"
    );
    assert_eq!(
        rows[0].status,
        ComparisonStatus::Comparable,
        "a moved tool version is context and does not block"
    );

    // Nothing in the comparison vocabulary is a grade. Every reason code and
    // every status is checked, not the two this test happened to produce.
    assert_eq!(
        ComparisonReasonCode::ALL.len(),
        8,
        "every reason code is measured, not a subset"
    );
    for code in ComparisonReasonCode::ALL {
        let spelling = code.as_str();
        for graded in ["verdict", "severity", "pass", "fail", "score"] {
            assert!(
                !spelling.contains(graded),
                "`{spelling}` reads as a grade: it contains `{graded}`"
            );
        }
    }
    for status in ComparisonStatus::ALL {
        let spelling = status.as_str();
        for graded in ["verdict", "severity", "pass", "fail"] {
            assert!(
                !spelling.contains(graded),
                "`{spelling}` reads as a grade: it contains `{graded}`"
            );
        }
    }
}

/// Collections built under different profiles are not compared unless the
/// governing plan permits it, and then the strata are named beside the delta.
///
/// Provenance: PLAT-164
#[trace("FR-044-AC-15")]
#[test]
fn tc_164_002_cross_profile_comparison_needs_the_plans_permission() {
    let temporary = planned_repository();
    let mut plans = authored_plans(temporary.path());
    let before = admit(&new_collection_json());
    let mut debug_run = new_collection_json();
    debug_run["collectionId"] = json!("run-debug");
    debug_run["verificationStack"]["buildProfile"] = json!("debug");
    let after = admit(&debug_run);

    let rows = compare_measurement_collections(&before, &after, &plans).expect("compares");
    assert_eq!(rows[0].status, ComparisonStatus::Incomparable);
    assert_eq!(rows[0].delta, None);
    assert!(
        rows[0]
            .reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::ProfileChanged && reason.blocking)
    );

    plans[0].cross_profile_comparison = true;
    let rows = compare_measurement_collections(&before, &after, &plans).expect("compares");
    assert_eq!(rows[0].status, ComparisonStatus::Comparable);
    assert!(rows[0].reasons.iter().any(|reason| {
        reason.code == ComparisonReasonCode::ProfileStratified
            && !reason.blocking
            && reason.message.contains("release -> debug")
    }));

    // A collection stating no profile against one that states one differs.
    let mut unstated = new_collection_json();
    unstated["collectionId"] = json!("run-unstated");
    delete_at(&mut unstated, &["verificationStack", "buildProfile"]);
    let unstated = admit(&unstated);
    plans[0].cross_profile_comparison = false;
    let rows = compare_measurement_collections(&unstated, &before, &plans).expect("compares");
    assert_eq!(rows[0].status, ComparisonStatus::Incomparable);
    assert!(
        rows[0]
            .reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::ProfileChanged
                && reason.message.contains("unstated -> release"))
    );

    // Same profile on both sides raises nothing.
    let same = compare_measurement_collections(&before, &before, &[]).expect("compares");
    assert_eq!(
        same[0].reasons,
        [] as [quoin_measurement::types::comparison::ComparisonReason; 0]
    );
}

/// The portfolio comparison applies the same rule, reading the repository's
/// own plans.
///
/// Provenance: PLAT-164
#[trace("FR-044-AC-15")]
#[test]
fn tc_164_004_the_portfolio_comparison_consults_the_plans() {
    let permitting = |permit: bool| {
        let temporary = tempfile::tempdir().expect("a temporary directory");
        let assurance = temporary.path().join("spec").join("assurance");
        std::fs::create_dir_all(&assurance).expect("creatable");
        let plan = PLAN.replacen(
            "metric:",
            &format!("cross_profile_comparison: {permit}\nmetric:"),
            1,
        );
        std::fs::write(assurance.join("MP-001.md"), plan).expect("writable");
        let before = admit(&new_collection_json());
        let mut debug_run = new_collection_json();
        debug_run["collectionId"] = json!("run-debug");
        debug_run["timestamp"] = json!("2026-08-27T00:00:00.000Z");
        debug_run["verificationStack"]["buildProfile"] = json!("debug");
        let report = build_portfolio_report_from_collections(&[PortfolioCollectionSnapshot {
            root: temporary.path().to_path_buf(),
            collections: vec![before, admit(&debug_run)],
        }]);
        report.repositories[0]
            .comparison
            .as_ref()
            .expect("the pair is compared")
            .observations
            .clone()
    };
    let blocked = permitting(false);
    assert_eq!(blocked[0].status, ComparisonStatus::Incomparable);
    let stratified = permitting(true);
    assert_eq!(stratified[0].status, ComparisonStatus::Comparable);
    assert!(
        stratified[0]
            .reasons
            .iter()
            .any(|reason| reason.code == ComparisonReasonCode::ProfileStratified)
    );
}

/// A plan states `cross_profile_comparison` as a boolean, and a plan that does
/// not state it refuses cross-profile comparison.
///
/// Provenance: PLAT-164
#[trace("FR-044-AC-15")]
#[test]
fn tc_164_003_a_plan_states_cross_profile_comparison_as_a_boolean() {
    let load = |extra: &str| {
        let temporary = tempfile::tempdir().expect("a temporary directory");
        let assurance = temporary.path().join("spec").join("assurance");
        std::fs::create_dir_all(&assurance).expect("creatable");
        let plan = PLAN.replacen("metric:", &format!("{extra}metric:"), 1);
        std::fs::write(assurance.join("MP-001.md"), plan).expect("writable");
        load_measurement_plans(
            &DiskMeasurement::new(temporary.path()),
            PlanLoadOptions::default(),
        )
    };
    assert!(
        load("")
            .expect("loads")
            .iter()
            .all(|plan| !plan.cross_profile_comparison)
    );
    assert!(
        load("cross_profile_comparison: true\n")
            .expect("loads")
            .iter()
            .all(|plan| plan.cross_profile_comparison)
    );
    assert!(load("cross_profile_comparison: maybe\n").is_err());
}

/// A metric present in only one collection is `not_computed`, never an
/// unchanged zero.
///
/// FR-044-AC-3: "[…] reports a missing metric as `not_computed` […]".
///
/// Provenance: quoin#479
#[trace("FR-044-AC-3")]
#[test]
fn tc_479_008_a_metric_in_only_one_collection_is_not_computed() {
    let before = admit(&new_collection_json());
    // `observations` cannot be empty, so the metric is dropped by REPLACING
    // the slice rather than by emptying the list — which is what a producer
    // that stopped computing one metric and kept computing another does.
    let mut after_json = new_collection_json();
    after_json["collectionId"] = json!("run-002");
    after_json["observations"][0]["metric"] = json!("quality.other");
    after_json["observations"][0]["planId"] = json!("MP-002");
    let after = admit(&after_json);

    let rows =
        compare_measurement_collections(&before, &after, &[]).expect("the two collections compare");
    assert_eq!(rows.len(), 2, "neither side's slice is dropped");
    let dropped = rows
        .iter()
        .find(|row| row.metric == "quality.example")
        .expect("the metric only the baseline computed is still a row");
    assert_eq!(dropped.status, ComparisonStatus::NotComputed);
    assert_eq!(dropped.before, Some(0.5), "the side that measured is kept");
    assert_eq!(
        dropped.after, None,
        "the side that did not measure is absent, not zero"
    );
    assert_eq!(
        dropped.delta, None,
        "an absence has no delta, not a zero one"
    );

    let arrived = rows
        .iter()
        .find(|row| row.metric == "quality.other")
        .expect("the metric only the current collection computed is a row");
    assert_eq!(arrived.status, ComparisonStatus::NotComputed);
    assert_eq!(arrived.before, None);
    assert_eq!(arrived.after, Some(0.5));
}

/// `quoin report` is a deterministic store view that keeps an authored plan
/// with no record visible as `not_computed`.
///
/// FR-044-AC-4: "`quoin report` is a deterministic store view. It shows every
/// active plan, a plan without a record as `not_computed`, all dimensional
/// observations, corpus gap count, full producer provenance, and factual
/// attention items."
///
/// Provenance: quoin#479
#[trace("FR-044-AC-4", "NFR-023-AC-1")]
#[test]
fn tc_479_009_the_report_is_deterministic_and_keeps_an_unmeasured_plan_visible() {
    // `bravo` authors one plan and has never recorded a collection — the exact
    // shape `tests/measurement.test.ts:244` built by hand.
    let bravo = repo_in_tree("bravo");
    let source = DiskMeasurement::new(&bravo);
    let report = build_measurement_report(&source, &bravo, &quoin_measurement::IntakeOrder::none())
        .expect("bravo's report builds");
    let first = render_measurement_report(&report).expect("the report renders");
    assert_eq!(
        render_measurement_report(
            &build_measurement_report(&source, &bravo, &quoin_measurement::IntakeOrder::none())
                .expect("bravo's report builds again")
        )
        .expect("the report renders again"),
        first,
        "two renders of an unchanged store must be byte-identical"
    );
    for literal in [
        "not_computed: no record",
        "Corpus gaps: not reported (no collection states bounds.gap_count)",
        "finding_recall",
    ] {
        assert!(
            first.contains(literal),
            "the report must state {literal:?}; it said:\n{first}"
        );
    }

    // `alpha` is the populated half of the criterion: every active plan, every
    // dimensional observation, the gap count, the provenance line and the
    // factual attention items.
    let alpha = repo_in_tree("alpha");
    let report = build_measurement_report(
        &DiskMeasurement::new(&alpha),
        &alpha,
        &quoin_measurement::IntakeOrder::none(),
    )
    .expect("alpha's report builds");
    let rendered = render_measurement_report(&report).expect("alpha's report renders");
    for literal in [
        "| Metric | Plan | Stage | Current |",
        "finding_recall [language=python] | ap-recall (spec/assurance/10-recall.md) | observe | 0.5 ratio <!-- ix-figure:",
        "finding_recall [language=rust, tier=2] | ap-recall (spec/assurance/10-recall.md) | observe | 1e+21 ratio <!-- ix-figure:",
        "unmeasured_metric | ap-unmeasured (spec/assurance/50-unmeasured.md; ground truth: mechanical) | gate | not_computed: no record |",
        "Corpus gaps: 3",
        "c-2026-03 (quoin) — 2026-03-01T00:00:00.000Z — quoin 0.9.1",
        "- unmeasured_metric: no collection has computed this authored plan.",
    ] {
        assert!(
            rendered.contains(literal),
            "the report must state {literal:?}; it said:\n{rendered}"
        );
    }
}

/// Repeated repository locations produce one report entry.
///
/// FR-045-AC-1: "One command accepts repeated repository locations and shows
/// each readable repository's active `AssuranceProfiles` and `MeasurementPlans`
/// […]".
///
/// # The half this test cannot carry
///
/// AC-1's other half — that `quoin report` exposes repeated `--portfolio`
/// flags and no observation-value flag — is a COMMAND-SURFACE property of
/// `src/commands/report.ts`, which the retire-after-parity rule does not delete. It has no Rust home
/// because this crate has no command surface. See this file's report.
///
/// Provenance: quoin#479
#[trace("FR-045-AC-1")]
#[test]
fn tc_479_012_repeated_repository_locations_produce_one_report_entry() {
    let alpha = repo_in_tree("alpha");
    let bravo = repo_in_tree("bravo");
    let report =
        build_portfolio_report(&[alpha.clone(), bravo.clone(), alpha.clone(), alpha, bravo]);

    let names: Vec<&str> = report
        .repositories
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["alpha", "bravo"],
        "five locations naming two repositories are two entries, ordered"
    );

    // Each readable repository shows its active profiles and plans, which is
    // the rest of the criterion's first sentence.
    let alpha_entry = repository(&report, "alpha");
    assert_eq!(alpha_entry.status, RepositoryStatus::Readable);
    assert_eq!(alpha_entry.store, StoreState::Present);
    assert_eq!(
        alpha_entry
            .profiles
            .iter()
            .map(|profile| profile.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ap-core"],
        "the retired profile beside it is not shown; only active ones are"
    );
    let latest = alpha_entry
        .latest_collection
        .as_ref()
        .expect("a present store has a latest collection");
    assert_eq!(latest.id, "c-2026-03");

    // An explicit `not_computed` row, rather than an omitted metric.
    let measurements = alpha_entry
        .measurements
        .as_ref()
        .expect("a readable repository carries its measurement report");
    let unmeasured = measurements
        .current
        .iter()
        .find(|row| row.metric == "unmeasured_metric")
        .expect("an authored plan with no record is still a row");
    assert!(
        unmeasured.observation.is_none() && unmeasured.collection.is_none(),
        "an unmeasured plan names no observation and no collection"
    );
}

/// A corpus-oriented root `assurance` directory is a governed store.
///
/// FR-045-AC-1: "[…] from either `spec/assurance` or the corpus-oriented root
/// `assurance` layout […]".
///
/// # Where the input comes from
///
/// The committed tree holds no repository in the root layout, so one is made
/// here by copying `delta` — its authored plan, its retained collection — and
/// `charlie`'s authored profile, then MOVING the assurance directory to the
/// root. Only the layout is the mutation; every byte read is a committed one,
/// and the expectations below are `delta`'s own captured identities with the
/// path prefix the move implies.
///
/// Provenance: quoin#479
#[trace("FR-045-AC-1")]
#[test]
fn tc_479_013_a_corpus_oriented_root_assurance_directory_is_a_governed_store() {
    let temporary = tempfile::tempdir().expect("a temporary directory");
    let root = temporary.path().join("root-assurance");
    let assurance = root.join("assurance");
    std::fs::create_dir_all(&assurance).expect("the root assurance directory is creatable");

    // The authored plan and profile, in the root layout.
    std::fs::copy(
        repo_in_tree("delta")
            .join("spec")
            .join("assurance")
            .join("10-recall.md"),
        assurance.join("10-recall.md"),
    )
    .expect("delta's plan is copied");
    std::fs::copy(
        repo_in_tree("charlie")
            .join("spec")
            .join("assurance")
            .join("00-profile.md"),
        assurance.join("00-profile.md"),
    )
    .expect("charlie's profile is copied");

    // The retained collection stays where the store is: the layout under test
    // is the assurance layout, not the evidence one.
    let store = measurements_root(&root);
    std::fs::create_dir_all(&store).expect("the store directory is creatable");
    std::fs::copy(
        repo_in_tree("delta")
            .join("spec")
            .join("evidence")
            .join("measurements")
            .join("d-2025-11.json"),
        store.join("d-2025-11.json"),
    )
    .expect("delta's collection is copied");

    let report = build_portfolio_report(&[root]);
    let entry = repository(&report, "root-assurance");
    assert_eq!(entry.status, RepositoryStatus::Readable);
    assert_eq!(
        entry.store,
        StoreState::Present,
        "a root-assurance repository's evidence store is still a store"
    );
    assert_eq!(
        entry
            .profiles
            .iter()
            .map(|profile| (profile.id.as_str(), profile.path.as_str()))
            .collect::<Vec<_>>(),
        vec![("cp-core", "assurance/00-profile.md")],
        "the profile is found at the root layout and names that path"
    );
    assert_eq!(
        entry
            .plans
            .iter()
            .map(|plan| (plan.id.as_str(), plan.path.as_str()))
            .collect::<Vec<_>>(),
        vec![("dp-recall", "assurance/10-recall.md")],
        "the plan is found at the root layout and names that path"
    );
    assert_eq!(
        entry
            .latest_collection
            .as_ref()
            .map(|collection| collection.id.as_str()),
        Some("d-2025-11"),
        "the governed store is read, not merely located"
    );
}

/// Missing repositories, unreadable inputs, absent stores and stale evidence
/// are named independently, and none of them is a zero.
///
/// FR-045-AC-2: "Missing repositories, unreadable collections, missing stores,
/// and repositories whose latest collection is more than 30 days behind the
/// newest portfolio collection are named independently. A missing or unreadable
/// value is never zero."
///
/// Provenance: quoin#479
#[trace("FR-045-AC-2")]
#[test]
fn tc_479_014_missing_unreadable_storeless_and_stale_repositories_stay_distinct() {
    let report = build_portfolio_report(&every_location());

    // A location that does not exist.
    let zulu = repository(&report, "zulu-does-not-exist");
    assert_eq!(zulu.store, StoreState::Missing);
    assert_eq!(
        zulu.status.as_str(),
        "missing",
        "an absent location is missing, not unreadable"
    );
    assert!(
        zulu.status
            .error()
            .is_some_and(|error| error.contains("repository does not exist")),
        "the absence must be stated, got {:?}",
        zulu.status.error()
    );

    // A location that is there and is not a repository.
    let echo = repository(&report, "echo-not-a-directory");
    assert_eq!(echo.status.as_str(), "unreadable");
    assert!(
        echo.status
            .error()
            .is_some_and(|error| error.contains("is not a directory")),
        "the refusal must say what was wrong with the location"
    );

    // A repository whose collection cannot be read.
    let golf = repository(&report, "golf");
    assert_eq!(golf.status.as_str(), "unreadable");
    assert_eq!(golf.store, StoreState::Unreadable);
    assert!(
        golf.status.error().is_some_and(|error| {
            error.contains("g-undated.json") && error.contains("not a valid date")
        }),
        "an unreadable collection must be named by file and by cause, got {:?}",
        golf.status.error()
    );

    // A repository with no store at all, and one with an empty store: two
    // different facts, not one.
    let charlie = repository(&report, "charlie");
    assert_eq!(charlie.status, RepositoryStatus::Readable);
    assert_eq!(charlie.store, StoreState::Missing);
    let bravo = repository(&report, "bravo");
    assert_eq!(bravo.status, RepositoryStatus::Readable);
    assert_eq!(
        bravo.store,
        StoreState::Empty,
        "an empty store is not a missing one"
    );

    // Staleness is measured against the portfolio's own newest collection.
    let delta = repository(&report, "delta");
    assert_eq!(delta.staleness.as_str(), "stale");
    assert_eq!(delta.staleness.age_days(), Some(120));
    assert_eq!(
        delta.staleness.relative_to(),
        Some("2026-03-01T00:00:00.000Z"),
        "the age is relative to the newest collection in the portfolio, not a wall clock"
    );
    let alpha = repository(&report, "alpha");
    assert_eq!(alpha.staleness.as_str(), "current");
    assert_eq!(alpha.staleness.age_days(), Some(0));
    assert!(
        delta
            .staleness
            .age_days()
            .is_some_and(|age| age > PORTFOLIO_STALE_AFTER_DAYS),
        "delta is stale because it is past the {PORTFOLIO_STALE_AFTER_DAYS}-day threshold, \
         not by coincidence"
    );
    assert!(
        alpha
            .staleness
            .age_days()
            .is_some_and(|age| age <= PORTFOLIO_STALE_AFTER_DAYS),
        "alpha is current because it is inside the threshold"
    );

    // No absence is a zero. `charlie` and `bravo` have no collection and no
    // age; `zulu`, `echo` and `golf` have no measurements at all.
    for name in ["charlie", "bravo"] {
        let entry = repository(&report, name);
        assert_eq!(
            entry.staleness.age_days(),
            None,
            "{name}: a repository with no collection has no age, not an age of zero"
        );
        assert!(
            entry.latest_collection.is_none(),
            "{name}: a repository with no collection quotes none"
        );
    }
    for name in ["zulu-does-not-exist", "echo-not-a-directory", "golf"] {
        let entry = repository(&report, name);
        assert!(
            entry.measurements.is_none(),
            "{name}: an unread repository reports no measurements, not empty ones"
        );
        assert_eq!(
            entry.staleness.age_days(),
            None,
            "{name}: an unread repository has no age"
        );
    }
}

/// Every observation names its plan path and its collection path, and the
/// latest-pair comparison is FR-044's own.
///
/// FR-045-AC-3: "Each observation names its plan path and collection path.
/// Latest-pair comparisons reuse FR-044 compatibility results, including
/// changed definitions, without combining values across repositories or
/// assigning a verdict."
///
/// Provenance: quoin#479
#[trace("FR-045-AC-3")]
#[test]
fn tc_479_015_every_observation_names_its_plan_and_collection_path() {
    let report = build_portfolio_report(&every_location());
    let alpha = repository(&report, "alpha");
    let measurements = alpha
        .measurements
        .as_ref()
        .expect("a readable repository carries its measurement report");

    for row in &measurements.current {
        assert!(
            Path::new(&row.plan_path)
                .extension()
                .is_some_and(|extension| extension == "md")
                && row.plan_path.starts_with("spec/assurance/"),
            "{}: an observation must name its plan document, got {:?}",
            row.metric,
            row.plan_path
        );
        match (row.observation.as_ref(), row.collection.as_ref()) {
            (Some(_), Some(collection)) => {
                assert!(
                    collection
                        .path
                        .ends_with(&format!("{}.json", collection.collection_id)),
                    "{}: the collection path must name the collection it quotes, got {:?}",
                    row.metric,
                    collection.path
                );
            }
            (None, None) => {}
            (observation, collection) => panic!(
                "{}: an observation and its collection must arrive together, got {:?} and {:?}",
                row.metric,
                observation.is_some(),
                collection.is_some()
            ),
        }
    }

    // The latest-pair comparison rows ARE FR-044's `MeasurementComparison`, and
    // no value crosses a repository boundary.
    let comparison = alpha
        .comparison
        .as_ref()
        .expect("two collections are a comparable pair");
    assert!(
        !comparison.observations.is_empty(),
        "a comparison over no rows compares nothing"
    );
    assert_eq!(comparison.before.id, "b-2026-02");
    assert_eq!(comparison.after.id, "c-2026-03");
    for row in &comparison.observations {
        for reason in &row.reasons {
            assert!(
                ComparisonReasonCode::from_wire(reason.code.as_str()).is_some(),
                "{}: `{}` is not an FR-044 compatibility reason",
                row.metric,
                reason.code.as_str()
            );
        }
    }
    assert!(
        repository(&report, "delta").comparison.is_none(),
        "one collection is not a pair, and no other repository's is borrowed"
    );

    a_definition_move_reaches_the_portfolio();
}

/// The human and canonical JSON views render one loaded report object
/// deterministically, and the human view says it computes no aggregate.
///
/// FR-045-AC-4: "Human and canonical JSON output render the same loaded report
/// object deterministically, and the human view explicitly states that it
/// computes no cross-repository aggregate."
///
/// Provenance: quoin#479
#[trace("FR-045-AC-4")]
#[test]
fn tc_479_016_the_two_views_render_one_report_object_deterministically() {
    let report = build_portfolio_report(&every_location());
    let human = render_portfolio_report(&report).expect("the human view renders");
    let canonical = render_portfolio_report_json(&report).expect("the JSON view renders");

    assert_eq!(
        render_portfolio_report(&report).expect("the human view renders again"),
        human,
        "two renders of one report object must be byte-identical"
    );
    assert_eq!(
        render_portfolio_report_json(&report).expect("the JSON view renders again"),
        canonical,
        "two renders of one report object must be byte-identical"
    );

    // The two views are the same object, not two walks of the store: every
    // repository the object holds appears in both, with the same identities.
    let parsed: Value = serde_json::from_str(&canonical).expect("the JSON view is JSON");
    let rows = parsed["repositories"]
        .as_array()
        .expect("the JSON view carries repositories");
    assert_eq!(
        rows.len(),
        report.repositories.len(),
        "the JSON view must hold exactly the object's repositories"
    );
    for (entry, row) in report.repositories.iter().zip(rows) {
        assert_eq!(row["name"], json!(entry.name));
        assert_eq!(row["root"], json!(entry.root));
        assert_eq!(row["status"], json!(entry.status.as_str()));
        assert_eq!(row["store"], json!(entry.store.as_str()));
        assert_eq!(row["staleness"]["status"], json!(entry.staleness.as_str()));
        assert_eq!(
            row["latestCollection"]
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_owned),
            entry
                .latest_collection
                .as_ref()
                .map(|collection| collection.id.clone()),
            "{}: the JSON view's latest collection must be the object's",
            entry.name
        );
        assert!(
            human.contains(&entry.name),
            "{}: the human view must show every repository the object holds",
            entry.name
        );
    }

    // The human view states the absence of an aggregate rather than leaving it
    // to be inferred, and invents none.
    assert!(
        human.contains(
            "No cross-repository metric is summed, averaged, or assigned a quality verdict."
        ),
        "the human view must say it computes no aggregate; it said:\n{human}"
    );
    for forbidden in [
        "overall quality",
        "portfolio quality",
        "aggregate score",
        "aggregateScore",
        "qualityVerdict",
    ] {
        assert!(
            !human.contains(forbidden),
            "the human view invented `{forbidden}`"
        );
        assert!(
            !canonical.contains(forbidden),
            "the JSON view invented `{forbidden}`"
        );
    }
}

/// The store's reader reads each collection independently, so one corrupt
/// record hides no sibling.
///
/// FR-067-AC-8 (as `tests/measurement-store-results.test.ts` carries it):
/// corrupt collections become local gaps that hide nothing beside them. The
/// function under test, `read_measurement_collection_results`, is the store's
/// and not the deleted graph module's — which is why that assertion was split
/// out rather than deleted with `graph-portfolio.ts` (quoin#480), and why it is
/// restated here against the crate that now owns it.
///
/// Provenance: quoin#479
#[trace("FR-067-AC-8")]
#[test]
fn tc_479_017_each_collection_is_read_independently_so_corruption_hides_no_sibling() {
    let temporary = tempfile::tempdir().expect("a temporary directory");
    let root = temporary.path();
    let store = measurements_root(root);
    std::fs::create_dir_all(&store).expect("the store directory is creatable");

    // Two readable collections, taken from the committed tree and re-dated so
    // the listing order and the timestamp order disagree — which is what makes
    // "read each one independently" observable rather than incidental.
    let retained = |id: &str, timestamp: &str| -> Vec<u8> {
        let mut value = stored_json("delta", "d-2025-11");
        value["collectionId"] = json!(id);
        value["timestamp"] = json!(timestamp);
        serde_json::to_vec(&value).expect("a collection serialises")
    };
    std::fs::write(
        store.join("a-new.json"),
        retained("a-new", "2026-08-30T23:00:00Z"),
    )
    .expect("the first collection is writable");
    std::fs::write(
        store.join("z-old.json"),
        retained("z-old", "2026-08-31T00:30:00+02:00"),
    )
    .expect("the second collection is writable");
    std::fs::write(store.join("broken.json"), b"{not json")
        .expect("the corrupt record is writable");

    let reads = read_measurement_collection_results(&DiskMeasurement::new(root))
        .expect("the store lists its collections");
    assert_eq!(
        reads.len(),
        3,
        "every record is attempted, including the one that fails"
    );
    assert_eq!(
        reads
            .iter()
            .map(|read| read
                .path
                .rsplit(std::path::MAIN_SEPARATOR)
                .next()
                .expect("a file name"))
            .collect::<Vec<_>>(),
        vec!["a-new.json", "broken.json", "z-old.json"],
        "one result per record, in the store's own order"
    );

    let broken = reads
        .iter()
        .find(|read| read.path.ends_with("broken.json"))
        .expect("the corrupt record has a result of its own");
    let Err(error) = &broken.collection else {
        panic!("the corrupt record's result must be a refusal, not a collection");
    };
    assert!(
        !error.to_string().is_empty(),
        "the refusal must say something a person can act on"
    );

    assert_eq!(
        reads
            .iter()
            .filter_map(|read| read.collection.as_ref().ok())
            .map(|collection| collection.collection_id.as_str())
            .collect::<Vec<_>>(),
        vec!["a-new", "z-old"],
        "the corrupt record hides neither sibling"
    );
    assert!(
        reads
            .iter()
            .all(|read| read.collection.is_ok() != read.collection.is_err()),
        "each result is a collection or a refusal, never both and never neither"
    );
}
