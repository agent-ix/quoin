// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Protobuf: every message, enum, service and method of a file, nested or not,
//! gives a record, or the file is refused (FR-271-AC-1, AC-3). Comments and
//! strings hold what a declaration looks like and give none. `rust/fuzz` uses
//! the same rule.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a test fails by a panic"
)]

use super::parse;
use crate::reader_choices::{Checked, Choices};

/// Give the reader the text itself: it must only return.
#[cfg(fuzzing)]
pub(crate) fn raw(text: &str) {
    drop(parse("a.proto", text));
}

/// A file being written, with the records that it must give.
struct Writer<'a, 'b> {
    choices: &'a mut Choices<'b>,
    checked: &'a mut Checked,
    text: String,
    /// The kind and the symbol of each declaration.
    want: Vec<String>,
    proto2: bool,
}

impl Writer<'_, '_> {
    fn put(&mut self, text: std::fmt::Arguments<'_>) {
        // Writing to a string cannot fail.
        let _ = std::fmt::Write::write_fmt(&mut self.text, text);
    }

    fn declares(&mut self, kind: &str, symbol: &str) {
        self.want.push(format!("{kind} {symbol}"));
    }

    /// A comment that looks like declarations, braces and quotes.
    fn comment(&mut self) {
        let comment = match self.choices.below(8) {
            0 => "// message Fake { enum Fake {\n",
            1 => "/* service Fake { rpc Fake(Req) returns (Req); */\n",
            2 => "// it's \"unclosed {\n",
            3 => "/* } } } */\n",
            4 => "/** message Fake { **/\n",
            _ => return,
        };
        self.checked.has("comment");
        self.text.push_str(comment);
    }

    fn field(&mut self) {
        let label = if self.proto2 { "optional " } else { "" };
        self.put(format_args!("{label}string f = 1;\n"));
        if self.choices.one_in(3) {
            self.put(format_args!("{label}Req r = 2;\n"));
        }
    }

    fn enumeration(&mut self, scope: &str, name: &str) {
        let symbol = if scope.is_empty() {
            name.to_owned()
        } else {
            format!("{scope}.{name}")
        };
        self.declares("Enum", &symbol);
        let value = symbol.replace('.', "_");
        self.put(format_args!("enum {name} {{\n{value}_ZERO = 0;\n}}\n"));
    }

    fn message(&mut self, scope: &str, name: &str, depth: usize) {
        let symbol = if scope.is_empty() {
            name.to_owned()
        } else {
            format!("{scope}.{name}")
        };
        self.declares("Message", &symbol);
        self.put(format_args!("message {name} {{\n"));
        self.comment();
        self.field();
        if depth < 2 {
            for number in 0..self.choices.below(3) {
                self.checked.has("nested message");
                self.message(&symbol, &format!("N{number}"), depth + 1);
            }
            for number in 0..self.choices.below(2) {
                self.checked.has("nested enum");
                self.enumeration(&symbol, &format!("E{number}"));
            }
        }
        self.text.push_str("}\n");
    }

    fn service(&mut self, package: &str, name: &str) {
        let symbol = if package.is_empty() {
            name.to_owned()
        } else {
            format!("{package}.{name}")
        };
        self.declares("Service", &symbol);
        self.put(format_args!("service {name} {{\n"));
        self.comment();
        for number in 0..self.choices.below(3) {
            self.checked.has("method");
            self.declares("Operation", &format!("{symbol}.R{number}"));
            let stream = if self.choices.one_in(4) {
                "stream "
            } else {
                ""
            };
            let body = if self.choices.one_in(3) {
                self.checked.has("method with a body");
                " { option deprecated = true; }"
            } else {
                ";"
            };
            self.put(format_args!(
                "rpc R{number}({stream}Req) returns ({stream}Req){body}\n"
            ));
        }
        self.text.push_str("}\n");
    }
}

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let proto2 = choices.one_in(3);
    let package = choices.pick(&["", "p", "a.b"]);
    let mut writer = Writer {
        choices: &mut choices,
        checked: &mut checked,
        text: String::new(),
        want: vec!["Component #".to_owned()],
        proto2,
    };
    writer.text.push_str(if proto2 {
        "syntax = \"proto2\";\n"
    } else {
        "syntax = \"proto3\";\n"
    });
    if !package.is_empty() {
        writer.put(format_args!("package {package};\n"));
    }
    if writer.choices.one_in(2) {
        writer.checked.has("braces in a string");
        let option = writer.choices.pick(&[
            "option java_package = \"a{b\";\n",
            "option go_package = \"x}\\\"{y\";\n",
            "option objc_class_prefix = \"/* {\";\n",
            "option java_outer_classname = \"// }\";\n",
        ]);
        writer.text.push_str(option);
    }
    writer.comment();
    for number in 0..writer.choices.below(3) {
        writer.message(package, &format!("M{number}"), 0);
    }
    for number in 0..writer.choices.below(3) {
        writer.checked.has("enum");
        writer.enumeration(package, &format!("E{number}"));
    }
    for number in 0..writer.choices.below(3) {
        writer.checked.has("service");
        writer.service(package, &format!("S{number}"));
    }
    // What a cut-off file loses is the last declaration, whatever comes before.
    let last = writer.text.len();
    writer.message(package, "Req", 0);
    let mut must_refuse = false;
    match writer.choices.below(12) {
        7 => {
            writer.checked.has("message without a name");
            writer.text.push_str("message { }\n");
            must_refuse = true;
        }
        8 => {
            writer.checked.has("nesting too deep");
            for _ in 0..70 {
                writer.text.push_str("message D { ");
            }
            writer.text.push_str(&"}".repeat(70));
            must_refuse = true;
        }
        _ => {}
    }
    let mut text = std::mem::take(&mut writer.text);
    let mut want = std::mem::take(&mut writer.want);
    want.sort();
    if choices.one_in(8) {
        checked.has("cut off");
        // Inside the last declaration, which no shorter file can complete.
        let tail = text.len() - last - 1;
        text.truncate(last + 1 + choices.place(tail.saturating_sub(1)));
        must_refuse = true;
    }
    let read = parse("a.proto", &text)
        .map(|parsed| {
            let mut records: Vec<String> = parsed
                .records
                .into_iter()
                .map(|record| format!("{:?} {}", record.kind, record.id.locator))
                .collect();
            records.sort();
            records
        })
        .map_err(|_| "refused".to_owned());
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    #[trace("FR-271-AC-1", "FR-271-AC-3")]
    #[test]
    fn a_protobuf_file_is_read_whole_or_refused() {
        crate::reader_choices_tests::holds(
            super::check,
            &[
                "comment",
                "braces in a string",
                "nested message",
                "nested enum",
                "enum",
                "service",
                "method",
                "method with a body",
                "message without a name",
                "nesting too deep",
                "cut off",
                "sound",
            ],
        );
    }
}
