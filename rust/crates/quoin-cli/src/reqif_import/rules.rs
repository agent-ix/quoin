// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `ReqIF`: every `SPEC-OBJECT` of a file is read with all of its texts, or the
//! file is refused (FR-254-AC-1, AC-11). `rust/fuzz` uses the same rule.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a test fails by a panic"
)]

use std::fmt::Write as _;

use super::{
    MAPPING_SCHEMA, MappingFile, REQIF_NAMESPACE, REQUIRED_ATTRIBUTES, parse_source_items,
};
use crate::reader_choices::{Checked, Choices};

/// Object id, item id, title, description and dependencies.
type Object = (String, String, String, String, Vec<String>);

fn mapping() -> MappingFile {
    let mut attribute_definitions: std::collections::BTreeMap<_, _> = REQUIRED_ATTRIBUTES
        .iter()
        .map(|key| ((*key).to_owned(), format!("def-{key}")))
        .collect();
    attribute_definitions.insert("IX_SOURCE_ITEM_ID".to_owned(), "def-item".to_owned());
    MappingFile {
        schema_version: MAPPING_SCHEMA.to_owned(),
        attribute_definitions,
        revision_kind: None,
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Give the reader the bytes themselves: it must only return.
#[cfg(fuzzing)]
pub(crate) fn raw(bytes: &[u8]) {
    drop(parse_source_items(bytes, &mapping()));
}

#[allow(clippy::too_many_lines, reason = "one document and what it says")]
pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mapping = mapping();
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut objects = String::new();
    let mut want: Vec<Object> = Vec::new();
    let mut must_refuse = false;
    for number in 0..choices.below(4) {
        let id = format!("object-{number}");
        let item = choices.one_in(2).then(|| format!("R-{number}"));
        let title = choices.pick(&["A title", "a & b", "p<=10", "\"quoted\"", "Größe"]);
        let description = choices.pick(&["Description", "stays < 10 bar", "x > 5 & y"]);
        let (dependencies, read) =
            choices.pick(&[("None", &[][..]), ("[\"B\",\"A\",\"B\"]", &["A", "B"][..])]);
        let mut values = vec![
            ("IX_SOURCE_NAMESPACE", "vendor/project"),
            ("IX_REQUIREMENT_KIND", "FR"),
            ("IX_REQUIREMENT_TITLE", title),
            ("IX_REQUIREMENT_DESCRIPTION", description),
            ("IX_REQUIREMENT_WHY", "Rationale"),
            ("IX_REQUIREMENT_DEPENDENCIES", dependencies),
            (
                "IX_CRITERIA_JSON",
                r#"[{"key":"accept","text":"it works","verification":"Test"}]"#,
            ),
        ];
        if let Some(item) = &item {
            values.push(("IX_SOURCE_ITEM_ID", item));
        }
        match choices.below(12) {
            9 => {
                checked.has("missing value");
                values.remove(choices.below(7));
                must_refuse = true;
            }
            10 => {
                checked.has("value given twice");
                values.push(values[2]);
                must_refuse = true;
            }
            11 => {
                checked.has("empty title");
                values[2].1 = " ";
                must_refuse = true;
            }
            _ => {}
        }
        write!(objects, "<SPEC-OBJECT IDENTIFIER=\"{id}\"><VALUES>").expect("a string");
        for (key, value) in values {
            let definition = &mapping.attribute_definitions[key];
            let definition = format!(
                "<DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>{definition}</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION>"
            );
            let value = escaped(value);
            if choices.one_in(3) {
                checked.has("value as an element");
                write!(objects, "<ATTRIBUTE-VALUE-STRING>{definition}<THE-VALUE>{value}</THE-VALUE></ATTRIBUTE-VALUE-STRING>")
            } else {
                write!(objects, "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"{value}\">{definition}</ATTRIBUTE-VALUE-STRING>")
            }
            .expect("a string");
        }
        objects.push_str("</VALUES></SPEC-OBJECT>");
        want.push((
            id.clone(),
            item.unwrap_or(id),
            title.to_owned(),
            description.to_owned(),
            read.iter().map(|it| (*it).to_owned()).collect(),
        ));
    }
    let mut definitions = String::new();
    for id in mapping.attribute_definitions.values() {
        write!(
            definitions,
            "<ATTRIBUTE-DEFINITION-STRING IDENTIFIER=\"{id}\"/>"
        )
        .expect("a string");
    }
    let mut text = format!(
        "<REQ-IF xmlns=\"{REQIF_NAMESPACE}\"><CORE-CONTENT><REQ-IF-CONTENT><SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER=\"type-1\"><SPEC-ATTRIBUTES>{definitions}</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES><SPEC-OBJECTS>{objects}</SPEC-OBJECTS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"
    );
    if choices.one_in(8) {
        checked.has("cut off");
        let mut at = choices.place(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        must_refuse = true;
    }
    let read = parse_source_items(text.as_bytes(), &mapping)
        .map_err(|error| format!("{}: {}", error.code, error.detail))
        .map(|items| {
            let items = items.into_iter().map(|item| {
                let content = item.content;
                (
                    item.transport_id,
                    content.item_id,
                    content.title,
                    content.description,
                    content.dependencies,
                )
            });
            items.collect::<Vec<_>>()
        });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    #[trace("FR-254-AC-1", "FR-254-AC-11")]
    #[test]
    fn a_reqif_file_is_read_whole_or_refused() {
        crate::reader_choices_tests::holds(
            super::check,
            &[
                "value as an element",
                "missing value",
                "value given twice",
                "empty title",
                "cut off",
                "sound",
            ],
        );
    }
}
