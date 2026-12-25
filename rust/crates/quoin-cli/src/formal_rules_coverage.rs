// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Read-only formalization state across requirement and criterion ids (VER-104).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_quire::evidence::{Outcome as AnalysisOutcome, Query};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const PROTOCOL: &str = "quoin.formalization-coverage/v1";
const REQUIREMENT_TYPES: [&str; 3] = ["FR", "NFR", "StR"];

pub(crate) fn command() -> Command {
    Command::new("coverage")
        .about("Report formalization state for requirements and criteria")
        .arg(Arg::new("repo").long("repo").default_value("."))
        .arg(Arg::new("json").long("json").action(ArgAction::SetTrue))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    symbol: String,
    state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    kind: String,
    document: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    criticality: Option<String>,
    state: String,
    declarations: Vec<Declaration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    analysis_disposition: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Counts {
    none: usize,
    draft: usize,
    approved: usize,
    analysed: usize,
}

impl Counts {
    fn increment(&mut self, state: &str) -> Result<(), String> {
        match state {
            "none" => self.none += 1,
            "draft" => self.draft += 1,
            "approved" => self.approved += 1,
            "analysed" => self.analysed += 1,
            _ => return Err(format!("unknown formalization state {state}")),
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Totals {
    by_document: BTreeMap<String, Counts>,
    by_criticality: BTreeMap<String, Counts>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    protocol: String,
    items: Vec<Item>,
    totals: Totals,
}

#[allow(
    clippy::too_many_lines,
    reason = "keep the coverage input joins auditable"
)]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = arguments
        .get_one::<String>("repo")
        .ok_or_else(|| "--repo is unavailable".to_owned())?
        .to_owned();
    let repo = std::fs::canonicalize(&repo)
        .map_err(|error| format!("repository is unavailable: {error}"))?;
    let repo_text = repo
        .to_str()
        .ok_or_else(|| "--repo is not valid UTF-8".to_owned())?;

    let modules = values(arguments, "module");
    let status = match crate::formal_rules::status_report_with_modules(arguments, &modules) {
        Ok(status) => status,
        Err(failure) => return failure.settle(),
    };
    let status_rules = status
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| "formal-rules status omitted rules".to_owned())?;
    let mut approvals = BTreeMap::new();
    for rule in status_rules {
        let symbol = required_text(rule, "symbol")?;
        let state = required_text(rule, "state")?;
        let reason = rule
            .get("reason")
            .and_then(Value::as_str)
            .map(str::to_owned);
        approvals.insert(
            symbol.to_owned(),
            Declaration {
                symbol: symbol.to_owned(),
                state: state.to_owned(),
                reason,
            },
        );
    }

    let coverage = crate::core_runtime::invoke(
        "quire.coverage",
        &json!({"scope": repo_text, "modules": modules}),
    )?;
    if !coverage.outcome.carries_payload() {
        return Ok(coverage);
    }
    let obligation_value = coverage
        .payload
        .get("obligations")
        .cloned()
        .ok_or_else(|| "quire.coverage omitted obligations".to_owned())?;
    let obligations: Vec<quoin_quire_types::Obligation> =
        serde_json::from_value(obligation_value.clone())
            .map_err(|error| format!("quire.coverage obligations are malformed: {error}"))?;
    let store = counted_store(repo_text, &coverage.payload)?;
    if !store.outcome.carries_payload() {
        return Ok(store);
    }
    let host = crate::analysis_evidence::HostInputs::from_arguments(arguments)?;
    let (analysis, damaged) = match crate::analysis_evidence::compute(
        repo_text,
        &modules,
        &store.payload,
        &obligations,
        &host,
    ) {
        Ok(computed) => computed,
        Err(failure) => return failure.settle(),
    };

    let frontmatter = crate::completeness::read_frontmatter(&repo.join("spec"))?;
    if !frontmatter.outcome.carries_payload() {
        return Ok(frontmatter);
    }

    let mut source_items = Vec::new();
    let documents = frontmatter
        .payload
        .get("documents")
        .and_then(Value::as_array)
        .ok_or_else(|| "completeness.read_frontmatter omitted documents".to_owned())?;
    for document in documents {
        let metadata = document
            .get("frontmatter")
            .ok_or_else(|| "frontmatter reader omitted a document header".to_owned())?;
        let Some(id) = metadata.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(kind) = metadata.get("type").and_then(Value::as_str) else {
            continue;
        };
        if REQUIREMENT_TYPES.contains(&kind) {
            let path = required_text(document, "path")?;
            let path = relative_spec_path(&repo, path)?;
            let criticality = metadata
                .get("criticality")
                .filter(|value| !value.is_null())
                .map(|value| {
                    value
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{path}: criticality must be a string when present"))
                })
                .transpose()?;
            source_items.push(SourceItem {
                id: id.to_owned(),
                kind: "requirement".to_owned(),
                document: path,
                criticality,
            });
        }
    }
    let obligation_rows = obligation_value
        .as_array()
        .ok_or_else(|| "quire.coverage obligations must be an array".to_owned())?;
    let criterion_sources = criterion_source_items(&repo, obligation_rows, &source_items)?;
    source_items.extend(criterion_sources);

    let analysis_dispositions = source_items
        .iter()
        .map(|source| (source.id.clone(), disposition_for(&source.id, &analysis)))
        .collect();
    let report = build_report(
        source_items,
        status_rules,
        &approvals,
        &analysis_dispositions,
    )?;
    let rendered = render_report(&report, arguments.get_flag("json"))?;
    let mut diagnostics = crate::evidence::audit::source_diagnostics(&coverage);
    diagnostics.extend(damaged);
    Ok(Response {
        diagnostics,
        ..Response::ok(json!({"rendered": rendered}))
    })
}

