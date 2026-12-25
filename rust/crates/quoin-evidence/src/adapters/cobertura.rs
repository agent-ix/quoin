// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A Cobertura XML report → the line and branch counts of each file.
//!
//! The counts come from the `line` elements directly under the `lines` of a
//! class. The line totals of the report must agree with them; branch totals may
//! be above them, because a writer can count branches on lines it does not
//! list.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use super::coverage::{CoverageResult, ListedFile, check_size};
use super::xml::{self, Attributes, Refusal, Tag, position, refuse};
use crate::error::EvidenceError;
use crate::types::{Count, StatedTotals};

const ADAPTER: &str = "cobertura";

fn refusal(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

/// The elements the reader tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Element {
    Source,
    Class,
    Lines,
    Other,
}

/// What the classes of one `filename` list.
#[derive(Debug)]
struct File {
    seen_lines: BTreeSet<u64>,
    lines: Count,
    branches: Count,
    /// Every class of the file states a `branch-rate` of one.
    says_no_branch: bool,
}

/// The two totals the root states for lines or branches.
#[derive(Debug, Default, Clone, Copy)]
struct Totals {
    valid: Option<u64>,
    covered: Option<u64>,
}

impl Totals {
    fn count(self, what: &str) -> Result<Option<Count>, String> {
        match (self.valid, self.covered) {
            (None, None) => Ok(None),
            (Some(valid), Some(covered)) if covered <= valid => Ok(Some(Count { covered, valid })),
            (Some(valid), Some(covered)) => Err(format!(
                "{what}-covered is {covered}, above {what}-valid {valid}"
            )),
            _ => Err(format!(
                "only one of {what}-valid and {what}-covered is stated"
            )),
        }
    }
}

#[derive(Debug, Default)]
struct Report {
    stack: Vec<Element>,
    sources: BTreeSet<String>,
    /// The text of the open `source`.
    source: String,
    files: BTreeMap<String, File>,
    /// The `filename` of the open class.
    class: Option<String>,
    line_totals: Totals,
    branch_totals: Totals,
    /// A line states a branch.
    states_branches: bool,
}

/// A whole number in plain digits.
fn number(text: &str) -> Option<u64> {
    Some(text)
        .filter(|text| text.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|text| text.parse().ok())
}

/// The two numbers in the parentheses of `condition-coverage`, `50% (1/2)`.
fn condition(text: &str) -> Option<Count> {
    let (_, inside) = text.trim().strip_suffix(')')?.rsplit_once('(')?;
    let (covered, valid) = inside.split_once('/')?;
    let count = Count {
        covered: number(covered)?,
        valid: number(valid)?,
    };
    (count.covered <= count.valid).then_some(count)
}

fn add(total: Count, more: Count) -> Option<Count> {
    Some(Count {
        covered: total.covered.checked_add(more.covered)?,
        valid: total.valid.checked_add(more.valid)?,
    })
}

impl Report {
    fn root(&mut self, attributes: &Attributes<'_>, offset: usize) -> Result<(), Refusal> {
        let total = |name: &str| {
            attributes
                .get(name)
                .map(|value| {
                    number(value).map_or_else(
                        || refuse(offset, format!("{name}={value:?} is no whole number")),
                        Ok,
                    )
                })
                .transpose()
        };
        self.line_totals = Totals {
            valid: total("lines-valid")?,
            covered: total("lines-covered")?,
        };
        self.branch_totals = Totals {
            valid: total("branches-valid")?,
            covered: total("branches-covered")?,
        };
        Ok(())
    }

    fn class(&mut self, attributes: &Attributes<'_>, offset: usize) -> Result<(), Refusal> {
        let Some(name) = attributes.get("filename").filter(|name| !name.is_empty()) else {
            return refuse(offset, "a <class> without a filename");
        };
        let says_no_branch = attributes
            .get("branch-rate")
            .and_then(|rate| rate.parse::<f64>().ok())
            .is_some_and(|rate| (rate - 1.0).abs() < f64::EPSILON);
        self.files
            .entry(name.to_owned())
            .and_modify(|file| file.says_no_branch &= says_no_branch)
            .or_insert(File {
                seen_lines: BTreeSet::new(),
                lines: Count::default(),
                branches: Count::default(),
                says_no_branch,
            });
        self.class = Some(name.to_owned());
        Ok(())
    }

