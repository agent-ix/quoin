// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! No scan reader leaves out a row, and none stores a run that says that it
//! failed (FR-034, FR-033, FR-036).
//!
//! Every report here is hand-written after the format of its tool, unless the
//! test names a captured one.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_evidence::adapters::{
    parse_agent_eval, parse_audit_script, parse_cargo_audit, parse_cargo_deny, parse_cargo_mutants,
    parse_entries, parse_sarif,
};
use quoin_evidence::types::Finding;
use serde_json::{Value, json};

fn sarif(tool: &Value, results: &Value) -> String {
    json!({"version":"2.1.0","runs":[{"tool":tool,"results":results}]}).to_string()
}

fn rule_of(result: &Value) -> String {
    let tool = json!({
        "driver": {"name":"x","guid":"d-1","rules":[{"id":"R0"},{"id":"R1"},{"name":"no id"}]},
        "extensions": [
            {"name":"other","rules":[{"id":"O0"}]},
            {"name":"pack","guid":"p-1","rules":[{"id":"P0"},{"id":"P1"}]}
        ]
    });
    let mut findings = parse_sarif(&sarif(&tool, &json!([result])))
        .unwrap()
        .findings;
    assert_eq!(findings.len(), 1, "{result}");
    findings.remove(0).rule_id
}

#[trace("FR-034-AC-4")]
#[test]
fn every_way_to_name_a_sarif_rule_is_followed_and_an_unknown_rule_is_kept() {
    for (result, rule) in [
        (json!({"ruleId":"R9"}), "R9"),
        (json!({"rule":{"id":"R9"}}), "R9"),
        (json!({"ruleIndex":1}), "R1"),
        (json!({"rule":{"index":1}}), "R1"),
        (
            json!({"rule":{"index":1,"toolComponent":{"index":1}}}),
            "P1",
        ),
        (
            json!({"ruleIndex":1,"rule":{"toolComponent":{"name":"pack"}}}),
            "P1",
        ),
        (
            json!({"rule":{"index":0,"toolComponent":{"guid":"p-1"}}}),
            "P0",
        ),
        (
            json!({"rule":{"index":0,"toolComponent":{"guid":"d-1"}}}),
            "R0",
        ),
        // `-1` is how the format writes "no index".
        (json!({"ruleId":"R9","ruleIndex":-1}), "R9"),
        (json!({"ruleIndex":-1}), "unclassified"),
        (json!({"ruleIndex":7}), "unclassified"),
        (json!({"ruleIndex":2}), "unclassified"),
        (
            json!({"rule":{"index":0,"toolComponent":{"name":"absent"}}}),
            "unclassified",
        ),
        (json!({"ruleId":""}), "unclassified"),
        (json!({"message":{"text":"m"}}), "unclassified"),
    ] {
        assert_eq!(rule_of(&result), rule, "{result}");
    }
}

#[trace("FR-034-AC-4")]
#[test]
fn a_sarif_result_without_a_rule_keeps_its_other_facts() {
    let result = json!({
        "level":"error","message":{"text":"bad"},
        "locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.c"},"region":{"startLine":3}}}]
    });
    let parsed = parse_sarif(&sarif(&json!({"driver":{"name":"x"}}), &json!([result]))).unwrap();
    assert_eq!(
        parsed.findings,
        [Finding {
            rule_id: "unclassified".to_owned(),
            severity: Some("error".to_owned()),
            message: Some("bad".to_owned()),
            path: Some("a.c".to_owned()),
            line: Some(3),
            trace_ids: None,
            closed: None,
            accepted: None,
        }]
    );
}

