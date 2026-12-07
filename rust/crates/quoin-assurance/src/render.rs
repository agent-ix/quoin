// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Rendering an assurance case (quoin#384, ported from `src/assurance/render.ts`).
//!
//! Deterministic markdown plus a mermaid graph. **A store view, never a
//! hand-maintained document** — every re-render over unchanged inputs produces
//! byte-identical output, so a diff is a change in the evidence and not in
//! somebody's prose.
//!
//! # The type budget, measured a second time
//!
//! [`crate::case`] records that sizing from the import list overstated
//! `build_case` by a factor of five. This module is the same instrument failing
//! the other way: `render.ts` imports one line, both of whose types already
//! existed, and then reads fourteen fields across three types it never names.
//! See [`quoin_evidence_types`] for the table.
//!
//! The lesson is in [`crate::case::AssuranceCase`]'s type parameters rather
//! than only in a comment: producer trust is opaque to `build_case` and read by
//! this module, and a reader asking which applies gets the answer from the
//! signature.

use ix_trace_rs::implements;
use quoin_evidence_types::{IndependenceAssessment, TrustAssessment};

use crate::case::{AssuranceCase, CaseNode, LeafEvidence, NodeKind, NodeStatus};
use crate::matrix::EvidenceStatus;

/// The label budget, in CODE POINTS. See [`label`].
const MAX_LABEL_LENGTH: usize = 80;

/// The case as read by this module: both assessments are real types here.
pub type RenderableCase = AssuranceCase<TrustAssessment, IndependenceAssessment>;

/// The internal view has two states and makes every unsupported branch open.
fn mark(status: NodeStatus) -> &'static str {
    match status {
        NodeStatus::Supported => "✅",
        NodeStatus::Open => "◇",
    }
}

/// Render the case as markdown.
#[must_use]
#[implements("FR-040-AC-22", "FR-040-AC-23", "FR-040-AC-24", "FR-040-AC-25")]
pub fn render_case(assurance: &RenderableCase) -> String {
    let mut lines: Vec<String> = vec!["# Assurance case".to_owned(), String::new()];

    if assurance.claims.is_empty() {
        // Not an empty case — no case. The distinction matters: a reader who
        // sees an empty document concludes there is nothing to argue, and the
        // truth is that nothing declared itself a claim.
        lines.push(
            "No document declares itself a top-level claim, so there is no case to".to_owned(),
        );
        lines.push("argue. Declare an `StR` (or pass `--claim-type`) and re-run.".to_owned());
        lines.push(String::new());
    }

    let open = assurance
        .claims
        .iter()
        .filter(|c| c.status == NodeStatus::Open)
        .count();
    if !assurance.claims.is_empty() {
        lines.push(format!(
            "{} claim(s), {open} with an open branch.",
            assurance.claims.len()
        ));
        lines.push(String::new());
    }

    for claim in &assurance.claims {
        lines.push(format!(
            "## {} {} — {}",
            mark(claim.status),
            claim.id,
            claim.statement
        ));
        lines.push(String::new());
        lines.extend(render_node(claim, 0));
        lines.push(String::new());
        lines.push("```mermaid".to_owned());
        lines.extend(mermaid_for(claim));
        lines.push("```".to_owned());
        lines.push(String::new());
    }

    if !assurance.unreachable.is_empty() {
        lines.push("## Reachable from no claim".to_owned());
        lines.push(String::new());
        lines.push(
            "These carry obligations and no claim argues over them. A case rendered".to_owned(),
        );
        lines.push("only over the reachable half would read as complete.".to_owned());
        lines.push(String::new());
        lines.extend(assurance.unreachable.iter().map(|id| format!("- {id}")));
        lines.push(String::new());
    }

    if !assurance.unreadable.is_empty() {
        lines.push("## Unreadable".to_owned());
        lines.push(String::new());
        lines.extend(
            assurance
                .unreadable
                .iter()
                .map(|u| format!("- {}: {}", u.path, u.reason)),
        );
        lines.push(String::new());
    }

    lines.extend(producer_trust_section(&assurance.producer_trust));

    // `(x?.length ?? 0) > 0` in the retained source: an absent list and an
    // EMPTY list both skip the section, so `Some(vec![])` must not emit a
    // heading with nothing under it. `unwrap_or(&[])` collapses the two
    // cases the way `?.` does, rather than branching on `is_some()`.
    lines.extend(independence_section(
        assurance.evidence_independence.as_deref().unwrap_or(&[]),
    ));
    lines.extend(formalization_section(&assurance.formalization_records));
    lines.extend(unmatched_native_evidence_section(
        &assurance.unmatched_native_evidence,
    ));
    lines.join("\n")
}

