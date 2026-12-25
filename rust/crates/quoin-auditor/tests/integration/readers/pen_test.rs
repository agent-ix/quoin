// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The penetration-test report: it is kept with its scope, tester, instants and
//! each finding with its reference and retest state, or it is refused
//! (FR-278-AC-1, AC-5, AC-13).

use quoin_evidence::adapters::parse_pen_test;
use quoin_evidence::types::{RetestState, SecurityTestEvidence};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

const INSTANTS: [(&str, &str); 3] = [
    ("2026-12-20T10:00:00Z", "2026-12-20T11:00:00Z"),
    ("2026-12-20T10:00:00.000Z", "2026-12-20T10:00:00.001Z"),
    ("2024-02-29T23:59:59Z", "2024-03-01T00:00:00Z"),
];

struct Finding {
    id: String,
    reference: String,
    retest: &'static str,
    severity: Option<&'static str>,
    message: Option<&'static str>,
}

/// What the requirement says is kept.
type Kept = (
    Vec<(String, Option<String>, Option<String>)>,
    Vec<String>,
    String,
    bool,
    (String, String),
    Vec<(String, String, RetestState)>,
);

fn state_of(word: &str) -> RetestState {
    match word {
        "open" => RetestState::Open,
        "closed" => RetestState::Closed,
        _ => RetestState::NotRetested,
    }
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let scope: Vec<String> = ["api://payments", "api://é", "日本 network"]
        .iter()
        .take(1 + choices.below(3))
        .map(|name| (*name).to_owned())
        .collect();
    let tester = choices
        .pick(&["independent-assessor", "Zoë 日本", " padded "])
        .to_owned();
    let independent = choices.one_in(2);
    let (started, ended) = choices.pick(&INSTANTS);
    let mut findings = Vec::new();
    for number in 0..choices.below(4) {
        findings.push(Finding {
            id: format!("PT-{number:03}"),
            reference: format!(
                "ix://agent-ix/quoin/spec/security/VULN-{}",
                number * 1_000_000_007
            ),
            retest: choices.pick(&["not_retested", "open", "closed"]),
            severity: choices.pick(&[None, Some("high"), Some("")]),
            message: choices.pick(&[
                None,
                Some("Input validation bypass"),
                Some("ünï\nsecond line"),
            ]),
        });
    }
    let kept: Kept = (
        findings
            .iter()
            .map(|it| {
                (
                    it.id.clone(),
                    it.severity.map(str::to_owned),
                    it.message.map(str::to_owned),
                )
            })
            .collect(),
        scope.clone(),
        tester.clone(),
        independent,
        (started.to_owned(), ended.to_owned()),
        findings
            .iter()
            .map(|it| (it.id.clone(), it.reference.clone(), state_of(it.retest)))
            .collect(),
    );
    if findings.is_empty() {
        checked.has("no finding");
    }
    let mut scope_json = json!(scope);
    let (mut tester_json, mut started_json, mut ended_json) =
        (json!(tester), json!(started), json!(ended));
    let mut independent_json = json!(independent);
    let mut schema = json!("pen-test-evidence-v1");
    let mut must_refuse = false;
    let mut cut = false;
    let mut remove = None;
    let mut extra = false;
    let mut finding_fault = None;
    match choices.below(22) {
        8 => {
            checked.has("empty scope");
            scope_json = json!([]);
            must_refuse = true;
        }
        9 => {
            checked.has("scope twice");
            scope_json = json!([scope[0], scope[0]]);
            must_refuse = true;
        }
        10 => {
            checked.has("blank tester");
            tester_json = json!(choices.pick(&["", "  ", "\t\n"]));
            must_refuse = true;
        }
        11 => {
            checked.has("blank scope entry");
            scope_json = json!([scope[0], " "]);
            must_refuse = true;
        }
        12 => {
            checked.has("end not after start");
            (started_json, ended_json) = if choices.one_in(2) {
                (json!(ended), json!(started))
            } else {
                (json!(started), json!(started))
            };
            must_refuse = true;
        }
        13 => {
            checked.has("no instant");
            started_json = json!(choices.pick(&[
                "yesterday",
                "2026-02-30T10:00:00Z",
                "2026-12-20T10:00:00+00:00",
                ""
            ]));
            must_refuse = true;
        }
        14 => {
            checked.has("another version");
            schema = json!(choices.pick(&["pen-test-evidence-v2", "", "fuzzing-evidence-v1"]));
            must_refuse = true;
        }
        15 => {
            checked.has("unknown field");
            extra = true;
            must_refuse = true;
        }
        16 => {
            checked.has("member missing");
            remove = Some(choices.pick(&[
                "scope",
                "tester",
                "independent",
                "startedAt",
                "endedAt",
                "findings",
            ]));
            must_refuse = true;
        }
        17 => {
            checked.has("wrong type");
            independent_json = json!(choices.pick(&["yes", "true"]));
            must_refuse = true;
        }
        18 => {
            checked.has("cut off");
            cut = true;
            must_refuse = true;
        }
        19 if !findings.is_empty() => {
            finding_fault = Some(choices.below(5));
            checked.has("broken finding");
            must_refuse = true;
        }
        20 => {
            checked.has("finding that is no object");
            finding_fault = Some(5);
            must_refuse = true;
        }
        _ => {}
    }
    let mut listed: Vec<Value> = findings
        .iter()
        .map(|it| {
            let mut finding = json!({
                "findingId": it.id,
                "vulnerabilityRef": it.reference,
                "retest": it.retest,
            });
            if let Some(severity) = it.severity {
                finding["severity"] = json!(severity);
            }
            if let Some(message) = it.message {
                finding["message"] = json!(message);
            }
            finding
        })
        .collect();
    match finding_fault {
        Some(0) => listed[0]["findingId"] = json!(" "),
        Some(1) => {
            listed[0]["vulnerabilityRef"] = json!(choices.pick(&[
                "VULN-1",
                "ix://agent-ix/quoin/security/VULN-1",
                "ix://a/b/spec/security/vuln-1",
                " ix://agent-ix/quoin/spec/security/VULN-1"
            ]))
        }
        Some(2) => listed[0]["retest"] = json!("fixed"),
        Some(3) => {
            let again = listed[0].clone();
            listed.push(again);
        }
        Some(4) => listed[0]["extra"] = json!(1),
        Some(_) => listed.push(json!(5)),
        None => {}
    }
    let mut report = json!({
        "schemaVersion": schema,
        "scope": scope_json,
        "tester": tester_json,
        "independent": independent_json,
        "startedAt": started_json,
        "endedAt": ended_json,
        "findings": listed,
    });
    if extra {
        report["notes"] = json!("free text");
    }
    if let (Some(name), Some(object)) = (remove, report.as_object_mut()) {
        object.remove(name);
    }
    let mut text = report.to_string();
    if cut {
        let mut at = choices.place(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    let read = parse_pen_test(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let findings = result
            .findings
            .into_iter()
            .map(|finding| (finding.rule_id, finding.severity, finding.message))
            .collect();
        match result.security_test {
            Some(SecurityTestEvidence::PenTest {
                scope,
                tester,
                independent,
                started_at,
                ended_at,
                findings: links,
            }) => (
                findings,
                scope,
                tester,
                independent,
                (started_at, ended_at),
                links
                    .into_iter()
                    .map(|link| (link.finding_id, link.vulnerability_ref, link.retest))
                    .collect(),
            ),
            _ => (
                findings,
                Vec::new(),
                String::new(),
                false,
                (String::new(), String::new()),
                Vec::new(),
            ),
        }
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&kept));
    checked
}
