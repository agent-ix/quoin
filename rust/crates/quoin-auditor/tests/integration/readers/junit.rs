// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `JUnit` reports that are written from a list of cases: the stored entries are
//! those cases, each once with its own name and outcome, or the report is
//! refused (FR-033-AC-18 to AC-21, AC-16; FR-120-AC-1, AC-3).

use std::fmt::Write as _;

use quoin_evidence::Outcome;
use quoin_evidence::adapters::parse_junit_for_tool;

use super::choices::{Checked, Choices};

/// What the product has to store of a case.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Case {
    pub(crate) symbol: String,
    pub(crate) outcome: Outcome,
    file: Option<String>,
    traces: Option<Vec<String>>,
}

/// One way to state an outcome: the attributes and the body of the case, and
/// what the table of FR-033 makes of it. `None` refuses the report.
struct Mark {
    attributes: &'static str,
    body: &'static str,
    outcome: Option<Outcome>,
    /// The body shows a failure, also one that the last attempt did not have.
    shows_failure: bool,
    /// The case did not run, or an attempt of it failed again.
    is_unfinished: bool,
}

const fn mark(attributes: &'static str, body: &'static str, outcome: Outcome) -> Mark {
    Mark {
        attributes,
        body,
        outcome: Some(outcome),
        shows_failure: matches!(outcome, Outcome::Fail | Outcome::Error),
        is_unfinished: false,
    }
}

const fn unfinished(attributes: &'static str, body: &'static str, outcome: Outcome) -> Mark {
    Mark {
        is_unfinished: true,
        ..mark(attributes, body, outcome)
    }
}

const fn refused(attributes: &'static str) -> Mark {
    Mark {
        outcome: None,
        ..mark(attributes, "", Outcome::Pass)
    }
}

static MARKS: [Mark; 43] = [
    mark("", "", Outcome::Pass),
    mark("", "<failure/>", Outcome::Fail),
    mark("", "<error/>", Outcome::Error),
    mark("", "<skipped/>", Outcome::Skip),
    mark(" time=\"0.1\"", "", Outcome::Pass),
    mark(
        "",
        "<failure message=\"a > b\">left: 1</failure>",
        Outcome::Fail,
    ),
    mark(
        "",
        "<failure><![CDATA[</failure><skipped/>]]></failure>",
        Outcome::Fail,
    ),
    mark("", "<skipped/><failure/>", Outcome::Fail),
    mark("", "<failure/><error/>", Outcome::Error),
    mark(
        "",
        "<error>broke</error><failure/><skipped/>",
        Outcome::Error,
    ),
    mark(" status=\"run\" result=\"completed\"", "", Outcome::Pass),
    mark(" status=\"Passed\"", "", Outcome::Pass),
    mark(" status=\"passed\"", "<failure/>", Outcome::Fail),
    mark(" status=\"\"", "", Outcome::Pass),
    mark(" status=\"failed\"", "", Outcome::Fail),
    mark(" result=\"FAILURE \"", "", Outcome::Fail),
    mark(" result=\"timeout\"", "", Outcome::Fail),
    mark(" status=\"&#102;ail\"", "", Outcome::Fail),
    mark(" status=\"errored\"", "", Outcome::Error),
    mark(" result=\"interrupted\"", "", Outcome::Error),
    mark(" status=\"failed\"", "<error/>", Outcome::Error),
    mark(
        " status=\"notrun\" result=\"suppressed\"",
        "",
        Outcome::Skip,
    ),
    mark(" status=\"run\" result=\"skipped\"", "", Outcome::Skip),
    mark(" result=\"inconclusive\"", "", Outcome::Skip),
    refused(" status=\"purple\""),
    refused(" result=\"not failed\""),
    refused(" status=\"passed\" result=\"2\""),
    mark(" status=\"purple\"", "<failure/>", Outcome::Fail),
    mark(" status=\"purple\"", "<skipped/>", Outcome::Skip),
    // The last attempt passed.
    Mark {
        shows_failure: true,
        ..mark(
            "",
            "<flakyFailure>once</flakyFailure><flakyError/>",
            Outcome::Pass,
        )
    },
    mark("", "<failure/><rerunFailure/>", Outcome::Fail),
    // Unknown to Quoin: a pass, of which `junit_scan` wants a warning.
    mark("", "<verdict>bad</verdict>", Outcome::Pass),
    mark(" executed=\"false\"", "", Outcome::Pass),
    mark(" state=\"failed\"", "", Outcome::Pass),
    unfinished("", "<failure/><rerunError/>", Outcome::Error),
    unfinished("", "<rerunFailure/>", Outcome::Fail),
    unfinished("", "<rerunError>again</rerunError>", Outcome::Error),
    unfinished("", "<warning/>", Outcome::Skip),
    unfinished("", "<aborted/>", Outcome::Skip),
    unfinished(" ignored=\"true\"", "", Outcome::Skip),
    unfinished(" incomplete=\"true\"", "", Outcome::Skip),
    unfinished(" incomplete=\"true\"", "<failure/>", Outcome::Fail),
    unfinished(" status=\"purple\"", "<warning/>", Outcome::Skip),
];

