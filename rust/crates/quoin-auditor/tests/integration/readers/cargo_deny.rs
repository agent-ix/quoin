// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! cargo-deny: every diagnostic is a finding, and the summary that closes the
//! output accounts for them, or the output is refused (FR-034-AC-21 to AC-23,
//! AC-25, AC-26, AC-31, AC-40).

use quoin_evidence::adapters::parse_cargo_deny;
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

const CHECKS: [&str; 4] = ["advisories", "bans", "licenses", "sources"];
const MESSAGES: [&str; 3] = ["a crate with a flaw", "ünï ⚠", "line one\nline two"];

struct Diagnostic {
    severity: &'static str,
    advisory: Option<&'static str>,
    code: Option<&'static str>,
    message: &'static str,
    krate: Option<(&'static str, Option<&'static str>)>,
}

/// The findings as the requirement gives them: rule, severity, message, path.
type Listed = (String, String, String, Option<String>);
/// The findings, the ruleset, the lines of another type, and whether a note
/// says that the output leaves out notes.
type Read = (Vec<Listed>, String, usize, bool);

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut diagnostics = Vec::new();
    for _ in 0..choices.below(4) {
        diagnostics.push(Diagnostic {
            severity: choices.pick(&["error", "warning", "note", "help"]),
            advisory: choices.pick(&[None, Some("RUSTSEC-2024-0001"), Some("")]),
            code: choices.pick(&[None, Some("unmaintained"), Some("")]),
            message: choices.pick(&MESSAGES),
            krate: choices.pick(&[None, Some(("serde", Some("1.0.0"))), Some(("é", None))]),
        });
    }
    let others = choices.below(3);
    let checks: Vec<&str> = CHECKS
        .iter()
        .copied()
        .filter(|_| choices.one_in(2))
        .collect();
    let count = |severity: &str| {
        u64::try_from(
            diagnostics
                .iter()
                .filter(|it| it.severity == severity)
                .count(),
        )
        .unwrap_or(u64::MAX)
    };
    let (errors, warnings, notes_read) = (count("error"), count("warning"), count("note"));
    let more_notes = match choices.below(4) {
        1 => 2,
        2 => u64::MAX - notes_read,
        _ => 0,
    };
    let mut lines: Vec<String> = Vec::new();
    for diagnostic in &diagnostics {
        let mut fields = json!({
            "severity": diagnostic.severity,
            "message": diagnostic.message,
            "labels": [],
        });
        if let Some(id) = diagnostic.advisory {
            fields["advisory"] = json!({"id": id, "title": "t"});
        }
        if let Some(code) = diagnostic.code {
            fields["code"] = json!(code);
        }
        if let Some((name, version)) = diagnostic.krate {
            let mut krate = json!({"name": name});
            if let Some(version) = version {
                krate["version"] = json!(version);
            }
            fields["graphs"] = json!([{"Krate": krate}]);
        }
        lines.push(json!({"type": "diagnostic", "fields": fields}).to_string());
    }
    for number in 0..others {
        let at = choices.below(lines.len() + 1);
        let line =
            json!({"type": "log", "fields": {"level": "info", "message": format!("m{number}")}});
        lines.insert(at, line.to_string());
    }
    let mut summary = serde_json::Map::new();
    for (index, name) in checks.iter().enumerate() {
        let first = index == 0;
        summary.insert(
            (*name).to_owned(),
            json!({
                "errors": if first { errors } else { 0 },
                "warnings": if first { warnings } else { 0 },
                "notes": if first { notes_read + more_notes } else { 0 },
                "helps": 0,
            }),
        );
    }
    let mut must_refuse = checks.is_empty();
    if must_refuse {
        checked.has("summary without a check");
    }
    let mut summary = Value::Object(summary);
    let mut text_fault = 0;
    match choices.below(14) {
        7 => {
            checked.has("no summary");
            text_fault = 7;
            must_refuse = true;
        }
        8 if !checks.is_empty() => {
            checked.has("more errors than diagnostics");
            let stated = summary[checks[0]]["errors"].as_u64().unwrap_or(0);
            summary[checks[0]]["errors"] = json!(stated.saturating_add(1));
            must_refuse = true;
        }
        9 => {
            checked.has("line after the summary");
            text_fault = 9;
            must_refuse = true;
        }
        10 => {
            checked.has("summary twice");
            text_fault = 10;
            must_refuse = true;
        }
        11 if !diagnostics.is_empty() => {
            checked.has("diagnostic without fields");
            text_fault = 11;
            must_refuse = true;
        }
        12 if !checks.is_empty() => {
            checked.has("count that is no number");
            summary[checks[0]]["warnings"] = json!("many");
            must_refuse = true;
        }
        13 => {
            checked.has("not JSON");
            text_fault = 13;
            must_refuse = true;
        }
        _ => {}
    }
    if text_fault == 11 {
        lines[0] = json!({"type": "diagnostic"}).to_string();
    }
    if text_fault == 13 {
        lines.insert(0, "warning: not json".to_owned());
    }
    let summary_line = json!({"type": "summary", "fields": summary}).to_string();
    if text_fault != 7 {
        lines.push(summary_line.clone());
    }
    if text_fault == 9 {
        lines.push(
            json!({"type": "log", "fields": {"level": "info", "message": "late"}}).to_string(),
        );
    }
    if text_fault == 10 {
        lines.push(summary_line);
    }
    let mut text = lines.join("\n");
    text.push('\n');
    if !must_refuse && choices.one_in(8) {
        checked.has("cut off");
        let mut at = choices.place(text.len() - 1);
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        must_refuse = true;
    }
    let want: Read = (
        diagnostics
            .iter()
            .map(|it| {
                let rule = [it.advisory, it.code]
                    .into_iter()
                    .flatten()
                    .find(|id| !id.is_empty())
                    .unwrap_or("unclassified");
                let path = it.krate.map(|(name, version)| {
                    version.map_or_else(|| name.to_owned(), |version| format!("{name}@{version}"))
                });
                (
                    rule.to_owned(),
                    it.severity.to_owned(),
                    it.message.to_owned(),
                    path,
                )
            })
            .collect(),
        checks.join(","),
        others,
        more_notes > 0,
    );
    let read = parse_cargo_deny(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let findings = result
            .findings
            .into_iter()
            .map(|finding| {
                (
                    finding.rule_id,
                    finding.severity.unwrap_or_default(),
                    finding.message.unwrap_or_default(),
                    finding.path,
                )
            })
            .collect();
        (
            findings,
            result.ruleset.unwrap_or_default(),
            result.unrepresented.map_or(0, |named| named.len()),
            !result.notes.is_empty(),
        )
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}
