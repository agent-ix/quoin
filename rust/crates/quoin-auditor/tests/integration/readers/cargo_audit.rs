// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! cargo-audit: every vulnerability and every warning of the report is a
//! finding, in the order of the report, or the report is refused
//! (FR-034-AC-6, AC-8, AC-29, AC-34).

use quoin_evidence::adapters::parse_cargo_audit;
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

const KINDS: [&str; 4] = ["unmaintained", "unsound", "yanked", "notice"];

struct Entry {
    /// The advisory id, `Some("")` for an empty one, and its title.
    advisory: Option<(Option<&'static str>, Option<&'static str>)>,
    package: (&'static str, Option<&'static str>),
}

impl Entry {
    fn json(&self) -> Value {
        let mut entry = json!({"package": {"name": self.package.0}, "extra": [1]});
        if let Some(version) = self.package.1 {
            entry["package"]["version"] = json!(version);
        }
        if let Some((id, title)) = self.advisory {
            let mut advisory = json!({"url": "https://example.com"});
            if let Some(id) = id {
                advisory["id"] = json!(id);
            }
            if let Some(title) = title {
                advisory["title"] = json!(title);
            }
            entry["advisory"] = advisory;
        }
        entry
    }

    fn finding(&self, severity: &str) -> Listed {
        let rule = self
            .advisory
            .and_then(|(id, _)| id)
            .filter(|id| !id.is_empty())
            .unwrap_or("unclassified");
        let (name, version) = self.package;
        let path = version.map_or_else(|| name.to_owned(), |version| format!("{name}@{version}"));
        (
            rule.to_owned(),
            severity.to_owned(),
            self.advisory
                .and_then(|(_, title)| title)
                .map(str::to_owned),
            path,
        )
    }
}

type Listed = (String, String, Option<String>, String);
type Read = (Vec<Listed>, Option<u64>, usize);

fn entries(choices: &mut Choices, high: usize) -> Vec<Entry> {
    (0..choices.below(high))
        .map(|_| Entry {
            advisory: choices.pick(&[
                None,
                Some((Some("RUSTSEC-2024-0001"), Some("a flaw"))),
                Some((Some(""), Some("ünï"))),
                Some((None, None)),
            ]),
            package: choices.pick(&[
                ("serde", Some("1.0.0")),
                ("é", Some("0.1.0")),
                ("log", None),
            ]),
        })
        .collect()
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let vulnerabilities = entries(&mut choices, 3);
    let turn = choices.below(KINDS.len());
    let mut warnings = Vec::new();
    for kind in KINDS.iter().cycle().skip(turn).take(KINDS.len()) {
        if choices.one_in(2) {
            let mut listed = entries(&mut choices, 3);
            if listed.is_empty() {
                listed = entries(&mut choices, 2);
            }
            warnings.push((*kind, listed));
        }
    }
    let mut want: Vec<Listed> = vulnerabilities
        .iter()
        .map(|entry| entry.finding("vulnerability"))
        .collect();
    for (kind, listed) in &warnings {
        want.extend(listed.iter().map(|entry| entry.finding(kind)));
    }
    let held = vulnerabilities.len();
    let mut list = json!(vulnerabilities.iter().map(Entry::json).collect::<Vec<_>>());
    let mut found = json!({"found": held > 0, "count": held});
    let mut report = json!({});
    let mut notes = 0;
    let rules = choices.pick(&[None, Some(0_u64), Some(1_000_000_000_000)]);
    if let Some(rules) = rules {
        report["database"] = json!({"advisory-count": rules});
    }
    let dependencies = choices.pick(&[None, Some(1_u64), Some(900)]);
    match dependencies {
        Some(count) => report["lockfile"] = json!({"dependency-count": count}),
        None => notes += 1,
    }
    if choices.one_in(3) {
        report["settings"] =
            json!({"ignore": [], "informational_warnings": ["unmaintained", "unsound", "notice"]});
    } else if choices.one_in(3) {
        report["settings"] =
            json!({"ignore": ["RUSTSEC-2024-0001"], "informational_warnings": ["unsound"]});
        // The two settings that leave advisories out.
        notes += 2;
    }
    let mut must_refuse = false;
    match choices.below(14) {
        6 => {
            checked.has("found without a list");
            list = json!([]);
            found = json!({"found": true});
            must_refuse = true;
        }
        7 => {
            checked.has("count above the list");
            found["count"] = json!(held + 1);
            must_refuse = true;
        }
        8 => {
            checked.has("no list");
            found = json!({"found": false, "count": 0});
            report["vulnerabilities"] = found.clone();
            must_refuse = true;
        }
        9 => {
            checked.has("no vulnerabilities");
            must_refuse = true;
        }
        10 => {
            checked.has("no dependency");
            let bad = match choices.below(3) {
                0 => json!(0),
                1 => json!("many"),
                _ => json!(-1),
            };
            report["lockfile"] = json!({"dependency-count": bad});
            must_refuse = true;
        }
        11 => {
            checked.has("kind that holds no list");
            warnings.push(("odd", Vec::new()));
            must_refuse = true;
        }
        12 => {
            checked.has("entry that is no object");
            list = json!([5]);
            must_refuse = true;
        }
        13 => {
            checked.has("cut off");
            must_refuse = true;
        }
        _ => {}
    }
    if report.get("vulnerabilities").is_none() && !checked.has.contains("no vulnerabilities") {
        report["vulnerabilities"] = json!({"list": list});
        for (name, value) in found.as_object().into_iter().flatten() {
            report["vulnerabilities"][name] = value.clone();
        }
    }
    if checked.has.contains("no vulnerabilities") {
        report
            .as_object_mut()
            .map(|object| object.remove("vulnerabilities"));
    }
    // Written by hand: the kinds keep the order of the document.
    let mut kinds = None;
    if !warnings.is_empty() || choices.one_in(2) {
        let pairs: Vec<String> = warnings
            .iter()
            .map(|(kind, listed)| {
                let value = if *kind == "odd" {
                    json!("none")
                } else {
                    json!(listed.iter().map(Entry::json).collect::<Vec<_>>())
                };
                format!("{}:{value}", json!(kind))
            })
            .collect();
        kinds = Some(if pairs.is_empty() {
            "[]".to_owned()
        } else {
            format!("{{{}}}", pairs.join(","))
        });
        report["warnings"] = json!("@@@");
    }
    let mut text = report.to_string();
    if let Some(kinds) = kinds {
        text = text.replace("\"@@@\"", &kinds);
    }
    if checked.has.contains("cut off") {
        let mut at = choices.place(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    // The settings and the missing count are notes, not findings.
    let want: Read = (want, rules, notes);
    let read = parse_cargo_audit(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let findings = result
            .findings
            .into_iter()
            .map(|finding| {
                (
                    finding.rule_id,
                    finding.severity.unwrap_or_default(),
                    finding.message,
                    finding.path.unwrap_or_default(),
                )
            })
            .collect();
        (findings, result.rules_evaluated, result.notes.len())
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}
