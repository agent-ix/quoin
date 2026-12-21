// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The approval trail generator (FR-250): Engineering Assurance
//! `approval-trail` results rendered per record, as reported. Quoin never
//! re-verifies a signature or decides which approval stands.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::SourceFailure;
use crate::gap::{Gap, GapKind};
use crate::markdown::{cell, line};
use crate::registry::{DocumentSpec, Generated, Generator, Inputs};

const DOCUMENT_ID: &str = "DOS-APPR";
const PROTOCOL: &str = "engineering-assurance.approval-trail-result/v1";
const NOT_STATED: &str = "not stated";
/// Entry statuses that are not a verified approval and are not accepted.
const NOT_VERIFIED: [&str; 9] = [
    "missing_tag",
    "invalid_receipt",
    "signed_bad",
    "untrusted_signer",
    "unsigned",
    "unverifiable",
    "wrong_record",
    "meaning_missing",
    "tag_no_receipt",
];

/// Reads the approval-trail results named by `--approval-trail`.
pub(crate) struct ApprovalTrailGenerator;

impl Generator for ApprovalTrailGenerator {
    fn spec(&self) -> DocumentSpec {
        DocumentSpec {
            kind: "approval-trail",
            id: DOCUMENT_ID,
            title: "Approval and signature trail",
            needs_as_of: false,
        }
    }

    fn generate(&self, inputs: &Inputs) -> Result<Generated, SourceFailure> {
        let mut trails: BTreeMap<String, (PathBuf, Value)> = BTreeMap::new();
        for path in &inputs.approval_trails {
            let trail = read_trail(path)?;
            let record = trail
                .get("record_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if let Some((first, _)) = trails.get(&record) {
                return Err(SourceFailure {
                    source: path.display().to_string(),
                    detail: format!(
                        "a second approval trail for record {record}; the first is {}",
                        first.display()
                    ),
                });
            }
            trails.insert(record, (path.clone(), trail));
        }
        let mut ordered = trails.into_iter().collect::<Vec<_>>();
        ordered.sort_by(|left, right| crate::order::dossier_cmp(&left.0, &right.0));
        Ok(render(
            &ordered
                .iter()
                .map(|(record, (_, trail))| (record.as_str(), trail))
                .collect::<Vec<_>>(),
        ))
    }
}

fn read_trail(path: &Path) -> Result<Value, SourceFailure> {
    let source = path.display().to_string();
    let failure = |detail: String| SourceFailure {
        source: source.clone(),
        detail,
    };
    let bytes =
        fs::read(path).map_err(|error| failure(format!("cannot read approval trail: {error}")))?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| failure(format!("invalid approval trail: {error}")))?;
    if value.get("protocol").and_then(Value::as_str) != Some(PROTOCOL) {
        return Err(failure(format!("protocol must be {PROTOCOL}")));
    }
    let record_ok = value
        .get("record_id")
        .and_then(Value::as_str)
        .is_some_and(|record| !record.is_empty());
    if !record_ok
        || !value.get("entries").is_some_and(Value::is_array)
        || value.get("complete").is_none()
    {
        return Err(failure(
            "approval trail must carry record_id, entries and complete".to_owned(),
        ));
    }
    Ok(value)
}

fn render(trails: &[(&str, &Value)]) -> Generated {
    let mut body = String::from("# Approval and signature trail\n\n");
    body.push_str(
        "Each table is the Engineering Assurance approval trail of one record, as it reported it. The claimed time is the signer's own claim. Quoin does not re-verify signatures or decide which approval stands.\n\n",
    );
    let mut gaps = Vec::new();
    if trails.is_empty() {
        body.push_str("No approval trail was supplied.\n\n");
        gaps.push(Gap::new(
            GapKind::NoApprovalTrailInput,
            DOCUMENT_ID,
            "no approval trail was supplied",
        ));
        return Generated {
            body,
            document_version: None,
            gaps,
        };
    }
    for (record, trail) in trails {
        render_trail(record, trail, &mut body, &mut gaps);
    }
    Generated {
        body,
        document_version: None,
        gaps,
    }
}