/// What the store holds, with the tests that count for the source in `coverage`.
#[implements("FR-204-AC-10")]
fn counted_store(repo: &str, coverage: &Value) -> Result<Response, String> {
    let mut store = crate::core_runtime::invoke(
        "evidence.audit_inputs",
        &json!({"repo": repo, "independence_policy": Value::Null}),
    )?;
    if store.outcome.carries_payload() {
        crate::evidence::audit::count_stored(&mut store.payload, coverage, repo, false)?;
    }
    Ok(store)
}

#[derive(Debug, Clone)]
struct SourceItem {
    id: String,
    kind: String,
    document: String,
    criticality: Option<String>,
}

fn build_report(
    source_items: Vec<SourceItem>,
    rule_rows: &[Value],
    approvals: &BTreeMap<String, Declaration>,
    analysis_dispositions: &BTreeMap<String, String>,
) -> Result<Report, String> {
    let mut by_id: BTreeMap<String, Vec<Declaration>> = BTreeMap::new();
    for rule in rule_rows {
        let symbol = required_text(rule, "symbol")?;
        let linked = rule
            .get("formalizes")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("formal rule {symbol} omitted formalizes"))?;
        let Some(declaration) = approvals.get(symbol) else {
            return Err(format!("formal rule {symbol} has no approval status"));
        };
        for id in linked.iter().filter_map(Value::as_str) {
            by_id
                .entry(id.to_owned())
                .or_default()
                .push(declaration.clone());
        }
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::with_capacity(source_items.len());
    for source in source_items {
        if !seen.insert((source.document.clone(), source.id.clone())) {
            return Err(format!(
                "formalization inventory contains duplicate id {} in {}",
                source.id, source.document
            ));
        }
        let mut declarations = by_id.remove(&source.id).unwrap_or_default();
        declarations.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        declarations.dedup_by(|a, b| a.symbol == b.symbol);
        let analysis_disposition = if declarations.is_empty()
            || declarations
                .iter()
                .any(|declaration| declaration.state == "draft")
        {
            None
        } else {
            Some(
                analysis_dispositions
                    .get(&source.id)
                    .cloned()
                    .ok_or_else(|| format!("analysis disposition missing for {}", source.id))?,
            )
        };
        let state = derive_state(&declarations, analysis_disposition.as_deref());
        items.push(Item {
            id: source.id,
            kind: source.kind,
            document: source.document,
            criticality: source.criticality,
            state: state.to_owned(),
            declarations,
            analysis_disposition,
        });
    }
    items.sort_by(|a, b| (&a.document, &a.id).cmp(&(&b.document, &b.id)));
    let mut by_document = BTreeMap::<String, Counts>::new();
    let mut by_criticality = BTreeMap::<String, Counts>::new();
    for item in &items {
        by_document
            .entry(item.document.clone())
            .or_default()
            .increment(&item.state)?;
        by_criticality
            .entry(
                item.criticality
                    .clone()
                    .unwrap_or_else(|| "unassigned".to_owned()),
            )
            .or_default()
            .increment(&item.state)?;
    }
    Ok(Report {
        protocol: PROTOCOL.to_owned(),
        items,
        totals: Totals {
            by_document,
            by_criticality,
        },
    })
}

