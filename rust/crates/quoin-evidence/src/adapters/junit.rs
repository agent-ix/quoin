// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `JUnit` XML → run entries.
//!
//! [`junit_xml`](super::junit_xml) reads the report as XML and refuses one it
//! cannot read completely; this module maps its cases to store entries.

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::junit_xml::{self, SymbolOf};
use super::{AdapterResult, ReportModule};
use crate::error::EvidenceError;
use crate::results::climbs;
use crate::source::{is_absolute, normal};
use crate::types::RunEntry;

/// `classname` + `name` → the qualified name the symbol extractor produces.
///
/// This is the join, and it is the whole job. A tool's own test name is not a
/// symbol identity: `quire` records `tests::tc001`, `JUnit` records
/// `classname="tests" name="tc001"`. Anything that skipped this would write a
/// store whose entries match no declared symbol, and every obligation would read
/// as unmatched while looking recorded.
///
/// Separator is `::` because that is what the Rust and Python extractors emit
/// for `container::member`. A `classname` that already contains the name — some
/// runners repeat it — is not doubled.
#[must_use]
pub fn qualified_name(classname: &str, name: &str) -> String {
    let container = classname.trim();
    let member = name.trim();
    if container.is_empty() {
        return member.to_owned();
    }
    if member.is_empty() {
        return container.replace('.', "::");
    }
    if container == member {
        return member.to_owned();
    }
    if container.ends_with(&format!("::{member}")) || container.ends_with(&format!(".{member}")) {
        return container.replace('.', "::");
    }
    format!("{}::{member}", container.replace('.', "::"))
}

/// The name the C#, Java and C++ extractors emit for the case: `container.member`, or `None`
/// for a case that names only one of the two.
///
/// A .NET runner writes a nested class as `Outer+Inner`, a Java runner as `Outer$Inner`, and one case of a parameterized
/// test as `Member(arguments)`.
#[implements("FR-033-AC-38")]
fn dotted_name(classname: &str, name: &str) -> Option<String> {
    let container = classname.trim().replace(['+', '$'], ".");
    let member = name.split('(').next().unwrap_or_default().trim();
    if container.is_empty() || member.is_empty() {
        return None;
    }
    let is_whole = member == container || member.starts_with(&format!("{container}."));
    if is_whole {
        return Some(member.to_owned());
    }
    if container.ends_with(&format!(".{member}")) {
        return Some(container);
    }
    Some(format!("{container}.{member}"))
}

/// Whether the declared tool selects the pytest symbol mapping: the same
/// lower-cased substring claim adapter selection makes.
fn is_pytest(tool: &str) -> bool {
    tool.to_lowercase().contains("pytest")
}

/// A pytest case's symbol as the Python extractor emits it: `Class.method`
/// under a class, the bare function name at module level.
///
/// The module path is never a prefix, and pytest's default report carries no
/// `file` attribute, so a class is recognised by its `Test` prefix alone.
fn pytest_symbol(classname: &str, name: &str) -> String {
    let classname = classname.trim();
    let name = name.trim();
    if classname == name {
        return name.to_owned();
    }
    // A parametrize id may itself contain brackets, so the parameter list
    // starts at the first `[`.
    let function = match name.strip_suffix(']').and_then(|head| head.split_once('[')) {
        Some((function, _)) => function,
        None => name,
    };
    let mut classes = classname
        .split('.')
        .skip_while(|segment| !segment.starts_with("Test"))
        .collect::<Vec<_>>();
    classes.push(function);
    classes.join(".")
}

/// The file of a pytest case's module, below the folder in which pytest ran:
/// `tests/test_a.py` of `tests.test_a.TestPump`.
fn pytest_module(classname: &str, name: &str) -> Option<String> {
    let classname = classname.trim();
    let segments = classname
        .split('.')
        .take_while(|it| !it.starts_with("Test"));
    let path = segments.collect::<Vec<_>>().join("/");
    (classname != name.trim() && !path.is_empty()).then(|| format!("{path}.py"))
}