#[trace("FR-034-AC-4")]
#[test]
fn an_unreadable_sarif_result_is_refused_with_its_position() {
    for result in [
        json!("text"),
        json!(null),
        json!({"ruleId":5}),
        json!({"ruleIndex":"1"}),
        json!({"rule":"R1"}),
    ] {
        let raw = sarif(
            &json!({"driver":{"name":"x"}}),
            &json!([{"ruleId":"R"}, result]),
        );
        let error = parse_sarif(&raw).unwrap_err().to_string();
        assert!(error.contains("run 1, result 2"), "{result}: {error}");
    }
}

#[trace("FR-034-AC-41")]
#[test]
fn a_sarif_message_that_is_given_by_its_id_gets_its_text() {
    let tool = json!({
        "driver":{"name":"x",
            "rules":[{"id":"r","messageStrings":{"m.1":{"text":"{0} is {{not}} used by {1}{2}"}}}],
            "notifications":[{"id":"n","messageStrings":{"late":{"text":"{0} was late"}}}],
            "globalMessageStrings":{"all":{"text":"for all rules"}}},
        "extensions":[{"name":"e","rules":[{"id":"s","messageStrings":{"m.1":{"text":"of s"}}}]}]
    });
    for (rule, message, text) in [
        (
            "r",
            json!({"id":"m.1","arguments":["a","b"]}),
            "a is {not} used by b{2}",
        ),
        (
            "r/part",
            json!({"id":"m.1"}),
            "{0} is {{not}} used by {1}{2}",
        ),
        ("s", json!({"id":"m.1"}), "of s"),
        ("s", json!({"id":"all"}), "for all rules"),
        ("s", json!({"id":"other"}), "message id other"),
        ("r", json!({"markdown":"*bad*"}), "*bad*"),
        ("r", json!({"text":"{0} bad","id":"m.1"}), "{0} bad"),
        ("r", json!({"text":"{0} bad","arguments":["a"]}), "a bad"),
    ] {
        let result = json!({"ruleId":rule,"message":message});
        let parsed = parse_sarif(&sarif(&tool, &json!([result]))).unwrap();
        let said: Vec<_> = parsed
            .findings
            .iter()
            .map(|finding| finding.message.as_deref())
            .collect();
        assert_eq!(said, [Some(text)], "{rule} {message}");
    }

    let log = json!({"runs":[{"tool":tool,"results":[],"invocations":[{
        "executionSuccessful":true,
        "toolExecutionNotifications":[
            {"descriptor":{"id":"n"},"message":{"id":"late","arguments":["a.c"]}},
            {"descriptor":{"id":"n"},"exception":{"message":"out of memory"}},
            {"descriptor":{"id":"n"}}]
    }]}]});
    let parsed = parse_sarif(&log.to_string()).unwrap();
    let said: Vec<String> = parsed
        .unrepresented
        .unwrap()
        .into_iter()
        .map(|entry| entry.reason)
        .collect();
    assert_eq!(said, ["a.c was late", "out of memory", "n"]);
}

