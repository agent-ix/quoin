// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

//! Security-analysis profile mapping fixtures and skill instructions (FR-171).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::trace;
use quoin_quire::clauses::{Context, evaluate};
use quoin_quire::{
    ClauseSetAuthority, ClauseSetId, ClauseSetRef, ClauseSetVersion, Error, ModuleRoot,
};
use serde_json::Value;

const NIST: &str = "nist/sp800-53@5.2.0";
const OWASP: &str = "owasp/asvs@5.0.0";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures")
}

fn source_profile_fixture(profile: &str) -> String {
    fs::read_to_string(
        fixtures()
            .join("security-analysis-profile")
            .join(profile)
            .join("repo/.ix/source-profile.yaml"),
    )
    .unwrap()
}

fn synthetic_registry() -> ModuleRoot {
    ModuleRoot::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/security-profile"))
        .expect("synthetic registry root")
}

fn clause_result(root: &ModuleRoot, key: &str, context: &Context) -> Result<Value, Error> {
    let (authority, set) = key.split_once('/').expect("fixture set authority");
    let (id, version) = set.split_once('@').expect("fixture set version");
    let set = ClauseSetRef {
        authority: ClauseSetAuthority::new(authority).expect("authority"),
        id: ClauseSetId::new(id).expect("set id"),
        version: ClauseSetVersion::new(version).expect("set version"),
    };
    evaluate(root, &[], &set, context, &mut Vec::new())
        .map(|report| serde_json::to_value(report).expect("binding report JSON"))
}

fn mappings_in(document: &str) -> Vec<(&str, &str)> {
    if let Some((_, table)) = document.split_once("\n## Mappings\n") {
        return table
            .lines()
            .take_while(|line| !line.starts_with("## "))
            .filter(|line| line.starts_with('|'))
            .skip(2)
            .map(|line| {
                let (set, clause) = line.trim_matches('|').split_once('|').expect("mapping row");
                assert!(!clause.contains('|'), "a mapping row has exactly two cells");
                (set.trim(), clause.trim())
            })
            .collect();
    }
    let section = |heading| {
        document
            .split_once(heading)
            .expect("scope exclusion section")
            .1
            .lines()
            .find(|line| !line.trim().is_empty())
            .expect("scope exclusion value")
            .trim_matches('`')
    };
    vec![(section("\n## Set\n"), section("\n## Clause\n"))]
}

fn artifact_mappings(directory: &Path) -> BTreeSet<(String, String)> {
    let mut rows = BTreeSet::new();
    for file in fs::read_dir(directory).expect("skill output directory") {
        let file = file.expect("skill output entry").path();
        if file.extension().is_some_and(|extension| extension == "md") {
            let contents = fs::read_to_string(file).expect("skill output document");
            rows.extend(
                mappings_in(&contents)
                    .into_iter()
                    .map(|(set, clause)| (set.to_owned(), clause.to_owned())),
            );
        }
    }
    rows
}

fn clause<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["clauses"]
        .as_array()
        .expect("binding report clauses")
        .iter()
        .find(|clause| clause["clauseId"] == id)
        .unwrap_or_else(|| panic!("missing clause {id}: {report}"))
}

#[trace("FR-171-AC-9", "FR-171-AC-12", "FR-171-AC-13")]
#[test]
fn selected_profile_fixtures_map_only_binding_clauses() {
    let root = synthetic_registry();
    for (fixture, profile, sets, expected_context) in [
        (
            "a",
            "web-app-baseline",
            &[NIST, OWASP][..],
            serde_json::json!({"baseline":"low","level":"1"}),
        ),
        (
            "b",
            "owasp-only",
            &[OWASP][..],
            serde_json::json!({"level":"1"}),
        ),
    ] {
        let selection =
            quoin_yaml::from_str(&source_profile_fixture(fixture)).expect("source selection");
        assert_eq!(selection["profile"], profile);
        assert_eq!(selection["context"], expected_context);
        let mut context = Context::new();
        for (name, value) in selection["context"].as_object().expect("profile context") {
            context
                .insert(name, value.as_str().expect("context dimension"))
                .expect("context value");
        }
        let reports: BTreeMap<_, _> = sets
            .iter()
            .map(|set| {
                (
                    *set,
                    clause_result(&root, set, &context).expect("selected set evaluates"),
                )
            })
            .collect();
        let output = fixtures()
            .join("security-analysis-profile")
            .join(fixture)
            .join("output");
        let mappings = artifact_mappings(&output.join("security"));
        let mapped_sets: BTreeSet<_> = mappings.iter().map(|(set, _)| set.as_str()).collect();
        assert_eq!(mapped_sets, sets.iter().copied().collect::<BTreeSet<_>>());
        for (set, id) in &mappings {
            assert_eq!(
                clause(&reports[set.as_str()], id)["outcome"],
                "binding",
                "{set}#{id}"
            );
        }
        if fixture == "a" {
            for (set, id) in [(NIST, "AC-3"), (OWASP, "V1.1.2")] {
                assert_eq!(clause(&reports[set], id)["outcome"], "not_binding");
            }
            let review = fs::read_to_string(output.join("reviews/2026-11-14-security-profile.md"))
                .expect("the recorded skill review");
            for (set, id, dimension) in [(NIST, "CP-9", "data_class"), (OWASP, "V1.1.3", "chapter")]
            {
                let decision = clause(&reports[set], id);
                assert_eq!(decision["outcome"], "unresolved");
                assert!(
                    decision["reasons"]
                        .as_array()
                        .expect("reasons")
                        .iter()
                        .any(|reason| reason["dimension"] == dimension)
                );
                assert!(review.lines().any(|row| row.starts_with("| FND-")
                    && row.contains(&format!("{set}#{id}"))
                    && row.contains(&format!("`{dimension}`"))));
            }
        }
    }
}

