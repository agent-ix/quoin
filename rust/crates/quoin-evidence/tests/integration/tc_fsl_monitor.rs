// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Offline admission of FSL monitor output (FR-277).

use ix_trace_rs::trace;
use quoin_evidence::SymbolId;
use quoin_evidence::adapters::{parse_fsl_monitor, validate_monitor_log};
use serde_json::{Value, json};

const LOG: &str = "{\"observation\":{\"sample\":{\"kind\":{\"integer\":\"0\"},\"actor\":{\"kind\":\"string\",\"text\":\"u1\"},\"item\":{\"kind\":\"string\",\"text\":\"r1\"},\"action\":{\"kind\":\"string\",\"text\":\"read\"},\"classification\":{\"kind\":\"string\",\"text\":\"health\"}}},\"stamp\":\"0\"}\n{\"end\":true}\n";

fn clause(name: &str, category: &str) -> Value {
    let settled = matches!(category, "success" | "violation");
    json!({
        "clause": name,
        "settled": settled,
        "category": category,
        "basis": "closed-scope",
        "disposition": { "category": category },
        "settlement": if settled {
            json!({ "step": "1", "trigger": "decided", "basis": "closed-scope", "horizon": "0", "position": "0" })
        } else {
            json!({ "step": "1", "trigger": "finish" })
        }
    })
}

fn summary(clauses: Vec<Value>) -> String {
    json!({
        "format": "filament.monitor-summary/1",
        "clauses": clauses,
        "records": 2,
        "refused": 0
    })
    .to_string()
}

#[trace("FR-277-AC-4")]
#[test]
fn producer_unrepresentable_category_is_an_error() {
    let parsed = parse_fsl_monitor(&summary(vec![clause("Limited", "incomplete")]), LOG)
        .expect("incomplete is a category the request trace cannot produce");

    assert_eq!(parsed.entries.len(), 1);
    assert_eq!(
        parsed.entries[0].symbol,
        SymbolId::new("fsl-monitor:Limited")
    );
    assert_eq!(
        parsed.entries[0].outcome,
        quoin_evidence::types::Outcome::Error
    );
}

#[trace("FR-277-AC-5", "FR-277-AC-8")]
#[test]
fn malformed_log_and_summary_shapes_are_refused() {
    let valid = summary(vec![clause("Access", "success")]);
    let cases = [
        (
            valid.as_str(),
            "{\"observation\":{\"sample\":{\"kind\":{\"integer\":\"0\"},\"actor\":{\"kind\":\"string\",\"text\":\"u1\"},\"item\":{\"kind\":\"string\",\"text\":\"r1\"},\"action\":{\"kind\":\"string\",\"text\":\"read\"},\"classification\":{\"kind\":\"string\",\"text\":\"health\"}}},\"stamp\":\"0\"}\n",
            "end",
        ),
        (
            valid.as_str(),
            "{\"end\":true}\n{\"observation\":{}}\n",
            "observation",
        ),
        (
            valid.as_str(),
            "{\"checkpoint\":\"state.json\"}\n{\"end\":true}\n",
            "observation",
        ),
        (
            valid.as_str(),
            "{\"observation\":{},\"stamp\":\"0\"}\n{\"end\":true}\n",
            "observation envelope",
        ),
        (
            valid.as_str(),
            "{\"observation\":{\"sample\":{\"kind\":{\"integer\":\"0\"}}},\"stamp\":\"7\"}\n{\"end\":true}\n",
            "stamp",
        ),
        (
            valid.as_str(),
            "{\"observation\":{\"sample\":{\"kind\":{\"integer\":\"0\"},\"actor\":{\"kind\":\"string\",\"text\":\"u1\"},\"item\":{\"kind\":\"string\",\"text\":\"r1\"},\"action\":{\"kind\":\"string\",\"text\":\"read\"},\"classification\":{\"kind\":\"string\",\"text\":\"health\"}}},\"stamp\":\"0\"}\n{\"end\":true}\n{\"end\":true}\n",
            "observation",
        ),
        ("", LOG, "summary"),
        ("{\"format\":\"filament.monitor-summary/1\"", LOG, "JSON"),
        (
            "{\"format\":\"filament.monitor-event/1\",\"record\":0}",
            LOG,
            "format",
        ),
        (
            "{\"format\":\"wrong\",\"clauses\":[],\"records\":2,\"refused\":0}",
            LOG,
            "format",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":1}",
            LOG,
            "refused",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":3,\"refused\":0}",
            LOG,
            "line count",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":0,\"items\":[],\"registry\":[]}",
            LOG,
            "provider-item",
        ),
        (
            "{\"format\":\"filament.monitor-summary/1\",\"clauses\":[],\"records\":2,\"refused\":0,\"registry\":[]}",
            LOG,
            "provider-item",
        ),
    ];
    for (output, log, expected) in cases {
        let error = parse_fsl_monitor(output, log).expect_err("malformed input is refused");
        assert!(error.to_string().contains(expected), "{error}");
    }

    let duplicate_member = r#"{"format":"filament.monitor-summary/1","format":"filament.monitor-summary/1","clauses":[],"records":2,"refused":0}"#;
    let duplicate_error = parse_fsl_monitor(duplicate_member, LOG)
        .expect_err("duplicate JSON members are refused before interpretation");
    assert!(
        duplicate_error
            .to_string()
            .contains("duplicate JSON member")
    );

    let bad_disposition = summary(vec![json!({
        "clause": "Access", "settled": true, "category": "success", "basis": "closed-scope",
        "disposition": {"category":"violation"},
        "settlement": {"step":"1","trigger":"decided"}
    })]);
    assert!(parse_fsl_monitor(&bad_disposition, LOG).is_err());
    let empty_settlement = summary(vec![json!({
        "clause": "Access", "settled": true, "category": "success", "basis": "closed-scope",
        "disposition": {"category":"success"}, "settlement": {}
    })]);
    assert!(parse_fsl_monitor(&empty_settlement, LOG).is_err());
    let duplicate = summary(vec![
        clause("Access", "success"),
        clause("Access", "violation"),
    ]);
    assert!(parse_fsl_monitor(&duplicate, LOG).is_err());
}

#[trace("FR-277-AC-5", "FR-277-AC-7")]
#[test]
fn invalid_case_15_input_fails_the_shared_preflight() {
    let error = validate_monitor_log(
        "{\"observation\":{\"sample\":{\"kind\":{\"integer\":\"0\"},\"actor\":{\"kind\":\"string\",\"text\":\"u1\"},\"item\":{\"kind\":\"string\",\"text\":\"r1\"},\"action\":{\"kind\":\"string\",\"text\":\"read\"},\"classification\":{\"kind\":\"string\",\"text\":\"health\"}}},\"stamp\":\"0\"}\n{\"checkpoint\":\"rel.json\"}\n{\"end\":true}\n",
    )
    .expect_err("case 15 has a non-observation line");
    assert!(error.to_string().contains("observation"));
}
