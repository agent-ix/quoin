// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Rust adapter for retained `quoin advise`.

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;

pub(crate) fn command() -> Command {
    Command::new("advise")
        .about("Recommend a verification method for each obligation, from the catalog")
        .arg(Arg::new("repo").long("repo").default_value("."))
        .arg(Arg::new("module").long("module"))
        .arg(
            Arg::new("mismatch-only")
                .long("mismatch-only")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("inconclusive-only")
                .long("inconclusive-only")
                .action(ArgAction::SetTrue),
        )
        .arg(Arg::new("json").long("json").action(ArgAction::SetTrue))
}

#[implements("NFR-011-M-2")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    run_with_operations(arguments, crate::core_runtime::invoke)
}

#[implements("NFR-011-M-2", "FR-031-AC-30")]
fn run_with_operations(
    arguments: &ArgMatches,
    mut operation: impl FnMut(&str, &serde_json::Value) -> Result<Response, String>,
) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let modules = arguments
        .get_one::<String>("module")
        .map_or_else(Vec::new, |module| vec![module.clone()]);
    let inputs = operation(
        "quire.advise_inputs",
        &serde_json::json!({ "scope": repo, "modules": modules }),
    )?;
    if !inputs.outcome.carries_payload() {
        return Ok(inputs);
    }
    let coverage = field(&inputs.payload, "coverage")?;
    let properties = field(&inputs.payload, "properties")?;
    let catalog_request = if modules.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::json!({ "roots": modules })
    };
    let catalog = operation("catalog.methods", &catalog_request)?;
    if !catalog.outcome.carries_payload() {
        return Ok(catalog);
    }
    let methods = field(&catalog.payload, "methods")?;
    if methods.as_array().is_none_or(Vec::is_empty) {
        return Err("no active module declares a `verification_catalog`, so there is nothing to advise from".to_owned());
    }
    let mut store = operation(
        "evidence.audit_inputs",
        &serde_json::json!({ "repo": repo }),
    )?;
    if !store.outcome.carries_payload() {
        return Ok(store);
    }
    crate::evidence::audit::count_stored(&mut store.payload, &coverage, &repo, false)?;
    let advised = operation(
        "auditor.advise",
        &serde_json::json!({
            "catalog": catalog.payload,
            "obligations": field(&coverage, "obligations")?,
            "shapes": field(&properties, "shapes")?,
            "bindings": field(&store.payload, "bindings")?,
            "runs": field(&store.payload, "runs")?,
            "diagnostics": field(&coverage, "diagnostics")?,
        }),
    )?;
    if !advised.outcome.carries_payload() {
        return Ok(advised);
    }
    let all = field(&advised.payload, "advice")?;
    let shown = all
        .as_array()
        .ok_or_else(|| "auditor.advise did not return advice".to_owned())?
        .iter()
        .filter(|advice| {
            (!arguments.get_flag("mismatch-only") && !arguments.get_flag("inconclusive-only"))
                || (arguments.get_flag("mismatch-only")
                    && advice
                        .get("mismatch")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false))
                || (arguments.get_flag("inconclusive-only")
                    && advice
                        .get("inconclusive")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false))
        })
        .cloned()
        .collect::<Vec<_>>();
    let rendered = if arguments.get_flag("json") {
        serde_json::to_string_pretty(&serde_json::json!({ "advice": shown }))
            .map_err(|error| error.to_string())?
    } else {
        render(&shown, all.as_array().map_or(&[], Vec::as_slice))?
    };
    let mut diagnostics = inputs.diagnostics;
    diagnostics.extend(crate::evidence::audit::unreadable_sources(&coverage));
    Ok(Response {
        diagnostics,
        ..Response::ok(serde_json::json!({ "rendered": rendered }))
    })
}

fn field(value: &serde_json::Value, name: &str) -> Result<serde_json::Value, String> {
    value
        .get(name)
        .cloned()
        .ok_or_else(|| format!("core response did not return {name}"))
}
fn required(arguments: &ArgMatches, name: &str) -> Result<String, String> {
    arguments
        .get_one::<String>(name)
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}
fn render(shown: &[serde_json::Value], all: &[serde_json::Value]) -> Result<String, String> {
    let mut lines = Vec::with_capacity(shown.len() + 2);
    for advice in shown {
        let inconclusive = advice
            .get("inconclusive")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let conclusion = if inconclusive {
            "inconclusive".to_owned()
        } else {
            format!("recommend: {}", recommendations(advice)?)
        };
        lines.push(format!(
            "{}  authored={}  {}{}{}",
            advice
                .get("obligation")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
            advice
                .get("authored")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("—"),
            conclusion,
            if advice
                .get("mismatch")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                "  ⚠ mismatch"
            } else {
                ""
            },
            if advice
                .get("uncatalogued")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                "  ⚠ uncatalogued"
            } else {
                ""
            }
        ));
    }
    let count = |field: &str| {
        all.iter()
            .filter(|advice| {
                advice
                    .get(field)
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
            })
            .count()
    };
    lines.push(String::new());
    lines.push(format!("{} of {} obligation(s) shown. Of all {}: {} mismatch, {} uncatalogued, {} inconclusive. Recommendations, not verdicts: confirm the method in spec review.", shown.len(), all.len(), all.len(), count("mismatch"), count("uncatalogued"), count("inconclusive")));
    Ok(lines.join("\n"))
}