    fn line(&mut self, attributes: &Attributes<'_>, offset: usize) -> Result<(), Refusal> {
        let Some((name, file)) = self.class.as_ref().and_then(|name| {
            let file = self.files.get_mut(name)?;
            Some((name, file))
        }) else {
            return Ok(());
        };
        let attribute = |key: &str| attributes.get(key).and_then(number);
        let Some(line) = attribute("number").filter(|line| *line > 0) else {
            return refuse(offset, "a <line> without a line number");
        };
        let Some(hits) = attribute("hits") else {
            return refuse(offset, format!("line {line} of {name} has no hit count"));
        };
        if !file.seen_lines.insert(line) {
            return refuse(offset, format!("line {line} of {name} is listed twice"));
        }
        file.lines.valid += 1;
        file.lines.covered += u64::from(hits > 0);
        // Some writers emit `True`.
        let branch = match attributes.get("branch") {
            None => false,
            Some(value) if value.eq_ignore_ascii_case("true") => true,
            Some(value) if value.eq_ignore_ascii_case("false") => false,
            Some(value) => {
                return refuse(
                    offset,
                    format!("line {line} of {name} has branch={value:?}, not true or false"),
                );
            }
        };
        if branch {
            self.states_branches = true;
            let Some(sum) = attributes
                .get("condition-coverage")
                .and_then(condition)
                .and_then(|count| add(file.branches, count))
            else {
                return refuse(
                    offset,
                    format!("line {line} of {name} has no readable condition-coverage"),
                );
            };
            file.branches = sum;
        }
        Ok(())
    }
}

impl xml::Handler for Report {
    fn open(&mut self, tag: &Tag<'_>) -> Result<(), Refusal> {
        let parent = self.stack.last().copied();
        if parent.is_none() {
            if tag.name != "coverage" {
                return refuse(
                    tag.offset,
                    format!("the root element is <{}>, not <coverage>", tag.name),
                );
            }
            self.root(&tag.attributes, tag.offset)?;
        }
        let element = match tag.name {
            "source" => {
                self.source.clear();
                Element::Source
            }
            "class" => {
                self.class(&tag.attributes, tag.offset)?;
                Element::Class
            }
            // The lines under `methods` repeat those of the class.
            "lines" if parent == Some(Element::Class) => Element::Lines,
            "line" if parent == Some(Element::Lines) => {
                self.line(&tag.attributes, tag.offset)?;
                Element::Other
            }
            _ => Element::Other,
        };
        self.stack.push(element);
        Ok(())
    }