/// The order of SARIF 2.1.0, section 3.27.10.
///
/// Provenance: PLAT-2576
#[trace("FR-034-AC-42")]
#[test]
fn a_sarif_result_without_a_level_gets_the_level_that_the_format_gives_it() {
    let tool = json!({
        "driver":{"name":"x","rules":[
            {"id":"strict","defaultConfiguration":{"level":"error"}},
            {"id":"plain"},
            {"id":"open","defaultConfiguration":{"enabled":true}}]},
        "extensions":[{"name":"pack","rules":[{"id":"own","defaultConfiguration":{"level":"note"}}]}]
    });
    let levels = |invocations: &Value, results: &Value| -> Vec<String> {
        let log = json!({"runs":[{"tool":tool,"invocations":invocations,"results":results}]});
        parse_sarif(&log.to_string())
            .unwrap()
            .findings
            .into_iter()
            .map(|finding| finding.severity.unwrap())
            .collect()
    };
    let results = json!([
        {"ruleId":"strict"},
        {"ruleId":"strict/part"},
        {"ruleIndex":0},
        {"ruleId":"strict","level":"note"},
        {"ruleId":"strict","kind":"fail"},
        {"ruleId":"strict","kind":"pass"},
        {"ruleId":"plain"},
        {"ruleId":"open"},
        {"ruleId":"own"},
        {"ruleId":"unknown"},
        {"message":{"text":"m"}}
    ]);
    let stated = levels(&json!([{"executionSuccessful":true}]), &results);
    assert_eq!(
        stated,
        [
            "error", "error", "error", "note", "error", "none", "warning", "warning", "note",
            "warning", "warning"
        ]
    );

    let set = |descriptor: Value, level: &str| {
        json!({"executionSuccessful":true,"ruleConfigurationOverrides":[
            {"descriptor":descriptor,"configuration":{"level":level}}]})
    };
    let result = json!([{"ruleId":"strict"}, {"ruleId":"plain"}, {"ruleId":"own"}]);
    let own = json!({"index":0,"toolComponent":{"name":"pack"}});
    for (descriptor, expected) in [
        (json!({"id":"strict"}), ["note", "warning", "note"]),
        (json!({"index":1}), ["error", "note", "note"]),
        (own, ["error", "warning", "error"]),
    ] {
        let level = if expected[2] == "error" {
            "error"
        } else {
            "note"
        };
        let invocations = json!([set(descriptor, level)]);
        assert_eq!(levels(&invocations, &result), expected, "{invocations}");
    }
    // With several invocations a result has to name its own.
    let two = json!([
        set(json!({"id":"plain"}), "note"),
        set(json!({"id":"plain"}), "error")
    ]);
    let of = |index: i64| json!({"ruleId":"plain","provenance":{"invocationIndex":index}});
    let named = json!([of(0), of(1), of(-1), {"ruleId":"plain"}]);
    assert_eq!(
        levels(&two, &named),
        ["note", "error", "warning", "warning"]
    );
}

/// The severities of `results` from a tool with a rule and a rule below it, in
/// two components.
fn levels_of_parts(overrides: &Value, results: &Value) -> Vec<String> {
    let rule = |id: &str, level: &str| json!({"id":id,"defaultConfiguration":{"level":level}});
    let log = json!({"runs":[{
        "tool":{
            "driver":{"name":"x","rules":[rule("a", "note"), rule("a/b", "error")]},
            "extensions":[{"name":"pack","rules":[rule("a/b", "none")]}]},
        "invocations":[{"executionSuccessful":true,"ruleConfigurationOverrides":overrides}],
        "results":results}]});
    parse_sarif(&log.to_string())
        .unwrap()
        .findings
        .into_iter()
        .map(|finding| finding.severity.unwrap())
        .collect()
}

/// Provenance: PLAT-2576
#[trace("FR-034-AC-42")]
#[test]
fn the_severity_comes_from_the_rule_that_a_sarif_result_names_and_not_from_its_parent() {
    let results = json!([
        {"ruleId":"a/b","ruleIndex":1},
        {"ruleId":"a/b"},
        {"ruleId":"a/b/c"},
        {"ruleId":"a/c"},
        {"ruleId":"a/b","ruleIndex":0},
        // A place that contradicts the id.
        {"ruleId":"a","ruleIndex":1},
        {"ruleId":"a/b","rule":{"index":0,"toolComponent":{"name":"pack"}}},
        {"rule":{"id":"a/b","toolComponent":{"name":"pack"}}}
    ]);
    assert_eq!(
        levels_of_parts(&json!([]), &results),
        [
            "error", "error", "error", "note", "note", "note", "none", "none"
        ]
    );

    let results = json!([
        {"ruleId":"a"},
        {"ruleId":"a/b"},
        {"rule":{"id":"a/b","toolComponent":{"name":"pack"}}}
    ]);
    let set =
        |descriptor: Value| json!([{"descriptor":descriptor,"configuration":{"level":"warning"}}]);
    let pack = json!({"index":0,"toolComponent":{"name":"pack"}});
    for (descriptor, expected) in [
        (json!({"id":"a"}), ["warning", "error", "none"]),
        (json!({"id":"a/b"}), ["note", "warning", "none"]),
        (pack, ["note", "error", "warning"]),
    ] {
        let levels = levels_of_parts(&set(descriptor.clone()), &results);
        assert_eq!(levels, expected, "{descriptor}");
    }
}