/// Render the first three recommendation rows exactly as the retained shell.
fn recommendations(advice: &serde_json::Value) -> Result<String, String> {
    let rows = advice
        .get("recommended")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "auditor.advise entry did not return recommendations".to_owned())?;
    rows.iter()
        .take(3)
        .map(|row| {
            let method = row
                .get("method")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "advice recommendation did not return method".to_owned())?;
            let reasons = row
                .get("reasons")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| "advice recommendation did not return reasons".to_owned())?
                .iter()
                .map(|reason| {
                    reason
                        .get("value")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            "advice recommendation reason did not return value".to_owned()
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("{method} ({})", reasons.join(", ")))
        })
        .collect::<Result<Vec<_>, String>>()
        .map(|rows| rows.join("; "))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{command, render, run_with_operations};
    use ix_cli_kit::exit::Outcome;
    use ix_trace_rs::trace;
    use quoin_core::protocol::Response;

    #[trace("FR-031", "FR-062", "FR-102")]
    #[test]
    fn tc_373_advice_human_output_keeps_methods_reasons_and_the_three_row_limit() {
        let rows = serde_json::json!([
            {
                "obligation": "FR-001-AC-1",
                "authored": "Test",
                "inconclusive": false,
                "mismatch": true,
                "uncatalogued": false,
                "recommended": [
                    { "method": "Analysis", "reasons": [{ "value": "characteristic" }, { "value": "property" }] },
                    { "method": "Test", "reasons": [{ "value": "risk" }] },
                    { "method": "Inspection", "reasons": [{ "value": "review" }] },
                    { "method": "Demonstration", "reasons": [{ "value": "ignored" }] }
                ]
            },
            {
                "obligation": "NFR-001",
                "authored": null,
                "inconclusive": true,
                "mismatch": false,
                "uncatalogued": true,
                "recommended": []
            }
        ]);
        let rows = rows.as_array().expect("fixture is an advice array");

        assert_eq!(
            render(rows, rows).expect("valid advice renders"),
            "FR-001-AC-1  authored=Test  recommend: Analysis (characteristic, property); Test (risk); Inspection (review)  ⚠ mismatch\nNFR-001  authored=—  inconclusive  ⚠ uncatalogued\n\n2 of 2 obligation(s) shown. Of all 2: 1 mismatch, 1 uncatalogued, 1 inconclusive. Recommendations, not verdicts: confirm the method in spec review."
        );
    }

    /// Provenance: PLAT-2045.
    #[trace("NFR-011-M-2")]
    #[test]
    fn advise_requests_both_axes_from_one_quire_operation() {
        let arguments = command()
            .try_get_matches_from(["advise", "--repo", "/caller", "--module", "/model"])
            .expect("valid advise arguments");
        let mut calls = Vec::new();
        let result = run_with_operations(&arguments, |name, request| {
            calls.push((name.to_owned(), request.clone()));
            let payload = match name {
                "quire.advise_inputs" => serde_json::json!({
                    "coverage": {"obligations": [], "diagnostics": []},
                    "properties": {"shapes": {}, "unresolved": []}
                }),
                "catalog.methods" => serde_json::json!({"methods": [{"name": "Test"}]}),
                "evidence.audit_inputs" => serde_json::json!({"bindings": [], "runs": []}),
                "auditor.advise" => serde_json::json!({"advice": []}),
                other => return Err(format!("unexpected operation {other}")),
            };
            Ok(Response {
                payload,
                diagnostics: Vec::new(),
                outcome: Outcome::Ok,
            })
        })
        .expect("advice result");

        assert!(result.outcome.carries_payload());
        assert_eq!(
            calls
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            [
                "quire.advise_inputs",
                "catalog.methods",
                "evidence.audit_inputs",
                "auditor.advise"
            ]
        );
        assert_eq!(calls[0].1["scope"], "/caller");
        assert_eq!(calls[0].1["modules"], serde_json::json!(["/model"]));
    }

    /// The advisor gets the counted bindings, so a deleted test is no evidence.
    #[trace("FR-031-AC-30")]
    #[test]
    fn advise_reads_the_counted_bindings() {
        let arguments = command()
            .try_get_matches_from(["advise", "--repo", "/caller"])
            .expect("valid advise arguments");
        let binder = serde_json::json!({"path": "tests/a.rs", "line": 1, "column": 1,
            "qualified_name": "works", "kind": "test_function"});
        for (tests, expected) in [(vec![binder], 1), (vec![], 0)] {
            let mut advised = None;
            run_with_operations(&arguments, |name, request| {
                let payload = match name {
                    "quire.advise_inputs" => serde_json::json!({
                        "coverage": {"obligations": [], "diagnostics": [], "source_symbols": tests,
                            "coverage_matrix": [{"document": "spec/FR-001.md", "criteria":
                                [{"id": "FR-001-AC-1", "status": "tagged", "binders": tests}]}]},
                        "properties": {"shapes": {}, "unresolved": []}
                    }),
                    "catalog.methods" => serde_json::json!({"methods": [{"name": "Test"}]}),
                    "evidence.audit_inputs" => serde_json::json!({
                        "bindings": [{"obligation": "FR-001-AC-1", "suite": "unit",
                            "symbols": ["works"], "origins": {"works": "tagged"}}],
                        "runs": [{"schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                            "timestamp": "2026-01-01T00:00:00Z",
                            "entries": [{"symbol": "works", "outcome": "pass"}]}]
                    }),
                    _ => {
                        advised = Some(request["bindings"].clone());
                        serde_json::json!({"advice": []})
                    }
                };
                Ok(Response {
                    payload,
                    diagnostics: Vec::new(),
                    outcome: Outcome::Ok,
                })
            })
            .expect("advice result");
            let bindings = advised.expect("the advisor is asked");
            assert_eq!(bindings.as_array().map(Vec::len), Some(expected));
        }
    }
}
