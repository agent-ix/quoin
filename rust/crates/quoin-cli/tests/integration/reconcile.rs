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
                 "fields": {"full_name": "name", "limit": "limit"},
                 "drop": {"no": "replaced by cid"}},
                {"name": "c", "files": ["c.jsonl"], "key": ["id"], "crosswalk": "c-map.jsonl",
                 "drop": {"id": "replaced by cid"}}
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
    assert_eq!(
        a["dropped_fields"],
        json!({"fax": "no fax in the new system"})
    );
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
    let uncovered = reconcile(path, &request);
    assert_eq!(uncovered.report["unexplained"], 6);
    let mut covering = selector.clone();
    covering["covers"] = uncovered.report["unused_explanations"][0]["covers"].clone();
    write(path, "explanations.jsonl", std::slice::from_ref(&covering));
    assert_eq!(reconcile(path, &request).report["unexplained"], 4);
    let mut miscounted = covering;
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

/// One old and one new record set of one source.
fn pair(old: &str, new: &str, source: Value, target: Value) -> (TempDir, Value) {
    let directory = TempDir::new().expect("temp dir");
    fs::write(directory.path().join("old.jsonl"), old).expect("write");
    fs::write(directory.path().join("new.jsonl"), new).expect("write");
    let mut source = source;
    source["name"] = json!("old");
    source["files"] = json!(["old.jsonl"]);
    let mut target = target;
    target["files"] = json!(["new.jsonl"]);
    let request = json!({"stage": "s", "data": {"sources": [source], "target": target}});
    (directory, request)
}

#[trace("FR-301-AC-7")]
#[test]
fn a_target_drop_cannot_hide_a_mapped_value() {
    for (reason, fields) in [
        ("", Value::Null),
        ("gone", Value::Null),
        ("gone", json!({"limit": "limit"})),
    ] {
        let (directory, request) = pair(
            r#"{"id":"1","limit":10}"#,
            r#"{"id":"1","limit":999}"#,
            json!({"key": ["id"], "fields": fields}),
            json!({"key": ["id"], "drop": {"limit": reason}}),
        );
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 3, "{reason} {fields}: {}", run.stderr);
    }
}

#[trace("FR-301-AC-7")]
#[test]
fn a_target_drop_of_a_field_no_source_has_needs_a_reason() {
    for reason in ["", "  "] {
        let (directory, request) = pair(
            r#"{"id":"1"}"#,
            r#"{"id":"1","score":2}"#,
            json!({"key": ["id"]}),
            json!({"key": ["id"], "drop": {"score": reason}}),
        );
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 3, "{}", run.stderr);
        assert!(run.stderr.contains("without a reason"), "{}", run.stderr);
    }
}