/// Provenance: PLAT-2576
#[trace("FR-034-AC-45")]
#[test]
fn a_sarif_location_gets_its_path_from_the_files_of_the_run_or_is_counted() {
    let place = |artifact: Value| {
        json!({"ruleId":"r","locations":[{"physicalLocation":{
            "artifactLocation":artifact,"region":{"startLine":3}}}]})
    };
    let results = json!([
        place(json!({"index":1})),
        place(json!({"uri":"own.c","index":1})),
        place(json!({"index":2})),
        place(json!({"index":9})),
        place(json!({"index":-1})),
        {"ruleId":"r","locations":[{"logicalLocations":[{"name":"main"}]}]},
        {"ruleId":"r"}
    ]);
    let log = json!({"runs":[{
        "tool":{"driver":{"name":"x"}},
        "artifacts":[{"location":{"uri":"a.c"}}, {"location":{"uri":"b.c"}}, {"length":4}],
        "results":results}]});
    let parsed = parse_sarif(&log.to_string()).unwrap();
    let places: Vec<_> = parsed
        .findings
        .iter()
        .map(|finding| (finding.path.as_deref(), finding.line))
        .collect();
    assert_eq!(
        places,
        [
            (Some("b.c"), Some(3)),
            (Some("own.c"), Some(3)),
            (None, Some(3)),
            (None, Some(3)),
            (None, Some(3)),
            (None, None),
            (None, None)
        ]
    );
    let named = parsed.unrepresented.unwrap();
    assert_eq!(named.len(), 1, "{named:?}");
    assert_eq!(named[0].state, "location without a file");
    assert!(named[0].reason.contains("names no file: 4;"), "{named:?}");
}

#[trace("FR-034-AC-41")]
#[test]
fn sarif_results_with_further_locations_are_counted() {
    let place = |uri: &str| json!({"physicalLocation":{"artifactLocation":{"uri":uri}}});
    let tool = json!({"driver":{"name":"x"}});
    let one = json!({"ruleId":"r","locations":[place("a.c")]});
    let two = json!({"ruleId":"r","locations":[place("a.c"),place("b.c")]});
    let parsed = parse_sarif(&sarif(&tool, &json!([one, two]))).unwrap();
    assert_eq!(parsed.findings.len(), 2);
    let named = parsed.unrepresented.unwrap();
    assert_eq!(named.len(), 1, "{named:?}");
    assert_eq!(named[0].state, "further locations");
    assert!(
        named[0].reason.contains("more than one location: 1;"),
        "{named:?}"
    );
    let parsed = parse_sarif(&sarif(&tool, &json!([one]))).unwrap();
    assert!(parsed.unrepresented.is_none());
}

