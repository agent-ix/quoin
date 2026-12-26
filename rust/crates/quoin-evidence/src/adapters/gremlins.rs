// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Gremlins' JSON report → one entry per mutated function of a Go file.
//!
//! The report names each mutant's function, and its `id` starts with the file
//! relative to the module. `file_name` is relative to the module or to the
//! argument of the run, so it is not read. The entries keep the file relative to
//! the module; the recorder joins it to the module's folder in the repository.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::Deserialize;

use super::AdapterResult;
use super::mutation::{MutantStatus, Tally, Unit};
use super::shape::no_repeated_member;
use crate::error::EvidenceError;
use crate::paths::is_repository_path;
use crate::types::Survivor;

pub(crate) const ADAPTER: &str = "gremlins";

#[derive(Deserialize)]
struct Report {
    schema_version: Option<u64>,
    go_module: Option<String>,
    baseline_verified: Option<bool>,
    files: Option<Vec<SourceFile>>,
    #[serde(flatten)]
    totals: Totals,
}

#[derive(Deserialize)]
#[allow(
    clippy::struct_field_names,
    reason = "the names are those of the report"
)]
struct Totals {
    mutants_total: Option<u64>,
    mutants_killed: Option<u64>,
    mutants_lived: Option<u64>,
    mutants_not_viable: Option<u64>,
    mutants_not_covered: Option<u64>,
    mutants_timed_out: Option<u64>,
    mutants_run_timed_out: Option<u64>,
    mutants_errored: Option<u64>,
    mutants_flaky: Option<u64>,
    mutants_skipped: Option<u64>,
    mutants_runnable: Option<u64>,
}

#[derive(Deserialize)]
struct SourceFile {
    mutations: Vec<Mutant>,
}

