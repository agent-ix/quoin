// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The log and summary of `fsl monitor`: every clause is stored as what it
//! came to, and a log or summary that is not whole is refused (FR-277-AC-1 to
//! AC-5, AC-8).

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_fsl_monitor;
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

/// The clauses with a verdict, and those that are still pending.
type Read = (Vec<(String, Outcome)>, Vec<String>);

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut log: Vec<String> = (0..choices.below(5))
        .map(|at| observation(at, "health"))
        .collect();
    let mut want: Read = (Vec::new(), Vec::new());
    let mut clauses = Vec::new();
    for number in 0..choices.below(5) {
        let (category, outcome) = choices.pick(&[
            ("success", Some(Outcome::Pass)),
            ("violation", Some(Outcome::Fail)),
            ("pending", None),
            ("undefined", Some(Outcome::Error)),
            ("indeterminate", Some(Outcome::Error)),
            ("incomplete", Some(Outcome::Error)),
            ("refusal", Some(Outcome::Error)),
            ("a-later-category", Some(Outcome::Error)),
            ("Success", Some(Outcome::Error)),
        ]);
        let name = format!("Clause{number}");
        clauses.push(clause(&name, category));
        let symbol = format!("fsl-monitor:{name}");
        match outcome {
            Some(outcome) => want.0.push((symbol, outcome)),
            None => want.1.push(symbol),
        }
    }
    let spoiled = if choices.one_in(2) {
        choices.below(12) + 1
    } else {
        0
    };
    let end = r#"{"end":true}"#.to_owned();
    let is_empty = log.is_empty();
    match spoiled {
        2 => log.push(end.clone()),
        3 if !is_empty => log.insert(0, end.clone()),
        4 => log.push(observation(log.len() + 1, "health")),
        5 => log.push(observation(log.len(), "Health")),
        6 => log.push("{\"observation\":".to_owned()),
        _ => {}
    }
    // The log's end marker, which case 1 leaves out.
    if spoiled != 1 {
        log.push(end);
    }
    let mut records = log.len();
    let mut refused = 0;
    match spoiled {
        7 => records += 1,
        8 => refused = 1,
        9 if !clauses.is_empty() => clauses.push(clauses[0].clone()),
        _ => {}
    }
    let mut summary = json!({
        "format": "filament.monitor-summary/1",
        "clauses": clauses,
        "records": records,
        "refused": refused,
    });
    if spoiled == 10 {
        summary["items"] = json!([]);
    }
    let mut output = summary.to_string();
    match spoiled {
        11 => output.truncate(choices.place(output.len())),
        12 => output += "\n{\"format\":\"filament.monitor-event/1\"}",
        _ => {}
    }
    // The two that have nothing to spoil in this document.
    let is_whole =
        spoiled == 0 || (spoiled == 3 && is_empty) || (spoiled == 9 && clauses_none(&want));
    let log = log.join("\n") + "\n";
    let read = parse_fsl_monitor(&output, &log).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let entries = result.entries.into_iter();
        let entries = entries.map(|entry| (entry.symbol.as_str().to_owned(), entry.outcome));
        let pending = result.unrepresented.unwrap_or_default().into_iter();
        (entries.collect(), pending.map(|it| it.symbol).collect())
    });
    // A log without an access has nothing that a clause could have held over.
    if is_empty {
        for (_, outcome) in &mut want.0 {
            if *outcome == Outcome::Pass {
                *outcome = Outcome::Skip;
            }
        }
    }
    let document = format!("{output}\nand the log\n{log}");
    checked.compare(&document, &read, is_whole.then_some(&want));
    checked
}

fn clauses_none(want: &Read) -> bool {
    want.0.is_empty() && want.1.is_empty()
}

fn clause(name: &str, category: &str) -> Value {
    json!({
        "clause": name,
        "settled": false,
        "category": category,
        "basis": "closed-scope",
        "disposition": { "category": category, "stage": "evaluate" },
        "settlement": { "step": "0", "trigger": "finish" },
    })
}

fn observation(stamp: usize, classification: &str) -> String {
    let string = |text: &str| json!({ "kind": "string", "text": text });
    json!({
        "observation": { "sample": {
            "kind": { "integer": "0" },
            "actor": string("nurse"),
            "item": string("record"),
            "action": string("read"),
            "classification": string(classification),
        }},
        "stamp": stamp.to_string(),
    })
    .to_string()
}