#[trace("FR-034-AC-28")]
#[test]
fn a_sarif_run_that_failed_or_lists_no_results_is_refused_in_its_own_words() {
    let run = |members: &Value| {
        let mut run = json!({"tool":{"driver":{"name":"x","rules":[{"id":"r1"}]}},"results":[]});
        for (key, value) in members.as_object().unwrap() {
            run[key] = value.clone();
        }
        json!({"version":"2.1.0","runs":[run]}).to_string()
    };
    let control = json!({"invocations":[{"executionSuccessful":true,"exitCode":1}]});
    assert!(parse_sarif(&run(&control)).is_ok());
    for (members, said) in [
        (
            json!({"invocations":[{"executionSuccessful":true},{"executionSuccessful":false,"exitCode":2,
                "toolExecutionNotifications":[{"level":"error","message":{"text":"out of memory"}}]}]}),
            "out of memory",
        ),
        (
            json!({"invocations":[{"executionSuccessful":false,"exitCode":2}]}),
            "exitCode 2",
        ),
        (
            json!({"results":[{"ruleId":"r1"}],"invocations":[{"executionSuccessful":false}]}),
            "executionSuccessful",
        ),
        (json!({"results":null}), "`results`"),
        (json!({"results":{}}), "`results`"),
        (
            json!({"externalPropertyFileReferences":{"results":[
                {"location":{"uri":"r.sarif-external-properties"},"itemCount":7}]}}),
            "r.sarif-external-properties",
        ),
        (
            json!({"externalPropertyFileReferences":{"invocations":[{"location":{"uri":"i.json"}}]}}),
            "i.json",
        ),
    ] {
        let error = parse_sarif(&run(&members)).unwrap_err().to_string();
        assert!(error.contains(said), "{members}: {error}");
    }
    let absent = r#"{"runs":[{"tool":{"driver":{"name":"x"}}}]}"#;
    let error = parse_sarif(absent).unwrap_err().to_string();
    assert!(error.contains("`results`"), "{error}");
    let inline = r#"{"runs":[{"tool":{"driver":{"name":"x"}},"results":[]}],
        "inlineExternalProperties":[{"results":[{"ruleId":"r1"}]}]}"#;
    let error = parse_sarif(inline).unwrap_err().to_string();
    assert!(error.contains("inlineExternalProperties"), "{error}");
}

#[trace("FR-034-AC-33")]
#[test]
fn the_rules_of_sarif_extensions_count_as_evaluated() {
    let count = |tool: Value| {
        parse_sarif(&sarif(&tool, &json!([])))
            .unwrap()
            .rules_evaluated
    };
    let pack = json!([{"name":"pack","rules":[{"id":"P0"},{"id":"P1"}]}]);
    let bare = json!([{"name":"pack"}]);
    for (tool, rules) in [
        (
            json!({"driver":{"name":"x","rules":[]},"extensions":pack}),
            Some(2),
        ),
        (json!({"driver":{"name":"x"},"extensions":pack}), Some(2)),
        (
            json!({"driver":{"name":"x","rules":[]},"extensions":bare}),
            Some(0),
        ),
        (json!({"driver":{"name":"x"},"extensions":bare}), None),
    ] {
        assert_eq!(count(tool.clone()), rules, "{tool}");
    }
}

#[trace("FR-034-AC-8")]
#[test]
fn a_cargo_audit_entry_without_an_advisory_is_kept_with_its_kind_and_package() {
    let parsed = parse_cargo_audit(
        r#"{"vulnerabilities":{"found":true,"count":1,"list":[
                {"advisory":{"title":"t"},"package":{"name":"b","version":"2.0.0"}}]},
            "warnings":{
                "yanked":[{"kind":"yanked","package":{"name":"a","version":"1.0.0"},"advisory":null}],
                "unmaintained":[{"advisory":{"id":"RUSTSEC-2020-0001"},"package":{"name":"c","version":"3.0.0"}}]}}"#,
    )
    .unwrap();
    let rows: Vec<_> = parsed
        .findings
        .iter()
        .map(|finding| {
            (
                finding.rule_id.as_str(),
                finding.severity.as_deref().unwrap(),
                finding.path.as_deref().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("unclassified", "vulnerability", "b@2.0.0"),
            ("unclassified", "yanked", "a@1.0.0"),
            ("RUSTSEC-2020-0001", "unmaintained", "c@3.0.0"),
        ]
    );
    assert_eq!(parsed.findings[0].message.as_deref(), Some("t"));
    for raw in [
        r#"{"vulnerabilities":{"list":["x"]}}"#,
        r#"{"vulnerabilities":{"list":[]},"warnings":{"yanked":[1]}}"#,
    ] {
        let error = parse_cargo_audit(raw).unwrap_err().to_string();
        assert!(error.contains("not an object"), "{raw}: {error}");
    }
}

