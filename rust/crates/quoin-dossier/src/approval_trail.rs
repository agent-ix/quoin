// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The approval trail generator (FR-250): Engineering Assurance
//! `approval-trail` results rendered per record, as reported. Quoin never
//! re-verifies a signature or decides which approval stands.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde_json::Value;

use crate::error::SourceFailure;
use crate::gap::{Gap, GapKind};
use crate::markdown::{cell, line};
use crate::registry::{DocumentSpec, Generated, Generator, Inputs};

const DOCUMENT_ID: &str = "DOS-APPR";
const PROTOCOL: &str = "engineering-assurance.approval-trail-result/v1";
const NOT_STATED: &str = "not stated";
/// Entry statuses that are not a verified approval and are not accepted.
/// Reads the approval-trail results named by `--approval-trail`.
pub(crate) struct ApprovalTrailGenerator;

impl Generator for ApprovalTrailGenerator {
    #[implements("FR-250-AC-7")]
    fn spec(&self) -> DocumentSpec {
        DocumentSpec {
            kind: "approval-trail",
            id: DOCUMENT_ID,
            title: "Approval and signature trail",
            needs_as_of: false,
        }
    }

    #[implements(
        "FR-250-AC-1",
        "FR-250-AC-2",
        "FR-250-AC-3",
        "FR-250-AC-4",
        "FR-250-AC-5",
        "FR-250-AC-6"
    )]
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
        if let Some(expected_records) = &inputs.expected_approval_records {
            for (record, (path, _)) in &ordered {
                if !expected_records.contains(record) {
                    return Err(SourceFailure {
                        source: path.display().to_string(),
                        detail: format!(
                            "approval trail record {record} is not listed in the submission profile's approvalRecords"
                        ),
                    });
                }
            }
        }
        ordered.sort_by(|left, right| crate::order::dossier_cmp(&left.0, &right.0));
        Ok(render(
            &ordered
                .iter()
                .map(|(record, (_, trail))| (record.as_str(), trail))
                .collect::<Vec<_>>(),
            inputs.expected_approval_records.as_deref(),
        ))
    }
}

#[implements("FR-250-AC-5", "FR-250-AC-9")]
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
        || !value.get("complete").is_some_and(Value::is_boolean)
        || value.get("record_digest").and_then(Value::as_str).is_none()
        || value.get("ea_version").and_then(Value::as_str).is_none()
        || value.get("generated_at").and_then(Value::as_str).is_none()
        || !value
            .pointer("/trust/allowed_signers_sha256")
            .and_then(Value::as_str)
            .is_some()
        || !value.get("unreadable").is_some_and(Value::is_array)
    {
        return Err(failure(
            "approval trail must carry record_id, record_digest, ea_version, generated_at, trust, entries and boolean complete".to_owned(),
        ));
    }
    if let Some(entries) = value.get("entries").and_then(Value::as_array) {
        for (index, entry) in entries.iter().enumerate() {
            if !entry.is_object() || !valid_entry(entry) {
                return Err(failure(format!(
                    "approval trail entry {index} does not match the producer's required entry shape"
                )));
            }
        }
    }
    Ok(value)
}

#[implements("FR-250-AC-5", "FR-250-AC-9")]
fn valid_entry(entry: &Value) -> bool {
    let Some(status) = entry.get("status").and_then(Value::as_str) else {
        return false;
    };
    if status.is_empty()
        || entry.get("ea_version").and_then(Value::as_str).is_none()
        || entry.get("generated_at").and_then(Value::as_str).is_none()
    {
        return false;
    }
    match status {
        "missing_tag" | "tag_no_receipt" => {
            entry.get("tag").and_then(Value::as_str).is_some()
                && entry.get("object").and_then(Value::as_str).is_some()
        }
        "invalid_receipt" => entry.get("commit").and_then(Value::as_str).is_some(),
        "accepted" => {
            (entry.get("tag").is_some() || entry.get("commit").is_some())
                && entry.get("finding").and_then(Value::as_str).is_some()
                && entry.get("accepted_by").and_then(Value::as_str).is_some()
                && entry
                    .get("accepted_reason")
                    .and_then(Value::as_str)
                    .is_some()
        }
        "approved" => {
            entry.get("tag").and_then(Value::as_str).is_some()
                && entry.get("object").and_then(Value::as_str).is_some()
                && entry
                    .get("approver")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
                && entry
                    .get("meaning")
                    .and_then(Value::as_array)
                    .is_some_and(|values| {
                        !values.is_empty()
                            && values
                                .iter()
                                .all(|value| value.as_str().is_some_and(|text| !text.is_empty()))
                    })
                && entry
                    .get("signature_kind")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty())
                && entry
                    .get("signature")
                    .and_then(Value::as_object)
                    .is_some_and(|signature| {
                        signature.get("status").and_then(Value::as_str) == Some("signed_valid")
                    })
        }
        _ => {
            entry.get("tag").and_then(Value::as_str).is_some()
                && entry.get("object").and_then(Value::as_str).is_some()
                && entry
                    .get("signature")
                    .and_then(Value::as_object)
                    .is_some_and(|signature| {
                        signature.get("status").and_then(Value::as_str).is_some()
                    })
        }
    }
}