fn unmatched_native_evidence_section(
    evidence: &[crate::case::UnmatchedNativeEvidence],
) -> Vec<String> {
    if evidence.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        "## Unmatched native composition evidence".to_owned(),
        String::new(),
    ];
    for item in evidence {
        let reason = match item.reason {
            crate::case::UnmatchedNativeEvidenceReason::NoMatchingObligation => {
                "no obligation has this source claim id"
            }
            crate::case::UnmatchedNativeEvidenceReason::MultipleMatchingObligations => {
                "multiple obligations have this source claim id"
            }
            crate::case::UnmatchedNativeEvidenceReason::ObligationNotRendered => {
                "the unique obligation is not rendered in a claim tree"
            }
        };
        lines.push(format!(
            "- record `{}` from producer `{}` for source claim `{}`: {reason}",
            item.evidence.record.record_id,
            item.evidence.record.producer_identity,
            item.evidence.record.source_claim_id
        ));
        lines.extend(render_native_pair(&item.evidence, "  "));
    }
    lines.push(String::new());
    lines
}

fn render_native_pair(
    evidence: &quoin_evidence::types::NativeCompositionEvidence,
    indent: &str,
) -> Vec<String> {
    let currentness = match evidence.currentness {
        quoin_evidence::types::CompositionCurrentness::Current => "current",
        quoin_evidence::types::CompositionCurrentness::Stale => "stale",
        quoin_evidence::types::CompositionCurrentness::Unavailable => "unavailable",
    };
    let mut lines = vec![format!("{indent}- request currentness: {currentness}")];
    match serde_json::to_string_pretty(&evidence.record) {
        Ok(json) => {
            lines.push(format!(
                "{indent}- retained record (complete request/result):"
            ));
            lines.push(format!("{indent}  ```json"));
            lines.extend(json.lines().map(|line| format!("{indent}  {line}")));
            lines.push(format!("{indent}  ```"));
        }
        Err(error) => lines.push(format!(
            "{indent}- retained record could not render: {error}"
        )),
    }
    lines
}

/// The producer-reliance section, or nothing when there is no reliance.
fn producer_trust_section(decisions: &[TrustAssessment]) -> Vec<String> {
    if decisions.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        "## Evidence-producer reliance".to_owned(),
        String::new(),
        "These decisions are context for the case; they do not make a claim supported.".to_owned(),
        String::new(),
    ];
    for decision in decisions {
        // `join(", ")` over a list of STRINGS. `TrustTrigger` is a string
        // union in the retained source, not an object — worth reading rather
        // than assuming, because a list of objects would render as
        // `[object Object]` there and the port would have had to reproduce it.
        let triggered = if decision.triggered_by.is_empty() {
            String::new()
        } else {
            format!(" — revalidate: {}", decision.triggered_by.join(", "))
        };
        lines.push(format!(
            "- **{} / {}** — {}{triggered}",
            decision.id, decision.use_id, decision.status
        ));
        if !decision.limitations.is_empty() {
            lines.push(format!(
                "  - limitations: {}",
                decision.limitations.join("; ")
            ));
        }
    }
    lines.push(String::new());
    lines
}

/// The independence section, or nothing when no check was selected.
fn independence_section(assessments: &[IndependenceAssessment]) -> Vec<String> {
    if assessments.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        "## Evidence independence".to_owned(),
        String::new(),
        "These are profile-selected relationship checks; they do not make a claim supported by themselves.".to_owned(),
        String::new(),
    ];
    for assessment in assessments {
        lines.push(format!(
            "- **{} / {} / {}** — {}",
            assessment.profile, assessment.requirement, assessment.obligation, assessment.status
        ));
        lines.push(format!("  - {}", assessment.summary));
        for dimension in &assessment.dimensions {
            let values = if dimension.values.is_empty() {
                "no stated values".to_owned()
            } else {
                dimension.values.join(", ")
            };
            let missing = if dimension.missing_suites.is_empty() {
                String::new()
            } else {
                format!("; missing on {}", dimension.missing_suites.join(", "))
            };
            lines.push(format!("  - {}: {values}{missing}", dimension.dimension));
        }
    }
    lines.push(String::new());
    lines
}

