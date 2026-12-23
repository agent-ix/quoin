// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What an older version does to `bindings.json`, and a form of the file that this
//! version does not know (FR-030-AC-69, AC-70).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;
use crate::tc_2543_failed_last::{record, source};

const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const UNTAGGED: &str = "#[test]\nfn works() {}\n";
const PASS: &[(&str, &str)] = &[("works", "pass")];

fn bindings(fixture: &Fixture) -> Value {
    let path = fixture.repo.path().join("spec/evidence/bindings.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write_bindings(fixture: &Fixture, stored: &Value) {
    let path = fixture.repo.path().join("spec/evidence/bindings.json");
    fs::write(path, serde_json::to_vec_pretty(stored).unwrap()).unwrap();
}

/// v0.53.0 rewrites `bindings.json` without the `origins` and `files` of every suite.
#[trace("FR-030-AC-69")]
#[test]
fn a_withdrawn_test_stays_withdrawn_after_an_older_version_writes() {
    let fixture = Fixture::new();
    source(&fixture, TAGGED);
    record(&fixture, "SUITE-1", 1, PASS);
    record(&fixture, "SUITE-2", 2, PASS);
    source(&fixture, UNTAGGED);

    let mut stored = bindings(&fixture);
    for binding in stored["bindings"].as_array_mut().unwrap() {
        let binding = binding.as_object_mut().unwrap();
        binding.remove("origins");
        binding.remove("files");
    }
    write_bindings(&fixture, &stored);
    record(&fixture, "SUITE-2", 3, PASS);
    record(&fixture, "SUITE-1", 4, PASS);

    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(1), "{text}");
    assert!(
        text.contains("is withdrawn: the test no longer carries"),
        "{text}"
    );
    assert_eq!(fixture.json()["healthy"], json!([]), "{text}");
}

/// `gc` keeps the run that says the test carried the tag.
#[trace("FR-030-AC-69")]
#[test]
fn a_withdrawn_test_stays_withdrawn_after_gc_and_an_older_version() {
    let fixture = Fixture::new();
    source(&fixture, TAGGED);
    record(&fixture, "SUITE-1", 1, PASS);
    record(&fixture, "SUITE-2", 2, PASS);
    source(&fixture, UNTAGGED);
    record(&fixture, "SUITE-1", 3, PASS);
    record(&fixture, "SUITE-2", 4, PASS);
    let output = fixture.quoin(&["evidence", "gc"]);
    assert!(output.status.success(), "{output:?}");

    let mut stored = bindings(&fixture);
    for binding in stored["bindings"].as_array_mut().unwrap() {
        let binding = binding.as_object_mut().unwrap();
        binding.remove("origins");
        binding.remove("files");
    }
    write_bindings(&fixture, &stored);
    record(&fixture, "SUITE-3", 5, PASS);
    record(&fixture, "SUITE-1", 6, PASS);
    record(&fixture, "SUITE-2", 7, PASS);

    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(1), "{text}");
    assert_eq!(fixture.json()["healthy"], json!([]), "{text}");
}

#[trace("FR-030-AC-70")]
#[test]
fn a_bindings_file_of_an_unknown_form_is_refused_by_name_and_kept() {
    let fixture = Fixture::new();
    source(&fixture, TAGGED);
    record(&fixture, "SUITE-1", 1, PASS);
    let stored = bindings(&fixture);
    let mut newer = stored.clone();
    newer["schemaVersion"] = json!(2);
    let mut unknown = stored.clone();
    unknown["bindings"][0]["provenance"] = json!("x");
    let path = fixture.repo.path().join("spec/evidence/bindings.json");

    let mut inside = stored.clone();
    inside["bindings"][0]["lineage"] = json!({"zzz": 1});
    let refused = [
        (newer, "schemaVersion 2"),
        (unknown, "`provenance`"),
        (inside, "`lineage.zzz`"),
    ];

    for (changed, named) in refused {
        write_bindings(&fixture, &changed);
        let before = fs::read(&path).unwrap();
        let output = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
        assert!(!output.status.success(), "{output:?}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains(named), "{said}");
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    let mut older = stored;
    older["bindings"][0]["commit"] = json!("c".repeat(40));
    write_bindings(&fixture, &older);
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(0), "{text}");
}
