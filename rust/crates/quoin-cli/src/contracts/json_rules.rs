// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `OpenAPI` 3: every operation and component of a document gives a record, or
//! the document is refused (FR-271-AC-1, AC-5). `rust/fuzz` uses the same rule.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test fails by a panic"
)]

use serde_json::{Map, json};

use super::{Refusal, format_hint, parse};
use crate::reader_choices::{Checked, Choices};

/// Give the reader the text itself: it must only return.
#[cfg(fuzzing)]
pub(crate) fn raw(text: &str) {
    drop(parse("openapi.json", text, format_hint("openapi.json")));
    drop(parse("openapi.yaml", text, format_hint("openapi.yaml")));
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let version = choices.pick(&["3.1.0", "3.0.3", "3.2.0"]);
    let mut want = Vec::new();
    let mut paths = Map::new();
    for number in 0..choices.below(4) {
        let mut item = Map::new();
        for method in ["get", "put", "post", "delete", "patch"] {
            if choices.one_in(3) {
                checked.has("operation");
                item.insert(method.to_owned(), json!({ "responses": {} }));
                want.push(format!("#/paths/~1r{number}~1{{id}}/{method}"));
            }
        }
        paths.insert(format!("/r{number}/{{id}}"), item.into());
    }
    let mut document = json!({
        "openapi": version,
        "info": { "title": "T", "version": "1" },
        "paths": paths,
    });
    for number in 0..choices.below(3) {
        checked.has("component");
        let name = format!("S{number}");
        document["components"]["schemas"][&name] = json!({ "type": "string" });
        want.push(format!("#/components/schemas/{name}"));
    }
    want.sort();
    let mut must_refuse = false;
    match choices.below(12) {
        7 => {
            checked.has("another version");
            document["openapi"] = json!(choices.pick(&["2.0", "3.3.0", "4.0.0", "three"]));
            must_refuse = true;
        }
        8 => {
            checked.has("no title");
            document["info"] = json!({ "version": "1" });
            must_refuse = true;
        }
        9 => {
            checked.has("path that is no object");
            document["paths"]["/bad"] = json!([1]);
            must_refuse = true;
        }
        10 => {
            checked.has("operation that is no object");
            document["paths"]["/bad"] = json!({ "get": "soon" });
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
    let read = match parse("openapi.json", &text, format_hint("openapi.json")) {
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
    // A file that cannot be read is a gap of the inventory, not another refusal.
    if cut_off && !matches!(&read, Err(refusal) if refusal == "unreadable") {
        checked.broken = Some(format!("read {read:?}\nnot  unreadable\nof {text}"));
    }
    checked
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    #[trace("FR-271-AC-1", "FR-271-AC-5")]
    #[test]
    fn an_openapi_document_is_read_whole_or_refused() {
        crate::reader_choices_tests::holds(
            super::check,
            &[
                "operation",
                "component",
                "another version",
                "no title",
                "path that is no object",
                "operation that is no object",
                "cut off",
                "sound",
            ],
        );
    }
}
