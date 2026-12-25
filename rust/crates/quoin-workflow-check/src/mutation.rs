// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The behavioral mutation run of NFR-042 (`make mutation-test`): cargo-mutants
//! over each decision and binding kernel, keeping its raw output and writing one
//! summary with every survivor.
//!
//! The run records what happened. It assigns no disposition to a survivor.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::{Value, json};

use crate::Result;

/// Kernel name, package and source file (below `rust/`).
const KERNELS: &[(&str, &str, &str)] = &[
    (
        "approval-decision",
        "quoin-change-assurance",
        "crates/quoin-change-assurance/src/verify/approval.rs",
    ),
    (
        "evidence-binding",
        "quoin-evidence",
        "crates/quoin-evidence/src/store/graph.rs",
    ),
    (
        "class-floor",
        "quoin-auditor",
        "crates/quoin-auditor/src/audit/class.rs",
    ),
];

#[derive(Debug, Default, PartialEq, Eq)]
struct Kernel {
    caught: u64,
    unviable: u64,
    survivors: Vec<String>,
}

/// `mutation <repo> <new-output-directory> [<cargo-mutants-argument>...]`.
pub(crate) fn run(repo: &str, output: &str, extra: &[String]) -> Result<()> {
    let rust = Path::new(repo).join("rust");
    let output = PathBuf::from(output);
    super::require(
        !output.exists(),
        format!(
            "{} exists; an earlier run is not overwritten",
            output.display()
        ),
    )?;
    fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let output = fs::canonicalize(&output).map_err(|error| error.to_string())?;
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut kernels = serde_json::Map::new();
    let mut incomplete = Vec::new();
    for (name, package, file) in KERNELS {
        let directory = output.join(name);
        let status = Command::new(&cargo)
            .args(["mutants", "--package", package, "--file", file])
            .arg("--output")
            .arg(&directory)
            .args(["--in-place", "--cargo-arg=--locked"])
            .args(extra)
            .args(["--", "--", "--test-threads=4"])
            .current_dir(&rust)
            .env("CARGO_BUILD_JOBS", "4")
            .status()
            .map_err(|error| error.to_string())?;
        let outcomes = directory.join("mutants.out/outcomes.json");
        let parsed = fs::read_to_string(&outcomes)
            .map_err(|error| format!("{}: {error}", outcomes.display()))
            .and_then(|text| read_outcomes(&text));
        let entry = match parsed {
            Ok(kernel) => {
                if !kernel.survivors.is_empty() {
                    incomplete.push(format!("{name}: {} survived", kernel.survivors.len()));
                } else if !status.success() {
                    incomplete.push(format!("{name}: cargo mutants {status}"));
                }
                summary(package, file, &kernel)
            }
            Err(error) => {
                incomplete.push(format!("{name}: {error}"));
                json!({ "package": package, "source": file, "error": error })
            }
        };
        kernels.insert((*name).to_owned(), entry);
    }
    let path = output.join("mutation-summary.json");
    let text = serde_json::to_string_pretty(&json!({ "kernels": kernels }))
        .map_err(|error| error.to_string())?;
    fs::write(&path, text + "\n").map_err(|error| error.to_string())?;
    println!("mutation summary: {}", path.display());
    super::require(incomplete.is_empty(), incomplete.join("; "))
}

fn summary(package: &str, file: &str, kernel: &Kernel) -> Value {
    let survivors: Vec<Value> = kernel
        .survivors
        .iter()
        .map(|mutation| json!({ "mutation": mutation, "human_review_disposition": null }))
        .collect();
    json!({
        "package": package,
        "source": file,
        "caught": kernel.caught,
        "unviable": kernel.unviable,
        "survived": survivors.len(),
        "survivors": survivors,
    })
}

/// Classify every row of cargo-mutants' `outcomes.json`. A row that cannot be
/// classified, or a failing baseline, is an error and never a caught mutant.
fn read_outcomes(text: &str) -> Result<Kernel> {
    let document: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let rows = document
        .get("outcomes")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or("outcomes.json has no outcome rows")?;
    let mut kernel = Kernel::default();
    for row in rows {
        let outcome = row
            .get("summary")
            .and_then(Value::as_str)
            .ok_or("an outcome row has no summary")?;
        if row.get("scenario").and_then(Value::as_str) == Some("Baseline") {
            super::require(outcome == "Success", "the unmutated baseline failed")?;
            continue;
        }
        match outcome {
            "CaughtMutant" => kernel.caught += 1,
            "Unviable" => kernel.unviable += 1,
            "MissedMutant" | "Timeout" => {
                let name = row
                    .pointer("/scenario/Mutant/name")
                    .and_then(Value::as_str)
                    .unwrap_or("unnamed mutant");
                kernel.survivors.push(format!("{outcome}: {name}"));
            }
            other => return Err(format!("unrecognized outcome {other:?}")),
        }
    }
    Ok(kernel)
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::*;

    fn outcomes(rows: &str) -> Result<Kernel> {
        read_outcomes(&format!("{{\"outcomes\":[{rows}]}}"))
    }

    #[trace("NFR-042-M-1")]
    #[test]
    fn every_viable_mutation_has_a_recorded_behavioral_outcome() -> Result<()> {
        let kernel = outcomes(
            r#"{"scenario":"Baseline","summary":"Success"},
               {"scenario":{"Mutant":{"name":"a"}},"summary":"CaughtMutant"},
               {"scenario":{"Mutant":{"name":"b"}},"summary":"MissedMutant"},
               {"scenario":{"Mutant":{"name":"c","function":null}},"summary":"Timeout"},
               {"scenario":{"Mutant":{"name":"d"}},"summary":"Unviable"}"#,
        )?;
        assert_eq!(
            kernel,
            Kernel {
                caught: 1,
                unviable: 1,
                survivors: vec!["MissedMutant: b".to_owned(), "Timeout: c".to_owned()],
            }
        );
        // A compile that ran no test, or a row without a result, is no outcome.
        for refused in [
            r#"{"scenario":{"Mutant":{}},"summary":"Success"}"#,
            r#"{"scenario":{"Mutant":{}},"summary":"Failure"}"#,
            r#"{"scenario":{"Mutant":{}}}"#,
            r#"{"scenario":"Baseline","summary":"Failure"}"#,
            "",
        ] {
            assert!(outcomes(refused).is_err(), "{refused}");
        }
        Ok(())
    }
}
