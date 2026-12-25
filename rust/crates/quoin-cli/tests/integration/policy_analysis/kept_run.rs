// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The kept analyzer run of the wind command policy: how it is made, and the
//! check that it is a run of the policy texts beside it.
//!
//! Making it needs the real programs and is not part of the default suite; see
//! `make policy-analysis-wind-record`. The check needs none of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::access::Wind;
use super::{copy_tree, fixtures, stderr};

const ENGINEERING_ASSURANCE: &str = "0.20.0";
const CEDAR: &str = "4.14.1";
const CVC5: &str = "1.3.1";

const RECORD: &str = "results/run.json";
const BEFORE: &str = "facility/policies/turbine.cedar";
const AFTER: &str = "facility/policies/widened.cedar";
const SCHEMA: &str = "facility/policies/turbine.cedarschema";
const RESULTS: [&str; 4] = [
    "read-only.json",
    "widened.json",
    "unchanged.json",
    "change.json",
];

fn kept() -> PathBuf {
    fixtures().join("../policy-access")
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json_file(path: &Path) -> Value {
    serde_json::from_slice(&read(path)).expect("JSON")
}

fn sha256(path: &Path) -> String {
    format!("{:x}", Sha256::digest(read(path)))
}

/// The record of a run of the files below `root`.
fn record_of(root: &Path) -> Value {
    let file = |path| json!({ "path": path, "sha256": sha256(&root.join(path)) });
    let results: Map<String, Value> = RESULTS
        .iter()
        .map(|name| {
            let digest = sha256(&root.join("results").join(name));
            ((*name).to_owned(), Value::String(digest))
        })
        .collect();
    json!({
        "engineering_assurance": ENGINEERING_ASSURANCE,
        "cedar": CEDAR,
        "cvc5": CVC5,
        "policy_before": file(BEFORE),
        "policy_after": file(AFTER),
        "schema": file(SCHEMA),
        "results": results,
    })
}

/// Whether the kept run below `root` is a run of the files below `root` by the
/// named programs. The error names what differs.
fn check(root: &Path) -> Result<(), String> {
    let record = json_file(&root.join(RECORD));
    for name in RESULTS {
        let result = json_file(&root.join("results").join(name));
        for (field, version) in [("cedar_version", CEDAR), ("cvc5_version", CVC5)] {
            if result[field] != version {
                return Err(format!("{name} {field}"));
            }
        }
    }
    let expected = record_of(root);
    for field in [
        "engineering_assurance",
        "cedar",
        "cvc5",
        "policy_before",
        "policy_after",
        "schema",
        "results",
    ] {
        if record[field] != expected[field] {
            return Err(field.to_owned());
        }
    }
    Ok(())
}

#[trace("FR-275-AC-25")]
#[test]
fn the_kept_run_is_a_run_of_these_policies() {
    assert_eq!(check(&kept()), Ok(()));
}

type Change = fn(&Path);

fn edit_record(root: &Path, change: impl Fn(&mut Value)) {
    let mut record = json_file(&root.join(RECORD));
    change(&mut record);
    fs::write(root.join(RECORD), record.to_string()).expect("the record");
}

fn append(root: &Path, path: &str) {
    let mut bytes = read(&root.join(path));
    bytes.push(b'\n');
    fs::write(root.join(path), bytes).expect("fixture file");
}

fn exchange(root: &Path, one: &str, other: &str) {
    let (first, second) = (read(&root.join(one)), read(&root.join(other)));
    fs::write(root.join(one), second).expect("fixture file");
    fs::write(root.join(other), first).expect("fixture file");
}

#[trace("FR-275-AC-25")]
#[test]
fn a_kept_run_of_other_files_or_tools_is_refused() {
    let cases: [(&str, Change); 9] = [
        ("policy_before", |root| append(root, BEFORE)),
        ("policy_after", |root| append(root, AFTER)),
        ("schema", |root| append(root, SCHEMA)),
        ("policy_before", |root| exchange(root, BEFORE, AFTER)),
        ("policy_before", |root| {
            edit_record(root, |record| {
                let before = record["policy_before"]["sha256"].take();
                let after = record["policy_after"]["sha256"].take();
                record["policy_before"]["sha256"] = after;
                record["policy_after"]["sha256"] = before;
            });
        }),
        // The result of another policy text in the place of the widened one.
        ("results", |root| {
            fs::copy(
                root.join("results/read-only.json"),
                root.join("results/widened.json"),
            )
            .expect("another result");
        }),
        ("engineering_assurance", |root| {
            edit_record(root, |record| {
                record
                    .as_object_mut()
                    .expect("a record")
                    .remove("engineering_assurance");
            });
        }),
        ("cvc5", |root| {
            edit_record(root, |record| record["cvc5"] = json!("1.4.2"));
        }),
        ("widened.json cedar_version", |root| {
            let path = root.join("results/widened.json");
            let mut result = json_file(&path);
            result["cedar_version"] = json!("4.16.0");
            fs::write(path, result.to_string()).expect("a result");
        }),
    ];
    for (differs, change) in cases {
        let scratch = tempfile::tempdir().expect("scratch directory");
        copy_tree(&kept(), scratch.path());
        change(scratch.path());
        assert_eq!(check(scratch.path()), Err(differs.to_owned()));
    }
}

fn program(variable: &str) -> String {
    std::env::var(variable).expect(variable)
}

fn git(repository: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(repository)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.com",
        ])
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "{}", stderr(&output));
}