/// A report, the tool it is recorded under and the cases in it. `None` when it
/// has to be refused.
pub(crate) struct Report {
    pub(crate) text: String,
    pub(crate) tool: &'static str,
    pub(crate) cases: Option<Vec<Case>>,
    pub(crate) checked: Checked,
}

struct Writer<'a> {
    choices: Choices<'a>,
    checked: Checked,
    text: String,
    /// The prefix of every element, with its colon.
    prefix: &'static str,
    is_pytest: bool,
    cases: Vec<Case>,
    must_refuse: bool,
}

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let report = report(bytes);
    let mut checked = report.checked;
    let read = parse_junit_for_tool(&report.text, report.tool);
    let read = read.map_err(|error| error.to_string()).map(|result| {
        let entries = result.entries.into_iter().map(|entry| Case {
            symbol: entry.symbol.as_str().to_owned(),
            outcome: entry.outcome,
            file: entry.path,
            traces: entry.trace_ids,
        });
        entries.collect::<Vec<_>>()
    });
    checked.compare(&report.text, &read, report.cases.as_ref());
    checked
}

pub(crate) fn report(bytes: &[u8]) -> Report {
    let mut choices = Choices::new(bytes);
    let is_pytest = choices.one_in(4);
    let prefix = if choices.one_in(6) { "ju:" } else { "" };
    let mut writer = Writer {
        choices,
        checked: Checked::default(),
        text: String::new(),
        prefix,
        is_pytest,
        cases: Vec::new(),
        must_refuse: false,
    };
    writer.document();
    let Writer {
        mut choices,
        mut checked,
        mut text,
        cases,
        mut must_refuse,
        ..
    } = writer;
    if choices.one_in(6) {
        checked.has("CRLF");
        text = text.replace('\n', "\r\n");
    }
    if choices.one_in(6) {
        checked.has("byte order mark");
        text.insert(0, '\u{feff}');
    }
    if choices.one_in(8) {
        checked.has("cut off");
        // A report that lacks its last `>` or more is no XML document.
        let mut end = choices.place(text.trim_end().len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        must_refuse = true;
    }
    Report {
        text,
        tool: if is_pytest {
            "pytest 9.2.0"
        } else {
            "cargo-nextest 0.9"
        },
        cases: (!must_refuse).then_some(cases),
        checked,
    }
}

impl Writer<'_> {
    fn start(&mut self, element: &str) {
        let _ = write!(self.text, "<{}{element}", self.prefix);
    }

    fn end(&mut self, element: &str) {
        let _ = write!(self.text, "</{}{element}>", self.prefix);
    }

    fn document(&mut self) {
        self.text += self.choices.pick(&[
            "",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<?xml version='1.0'?>\n<!DOCTYPE testsuites>\n",
            "<!-- <testcase name=\"off\"/> -->\n",
        ]);
        self.start("testsuites");
        if !self.prefix.is_empty() {
            self.checked.has("prefix");
            self.text += " xmlns:ju=\"https://junit.example\"";
        }
        self.text += ">\n";
        let extra = if self.choices.one_in(40) {
            self.checked.has("too deep");
            self.must_refuse = true;
            64
        } else {
            0
        };
        for _ in 0..extra {
            self.start("testsuite");
            self.text += ">";
        }
        for _ in 0..=self.choices.below(2) {
            self.suite(0);
        }
        for _ in 0..extra {
            self.end("testsuite");
        }
        // A report without a case is refused.
        if self.cases.is_empty() {
            self.checked.has("no case");
            self.must_refuse = true;
        }
        self.end("testsuites");
        self.text += "\n";
    }

    /// One suite with everything below it. True when a failure is shown there.
    fn suite(&mut self, depth: usize) -> bool {
        self.start("testsuite");
        let at = self.text.len();
        self.text += ">\n";
        let first = self.cases.len();
        let mut shows_failure = false;
        for _ in 0..self.choices.below(4) {
            if depth < 3 && self.choices.one_in(5) {
                self.checked.has("nested suite");
                shows_failure |= self.suite(depth + 1);
            } else {
                shows_failure |= self.case();
            }
            self.text += self.choices.pick(&[
                "\n",
                "<!-- one more -->",
                "<!-- <testcase name=\"off\"><failure/></testcase> -->",
                "<?note <failure/> ?>",
                "<system-out>4 &lt; 5</system-out>",
            ]);
        }
        let below = self.cases.len() - first;
        let declared = match self.choices.below(8) {
            5 => format!(" tests=\"{below}\""),
            // Subtests, assertions and repeated attempts are counted by some.
            6 => format!(" tests='{}' skipped=\"9\"", below + 1),
            7 => {
                if !shows_failure {
                    self.checked.has("failure that no case shows");
                    self.must_refuse = true;
                }
                let one = self.choices.pick(&[
                    " failures=\"1\"",
                    " failures=\"0\" errors=\"2\"",
                    " errors=\"some\"",
                ]);
                one.to_owned()
            }
            _ => String::new(),
        };
        self.text.insert_str(at, &declared);
        self.end("testsuite");
        shows_failure
    }

    /// One case. True when it shows a failure.
    fn case(&mut self) -> bool {
        let number = self.cases.len();
        let at = self.choices.below(MARKS.len());
        let mark = &MARKS[at];
        let title = self.choices.pick(&[
            "adds",
            "a > b",
            "a < b & c",
            "says \"no\"",
            "it's",
            "ends </testcase>",
            "écrit 3 €",
            "<failure/>",
        ]);
        let title = format!("{title} #{number}");
        let class = self.choices.pick(&["suite.k", "", "suite.TestK", "a::b"]);
        let is_unnamed = self.choices.one_in(16);
        let file = self.choices.one_in(3).then_some("tests/a.rs");
        let traces: &[&str] =
            self.choices
                .pick(&[&[], &["FR-1-AC-1"], &["FR-1-AC-1", "FR-1-AC-2"]]);

        if mark.is_unfinished {
            self.checked.has("did not run or failed again");
        }
        let symbol = if is_unnamed {
            self.checked.has("case without a name");
            // No entry could name its failure.
            if matches!(mark.outcome, Some(Outcome::Fail | Outcome::Error)) {
                self.must_refuse = true;
            }
            "(unnamed test case)".to_owned()
        } else if self.is_pytest && class == "suite.TestK" {
            format!("TestK.{title}")
        } else if self.is_pytest || class.is_empty() {
            title.clone()
        } else {
            format!("{}::{title}", class.replace('.', "::"))
        };

        self.start("testcase");
        self.text += self.choices.pick(&["", "\n", "\t"]);
        if !is_unnamed {
            self.attribute("classname", class);
            self.attribute("name", &title);
        }
        if let Some(file) = file {
            self.attribute("file", file);
        }
        self.text += mark.attributes;
        let output = self.choices.pick(&[
            "",
            "",
            "",
            "<system-out>&lt;failure/&gt; &#38; 3</system-out>",
            "<system-out><![CDATA[</testcase><testcase name=\"no\"/>]]></system-out>",
            "<system-err><![CDATA[<error/>]]></system-err>",
            "<!-- <failure/> -->",
        ]);
        if mark.body.is_empty() && output.is_empty() && traces.is_empty() {
            self.text += self.choices.pick(&["/>", " />"]);
            if self.text.ends_with(" />") {
                self.checked.has("self-closing with a space");
            }
        } else {
            self.text += ">";
            self.traces(traces);
            self.text += output;
            self.body(mark.body);
            self.end("testcase");
        }
        if let Some(outcome) = mark.outcome {
            self.cases.push(Case {
                symbol,
                outcome,
                file: file.map(str::to_owned),
                traces: (!traces.is_empty())
                    .then(|| traces.iter().map(|&id| id.to_owned()).collect()),
            });
        } else {
            self.checked.has("unknown word");
            self.must_refuse = true;
        }
        mark.shows_failure
    }

    /// The elements of a mark, with the prefix of the report.
    fn body(&mut self, body: &str) {
        if self.prefix.is_empty() || body.contains("CDATA") {
            // An element without the prefix has the same local name.
            self.text += body;
        } else {
            let closed = body.replace("</", "\0");
            let started = closed.replace('<', &format!("<{}", self.prefix));
            self.text += &started.replace('\0', &format!("</{}", self.prefix));
        }
    }

    fn traces(&mut self, traces: &[&str]) {
        if traces.is_empty() {
            return;
        }
        self.start("properties");
        self.text += ">";
        self.start("property");
        self.attribute("name", "trace");
        let listed = traces.join(",");
        if self.choices.one_in(4) {
            self.checked.has("property with text");
            let _ = write!(self.text, "><![CDATA[{listed}]]>");
            self.end("property");
        } else {
            self.attribute("value", &listed);
            self.text += "/>";
        }
        self.end("properties");
    }

    fn attribute(&mut self, name: &str, value: &str) {
        let quote = if self.choices.one_in(6) { '\'' } else { '"' };
        let is_referenced = self.choices.one_in(6);
        let is_plain = self.choices.one_in(2);
        let mut written = String::new();
        for (at, letter) in value.chars().enumerate() {
            match letter {
                '&' => written += "&amp;",
                '<' => written += "&lt;",
                '>' if !is_plain => written += "&gt;",
                '"' if quote == '"' => written += "&quot;",
                '\'' if quote == '\'' => written += "&apos;",
                _ if is_referenced && at == 0 => {
                    let _ = write!(written, "&#x{:x};", u32::from(letter));
                }
                _ => written.push(letter),
            }
        }
        let _ = write!(self.text, " {name}={quote}{written}{quote}");
    }
}
