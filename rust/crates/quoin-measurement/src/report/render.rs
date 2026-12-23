// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The measurement report as markdown.
//!
//! Ports `renderMeasurementReport` (`report.ts:105-200`), byte for byte,
//! including the places it emits nothing rather than a placeholder.
//!
//! # The three cells shared with the portfolio view
//!
//! `portfolio.ts:182-201` is a transcription of `report.ts:119-135`: the same
//! dimension suffix, the same metric label, the same four-way observation cell,
//! differing only in two fallback sentences. Porting it twice would land a
//! known duplication in new code, so the metric label and the observation cell
//! are written once here and [`crate::portfolio::render`] calls them with its
//! own two sentences.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_store::{JsonObject, JsonValue};

use crate::common::scalar::{js_f64_string, js_string};
use crate::error::{MeasurementError, MeasurementErrorCode};
use crate::intervention::report::render_intervention_report;
use crate::json_bridge::to_serde;
use crate::operational::report::{OperationalReportEntry, render_operational_report};
use crate::report::build::{CurrentRow, MeasurementReport};
use crate::report::paired_render::paired_run_table;
use crate::report::quantity::measured_text;
use crate::report::verdict::{GateOutcome, RatchetOutcome, StageVerdict};
use crate::report::verdict_render::stage_verdict_table;
use crate::types::observation::{Dimensions, MeasurementObservation, MeasurementState};
use crate::types::plan::GroundTruthKind;

/// The corpus-gap line when no collection states `bounds.gap_count`. Not
/// `not_computed`: that is an observation's state, and nothing here is one.
pub(crate) const NO_GAP_COUNT: &str =
    "Corpus gaps: not reported (no collection states bounds.gap_count)";

/// The metrics that carry a factual attention sentence of their own.
///
/// `report.ts:176-196` is an `else if` ladder over three metric spellings. A
/// ladder over `&str` is what the Stage 6 plan §13.3 asks to be a type: parsed
/// once here, matched exhaustively below, so a fourth attention metric is a
/// compile error rather than a branch nobody added.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum AttentionMetric {
    /// `finding_recall` — a zero recall means no seeded defect was detected.
    FindingRecall,
    /// `finding_precision.unadjudicated` — firings with no corpus ruling.
    UnadjudicatedPrecision,
    /// `actionability_rate` — findings that name a row or a line.
    ActionabilityRate,
}

impl AttentionMetric {
    /// Every metric, in the order the retained ladder tests them.
    const ALL: [Self; 3] = [
        Self::FindingRecall,
        Self::UnadjudicatedPrecision,
        Self::ActionabilityRate,
    ];

    /// The metric name as a plan spells it.
    const fn as_str(self) -> &'static str {
        match self {
            Self::FindingRecall => "finding_recall",
            Self::UnadjudicatedPrecision => "finding_precision.unadjudicated",
            Self::ActionabilityRate => "actionability_rate",
        }
    }

    /// Recover a metric from its name.
    fn of(metric: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.as_str() == metric)
    }
}

/// `${key}=${value}` for every dimension, joined with `, `.
///
/// `report.ts:120-122`. Empty when there are no dimensions, which is what
/// decides whether the metric label carries a `[…]` suffix at all.
///
/// # Errors
///
/// [`crate::MeasurementErrorCode::Store`] when a dimension value cannot cross
/// [`crate::json_bridge`] — a non-finite number, which no retained store holds.
pub(crate) fn dimension_suffix(
    dimensions: &BTreeMap<String, JsonValue>,
) -> Result<String, MeasurementError> {
    if dimensions.is_empty() {
        return Ok(String::new());
    }
    let mut object = JsonObject::new();
    for (name, value) in dimensions {
        object.set(name.clone(), value.clone());
    }
    let Some(members) = to_serde(&JsonValue::Object(object))?.as_object().cloned() else {
        return Ok(String::new());
    };
    Ok(members
        .iter()
        .map(|(name, value)| format!("{name}={}", js_string(Some(value))))
        .collect::<Vec<_>>()
        .join(", "))
}