fn render_report(report: &Report, json_output: bool) -> Result<String, String> {
    if json_output {
        return serde_json::to_string_pretty(report).map_err(|error| error.to_string());
    }
    Ok(report
        .items
        .iter()
        .map(|item| {
            let disposition = item
                .analysis_disposition
                .as_deref()
                .map_or_default(|value| format!(" ({value})"));
            format!("{} {} {}{disposition}", item.state, item.id, item.document)
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn derive_state(declarations: &[Declaration], disposition: Option<&str>) -> &'static str {
    if declarations.is_empty() {
        "none"
    } else if declarations
        .iter()
        .any(|declaration| declaration.state == "draft")
    {
        "draft"
    } else if disposition == Some("qualified-record") {
        "analysed"
    } else {
        "approved"
    }
}

fn disposition_for(id: &str, analysis: &AnalysisOutcome) -> String {
    if !analysis.trace(Query::Obligation(id)).is_empty() {
        return "qualified-record".to_owned();
    }
    let results = analysis
        .report
        .evidence_results
        .as_deref()
        .unwrap_or_default();
    disposition_of_causes(
        results
            .iter()
            .filter(|result| result.requested_target == id)
            .map(|result| result.cause.as_str()),
    )
    .to_owned()
}

/// The disposition of a target with no qualified record. A waiver is reported
/// as `waived` only when no other cause stands against the target.
#[implements("FR-204-AC-4")]
fn disposition_of_causes<'a>(causes: impl Iterator<Item = &'a str>) -> &'static str {
    match causes.min_by_key(|cause| disposition_rank(cause)) {
        Some("failed") => "failed",
        Some("errored") => "errored",
        Some("absent" | "skipped") => "absent",
        Some("stale" | "wrong-revision") => "stale",
        Some("unevaluated" | "inventory-incomplete") | None => "unevaluated",
        Some("waived") => "waived",
        Some(_) => "qualification-rejected",
    }
}

fn disposition_rank(cause: &str) -> u8 {
    match cause {
        "failed" => 0,
        "errored" => 1,
        "stale" | "wrong-revision" => 2,
        "absent" | "skipped" => 3,
        "unevaluated" | "inventory-incomplete" => 4,
        "waived" => 6,
        _ => 5,
    }
}

fn is_criterion_id(id: &str) -> bool {
    id.split_once("-AC-").is_some_and(|(_, number)| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn relative_spec_path(repo: &Path, path: &str) -> Result<String, String> {
    let path = Path::new(path);
    let spec = repo.join("spec");
    let relative = if path.is_absolute() {
        path.strip_prefix(&spec)
            .map_err(|_| format!("document path '{}' is outside --repo/spec", path.display()))?
    } else if let Ok(relative) = path.strip_prefix("spec") {
        relative
    } else {
        path
    };
    relative
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "document path is not valid UTF-8".to_owned())
}

fn criterion_source_items(
    repo: &Path,
    obligation_rows: &[Value],
    requirement_sources: &[SourceItem],
) -> Result<Vec<SourceItem>, String> {
    let mut source_items = Vec::new();
    for row in obligation_rows {
        let id = required_text(row, "id")?;
        if !is_criterion_id(id) {
            continue;
        }
        let document = row
            .get("document")
            .and_then(Value::as_str)
            .filter(|document| !document.trim().is_empty())
            .ok_or_else(|| missing_criterion_document_error(repo, id, requirement_sources))?;
        let document = relative_spec_path(repo, document)?;
        let criticality =
            row.get("criticality")
                .filter(|value| !value.is_null())
                .map(|value| {
                    value.as_str().map(str::to_owned).ok_or_else(|| {
                        format!("{document}: criterion criticality must be a string")
                    })
                })
                .transpose()?;
        source_items.push(SourceItem {
            id: id.to_owned(),
            kind: "criterion".to_owned(),
            document,
            criticality,
        });
    }
    Ok(source_items)
}

fn missing_criterion_document_error(
    repo: &Path,
    id: &str,
    requirement_sources: &[SourceItem],
) -> String {
    if let Some((document, line)) = criterion_source_locus(repo, id, requirement_sources) {
        return format!(
            "{document}:{line}: criterion {id} has missing or malformed source document metadata"
        );
    }
    format!(
        "criterion {id}: quire.coverage omitted valid source document metadata, and the authored row could not be located"
    )
}

fn criterion_source_locus(
    repo: &Path,
    criterion_id: &str,
    requirement_sources: &[SourceItem],
) -> Option<(String, usize)> {
    let requirement_id = criterion_id.split_once("-AC-")?.0;
    let source = requirement_sources
        .iter()
        .find(|source| source.kind == "requirement" && source.id == requirement_id)?;
    let document = format!("spec/{}", source.document);
    let contents = std::fs::read_to_string(repo.join("spec").join(&source.document)).ok()?;
    let line = contents.lines().enumerate().find_map(|(index, line)| {
        let line = line.trim_start();
        let row = line.strip_prefix('|')?;
        let first_cell = row.split('|').next()?.trim();
        (first_cell == criterion_id).then_some(index + 1)
    })?;
    Some((document, line))
}

fn required_text<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("record omitted string field {field}"))
}