#[derive(Deserialize)]
struct Mutant {
    id: String,
    function: Option<String>,
    #[serde(rename = "type")]
    mutator: String,
    status: String,
    line: u64,
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

fn status_of(written: &str) -> Option<MutantStatus> {
    Some(match written {
        "KILLED" => MutantStatus::Killed,
        "LIVED" | "TIMED OUT" | "NOT COVERED" | "FLAKY" => MutantStatus::Survived,
        "NOT VIABLE" | "SKIPPED" => MutantStatus::Outside,
        "ERRORED" | "RUN TIMED OUT" | "RUNNABLE" => MutantStatus::Unfinished,
        _ => return None,
    })
}

fn survivor_of(mutant: &Mutant) -> Survivor {
    let text = if mutant.status == "LIVED" {
        mutant.mutator.clone()
    } else {
        format!("{} ({})", mutant.mutator, mutant.status)
    };
    Survivor::new(Some(mutant.line), &text)
}

/// The file of `mutant`: its id before the first `:`, relative to the module.
fn file_of(mutant: &Mutant) -> Result<&str, EvidenceError> {
    mutant
        .id
        .split_once(':')
        .map(|(file, _)| file)
        .filter(|file| is_repository_path(file))
        .ok_or_else(|| {
            refuse(format!(
                "mutant id {:?} does not start with a file of the module",
                mutant.id
            ))
        })
}

/// Each total the report states against the mutants it lists.
fn check_totals(totals: &Totals, listed: &[&str]) -> Result<(), EvidenceError> {
    let of = |status: &str| listed.iter().filter(|it| **it == status).count();
    let stated = [
        ("mutants_total", totals.mutants_total, listed.len()),
        ("mutants_killed", totals.mutants_killed, of("KILLED")),
        ("mutants_lived", totals.mutants_lived, of("LIVED")),
        (
            "mutants_not_viable",
            totals.mutants_not_viable,
            of("NOT VIABLE"),
        ),
        (
            "mutants_not_covered",
            totals.mutants_not_covered,
            of("NOT COVERED"),
        ),
        (
            "mutants_timed_out",
            totals.mutants_timed_out,
            of("TIMED OUT"),
        ),
        (
            "mutants_run_timed_out",
            totals.mutants_run_timed_out,
            of("RUN TIMED OUT"),
        ),
        ("mutants_errored", totals.mutants_errored, of("ERRORED")),
        ("mutants_flaky", totals.mutants_flaky, of("FLAKY")),
        ("mutants_skipped", totals.mutants_skipped, of("SKIPPED")),
        ("mutants_runnable", totals.mutants_runnable, of("RUNNABLE")),
    ];
    for (name, stated, listed) in stated {
        if let Some(stated) = stated
            && usize::try_from(stated) != Ok(listed)
        {
            return Err(refuse(format!(
                "{name} is {stated} and the report lists {listed}"
            )));
        }
    }
    Ok(())
}

/// Parse a Gremlins report.
///
/// # Errors
///
/// Refuses a report that is not a complete result of schema version 1 over a
/// verified baseline, or that holds no mutant that was killed or survived.
#[implements("FR-033-AC-40", "FR-033-AC-41")]
pub fn parse_gremlins(raw: &str) -> Result<AdapterResult, EvidenceError> {
    no_repeated_member(raw, refuse)?;
    if raw.trim().is_empty() {
        return Err(refuse("empty input"));
    }
    let report: Report =
        serde_json::from_str(raw).map_err(|error| refuse(format!("not a report: {error}")))?;
    match report.schema_version {
        Some(1) => {}
        Some(other) => return Err(refuse(format!("schema_version {other} is not 1"))),
        None => return Err(refuse("the report has no schema_version")),
    }
    if report.baseline_verified != Some(true) {
        return Err(refuse(
            "baseline_verified is not true: nothing shows that the tests passed without a mutant",
        ));
    }
    let module = report
        .go_module
        .filter(|module| !module.is_empty())
        .ok_or_else(|| refuse("the report has no go_module"))?;
    let files = report
        .files
        .filter(|files| !files.is_empty())
        .ok_or_else(|| refuse("the report lists no file"))?;

    let mut tally = Tally::new(ADAPTER);
    let mut ids = BTreeSet::new();
    let mut statuses = Vec::new();
    for mutant in files.iter().flat_map(|file| &file.mutations) {
        if !ids.insert(mutant.id.as_str()) {
            return Err(refuse(format!("mutant id {:?} is repeated", mutant.id)));
        }
        let file = file_of(mutant)?;
        let function = mutant
            .function
            .as_deref()
            .filter(|function| !function.is_empty())
            .ok_or_else(|| refuse(format!("mutant {:?} has no function", mutant.id)))?;
        statuses.push(mutant.status.as_str());
        tally.add(
            Unit {
                symbol: &format!("{file}::{function}"),
                path: Some(file),
            },
            &mutant.status,
            status_of(&mutant.status),
            || format!("mutant {:?}", mutant.id),
            || survivor_of(mutant),
        )?;
    }
    check_totals(&report.totals, &statuses)?;
    let mut result = tally.into_result()?;
    result.go_module = Some(module);
    Ok(result)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::parse_gremlins;

    const SCALE: &str = include_str!("../../tests/fixtures/go/gremlins-scale.json");

    /// The report of the second module with `change` made to it.
    fn edited(change: impl FnOnce(&mut Value)) -> String {
        let mut report: Value = serde_json::from_str(SCALE).unwrap();
        change(&mut report);
        report.to_string()
    }

    /// The first mutant with another status, and the totals to match.
    fn with_status(status: &str, total: &str) -> String {
        edited(|report| {
            report["files"][0]["mutations"][0]["status"] = json!(status);
            report["mutants_killed"] = json!(1);
            report[total] = json!(1);
        })
    }

    #[trace("FR-033-AC-40")]
    #[test]
    fn each_status_counts_as_the_table_says() {
        for (status, total, score) in [
            ("LIVED", "mutants_lived", 0.5),
            ("TIMED OUT", "mutants_timed_out", 0.5),
            ("NOT COVERED", "mutants_not_covered", 0.5),
            ("FLAKY", "mutants_flaky", 0.5),
            ("NOT VIABLE", "mutants_not_viable", 1.0),
            ("SKIPPED", "mutants_skipped", 1.0),
        ] {
            let result = parse_gremlins(&with_status(status, total)).unwrap();
            assert_eq!(result.entries[0].score, Some(score), "{status}");
            assert_eq!(
                result.go_module.as_deref(),
                Some("example.com/meter/tools/scale")
            );
        }
    }

    #[trace("FR-033-AC-41")]
    #[test]
    fn a_report_that_is_not_a_complete_result_is_refused() {
        let cases = [
            (with_status("ERRORED", "mutants_errored"), "not complete"),
            (
                with_status("RUN TIMED OUT", "mutants_run_timed_out"),
                "not complete",
            ),
            (with_status("RUNNABLE", "mutants_runnable"), "not complete"),
            (with_status("GONE", "mutants_errored"), "unknown status"),
            ("{".to_owned(), "not a report"),
            (edited(|r| r["schema_version"] = json!(2)), "is not 1"),
            (
                edited(|r| r["schema_version"] = Value::Null),
                "no schema_version",
            ),
            (
                edited(|r| r["baseline_verified"] = Value::Null),
                "baseline_verified",
            ),
            (edited(|r| r["go_module"] = json!("")), "no go_module"),
            (edited(|r| r["files"] = json!([])), "no file"),
            (
                edited(|r| {
                    r["files"][0]["mutations"] = json!([]);
                    r["mutants_total"] = json!(0);
                    r["mutants_killed"] = json!(0);
                }),
                "nothing was measured",
            ),
            (
                edited(|r| r["files"][0]["mutations"][0]["function"] = Value::Null),
                "no function",
            ),
            (
                edited(|r| {
                    let first = r["files"][0]["mutations"][0]["id"].clone();
                    r["files"][0]["mutations"][1]["id"] = first;
                }),
                "repeated",
            ),
            (
                edited(|r| r["files"][0]["mutations"][0]["id"] = json!("../a.go:F:X#1")),
                "does not start with a file",
            ),
            (
                edited(|r| r["mutants_total"] = json!(3)),
                "mutants_total is 3",
            ),
            (
                edited(|r| r["mutants_lived"] = json!(1)),
                "mutants_lived is 1",
            ),
        ];
        for (report, words) in cases {
            let refusal = parse_gremlins(&report).unwrap_err().to_string();
            assert!(refusal.contains(words), "{words}: {refusal}");
        }
    }
}