#[implements("FR-250-AC-2", "FR-250-AC-3", "FR-250-AC-6")]
fn render(trails: &[(&str, &Value)], expected_records: Option<&[String]>) -> Generated {
    let mut body = String::from("# Approval and signature trail\n\n");
    body.push_str(
        "Each table is the Engineering Assurance approval trail of one record, as it reported it. The claimed time is the signer's own claim. Quoin does not re-verify signatures or decide which approval stands.\n\n",
    );
    let mut gaps = Vec::new();
    let no_expected_records = expected_records.is_some_and(|records| records.is_empty());
    if trails.is_empty() && !no_expected_records {
        body.push_str("No approval trail was supplied.\n\n");
        gaps.push(Gap::new(
            GapKind::NoApprovalTrailInput,
            DOCUMENT_ID,
            "no approval trail was supplied",
        ));
    } else if trails.is_empty() {
        body.push_str("No approval trail is required by the applicable submission sections.\n\n");
    }
    let supplied: std::collections::BTreeSet<&str> =
        trails.iter().map(|(record, _)| *record).collect();
    if let Some(expected_records) = expected_records {
        for record in expected_records {
            if !supplied.contains(record.as_str()) {
                gaps.push(
                    Gap::new(
                        GapKind::ApprovalTrailMissing,
                        record,
                        "the submission profile expects an approval trail for this record",
                    )
                    .for_element(record),
                );
                let _ = writeln!(
                    body,
                    "## {}\n\nNo approval trail was supplied for this expected record.\n",
                    line(record)
                );
            }
        }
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

#[implements(
    "FR-250-AC-1",
    "FR-250-AC-3",
    "FR-250-AC-6",
    "FR-250-AC-8",
    "FR-250-AC-11"
)]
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
            "| Claimed at | Status | Reason | Approver | Meaning | Signature kind | Signature verdict | Signer source | Signer mapping | Signer principal | Tag | Tag receipt |\n\
             | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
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
#[implements("FR-250-AC-1", "FR-250-AC-3", "FR-250-AC-4", "FR-250-AC-8")]
fn render_entries(record: &str, entries: &[Value], body: &mut String, gaps: &mut Vec<Gap>) -> bool {
    let mut approved = false;
    for entry in entries {
        let status = entry
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        approved |= status == "approved";
        let tag = entry.get("tag").and_then(Value::as_str);
        let signer = entry.pointer("/signature/signer");
        let _ = writeln!(
            body,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            cell(&text(entry.get("claimed_at"))),
            cell(&text(entry.get("status"))),
            cell(&text(entry.get("reason"))),
            cell(&text(entry.get("approver"))),
            cell(&text(entry.get("meaning"))),
            cell(&text(entry.get("signature_kind"))),
            cell(&text(entry.pointer("/signature/status"))),
            cell(&text(signer.and_then(|value| value.get("source")))),
            cell(&text(signer.and_then(|value| value.get("mapping")))),
            cell(&text(signer.and_then(|value| value.get("principal")))),
            cell(&tag.map_or_else(
                || format!("receipt {}", text(entry.get("commit"))),
                str::to_owned
            )),
            cell(&text(entry.get("tag_receipt"))),
        );
        if status != "approved" && status != "accepted" {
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
#[implements("FR-250-AC-1", "FR-250-AC-6")]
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
            "ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z",
            "tag": tag, "object": "1111", "claimed_at": "2026-12-01T10:00:00Z",
            "status": "approved", "approver": "a.person@example.invalid",
            "meaning": ["reviewed", "approved for release"], "signature_kind": "ssh",
            "signature": {"status":"signed_valid", "signer":{"source":"allowed_signers", "mapping":"mapped", "principal":"a.person@example.invalid"}},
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
            "| 2026-12-01T10:00:00Z | approved | not stated | a.person@example.invalid | reviewed; approved for release | ssh | signed_valid | allowed_signers | mapped | a.person@example.invalid | approve/CAR-1 | verified |"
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
        let entry = json!({"ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z", "tag": "approve/CAR-2", "object": "2222", "status": "untrusted_signer", "reason": "signer_unmapped", "signature":{"status":"signed_untrusted", "signer":{"source":"allowed_signers", "mapping":"unmapped"}}});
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
            {"ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z", "tag": "approve/CAR-3-old", "object": "3333", "status": "missing_tag", "reason": "tag_absent", "commit": "c0ffee", "attributed": true},
            {"ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z", "tag": "approve/CAR-3-x", "object": "4444", "status": "accepted", "finding": "tag_no_receipt", "accepted_by":"operator@example.test", "accepted_reason":"tracked manually", "tag_receipt": "none"}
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

    #[trace("FR-250-AC-3")]
    #[trace("FR-250-AC-8")]
    #[test]
    fn a_graded_non_approval_keeps_a_mixed_trail_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        let graded = json!({
            "ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z",
            "tag":"grade/CAR-6", "object":"6666", "status":"below_policy",
            "signature":{"status":"below_policy", "signer":{"source":"allowed_signers", "mapping":"mapped", "principal":"a.person@example.invalid"}}
        });
        let path = write(
            dir.path(),
            "graded.json",
            &trail("CAR-6", true, &json!([approved("approve/CAR-6"), graded])),
        );
        let generated = ApprovalTrailGenerator
            .generate(&inputs(vec![path]))
            .unwrap();
        assert_eq!(
            kinds(&generated),
            [(
                "approval_entry_not_verified",
                "CAR-6 grade/CAR-6".to_owned()
            )]
        );
        assert!(generated.body.contains("| below_policy |"));
    }

    #[trace("FR-250-AC-5")]
    #[test]
    fn approval_trail_malformed_entry_is_a_path_named_source_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            dir.path(),
            "malformed.json",
            &trail("CAR-7", true, &json!([null])),
        );
        let failure = ApprovalTrailGenerator
            .generate(&inputs(vec![path.clone()]))
            .unwrap_err();
        assert_eq!(failure.source, path.display().to_string());
        assert!(failure.detail.contains("entry 0"));
    }

    #[trace("FR-250-AC-9")]
    #[test]
    fn approval_trail_statusless_entry_fails_but_additive_members_are_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            dir.path(),
            "statusless.json",
            &trail(
                "CAR-7",
                true,
                &json!([{"ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z", "tag":"approve/CAR-7"}]),
            ),
        );
        let failure = ApprovalTrailGenerator
            .generate(&inputs(vec![path.clone()]))
            .unwrap_err();
        assert_eq!(failure.source, path.display().to_string());

        let mut additive = trail("CAR-7", true, &json!([approved("approve/CAR-7")]));
        additive["producer_extension"] = json!({"revision": 2});
        additive["entries"][0]["entry_extension"] = json!("retained producer field");
        let path = write(dir.path(), "additive.json", &additive);
        assert!(
            ApprovalTrailGenerator
                .generate(&inputs(vec![path]))
                .unwrap()
                .gaps
                .is_empty()
        );
    }

    #[trace("FR-250-AC-9")]
    #[test]
    fn approval_trail_approved_entry_missing_required_members_is_a_source_failure() {
        let dir = tempfile::tempdir().unwrap();
        let malformed = json!({
            "ea_version":"0.14.0", "generated_at":"2026-12-21T00:00:00Z",
            "tag":"approve/CAR-9", "object":"9999", "status":"approved",
            "signature":{"status":"signed_valid"}
        });
        let path = write(
            dir.path(),
            "malformed-approved.json",
            &trail("CAR-9", true, &json!([malformed])),
        );
        let failure = ApprovalTrailGenerator
            .generate(&inputs(vec![path.clone()]))
            .unwrap_err();
        assert_eq!(failure.source, path.display().to_string());
    }

    #[trace("FR-250-AC-2")]
    #[test]
    fn approval_profile_expected_record_without_a_trail_is_named_as_missing() {
        let mut input = inputs(Vec::new());
        input.expected_approval_records = Some(vec!["CAR-8".to_owned()]);
        let generated = ApprovalTrailGenerator.generate(&input).unwrap();
        assert!(
            generated
                .body
                .contains("No approval trail was supplied for this expected record")
        );
        assert!(kinds(&generated).contains(&("approval_trail_missing", "CAR-8".to_owned())));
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
