// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! JSON Schema: the resource and every named definition of a document give a
//! record, or the document is refused (FR-271-AC-1, AC-3, AC-5). `rust/fuzz`
//! uses the same rule.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test fails by a panic"
)]

use serde_json::{Map, Value, json};

use super::{Refusal, format_hint, parse};
use crate::reader_choices::{Checked, Choices};

/// Give the reader the text itself: it must only return.
#[cfg(fuzzing)]
pub(crate) fn raw(text: &str) {
    for path in ["schema.json", "schema.yaml", "other.json"] {
        drop(parse(path, text, format_hint(path)));
    }
}

/// The dialects that the importer supports, as a document spells them.
const DIALECTS: [&str; 6] = [
    "https://json-schema.org/draft/2020-12/schema",
    "https://json-schema.org/draft/2019-09/schema",
    "http://json-schema.org/draft-07/schema#",
    "http://json-schema.org/draft-06/schema",
    "http://json-schema.org/draft-04/schema#",
    "https://json-schema.org/draft/2020-12/schema#",
];

/// The `$defs` and `definitions` of the schema at `pointer`, with the records
/// that they must give. A definition holds more of them.
fn definitions(
    choices: &mut Choices<'_>,
    checked: &mut Checked,
    (pointer, depth): (&str, usize),
    want: &mut Vec<String>,
) -> Map<String, Value> {
    let mut members = Map::new();
    if depth >= 3 {
        return members;
    }
    for container in ["$defs", "definitions"] {
        let mut named = Map::new();
        for number in 0..choices.below(3) {
            checked.has(if container == "$defs" {
                "$defs"
            } else {
                "definitions"
            });
            // The name as the document writes it, and as a JSON pointer does.
            let (name, segment) = choices.pick(&[("D", "D"), ("a/b", "a~1b"), ("t~", "t~0")]);
            let (name, segment) = (format!("{name}{number}"), format!("{segment}{number}"));
            let below = format!("{pointer}/{container}/{segment}");
            want.push(below.clone());
            let mut body = if choices.one_in(6) {
                checked.has("boolean definition");
                json!(true)
            } else {
                json!({ "type": "string" })
            };
            if let Value::Object(map) = &mut body {
                map.extend(definitions(choices, checked, (&below, depth + 1), want));
            }
            named.insert(name, body);
        }
        if !named.is_empty() {
            members.insert(container.to_owned(), Value::Object(named));
        }
    }
    members
}

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut want = vec!["#".to_owned()];
    let mut document = json!({
        "$schema": choices.pick(&DIALECTS),
        "type": "object",
        "properties": { "p": { "type": "string" } },
    });
    let members = definitions(&mut choices, &mut checked, ("#", 0), &mut want);
    if let Value::Object(map) = &mut document {
        map.extend(members);
    }
    want.sort();
    let mut must_refuse = false;
    let fault = choices.below(14);
    match fault {
        7 => {
            checked.has("another dialect");
            document["$schema"] = json!(choices.pick(&[
                "https://json-schema.org/draft/2099-01/schema",
                "http://json-schema.org/draft-03/schema#",
                "https://example.com/schema",
            ]));
            must_refuse = true;
        }
        8 => {
            checked.has("asyncapi");
            document["asyncapi"] = json!("2.6.0");
            must_refuse = true;
        }
        9 => {
            checked.has("swagger");
            document["swagger"] = json!("2.0");
            must_refuse = true;
        }
        10 => {
            checked.has("definition that is no schema");
            document["$defs"]["bad"] = json!(3);
            must_refuse = true;
        }
        11 => {
            checked.has("definitions that are no object");
            document["definitions"] = json!([1]);
            must_refuse = true;
        }
        _ => {}
    }
    let mut text = document.to_string();
    let cut_off = choices.one_in(8);
    if cut_off {
        checked.has("cut off");
        text.truncate(choices.place(text.len()));
        must_refuse = true;
    }
    // JSON is YAML too, so the same text must give the same records.
    let path = if !cut_off && choices.one_in(3) {
        checked.has("yaml");
        "schema.yaml"
    } else {
        "schema.json"
    };
    let read = match parse(path, &text, format_hint(path)) {
        Ok(Some(parsed)) => {
            let mut records: Vec<String> = parsed
                .records
                .into_iter()
                .map(|record| record.id.locator)
                .collect();
            records.sort();
            Ok(records)
        }
        Ok(None) => Err("no contract".to_owned()),
        Err(Refusal::Unreadable(_)) => Err("unreadable".to_owned()),
        Err(Refusal::Unsupported(_)) => Err("unsupported".to_owned()),
    };
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    let must_be_unavailable = matches!(fault, 7..=9) && !cut_off;
    if must_be_unavailable && !matches!(&read, Err(refusal) if refusal == "unsupported") {
        checked.broken = Some(format!(
            "read {read:?}\nnot  unsupported\nof {text}"
        ));
    }
    // A file that cannot be read is a gap of the inventory, not another refusal.
    if cut_off && !matches!(&read, Err(refusal) if refusal == "unreadable") {
        checked.broken = Some(format!("read {read:?}\nnot  unreadable\nof {text}"));
    }
    checked
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    #[trace("FR-271-AC-1", "FR-271-AC-3", "FR-271-AC-5")]
    #[test]
    fn a_json_schema_is_read_whole_or_refused() {
        crate::reader_choices_tests::holds(
            super::check,
            &[
                "$defs",
                "definitions",
                "boolean definition",
                "yaml",
                "another dialect",
                "asyncapi",
                "swagger",
                "definition that is no schema",
                "definitions that are no object",
                "cut off",
                "sound",
            ],
        );
    }
}