/// The path that a report writes in `file`, when it counts from the folder in which the
/// tool ran.
fn relative_file(path: &str) -> Option<String> {
    let path = path.strip_prefix("file://").unwrap_or(path);
    let path = path.replace('\\', "/");
    if is_absolute(&path) || climbs(&path) {
        return None;
    }
    normal(&path).filter(|path| !path.is_empty())
}

/// Whether the declared tool is the Node.js test runner: its name is exactly
/// `node`.
fn is_node(tool: &str) -> bool {
    let name = tool.split_whitespace().next().unwrap_or_default();
    name.eq_ignore_ascii_case("node")
}

/// A Node.js case's symbol: the title of the test, as the TypeScript extractor
/// emits it. The reporter writes `classname="test"` on every case, which names
/// nothing in the source.
fn node_symbol(classname: &str, name: &str) -> String {
    if classname.trim() == "test" {
        return name.trim().to_owned();
    }
    qualified_name(classname, name)
}

/// Whether the declared tool selects the gotestsum mapping.
fn is_gotestsum(tool: &str) -> bool {
    tool.to_lowercase().contains("gotestsum")
}

/// A gotestsum case's symbol: the Go test function, the part of `name` before
/// the first `/` of a subtest. `classname` is the import path.
fn gotestsum_symbol(classname: &str, name: &str) -> String {
    match name.trim().split('/').next() {
        Some(function) if !function.is_empty() => function.to_owned(),
        _ => qualified_name(classname, name),
    }
}

/// Trace ids named in a `<testcase>`'s own properties, if any.
fn trace_ids(properties: &[(String, String)]) -> Option<Vec<String>> {
    let ids: Vec<String> = properties
        .iter()
        .filter(|(key, _)| matches!(key.as_str(), "trace" | "traceIds" | "trace_ids"))
        .flat_map(|(_, value)| value.split(|c: char| c == ',' || c.is_whitespace()))
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    (!ids.is_empty()).then_some(ids)
}

/// Parse `JUnit` XML as emitted by most runners.
///
/// # Errors
///
/// Refuses a report that cannot be read completely, one that states a failure
/// no entry could name, and one holding no `<testcase>` element.
pub fn parse_junit(raw: &str) -> Result<AdapterResult, EvidenceError> {
    parse_junit_for_tool(raw, "")
}