fn render_trail(record: &str, trail: &Value, body: &mut String, gaps: &mut Vec<Gap>) {
    let complete = trail.get("complete").and_then(Value::as_bool) == Some(true);
    let _ = writeln!(body, "## {}\n", line(record));
    body.push_str("| Fact | Value |\n| --- | --- |\n");
    for (label, value) in [
        ("Record digest", text(trail.get("record_digest"))),
        (
            "Allowed signers digest",
            text(trail.pointer("/trust/allowed_signers_sha256")),
        ),
        (
            "Engineering Assurance version",
            text(trail.get("ea_version")),
        ),
        ("Generated at", text(trail.get("generated_at"))),
        ("Complete", if complete { "yes" } else { "no" }.to_owned()),
    ] {
        let _ = writeln!(body, "| {label} | {} |", cell(&value));
    }
    body.push('\n');
    let entries = trail
        .get("entries")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if entries.is_empty() {
        body.push_str("No tag names this record.\n\n");
    } else {
        body.push_str(
            "| Claimed at | Status | Reason | Approver | Meaning | Signature | Tag | Tag receipt |\n\
             | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        );
    }
    let approved = render_entries(record, entries, body, gaps);
    if let Some(unreadable) = trail.get("unreadable").and_then(Value::as_array)
        && !unreadable.is_empty()
    {
        body.push_str("Unreadable tags:\n\n");
        for item in unreadable {
            let _ = writeln!(
                body,
                "- {}: {}",
                line(&text(item.get("tag"))),
                line(&text(item.get("reason")))
            );
        }
        body.push('\n');
    }
    if !complete {
        gaps.push(
            Gap::new(
                GapKind::ApprovalTrailIncomplete,
                record,
                "Engineering Assurance reports the trail as not complete",
            )
            .for_element(record),
        );
    }
    if !approved {
        gaps.push(
            Gap::new(
                GapKind::RecordNotApproved,
                record,
                "no entry of the trail is a verified approval",
            )
            .for_element(record),
        );
    }
}

/// Writes one row per entry and returns whether any entry is a verified approval.
fn render_entries(record: &str, entries: &[Value], body: &mut String, gaps: &mut Vec<Gap>) -> bool {
    let mut approved = false;
    for entry in entries {
        let status = entry
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        approved |= status == "approved";
        let tag = entry.get("tag").and_then(Value::as_str);
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&text(entry.get("claimed_at"))),
            cell(&text(entry.get("status"))),
            cell(&text(entry.get("reason"))),
            cell(&text(entry.get("approver"))),
            cell(&text(entry.get("meaning"))),
            cell(&text(entry.get("signature_kind"))),
            cell(&tag.map_or_else(
                || format!("receipt {}", text(entry.get("commit"))),
                str::to_owned
            )),
            cell(&text(entry.get("tag_receipt"))),
        );
        if NOT_VERIFIED.contains(&status) {
            let subject = tag.map_or_else(|| text(entry.get("commit")), str::to_owned);
            gaps.push(
                Gap::new(
                    GapKind::ApprovalEntryNotVerified,
                    format!("{record} {subject}"),
                    format!("the entry's status is {status}"),
                )
                .for_element(record),
            );
        }
    }
    if !entries.is_empty() {
        body.push('\n');
    }
    approved
}

