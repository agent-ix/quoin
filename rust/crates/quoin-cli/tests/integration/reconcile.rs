// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin reconcile` over data, behaviour and matrices (FR-301 to FR-303).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::{fs, path::Path, process::Command};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use tempfile::TempDir;

struct Run {
    exit: i32,
    report: Value,
    stderr: String,
}

fn write(directory: &Path, name: &str, lines: &[Value]) {
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    fs::write(directory.join(name), text.join("\n")).expect("write fixture");
}

fn reconcile(directory: &Path, request: &Value) -> Run {
    write(directory, "request.json", std::slice::from_ref(request));
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["reconcile", "--json", "--request"])
        .arg(directory.join("request.json"))
        .output()
        .expect("run quoin");
    Run {
        exit: output.status.code().expect("exit status"),
        report: serde_json::from_slice(&output.stdout).unwrap_or(Value::Null),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// `kind source key field` of each difference, `-` for an absent part.
fn named(run: &Run) -> Vec<String> {
    run.report["differences"]
        .as_array()
        .expect("differences")
        .iter()
        .map(|difference| {
            ["kind", "source", "key", "field"]
                .map(|part| difference[part].as_str().unwrap_or("-").to_owned())
                .join(" ")
        })
        .collect()
}

/// One explanation by id for each difference of `run`.
fn explain_all(directory: &Path, run: &Run) {
    let lines: Vec<Value> = run.report["differences"]
        .as_array()
        .expect("differences")
        .iter()
        .map(|difference| {
            json!({"difference": difference["id"], "reason": "agreed", "recorded_by": "owner"})
        })
        .collect();
    write(directory, "explanations.jsonl", &lines);
}

/// Three old customer systems merged into one.
fn merger() -> (TempDir, Value) {
    let directory = TempDir::new().expect("temp dir");
    let path = directory.path();
    write(
        path,
        "a.jsonl",
        &[
            json!({"id": "1", "name": "Ada", "limit": 10, "fax": "x"}),
            json!({"id": "2", "name": "Bo", "limit": 20, "fax": "y"}),
        ],
    );
    write(
        path,
        "b.jsonl",
        &[json!({"no": 7, "full_name": "Cy", "limit": 30})],
    );
    write(
        path,
        "c.jsonl",
        &[json!({"id": "9", "name": "Di", "limit": 40})],
    );
    write(path, "b-map.jsonl", &[json!({"from": 7, "to": "3"})]);
    write(path, "c-map.jsonl", &[json!({"from": "9", "to": "4"})]);
    write(
        path,
        "target.jsonl",
        &[
            json!({"limit": 40, "name": "Di", "cid": "4"}),
            json!({"cid": "3", "name": "Cy", "limit": 30}),
            json!({"cid": "2", "name": "Bo", "limit": 20}),
            json!({"cid": "1", "name": "Ada", "limit": 10}),
        ],
    );
    let request = json!({
        "stage": "load",
        "explanations": [],
        "data": {
            "sources": [
                {"name": "a", "files": ["a.jsonl"], "key": ["id"],
                 "drop": {"fax": "no fax in the new system"}},
                {"name": "b", "files": ["b.jsonl"], "key": ["no"], "crosswalk": "b-map.jsonl",
                 "fields": {"full_name": "name", "limit": "limit"}},
                {"name": "c", "files": ["c.jsonl"], "key": ["id"], "crosswalk": "c-map.jsonl"}
            ],
            "target": {"files": ["target.jsonl"], "key": ["cid"]}
        }
    });
    (directory, request)
}

/// Lose `Bo`, change `Cy`, give the id of `Ada` to source `c` and add a row.
fn plant_faults(path: &Path) {
    write(path, "c-map.jsonl", &[json!({"from": "9", "to": "1"})]);
    write(
        path,
        "target.jsonl",
        &[
            json!({"cid": "1", "name": "Ada", "limit": 10}),
            json!({"cid": "3", "name": "Cy", "limit": 31}),
            json!({"cid": "8", "name": "Late", "limit": 1}),
        ],
    );
}

#[trace("FR-301-AC-3")]
#[test]
fn equal_data_passes_with_equal_digests_and_coverage() {
    let (directory, request) = merger();
    let run = reconcile(directory.path(), &request);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    assert_eq!(run.report["verdict"], "pass");
    let summary = &run.report["summary"];
    assert_eq!(summary["mapped_digest"], summary["target_digest"]);
    assert_eq!(summary["target_records"], 4);
    let a = &summary["sources"][0];
    assert_eq!(
        (a["records"].clone(), a["matched"].clone()),
        (json!(2), json!(2))
    );
    assert_eq!(a["mapped_fields"], json!(["id", "limit", "name"]));
    assert_eq!(a["dropped_fields"], json!(["fax"]));
}

#[trace("FR-301-AC-1", "FR-301-AC-2")]
#[test]
fn a_merger_names_planted_faults_until_each_is_explained() {
    let (directory, mut request) = merger();
    let path = directory.path();
    plant_faults(path);
    let run = reconcile(path, &request);
    assert_eq!(run.exit, 1, "{}", run.stderr);
    assert_eq!(
        named(&run),
        [
            "lost a 2 -",
            "added - 8 -",
            "changed b 3 limit",
            "changed c 1 limit",
            "changed c 1 name",
            "duplicate - 1 -",
        ]
    );

    explain_all(path, &run);
    request["explanations"] = json!(["explanations.jsonl"]);
    let explained = reconcile(path, &request);
    assert_eq!(explained.exit, 0, "{}", explained.stderr);

    // A later write changes a value that was explained.
    write(
        path,
        "target.jsonl",
        &[
            json!({"cid": "1", "name": "Ada", "limit": 10}),
            json!({"cid": "3", "name": "Cy", "limit": 99}),
            json!({"cid": "8", "name": "Late", "limit": 1}),
        ],
    );
    let later = reconcile(path, &request);
    assert_eq!(later.exit, 1);
    assert_eq!(later.report["unexplained"], 1);

    // A selector covers its counted differences and no other number.
    let selector = json!({"kind": "changed", "source": "c", "count": 2,
        "reason": "same customer in two systems", "recorded_by": "owner"});
    write(path, "explanations.jsonl", std::slice::from_ref(&selector));
    assert_eq!(reconcile(path, &request).report["unexplained"], 4);
    let mut miscounted = selector;
    miscounted["count"] = json!(1);
    write(path, "explanations.jsonl", &[miscounted]);
    let run = reconcile(path, &request);
    assert_eq!(run.report["unexplained"], 6);
    assert_eq!(run.report["unused_explanations"][0]["found"], 2);
}

#[trace("FR-301-AC-4")]
#[test]
fn records_and_fields_outside_the_mapping_are_named() {
    let (directory, request) = merger();
    let path = directory.path();
    write(path, "b-map.jsonl", &[]);
    write(
        path,
        "b.jsonl",
        &[json!({"no": 7, "full_name": "Cy", "vat": "z"})],
    );
    write(
        path,
        "target.jsonl",
        &[
            json!({"cid": "1", "name": "Ada", "limit": 10, "score": 5}),
            json!({"cid": "2", "name": "Bo", "limit": 20}),
            json!({"cid": "4", "name": "Di", "limit": 40}),
        ],
    );
    let run = reconcile(path, &request);
    assert_eq!(run.exit, 1, "{}", run.stderr);
    assert_eq!(
        named(&run),
        ["unmapped - - score", "unmapped b - vat", "unmapped b 7 -"]
    );
}

#[trace("FR-301-AC-3")]
#[test]
fn a_null_is_the_same_as_an_absent_field() {
    let (directory, request) = merger();
    let path = directory.path();
    write(
        path,
        "c.jsonl",
        &[json!({"id": "9", "name": "Di", "limit": null})],
    );
    write(
        path,
        "target.jsonl",
        &[
            json!({"cid": "1", "name": "Ada", "limit": 10}),
            json!({"cid": "2", "name": "Bo", "limit": 20}),
            json!({"cid": "3", "name": "Cy", "limit": 30}),
            json!({"cid": "4", "name": "Di"}),
        ],
    );
    let run = reconcile(path, &request);
    assert_eq!(run.exit, 0, "{}", run.stderr);
}

#[trace("FR-301-AC-6")]
#[test]
fn numbers_are_compared_as_written() {
    let directory = TempDir::new().expect("temp dir");
    let path = directory.path();
    fs::write(
        path.join("old.jsonl"),
        r#"{"id":"1","big":9007199254740993,"amount":1.50}"#,
    )
    .expect("write");
    fs::write(
        path.join("new.jsonl"),
        r#"{"id":"1","big":9007199254740992,"amount":1.5}"#,
    )
    .expect("write");
    let run = reconcile(
        path,
        &json!({"stage": "s", "data": {
            "sources": [{"name": "old", "files": ["old.jsonl"], "key": ["id"]}],
            "target": {"files": ["new.jsonl"], "key": ["id"]}}}),
    );
    assert_eq!(named(&run), ["changed old 1 amount", "changed old 1 big"]);
}

#[trace("FR-301-AC-5")]
#[test]
fn inputs_that_cannot_be_read_in_full_are_refused() {
    let (directory, request) = merger();
    let path = directory.path();
    let refused = |file: &str, content: &str, expected: &str| {
        let before = fs::read(path.join(file)).expect("fixture");
        fs::write(path.join(file), content).expect("write");
        let run = reconcile(path, &request);
        assert_eq!(run.exit, 2, "{content}: {}", run.stderr);
        assert!(run.stderr.contains(expected), "{}", run.stderr);
        fs::write(path.join(file), before).expect("restore");
    };
    refused("a.jsonl", "{\"id\":\"1\"}\n{\"id\":", "a.jsonl:2");
    refused(
        "a.jsonl",
        r#"{"id":"1","n":{"x":1,"x":2}}"#,
        "`x` is given twice",
    );
    refused("a.jsonl", r#"{"name":"Ada"}"#, "key field `id`");
    refused(
        "b-map.jsonl",
        "{\"from\":7,\"to\":\"3\"}\n{\"from\":7,\"to\":\"5\"}",
        "the key `7` is given twice",
    );
    fs::remove_file(path.join("c.jsonl")).expect("remove");
    let missing = reconcile(path, &request);
    assert_eq!(missing.exit, 2);
    assert!(missing.stderr.contains("c.jsonl"), "{}", missing.stderr);

    let mut two_modes = request.clone();
    two_modes["matrix"] = json!({"old": "a", "new": "b"});
    assert_eq!(reconcile(path, &two_modes).exit, 3);
    let mut unknown = request.clone();
    unknown["strict"] = json!(true);
    assert_eq!(reconcile(path, &unknown).exit, 3);
}

#[cfg(unix)]
mod replay {
    use super::*;

    fn case(id: &str, stdin: &str) -> Value {
        json!({"id": id, "args": ["out.txt"], "stdin": stdin,
            "expect": {"exit": 0, "stdout": stdin, "files": {"out.txt": stdin}}})
    }

    fn request(new: &Value) -> Value {
        json!({"stage": "port", "replay": {"corpus": "corpus.jsonl", "new": new}})
    }

    #[trace("FR-302-AC-1")]
    #[test]
    fn a_recorded_corpus_names_each_changed_output() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        write(
            path,
            "corpus.jsonl",
            &[case("one", "abc"), case("two", "XY")],
        );
        let same = reconcile(path, &request(&json!({"program": "tee"})));
        assert_eq!(same.exit, 0, "{}", same.stderr);
        assert_eq!(same.report["summary"]["cases"], 2);
        assert_eq!(same.report["summary"]["stderr_not_compared"], 2);

        // Upper-cases standard output and writes no file.
        let changed = reconcile(
            path,
            &request(&json!({"program": "tr", "args": ["a-z", "A-Z"]})),
        );
        assert_eq!(changed.exit, 1, "{}", changed.stderr);
        let named = named(&changed);
        for expected in [
            "changed - one stdout",
            "changed - one file:out.txt",
            "changed - one exit",
            "changed - two file:out.txt",
        ] {
            assert!(
                named.contains(&expected.to_owned()),
                "{expected}: {named:?}"
            );
        }
    }

    #[trace("FR-302-AC-2")]
    #[test]
    fn old_and_new_run_on_the_same_inputs() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        write(
            path,
            "corpus.jsonl",
            &[json!({"id": "one", "args": ["in.txt"], "files": {"in.txt": "a\n"}})],
        );
        let mut both = request(&json!({"program": "cat", "args": ["-n"]}));
        both["replay"]["old"] = json!({"program": "cat"});
        let run = reconcile(path, &both);
        assert_eq!(run.exit, 1, "{}", run.stderr);
        assert_eq!(named(&run), ["changed - one stdout"]);
        assert_eq!(run.report["differences"][0]["old"], "a\n");

        explain_all(path, &run);
        both["explanations"] = json!(["explanations.jsonl"]);
        assert_eq!(reconcile(path, &both).exit, 0);
    }

    #[trace("FR-302-AC-3")]
    #[test]
    fn a_corpus_that_cannot_be_replayed_is_refused() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        let tee = json!({"program": "tee"});
        let refused = |cases: &[Value], request: &Value, exit: i32, expected: &str| {
            write(path, "corpus.jsonl", cases);
            let run = reconcile(path, request);
            assert_eq!(run.exit, exit, "{}", run.stderr);
            assert!(run.stderr.contains(expected), "{}", run.stderr);
        };
        let one = case("one", "a");
        refused(
            &[one.clone(), one.clone()],
            &request(&tee),
            2,
            "`one` is given twice",
        );
        refused(&[], &request(&tee), 2, "no case");
        let absent = json!({"program": "./absent"});
        refused(
            std::slice::from_ref(&one),
            &request(&absent),
            2,
            "case `one`",
        );
        let mut both = request(&tee);
        both["replay"]["old"] = tee.clone();
        refused(&[one], &both, 3, "case `one`");
        let mut hung = request(&tee);
        hung["replay"]["old"] = json!({"program": "sleep"});
        hung["replay"]["timeout_seconds"] = json!(1);
        let slow = json!({"id": "slow", "args": ["30"]});
        refused(&[slow], &hung, 2, "old program reached the time limit");
    }

    #[trace("FR-302-AC-4")]
    #[test]
    fn a_run_over_the_time_limit_is_named() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        write(
            path,
            "corpus.jsonl",
            &[json!({"id": "slow", "args": ["30"], "expect": {"exit": 0, "stdout": ""}})],
        );
        let mut slow = request(&json!({"program": "sleep"}));
        slow["replay"]["timeout_seconds"] = json!(1);
        let run = reconcile(path, &slow);
        assert_eq!(run.exit, 1, "{}", run.stderr);
        assert_eq!(run.report["differences"][0]["new"], "timeout");
    }
}