#[trace("FR-301-AC-11")]
#[test]
fn a_key_column_that_the_crosswalk_fills_is_compared_with_the_mapped_field() {
    for (old, fields, expected) in [
        (r#"{"id":5,"tenant":"acme"}"#, Value::Null, vec![]),
        (r#"{"id":5,"tenant":null}"#, Value::Null, vec!["tenant"]),
        (r#"{"id":5,"tenant":"other"}"#, Value::Null, vec!["tenant"]),
        (
            r#"{"id":5}"#,
            json!({"id": "id", "tenant": "tenant"}),
            vec!["tenant"],
        ),
        (r#"{"id":4,"tenant":"acme"}"#, Value::Null, vec!["id"]),
    ] {
        let (directory, request) = pair(
            old,
            r#"{"tenant":"acme","id":5}"#,
            json!({"key": ["id"], "fields": fields, "crosswalk": "map.jsonl"}),
            json!({"key": ["tenant", "id"]}),
        );
        let to = r#"["acme",5]"#;
        let from = if old.contains(r#""id":4"#) { "4" } else { "5" };
        write(
            directory.path(),
            "map.jsonl",
            &[json!({"from": from, "to": to})],
        );
        let run = reconcile(directory.path(), &request);
        let changed: Vec<String> = expected
            .iter()
            .map(|field| format!("changed old {to} {field}"))
            .collect();
        assert_eq!(named(&run), changed, "{old}: {}", run.stderr);
        assert_eq!(run.exit, i32::from(!changed.is_empty()), "{old}");
        let summary = &run.report["summary"];
        assert_eq!(
            summary["mapped_digest"] == summary["target_digest"],
            changed.is_empty(),
            "{old}"
        );
    }
}

#[trace("FR-301-AC-12")]
#[test]
fn keys_listed_in_another_order_without_a_crosswalk_are_refused() {
    for fields in [Value::Null, json!({}), json!({"a": "a", "b": "b"})] {
        let (directory, request) = pair(
            r#"{"a":1,"b":2}"#,
            r#"{"a":2,"b":1}"#,
            json!({"key": ["a", "b"], "fields": fields}),
            json!({"key": ["b", "a"]}),
        );
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 3, "{fields}: {}", run.stderr);
        assert!(run.stderr.contains("same order"), "{}", run.stderr);
    }
}

#[trace("FR-301-AC-8")]
#[test]
fn a_key_field_that_is_mapped_or_crosswalked_is_compared() {
    let source = json!({"key": ["email"], "fields": {"email": "email"}, "crosswalk": "map.jsonl"});
    for (new, exit) in [
        (r#"{"cid":"7","email":"a@x"}"#, 0),
        (r#"{"cid":"7"}"#, 1),
        (r#"{"cid":"7","email":"b@x"}"#, 1),
    ] {
        let (directory, request) = pair(
            r#"{"email":"a@x"}"#,
            new,
            source.clone(),
            json!({"key": ["cid"]}),
        );
        write(
            directory.path(),
            "map.jsonl",
            &[json!({"from": "a@x", "to": "7"})],
        );
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, exit, "{new}: {}", run.stderr);
        if exit == 1 {
            assert_eq!(named(&run), ["changed old 7 email"]);
        }
    }
}

#[trace("FR-301-AC-9")]
#[test]
fn a_side_without_a_record_is_refused() {
    for (old, new) in [("", ""), ("", r#"{"id":"1"}"#), (r#"{"id":"1"}"#, "\n")] {
        let (directory, request) = pair(old, new, json!({"key": ["id"]}), json!({"key": ["id"]}));
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 2, "{old} {new}: {}", run.stderr);
        assert!(run.stderr.contains("no record"), "{}", run.stderr);
    }
}

#[trace("FR-301-AC-4", "FR-301-AC-1")]
#[test]
fn a_repeated_key_without_a_crosswalk_line_is_named_and_not_explained_away() {
    let record = r#"{"id":"5"}"#;
    let (directory, mut request) = pair(
        record,
        r#"{"id":"1"}"#,
        json!({"key": ["id"], "crosswalk": "map.jsonl", "drop": {"id": "new ids"}}),
        json!({"key": ["id"]}),
    );
    let path = directory.path();
    write(path, "map.jsonl", &[]);
    explain_all(path, &reconcile(path, &request));
    request["explanations"] = json!(["explanations.jsonl"]);
    assert_eq!(reconcile(path, &request).exit, 0);
    fs::write(path.join("old.jsonl"), [record; 3].join("\n")).expect("write");
    let run = reconcile(path, &request);
    assert_eq!(run.exit, 1, "{}", run.stderr);
    assert!(named(&run).contains(&"duplicate old 5 -".to_owned()));
    assert!(named(&run).contains(&"unmapped old 5 -".to_owned()));
}

#[trace("FR-301-AC-2")]
#[test]
fn a_kind_explanation_does_not_cover_a_later_value_or_another_stage() {
    let (directory, mut request) = pair(
        r#"{"id":"1","name":"Ada"}"#,
        r#"{"id":"1","name":"ADA"}"#,
        json!({"key": ["id"]}),
        json!({"key": ["id"]}),
    );
    let path = directory.path();
    let mut selector = json!({"kind": "changed", "field": "name", "count": 1,
        "reason": "upper case", "recorded_by": "owner"});
    write(path, "explanations.jsonl", std::slice::from_ref(&selector));
    request["explanations"] = json!(["explanations.jsonl"]);
    let run = reconcile(path, &request);
    selector["covers"] = run.report["unused_explanations"][0]["covers"].clone();
    write(path, "explanations.jsonl", std::slice::from_ref(&selector));
    assert_eq!(reconcile(path, &request).exit, 0);

    let mut other_stage = request.clone();
    other_stage["stage"] = json!("cut-over");
    assert_eq!(reconcile(path, &other_stage).exit, 1);
    fs::write(path.join("new.jsonl"), r#"{"id":"1","name":"Mallory"}"#).expect("write");
    assert_eq!(reconcile(path, &request).exit, 1);
}

#[trace("FR-301-AC-4")]
#[test]
fn a_later_value_of_an_unmapped_field_is_another_difference() {
    for (old, new, later_old, later_new) in [
        (
            r#"{"id":"1","v":1}"#,
            r#"{"id":"1"}"#,
            r#"{"id":"1","v":2}"#,
            r#"{"id":"1"}"#,
        ),
        (
            r#"{"id":"1"}"#,
            r#"{"id":"1","w":1}"#,
            r#"{"id":"1"}"#,
            r#"{"id":"1","w":2}"#,
        ),
    ] {
        let (directory, mut request) = pair(
            old,
            new,
            json!({"key": ["id"], "fields": {}}),
            json!({"key": ["id"]}),
        );
        let path = directory.path();
        explain_all(path, &reconcile(path, &request));
        request["explanations"] = json!(["explanations.jsonl"]);
        assert_eq!(reconcile(path, &request).exit, 0);
        fs::write(path.join("old.jsonl"), later_old).expect("write");
        fs::write(path.join("new.jsonl"), later_new).expect("write");
        assert_eq!(reconcile(path, &request).exit, 1);
    }
}

#[trace("FR-301-AC-10")]
#[test]
fn a_report_states_what_was_compared() {
    let (directory, request) = pair(
        r#"{"id":"1","fax":"x"}"#,
        r#"{"id":"1","score":2}"#,
        json!({"key": ["id"], "drop": {"fax": "no fax"}}),
        json!({"key": ["id"], "drop": {"score": "computed"}}),
    );
    let run = reconcile(directory.path(), &request);
    assert_eq!(run.exit, 0, "{}", run.stderr);
    let summary = &run.report["summary"];
    assert_eq!(summary["target_dropped"], json!({"score": "computed"}));
    assert_eq!(
        summary["sources"][0]["dropped_fields"],
        json!({"fax": "no fax"})
    );
    assert_eq!(run.report["inputs"][0]["path"], "request.json");
}

#[trace("FR-301-AC-1")]
#[test]
fn a_key_repeated_in_the_target_and_a_composite_key_are_named() {
    let (directory, request) = pair(
        r#"{"a":"x","b":1,"n":1}"#,
        "{\"a\":\"x\",\"b\":1,\"n\":1}\n{\"a\":\"x\",\"b\":1,\"n\":1}",
        json!({"key": ["a", "b"]}),
        json!({"key": ["a", "b"]}),
    );
    let run = reconcile(directory.path(), &request);
    assert_eq!(run.exit, 1, "{}", run.stderr);
    assert_eq!(named(&run), [r#"duplicate - ["x",1] -"#]);
}

#[trace("FR-301-AC-5")]
#[test]
fn an_explanation_that_cannot_be_read_is_refused() {
    let (directory, mut request) = pair(
        r#"{"id":"1"}"#,
        r#"{"id":"1"}"#,
        json!({"key": ["id"]}),
        json!({"key": ["id"]}),
    );
    request["explanations"] = json!(["explanations.jsonl"]);
    for line in [
        r#"{"difference":"x","reason":"","recorded_by":"o"}"#,
        r#"{"difference":"x","reason":"r","recorded_by":" "}"#,
        r#"{"difference":"x","reason":"r"}"#,
        r#"{"difference":"x","kind":"lost","reason":"r","recorded_by":"o"}"#,
        r#"{"kind":"lost","reason":"r","recorded_by":"o"}"#,
        r#"["x",null,null,null,null,null,null,"r","o"]"#,
    ] {
        fs::write(directory.path().join("explanations.jsonl"), line).expect("write");
        let run = reconcile(directory.path(), &request);
        assert_eq!(run.exit, 2, "{line}: {}", run.stderr);
    }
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

    /// One case that runs `program` with `args` and expects `expect`.
    fn one(path: &Path, program: &str, args: &Value, files: &Value, expect: &Value) -> Run {
        write(
            path,
            "corpus.jsonl",
            &[json!({"id": "one", "args": args, "files": files, "expect": expect})],
        );
        reconcile(path, &request(&json!({"program": program})))
    }

    #[trace("FR-302-AC-1")]
    #[test]
    fn standard_error_alone_and_json_output_are_compared() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        let expect = json!({"exit": 1, "stdout": "", "stderr": "other"});
        let run = one(path, "cat", &json!(["absent"]), &json!({}), &expect);
        assert_eq!(named(&run), ["changed - one stderr"], "{}", run.stderr);

        let files = json!({"out.json": "{\"b\":2,\"a\":1}"});
        for (expected, exit) in [(r#"{"a":1,"b":2}"#, 0), (r#"{"a":1,"b":3}"#, 1)] {
            write(
                path,
                "corpus.jsonl",
                &[json!({"id": "one", "args": ["out.json"], "files": files,
                    "expect": {"exit": 0, "stdout": expected}})],
            );
            let mut json_request = request(&json!({"program": "cat"}));
            assert_eq!(reconcile(path, &json_request).exit, 1);
            json_request["replay"]["json_stdout"] = json!(true);
            let run = reconcile(path, &json_request);
            assert_eq!(run.exit, exit, "{expected}: {}", run.stderr);
        }
    }

    #[trace("FR-302-AC-3")]
    #[test]
    fn a_path_out_of_the_directory_a_link_and_too_much_output_are_refused() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        let expect = json!({"exit": 0, "stdout": ""});
        for (program, args, files, expected) in [
            ("true", json!([]), json!({"../out": "x"}), "outside"),
            ("ln", json!(["-s", "x", "link"]), json!({}), "link"),
            (
                "head",
                json!(["-c", "9000000", "/dev/zero"]),
                json!({}),
                "exceeds",
            ),
        ] {
            let run = one(path, program, &args, &files, &expect);
            assert_eq!(run.exit, 2, "{program}: {}", run.stderr);
            assert!(run.stderr.contains(expected), "{}", run.stderr);
        }
    }

    #[trace("FR-302-AC-5")]
    #[test]
    fn the_case_directory_in_output_is_the_same_for_every_run() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        write(path, "corpus.jsonl", &[json!({"id": "one"})]);
        let mut both = request(&json!({"program": "pwd"}));
        both["replay"]["old"] = json!({"program": "pwd"});
        let run = reconcile(path, &both);
        assert_eq!(run.exit, 0, "{}", run.stderr);

        let expect = json!({"exit": 0, "stdout": "{case-dir}\n"});
        let run = one(path, "pwd", &json!([]), &json!({}), &expect);
        assert_eq!(run.exit, 0, "{:?}", run.report);
    }

    #[trace("FR-302-AC-6")]
    #[test]
    fn a_replay_report_states_the_programs_and_options() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        write(path, "corpus.jsonl", &[json!({"id": "one"})]);
        let mut both = request(&json!({"program": "true", "args": ["new"]}));
        both["replay"]["old"] = json!({"program": "true"});
        let run = reconcile(path, &both);
        assert_eq!(run.exit, 0, "{}", run.stderr);
        let summary = &run.report["summary"];
        assert_eq!(summary["new"]["program"], "true");
        assert_eq!(summary["new"]["args"], json!(["new"]));
        assert_eq!(summary["old"]["program"], "true");
        assert!(
            summary["new"]["sha256"]
                .as_str()
                .is_some_and(|digest| digest.starts_with("sha256:"))
        );
        assert_eq!(summary["timeout_seconds"], 60);
        assert_eq!(summary["json_stdout"], false);
    }

    #[trace("FR-302-AC-7")]
    #[test]
    fn an_empty_directory_and_an_executable_file_are_named() {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        let plain = json!({"exit": 0, "stdout": ""});
        for (program, args, files, field, expect) in [
            (
                "mkdir",
                json!(["-p", "out/logs"]),
                json!({}),
                "file:out/logs/",
                json!({"exit": 0, "stdout": "", "files": {"out/logs/": ""}}),
            ),
            (
                "chmod",
                json!(["755", "f"]),
                json!({"f": "x"}),
                "mode:f",
                json!({"exit": 0, "stdout": "", "executable": ["f"]}),
            ),
        ] {
            let run = one(path, program, &args, &files, &plain);
            assert_eq!(run.exit, 1, "{program}: {}", run.stderr);
            assert_eq!(named(&run), [format!("changed - one {field}")]);
            assert!(
                run.report["summary"]["not_compared"]
                    .as_str()
                    .is_some_and(|text| text.contains("permission bits"))
            );
            let run = one(path, program, &args, &files, &expect);
            assert_eq!(run.exit, 0, "{program}: {}", run.stderr);
        }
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
    let mut retired = json!({"kind": "lost", "key": "FR-002", "count": 1,
        "reason": "retired", "recorded_by": "owner"});
    write(path, "explanations.jsonl", std::slice::from_ref(&retired));
    assert_eq!(reconcile(path, &request).exit, 1);
    request["explanations"] = json!(["explanations.jsonl"]);
    let uncovered = reconcile(path, &request);
    assert_eq!(uncovered.exit, 1, "{}", uncovered.stderr);
    retired["covers"] = uncovered.report["unused_explanations"][0]["covers"].clone();
    write(path, "explanations.jsonl", std::slice::from_ref(&retired));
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
    let one = requirement("FR-001", Some("run"), &[]);
    for (old, expected) in [
        (vec![one.clone(), one.clone()], "given twice"),
        (vec![], "no requirement"),
        (vec![requirement("FR-001", None, &[])], "no trace"),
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

#[cfg(unix)]
mod masks {
    use super::*;

    const ZEROS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    /// The generated values of one run.
    #[derive(Clone, Copy)]
    struct Values {
        id: char,
        second: char,
        clock: &'static str,
    }

    const OLD: Values = Values {
        id: 'a',
        second: 'b',
        clock: "01",
    };
    const NEW: Values = Values {
        id: 'c',
        second: 'd',
        clock: "02",
    };

    fn uuid(fill: char) -> String {
        [8, 4, 4, 4, 12]
            .map(|length| fill.to_string().repeat(length))
            .join("-")
    }

    fn time(second: &str) -> String {
        format!("2026-12-23T10:00:{second}.000Z")
    }

    /// What a program writes: standard output, a JSON file and a JSON Lines
    /// file.
    fn outputs(values: Values) -> [String; 3] {
        let first = format!("evt_{}", uuid(values.id));
        let hash = values.id.to_string().repeat(64);
        let stdout = format!(
            "gate ack_{} opened {}\n",
            uuid(values.second),
            time(values.clock)
        );
        let run = json!({"name": "n", "events": [
            {"id": first, "ts": time(values.clock), "prevHash": ZEROS, "hash": hash},
            {"id": format!("evt_{}", uuid(values.second)), "ts": time(values.clock),
             "prevHash": hash, "hash": values.second.to_string().repeat(64)},
        ], "token": format!("ack_{}", uuid(values.second))});
        let log = format!(
            "{}\n{}\n",
            json!({"event": first, "n": 1}),
            json!({"event": format!("evt_{}", uuid(values.second)), "n": 2})
        );
        [stdout, format!("{run:#}"), log]
    }

    fn masks() -> Value {
        let run = "file:*.json";
        json!([
            {"in": "stdout", "shape": "uuid", "prefix": "ack_"},
            {"in": "stdout", "shape": "timestamp", "identity": false},
            {"in": run, "field": "/events/*/id", "shape": "uuid", "prefix": "evt_"},
            {"in": run, "field": "/token", "shape": "uuid", "prefix": "ack_"},
            {"in": run, "field": "/events/*/ts", "shape": "timestamp", "identity": false},
            {"in": run, "field": "/events/*/hash", "shape": "sha256"},
            {"in": run, "field": "/events/*/prevHash", "shape": "sha256"},
            {"in": "file:log.jsonl", "field": "/event", "shape": "uuid", "prefix": "evt_"},
        ])
    }

    /// Compare a recorded run of `old` with a program that writes `new`.
    fn recorded(old: &[String; 3], new: &[String; 3], masks: &Value) -> Run {
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        let [stdout, run, log] = new;
        // What the case gives is not masked, so the program reads its outputs
        // from outside the case.
        for (name, text) in [("o", stdout), ("r", run), ("l", log)] {
            fs::write(path.join(name), text).expect("write");
        }
        let at = path.display();
        let script = format!("cat {at}/o; cp {at}/r run.json; cp {at}/l log.jsonl");
        write(
            path,
            "corpus.jsonl",
            &[
                json!({"id": "one", "args": ["-c", script], "expect": {"exit": 0,
                "stdout": old[0], "files": {"run.json": old[1], "log.jsonl": old[2]}}}),
            ],
        );
        reconcile(
            path,
            &json!({"stage": "port", "replay": {"corpus": "corpus.jsonl",
                "new": {"program": "sh"}, "masks": masks}}),
        )
    }

    /// `recorded` with one text of the new run edited.
    fn edited(index: usize, from: &str, to: &str) -> Vec<String> {
        let mut new = outputs(NEW);
        assert!(new[index].contains(from), "{from}");
        new[index] = new[index].replacen(from, to, 1);
        named(&recorded(&outputs(OLD), &new, &masks()))
    }

    #[trace("FR-302-AC-8")]
    #[test]
    fn runs_that_differ_only_in_masked_values_pass() {
        let run = recorded(&outputs(OLD), &outputs(NEW), &masks());
        assert_eq!(run.exit, 0, "{} {:#}", run.stderr, run.report);
        // Without the masks the same runs differ.
        let bare = recorded(&outputs(OLD), &outputs(NEW), &json!([]));
        assert_eq!(bare.exit, 1, "{}", bare.stderr);

        // The same with an old program that runs.
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        for (side, values) in [("old", OLD), ("new", NEW)] {
            let [stdout, run, log] = outputs(values);
            fs::create_dir(path.join(side)).expect("dir");
            for (name, text) in [("o", stdout), ("r", run), ("l", log)] {
                fs::write(path.join(side).join(name), text).expect("write");
            }
            let at = path.join(side);
            let at = at.display();
            fs::write(
                path.join(format!("{side}.sh")),
                format!("cat {at}/o; cp {at}/r run.json; cp {at}/l log.jsonl\n"),
            )
            .expect("write");
        }
        write(path, "corpus.jsonl", &[json!({"id": "one"})]);
        let script =
            |side: &str| json!({"program": "sh", "args": [path.join(format!("{side}.sh"))]});
        let run = reconcile(
            path,
            &json!({"stage": "port", "replay": {"corpus": "corpus.jsonl",
                "old": script("old"), "new": script("new"), "masks": masks()}}),
        );
        assert_eq!(run.exit, 0, "{} {:#}", run.stderr, run.report);
    }

    #[trace("FR-302-AC-9")]
    #[test]
    fn any_other_difference_is_still_named() {
        let file = ["changed - one file:run.json"];
        // Another field, beside the masked ones.
        assert_eq!(edited(1, r#""name": "n""#, r#""name": "m""#), file);
        // Another shape in a masked place: no UUID, another prefix, another
        // precision, a number.
        assert_eq!(edited(1, &uuid('c'), "c"), file);
        assert_eq!(edited(1, "evt_", "run_"), file);
        assert_eq!(edited(1, ".000Z", "Z"), file);
        assert_eq!(edited(1, ".000Z", ".000+05:00"), file);
        // The same layout with another offset.
        let at = |offset: &str| {
            let directory = TempDir::new().expect("temp dir");
            let path = directory.path();
            let line = format!("2026-12-23T10:00:00{offset}\n");
            write(
                path,
                "corpus.jsonl",
                &[
                    json!({"id": "one", "args": ["-c", "cat \"$0\"", path.join("new")],
                    "expect": {"exit": 0, "stdout": "2026-12-23T10:00:00+00:00\n"}}),
                ],
            );
            fs::write(path.join("new"), line).expect("write");
            let request = json!({"stage": "port", "replay": {"corpus": "corpus.jsonl",
                "new": {"program": "sh"}, "masks": [{"in": "stdout", "shape": "timestamp"}]}});
            reconcile(path, &request).exit
        };
        assert_eq!((at("+00:00"), at("+05:00"), at("-00:30")), (0, 1, 1));
        assert_eq!(edited(1, &format!("\"{}\"", time("02")), "2"), file);
        // A missing and an extra value.
        let id = format!("\"id\": \"evt_{}\",", uuid('c'));
        assert_eq!(edited(1, &id, ""), file);
        assert_eq!(
            edited(1, &id, &format!("{id} \"id2\": \"evt_{}\",", uuid('e'))),
            file
        );
        // A value of a declared shape in a place that is not declared.
        assert_eq!(
            edited(1, r#""name": "n""#, &format!(r#""name": "{}""#, uuid('e'))),
            file
        );
        assert_eq!(edited(0, "opened", "closed"), ["changed - one stdout"]);
        assert_eq!(
            edited(2, "\"n\":2", "\"n\":3"),
            ["changed - one file:log.jsonl"]
        );
    }

    #[trace("FR-302-AC-10")]
    #[test]
    fn which_values_are_equal_is_compared() {
        // The new run's token names another event than the old run's.
        assert_eq!(
            edited(
                1,
                &format!("ack_{}", uuid('d')),
                &format!("ack_{}", uuid('c'))
            ),
            ["changed - one file:run.json"]
        );
        // Two distinct values collapse into one in the log, and one value splits
        // into two, which shows where the second value is numbered.
        let file = |index: usize| {
            format!(
                "changed - one file:{}",
                ["", "run.json", "log.jsonl"][index]
            )
        };
        assert_eq!(edited(2, &uuid('d'), &uuid('c')), [file(2)]);
        assert_eq!(edited(2, &uuid('c'), &uuid('e')), [file(1)]);
        let chained = format!("\"prevHash\": \"{}\"", "c".repeat(64));
        let broken = format!("\"prevHash\": \"{}\"", "e".repeat(64));
        assert_eq!(edited(1, &chained, &broken), [file(1)]);
        // Timestamps do not keep identity, so two clock readings may differ.
        assert_eq!(edited(1, &time("02"), &time("09")), Vec::<String>::new());
        let mut kept = masks();
        kept[4]["identity"] = json!(true);
        let mut new = outputs(NEW);
        new[1] = new[1].replacen(&time("02"), &time("09"), 1);
        let run = recorded(&outputs(OLD), &new, &kept);
        assert_eq!(named(&run), [file(1)], "{}", run.stderr);
    }

    #[trace("FR-302-AC-11")]
    #[test]
    fn a_value_the_case_gives_and_zeros_are_compared_as_written() {
        assert_eq!(
            edited(1, ZEROS, &"f".repeat(64)),
            ["changed - one file:run.json"]
        );
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path();
        // The old run kept the token it was given; the new one makes another.
        write(
            path,
            "corpus.jsonl",
            &[json!({"id": "one", "args": [uuid('a')],
                "expect": {"exit": 0, "stdout": format!("{}\n", uuid('a'))}})],
        );
        fs::write(path.join("new.sh"), format!("echo {}\n", uuid('b'))).expect("write");
        let run = reconcile(
            path,
            &json!({"stage": "port", "replay": {"corpus": "corpus.jsonl",
                "new": {"program": "sh", "args": [path.join("new.sh")]},
                "masks": [{"in": "stdout", "shape": "uuid"}]}}),
        );
        assert_eq!(named(&run), ["changed - one stdout"], "{}", run.stderr);

        // The old run echoes a given value in another spelling; the new one
        // writes a fresh value.
        let lower = uuid('a');
        for (given, echo, fresh, shape) in [
            (
                "2020-01-01T00:00:00Z",
                "2020-01-01T00:00:00.000Z",
                "2026-12-23T10:11:12.345Z".to_owned(),
                "timestamp",
            ),
            (
                "2020-01-01t05:00:00.123456+05:00",
                "2020-01-01T00:00:00.123Z",
                "2026-12-23T10:11:12.345Z".to_owned(),
                "timestamp",
            ),
            (&*lower.to_uppercase(), &*lower, uuid('b'), "uuid"),
        ] {
            write(
                path,
                "corpus.jsonl",
                &[
                    json!({"id": "one", "args": ["-c", "cat \"$0\"", path.join("new"), given],
                    "expect": {"exit": 0, "stdout": format!("{echo}\n")}}),
                ],
            );
            fs::write(path.join("new"), format!("{fresh}\n")).expect("write");
            let run = reconcile(
                path,
                &json!({"stage": "port", "replay": {"corpus": "corpus.jsonl",
                    "new": {"program": "sh"}, "masks": [{"in": "stdout", "shape": shape}]}}),
            );
            assert_eq!(
                named(&run),
                ["changed - one stdout"],
                "{given}: {}",
                run.stderr
            );
        }
    }

    #[trace("FR-302-AC-12")]
    #[test]
    fn masks_are_stated_and_a_malformed_one_is_refused() {
        let run = recorded(&outputs(OLD), &outputs(NEW), &masks());
        let stated = &run.report["summary"]["masks"];
        assert_eq!(stated.as_array().map(Vec::len), Some(8), "{}", run.stderr);
        assert_eq!(
            stated[1],
            json!({"in": "stdout", "shape": "timestamp", "identity": false})
        );
        for mask in [
            json!({"in": "stdout", "shape": "ulid"}),
            json!({"in": "stdout"}),
            json!({"shape": "uuid"}),
            json!({"in": "exit", "shape": "uuid"}),
            json!({"in": "file:", "shape": "uuid"}),
            json!({"in": "stdout", "shape": "uuid", "field": "events"}),
            json!({"in": "stdout", "shape": "uuid", "prefix": ""}),
            json!({"in": "stdout", "shape": "uuid", "pattern": ".*"}),
            json!(["stdout", null, "uuid", null, true]),
        ] {
            let run = recorded(&outputs(OLD), &outputs(NEW), &json!([mask.clone()]));
            assert_eq!(run.exit, 3, "{mask}: {}", run.stderr);
        }
    }
}
