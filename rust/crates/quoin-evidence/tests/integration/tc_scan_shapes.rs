// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A member that is present and of another type is refused with its name, in
//! every reader of a JSON report (FR-034-AC-39). Before, a reader that asked for
//! "a list, if there is one" took a text in its place for an empty list.
//!
//! Every report here is hand-written after the format of its tool.

#![allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::{
    parse_agent_eval, parse_cargo_audit, parse_cargo_deny, parse_osv_scanner, parse_sarif,
};
use serde_json::{Value, json};

/// `base` with `value` at `pointer`, whose parent exists.
fn with(base: &Value, pointer: &str, value: &Value) -> Value {
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    let mut changed = base.clone();
    let parent = changed.pointer_mut(parent).unwrap();
    if let Some(list) = parent.as_array_mut() {
        *list.get_mut(name.parse::<usize>().unwrap()).unwrap() = value.clone();
    } else {
        parent
            .as_object_mut()
            .unwrap()
            .insert(name.to_owned(), value.clone());
    }
    changed
}

/// `base` is read, and each change of it is refused with the words beside it.
fn refused(
    base: &Value,
    changes: &[(&str, Value, &str)],
    parse: impl Fn(&Value) -> Result<(), String>,
) {
    parse(base).unwrap();
    for (pointer, value, said) in changes {
        let error = parse(&with(base, pointer, value)).unwrap_err();
        assert!(error.contains(said), "{pointer} {value}: {error}");
    }
}

#[trace("FR-034-AC-39")]
#[test]
fn a_sarif_member_of_another_type_is_refused() {
    let base = json!({"runs":[{
        "tool":{"driver":{"name":"x","rules":[{"id":"r"}]},"extensions":[{"name":"e","rules":[]}]},
        "invocations":[{"executionSuccessful":true,"toolExecutionNotifications":[]}],
        "externalPropertyFileReferences":{},
        "results":[{"ruleId":"r","message":{"text":"m"},"locations":[
            {"physicalLocation":{"artifactLocation":{"uri":"a.c"},"region":{"startLine":1}}}]}]
    }]});
    let changes = [
        ("/runs", json!({}), "`runs` is not a list"),
        ("/runs/0", json!("run"), "is not an object"),
        ("/runs/0/invocations", json!("failed"), "`invocations`"),
        (
            "/runs/0/invocations/0/executionSuccessful",
            json!("false"),
            "`invocations.executionSuccessful` is not true or false",
        ),
        (
            "/runs/0/invocations/0/toolExecutionNotifications",
            json!("out of memory"),
            "toolExecutionNotifications",
        ),
        ("/runs/0/tool/driver/rules", json!("r"), "rules"),
        ("/runs/0/tool/extensions", json!({}), "extensions"),
        (
            "/runs/0/externalPropertyFileReferences/results",
            json!("r.json"),
            "externalPropertyFileReferences.results",
        ),
        ("/runs/0/results/0/level", json!(1), "level"),
        ("/runs/0/results/0/message", json!("m"), "message"),
        ("/runs/0/results/0/locations", json!({}), "locations"),
        (
            "/runs/0/results/0/locations/0/physicalLocation/region/startLine",
            json!("1"),
            "startLine",
        ),
    ];
    refused(&base, &changes, |report| {
        parse_sarif(&report.to_string())
            .map(drop)
            .map_err(|error| error.to_string())
    });
}

/// The format has four ways to say that a scan did not succeed.
#[trace("FR-034-AC-28")]
#[test]
fn a_sarif_run_that_was_stopped_is_refused_and_an_open_outcome_is_noted() {
    let parse = |invocation: Value| {
        parse_sarif(
            &json!({"runs":[{"tool":{"driver":{"name":"x","rules":[{"id":"r"}]}},
                "results":[],"invocations":[invocation]}]})
            .to_string(),
        )
    };
    for (invocation, said) in [
        (
            json!({"executionSuccessful":true,"exitSignalName":"SIGKILL"}),
            "SIGKILL",
        ),
        (json!({"exitSignalNumber":9}), "exitSignalNumber 9"),
        (
            json!({"processStartFailureMessage":"no such file"}),
            "no such file",
        ),
        (json!({"executionSuccessful":false}), "did not succeed"),
    ] {
        let error = parse(invocation).unwrap_err().to_string();
        assert!(error.contains(said), "{error}");
    }
    assert_eq!(
        parse(json!({"executionSuccessful":true,"exitSignalNumber":0}))
            .unwrap()
            .notes,
        [] as [&str; 0]
    );
    let notes = parse(json!({"exitCode":2})).unwrap().notes;
    let [note] = notes.as_slice() else {
        unreachable!("one note: {notes:?}");
    };
    assert!(
        note.contains("does not say whether the scan succeeded") && note.contains("exitCode 2"),
        "{note}"
    );
}

/// Tools write `-1` where they know no line.
#[trace("FR-034-AC-39")]
#[test]
fn a_negative_sarif_line_is_no_line() {
    let report = json!({"runs":[{"tool":{"driver":{"name":"x"}},"results":[
        {"ruleId":"r","locations":[{"physicalLocation":{"region":{"startLine":-1}}}]}]}]});
    let findings = parse_sarif(&report.to_string()).unwrap().findings;
    assert!(findings.iter().all(|finding| finding.line.is_none()));
    assert_eq!(findings.len(), 1);
}