fn binder(name: &str, ignored: bool) -> Value {
    json!({"path": "tests/a.rs", "line": 1, "column": 1, "qualified_name": name,
        "kind": "test", "ignored": ignored})
}

fn requirement(id: &str, symbol: Option<&str>, tests: &[Value]) -> Value {
    let marks: Vec<Value> = symbol
        .into_iter()
        .map(|symbol| json!({"path": "src/a", "symbol": symbol, "trace_id": id, "form": "mark"}))
        .collect();
    json!({"id": id, "implements": marks, "criteria": [{
        "id": format!("{id}-AC-1"), "static_status": "covered", "binders": tests,
        "evidence_status": "bound",
        "evidence_detail": {"findings": [], "bindings": [], "unevaluated": []}
    }]})
}

fn matrices(old: &[Value], new: &[Value]) -> (TempDir, Value) {
    let directory = TempDir::new().expect("temp dir");
    write(
        directory.path(),
        "old.json",
        &[json!({"requirements": old})],
    );
    write(
        directory.path(),
        "new.json",
        &[json!({"requirements": new})],
    );
    let request = json!({"stage": "port", "matrix": {"old": "old.json", "new": "new.json"}});
    (directory, request)
}

#[trace("FR-303-AC-1")]
#[test]
fn each_lost_code_and_test_trace_is_named() {
    let test = [binder("t", false)];
    let (directory, request) = matrices(
        &[
            requirement("FR-001", Some("run"), &test),
            requirement("FR-002", None, &test),
            requirement("FR-003", None, &test),
            requirement("FR-004", Some("gone"), &test),
        ],
        &[
            requirement("FR-001", None, &test),
            requirement("FR-002", None, &[]),
            requirement("FR-003", None, &[binder("t", true)]),
        ],
    );
    let run = reconcile(directory.path(), &request);
    assert_eq!(run.exit, 1, "{}", run.stderr);
    assert_eq!(
        named(&run),
        [
            "lost - FR-001 code",
            "lost - FR-002 test FR-002-AC-1",
            "lost - FR-003 test FR-003-AC-1",
            "lost - FR-004 code",
            "lost - FR-004 test FR-004-AC-1",
        ]
    );
}