/// `metric` or `metric [k=v, …]`.
///
/// `report.ts:123-124`, `report.ts:190`, `portfolio.ts:186-188` and
/// `portfolio.ts:329-331` — one expression, written four times there and once
/// here.
///
/// # Errors
///
/// As [`dimension_suffix`].
pub(crate) fn metric_label(
    metric: &str,
    dimensions: &BTreeMap<String, JsonValue>,
) -> Result<String, MeasurementError> {
    let suffix = dimension_suffix(dimensions)?;
    Ok(if suffix.is_empty() {
        metric.to_owned()
    } else {
        format!("{metric} [{suffix}]")
    })
}

/// The label for one report row, whose dimensions come from its observation.
pub(crate) fn row_label(row: &CurrentRow) -> Result<String, MeasurementError> {
    match &row.observation {
        Some(observation) => metric_label(&row.metric, observation.dimensions.entries()),
        None => metric_label(&row.metric, Dimensions::ABSENT.entries()),
    }
}

/// The `Plan` cell: `id (path)`, with the plan's ground-truth kind inside the
/// parentheses when it states one (PLAT-960).
///
/// `pub(crate)` because [`crate::portfolio::render`] quotes the plan the same
/// way. A plan that states no kind renders the bytes it did before PLAT-960.
pub(crate) fn plan_cell(row: &CurrentRow) -> String {
    plan_cell_of(&row.plan_id, &row.plan_path, row.plan_ground_truth_kind)
}

/// [`plan_cell`] from its three parts, for a row that is not a [`CurrentRow`].
pub(crate) fn plan_cell_of(id: &str, path: &str, kind: Option<GroundTruthKind>) -> String {
    match kind {
        Some(kind) => format!("{id} ({path}; ground truth: {})", kind.as_str()),
        None => format!("{id} ({path})"),
    }
}

/// The four-way `Current` cell.
///
/// `report.ts:125-133` and `portfolio.ts:189-196` differ only in the two
/// sentences a caller supplies: what to say when a `not_computed` observation
/// gave no reason, and what to say when there is no observation at all.
#[implements("NFR-023-AC-1")]
#[implements("NFR-023-AC-2")]
#[implements("NFR-023-AC-3")]
pub(crate) fn observation_cell(
    row: &CurrentRow,
    no_reason: &str,
    no_observation: &str,
) -> Result<String, MeasurementError> {
    let Some(observation) = &row.observation else {
        return Ok(no_observation.to_owned());
    };
    if observation.definition_version.as_str() != row.plan_definition_version {
        return Ok(format!(
            "incomparable: definition {}; active plan {}",
            observation.definition_version, row.plan_definition_version
        ));
    }
    match observation.state {
        MeasurementState::Measured => {
            let text = measured_text(observation.value, observation.unit.as_str());
            let Some(binding) = figure_binding(row, observation)? else {
                return Ok(text);
            };
            Ok(format!("{text} {binding}"))
        }
        MeasurementState::NotComputed => Ok(format!(
            "not_computed: {}",
            observation.reason.as_deref().unwrap_or(no_reason)
        )),
    }
}

/// The source artifact and observation fields for one published figure.
#[implements("NFR-023-AC-1")]
#[implements("NFR-023-AC-2")]
#[implements("NFR-023-AC-3")]
#[implements("NFR-023-AC-4")]
fn figure_binding(
    row: &CurrentRow,
    observation: &MeasurementObservation,
) -> Result<Option<String>, MeasurementError> {
    if observation.value.is_none() {
        return Ok(None);
    }
    let Some(collection) = &row.collection else {
        return Err(MeasurementError::with_findings(
            MeasurementErrorCode::FigureProvenanceAbsent,
            &row.metric,
            vec!["collection".to_owned()],
        ));
    };
    let Some(index) = row.observation_index else {
        return Err(MeasurementError::with_findings(
            MeasurementErrorCode::FigureProvenanceAbsent,
            &row.metric,
            vec!["observation_index".to_owned()],
        ));
    };
    let population = observation
        .population
        .as_ref()
        .and_then(|population| population.identity.as_ref())
        .map(crate::json_bridge::to_serde)
        .transpose()?;
    let binding = serde_json::json!({
        "artifact": collection.path.as_str(),
        "field": format!("/observations/{index}/value"),
        "unit": observation.unit.as_str(),
        "population": population,
    });
    Ok(Some(format!("<!-- ix-figure: {binding} -->")))
}

/// `${observation.value}` — `String(x)` for a value that may be `null`.
fn value_text(value: Option<f64>) -> String {
    value.map_or_else(|| "null".to_owned(), js_f64_string)
}