    fn close(&mut self, _: &str) -> Result<(), Refusal> {
        match self.stack.pop() {
            Some(Element::Source) => {
                self.sources.insert(self.source.trim().to_owned());
            }
            Some(Element::Class) => self.class = None,
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, content: &str) {
        if self.stack.last() == Some(&Element::Source) {
            self.source.push_str(content);
        }
    }
}

/// `filename` from the one `source` of the report. An empty source is the
/// repository root.
fn joined(source: &str, filename: &str) -> String {
    if source.is_empty() || filename.starts_with('/') {
        return filename.to_owned();
    }
    format!("{}/{filename}", source.trim_end_matches('/'))
}

impl Report {
    /// The figures, after the totals of the report were held against them.
    fn figures(self) -> Result<CoverageResult, EvidenceError> {
        if self.sources.len() > 1 {
            return Err(refusal(format!(
                "the report has {} different sources, and a filename could belong to any of them; \
                 record the output of `coverage lcov`, whose paths are relative to the project. For Go, \
                 convert with `gcov2lcov`, or record one report for each module",
                self.sources.len()
            )));
        }
        let source = self.sources.into_iter().next().unwrap_or_default();
        let (mut lines, mut branches) = (Count::default(), Count::default());
        let mut files = Vec::new();
        for (name, file) in self.files {
            let too_large = || refusal("the counts are too large to keep");
            lines = add(lines, file.lines).ok_or_else(too_large)?;
            branches = add(branches, file.branches).ok_or_else(too_large)?;
            files.push(ListedFile {
                path: joined(&source, &name),
                lines: file.lines,
                branches: file.branches,
                says_no_branch: file.says_no_branch,
            });
        }
        if let Some(stated) = self.line_totals.count("lines").map_err(refusal)?
            && stated != lines
        {
            return Err(refusal(format!(
                "lines-valid={} and lines-covered={} disagree with the report's lines, which are {} \
                 of which {} covered — a part of the report is missing",
                stated.valid, stated.covered, lines.valid, lines.covered
            )));
        }
        let stated = self.branch_totals.count("branches").map_err(refusal)?;
        if let Some(stated) = stated
            && (stated.valid < branches.valid || stated.covered < branches.covered)
        {
            return Err(refusal(format!(
                "branches-valid={} and branches-covered={} are below the listed branches, {} of \
                 which {} covered",
                stated.valid, stated.covered, branches.valid, branches.covered
            )));
        }
        let kept = stated.filter(|stated| *stated != branches);
        let states_branches = self.states_branches || stated.is_some_and(|stated| stated.valid > 0);
        CoverageResult::new(
            ADAPTER,
            files,
            states_branches,
            kept.map(|branches| StatedTotals {
                lines: None,
                branches: Some(branches),
            }),
        )
    }
}

/// Parse a Cobertura `coverage` document.
///
/// # Errors
///
/// Refuses a report that is empty, too large, not well-formed XML of a
/// `coverage` document, has a line that cannot be read or is listed twice, more
/// than one `source`, totals that disagree with its lines, or lists no line.
#[implements(
    "FR-290-AC-4",
    "FR-290-AC-5",
    "FR-290-AC-6",
    "FR-290-AC-7",
    "FR-290-AC-8",
    "FR-290-AC-9",
    "FR-290-AC-11",
    "FR-290-AC-12"
)]
pub fn parse_cobertura(raw: &str) -> Result<CoverageResult, EvidenceError> {
    check_size(ADAPTER, raw)?;
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut report = Report::default();
    xml::walk(raw, "Cobertura XML", &mut report)
        .map_err(|error| refusal(format!("{}: {}", position(raw, error.offset), error.reason)))?;
    report.figures()
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::parse_cobertura;
    use crate::types::{Branches, Count, StatedTotals};

    macro_rules! sample {
        ($name:literal) => {
            include_str!(concat!("../../tests/fixtures/cobertura-", $name, ".xml"))
        };
    }
    const PY_BRANCH: &str = sample!("py-branch");
    const PY_NO_BRANCH: &str = sample!("py-nobranch");
    const PY_FLAT: &str = sample!("py-flat");
    const VITEST_V8: &str = sample!("vitest-v8");
    const VITEST_ISTANBUL: &str = sample!("vitest-istanbul");

    const fn count(covered: u64, valid: u64) -> Count {
        Count { covered, valid }
    }

    const fn measured(covered: u64, valid: u64) -> Branches {
        Branches::Measured(count(covered, valid))
    }

    type Listed = (String, Count, Branches);

    fn files(raw: &str) -> Vec<Listed> {
        let result = parse_cobertura(raw).unwrap();
        result
            .files
            .into_iter()
            .map(|file| (file.path, file.lines, file.branches))
            .collect()
    }

    /// `PY_FLAT` with one edit.
    fn edited(from: &str, to: &str) -> String {
        assert!(PY_FLAT.contains(from), "{from}");
        PY_FLAT.replacen(from, to, 1)
    }

    fn refusal(raw: &str) -> String {
        parse_cobertura(raw)
            .expect_err("the report must be refused")
            .to_string()
    }

    #[trace("FR-290-AC-1", "FR-290-AC-3", "FR-290-AC-6", "FR-290-AC-7")]
    #[test]
    fn a_vitest_report_keeps_the_branch_totals_above_its_lines() {
        for raw in [VITEST_V8, VITEST_ISTANBUL] {
            let calc = ("/work/src/calc.ts".to_owned(), count(6, 9), measured(4, 8));
            let flat = ("/work/src/flat.ts".to_owned(), count(1, 1), measured(0, 0));
            assert_eq!(files(raw), [calc, flat]);
            let totals = StatedTotals {
                lines: None,
                branches: Some(count(4, 9)),
            };
            assert_eq!(parse_cobertura(raw).unwrap().stated_totals, Some(totals));
        }
    }

    #[trace("FR-290-AC-1", "FR-290-AC-4", "FR-290-AC-5")]
    #[test]
    fn a_coverage_py_report_says_whether_branches_were_measured() {
        fn branches(raw: &str) -> Vec<Branches> {
            files(raw).iter().map(|file| file.2).collect()
        }
        assert_eq!(branches(PY_NO_BRANCH), [Branches::NotMeasured; 4]);
        assert_eq!(
            branches(PY_BRANCH),
            [
                measured(0, 0),
                measured(4, 6),
                measured(0, 0),
                measured(0, 0)
            ]
        );
        assert_eq!(parse_cobertura(PY_BRANCH).unwrap().stated_totals, None);
        // `branch-rate="1"` and no branch anywhere proves nothing.
        assert_eq!(branches(PY_FLAT), [Branches::NotMeasured]);
        for rate in [r#" branch-rate="0""#, ""] {
            let raw = PY_FLAT.replace(r#" branch-rate="1""#, rate);
            assert_eq!(branches(&raw), [Branches::NotMeasured], "{rate:?}");
        }
        // Branches measured, and a class that does not say it has none.
        let raw = PY_BRANCH.replace(
            r#"filename="src/dosing/flat.py" complexity="0" line-rate="1" branch-rate="1""#,
            r#"filename="src/dosing/flat.py" complexity="0" line-rate="1" branch-rate="0""#,
        );
        assert_eq!(branches(&raw)[2], Branches::NotMeasured);
    }

    #[trace("FR-290-AC-6")]
    #[test]
    fn two_classes_of_one_filename_are_one_file() {
        let raw = r#"<coverage><packages><package><classes>
            <class filename="a.go"><lines><line number="1" hits="1"/></lines></class>
            <class filename="a.go"><methods><method><lines><line number="1" hits="1"/></lines></method></methods>
            <lines><line number="2" hits="0"/></lines></class>
            </classes></package></packages></coverage>"#;
        assert_eq!(
            files(raw),
            [("a.go".to_owned(), count(1, 2), Branches::NotMeasured)]
        );
        let twice = raw.replace(r#"number="2""#, r#"number="1""#);
        assert!(refusal(&twice).contains("line 1 of a.go is listed twice"));
    }

    #[trace("FR-290-AC-8")]
    #[test]
    fn totals_that_disagree_with_the_lines_are_refused() {
        for (from, to, reason) in [
            (r#"lines-valid="3""#, r#"lines-valid="4""#, "disagree"),
            (r#"lines-covered="3""#, r#"lines-covered="2""#, "disagree"),
            (
                r#"lines-covered="3""#,
                r#"lines-covered="4""#,
                "above lines-valid",
            ),
            (r#" lines-covered="3""#, "", "only one of lines-valid"),
            (r#" branches-covered="0""#, "", "only one of branches-valid"),
            (
                r#"branches-covered="0""#,
                r#"branches-covered="1""#,
                "above branches-valid",
            ),
            (
                r#"lines-valid="3""#,
                r#"lines-valid="x""#,
                "no whole number",
            ),
        ] {
            let message = refusal(&edited(from, to));
            assert!(message.contains(reason), "{to}: {message}");
        }
        for (from, to) in [
            (r#"branches-valid="6""#, r#"branches-valid="5""#),
            (r#"branches-covered="4""#, r#"branches-covered="3""#),
        ] {
            let message = refusal(&PY_BRANCH.replacen(from, to, 1));
            assert!(message.contains("below the listed"), "{message}");
        }
    }

    #[trace("FR-290-AC-9")]
    #[test]
    fn a_report_with_nothing_in_it_is_refused() {
        assert!(refusal("").contains("empty"));
        assert!(refusal("<coverage/>").contains("names no file"));
        let none = r#"<coverage><class filename="a"><lines/></class></coverage>"#;
        assert!(refusal(none).contains("lists no line"));
    }

    #[trace("FR-290-AC-11")]
    #[test]
    fn a_document_that_cannot_be_read_completely_is_refused() {
        let deep = |levels: usize| {
            let inner = levels - 1;
            edited(
                "<sources>",
                &format!("{}{}<sources>", "<a>".repeat(inner), "</a>".repeat(inner)),
            )
        };
        assert!(parse_cobertura(&deep(64)).is_ok());
        let cut = &PY_FLAT[..PY_FLAT.find("</lines>").unwrap()];
        let declared = "<?xml version=\"1.0\" ?>";
        for (raw, reason) in [
            (cut.to_owned(), "ends before <lines> is closed"),
            (
                "<testsuite/>".to_owned(),
                "root element is <testsuite>, not <coverage>",
            ),
            (
                edited(declared, "<!DOCTYPE coverage [<!ENTITY a \"b\">]>"),
                "internal subset",
            ),
            (edited("<source>", "<source>&nbsp;"), "predefine"),
            (
                edited(
                    "<sources>",
                    &format!("{}{}<sources>", "<a>".repeat(64), "</a>".repeat(64)),
                ),
                "more than 64 deep",
            ),
            (
                edited(r#"hits="1""#, r#"hits="1" branch="true""#),
                "condition-coverage",
            ),
            (
                edited(
                    r#"hits="1""#,
                    r#"hits="1" branch="true" condition-coverage="half""#,
                ),
                "condition-coverage",
            ),
            (edited(r#" hits="1""#, ""), "has no hit count"),
            (
                edited("<line number=", "<line nr="),
                "without a line number",
            ),
        ] {
            let message = refusal(&raw);
            assert!(message.contains(reason), "{reason}: {message}");
            assert!(message.contains("line "), "{message}");
        }
        // Named, never opened: no such file exists.
        let external = edited(
            declared,
            r#"<!DOCTYPE coverage SYSTEM "file:///nonexistent/coverage.dtd">"#,
        );
        assert!(parse_cobertura(&external).is_ok());
    }

    #[trace("FR-290-AC-11")]
    #[test]
    fn a_branch_value_is_read_in_any_letter_case() {
        let report = |attributes: &str| {
            format!(
                r#"<coverage><class filename="a.py"><lines><line number="1" hits="1" {attributes}/></lines></class></coverage>"#
            )
        };
        for value in ["true", "True", "TRUE"] {
            let raw = report(&format!(
                r#"branch="{value}" condition-coverage="50% (1/2)""#
            ));
            assert_eq!(files(&raw)[0].2, measured(1, 2), "{value}");
            let message = refusal(&report(&format!(r#"branch="{value}""#)));
            assert!(message.contains("condition-coverage"), "{message}");
        }
        for value in ["false", "False"] {
            let raw = report(&format!(r#"branch="{value}""#));
            assert_eq!(files(&raw)[0].2, Branches::NotMeasured, "{value}");
        }
        for value in ["yes", "1", ""] {
            let message = refusal(&report(&format!(r#"branch="{value}""#)));
            assert!(message.contains("not true or false"), "{value}: {message}");
        }
    }

    #[trace("FR-290-AC-12")]
    #[test]
    fn a_filename_is_joined_to_the_one_source() {
        let path = |raw: &str| files(raw)[0].0.clone();
        assert_eq!(path(PY_FLAT), "/work/src/dosing/flat.py");
        let empty = edited("<source>/work</source>", "<source></source>");
        assert_eq!(path(&empty), "src/dosing/flat.py");
        let same = edited(
            "<source>/work</source>",
            "<source>/work</source><source>/work</source>",
        );
        assert_eq!(path(&same), "/work/src/dosing/flat.py");
        let two = edited(
            "<source>/work</source>",
            "<source>/work</source><source>/other</source>",
        );
        assert!(refusal(&two).contains("coverage lcov"));
    }
}
