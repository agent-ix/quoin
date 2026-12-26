// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A stored run or scan that is no monitoring session: it is read whole, or it
//! is named as skipped.

use quoin_evidence::paths::{RUNS_DIR, SCANS_DIR, record_path};
use quoin_evidence::store::{read_runs, read_scans};
use quoin_evidence::{MemoryEvidence, SuiteId};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

const AT: &str = "2026-03-02T09:00:00Z";

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let is_scan = choices.one_in(2);
    checked.has(if is_scan { "scan" } else { "run" });
    let list: Vec<Value> = (0..choices.below(4))
        .map(|number| {
            if is_scan {
                let mut finding = json!({ "ruleId": format!("rule-{number}") });
                if choices.one_in(2) {
                    finding["path"] = json!("src/a.rs");
                    finding["line"] = json!(number + 1);
                }
                finding
            } else {
                let outcome = choices.pick(&["pass", "fail", "error", "skip"]);
                json!({ "symbol": format!("t{number}"), "outcome": outcome })
            }
        })
        .collect();
    let member = if is_scan { "findings" } else { "entries" };
    let mut record = json!({
        "schemaVersion": 1,
        "suite": "SUITE-1",
        "tool": "runner 1",
        "timestamp": AT,
        member: list,
    });
    let mut must_refuse = false;
    match choices.below(12) {
        6 => {
            checked.has("another version");
            record["schemaVersion"] = json!(choices.pick(&[0, 2, 99]));
            must_refuse = true;
        }
        7 => {
            checked.has("unknown member");
            record["later"] = json!(true);
            must_refuse = true;
        }
        8 => {
            checked.has("another suite");
            record["suite"] = json!("SUITE-2");
            must_refuse = true;
        }
        9 => {
            checked.has("another time");
            record["timestamp"] = json!("2026-03-02T09:00:01Z");
            must_refuse = true;
        }
        10 => {
            checked.has("member missing");
            let gone = choices.pick(&["schemaVersion", "suite", "tool", "timestamp", member]);
            record.as_object_mut().expect("an object").remove(gone);
            must_refuse = true;
        }
        _ => {}
    }
    let mut text = record.to_string();
    if choices.one_in(8) {
        text.truncate(choices.place(text.len()));
        must_refuse = true;
    }
    let suite = SuiteId::new("SUITE-1");
    let family = if is_scan { SCANS_DIR } else { RUNS_DIR };
    let path = record_path(family, &suite, AT);
    let store = MemoryEvidence::new().with_file(path.clone(), text.clone());
    let mut skipped = Vec::new();
    let records = if is_scan {
        read_scans(&store, &suite, &mut skipped)
            .map(|records| records.iter().map(serde_json::to_value).collect::<Vec<_>>())
    } else {
        read_runs(&store, &suite, &mut skipped)
            .map(|records| records.iter().map(serde_json::to_value).collect::<Vec<_>>())
    };
    let read = match records {
        Err(error) => Err(format!("the store cannot be read: {error}")),
        // Neither a record nor a name is a loss, which no refusal is.
        Ok(records) if records.is_empty() && skipped == [path] => Err("skipped".to_owned()),
        Ok(records) => Ok(records
            .into_iter()
            .map(|record| record.expect("a record is JSON"))
            .collect::<Vec<_>>()),
    };
    checked.compare(&text, &read, (!must_refuse).then_some(&vec![record]));
    checked
}