/// The provenance bullet's trailing clause naming every artifact this
/// repository could not verify locally, or nothing (PLAT-969's ruling: a
/// label is admitted, but the report states it beside the collection it came
/// from rather than staying silent).
///
/// `pub(crate)` because [`crate::portfolio::render`] shares the same clause on
/// its own "Provenance:" line rather than spelling it a second way.
pub(crate) fn unverified_artifacts_suffix(names: &[String]) -> String {
    if names.is_empty() {
        String::new()
    } else {
        format!("; not found locally: {}", names.join(", "))
    }
}

/// Render the report.
///
/// `renderMeasurementReport` (`report.ts:105-200`). There is no trailing
/// newline: the retained function joins with `"\n"` and the last pushed element
/// is the empty string.
///
/// # Errors
///
/// As [`dimension_suffix`].
pub fn render_measurement_report(report: &MeasurementReport) -> Result<String, MeasurementError> {
    render_measurement_report_with_operational(report, render_operational_report)
}

/// Render the measurement report with a caller-supplied operational section.
///
/// The renderer receives the report's ordered operational entries. An empty
/// result omits the section. Other sections use the standard report layout.
///
/// # Errors
///
/// As [`render_measurement_report`].
#[implements("NFR-023-AC-1")]
#[implements("NFR-023-AC-2")]
#[implements("NFR-023-AC-3")]
#[implements("FR-060-AC-11")]
pub fn render_measurement_report_with_operational(
    report: &MeasurementReport,
    render_operational: fn(&[OperationalReportEntry]) -> String,
) -> Result<String, MeasurementError> {
    let mut lines: Vec<String> = vec![
        "# QA measurement report".to_owned(),
        String::new(),
        "## What this repository measures".to_owned(),
        String::new(),
    ];
    if report.plans.is_empty() {
        lines.push("No MeasurementPlan is authored.".to_owned());
        lines.push(String::new());
    } else {
        lines.push("| Metric | Plan | Stage | Current |".to_owned());
        lines.push("| --- | --- | --- | --- |".to_owned());
        for row in &report.current {
            lines.push(format!(
                "| {} | {} | {} | {} |",
                row_label(row)?,
                plan_cell(row),
                row.stage.as_str(),
                observation_cell(
                    row,
                    "producer did not compute it",
                    "not_computed: no record"
                )?
            ));
        }
        lines.push(String::new());
        let verdicts = stage_verdict_table(&report.current, &report.vanished_slices)?;
        if !verdicts.is_empty() {
            lines.push("## Stage verdicts".to_owned());
            lines.push(String::new());
            lines.extend(verdicts);
            lines.push(String::new());
        }
        let paired = paired_run_table(&report.paired_runs);
        if !paired.is_empty() {
            lines.push("## Paired runs".to_owned());
            lines.push(String::new());
            lines.extend(paired);
            lines.push(String::new());
        }
    }

    lines.push("## Current evidence".to_owned());
    lines.push(String::new());
    lines.push(report.corpus_gaps.map_or_else(
        || NO_GAP_COUNT.to_owned(),
        |gaps| format!("Corpus gaps: {}", js_f64_string(gaps)),
    ));
    lines.push(String::new());

    // `new Map(entries)` keeps the first insertion's position and the last
    // insertion's value; every row quoting one collection quotes the same one,
    // so only the position matters and a first-seen list reproduces it.
    let mut seen: Vec<&str> = Vec::new();
    for row in &report.current {
        let Some(collection) = &row.collection else {
            continue;
        };
        if seen.contains(&collection.collection_id.as_str()) {
            continue;
        }
        seen.push(&collection.collection_id);
        lines.push(format!(
            "- {} ({}) — {} — {} {}{}",
            collection.collection_id,
            collection.subject,
            collection.timestamp,
            collection.tool_identity,
            collection.tool_version,
            unverified_artifacts_suffix(&collection.unverified_artifacts),
        ));
    }
    if seen.is_empty() {
        lines.push("No measurement collection recorded.".to_owned());
    }
    lines.push(String::new());

    lines.push("## Attention".to_owned());
    lines.push(String::new());
    let attention = attention(report)?;
    if attention.is_empty() {
        lines.push("No factual attention items.".to_owned());
    } else {
        lines.extend(attention.into_iter().map(|item| format!("- {item}")));
    }
    lines.push(String::new());

    let intervention = render_intervention_report(&report.interventions);
    if !intervention.is_empty() {
        lines.push(intervention);
    }
    let operational = render_operational(&report.operational);
    if !operational.is_empty() {
        lines.push(operational);
    }
    Ok(lines.join("\n"))
}

