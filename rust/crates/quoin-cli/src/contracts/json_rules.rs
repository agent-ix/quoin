// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `OpenAPI` 3: every operation and component of a document gives a record, or
//! the document is refused (FR-271-AC-1, AC-5). `rust/fuzz` uses the same rule.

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
    drop(parse("openapi.json", text, format_hint("openapi.json")));
    drop(parse("openapi.yaml", text, format_hint("openapi.yaml")));
}

/// The fixed methods of a Path Item Object, as `OpenAPI` 3.2 lists them.
/// `query` is the last one, which the versions before 3.2 do not have.
const PATH_ITEM_METHODS: [&str; 9] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace", "query",
];

/// The categories of the Components Object, as `OpenAPI` 3.2 lists them.
const COMPONENT_CATEGORIES: [&str; 11] = [
    "schemas",
    "responses",
    "parameters",
    "examples",
    "requestBodies",
    "headers",
    "securitySchemes",
    "links",
    "callbacks",
    "pathItems",
    "mediaTypes",
];

/// A Path Item Object at `pointer`, with the records that it must give.
fn path_item(
    choices: &mut Choices<'_>,
    checked: &mut Checked,
    (pointer, is_3_2): (&str, bool),
    want: &mut Vec<String>,
) -> Value {
    let mut item = Map::new();
    for method in &PATH_ITEM_METHODS[..if is_3_2 { 9 } else { 8 }] {
        if choices.one_in(5) {
            checked.has(method);
            item.insert((*method).to_owned(), json!({ "responses": {} }));
            want.push(format!("{pointer}/{method}"));
        }
    }
    if is_3_2 {
        // The method as the document writes it, and as a JSON pointer does.
        for (method, segment) in [("COPY", "COPY"), ("M~SEARCH", "M~0SEARCH")] {
            if choices.one_in(4) {
                checked.has("additional operation");
                item.entry("additionalOperations")
                    .or_insert_with(|| json!({}))[method] = json!({ "responses": {} });
                want.push(format!("{pointer}/additionalOperations/{segment}"));
            }
        }
    }
    item.into()
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let version = choices.pick(&["3.1.0", "3.0.3", "3.2.0"]);
    let is_3_2 = version == "3.2.0";
    let mut want = Vec::new();
    let mut paths = Map::new();
    for number in 0..choices.below(4) {
        let pointer = format!("#/paths/~1r{number}~1{{id}}");
        let item = path_item(&mut choices, &mut checked, (&pointer, is_3_2), &mut want);
        paths.insert(format!("/r{number}/{{id}}"), item);
    }
    let mut document = json!({
        "openapi": version,
        "info": { "title": "T", "version": "1" },
        "paths": paths,
    });
    if version != "3.0.3" {
        for number in 0..choices.below(3) {
            checked.has("webhook");
            let pointer = format!("#/webhooks/hook~1{number}");
            let item = path_item(&mut choices, &mut checked, (&pointer, is_3_2), &mut want);
            document["webhooks"][format!("hook/{number}")] = item;
        }
    }
    // `pathItems` came with 3.1 and `mediaTypes` with 3.2.
    let categories = match version {
        "3.0.3" => &COMPONENT_CATEGORIES[..9],
        "3.1.0" => &COMPONENT_CATEGORIES[..10],
        _ => &COMPONENT_CATEGORIES[..],
    };
    for category in categories {
        for number in 0..choices.below(3) {
            checked.has("component");
            checked.has(category);
            // The name as the document writes it, and as a JSON pointer does.
            let (name, segment) = choices.pick(&[("S", "S"), ("a/b", "a~1b"), ("t~", "t~0")]);
            let (name, segment) = (format!("{name}{number}"), format!("{segment}{number}"));
            document["components"][category][&name] = json!({ "description": "d" });
            want.push(format!("#/components/{category}/{segment}"));
        }
    }
    want.sort();
    let mut must_refuse = false;
    match choices.below(16) {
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
            let method = choices.pick(&PATH_ITEM_METHODS);
            document["paths"]["/bad"][method] = json!("soon");
            must_refuse = true;
        }
        11 => {
            checked.has("webhook that is no object");
            document["openapi"] = json!("3.1.0");
            document["webhooks"]["bad"] = json!([1]);
            must_refuse = true;
        }
        12 => {
            checked.has("additional operations that are no object");
            document["openapi"] = json!("3.2.0");
            document["paths"]["/bad"]["additionalOperations"] = json!([1]);
            must_refuse = true;
        }
        13 => {
            checked.has("additional operation that is no object");
            document["openapi"] = json!("3.2.0");
            document["paths"]["/bad"]["additionalOperations"]["COPY"] = json!("soon");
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
                "get",
                "put",
                "post",
                "delete",
                "options",
                "head",
                "patch",
                "trace",
                "query",
                "additional operation",
                "webhook",
                "component",
                "schemas",
                "responses",
                "parameters",
                "examples",
                "requestBodies",
                "headers",
                "securitySchemes",
                "links",
                "callbacks",
                "pathItems",
                "mediaTypes",
                "another version",
                "no title",
                "path that is no object",
                "operation that is no object",
                "webhook that is no object",
                "additional operations that are no object",
                "additional operation that is no object",
                "cut off",
                "sound",
            ],
        );
    }
}
