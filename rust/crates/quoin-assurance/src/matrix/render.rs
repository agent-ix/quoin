// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Markdown rendering for the evidence-backed test matrix.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use ix_trace_rs::implements;
use quoin_finding_types::{UnbackedTest, UnevaluatedCheck};
use quoin_quire_types::ImplementsRecord;

use super::{
    EvidenceDetail, ImageResult, MatrixCriterion, MatrixOutput, MatrixRequirement, UNASSIGNED,
};

/// The detail cell of a criterion with nothing to say.
const NO_DETAIL: &str = "—";

/// Render the matrix as markdown.
///
/// One `##` section per requirement, in the payload's order, each holding one
/// table. An empty matrix renders its reason, never an empty table. Each
/// criterion's detail names the tests in `unbacked`, which the source no longer
/// backs and the matrix payload has no member for.
#[must_use]
pub fn render_markdown(matrix: &MatrixOutput, unbacked: &[UnbackedTest]) -> String {
    let mut out = String::from("# Test Matrix\n");
    if let Some(code) = &matrix.recorded_failures_omitted {
        let _ = write!(
            out,
            "\nRecorded failures are not named: the run history does not fit the audit request ({code}).\n"
        );
    }
    if let Some(reason) = &matrix.reason {
        let _ = write!(out, "\n{reason}\n");
        if matrix.requirements.is_empty() {
            return out;
        }
    }
    let classed = matrix.unclassified.is_some();
    let designed = matrix
        .requirements
        .iter()
        .any(|requirement| requirement.design.is_some());
    for requirement in &matrix.requirements {
        let _ = write!(out, "\n## {}\n", cell(&requirement.id));
        for block in blocks_with_state(requirement.design.as_ref(), "uncovered") {
            if let Some(check) = block.get("check").and_then(serde_json::Value::as_str) {
                let _ = writeln!(out, "\nDesign gap: no design element ({check})");
            }
        }
        out.push_str(&code_list(&requirement.implements));
        if requirement.criteria.is_empty() {
            continue;
        }
        let _ = write!(
            out,
            "\n| Requirement | Criterion | {}Method | Static Status | {}Evidence Status | Detail |\n|---|---|{}---|---|{}---|---|\n",
            if designed { "Design | " } else { "" },
            if classed { "Class | " } else { "" },
            if designed { "---|" } else { "" },
            if classed { "---|" } else { "" },
        );
        for criterion in &requirement.criteria {
            let class = if classed {
                format!(
                    "{} | ",
                    cell(criterion.class.as_deref().unwrap_or(UNASSIGNED))
                )
            } else {
                String::new()
            };
            let detail = detail_text(&criterion.evidence_detail, &criterion.id, unbacked);
            let detail = with_images(detail, &criterion.images);
            let analysis = criterion
                .analysis_evidence
                .as_ref()
                .into_iter()
                .flatten()
                .map(|item| format!("analysis {item}"))
                .collect::<Vec<_>>()
                .join("; ");
            let detail = if analysis.is_empty() {
                detail
            } else {
                format!("{detail}; {analysis}")
            };
            let design = if designed {
                format!("{} | ", design_cell(requirement, criterion))
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "| {} | {} | {}{} | {} | {}{} | {} |",
                cell(&requirement.id),
                cell(&criterion.id),
                design,
                cell(criterion.method.as_deref().unwrap_or("—")),
                cell(&criterion.static_status),
                class,
                criterion.evidence_status.as_str(),
                cell(&detail),
            );
        }
    }
    add_monitoring(&mut out, matrix);
    if let Some(count) = matrix.inspection_records {
        let _ = write!(
            out,
            "\n{count} criterion(s) have only an inspection record, which is not backing.\n"
        );
    }
    if let Some(count) = matrix.unclassified {
        let _ = write!(
            out,
            "\n{count} criterion(s) state no software safety class.\n"
        );
    }
    out
}

/// One line for each id and file, with the marked symbols of that file.
#[implements("FR-115-AC-36")]
fn code_list(marks: &[ImplementsRecord]) -> String {
    if marks.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nCode:\n\n");
    for file in marks.chunk_by(|a, b| a.trace_id == b.trace_id && a.path == b.path) {
        let mut symbols: Vec<&str> = file.iter().map(|mark| mark.symbol.as_str()).collect();
        symbols.dedup();
        if let Some(first) = file.first() {
            let _ = writeln!(
                out,
                "- {}: {} ({})",
                cell(&first.trace_id),
                cell(&first.path),
                cell(&symbols.join(", ")),
            );
        }
    }
    out
}

/// What the monitoring sessions lost, and which rules judged them.
#[implements("FR-115-AC-34", "FR-115-AC-35")]
fn add_monitoring(out: &mut String, matrix: &MatrixOutput) {
    if !matrix.monitoring_lost.is_empty() {
        out.push_str("\nMonitoring lost events:\n\n");
        for item in &matrix.monitoring_lost {
            for lost in &item.lost {
                let _ = writeln!(out, "- {} {}: {lost}", item.obligation, item.suite);
            }
        }
    }
    if !matrix.monitoring_rules.is_empty() {
        out.push_str("\nMonitoring rules:\n\n");
        for item in &matrix.monitoring_rules {
            for rule in &item.rules {
                let _ = writeln!(out, "- {} {}: {rule}", item.obligation, item.suite);
            }
        }
    }
}

