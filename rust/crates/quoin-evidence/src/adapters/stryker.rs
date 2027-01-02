// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Stryker's JSON report → one entry per mutated file.
//!
//! The format is the mutation-testing report schema. It names the file of a
//! mutant and no function, so the unit is the file. It states no totals.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::Deserialize;

use super::AdapterResult;
use super::mutation::{MutantStatus, Tally, Unit};
use super::shape::no_repeated_member;
use crate::error::EvidenceError;
use crate::paths::is_repository_path;
use crate::types::Survivor;

const ADAPTER: &str = "stryker";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    schema_version: String,
    files: BTreeMap<String, SourceFile>,
}

#[derive(Deserialize)]
struct SourceFile {
    mutants: Vec<Mutant>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mutant {
    id: String,
    mutator_name: String,
    replacement: Option<String>,
    status: String,
    location: Location,
}

#[derive(Deserialize)]
struct Location {
    start: Position,
}

#[derive(Deserialize)]
struct Position {
    line: u64,
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(ADAPTER, message)
}

/// Stryker counts a timeout as detected. Here it is a mutant that no test
/// killed, as for every mutation adapter.
fn status_of(written: &str) -> Option<MutantStatus> {
    Some(match written {
        "Killed" => MutantStatus::Killed,
        "Survived" | "NoCoverage" | "Timeout" => MutantStatus::Survived,
        "CompileError" | "RuntimeError" | "Ignored" => MutantStatus::Outside,
        "Pending" => MutantStatus::Unfinished,
        _ => return None,
    })
}

fn survivor_of(mutant: &Mutant) -> Survivor {
    let mut text = mutant.mutator_name.clone();
    if mutant.status != "Survived" {
        text = format!("{text} ({})", mutant.status);
    }
    if let Some(replacement) = &mutant.replacement {
        text = format!("{text}: replaced with {replacement}");
    }
    Survivor::new(Some(mutant.location.start.line), &text)
}

/// Parse `reports/mutation/mutation.json`.
///
/// # Errors
///
/// Refuses input that is not JSON or repeats a name in an object, another
/// report schema, a file outside the project, a repeated mutant id, a mutant
/// without a result, and a report without a mutant in the ratio.
#[implements("FR-033-AC-30", "FR-033-AC-32", "FR-033-AC-33")]
pub fn parse_stryker(raw: &str) -> Result<AdapterResult, EvidenceError> {
    no_repeated_member(raw, refuse)?;
    // A permissive reader keeps the last of two members with one name, so a
    // file listed twice would lose its first list of mutants.
    quoin_store::parse_strict_json_str(raw)
        .map_err(|error| refuse(format!("the report cannot be read as JSON: {error}")))?;
    let report: Report = serde_json::from_str(raw)
        .map_err(|error| refuse(format!("this is no mutation-testing report: {error}")))?;
    let major = report.schema_version.split('.').next();
    if !matches!(major, Some("1" | "2")) {
        return Err(refuse(format!(
            "schemaVersion {:?} is not supported — 1 and 2 are",
            report.schema_version
        )));
    }

    let mut tally = Tally::new(ADAPTER);
    for (path, file) in &report.files {
        if !is_repository_path(path) {
            return Err(refuse(format!(
                "file {path:?}: a file is named relative to the project, without `..`"
            )));
        }
        let mut ids = BTreeSet::new();
        for mutant in &file.mutants {
            let name = || format!("{path}: mutant {:?}", mutant.id);
            if !ids.insert(mutant.id.as_str()) {
                return Err(refuse(format!("{} is listed twice", name())));
            }
            if mutant.location.start.line == 0 {
                return Err(refuse(format!("{}: line 0 is no line", name())));
            }
            tally.add(
                Unit {
                    symbol: path,
                    path: Some(path),
                },
                &mutant.status,
                status_of(&mutant.status),
                name,
                || survivor_of(mutant),
            )?;
        }
    }
    tally.into_result()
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
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::parse_stryker;
    use crate::types::{MUTATION_SCORE_METRIC, Outcome};

    /// Written by `StrykerJS` 10.2.0.
    const REPORT: &str = include_str!("../../tests/fixtures/stryker-10.2.0.json");

    /// A report with one file for each list of statuses.
    fn report(files: &[(&str, &[&str])]) -> String {
        let files: serde_json::Map<String, Value> = files
            .iter()
            .map(|(path, statuses)| {
                let mutants: Vec<Value> = statuses
                    .iter()
                    .enumerate()
                    .map(|(id, status)| {
                        json!({
                            "id": id.to_string(), "mutatorName": "M", "replacement": "r",
                            "status": status, "location": {"start": {"line": 3, "column": 1}},
                        })
                    })
                    .collect();
                ((*path).to_owned(), json!({ "mutants": mutants }))
            })
            .collect();
        json!({"schemaVersion": "2.0", "files": files}).to_string()
    }

    fn refusal(raw: &str) -> String {
        parse_stryker(raw)
            .expect_err("the report must be refused")
            .to_string()
    }

    #[trace("FR-033-AC-30", "FR-033-AC-36")]
    #[test]
    fn a_real_report_gives_one_scored_entry_per_file() {
        let result = parse_stryker(REPORT).unwrap();
        let [calc, flat] = result.entries.as_slice() else {
            panic!("two files have mutants: {:?}", result.entries);
        };
        assert_eq!(calc.symbol.as_str(), "src/calc.ts");
        assert_eq!(calc.path.as_deref(), Some("src/calc.ts"));
        assert_eq!(calc.score, Some(10.0 / 22.0));
        assert_eq!(calc.outcome, Outcome::Fail);
        assert_eq!(flat.symbol.as_str(), "src/flat.ts");
        assert_eq!(flat.score, Some(1.0));
        assert_eq!(flat.outcome, Outcome::Pass);
        assert_eq!(flat.survivors, None);
        for entry in [calc, flat] {
            assert_eq!(entry.metric.as_deref(), Some(MUTATION_SCORE_METRIC));
            assert_eq!(entry.trace_ids, None);
        }
        assert_eq!(result.evidence_kind, None);

        let survivors: Vec<(Option<u64>, &str)> = calc
            .survivors
            .iter()
            .flatten()
            .map(|survivor| (survivor.line, survivor.mutation.as_str()))
            .collect();
        assert_eq!(survivors.len(), 12);
        assert_eq!(
            survivors[3],
            (
                Some(18),
                "ArithmeticOperator (NoCoverage): replaced with a - b"
            )
        );
        assert_eq!(
            survivors[6],
            (Some(5), "EqualityOperator: replaced with hours <= 0")
        );
    }

    #[trace("FR-033-AC-30")]
    #[test]
    fn each_status_counts_as_the_table_says() {
        for (status, score) in [
            ("Killed", Some(1.0)),
            ("Survived", Some(0.5)),
            ("NoCoverage", Some(0.5)),
            ("Timeout", Some(0.5)),
            ("CompileError", Some(1.0)),
            ("RuntimeError", Some(1.0)),
            ("Ignored", Some(1.0)),
        ] {
            let result = parse_stryker(&report(&[("a.ts", &["Killed", status])])).unwrap();
            assert_eq!(result.entries[0].score, score, "{status}");
        }
        let outside = report(&[
            ("a.ts", &["Ignored", "CompileError"]),
            ("b.ts", &["Killed"]),
        ]);
        let result = parse_stryker(&outside).unwrap();
        let symbols: Vec<&str> = result.entries.iter().map(|e| e.symbol.as_str()).collect();
        assert_eq!(symbols, ["b.ts"], "a file without a mutant in the ratio");
    }

    #[trace("FR-033-AC-32")]
    #[test]
    fn a_status_without_a_result_or_meaning_refuses_the_report() {
        for (statuses, reason) in [
            (&["Killed", "Pending"][..], "the run is not complete"),
            (&["Killed", "Escaped"][..], "unknown status \"Escaped\""),
            (&["Killed", "killed"][..], "unknown status \"killed\""),
            (&["Ignored", "RuntimeError"][..], "nothing was measured"),
            (&[][..], "nothing was measured"),
        ] {
            let message = refusal(&report(&[("a.ts", statuses)]));
            assert!(message.contains(reason), "{statuses:?}: {message}");
        }
    }

    #[trace("FR-033-AC-33")]
    #[test]
    fn a_report_cut_off_anywhere_is_refused() {
        let whole = report(&[("a.ts", &["Killed", "Survived"]), ("b.ts", &["Killed"])]);
        assert!(parse_stryker(&whole).is_ok());
        for cut in 0..whole.len() {
            assert!(parse_stryker(&whole[..cut]).is_err(), "cut at byte {cut}");
        }
        assert!(parse_stryker(&REPORT[..REPORT.len() / 2]).is_err());
    }

    #[trace("FR-033-AC-33")]
    #[test]
    fn a_report_of_another_form_is_refused_with_the_reason() {
        let good = report(&[("a.ts", &["Killed"])]);
        assert!(parse_stryker(&good).is_ok());
        let file = r#""a.ts":{"mutants":[{"id":"0","location":{"start":{"column":1,"line":3}},"mutatorName":"M","replacement":"r","status":"Killed"}]}"#;
        for (from, to, reason) in [
            ("\"files\"", "\"file\"", "missing field `files`"),
            ("\"2.0\"", "\"3.0\"", "schemaVersion \"3.0\""),
            ("\"2.0\"", "\"20\"", "schemaVersion \"20\""),
            ("\"a.ts\"", "\"/a.ts\"", "relative to the project"),
            ("\"a.ts\"", "\"b/../a.ts\"", "relative to the project"),
            ("\"status\"", "\"state\"", "missing field `status`"),
            ("\"line\"", "\"row\"", "missing field `line`"),
            ("\"line\":3", "\"line\":0", "line 0"),
            (
                file,
                &format!("{file},{file}"),
                "member `a.ts` is repeated in one object",
            ),
        ] {
            assert!(good.contains(from), "{from} is in {good}");
            let message = refusal(&good.replace(from, to));
            assert!(message.contains(reason), "{to}: {message}");
        }
        let twice = report(&[("a.ts", &["Killed", "Survived"])]).replace("\"1\"", "\"0\"");
        assert!(refusal(&twice).contains("mutant \"0\" is listed twice"));
        for raw in ["", " \n", "null", "[]", "<report/>"] {
            assert!(parse_stryker(raw).is_err(), "{raw:?}");
        }
    }
}