fn render_node(node: &CaseNode, depth: usize) -> Vec<String> {
    let indent = "  ".repeat(depth);
    let label = if node.kind == NodeKind::Strategy {
        format!(
            "{indent}- {} strategy — {}",
            mark(node.status),
            node.statement
        )
    } else if node.kind == NodeKind::Solution {
        format!(
            "{indent}- {} **{}** — {}",
            mark(node.status),
            node.id,
            node.statement
        )
    } else {
        format!(
            "{indent}- {} {} — {}",
            mark(node.status),
            node.id,
            node.statement
        )
    };
    // The claim's own line is the `##` heading above, so depth 0 contributes
    // no bullet — only its `because` and its children.
    let mut out: Vec<String> = if depth == 0 { Vec::new() } else { vec![label] };
    if let Some(because) = &node.because {
        out.push(format!("{indent}  - ↳ {because}"));
    }
    if let Some(evidence) = &node.evidence {
        out.push(format!("{indent}  - evidence: {}", evidence_line(evidence)));
    }
    if let Some(analysis_evidence) = &node.analysis_evidence {
        for item in analysis_evidence {
            out.push(format!("{indent}  - analysis evidence: {item}"));
        }
    }
    for evidence in &node.native_composition_evidence {
        out.extend(render_native_pair(evidence, &format!("{indent}  ")));
    }
    for child in &node.children {
        out.extend(render_node(child, depth + 1));
    }
    for context in &node.context {
        out.extend(render_node(context, depth + 1));
    }
    out
}

fn formalization_section(records: &[crate::case::FormalizationRecordView]) -> Vec<String> {
    if records.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![
        "## Formalization coverage".to_owned(),
        String::new(),
        "These FR-071 records are evidence and do not grant obligation coverage.".to_owned(),
        String::new(),
    ];
    for item in records {
        let state = item
            .record
            .get("state")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        let requirement = item
            .criterion_id
            .split("-AC-")
            .next()
            .unwrap_or(&item.criterion_id);
        let identity = format!(
            "{requirement} / {} / {} / {}",
            item.obligation_declaration, item.scoped_document, item.criterion_id
        );
        let reason = item
            .record
            .get("reason")
            .and_then(serde_json::Value::as_str);
        let envelope_invalid = item
            .record
            .get("evidence")
            .and_then(|evidence| evidence.get("validation_errors"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|errors| !errors.is_empty());
        let proved_without_evidence = state == "proved"
            && item
                .record
                .get("evidence")
                .is_none_or(serde_json::Value::is_null);
        let proved_unavailable = state == "proved"
            && item
                .record
                .get("evidence")
                .and_then(|evidence| evidence.get("availability"))
                .and_then(serde_json::Value::as_str)
                == Some("unavailable");
        if matches!(
            state,
            "eligible" | "authored" | "unknown" | "unavailable" | "not-applicable"
        ) || envelope_invalid
            || proved_without_evidence
            || proved_unavailable
        {
            lines.push(format!("- **{identity}** — formalization gap: {state}"));
            if proved_without_evidence {
                lines.push(
                    "  - proved state has no evidence envelope; it is not credited".to_owned(),
                );
            }
            if proved_unavailable {
                lines.push(
                    "  - evidence availability is unavailable; proved state is not credited"
                        .to_owned(),
                );
            }
            if envelope_invalid {
                lines.push(
                    "  - evidence envelope has validation errors; it is preserved but not credited"
                        .to_owned(),
                );
            }
            if let Some(reason) = reason {
                lines.push(format!("  - reason: {reason}"));
            }
            if let Some(draft_reason) = &item.draft_reason {
                lines.push(format!("  - FR-204 draft reason: {draft_reason}"));
            }
        } else {
            lines.push(format!(
                "- **{identity}** — formalization evidence: {}",
                item.record
            ));
        }
    }
    lines.push(String::new());
    lines
}

/// `suites S1 (2026-…), S2; newest 2026-…; verdict fresh`.
fn evidence_line(evidence: &LeafEvidence) -> String {
    let suites: Vec<String> = evidence
        .suites
        .iter()
        .map(|s| match &s.at {
            Some(at) => format!("{} ({at})", s.suite),
            None => format!("{} (no run or scan recorded)", s.suite),
        })
        .collect();
    let newest = evidence.newest.as_deref().unwrap_or("none recorded");
    let verdict = evidence.verdict.map_or("none", EvidenceStatus::as_str);
    format!(
        "suites {}; newest {newest}; verdict {verdict}",
        suites.join(", ")
    )
}

/// The claim's subtree as a mermaid flowchart.
///
/// Four authoring rules. The first three produce a diagram that **fails to
/// draw** rather than one that draws wrongly:
///
/// - **Ids are sanitised.** `FR-001-AC-1` contains `-`, and mermaid reads a
///   bare hyphenated token as an edge fragment.
/// - **Labels are quoted**, because a statement containing `(` or `)` ends the
///   node shape early.
/// - **No `;` in label text** — it terminates the statement.
///
/// The fourth governs length rather than punctuation and fails the other way,
/// quietly: labels truncate on a **code point**, never on a UTF-16 code unit
/// (quoin#432). That one is free here — Rust has no way to express the defect,
/// since `String` cannot hold a lone surrogate, which is precisely why the
/// retained implementation had to be fixed before this module could match it.
fn mermaid_for(claim: &CaseNode) -> Vec<String> {
    let mut lines = vec!["flowchart TD".to_owned()];
    let mut seen: Vec<String> = Vec::new();
    walk(claim, &mut lines, &mut seen);
    lines
}

fn walk(node: &CaseNode, lines: &mut Vec<String>, seen: &mut Vec<String>) {
    let id = node_id(&node.id);
    if !seen.contains(&id) {
        seen.push(id.clone());
        let (open, close) = match node.kind {
            NodeKind::Strategy | NodeKind::CounterClaim => ("[/", "/]"),
            NodeKind::Goal => ("[", "]"),
            NodeKind::Context => ("(", ")"),
            NodeKind::Solution | NodeKind::Assumption | NodeKind::Justification => ("([", "])"),
        };
        lines.push(format!("  {id}{open}\"{}\"{close}", label(node)));
    }
    for child in &node.children {
        walk(child, lines, seen);
        lines.push(format!("  {id} --> {}", node_id(&child.id)));
    }
    for context in &node.context {
        walk(context, lines, seen);
        lines.push(format!("  {id} -.-> {}", node_id(&context.id)));
    }
}

/// `id.replace(/[^A-Za-z0-9]/g, "_")`.
///
/// One underscore per UTF-16 CODE UNIT, not per character, and that is not
/// pedantry. A JavaScript regex without the `u` flag matches code units, so an
/// astral character — two units — becomes TWO underscores there and would have
/// become one here. `chars()` was the obvious port and the wrong one.
///
/// Same defect family as quoin#432 one function below, from the opposite
/// direction: there the retained code counted units where it should have
/// counted characters, here it counts units correctly and the port must too.
/// The unit is a fact about the retained implementation either way, never a
/// preference.
fn node_id(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for c in id.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else {
            for _ in 0..c.len_utf16() {
                out.push('_');
            }
        }
    }
    out
}

