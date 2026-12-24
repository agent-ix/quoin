// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reference sample journey and its missing-record negative control.

use super::{Case, CaseResult, Failure, Outcome, Product, Tool, Tools, sha256};
use ix_trace_rs::implements;
use serde_json::{Value, json};
use std::fs;

const RESULTS: &str = include_str!("../../fixtures/customer-journey/v1/results.json");
pub(super) const FIXTURE: &[(&str, &str)] = &[
    (
        "manifest.yaml",
        include_str!("../../fixtures/customer-journey/v1/manifest.yaml"),
    ),
    (
        "spec/FR-001.md",
        include_str!("../../fixtures/customer-journey/v1/FR-001.md"),
    ),
    ("results.json", RESULTS),
];
pub(super) const CUSTOMER: &str = "SyntheticCustomer-REDACT-001";
pub(super) const RECORD: &str =
    "spec/evidence/runs/SUITE-ACCEPT-SAMPLE/2026-12-01T00~3A00~3A00Z.json";
pub(super) const GAPS: &[&str] = &["criticality_unassigned", "safety_class_unassigned"];

/// A fixture repository with one requirement, and what a journey makes in it. The
/// paths are relative to the working directory of the case.
#[derive(Clone, Copy)]
pub(super) struct Journey {
    pub(super) directory: &'static str,
    pub(super) suite: &'static str,
    pub(super) results: &'static str,
    pub(super) out: &'static str,
    pub(super) document: &'static str,
    /// The title of the requirement.
    pub(super) title: &'static str,
}

const JOURNEY: Journey = Journey {
    directory: ".",
    suite: "SUITE-ACCEPT-SAMPLE",
    results: "results.json",
    out: "artifacts",
    document: "artifacts/DOS-SRS.md",
    title: CUSTOMER,
};

pub(super) fn sample(case: &mut Case<'_>, tools: &Tools) -> CaseResult<()> {
    case.sample(tools, false)
}

pub(super) fn missing(case: &mut Case<'_>, tools: &Tools) -> CaseResult<()> {
    case.sample(tools, true)
}

