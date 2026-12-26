// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Quoin's own JSON: the normalized `entries` (FR-033-AC-14) and the binding
//! graph (FR-030). What is accepted is read whole, and a graph that is written
//! back loses nothing.

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_entries;
use quoin_evidence::paths::bindings_path;
use quoin_evidence::store::{read_bindings, write_bindings};
use quoin_evidence::{EvidenceSource as _, MemoryEvidence};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

pub(crate) fn check_entries(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut want = Vec::new();
    let mut entries = Vec::new();
    let mut must_refuse = false;
    for number in 0..choices.below(6) {
        let symbol = format!("t{number}");
        let (written, outcome) = choices.pick(&[
            ("pass", Outcome::Pass),
            ("fail", Outcome::Fail),
            ("error", Outcome::Error),
            ("skip", Outcome::Skip),
        ]);
        let mut entry = json!({ "symbol": symbol, "outcome": written });
        let mut path = None;
        match choices.below(16) {
            15 => {
                entry["outcome"] = json!(choices.pick(&["passed", "Pass", "FAIL", "", "unknown"]));
                must_refuse = true;
            }
            14 => {
                entry = json!({ "symbol": symbol });
                must_refuse = true;
            }
            13 => {
                entry = json!({ "outcome": written });
                must_refuse = true;
            }
            12 => {
                entry["result"] = json!("fail");
                must_refuse = true;
            }
            10 | 11 => {
                entry["path"] = json!("tests/a.rs");
                path = Some("tests/a.rs".to_owned());
            }
            _ => {}
        }
        entries.push(entry);
        want.push((symbol, outcome, path));
    }
    let mut text = json!({ "entries": entries }).to_string();
    if choices.one_in(8) {
        // A member named twice in one object: the first of the two is the one a
        // reader that keeps the last loses.
        let again = if choices.one_in(2) {
            let first = &text[1..];
            Some(format!("{{\"entries\":[],{first}"))
        } else if text.contains("\"symbol\":\"t0\"") {
            Some(text.replacen(
                "\"symbol\":\"t0\"",
                "\"symbol\":\"zz\",\"symbol\":\"t0\"",
                1,
            ))
        } else {
            None
        };
        if let Some(again) = again {
            checked.has("repeated member");
            text = again;
            must_refuse = true;
        }
    }
    if choices.one_in(8) {
        text.truncate(choices.place(text.len()));
        must_refuse = true;
    }
    let read = parse_entries(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let entries = result.entries.into_iter();
        let entries =
            entries.map(|entry| (entry.symbol.as_str().to_owned(), entry.outcome, entry.path));
        entries.collect::<Vec<_>>()
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}

pub(crate) fn check_bindings(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut bindings = Vec::new();
    for number in 0..choices.below(4) {
        let symbols: Vec<String> = (0..choices.below(4)).map(|n| format!("t{n}")).collect();
        let mut binding = json!({
            "obligation": format!("FR-1-AC-{number}"),
            "suite": "SUITE-1",
            "symbols": symbols,
        });
        // As this version writes it; an older store has neither member.
        if !symbols.is_empty() && choices.one_in(2) {
            checked.has("origins");
            let origins = [
                "tagged",
                "untagged",
                "absent-criterion-tagged",
                "absent",
                "lost",
                "lost-tagged",
            ];
            binding["origins"] = symbols
                .iter()
                .map(|symbol| (symbol.clone(), json!(choices.pick(&origins))))
                .collect::<serde_json::Map<_, _>>()
                .into();
            binding["files"] = json!({ "t0": ["tests/a.rs"] });
        }
        bindings.push(binding);
    }
    let mut graph = json!({ "schemaVersion": 1, "bindings": bindings });
    let mut must_refuse = false;
    match choices.below(10) {
        8 => {
            checked.has("another version");
            graph["schemaVersion"] = json!(choices.pick(&[2, 0, 3, 99]));
            must_refuse = true;
        }
        9 => {
            checked.has("unknown member");
            graph["later"] = json!(true);
            must_refuse = true;
        }
        6 | 7 => {
            checked.has("no graph");
            let spoil = [
                ("schemaVersion", Value::Null),
                ("bindings", json!({})),
                ("schemaVersion", json!("1")),
            ];
            let (member, value) = &spoil[choices.below(spoil.len())];
            graph[*member] = value.clone();
            must_refuse = true;
        }
        _ => {}
    }
    let mut text = graph.to_string();
    if choices.one_in(8) {
        text.truncate(choices.place(text.len()));
        must_refuse = true;
    }
    let mut store = MemoryEvidence::new().with_file(bindings_path(), text.clone());
    let read = read_bindings(&store).map_err(|error| error.to_string());
    let read = read.and_then(|graph| {
        write_bindings(&mut store, &graph.bindings).map_err(|error| error.to_string())?;
        let written = store
            .read(&bindings_path())
            .map_err(|error| error.to_string())?;
        serde_json::from_str::<Value>(&written.unwrap_or_default()).map_err(|it| it.to_string())
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&graph));
    checked
}
