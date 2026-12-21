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

use std::path::PathBuf;

use ix_trace_rs::trace;
use serde_json::Value;

fn source_profile_fixture(profile: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/security-analysis-profile")
            .join(profile)
            .join("repo/.ix/source-profile.yaml"),
    )
    .unwrap()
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
