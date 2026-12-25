// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! libFuzzer: a campaign that crashed, or whose end the log does not show, is
//! never stored as a clean one (FR-278-AC-2).

use quoin_evidence::adapters::{parse_cargo_fuzz, parse_libfuzzer};
use serde_json::json;

use super::choices::{Checked, Choices};

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut log = vec![
        "INFO: Running with entropic power schedule (0xFF, 100).".to_owned(),
        "INFO: Seed: 1234".to_owned(),
        "#2\tINITED cov: 3 ft: 4 corp: 1/1b exec/s: 0 rss: 30Mb".to_owned(),
    ];
    for number in 0..choices.below(4) {
        log.push(format!(
            "#{}\tNEW    cov: {} ft: 7 corp: 2/9b lim: 4 exec/s: 0 rss: 31Mb L: 1/1 MS: 1 CopyPart-",
            number + 3,
            number + 4,
        ));
    }
    if choices.one_in(4) {
        checked.has("slow unit");
        log.push("Slowest unit: 11 s:".to_owned());
        log.push("artifact_prefix='./'; Test unit written to ./slow-unit-0a".to_owned());
    }
    // What the campaign ends with, and whether the log says so.
    let error = choices.pick(&[
        "==7== ERROR: libFuzzer: deadly signal",
        "==7==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x602000000011",
        "==7== ERROR: libFuzzer: timeout after 11 seconds",
        "==7== ERROR: libFuzzer: out-of-memory (used: 2049Mb; limit: 2048Mb)",
        "==7==ERROR: LeakSanitizer: detected memory leaks",
    ]);
    let artifact = "./crash-0b";
    let mut findings = Vec::new();
    let mut must_refuse = false;
    let mut links = Vec::new();
    match choices.below(6) {
        0 | 1 => {
            checked.has("clean campaign");
            log.push("#900\tDONE   cov: 9 ft: 9 corp: 2/9b lim: 4 exec/s: 0 rss: 31Mb".to_owned());
            log.push("Done 900 runs in 11 second(s)".to_owned());
        }
        2 | 3 => {
            checked.has("crash with its input");
            log.push(error.to_owned());
            log.push(format!(
                "artifact_prefix='./'; Test unit written to {artifact}"
            ));
            if choices.one_in(4) {
                checked.has("crash without a link");
                must_refuse = true;
            } else {
                links.push(json!({
                    "artifact": artifact,
                    "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-1",
                }));
                findings.push(format!("libfuzzer-crash:{artifact}"));
            }
            if choices.one_in(4) {
                checked.has("link without a crash");
                links.push(json!({
                    "artifact": "./crash-0c",
                    "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-2",
                }));
                must_refuse = true;
            }
        }
        4 => {
            checked.has("crash without an input");
            log.push(error.to_owned());
            must_refuse = true;
        }
        _ => {
            checked.has("log without an end");
            must_refuse = true;
        }
    }
    let text = json!({
        "schemaVersion": "fuzzing-evidence-v1",
        "target": "parser::target",
        "harness": "libfuzzer",
        "durationSeconds": 11,
        "corpus": "ix://agent-ix/quoin/spec/evidence/corpus/CORPUS-1",
        "anomalyRefs": links,
        "output": log.join("\n"),
    })
    .to_string();
    let read = if choices.one_in(2) {
        parse_cargo_fuzz(&text)
    } else {
        parse_libfuzzer(&text)
    };
    let read = read.map_err(|error| error.to_string()).map(|result| {
        let rules = result.findings.into_iter().map(|finding| finding.rule_id);
        rules.collect::<Vec<_>>()
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&findings));
    checked
}