fn values(arguments: &ArgMatches, name: &str) -> Vec<String> {
    arguments
        .get_many::<String>(name)
        .map_or_else(Vec::new, |values| values.cloned().collect())
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "test failures should name their fixture"
)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::{
        Declaration, SourceItem, build_report, criterion_source_items, derive_state,
        disposition_of_causes, render_report,
    };
    use ix_trace_rs::trace;

    /// The report reads a stored test only while the source backs it.
    #[trace("FR-204-AC-10")]
    #[test]
    fn the_report_reads_the_counted_bindings() {
        let repo = tempfile::tempdir().expect("a repository");
        let suite = repo.path().join("spec/evidence/runs/unit");
        std::fs::create_dir_all(&suite).expect("the store");
        std::fs::write(
            repo.path().join("spec/evidence/suites.md"),
            "## Suites\n\n| ID |\n|----|\n| unit |\n",
        )
        .expect("the registry");
        std::fs::write(
            suite.join("2026-12-22T00~3A00~3A00Z.json"),
            json!({
                "schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                "timestamp": "2026-12-22T00:00:00Z",
                "entries": [{"symbol": "works", "outcome": "pass"}]
            })
            .to_string(),
        )
        .expect("the run");
        std::fs::write(
            repo.path().join("spec/evidence/bindings.json"),
            json!({"schemaVersion": 1, "bindings": [{
                "obligation": "FR-001-AC-1", "suite": "unit", "symbols": ["works"],
                "origins": {"works": "untagged"}
            }]})
            .to_string(),
        )
        .expect("the bindings");
        let test = json!({
            "path": "tests/a.rs", "line": 1, "column": 1, "qualified_name": "works",
            "kind": "test_function", "ignored": false
        });
        for (source, expected) in [(json!([test]), 1), (json!([]), 0)] {
            let coverage = json!({
                "obligations": [], "coverage_matrix": [], "source_symbols": source,
                "unreadable_sources": []
            });
            let store = super::counted_store(repo.path().to_str().expect("UTF-8"), &coverage)
                .expect("the store reads");
            let bindings = store
                .payload
                .get("stored_bindings")
                .and_then(Value::as_array);
            assert_eq!(bindings.map(Vec::len), Some(expected));
        }
    }

    #[trace("FR-204-AC-4")]
    #[test]
    fn a_waived_cause_is_reported_as_waived_and_never_analysed() {
        let approved = [Declaration {
            symbol: "qsl:a::P1".into(),
            state: "approved".into(),
            reason: None,
        }];
        let waived = disposition_of_causes(["waived"].into_iter());
        assert_eq!(waived, "waived");
        assert_eq!(derive_state(&approved, Some(waived)), "approved");
        // Another cause on the same target is not hidden behind the waiver.
        for (cause, shown) in [
            ("failed", "failed"),
            ("record-conflict", "qualification-rejected"),
        ] {
            assert_eq!(
                disposition_of_causes(["waived", cause].into_iter()),
                shown,
                "{cause}"
            );
        }
    }

    #[trace("FR-204-AC-2", "FR-204-AC-3")]
    #[test]
    fn draft_dominates_approved_declarations_and_qualified_analysis() {
        let declarations = [
            Declaration {
                symbol: "qsl:one::P1".into(),
                state: "approved".into(),
                reason: None,
            },
            Declaration {
                symbol: "qsl:two::P2".into(),
                state: "draft".into(),
                reason: Some("changed_since_approval".into()),
            },
        ];
        assert_eq!(
            derive_state(&declarations, Some("qualified-record")),
            "draft"
        );
        assert_eq!(
            declarations
                .get(1)
                .expect("draft declaration")
                .reason
                .as_deref(),
            Some("changed_since_approval")
        );
    }

    #[trace("FR-204-AC-1", "FR-204-AC-4", "FR-204-AC-5")]
    #[test]
    fn all_four_states_and_empty_analysis_disposition_are_distinct() {
        assert_eq!(derive_state(&[], None), "none");
        let approved = [Declaration {
            symbol: "qsl:a::P1".into(),
            state: "approved".into(),
            reason: None,
        }];
        assert_eq!(derive_state(&approved, Some("unevaluated")), "approved");
        assert_eq!(
            derive_state(&approved, Some("qualified-record")),
            "analysed"
        );
        let draft = [Declaration {
            symbol: "qsl:a::P1".into(),
            state: "draft".into(),
            reason: Some("no_approval".into()),
        }];
        assert_eq!(derive_state(&draft, None), "draft");
    }

    #[trace("FR-204-AC-6")]
    #[test]
    fn requirement_and_criterion_states_are_derived_independently() {
        let approved = [Declaration {
            symbol: "qsl:a::P1".into(),
            state: "approved".into(),
            reason: None,
        }];
        assert_eq!(derive_state(&approved, Some("unevaluated")), "approved");
        assert_eq!(derive_state(&[], None), "none");
    }

    #[trace("FR-204-AC-7", "FR-204-AC-8")]
    #[test]
    fn production_report_aggregates_complete_inventory_and_serializes_dispositions() {
        let report = complete_fixture_report();
        assert_eq!(report.items.len(), 6);
        assert_eq!(
            report
                .items
                .iter()
                .map(|item| (item.id.as_str(), item.state.as_str()))
                .collect::<Vec<_>>(),
            [
                ("FR-204", "none"),
                ("FR-204-AC-1", "approved"),
                ("FR-204-AC-2", "draft"),
                ("FR-204-AC-3", "analysed"),
                ("FR-205", "none"),
                ("FR-205-AC-1", "draft"),
            ]
        );
        assert_eq!(
            report
                .items
                .get(1)
                .expect("approved criterion")
                .analysis_disposition
                .as_deref(),
            Some("unevaluated")
        );
        assert_eq!(
            report
                .items
                .get(2)
                .expect("draft criterion")
                .analysis_disposition,
            None
        );
        assert_eq!(
            report
                .items
                .get(3)
                .expect("analysed criterion")
                .analysis_disposition
                .as_deref(),
            Some("qualified-record")
        );
        assert_eq!(
            report
                .items
                .get(5)
                .expect("unassigned criterion")
                .criticality,
            None
        );
        assert_eq!(
            report.totals.by_document.get("functional/FR-204.md"),
            Some(&counts(1, 1, 1, 1))
        );
        assert_eq!(
            report.totals.by_document.get("functional/FR-205.md"),
            Some(&counts(1, 1, 0, 0))
        );
        assert_eq!(
            report.totals.by_criticality.get("unassigned"),
            Some(&counts(1, 1, 0, 0))
        );
        assert_eq!(
            report.totals.by_criticality.get("high"),
            Some(&counts(1, 0, 1, 0))
        );
        assert_eq!(
            report.totals.by_criticality.get("medium"),
            Some(&counts(0, 1, 0, 0))
        );
        assert_eq!(
            report.totals.by_criticality.get("low"),
            Some(&counts(0, 0, 0, 1))
        );

        let rendered = render_report(&report, true).expect("CLI JSON serialization succeeds");
        let serialized: Value = serde_json::from_str(&rendered).expect("CLI output parses as JSON");
        let serialized_items = serialized
            .get("items")
            .and_then(Value::as_array)
            .expect("serialized items");
        assert_eq!(serialized_items.len(), 6);
        assert_eq!(
            serialized_items
                .get(3)
                .and_then(|item| item.get("analysis_disposition")),
            Some(&json!("qualified-record"))
        );
    }

    #[trace("FR-204-AC-9")]
    #[test]
    fn malformed_criterion_document_metadata_reports_the_authored_source_locus() {
        let repository = tempfile::tempdir().expect("temporary repository");
        let document = repository
            .path()
            .join("spec/functional/FR-204-formalization-coverage-state.md");
        std::fs::create_dir_all(document.parent().expect("document parent"))
            .expect("spec directory is created");
        std::fs::write(
            &document,
            "---\nid: FR-204\ntype: FR\n---\n# FR-204\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-204-AC-9 | malformed row | Test |\n",
        )
        .expect("fixture document is written");
        let requirements = [source(
            "FR-204",
            "functional/FR-204-formalization-coverage-state.md",
            None,
            "requirement",
        )];
        let valid = json!({"id": "FR-204-AC-9", "document": "spec/functional/FR-204-formalization-coverage-state.md"});
        let valid_sources = criterion_source_items(repository.path(), &[valid], &requirements)
            .expect("valid document metadata is retained");
        assert_eq!(
            valid_sources
                .first()
                .expect("valid criterion source")
                .document,
            "functional/FR-204-formalization-coverage-state.md"
        );

        let malformed_rows = [
            json!({"id": "FR-204-AC-9"}),
            json!({"id": "FR-204-AC-9", "document": null}),
            json!({"id": "FR-204-AC-9", "document": 42}),
        ];
        for row in malformed_rows {
            let error = criterion_source_items(repository.path(), &[row], &requirements)
                .expect_err("malformed document metadata is rejected");
            assert_eq!(
                error,
                "spec/functional/FR-204-formalization-coverage-state.md:8: criterion FR-204-AC-9 has missing or malformed source document metadata"
            );
            assert!(!error.contains("record omitted string field document"));
        }
    }

    fn complete_fixture_report() -> super::Report {
        build_report(
            fixture_inventory(),
            &fixture_rules(),
            &fixture_declarations(),
            &fixture_dispositions(),
        )
        .expect("complete inventory produces a report")
    }

    fn fixture_inventory() -> Vec<SourceItem> {
        vec![
            source(
                "FR-204",
                "functional/FR-204.md",
                Some("high"),
                "requirement",
            ),
            source(
                "FR-204-AC-1",
                "functional/FR-204.md",
                Some("high"),
                "criterion",
            ),
            source(
                "FR-204-AC-2",
                "functional/FR-204.md",
                Some("medium"),
                "criterion",
            ),
            source(
                "FR-204-AC-3",
                "functional/FR-204.md",
                Some("low"),
                "criterion",
            ),
            source("FR-205", "functional/FR-205.md", None, "requirement"),
            source("FR-205-AC-1", "functional/FR-205.md", None, "criterion"),
        ]
    }

    fn fixture_declarations() -> BTreeMap<String, Declaration> {
        BTreeMap::from([
            (
                "qsl:approved::P1".to_owned(),
                declaration("qsl:approved::P1", "approved", None),
            ),
            (
                "qsl:draft::P1".to_owned(),
                declaration("qsl:draft::P1", "draft", Some("changed_since_approval")),
            ),
            (
                "qsl:other-approved::P1".to_owned(),
                declaration("qsl:other-approved::P1", "approved", None),
            ),
        ])
    }

    fn fixture_rules() -> Vec<Value> {
        vec![
            rule(
                "qsl:approved::P1",
                &["FR-204-AC-1", "FR-204-AC-3", "FR-205-AC-1"],
            ),
            rule("qsl:draft::P1", &["FR-204-AC-2", "FR-205-AC-1"]),
            rule("qsl:other-approved::P1", &["FR-204-AC-2"]),
        ]
    }

    fn fixture_dispositions() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("FR-204".to_owned(), "unevaluated".to_owned()),
            ("FR-204-AC-1".to_owned(), "unevaluated".to_owned()),
            ("FR-204-AC-2".to_owned(), "qualified-record".to_owned()),
            ("FR-204-AC-3".to_owned(), "qualified-record".to_owned()),
            ("FR-205".to_owned(), "failed".to_owned()),
            ("FR-205-AC-1".to_owned(), "qualified-record".to_owned()),
        ])
    }

    #[trace("FR-204-AC-7", "FR-204-AC-8")]
    #[test]
    fn coverage_json_obeys_the_shipped_closed_schema() {
        let schema: serde_json::Value = serde_json::from_str(include_str!(
            "../schemas/formalization-coverage-v1.schema.json"
        ))
        .expect("the shipped schema parses");
        let validator = quoin_jsonschema::validator::SchemaValidator::compile_vendored(
            Path::new("formalization-coverage-v1"),
            &schema,
            &[],
        )
        .expect("the shipped schema compiles");
        let report = serde_json::json!({
            "protocol": "quoin.formalization-coverage/v1",
            "items": [{
                "id": "FR-204-AC-1",
                "kind": "criterion",
                "document": "functional/FR-204-formalization-coverage-state.md",
                "state": "approved",
                "declarations": [{"symbol": "qsl:rules.native::P1", "state": "approved"}],
                "analysis_disposition": "unevaluated"
            }, {
                "id": "FR-204-AC-4",
                "kind": "criterion",
                "document": "functional/FR-204-formalization-coverage-state.md",
                "state": "approved",
                "declarations": [{"symbol": "qsl:rules.native::P2", "state": "approved"}],
                "analysis_disposition": "waived"
            }],
            "totals": {
                "by_document": {"functional/FR-204-formalization-coverage-state.md": {"none": 0, "draft": 0, "approved": 2, "analysed": 0}},
                "by_criticality": {"unassigned": {"none": 0, "draft": 0, "approved": 2, "analysed": 0}}
            }
        });
        assert!(
            validator.is_valid(&report),
            "{:?}",
            validator.errors(&report)
        );
        let mut with_unknown = report.clone();
        with_unknown
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture item object")
            .insert("score".to_owned(), json!(100));
        assert!(!validator.is_valid(&with_unknown));

        let mut draft_without_reason = report.clone();
        make_first_item_draft_without_reason(&mut draft_without_reason);
        assert!(!validator.is_valid(&draft_without_reason));

        let mut analysed_without_qualified_record = report.clone();
        analysed_without_qualified_record
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture item object")
            .insert("state".to_owned(), json!("analysed"));
        assert!(!validator.is_valid(&analysed_without_qualified_record));

        let mut approved_without_disposition = report.clone();
        approved_without_disposition
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture item object")
            .remove("analysis_disposition");
        assert!(!validator.is_valid(&approved_without_disposition));

        let mut approved_with_qualified_record = report;
        approved_with_qualified_record
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture item object")
            .insert("analysis_disposition".to_owned(), json!("qualified-record"));
        assert!(!validator.is_valid(&approved_with_qualified_record));
    }

    fn make_first_item_draft_without_reason(report: &mut Value) {
        let item = report
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture item object");
        item.insert("state".to_owned(), json!("draft"));
        let _ = item.remove("analysis_disposition");
        item.get_mut("declarations")
            .and_then(Value::as_array_mut)
            .and_then(|declarations| declarations.first_mut())
            .and_then(Value::as_object_mut)
            .expect("fixture declaration object")
            .insert("state".to_owned(), json!("draft"));
    }

    fn source(id: &str, document: &str, criticality: Option<&str>, kind: &str) -> SourceItem {
        SourceItem {
            id: id.to_owned(),
            kind: kind.to_owned(),
            document: document.to_owned(),
            criticality: criticality.map(str::to_owned),
        }
    }

    fn declaration(symbol: &str, state: &str, reason: Option<&str>) -> Declaration {
        Declaration {
            symbol: symbol.to_owned(),
            state: state.to_owned(),
            reason: reason.map(str::to_owned),
        }
    }

    fn rule(symbol: &str, formalizes: &[&str]) -> Value {
        json!({"symbol": symbol, "formalizes": formalizes})
    }

    fn counts(none: usize, draft: usize, approved: usize, analysed: usize) -> super::Counts {
        super::Counts {
            none,
            draft,
            approved,
            analysed,
        }
    }
}
