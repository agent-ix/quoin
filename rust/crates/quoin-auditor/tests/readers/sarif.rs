// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! SARIF: every result of every run is a finding, and a scan that failed is
//! refused (FR-034-AC-1, AC-3, AC-4).

use quoin_evidence::adapters::parse_sarif;
use serde_json::{Value, json};

use crate::choices::{Checked, Choices};

/// Rule, message and line of each finding, and the rules evaluated.
type Read = (Vec<(Option<String>, String, Option<u64>)>, Option<u64>);

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut findings = Vec::new();
    let mut evaluated = None;
    let mut must_refuse = false;
    let mut runs = Vec::new();
    for run in 0..=choices.below(3) {
        let rules: Vec<String> = (0..choices.below(4))
            .map(|n| format!("r{run}.{n}"))
            .collect();
        let mut driver = json!({ "name": "scanner", "version": "1.0.0" });
        // A driver that states no rules says nothing about their number.
        if !rules.is_empty() || choices.one_in(3) {
            driver["rules"] = rules.iter().map(|id| json!({ "id": id })).collect();
            evaluated = Some(evaluated.unwrap_or(0) + rules.len() as u64);
        }
        let mut results = Vec::new();
        for number in 0..choices.below(4) {
            let (result, rule) = result(&mut choices, &mut checked, &rules, number);
            let message = format!("finding {run}.{number}");
            let line = choices.one_in(2).then_some(7);
            let mut result = result;
            result["message"] = json!({ "text": message });
            result["level"] = json!(choices.pick(&["error", "warning", "note"]));
            result["locations"] = json!([{ "physicalLocation": {
                "artifactLocation": { "uri": "src/a.rs" },
                "region": line.map(|line| json!({ "startLine": line })),
            }}]);
            results.push(result);
            findings.push((rule, message, line));
        }
        let mut object = json!({ "tool": { "driver": driver } });
        match choices.below(12) {
            11 => {
                checked.ticket("PLAT-2576", "no results stated");
                must_refuse = true;
            }
            10 => {
                checked.ticket("PLAT-2576", "no results stated");
                object["results"] = Value::Null;
                must_refuse = true;
            }
            _ => object["results"] = json!(results),
        }
        match choices.below(8) {
            6 => object["invocations"] = json!([{ "executionSuccessful": true }]),
            7 => {
                checked.ticket("PLAT-2597", "failed run");
                object["invocations"] = json!([{ "executionSuccessful": false }]);
                must_refuse = true;
            }
            _ => {}
        }
        runs.push(object);
    }
    if findings.is_empty() && !must_refuse {
        checked.has("clean scan");
    }
    let text = json!({ "version": "2.1.0", "runs": runs }).to_string();
    let want: Read = (findings, evaluated);
    let read = parse_sarif(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let known: Vec<_> = want.0.iter().map(|(rule, ..)| rule.is_some()).collect();
        let found = result.findings.into_iter().enumerate().map(|(at, found)| {
            // Where the report names no rule, any name will do.
            let is_known = known.get(at).copied().unwrap_or(true);
            let rule = is_known.then_some(found.rule_id);
            (rule, found.message.unwrap_or_default(), found.line)
        });
        (found.collect(), result.rules_evaluated)
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}

/// A result without its message, and the rule that it is about.
fn result(
    choices: &mut Choices<'_>,
    checked: &mut Checked,
    rules: &[String],
    number: usize,
) -> (Value, Option<String>) {
    let own = format!("own.{number}");
    let index = choices.below(4);
    let listed = rules.get(index).cloned();
    match (choices.below(8), listed) {
        (4, _) => (json!({ "rule": { "id": own } }), Some(own)),
        (5, Some(listed)) => {
            checked.ticket("PLAT-2576", "rule by its index");
            (json!({ "ruleIndex": index }), Some(listed))
        }
        (6, Some(listed)) => {
            checked.ticket("PLAT-2576", "rule by its index");
            (json!({ "rule": { "index": index } }), Some(listed))
        }
        (7, _) => {
            checked.ticket("PLAT-2576", "no rule named");
            (json!({}), None)
        }
        _ => (json!({ "ruleId": own }), Some(own)),
    }
}