fn label(node: &CaseNode) -> String {
    let text = format!("{}: {}", node.id, node.statement);
    let sanitised: String = text
        .chars()
        .map(|c| match c {
            '"' | '`' => '\'',
            ';' => ',',
            other => other,
        })
        .collect();
    // `Array.from(...).slice(0, 80).join("")` — code points, not code units.
    // `chars()` is the same unit, so this is a direct correspondence rather
    // than an approximation of one.
    let truncated: String = sanitised.chars().take(MAX_LABEL_LENGTH).collect();
    if node.status == NodeStatus::Open {
        format!("{truncated} ◇")
    } else {
        truncated
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test fixtures may panic")]
mod formalization_tests {
    use super::formalization_section;
    use crate::case::FormalizationRecordView;
    use ix_trace_rs::trace;

    #[trace("FR-205-AC-11")]
    #[test]
    fn invalid_envelope_is_preserved_and_rendered_as_a_gap() {
        let record = FormalizationRecordView {
            obligation_id: "FR-1-AC-1".to_owned(),
            obligation_declaration: "decl".to_owned(),
            scoped_document: "FR-1.md".to_owned(),
            criterion_id: "FR-1-AC-1".to_owned(),
            record: serde_json::json!({
                "state":"proved",
                "evidence":{"validation_errors":["invalid producer result"]}
            }),
            draft_reason: None,
        };
        let rendered = formalization_section(&[record]).join("\n");
        assert!(rendered.contains("formalization gap: proved"));
        assert!(rendered.contains("preserved but not credited"));
        assert!(!rendered.contains("formalization evidence:"));

        let unavailable_envelope = FormalizationRecordView {
            obligation_id: "FR-2-AC-2".to_owned(),
            obligation_declaration: "decl".to_owned(),
            scoped_document: "FR-2.md".to_owned(),
            criterion_id: "FR-2-AC-2".to_owned(),
            record: serde_json::json!({
                "state":"proved",
                "evidence":{"availability":"unavailable","validation_errors":[]}
            }),
            draft_reason: None,
        };
        let rendered = formalization_section(&[unavailable_envelope]).join("\n");
        assert!(rendered.contains("evidence availability is unavailable"));
        assert!(!rendered.contains("formalization evidence:"));

        let missing_envelope = FormalizationRecordView {
            obligation_id: "FR-2-AC-1".to_owned(),
            obligation_declaration: "decl".to_owned(),
            scoped_document: "FR-2.md".to_owned(),
            criterion_id: "FR-2-AC-1".to_owned(),
            record: serde_json::json!({"state":"proved"}),
            draft_reason: None,
        };
        let rendered = formalization_section(&[missing_envelope]).join("\n");
        assert!(rendered.contains("proved state has no evidence envelope"));
        assert!(!rendered.contains("formalization evidence:"));
    }

    #[trace("FR-205-AC-2")]
    #[test]
    fn terminal_formalization_state_and_reason_are_shown_as_evidence() {
        let record = FormalizationRecordView {
            obligation_id: "FR-3-AC-1".to_owned(),
            obligation_declaration: "decl".to_owned(),
            scoped_document: "FR-3.md".to_owned(),
            criterion_id: "FR-3-AC-1".to_owned(),
            record: serde_json::json!({
                "state":"rejected",
                "reason":"type check failed",
                "evidence":{"validation_errors":[]}
            }),
            draft_reason: None,
        };
        let rendered = formalization_section(&[record]).join("\n");
        assert!(rendered.contains("formalization evidence:"));
        assert!(rendered.contains("\"state\":\"rejected\""));
        assert!(rendered.contains("type check failed"));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test fixtures may panic")]
mod composition_tests {
    use super::{RenderableCase, render_case};
    use crate::case::{
        AssuranceCase, CaseNode, NodeKind, NodeStatus, UnmatchedNativeEvidence,
        UnmatchedNativeEvidenceReason,
    };
    use ix_trace_rs::trace;
    use quoin_evidence::types::{CompositionCurrentness, NativeCompositionEvidence};

    #[trace("FR-040-AC-22", "FR-040-AC-25")]
    #[test]
    fn matched_and_unmatched_pairs_render_from_the_same_case_facts() {
        let evidence = NativeCompositionEvidence {
            record: quoin_evidence::types::ComposedProofEvidenceRecord {
                record_id: "123e4567-e89b-12d3-a456-426614174000".to_owned(),
                producer_identity: "planner-producer".to_owned(),
                source_claim_id: "FR-1-AC-1".to_owned(),
                pair: serde_json::json!({
                    "format":"quire.planner-result/v1",
                    "request":{"assumptions":["A1"],"fairness":"weak"},
                    "result":{"value":"unsupported","trust":"untrusted","certification":"uncertified"}
                }),
            },
            currentness: CompositionCurrentness::Stale,
        };
        let case = AssuranceCase {
            claims: vec![CaseNode {
                id: "FR-1-AC-1".to_owned(),
                kind: NodeKind::Solution,
                statement: "composition obligation".to_owned(),
                status: NodeStatus::Open,
                because: Some("auditor result remains open".to_owned()),
                evidence: None,
                analysis_evidence: None,
                native_composition_evidence: vec![evidence.clone()],
                children: Vec::new(),
                context: Vec::new(),
            }],
            reason: None,
            unreachable: Vec::new(),
            unreadable: Vec::new(),
            producer_trust: Vec::new(),
            evidence_independence: None,
            formalization_records: Vec::new(),
            unmatched_native_evidence: vec![UnmatchedNativeEvidence {
                evidence,
                reason: UnmatchedNativeEvidenceReason::MultipleMatchingObligations,
            }],
        };
        let json = serde_json::to_value(&case).expect("case serializes");
        let typed: RenderableCase =
            serde_json::from_value(json.clone()).expect("case is renderable");
        let markdown = render_case(&typed);
        for fact in [
            "unsupported",
            "assumptions",
            "A1",
            "fairness",
            "weak",
            "untrusted",
            "uncertified",
            "stale",
        ] {
            assert!(json.to_string().contains(fact), "JSON is missing {fact}");
            assert!(markdown.contains(fact), "Markdown is missing {fact}");
        }
        assert!(markdown.contains("Unmatched native composition evidence"));
        assert!(markdown.contains("multiple obligations have this source claim id"));
    }
}