#[trace("FR-171-AC-10")]
#[test]
fn skill_reports_unavailable_sets_and_keeps_available_mappings() {
    let root = synthetic_registry();
    let context = Context::new();
    for key in ["licensed.invalid/soc2@1", "licensed.invalid/iso27001@1"] {
        assert!(matches!(
            clause_result(&root, key, &context),
            Err(Error::ClauseSetNotLoaded { .. })
        ));
    }
    let nist = clause_result(&root, NIST, &context).expect("NIST set evaluates");
    assert_eq!(clause(&nist, "PE-3")["outcome"], "binding");
    let output = fixtures().join("security-analysis/expected");
    let mappings = artifact_mappings(&output.join("spec/security"));
    assert!(mappings.contains(&(NIST.to_owned(), "PE-3".to_owned())));
    assert!(mappings.iter().all(|(key, _)| key == NIST || key == OWASP));
    let review = fs::read_to_string(
        output.join("reviews/26-11-13-security-analysis-example-session-gateway.md"),
    )
    .expect("the recorded skill review");
    assert!(review.lines().any(|row| row.starts_with("| FND-")
        && row.contains("SOC 2 and ISO/IEC 27001")
        && row.contains("not mapped, set not installed")));
}

fn skill_run_state_fixture() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/security-analysis-profile/skill-run-state.json");
    serde_json::from_slice(
        &std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
    )
    .unwrap()
}

#[trace("FR-171-AC-14", "TC-008")]
#[test]
fn live_fixture_skill_runs_preserve_selection_and_evaluated_context() {
    let state = skill_run_state_fixture();
    for profile in ["a", "b"] {
        let run = &state["fixtures"][profile];
        let selection_before = run["selection_before"].as_str().unwrap();
        let selection_after = run["selection_after"].as_str().unwrap();
        let context_before = &run["context_before"];
        let context_after = &run["context_after"];
        assert_eq!(selection_before, source_profile_fixture(profile));
        assert_eq!(
            selection_after, selection_before,
            "fixture {profile} selection changed during skill run"
        );
        assert_eq!(
            context_after, context_before,
            "fixture {profile} evaluated context changed during skill run"
        );
        assert_eq!(run["runner"], "codex exec");
        if profile == "a" {
            assert_eq!(context_before["baseline"], "low");
            assert_eq!(context_before["level"], "1");
        } else {
            assert_eq!(context_before["level"], "1");
        }
    }
}

#[trace("FR-171-AC-11", "TC-011")]
#[test]
fn no_profile_instruction_stops_before_mapping_and_does_not_claim_defaults_are_installed() {
    let skill = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../skills/spec-security-analysis/SKILL.md"
    ))
    .unwrap();
    for required in [
        "stop before mapping",
        "report that no profile is selected and that the repository must supply that selection file",
        "`web-app-baseline`, `data-platform-baseline`, and `minimal`",
        "do not imply they are currently shipped or selectable",
        "never default to all sources",
        "Do not write or change `.ix/source-profile.yaml`",
    ] {
        assert!(skill.contains(required), "skill misses {required}");
    }
    // FR-171-AC-11: a missing profile is reported, never asked or prompted for.
    let lowered = skill.to_lowercase();
    for forbidden in [
        "ask the user",
        "asks the user",
        "ask for the selection file",
        "asks for the selection file",
        "prompt the user",
        "prompt a user for",
    ] {
        assert!(
            !lowered.contains(forbidden),
            "skill tells the agent to {forbidden} instead of reporting a missing profile"
        );
    }
}

#[trace("FR-171-AC-15", "TC-012")]
#[test]
fn skill_specifies_unresolved_unavailable_immutability_and_fail_closed_behavior() {
    let skill = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../skills/spec-security-analysis/SKILL.md"
    ))
    .unwrap();
    for required in [
        "name the missing context dimension in a SpecReview",
        "author no control/exclusion for that clause",
        "report `not mapped, set not installed`",
        "continue mapping other evaluated sets",
        "Do not write or change `.ix/source-profile.yaml` or any `context` value",
        "If evaluation exits nonzero, emits no document, or emits a document that fails schema validation",
        "stop without mapping or authoring controls/exclusions",
    ] {
        assert!(skill.contains(required), "skill misses {required}");
    }
}
