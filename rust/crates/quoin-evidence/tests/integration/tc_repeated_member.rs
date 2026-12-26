// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An object that names a member twice is refused by every adapter that reads
//! JSON (FR-033-AC-45). A reader that keeps the last of two members turns
//! `"outcome":"fail","outcome":"pass"` into a pass.

use ix_trace_rs::trace;
use quoin_evidence::EvidenceError;
use quoin_evidence::adapters::{
    PROTOCOL, parse_agent_eval, parse_cargo_audit, parse_cargo_deny, parse_cargo_mutants,
    parse_contract_conformance, parse_entries, parse_gremlins, parse_osv_scanner,
    parse_sarif, parse_sbom, parse_stryker,
};

type Reader = fn(&str) -> Result<(), EvidenceError>;

macro_rules! reader {
    ($parse:ident) => {{
        fn read(raw: &str) -> Result<(), EvidenceError> {
            $parse(raw).map(drop)
        }
        read as Reader
    }};
}

fn osv(report: &str) -> Result<(), EvidenceError> {
    let result = format!(
        r#"{{"protocol":"engineering-assurance.producer-execution-result/v1","producer":{{"name":"osv-scanner"}},"state":{{"kind":"completed","observation":{{"exitCode":0}}}},"artifacts":[{{"role":"advisory-report","path":"out/osv.json","byteLength":{}}}]}}"#,
        report.len()
    );
    parse_osv_scanner(&result, Some(report)).map(drop)
}

fn osv_result(result: &str) -> Result<(), EvidenceError> {
    let report = r#"{"results":[{"packages":[{"package":{"name":"a","version":"1"},"vulnerabilities":[]}]}]}"#;
    parse_osv_scanner(result, Some(report)).map(drop)
}