fn release(repository: &Path, tag: &str) {
    git(repository, &["add", "--all"]);
    git(repository, &["commit", "--quiet", "--message", tag]);
    git(repository, &["tag", tag]);
}

#[trace("FR-275-AC-25")]
#[test]
#[ignore = "writes the fixture with the real programs; run `make policy-analysis-wind-record`"]
fn record_the_wind_run() {
    let analyzer = program("QUOIN_TEST_ENGINEERING_ASSURANCE");
    let version = Command::new(&analyzer)
        .arg("--version")
        .output()
        .expect("the analyzer runs");
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        format!("engineering-assurance {ENGINEERING_ASSURANCE}")
    );

    let kept = kept();
    let scratch = tempfile::tempdir().expect("scratch directory");
    let repository = scratch.path().join("facility");
    copy_tree(&kept.join("facility"), &repository);
    git(&repository, &["init", "--quiet"]);
    release(&repository, "release-1");
    append(&repository, "spec/T7.md");
    release(&repository, "release-2");
    fs::copy(kept.join(AFTER), repository.join("policies/turbine.cedar")).expect("wider policy");
    release(&repository, "release-3");

    let wind = Wind::unrecorded();
    let questions = wind.path("facility/questions");
    copy_tree(&questions, &repository.join("questions"));
    fs::copy(kept.join(AFTER), wind.path(BEFORE)).expect("wider policy");
    wind.generate();
    copy_tree(&questions, &repository.join("questions-widened"));
    for (set, policy) in [("questions", BEFORE), ("questions-widened", AFTER)] {
        let inputs = repository.join(set).join("inputs");
        assert_eq!(
            read(&inputs.join("application.cedar")),
            read(&kept.join(policy))
        );
        assert_eq!(
            read(&inputs.join("schema.cedarschema")),
            read(&kept.join(SCHEMA))
        );
    }

    let impact = |from, to| {
        vec![
            "--change-impact",
            "--repository",
            ".",
            "--from",
            from,
            "--to",
            to,
        ]
    };
    let runs = [
        ("questions", Vec::new()),
        ("questions-widened", Vec::new()),
        ("questions", impact("release-1", "release-2")),
        ("questions", impact("release-2", "release-3")),
    ];
    for (name, (set, extra)) in RESULTS.iter().zip(runs) {
        let output = Command::new(&analyzer)
            .current_dir(&repository)
            .args(["cedar-analysis", "--questions"])
            .arg(format!("{set}/question-set.json"))
            .arg("--result")
            .arg(scratch.path().join(name))
            .args(["--cedar", &program("QUOIN_TEST_CEDAR")])
            .args(["--cedar-version", CEDAR])
            .args(["--cvc5", &program("QUOIN_TEST_CVC5")])
            .args(["--cvc5-version", CVC5])
            .args(extra)
            .output()
            .expect("the analyzer runs");
        assert!(
            scratch.path().join(name).is_file(),
            "{name}: {}",
            stderr(&output)
        );
    }

    // The fixture changes only after all four runs have answered.
    for name in RESULTS {
        fs::copy(scratch.path().join(name), kept.join("results").join(name)).expect("a result");
    }
    let record = serde_json::to_string_pretty(&record_of(&kept)).expect("the record");
    fs::write(kept.join(RECORD), format!("{record}\n")).expect("the record");
    assert_eq!(check(&kept), Ok(()));
}
