// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! An object that names a member twice is refused by every adapter that reads
//! JSON (FR-033-AC-45). A reader that keeps the last of two members turns
//! `"outcome":"fail","outcome":"pass"` into a pass.

use ix_trace_rs::trace;
use quoin_evidence::EvidenceError;
use quoin_evidence::adapters::{
    PROTOCOL, parse_agent_eval, parse_cargo_audit, parse_cargo_deny, parse_cargo_mutants,
    parse_contract_conformance, parse_entries, parse_osv_scanner, parse_sarif, parse_sbom,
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