fn blocks_with_state<'a>(
    design: Option<&'a Vec<serde_json::Value>>,
    state: &str,
) -> impl Iterator<Item = &'a serde_json::Value> {
    design
        .into_iter()
        .flatten()
        .filter(move |block| block.get("state").and_then(serde_json::Value::as_str) == Some(state))
}

/// Render the design references and design gaps of one criterion.
#[must_use]
pub fn design_cell(requirement: &MatrixRequirement, criterion: &MatrixCriterion) -> String {
    let Some(blocks) = &requirement.design else {
        return "n/a".to_owned();
    };
    let mut parts = Vec::new();
    for reference in criterion.design_elements.iter().flatten() {
        let id = reference
            .get("id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let repo = reference.get("repo").and_then(serde_json::Value::as_str);
        let element = blocks
            .iter()
            .flat_map(|block| {
                block
                    .get("elements")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .find(|element| {
                element.get("id").and_then(serde_json::Value::as_str) == Some(id)
                    && element.get("repo").and_then(serde_json::Value::as_str) == repo
            });
        let kind = element
            .and_then(|element| element.get("kind"))
            .and_then(serde_json::Value::as_str);
        let qualified_id = repo.map_or_else(|| id.to_owned(), |repo| format!("{repo}/{id}"));
        let label = kind.map_or_else(
            || qualified_id.clone(),
            |kind| format!("{qualified_id} ({kind})"),
        );
        parts.push(label);
    }
    for block in blocks
        .iter()
        .filter(|block| block.get("state").and_then(serde_json::Value::as_str) == Some("uncovered"))
    {
        if let Some(check) = block.get("check").and_then(serde_json::Value::as_str) {
            parts.push(format!("no design element ({check})"));
        }
    }
    for block in blocks.iter().filter(|block| {
        block.get("state").and_then(serde_json::Value::as_str) == Some("covered")
            && block
                .get("elements")
                .and_then(serde_json::Value::as_array)
                .is_some_and(Vec::is_empty)
    }) {
        for dangling in block
            .get("dangling")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(reference) = dangling
                .get("reference")
                .and_then(serde_json::Value::as_str)
            {
                parts.push(format!("-> {reference} (dangling)"));
            }
        }
    }
    for block in blocks {
        for mismatch in block
            .get("kind_mismatch")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = mismatch
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let repo = mismatch.get("repo").and_then(serde_json::Value::as_str);
            let id = repo.map_or_else(|| id.to_owned(), |repo| format!("{repo}/{id}"));
            let archetype = mismatch
                .get("archetype")
                .and_then(serde_json::Value::as_str);
            parts.push(archetype.map_or_else(
                || format!("kind mismatch: {id}"),
                |kind| format!("kind mismatch: {id} ({kind})"),
            ));
        }
    }
    if parts.is_empty() {
        "(none)".to_owned()
    } else {
        parts.join(", ")
    }
}

/// The detail column: findings, then bindings, then unevaluated checks, then the
/// stored tests of the criterion that no finding names.
#[implements("FR-115-AC-30", "FR-115-AC-31")]
fn detail_text(detail: &EvidenceDetail, criterion: &str, unbacked: &[UnbackedTest]) -> String {
    let notes: Vec<String> = unbacked
        .iter()
        .filter(|test| test.obligation == criterion)
        .map(ToString::to_string)
        .filter(|note| !detail.findings.iter().any(|it| it.summary.contains(note)))
        .collect();
    let mut parts: Vec<String> = detail
        .findings
        .iter()
        .map(|finding| format!("{}: {}", finding.kind, finding.summary))
        .collect();
    parts.extend(detail.bindings.iter().map(|binding| match &binding.run {
        Some(run) => format!("bound by {} (run {})", binding.suite, run.timestamp),
        None => format!("bound by {}", binding.suite),
    }));
    parts.extend(
        detail
            .unevaluated
            .iter()
            .filter(|check| notes.is_empty() || *check != UnevaluatedCheck::TEST_ORIGIN)
            .map(|check| format!("not evaluated: {check}")),
    );
    parts.extend(notes);
    if parts.is_empty() {
        NO_DETAIL.to_owned()
    } else {
        parts.join("; ")
    }
}

/// The detail followed by each image result of the criterion.
#[implements("FR-300-AC-4")]
fn with_images(detail: String, images: &BTreeSet<ImageResult>) -> String {
    let named = images.iter().map(|result| {
        format!(
            "image {} {} ({}, {})",
            result.image.as_str(),
            result.outcome.as_str(),
            result.suite,
            result.timestamp
        )
    });
    let had = (detail != NO_DETAIL).then_some(detail);
    let parts: Vec<String> = had.into_iter().chain(named).collect();
    if parts.is_empty() {
        NO_DETAIL.to_owned()
    } else {
        parts.join("; ")
    }
}

/// One table cell: a `|` would end the cell and a newline the row.
fn cell(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace(['\r', '\n'], " ")
}