/// The factual attention items. `report.ts:158-198`.
fn attention(report: &MeasurementReport) -> Result<Vec<String>, MeasurementError> {
    let mut out = Vec::new();
    // `(report.corpusGaps ?? 0) > 0`.
    if report.corpus_gaps.unwrap_or(0.0) > 0.0 {
        out.push(format!(
            "{} mode-language cells are GAP; run the corpus bounds view to see each named cell.",
            js_f64_string(report.corpus_gaps.unwrap_or(0.0))
        ));
    }
    for row in &report.current {
        let Some(observation) = &row.observation else {
            out.push(format!(
                "{}: no collection has computed this authored plan.",
                row.metric
            ));
            continue;
        };
        let name = metric_label(&row.metric, observation.dimensions.entries())?;
        if let Some(item) = attention_for(row, observation, &name)? {
            out.push(item);
        }
        if let Some(StageVerdict::Ratchet {
            outcome:
                RatchetOutcome::Regressed {
                    current,
                    best_prior,
                },
            ..
        }) = &row.stage_verdict
        {
            out.push(format!(
                "{name}: regressed to {} from the best prior {} ({}); plan {} does not hold its \
                 ratchet.",
                js_f64_string(*current),
                js_f64_string(best_prior.value),
                best_prior.collection_id,
                row.plan_id
            ));
        }
        if let Some(StageVerdict::Gate {
            outcome: GateOutcome::Fail { current, .. },
            ..
        }) = &row.stage_verdict
        {
            out.push(format!(
                "{name}: fails its gate at {}; plan {} does not pass.",
                js_f64_string(*current),
                row.plan_id
            ));
        }
    }
    for slice in &report.vanished_slices {
        out.push(format!(
            "{}: measured by an earlier collection but absent from the newest; plan {} cannot \
             hold its ratchet.",
            metric_label(&slice.metric, &slice.dimensions)?,
            slice.plan_id
        ));
    }
    out.extend(report.operational_attention.iter().cloned());
    Ok(out)
}

/// One row's attention sentence, if it has one.
#[implements("NFR-023-AC-1")]
#[implements("NFR-023-AC-2")]
#[implements("NFR-023-AC-3")]
fn attention_for(
    row: &CurrentRow,
    observation: &MeasurementObservation,
    name: &str,
) -> Result<Option<String>, MeasurementError> {
    if observation.state == MeasurementState::NotComputed {
        return Ok(Some(format!(
            "{name}: not computed — {}.",
            observation
                .reason
                .as_deref()
                .unwrap_or("no reason supplied")
        )));
    }
    if observation.definition_version.as_str() != row.plan_definition_version {
        return Ok(Some(format!(
            "{name}: stored definition {} does not match active plan {}; do not compare the \
             value.",
            observation.definition_version, row.plan_definition_version
        )));
    }
    let Some(metric) = AttentionMetric::of(&row.metric) else {
        return Ok(None);
    };
    let item = match metric {
        AttentionMetric::FindingRecall => {
            if observation.value != Some(0.0) {
                return Ok(None);
            }
            let binding = figure_binding(row, observation)?
                .map_or_else(String::new, |binding| format!(" {binding}"));
            Some(format!(
                "{name}: zero seeded defects detected; add or connect the detector named by the \
                 family.{binding}"
            ))
        }
        AttentionMetric::UnadjudicatedPrecision => {
            (observation.value.unwrap_or(0.0) > 0.0).then(|| {
                format!(
                    "{name}: {} firings have no corpus ruling; adjudicate their cases.",
                    value_text(observation.value)
                )
            })
        }
        AttentionMetric::ActionabilityRate => {
            let Some(examined) = observation
                .population
                .as_ref()
                .and_then(|population| population.examined)
            else {
                return Ok(None);
            };
            let matched = observation
                .population
                .as_ref()
                .and_then(|population| population.matched)
                .unwrap_or(0.0);
            Some(format!(
                "{name}: {} of {} findings name a row or line; inspect emitted findings without a \
                 locus.",
                js_f64_string(matched),
                js_f64_string(examined)
            ))
        }
    };
    Ok(item)
}