impl Case<'_> {
    #[implements("IT-004-SC-01", "IT-004-SC-03", "IT-004-SC-05")]
    fn sample(&mut self, tools: &Tools, remove_record: bool) -> CaseResult<()> {
        self.parse_requirement(&tools.quire)?;
        self.record_run(&tools.quoin, JOURNEY)?;
        if remove_record {
            fs::remove_file(self.repo(RECORD)).map_err(|_| {
                Failure::new(
                    Outcome::Failed,
                    Product::Suite,
                    "remove_record",
                    "fixture_io",
                )
            })?;
            self.check(
                Product::Suite,
                "remove_record",
                "deliberate omission of retained run record",
                !self.repo(RECORD).exists(),
            )?;
        }
        self.check_record()?;
        self.generate_dossier(&tools.dossier, JOURNEY)?;
        self.inventory_dossier(&tools.ea)
    }

    #[implements("IT-004-SC-01")]
    fn parse_requirement(&mut self, tool: &Tool) -> CaseResult<()> {
        let output = self.execute(
            tool,
            Product::Quire,
            "quire_parse",
            &["parse", "spec/FR-001.md"],
            0,
        )?;
        let parsed = Self::json_output(&output, Product::Quire, "quire_parse")?;
        self.check(
            Product::Quire,
            "requirement_identity",
            "FR-001 and raw synthetic title are present",
            parsed.pointer("/frontmatter/id").and_then(Value::as_str) == Some("FR-001")
                && parsed
                    .pointer("/frontmatter/title")
                    .and_then(Value::as_str)
                    .is_some_and(|title| title.contains(CUSTOMER)),
        )
    }

    #[implements("IT-004-SC-01", "IT-007-SC-01")]
    pub(super) fn record_run(&mut self, tool: &Tool, journey: Journey) -> CaseResult<()> {
        let output = self.execute(
            tool,
            Product::Quoin,
            "quoin_evidence_record",
            &[
                "evidence",
                "record",
                "--repo",
                journey.directory,
                "--module",
                journey.directory,
                "--suite",
                journey.suite,
                "--tool",
                "sample 1.0.0",
                "--kind",
                "Unit",
                "--adapter",
                "entries",
                "--results",
                journey.results,
                "--timestamp",
                "2026-12-01T00:00:00Z",
                "--json",
            ],
            0,
        )?;
        let recorded = Self::json_output(&output, Product::Quoin, "quoin_evidence_record")?;
        self.check(
            Product::Quoin,
            "bound_criterion",
            "only FR-001-AC-1 is bound and no IDs are unmatched",
            recorded.get("bound") == Some(&json!(["FR-001-AC-1"]))
                && recorded.get("unmatched") == Some(&json!([])),
        )
    }

    #[implements("IT-004-SC-01", "IT-004-SC-03")]
    pub(super) fn check_record(&mut self) -> CaseResult<()> {
        let bytes = fs::read(self.repo(RECORD));
        let missing = bytes
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
        if missing {
            self.observed_gaps.push("record_missing");
        }
        self.note(
            Product::Quoin,
            "retained_record_present",
            "retained run record is readable",
            json!({"readable": bytes.is_ok(), "missing": missing}),
            bytes.is_ok(),
        );
        let bytes = bytes.map_err(|_| {
            Failure::new(
                Outcome::Failed,
                Product::Quoin,
                "retained_record_present",
                if missing {
                    "record_missing"
                } else {
                    "record_unreadable"
                },
            )
        })?;
        let record: Value = serde_json::from_slice(&bytes).map_err(|_| {
            Failure::new(
                Outcome::Failed,
                Product::Quoin,
                "retained_record_content",
                "invalid_json",
            )
        })?;
        let expected_entries: Value = serde_json::from_str(RESULTS).map_err(|_| {
            Failure::new(
                Outcome::Failed,
                Product::Suite,
                "fixture_setup",
                "invalid_fixture",
            )
        })?;
        self.check(
            Product::Quoin,
            "retained_record_content",
            "exact passing entry, suite, tool and timestamp",
            record.get("entries") == expected_entries.get("entries")
                && record.get("suite") == Some(&json!("SUITE-ACCEPT-SAMPLE"))
                && record.get("tool") == Some(&json!("sample 1.0.0"))
                && record.get("timestamp") == Some(&json!("2026-12-01T00:00:00Z")),
        )
    }

    #[implements("IT-004-SC-01", "IT-007-SC-01")]
    pub(super) fn generate_dossier(&mut self, tool: &Tool, journey: Journey) -> CaseResult<()> {
        let output = self.execute(
            tool,
            Product::Dossier,
            "dossier_generate",
            &[
                "generate",
                "--doc",
                "srs",
                "--scope",
                journey.directory,
                "--module",
                journey.directory,
                "--out",
                journey.out,
                "--version",
                "1.0",
                "--json",
            ],
            1,
        )?;
        let generated = Self::json_output(&output, Product::Dossier, "dossier_generate")?;
        let gaps = generated
            .pointer("/documents/0/gaps")
            .and_then(Value::as_array);
        let mut observed = Vec::new();
        for gap in GAPS {
            if gaps.is_some_and(|items| {
                items.iter().any(|item| {
                    item.get("gap_kind").and_then(Value::as_str) == Some(gap)
                        && item.get("subject").and_then(Value::as_str) == Some("FR-001")
                })
            }) {
                observed.push(*gap);
            }
        }
        self.observed_gaps.extend(&observed);
        self.check(
            Product::Dossier,
            "dossier_gaps",
            "DOS-SRS is incomplete with the two named gaps for FR-001",
            generated
                .get("documents")
                .and_then(Value::as_array)
                .is_some_and(|documents| documents.len() == 1)
                && generated.pointer("/documents/0/id").and_then(Value::as_str) == Some("DOS-SRS")
                && generated
                    .pointer("/documents/0/status")
                    .and_then(Value::as_str)
                    == Some("incomplete")
                && gaps.is_some_and(|items| items.len() == GAPS.len())
                && observed == GAPS,
        )?;
        let dossier = fs::read_to_string(self.repo(journey.document)).map_err(|_| {
            Failure::new(
                Outcome::Failed,
                Product::Dossier,
                "dossier_content",
                "document_unreadable",
            )
        })?;
        self.check(
            Product::Dossier,
            "dossier_content",
            "requirement, criterion, synthetic title and both gaps in generated document",
            [
                "FR-001",
                "FR-001-AC-1",
                journey.title,
                "criticality_unassigned",
                "safety_class_unassigned",
            ]
            .iter()
            .all(|item| dossier.contains(item)),
        )
    }

    #[implements("IT-004-SC-01")]
    fn inventory_dossier(&mut self, tool: &Tool) -> CaseResult<()> {
        let request = r#"{"protocol":"engineering-assurance.artifact-subjects-request/v1","directory":"artifacts","output_path":"subjects.json"}"#;
        let output = self.execute(
            tool,
            Product::Ea,
            "artifact_subjects",
            &["artifact-subjects", "--request", request],
            0,
        )?;
        let inventory = Self::json_output(&output, Product::Ea, "artifact_subjects")?;
        let subjects: Value = fs::read(self.repo("subjects.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .ok_or_else(|| {
                Failure::new(
                    Outcome::Failed,
                    Product::Ea,
                    "artifact_subjects",
                    "subjects_unreadable",
                )
            })?;
        let dossier = fs::read(self.repo(JOURNEY.document)).map_err(|_| {
            Failure::new(
                Outcome::Failed,
                Product::Dossier,
                "dossier_content",
                "document_unreadable",
            )
        })?;
        let digest = sha256(&dossier);
        self.check(
            Product::Ea,
            "artifact_identity",
            "one DOS-SRS.md subject with exact SHA-256 of generated bytes",
            inventory.get("status") == Some(&json!("written"))
                && inventory.get("count") == Some(&json!(1))
                && subjects == json!([{"name": "DOS-SRS.md", "digest": {"sha256": digest}}]),
        )?;
        self.note(
            Product::Ea,
            "verified_subject",
            "digest matches generated file",
            json!({"name": "DOS-SRS.md", "sha256": digest}),
            true,
        );
        Ok(())
    }
}