/// The reader, its adapter name, a document that repeats `member`, and `member`.
fn cases() -> Vec<(&'static str, Reader, String, &'static str)> {
    let conformance = format!(r#"{{"protocol":"{PROTOCOL}","protocol":"other/v1"}}"#);
    vec![
        (
            "entries",
            reader!(parse_entries),
            r#"{"entries":[{"symbol":"a","outcome":"fail","outcome":"pass"}]}"#.to_owned(),
            "outcome",
        ),
        (
            "cargo-mutants",
            reader!(parse_cargo_mutants),
            r#"{"outcomes":[{"scenario":"Baseline","summary":"Success"}],"outcomes":[]}"#.to_owned(),
            "outcomes",
        ),
        (
            "agent-eval",
            reader!(parse_agent_eval),
            r#"{"results":[],"results":[]}"#.to_owned(),
            "results",
        ),
        (
            "osv-scanner",
            osv as Reader,
            r#"{"results":[],"results":[]}"#.to_owned(),
            "results",
        ),
        (
            "osv-scanner",
            osv_result as Reader,
            r#"{"protocol":"engineering-assurance.producer-execution-result/v1","protocol":"other/v1"}"#.to_owned(),
            "protocol",
        ),
        (
            "sbom",
            reader!(parse_sbom),
            r#"{"bomFormat":"CycloneDX","components":[],"components":[]}"#.to_owned(),
            "components",
        ),
        (
            "sarif",
            reader!(parse_sarif),
            r#"{"runs":[],"runs":[]}"#.to_owned(),
            "runs",
        ),
        (
            "cargo-audit",
            reader!(parse_cargo_audit),
            r#"{"vulnerabilities":{"list":[]},"vulnerabilities":{"list":[]}}"#.to_owned(),
            "vulnerabilities",
        ),
        (
            "cargo-deny",
            reader!(parse_cargo_deny),
            r#"{"type":"summary","type":"diagnostic"}"#.to_owned(),
            "type",
        ),
        (
            "contract-conformance",
            reader!(parse_contract_conformance),
            conformance,
            "protocol",
        ),
        (
            "stryker",
            reader!(parse_stryker),
            r#"{"schemaVersion":"1.0.0","schemaVersion":"1.0.0","files":{}}"#.to_owned(),
            "schemaVersion",
        ),
        (
            "gremlins",
            reader!(parse_gremlins),
            r#"{"schema_version":1,"schema_version":1}"#.to_owned(),
            "schema_version",
        ),
        // Repeated one level down.
        (
            "entries",
            reader!(parse_entries),
            r#"{"entries":[{"symbol":"a","outcome":"pass"},{"symbol":"b","symbol":"c","outcome":"pass"}]}"#
                .to_owned(),
            "symbol",
        ),
        (
            "sarif",
            reader!(parse_sarif),
            r#"{"runs":[{"results":[],"results":[{"ruleId":"x"}]}]}"#.to_owned(),
            "results",
        ),
        (
            "cargo-deny",
            reader!(parse_cargo_deny),
            r#"{"type":"diagnostic","fields":{"code":"a","code":"b"}}"#.to_owned(),
            "code",
        ),
    ]
}

#[trace("FR-033-AC-45")]
#[test]
fn a_json_report_without_repeated_members_is_still_read_by_each_adapter() {
    let conformance = format!(
        r#"{{"protocol":"{PROTOCOL}","corpus_id":"c","operation":"o","fixture_id":"f","status":"match","trace_ids":["FR-1-AC-1"]}}"#
    );
    let clean = [
        (
            "entries",
            reader!(parse_entries),
            r#"{"entries":[{"symbol":"a","outcome":"pass"}]}"#.to_owned(),
        ),
        (
            "cargo-mutants",
            reader!(parse_cargo_mutants),
            r#"{"outcomes":[{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"MissedMutant"}]}"#.to_owned(),
        ),
        (
            "agent-eval",
            reader!(parse_agent_eval),
            r#"{"results":[{"id":"a"}]}"#.to_owned(),
        ),
        (
            "osv-scanner",
            osv as Reader,
            r#"{"results":[{"packages":[{"package":{"name":"a","version":"1"},"vulnerabilities":[]}]}]}"#.to_owned(),
        ),
        (
            "sbom",
            reader!(parse_sbom),
            r#"{"bomFormat":"CycloneDX","components":[]}"#.to_owned(),
        ),
        (
            "sarif",
            reader!(parse_sarif),
            r#"{"runs":[{"tool":{"driver":{"name":"x"}},"results":[]}]}"#.to_owned(),
        ),
        (
            "cargo-audit",
            reader!(parse_cargo_audit),
            r#"{"vulnerabilities":{"found":false,"list":[]}}"#.to_owned(),
        ),
        (
            "cargo-deny",
            reader!(parse_cargo_deny),
            include_str!("../fixtures/cargo-deny-clean-real.jsonl").to_owned(),
        ),
        (
            "contract-conformance",
            reader!(parse_contract_conformance),
            conformance,
        ),
        (
            "stryker",
            reader!(parse_stryker),
            include_str!("../fixtures/stryker-10.2.0.json").to_owned(),
        ),
        (
            "gremlins",
            reader!(parse_gremlins),
            include_str!("../fixtures/go/gremlins-scale.json").to_owned(),
        ),
    ];
    for (adapter, read, document) in clean {
        assert!(read(&document).is_ok(), "{adapter} rejected its clean control");
    }

    // cargo-mutants ignores unknown metadata. Its typed reader already accepts
    // this depth, so the duplicate-name scan must finish without the default
    // serde_json recursion limit rejecting it first.
    let mut deep_metadata = String::from(
        r#"{"outcomes":[{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"CaughtMutant"},{"scenario":{"Mutant":{"file":"src/lib.rs","function":{"function_name":"target"}}},"summary":"MissedMutant"}],"metadata":"#,
    );
    deep_metadata.push_str(&"[".repeat(256));
    deep_metadata.push('0');
    deep_metadata.push_str(&"]".repeat(256));
    deep_metadata.push('}');
    assert!(
        parse_cargo_mutants(&deep_metadata).is_ok(),
        "the duplicate scan must preserve the typed reader's accepted depth"
    );
}

#[trace("FR-033-AC-45")]
#[test]
fn a_json_report_beyond_the_adapter_nesting_limit_is_refused() {
    let document = format!(
        r#"{{"entries":[],"metadata":{}}}"#,
        format!("{}null{}", "[".repeat(1001), "]".repeat(1001))
    );
    let refusal = parse_entries(&document).unwrap_err().to_string();
    assert!(
        refusal.contains("JSON member scan could not complete"),
        "unexpected refusal: {refusal}"
    );
}

#[trace("FR-033-AC-45")]
#[test]
fn an_object_that_repeats_a_member_is_refused_by_every_json_adapter() {
    for (adapter, read, document, member) in cases() {
        let refusal = read(&document).unwrap_err().to_string();
        assert!(
            refusal.starts_with(&format!("{adapter}: ")),
            "{adapter}: {refusal}"
        );
        assert!(
            refusal.contains(&format!("member `{member}` is repeated")),
            "{adapter} refused {document} as {refusal}"
        );
    }
}
