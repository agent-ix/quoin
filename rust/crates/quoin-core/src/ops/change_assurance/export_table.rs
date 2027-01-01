// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reading the file of an outside system's export into rows (FR-294).
//!
//! Both readers refuse a file that they cannot read as a whole. A lenient CSV
//! reader takes the rows after an open quote into one field and reports nothing,
//! so this one is strict: a row that vanishes would later read as a removal.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quoin_change_assurance::ChangeAssuranceError;
use quoin_change_assurance::external::import::{
    Cell, ExportFormat, ExportRow, ExportTable, refused_export, refused_row,
};
use quoin_store::parse_strict_json_str;
use serde_json::value::RawValue;

/// Read `bytes` in `format`.
#[implements("FR-294-AC-7", "FR-294-AC-9")]
pub(super) fn read_export(
    bytes: &[u8],
    format: &ExportFormat,
) -> Result<ExportTable, ChangeAssuranceError> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| refused_export("the file is not UTF-8 text"))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match format {
        ExportFormat::Csv { delimiter } => read_csv(text, *delimiter),
        ExportFormat::Json { rows } => read_json(text, rows),
    }
}

/// Read delimited text in the quoting of RFC 4180. Empty lines are no rows.
fn read_csv(text: &str, delimiter: char) -> Result<ExportTable, ChangeAssuranceError> {
    let mut table = ExportTable {
        open_end: !text.ends_with(['\n', '\r']),
        ..ExportTable::default()
    };
    let mut rest = text;
    let mut number = 0;
    while !rest.is_empty() {
        if let Some(after) = strip_line_end(rest) {
            rest = after;
            continue;
        }
        let (fields, after) = read_record(rest, delimiter).map_err(|cause| {
            if number == 0 {
                refused_export(&format!("header: {cause}"))
            } else {
                refused_row(number, cause)
            }
        })?;
        rest = after;
        if number == 0 {
            table.columns = fields;
        } else if fields.len() == table.columns.len() {
            let cells = fields.into_iter().map(Cell::Text);
            table.rows.push(ExportRow {
                number,
                cells: table.columns.iter().cloned().zip(cells).collect(),
            });
        } else {
            return Err(refused_row(
                number,
                &format!(
                    "{} fields where the header has {}",
                    fields.len(),
                    table.columns.len()
                ),
            ));
        }
        number += 1;
    }
    Ok(table)
}

/// The fields of the record at the start of `rest`, and the text after it.
fn read_record(mut rest: &str, delimiter: char) -> Result<(Vec<String>, &str), &'static str> {
    let mut fields = Vec::new();
    loop {
        let (field, after) = read_field(rest, delimiter)?;
        fields.push(field);
        match after.strip_prefix(delimiter) {
            Some(next) => rest = next,
            None => return Ok((fields, strip_line_end(after).unwrap_or(after))),
        }
    }
}

/// The field at the start of `rest`, and the text after it, which starts with
/// the delimiter or a line end, or is empty.
fn read_field(rest: &str, delimiter: char) -> Result<(String, &str), &'static str> {
    let Some(mut quoted) = rest.strip_prefix('"') else {
        let end = rest.find([delimiter, '\n', '\r']).unwrap_or(rest.len());
        let (field, after) = rest.split_at(end);
        return if field.contains('"') {
            Err("a quote inside a field that is not quoted")
        } else {
            Ok((field.to_owned(), after))
        };
    };
    let mut field = String::new();
    loop {
        let Some((part, after)) = quoted.split_once('"') else {
            return Err("a quote is not closed");
        };
        field.push_str(part);
        if let Some(next) = after.strip_prefix('"') {
            field.push('"');
            quoted = next;
        } else if after.is_empty()
            || after.starts_with(delimiter)
            || strip_line_end(after).is_some()
        {
            return Ok((field, after));
        } else {
            return Err("text after a closed quote");
        }
    }
}

fn strip_line_end(text: &str) -> Option<&str> {
    text.strip_prefix("\r\n")
        .or_else(|| text.strip_prefix(['\n', '\r']))
}

/// Read the list of objects that `path` leads to. Values keep the exact text of
/// the export, because a number read as a double can lose digits.
fn read_json(text: &str, path: &[String]) -> Result<ExportTable, ChangeAssuranceError> {
    // The strict reader refuses a repeated member, which the readers below
    // would resolve silently.
    parse_strict_json_str(text)?;
    let mut list = text;
    for name in path {
        list = serde_json::from_str::<BTreeMap<String, &RawValue>>(list)
            .ok()
            .and_then(|members| members.get(name).map(|value| value.get()))
            .ok_or_else(|| refused_export(&format!("no member {name:?} on the way to the rows")))?;
    }
    let rows: Vec<&RawValue> =
        serde_json::from_str(list).map_err(|_| refused_export("the rows are not a JSON list"))?;
    let mut columns = BTreeSet::new();
    let mut table = ExportTable::default();
    for (number, row) in (1..).zip(rows) {
        let cells = serde_json::from_str::<BTreeMap<String, &RawValue>>(row.get())
            .map_err(|_| refused_row(number, "not a JSON object"))?
            .into_iter()
            .map(|(name, value)| Ok((name, cell(value.get())?)))
            .collect::<Result<BTreeMap<_, _>, serde_json::Error>>()
            .map_err(|error| refused_row(number, &error.to_string()))?;
        columns.extend(cells.keys().cloned());
        table.rows.push(ExportRow { number, cells });
    }
    table.columns = columns.into_iter().collect();
    Ok(table)
}

