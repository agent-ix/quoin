// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Combining the `JUnit` reports of one suite run in parts.
//!
//! Some crates must be built and run apart from the rest of the workspace
//! (`quoin-jev` reads JSON numbers differently when other crates enable
//! `serde_json/arbitrary_precision`). Each part writes its own nextest report;
//! the suite's run is all of them, so they are combined into one report before
//! annotation and recording. Every `<testsuite>` is kept byte for byte.

use std::sync::LazyLock;

use regex::Regex;

use crate::error::Error;

/// The root start tag of a nextest report.
static ROOT: LazyLock<Regex> = LazyLock::new(|| compiled(r"<testsuites\b([^>]*?)>"));

/// One `name="value"` attribute.
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| compiled(r#"([\w:.\-]+)\s*=\s*"([^"]*)""#));

const ROOT_END: &str = "</testsuites>";

/// The root attributes that count the cases below them.
const COUNTS: [&str; 3] = ["tests", "failures", "errors"];

#[allow(
    clippy::expect_used,
    reason = "patterns are module literals exercised by this module's tests; a failure is a typo caught by the suite, not a runtime condition"
)]
fn compiled(pattern: &'static str) -> Regex {
    Regex::new(pattern).expect("pattern literal must compile")
}

/// One report holding every `<testsuite>` of `reports`, in the order given.
///
/// One report is returned unchanged. For several, the combined root keeps the
/// first report's attributes with `tests`, `failures` and `errors` summed over
/// all of them, so the root still counts what it holds.
///
/// # Errors
///
/// [`Error::Report`] names the report (by position) that has no
/// `<testsuites>` root or a count that is not a number.
pub(crate) fn combine(reports: &[String]) -> Result<String, Error> {
    if let [only] = reports {
        return Ok(only.clone());
    }
    let mut parts = Vec::with_capacity(reports.len());
    for (index, report) in reports.iter().enumerate() {
        parts.push(Part::read(report).ok_or_else(|| {
            Error::Report(format!(
                "JUnit report {} has no <testsuites> root or a count that is not a number",
                index + 1
            ))
        })?);
    }
    let Some(first) = parts.first() else {
        return Err(Error::Report("no JUnit report was given".to_owned()));
    };
    let mut totals = [0_u64; COUNTS.len()];
    for part in &parts {
        for (total, count) in totals.iter_mut().zip(part.counts) {
            *total = total.saturating_add(count);
        }
    }
    let attributes = ATTRIBUTE.replace_all(first.attributes, |capture: &regex::Captures<'_>| {
        let whole = capture.get(0).map_or("", |whole| whole.as_str());
        let name = capture.get(1).map_or("", |name| name.as_str());
        COUNTS
            .iter()
            .zip(totals)
            .find(|(count, _)| **count == name)
            .map_or_else(
                || whole.to_owned(),
                |(_, total)| format!("{name}=\"{total}\""),
            )
    });
    let mut out = String::with_capacity(reports.iter().map(String::len).sum());
    out.push_str(first.prologue);
    out.push_str("<testsuites");
    out.push_str(&attributes);
    out.push('>');
    for part in &parts {
        out.push_str(part.body);
    }
    out.push_str(ROOT_END);
    out.push_str(first.epilogue);
    Ok(out)
}

/// A report split around its root element.
struct Part<'a> {
    /// Everything before the root start tag (the XML declaration).
    prologue: &'a str,
    /// The root start tag's attributes, as written.
    attributes: &'a str,
    /// The root's content.
    body: &'a str,
    /// Everything after the root end tag.
    epilogue: &'a str,
    /// `tests`, `failures`, `errors`; an absent one counts zero.
    counts: [u64; COUNTS.len()],
}

impl<'a> Part<'a> {
    fn read(report: &'a str) -> Option<Self> {
        let root = ROOT.captures(report)?;
        let start = root.get(0)?;
        let attributes = root.get(1)?.as_str();
        let end = report.rfind(ROOT_END)?;
        let mut counts = [0_u64; COUNTS.len()];
        for capture in ATTRIBUTE.captures_iter(attributes) {
            let (Some(name), Some(value)) = (capture.get(1), capture.get(2)) else {
                continue;
            };
            if let Some(slot) = COUNTS
                .iter()
                .position(|count| *count == name.as_str())
                .and_then(|at| counts.get_mut(at))
            {
                *slot = value.as_str().parse().ok()?;
            }
        }
        Some(Self {
            prologue: report.get(..start.start())?,
            attributes,
            body: report.get(start.end()..end)?,
            epilogue: report.get(end + ROOT_END.len()..)?,
            counts,
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    const WORKSPACE: &str = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        r#"<testsuites name="nextest-run" tests="2" failures="1" errors="0" uuid="a" time="1.0">"#,
        r#"<testsuite name="quoin-cli::tc_x" tests="2" failures="1" errors="0">"#,
        r#"<testcase name="passes" classname="quoin-cli::tc_x"/>"#,
        r#"<testcase name="fails" classname="quoin-cli::tc_x"><failure message="x"/></testcase>"#,
        "</testsuite></testsuites>\n"
    );

    const SEPARATE: &str = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        r#"<testsuites name="nextest-run" tests="1" failures="0" errors="0" uuid="b" time="0.5">"#,
        r#"<testsuite name="quoin-jev" tests="1" failures="0" errors="0">"#,
        r#"<testcase name="cassette::tests::replays" classname="quoin-jev"/>"#,
        "</testsuite></testsuites>\n"
    );

    #[trace("FR-033-AC-15")]
    #[test]
    fn parts_of_one_run_combine_into_one_report_that_records_every_case() {
        let combined = combine(&[WORKSPACE.to_owned(), SEPARATE.to_owned()]).unwrap();
        assert_eq!(
            combined,
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                r#"<testsuites name="nextest-run" tests="3" failures="1" errors="0" uuid="a" time="1.0">"#,
                r#"<testsuite name="quoin-cli::tc_x" tests="2" failures="1" errors="0">"#,
                r#"<testcase name="passes" classname="quoin-cli::tc_x"/>"#,
                r#"<testcase name="fails" classname="quoin-cli::tc_x"><failure message="x"/></testcase>"#,
                "</testsuite>",
                r#"<testsuite name="quoin-jev" tests="1" failures="0" errors="0">"#,
                r#"<testcase name="cassette::tests::replays" classname="quoin-jev"/>"#,
                "</testsuite></testsuites>\n"
            )
        );
        let entries = quoin_evidence::adapters::parse_junit(&combined)
            .expect("the adapter reads the combined report")
            .entries;
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.symbol.to_string(), entry.outcome.as_str()))
                .collect::<Vec<_>>(),
            [
                ("quoin-cli::tc_x::passes".to_owned(), "pass"),
                ("quoin-cli::tc_x::fails".to_owned(), "fail"),
                ("quoin-jev::cassette::tests::replays".to_owned(), "pass"),
            ]
        );
    }

    #[trace("FR-033-AC-15")]
    #[test]
    fn one_report_is_kept_and_a_report_without_a_root_is_refused() {
        assert_eq!(combine(&[WORKSPACE.to_owned()]).unwrap(), WORKSPACE);
        let refused = combine(&[WORKSPACE.to_owned(), "<testsuite/>".to_owned()]).unwrap_err();
        assert!(refused.to_string().contains("JUnit report 2"), "{refused}");
    }
}