/// Parse `JUnit` XML recorded under the declared `--tool`.
///
/// A tool that claims `pytest` stores each case under the Python extractor's
/// symbol, one that claims `gotestsum` under the Go test function, and `node`
/// under the test's title; any other tool uses the `::` rule of
/// [`qualified_name`].
///
/// # Errors
///
/// Refuses a report that cannot be read completely, one that states a failure
/// no entry could name, and one holding no `<testcase>` element.
#[implements(
    "FR-030-AC-18",
    "FR-033-AC-22",
    "FR-033-AC-39",
    "FR-033-AC-43",
    "FR-120-AC-3",
    "FR-120-AC-6",
    "NFR-029-M-1"
)]
pub fn parse_junit_for_tool(raw: &str, tool: &str) -> Result<AdapterResult, EvidenceError> {
    let pytest = is_pytest(tool);
    let gotestsum = is_gotestsum(tool);
    let symbol_of: SymbolOf = if pytest {
        pytest_symbol
    } else if gotestsum {
        gotestsum_symbol
    } else if is_node(tool) {
        node_symbol
    } else {
        qualified_name
    };
    let report = junit_xml::read(raw, symbol_of)
        .map_err(|reason| EvidenceError::adapter("junit", reason))?;
    let mut entries: Vec<RunEntry> = Vec::new();
    let mut modules = BTreeMap::new();
    let mut dotted = BTreeMap::new();
    for case in report.cases {
        let file = match case.file.as_deref() {
            Some(path) => relative_file(path),
            None if pytest => pytest_module(&case.classname, &case.name),
            None => None,
        };
        // One `<testsuite>` is one run of pytest. Another tool writes one for each file,
        // so there the report is the run.
        let run = if pytest { case.suites } else { 0 };
        let module = file.map(|file| ReportModule { file, run });
        modules.extend(module.map(|module| (entries.len(), module)));
        let other = dotted_name(&case.classname, &case.name).filter(|_| !pytest);
        dotted.extend(other.map(|name| (entries.len(), name)));
        let mut entry = RunEntry::new(case.symbol, case.outcome);
        // gotestsum names no file of the test.
        entry.path = case.file.filter(|_| !gotestsum);
        entry.trace_ids = trace_ids(&case.properties);
        entries.push(entry);
    }
    if entries.is_empty() {
        return Err(EvidenceError::adapter(
            "junit",
            "no <testcase> elements found — is this JUnit XML?",
        ));
    }
    // No evidenceKind: unit, integration and e2e suites all emit JUnit, so the
    // format does not say which this was. The suite registry does.
    Ok(AdapterResult {
        modules,
        dotted,
        warnings: report.warnings,
        ..AdapterResult::from_entries(entries)
    })
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{parse_junit, qualified_name};
    use crate::types::Outcome;

    #[test]
    fn joins_classname_and_name_the_way_the_symbol_extractor_does() {
        assert_eq!(qualified_name("tests", "tc001"), "tests::tc001");
        assert_eq!(qualified_name("", "tc001"), "tc001");
        assert_eq!(qualified_name("tests", ""), "tests");
        assert_eq!(qualified_name("tc001", "tc001"), "tc001");
        assert_eq!(qualified_name("a.b.tc001", "tc001"), "a::b::tc001");
        assert_eq!(qualified_name("a::tc001", "tc001"), "a::tc001");
        assert_eq!(qualified_name("a.b", "tc001"), "a::b::tc001");
        assert_eq!(qualified_name("a.b", ""), "a::b");
    }

    #[trace("FR-033-AC-38")]
    #[test]
    fn joins_classname_and_name_the_dotted_way() {
        for (classname, name, dotted) in [
            ("Plant.PumpTests", "Stops", Some("Plant.PumpTests.Stops")),
            ("PumpTest", "Stops", Some("PumpTest.Stops")),
            ("Ns.Outer+Inner", "Stops", Some("Ns.Outer.Inner.Stops")),
            (
                "plant.Outer$Inner",
                "stops",
                Some("plant.Outer.Inner.stops"),
            ),
            ("Ns.T", "Cases(n: 2, s: \"a.(b)\")", Some("Ns.T.Cases")),
            ("Ns.T", "Cases (1)", Some("Ns.T.Cases")),
            ("Ns.T", "Ns.T.Stops", Some("Ns.T.Stops")),
            ("Ns.T.Stops", "Stops", Some("Ns.T.Stops")),
            ("", "Stops", None),
            ("Ns.T", "", None),
        ] {
            assert_eq!(super::dotted_name(classname, name).as_deref(), dotted);
        }
    }

    #[test]
    fn error_outranks_failure_outranks_skipped() {
        let xml = concat!(
            r#"<testsuite><testcase classname="t" name="a"><error/><failure/></testcase>"#,
            r#"<testcase classname="t" name="b"><failure/><skipped/></testcase>"#,
            r#"<testcase classname="t" name="c"><skipped/></testcase>"#,
            r#"<testcase classname="t" name="d"/></testsuite>"#,
        );
        let result = parse_junit(xml).unwrap();
        let outcomes: Vec<Outcome> = result.entries.iter().map(|e| e.outcome).collect();
        assert_eq!(
            outcomes,
            [Outcome::Error, Outcome::Fail, Outcome::Skip, Outcome::Pass]
        );
    }

    #[test]
    fn reads_trace_ids_from_the_three_accepted_property_names() {
        for key in ["trace", "traceIds", "trace_ids"] {
            let xml = format!(
                r#"<testcase classname="t" name="a"><properties><property name="{key}" value="FR-1-AC-1, FR-1-AC-2"/></properties></testcase>"#
            );
            let result = parse_junit(&xml).unwrap();
            assert_eq!(
                result.entries[0].trace_ids.as_deref(),
                Some(["FR-1-AC-1".to_owned(), "FR-1-AC-2".to_owned()].as_slice()),
                "{key}"
            );
        }
    }

    #[test]
    fn refuses_a_document_with_no_testcase() {
        let error = parse_junit("<testsuite/>").unwrap_err();
        assert_eq!(
            error.to_string(),
            "junit: no <testcase> elements found — is this JUnit XML?"
        );
    }
}