fn cell(json: &str) -> Result<Cell, serde_json::Error> {
    if json.starts_with('"') {
        serde_json::from_str(json).map(Cell::Text)
    } else {
        exact_text(json).map(Cell::Json)
    }
}

/// `json` with sorted members and without space between its tokens, so that the
/// layout of an export is no change. Numbers keep every digit.
fn exact_text(json: &str) -> Result<String, serde_json::Error> {
    if json.starts_with('{') {
        let members = serde_json::from_str::<BTreeMap<String, &RawValue>>(json)?
            .into_iter()
            .map(|(name, value)| {
                Ok(format!(
                    "{}:{}",
                    serde_json::to_string(&name)?,
                    exact_text(value.get())?
                ))
            })
            .collect::<Result<Vec<_>, serde_json::Error>>()?;
        Ok(format!("{{{}}}", members.join(",")))
    } else if json.starts_with('[') {
        let items = serde_json::from_str::<Vec<&RawValue>>(json)?
            .into_iter()
            .map(|item| exact_text(item.get()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(format!("[{}]", items.join(",")))
    } else if json.starts_with('"') {
        serde_json::to_string(&serde_json::from_str::<String>(json)?)
    } else {
        Ok(json.to_owned())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    const COMMA: ExportFormat = ExportFormat::Csv { delimiter: ',' };

    fn rows(text: &str, format: &ExportFormat) -> Vec<Vec<(String, Cell)>> {
        read_export(text.as_bytes(), format)
            .unwrap()
            .rows
            .into_iter()
            .map(|row| row.cells.into_iter().collect())
            .collect()
    }

    fn text(name: &str, value: &str) -> (String, Cell) {
        (name.to_owned(), Cell::Text(value.to_owned()))
    }

    fn refusal(text: &str, format: &ExportFormat) -> String {
        read_export(text.as_bytes(), format)
            .unwrap_err()
            .to_string()
    }

    #[trace("FR-294-AC-7")]
    #[test]
    fn a_csv_field_keeps_its_exact_text() {
        let expected = vec![
            vec![text("a", "x, \"y\"\r\nz"), text("b", "")],
            vec![text("a", " 1 "), text("b", "é")],
        ];
        assert_eq!(
            rows("\u{feff}a,b\r\n\"x, \"\"y\"\"\r\nz\",\r\n\r\n 1 ,é", &COMMA),
            expected
        );
        assert_eq!(
            rows("a;b\n1,5;\"2;5\"\n", &ExportFormat::Csv { delimiter: ';' }),
            vec![vec![text("a", "1,5"), text("b", "2;5")]]
        );
    }

    /// The second case has the right number of fields in every row that a
    /// lenient reader would return, and lacks the row of `b`.
    #[trace("FR-294-AC-7")]
    #[test]
    fn a_csv_row_that_would_swallow_another_is_refused_with_its_number() {
        for (export, cause) in [
            ("s,v\na,1\nb,\"on\nc,2\n", "row 2: a quote is not closed"),
            (
                "s,v\na,\"on\nb,\"off\"\nc,2\n",
                "row 1: text after a closed quote",
            ),
            (
                "s,v\na,5\" pipe\n",
                "row 1: a quote inside a field that is not quoted",
            ),
            ("s,v\na,1\nb\n", "row 2: 1 fields where the header has 2"),
            ("s,\"v\na,1\n", "header: a quote is not closed"),
        ] {
            let refusal = refusal(export, &COMMA);
            assert!(refusal.ends_with(cause), "{refusal}");
        }
        let latin = read_export(b"s,v\na,\xe9\n", &COMMA).unwrap_err();
        assert!(latin.to_string().contains("not UTF-8"), "{latin}");
    }

    #[trace("FR-294-AC-9")]
    #[test]
    fn a_json_value_keeps_its_type_and_every_digit() {
        let format = ExportFormat::Json {
            rows: vec!["d".to_owned(), "results".to_owned()],
        };
        let export = r#"{"d": {"results": [
            {"s": "limit", "v": 9007199254740993, "w": "\u0041"},
            {"s": "list", "v": {"b": [1.10, "x"], "a": null}},
            {"s": "flag", "v": true}
        ]}}"#;
        let json = |name: &str, value: &str| (name.to_owned(), Cell::Json(value.to_owned()));
        assert_eq!(
            rows(export, &format),
            vec![
                vec![
                    text("s", "limit"),
                    json("v", "9007199254740993"),
                    text("w", "A")
                ],
                vec![text("s", "list"), json("v", r#"{"a":null,"b":[1.10,"x"]}"#)],
                vec![text("s", "flag"), json("v", "true")],
            ]
        );
    }

    #[trace("FR-294-AC-7")]
    #[test]
    fn a_json_export_that_is_not_a_list_of_objects_is_refused() {
        let list = ExportFormat::Json { rows: Vec::new() };
        let nested = ExportFormat::Json {
            rows: vec!["value".to_owned()],
        };
        for (export, format, cause) in [
            (r#"{"value": []}"#, &list, "not a JSON list"),
            (r#"{"values": []}"#, &nested, "no member \"value\""),
            (r#"[{"s": 1}, 2]"#, &list, "row 2: not a JSON object"),
            (r#"[{"s": 1, "s": 2}]"#, &list, "duplicate"),
            (r#"[{"s": 1}"#, &list, ""),
        ] {
            let refusal = refusal(export, format);
            assert!(refusal.contains(cause), "{refusal}");
        }
    }
}