#[trace("FR-303-AC-2")]
#[test]
fn moved_traces_pass_and_a_retired_requirement_can_be_explained() {
    let (directory, mut request) = matrices(
        &[
            requirement("FR-001", Some("run"), &[binder("old", false)]),
            requirement("FR-002", Some("x"), &[]),
        ],
        &[requirement(
            "FR-001",
            Some("Run::run"),
            &[binder("new", false)],
        )],
    );
    let path = directory.path();
    write(
        path,
        "explanations.jsonl",
        &[json!({"kind": "lost", "key": "FR-002", "count": 1,
            "reason": "retired", "recorded_by": "owner"})],
    );
    assert_eq!(reconcile(path, &request).exit, 1);
    request["explanations"] = json!(["explanations.jsonl"]);
    let run = reconcile(path, &request);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    assert_eq!(
        run.report["differences"][0]["explanation"]["reason"],
        "retired"
    );
}

#[trace("FR-303-AC-3")]
#[test]
fn a_matrix_that_is_not_read_in_full_is_refused() {
    let one = requirement("FR-001", None, &[]);
    for (old, expected) in [
        (vec![one.clone(), one.clone()], "given twice"),
        (vec![], "no requirement"),
        (
            vec![json!({"id": "FR-001", "criteria": [], "more": 1})],
            "more",
        ),
    ] {
        let (directory, request) = matrices(&old, std::slice::from_ref(&one));
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 2, "{}", run.stderr);
        assert!(run.stderr.contains(expected), "{}", run.stderr);
    }
}