#[trace("FR-034-AC-39")]
#[test]
fn a_cargo_audit_member_of_another_type_is_refused() {
    let base = json!({
        "settings":{"ignore":[]},
        "lockfile":{"dependency-count":3},
        "vulnerabilities":{"found":true,"count":1,"list":[
            {"advisory":{"id":"RUSTSEC-1","title":"t"},"package":{"name":"a","version":"1.0.0"}}]},
        "warnings":{"yanked":[]}
    });
    let changes = [
        ("/vulnerabilities", json!([]), "`vulnerabilities`"),
        ("/vulnerabilities/list", json!("none"), "is not a list"),
        ("/vulnerabilities/count", json!("1"), "is not a count"),
        ("/vulnerabilities/found", json!("yes"), "true or false"),
        ("/vulnerabilities/list/0/advisory", json!("x"), "advisory"),
        (
            "/vulnerabilities/list/0/advisory/id",
            json!(1),
            "advisory.id",
        ),
        (
            "/vulnerabilities/list/0/package/name",
            json!(1),
            "package.name",
        ),
        ("/warnings", json!(["x"]), "`warnings` is not an object"),
        ("/warnings/yanked", json!("a"), "`warnings.yanked`"),
        ("/settings", json!("all"), "`settings` is not an object"),
        ("/lockfile", json!(3), "`lockfile` is not an object"),
    ];
    refused(&base, &changes, |report| {
        parse_cargo_audit(&report.to_string())
            .map(drop)
            .map_err(|error| error.to_string())
    });
}

#[trace("FR-034-AC-39")]
#[test]
fn a_cargo_deny_member_of_another_type_is_refused() {
    let base = json!([
        {"type":"diagnostic","fields":{"severity":"error","code":"c","message":"m",
            "advisory":{"id":"RUSTSEC-1"},"graphs":[{"Krate":{"name":"a","version":"1.0.0"}}]}},
        {"type":"summary","fields":{"advisories":{"errors":1,"warnings":0,"notes":0}}}
    ]);
    let changes = [
        ("/0/type", json!(1), "`type` is not a text"),
        ("/0/fields", json!("f"), "`fields` is not an object"),
        ("/0/fields/severity", json!(1), "`fields.severity`"),
        ("/0/fields/code", json!(1), "`fields.code`"),
        (
            "/0/fields/advisory",
            json!("RUSTSEC-1"),
            "`fields.advisory`",
        ),
        ("/0/fields/graphs", json!("a"), "`fields.graphs`"),
        ("/1/fields", json!([]), "`fields` is not an object"),
        (
            "/1/fields/advisories",
            json!(1),
            "`advisories` is not an object",
        ),
        (
            "/1/fields/advisories/notes",
            json!("1"),
            "`advisories.notes`",
        ),
    ];
    refused(&base, &changes, |lines| {
        let lines: Vec<String> = lines
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        parse_cargo_deny(&lines.join("\n"))
            .map(drop)
            .map_err(|error| error.to_string())
    });
}

#[trace("FR-034-AC-39")]
#[test]
fn an_osv_member_of_another_type_is_refused() {
    let base = json!({"results":[{"packages":[{
        "package":{"name":"a","version":"1","purl":"pkg:npm/a@1"},
        "vulnerabilities":[{"id":"V-1","summary":"s"}],
        "groups":[{"ids":["V-1"],"max_severity":"7.5"}]
    }]}]});
    let changes = [
        ("/results", json!({}), "`results` is not a list"),
        ("/results/0/packages", json!("a"), "packages"),
        ("/results/0/packages/0/package", json!("a"), "package"),
        (
            "/results/0/packages/0/package/purl",
            json!(1),
            "package.purl",
        ),
        (
            "/results/0/packages/0/vulnerabilities",
            json!({}),
            "vulnerabilities",
        ),
        (
            "/results/0/packages/0/vulnerabilities/0/summary",
            json!(1),
            "summary",
        ),
        ("/results/0/packages/0/groups", json!("V-1"), "groups"),
        ("/results/0/packages/0/groups/0/ids", json!("V-1"), "ids"),
    ];
    refused(&base, &changes, |report| {
        let report = report.to_string();
        let result = json!({
            "protocol": "engineering-assurance.producer-execution-result/v1",
            "producer": {"name": "osv-scanner"},
            "state": {"kind": "completed", "observation": {"exitCode": 1}},
            "artifacts": [{"role": "advisory-report", "path": "r.json", "byteLength": report.len()}]
        });
        parse_osv_scanner(&result.to_string(), Some(&report))
            .map(drop)
            .map_err(|error| error.to_string())
    });
}

#[trace("FR-034-AC-39", "FR-033-AC-26")]
#[test]
fn an_agent_eval_result_that_contradicts_itself_is_refused() {
    let base = json!({"ok":true,"results":[{"id":"TC-1","ok":true,"passRate":"3/3"}]});
    let contradicts = "contradicts `ok: true`";
    let changes = [
        ("/ok", json!("true"), "`ok` is not true or false"),
        ("/results", json!({}), "`results` is not a list"),
        ("/results/0", json!("TC-1"), "not an object"),
        ("/results/0/ok", json!(1), "`ok` is not true or false"),
        ("/results/0/passRate", json!("0/3"), contradicts),
        ("/results/0/passRate", json!("2/3"), contradicts),
        ("/results/0/passRate", json!("5/3"), contradicts),
        ("/results/0/passRate", json!("-1/3"), contradicts),
    ];
    refused(&base, &changes, |report| {
        parse_agent_eval(&report.to_string())
            .map(drop)
            .map_err(|error| error.to_string())
    });
}