/// Derived from a captured clean report, one change each.
#[trace("FR-034-AC-29")]
#[test]
fn a_cargo_audit_report_that_counts_more_than_it_lists_is_refused() {
    let real = include_str!("../../../../../tests/fixtures/evidence/cargo-audit-real.json");
    assert!(parse_cargo_audit(real).is_ok());
    let changed = |member: &str, value: &Value| {
        let mut report: Value = serde_json::from_str(real).unwrap();
        report[member] = value.clone();
        parse_cargo_audit(&report.to_string())
            .unwrap_err()
            .to_string()
    };
    for (vulnerabilities, said) in [
        (json!({"found":true,"count":3,"list":[]}), "3"),
        (json!({"found":true,"list":[]}), "found"),
        (
            json!({"found":true,"count":3,"list":[{"advisory":{"id":"RUSTSEC-1"}}]}),
            "3",
        ),
        (json!({"found":false,"count":0}), "`list`"),
        (json!({"found":false,"count":0,"list":null}), "`list`"),
    ] {
        let error = changed("vulnerabilities", &vulnerabilities);
        assert!(error.contains(said), "{vulnerabilities}: {error}");
    }
    let error = changed("warnings", &json!({"yanked":{"a":1}}));
    assert!(error.contains("yanked"), "{error}");
}

#[trace("FR-034-AC-31")]
#[test]
fn a_cargo_deny_row_or_count_that_cannot_be_read_is_refused() {
    let summary = r#"{"type":"summary","fields":{"bans":{"errors":0,"warnings":0}}}"#;
    assert!(parse_cargo_deny(summary).is_ok());
    let error = parse_cargo_deny(&format!("{{\"type\":\"diagnostic\"}}\n{summary}")).unwrap_err();
    assert!(error.to_string().contains("line 1"), "{error}");
    for counts in [
        json!({"errors":"1","warnings":0}),
        json!({"errors":0}),
        json!({"errors":0,"warnings":-1}),
    ] {
        let raw = json!({"type":"summary","fields":{"bans":counts}}).to_string();
        let error = parse_cargo_deny(&raw).unwrap_err().to_string();
        assert!(error.contains("bans"), "{counts}: {error}");
    }
}

#[trace("FR-036-AC-10")]
#[test]
fn a_failing_audit_line_is_a_finding_however_its_name_is_written() {
    let one = |line: &str| {
        let mut findings = parse_audit_script(&format!("deps: OK\n{line}\n"))
            .unwrap()
            .findings;
        assert_eq!(findings.len(), 1, "{line}");
        findings.remove(0)
    };
    let control = one("layering: FAIL - core imports cli (FR-036-AC-6)");
    assert_eq!(
        control.trace_ids.as_deref(),
        Some(["FR-036-AC-6".to_owned()].as_slice())
    );
    for (line, name) in [
        (
            "layering: FAILED - core imports cli (FR-036-AC-6)",
            "layering",
        ),
        (
            "layering/core: FAIL - core imports cli (FR-036-AC-6)",
            "layering/core",
        ),
        (
            "no cycles: FAIL - core imports cli (FR-036-AC-6)",
            "no cycles",
        ),
        (
            "* layering: FAIL - core imports cli (FR-036-AC-6)",
            "layering",
        ),
        ("a: b: FAIL - core imports cli (FR-036-AC-6)", "a: b"),
        (
            "\u{1b}[31mlayering: FAIL\u{1b}[0m - core imports cli (FR-036-AC-6)",
            "layering",
        ),
        (
            "layering: failed - core imports cli (FR-036-AC-6)",
            "layering",
        ),
        (
            "layering: BROKEN \u{2014} core imports cli (FR-036-AC-6)",
            "layering",
        ),
    ] {
        let finding = one(line);
        let same = Finding {
            rule_id: name.to_owned(),
            ..control.clone()
        };
        assert_eq!(finding, same, "{line}");
    }
}

