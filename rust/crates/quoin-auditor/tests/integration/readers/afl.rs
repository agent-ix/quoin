// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! AFL++: a campaign is stored with every crash and its hangs, or it is refused.
//! The number of crashes and the number of links are the same
//! (FR-278-AC-3, AC-10).

use quoin_evidence::adapters::parse_afl_plus_plus;
use serde_json::json;

use super::choices::{Checked, Choices};

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let crashes = choices.below(3);
    let mut linked = crashes;
    let mut must_refuse = false;
    match choices.below(6) {
        4 => {
            checked.has("link without a crash");
            linked = crashes + 1;
            must_refuse = true;
        }
        5 if crashes > 0 => {
            checked.has("crash without a link");
            linked = crashes - 1;
            must_refuse = true;
        }
        _ => {}
    }
    let links: Vec<_> = (0..linked)
        .map(|number| {
            json!({
                "artifact": format!("crashes/id:{number}"),
                "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-1",
            })
        })
        .collect();
    let mut findings: Vec<String> = (0..linked)
        .map(|number| format!("afl-crash:crashes/id:{number}"))
        .collect();
    let mut stats = vec![
        format!("saved_crashes     : {crashes}"),
        "corpus_count      : 7".to_owned(),
        "execs_done        : 900".to_owned(),
        "edges_found       : 31".to_owned(),
    ];
    let hangs = choices.below(3);
    if hangs > 0 {
        stats.push(format!("saved_hangs       : {}", hangs - 1));
    }
    if hangs > 1 {
        checked.has("hang");
        findings.push("afl-hangs".to_owned());
    }
    match choices.below(10) {
        6 => {
            checked.has("missing count");
            stats.remove(choices.below(4));
            must_refuse = true;
        }
        7 => {
            checked.has("repeated key");
            stats.push("saved_crashes : 0".to_owned());
            must_refuse = true;
        }
        8 => {
            checked.has("no execution");
            "execs_done : 0".clone_into(&mut stats[2]);
            must_refuse = true;
        }
        9 => {
            checked.has("no key and value");
            stats.push("cut off".to_owned());
            must_refuse = true;
        }
        _ => {}
    }
    let text = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::target",
        "harness": "afl++",
        "durationSeconds": 11,
        "corpus": "ix://agent-ix/quoin/spec/evidence/corpus/CORPUS-1",
        "anomalyRefs": links,
        "output": stats.join("\n"),
    })
    .to_string();
    let read = parse_afl_plus_plus(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let rules = result.findings.into_iter().map(|finding| finding.rule_id);
        rules.collect::<Vec<_>>()
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&findings));
    checked
}
