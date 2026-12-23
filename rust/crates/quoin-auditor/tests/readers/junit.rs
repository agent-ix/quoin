// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `JUnit`: the stored entries are the cases of the report, or it is refused
//! (FR-033-AC-4, AC-5; the spellings are those that XML allows).

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_junit;

use crate::choices::{Checked, Choices};

const TICKET: &str = "PLAT-2548";

/// What the product has to store of a case.
#[derive(Debug, PartialEq)]
struct Case {
    symbol: String,
    outcome: Outcome,
    file: Option<String>,
    traces: Option<Vec<String>>,
}

struct Writer<'a> {
    choices: Choices<'a>,
    checked: Checked,
    text: String,
}

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut writer = Writer {
        choices: Choices::new(bytes),
        checked: Checked::default(),
        text: String::new(),
    };
    let cases = writer.report();
    let Writer {
        mut choices,
        mut checked,
        mut text,
    } = writer;
    let mut want = Some(&cases);
    if choices.one_in(6) {
        checked.ticket(TICKET, "cut off");
        // A report that lacks its last `>` or more is no XML document.
        let mut end = choices.place(text.trim_end().len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        want = None;
    } else if checked.has.contains("states more tests") {
        want = None;
    }
    let read = parse_junit(&text).map_err(|error| error.to_string());
    let read = read.map(|result| {
        let entries = result.entries.into_iter().map(|entry| Case {
            symbol: entry.symbol.as_str().to_owned(),
            outcome: entry.outcome,
            file: entry.path,
            traces: entry.trace_ids,
        });
        entries.collect::<Vec<_>>()
    });
    checked.compare(&text, read, want);
    checked
}

impl Writer<'_> {
    fn report(&mut self) -> Vec<Case> {
        let count = 1 + self.choices.below(5);
        if self.choices.one_in(2) {
            self.text += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
        }
        self.text += "<testsuites";
        if self.choices.one_in(6) {
            self.checked.ticket(TICKET, "states more tests");
            self.text += &format!(" tests=\"{}\"", count + 1);
        }
        self.text += "><testsuite name=\"suite\">\n";
        let mut depth = 1;
        let mut cases = Vec::new();
        for number in 0..count {
            if self.choices.one_in(5) {
                self.checked.has("nested suite");
                self.text += "<testsuite>";
                depth += 1;
            }
            cases.push(self.case(number));
            match self.choices.below(8) {
                6 => self.text += "<!-- one more -->",
                7 => {
                    self.checked.ticket(TICKET, "case in a comment");
                    self.text += "<!-- <testcase name=\"off\"/> -->";
                }
                _ => {}
            }
            self.text += "\n";
            if depth > 1 && self.choices.one_in(3) {
                self.text += "</testsuite>";
                depth -= 1;
            }
        }
        self.text += &"</testsuite>".repeat(depth);
        self.text += "</testsuites>\n";
        cases
    }

    fn case(&mut self, number: usize) -> Case {
        let outcome = self.choices.pick(&[
            Outcome::Pass,
            Outcome::Fail,
            Outcome::Error,
            Outcome::Skip,
            Outcome::Fail,
        ]);
        let title = self.choices.pick(&[
            "adds",
            "a > b",
            "a < b & c",
            "says \"no\"",
            "it's",
            "closes </testcase>",
            "écrit 3 €",
        ]);
        let title = format!("{title} #{number}");
        let file = self.choices.one_in(3).then_some("tests/a.rs");
        let traces: &[&str] =
            self.choices
                .pick(&[&[], &["FR-1-AC-1"], &["FR-1-AC-1", "FR-1-AC-2"]]);

        self.text += self.choices.pick(&["<testcase", "<testcase\n "]);
        self.attribute("classname", "suite.k");
        self.attribute("name", &title);
        if let Some(file) = file {
            self.attribute("file", file);
        }
        let output = self.choices.below(6);
        if outcome == Outcome::Pass && traces.is_empty() && output < 3 {
            self.text += self.choices.pick(&["/>", " />", "></testcase>"]);
        } else {
            self.text += ">";
            if !traces.is_empty() {
                self.text += "<properties><property";
                self.attribute("name", "trace");
                self.attribute("value", &traces.join(","));
                self.text += "/></properties>";
            }
            self.output(output);
            self.mark(outcome);
            self.text += self.choices.pick(&["</testcase>", "</testcase >"]);
        }
        Case {
            symbol: format!("suite::k::{title}"),
            outcome,
            file: file.map(str::to_owned),
            traces: (!traces.is_empty()).then(|| traces.iter().map(|&id| id.to_owned()).collect()),
        }
    }

    /// The output of the test, which never says anything about its outcome.
    fn output(&mut self, which: usize) {
        self.text += match which {
            3 => "<system-out>3 &lt; 4, &lt;failure/&gt;</system-out>",
            4 => {
                self.checked.ticket(TICKET, "markup in CDATA");
                "<system-out><![CDATA[</testcase><testcase name=\"no\"/>]]></system-out>"
            }
            5 => {
                self.checked.ticket(TICKET, "markup in CDATA");
                "<system-out><![CDATA[<error/>]]></system-out>"
            }
            _ => "",
        };
    }

    fn mark(&mut self, outcome: Outcome) {
        self.text += match outcome {
            Outcome::Pass => "",
            Outcome::Skip => "<skipped/>",
            Outcome::Fail => self.choices.pick(&[
                "<failure/>",
                "<failure message=\"no\">left: 1</failure>",
                "<failure type=\"x\"></failure>",
                "<skipped/><failure/>",
            ]),
            // "`error` outranks `failure`".
            Outcome::Error => {
                self.choices
                    .pick(&["<error/>", "<failure/><error/>", "<error>broke</error>"])
            }
        };
    }

    fn attribute(&mut self, name: &str, value: &str) {
        let quote = if self.choices.one_in(12) {
            self.checked.ticket(TICKET, "single quotes");
            '\''
        } else {
            '"'
        };
        let mut written = String::new();
        let referenced = self.choices.one_in(12);
        if referenced {
            self.checked.ticket(TICKET, "character reference");
        }
        for (at, letter) in value.chars().enumerate() {
            match letter {
                '&' => written += "&amp;",
                '<' => written += "&lt;",
                '>' if self.choices.one_in(3) => {
                    self.checked.ticket(TICKET, "plain > in an attribute");
                    written.push('>');
                }
                '>' => written += "&gt;",
                '"' if quote == '"' => written += "&quot;",
                '\'' if quote == '\'' => written += "&apos;",
                _ if referenced && at == 0 => {
                    written += &format!("&#{};", u32::from(letter));
                }
                _ => written.push(letter),
            }
        }
        self.text += &format!(" {name}={quote}{written}{quote}");
    }
}