#[trace("FR-036-AC-10")]
#[test]
fn a_failure_without_a_name_is_kept_as_unclassified_with_its_line() {
    for line in [
        "Forbidden modules BROKEN",
        "layering FAILED",
        "error no-circular: a.js -> b.js",
        "not ok 3 - layering",
        "\u{2718} layering",
        "make: *** [Makefile:10: ci] Error 2",
        "ERROR: cannot open the workspace",
        "error[E0432]: unresolved import",
        "Traceback (most recent call last):",
        "thread 'main' panicked at src/main.rs:3:5:",
        "deps: OK, layering: FAIL",
    ] {
        let parsed = parse_audit_script(&format!("deps: OK\n{line}\n")).unwrap();
        assert_eq!(parsed.findings.len(), 1, "{line}");
        assert_eq!(parsed.findings[0].rule_id, "unclassified", "{line}");
        assert_eq!(parsed.findings[0].message.as_deref(), Some(line));
        let evaluated = 1 + u64::from(line.starts_with("deps: OK"));
        assert_eq!(parsed.rules_evaluated, Some(evaluated), "{line}");
    }
}

#[trace("FR-036-AC-11")]
#[test]
fn audit_output_that_breaks_off_inside_a_verdict_is_refused() {
    for cut in [
        "check_b:",
        "check_b: ",
        "check_b: F",
        "check_b: FA",
        "check_b: FAI",
        "check_b: FAILE",
        "check_b: FAILUR",
        "check_b: BROKE",
        "check_b: NOT",
        "check_b: O",
    ] {
        let error = parse_audit_script(&format!("check_a: OK\n{cut}"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("line 2"), "{cut:?}: {error}");
    }
    for whole in ["check_b: OK", "7 checks", "note: see the log"] {
        let raw = format!("check_a: OK\n{whole}");
        assert!(parse_audit_script(&raw).is_ok(), "{whole}");
    }
}

#[trace("FR-033-AC-23")]
#[test]
fn an_agent_eval_result_without_an_id_is_refused() {
    let raw = |second: &Value| json!({"results":[{"id":"TC-EV-1","ok":true}, second]}).to_string();
    assert!(parse_agent_eval(&raw(&json!({"id":"TC-EV-2","ok":false}))).is_ok());
    for second in [
        json!({"ok":false}),
        json!({"id":"","ok":false}),
        json!({"id":7,"ok":false}),
    ] {
        let error = parse_agent_eval(&raw(&second)).unwrap_err().to_string();
        assert!(error.contains("result 2"), "{second}: {error}");
    }
}

/// Derived from a captured report, one change each.
#[trace("FR-033-AC-25")]
#[test]
fn an_agent_eval_report_whose_totals_do_not_match_its_results_is_refused() {
    let real: Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/evidence/agent-eval-real.json"
    ))
    .unwrap();
    let whole = parse_agent_eval(&real.to_string()).unwrap();
    assert_eq!(whole.unrepresented, None);
    for (pointer, value, said) in [
        ("/aggregates/successRate", json!("1/2"), "\"1/2\""),
        ("/aggregates/successRate", json!("0/1"), "1/1"),
        ("/ok", json!(false), "`ok: false`"),
        ("/results/0/passRate", json!("0/0"), "ran 0 times"),
    ] {
        let mut report = real.clone();
        *report.pointer_mut(pointer).unwrap() = value.clone();
        let error = parse_agent_eval(&report.to_string())
            .unwrap_err()
            .to_string();
        assert!(error.contains(said), "{pointer} {value}: {error}");
    }
    let mut unread = real.clone();
    unread["results"][0]["passRate"] = json!("most");
    let result = parse_agent_eval(&unread.to_string()).unwrap();
    assert_eq!(result.entries[0].score, None);
    let named = &result.unrepresented.unwrap()[0];
    assert_eq!(named.symbol, "TC-EV-057");
    assert!(named.reason.contains("\"most\""), "{}", named.reason);
}