/// A string, an array of strings joined by `; `, or `not stated`.
fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(value)) if !value.is_empty() => value.clone(),
        Some(Value::Array(values)) => {
            let values = values.iter().filter_map(Value::as_str).collect::<Vec<_>>();
            if values.is_empty() {
                NOT_STATED.to_owned()
            } else {
                values.join("; ")
            }
        }
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        _ => NOT_STATED.to_owned(),
    }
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
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;

    fn inputs(trails: Vec<PathBuf>) -> Inputs {
        let mut inputs = crate::testing::inputs();
        inputs.approval_trails = trails;
        inputs
    }

    fn write(dir: &Path, name: &str, value: &Value) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path
    }

    fn trail(record: &str, complete: bool, entries: &Value) -> Value {
        json!({
            "protocol": PROTOCOL,
            "ea_version": "0.14.0",
            "generated_at": "2026-12-21T00:00:00Z",
            "record_id": record,
            "record_digest": "sha256:abc",
            "trust": {"allowed_signers_sha256": "def"},
            "ordering": "claimed_at_ascending",
            "entries": entries,
            "unreadable": [],
            "complete": complete
        })
    }

    fn approved(tag: &str) -> Value {
        json!({
            "tag": tag, "object": "1111", "claimed_at": "2026-12-01T10:00:00Z",
            "status": "approved", "approver": "a.person@example.invalid",
            "meaning": ["reviewed", "approved for release"], "signature_kind": "ssh",
            "tag_receipt": "verified"
        })
    }

    fn kinds(generated: &Generated) -> Vec<(&'static str, String)> {
        generated
            .gaps
            .iter()
            .map(|gap| (gap.gap_kind.as_str(), gap.subject.clone()))
            .collect()
    }

    #[trace("FR-250-AC-1")]
    #[test]
    fn a_complete_approved_trail_renders_without_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            dir.path(),
            "a.json",
            &trail("CAR-1", true, &json!([approved("approve/CAR-1")])),
        );
        let generated = ApprovalTrailGenerator
            .generate(&inputs(vec![path]))
            .unwrap();
        assert!(generated.body.contains(
            "| 2026-12-01T10:00:00Z | approved | not stated | a.person@example.invalid | reviewed; approved for release | ssh | approve/CAR-1 | verified |"
        ), "{}", generated.body);
        assert!(generated.body.contains("| Complete | yes |"));
        assert!(generated.gaps.is_empty(), "{:?}", generated.gaps);
    }

    #[trace("FR-250-AC-2")]
    #[test]
    fn no_trail_is_one_document_gap() {
        let generated = ApprovalTrailGenerator
            .generate(&inputs(Vec::new()))
            .unwrap();
        assert_eq!(
            kinds(&generated),
            [("no_approval_trail_input", DOCUMENT_ID.to_owned())]
        );
    }

    #[trace("FR-250-AC-3")]
    #[test]
    fn an_incomplete_unapproved_trail_reports_three_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let entry = json!({"tag": "approve/CAR-2", "object": "2222", "status": "untrusted_signer", "reason": "signer_unmapped"});
        let path = write(
            dir.path(),
            "b.json",
            &trail("CAR-2", false, &json!([entry])),
        );
        let generated = ApprovalTrailGenerator
            .generate(&inputs(vec![path]))
            .unwrap();
        let mut found = kinds(&generated);
        found.sort();
        assert_eq!(
            found,
            [
                (
                    "approval_entry_not_verified",
                    "CAR-2 approve/CAR-2".to_owned()
                ),
                ("approval_trail_incomplete", "CAR-2".to_owned()),
                ("record_not_approved", "CAR-2".to_owned()),
            ]
        );
    }

    #[trace("FR-250-AC-4")]
    #[test]
    fn a_missing_tag_gaps_and_an_accepted_entry_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let entries = json!([
            approved("approve/CAR-3"),
            {"tag": "approve/CAR-3-old", "object": "3333", "status": "missing_tag", "reason": "tag_absent", "commit": "c0ffee", "attributed": true},
            {"tag": "approve/CAR-3-x", "object": "4444", "status": "accepted", "finding": "tag_no_receipt", "tag_receipt": "none"}
        ]);
        let path = write(dir.path(), "c.json", &trail("CAR-3", true, &entries));
        let generated = ApprovalTrailGenerator
            .generate(&inputs(vec![path]))
            .unwrap();
        assert!(generated.body.contains("| missing_tag | tag_absent |"));
        assert_eq!(
            kinds(&generated),
            [(
                "approval_entry_not_verified",
                "CAR-3 approve/CAR-3-old".to_owned()
            )]
        );
    }

    #[trace("FR-250-AC-5")]
    #[test]
    fn another_protocol_and_a_repeated_record_are_source_failures() {
        let dir = tempfile::tempdir().unwrap();
        let mut wrong = trail("CAR-4", true, &json!([]));
        wrong["protocol"] = json!("engineering-assurance.release-verify-result/v1");
        let wrong = write(dir.path(), "wrong.json", &wrong);
        assert!(
            ApprovalTrailGenerator
                .generate(&inputs(vec![wrong]))
                .is_err()
        );
        let one = write(dir.path(), "one.json", &trail("CAR-5", true, &json!([])));
        let two = write(dir.path(), "two.json", &trail("CAR-5", true, &json!([])));
        let failure = ApprovalTrailGenerator
            .generate(&inputs(vec![one, two]))
            .err()
            .unwrap();
        assert!(failure.detail.contains("CAR-5"), "{failure:?}");
    }

    #[trace("FR-250-AC-6")]
    #[test]
    fn trails_render_in_dossier_order_deterministically() {
        let dir = tempfile::tempdir().unwrap();
        let ten = write(
            dir.path(),
            "ten.json",
            &trail("CAR-10", true, &json!([approved("t10")])),
        );
        let two = write(
            dir.path(),
            "two.json",
            &trail("CAR-2", true, &json!([approved("t2")])),
        );
        let first = ApprovalTrailGenerator
            .generate(&inputs(vec![ten.clone(), two.clone()]))
            .unwrap();
        let second = ApprovalTrailGenerator
            .generate(&inputs(vec![two, ten]))
            .unwrap();
        assert_eq!(first.body, second.body);
        assert!(first.body.find("## CAR-2").unwrap() < first.body.find("## CAR-10").unwrap());
    }
}