/// Derived from a captured report.
#[trace("FR-033-AC-24")]
#[test]
fn a_cargo_mutants_report_names_the_mutants_that_no_entry_shows() {
    let real: Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/evidence/cargo-mutants-real.json"
    ))
    .unwrap();
    let named = |report: &Value| {
        parse_cargo_mutants(&report.to_string())
            .unwrap()
            .unrepresented
            .into_iter()
            .flatten()
            .map(|left| format!("{} {}: {}", left.symbol, left.state, left.reason))
            .collect::<Vec<_>>()
    };
    assert_eq!(named(&real), [] as [&str; 0]);

    for (member, count) in [("unviable", 1), ("success", 1), ("total_mutants", 13)] {
        let mut report = real.clone();
        report[member] = json!(count);
        let error = parse_cargo_mutants(&report.to_string())
            .unwrap_err()
            .to_string();
        assert!(error.contains("not complete"), "{member}: {error}");
    }

    let missed = real["outcomes"][1].clone();
    let mut report = real.clone();
    report.as_object_mut().unwrap().remove("end_time");
    let outcomes = report["outcomes"].as_array_mut().unwrap();
    for summary in ["Unviable", "Unviable", "Success"] {
        let mut outcome = missed.clone();
        outcome["summary"] = json!(summary);
        outcomes.push(outcome);
    }
    outcomes.extend(std::iter::repeat_n(missed, 30));
    let named = named(&report);
    assert_eq!(named.len(), 4, "{named:#?}");
    // The function has three missed mutants in the captured report.
    assert_eq!(
        named[0],
        "src/lib.rs::add more survivors: surviving mutants that the entry does not list: 8"
    );
    assert!(named[1].contains("does not state that the run ended"));
    assert!(named[2].contains("unviable") && named[2].ends_with(": 2"));
    assert!(named[3].contains("built only") && named[3].ends_with(": 1"));

    let survivors = vec![json!({"line": 1, "mutation": "m"}); 26];
    let entries = json!({"entries": [
        {"symbol": "a.rs::f", "outcome": "fail", "survivors": survivors}
    ]});
    let left = parse_entries(&entries.to_string()).unwrap().unrepresented;
    assert!(left.unwrap()[0].reason.ends_with(": 1"));
}

/// Derived from a captured report, one change each.
#[trace("FR-033-AC-23")]
#[test]
fn a_cargo_mutants_report_that_was_cut_or_not_read_whole_is_refused() {
    let real: Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/evidence/cargo-mutants-real.json"
    ))
    .unwrap();
    assert!(parse_cargo_mutants(&real.to_string()).is_ok());
    for (pointer, value, said) in [
        ("/outcomes/0/summary", json!("Failure"), "baseline"),
        ("/end_time", Value::Null, "end_time"),
        ("/missed", json!(7), "missed"),
        ("/outcomes/1/scenario", json!(5), "outcome 2"),
        ("/outcomes/1/summary", json!("Unheard"), "Unheard"),
    ] {
        let mut report = real.clone();
        *report.pointer_mut(pointer).unwrap() = value;
        let error = parse_cargo_mutants(&report.to_string())
            .unwrap_err()
            .to_string();
        assert!(error.contains(said), "{pointer}: {error}");
    }
    let mut outside = real.clone();
    let mutant = outside.pointer_mut("/outcomes/1/scenario/Mutant").unwrap();
    mutant["function"] = Value::Null;
    let file = mutant["file"].as_str().unwrap().to_owned();
    let entries = parse_cargo_mutants(&outside.to_string()).unwrap().entries;
    assert!(entries.iter().any(|entry| entry.symbol.as_str() == file));
}
