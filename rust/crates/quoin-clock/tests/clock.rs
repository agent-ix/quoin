// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The reporting clock over synthetic cases (FR-262).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_clock::{
    Case, Clock, ClockError, NoticeRow, RecordClock, RecordStatus, Stage, Status, notice_rows,
    read_record_with_pack_files, read_with_pack_files, render_markdown,
};
use std::path::Path;

fn case(regime: &str, aware_at: &str) -> Case {
    Case {
        case: "INC-900".to_owned(),
        regime: regime.to_owned(),
        aware_at: aware_at.to_owned(),
        notification_sent_at: None,
        fix_available_at: None,
        handled_at: None,
        trust_service: false,
        new_information_at: Vec::new(),
    }
}

fn stage<'a>(stages: &'a [Stage], label: &str) -> &'a Stage {
    stages.iter().find(|stage| stage.label == label).unwrap()
}

fn read(case: &Case, notices: &[NoticeRow], as_of: &str) -> Result<Clock, ClockError> {
    read_with_pack_files(
        case,
        notices,
        as_of,
        Some(cra_module_root()),
        &reporting_pack_path(),
    )
}

fn read_record(record: &str, as_of: &str) -> Result<RecordClock, ClockError> {
    read_record_with_pack_files(
        record,
        as_of,
        Some(cra_module_root()),
        &reporting_pack_path(),
    )
}

fn reporting_pack_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../spec/packs/reporting-rules-v1.json")
}

fn cra_module_root() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/cra-module"
    ))
}

const RECORD: &str = "---\nid: INC-900\ntype: incident\n---\n# INC-900\n\n## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| CRA early warning | coordinator CSIRT and ENISA | regulator | 2026-12-02T09:00Z | 2026-12-01T20:00Z | SRP ref 1 |\n| CRA notification | coordinator CSIRT and ENISA | regulator | 2026-12-04T09:00Z | 2026-12-04T12:30Z | SRP ref 1 |\n";

#[test]
#[trace("FR-262-AC-1")]
fn clock_exploited_vulnerability_runs_24_hours_72_hours_and_14_days_after_the_fix() {
    let clock = read(
        &case("cra-exploited-vulnerability", "2026-12-01T09:00Z"),
        &[],
        "2026-12-02T10:00Z",
    )
    .unwrap();
    let early = stage(&clock.stages, "CRA early warning");
    assert_eq!(early.due.as_deref(), Some("2026-12-02T09:00:00Z"));
    assert_eq!(early.status, Status::Overdue);
    assert_eq!(early.minutes_left, Some(-60));
    let notification = stage(&clock.stages, "CRA notification");
    assert_eq!(notification.due.as_deref(), Some("2026-12-04T09:00:00Z"));
    assert_eq!(notification.status, Status::Due);
    let last = stage(&clock.stages, "CRA final report");
    assert_eq!(last.status, Status::Waiting);
    assert!(last.due.is_none());
    assert_eq!(
        stage(&clock.stages, "CRA user notice").status,
        Status::NoDeadline
    );

    let mut fixed = case("cra-exploited-vulnerability", "2026-12-01T09:00Z");
    fixed.fix_available_at = Some("2026-12-05T00:00Z".to_owned());
    let clock = read(&fixed, &[], "2026-12-20T00:00Z").unwrap();
    let last = stage(&clock.stages, "CRA final report");
    assert_eq!(last.due.as_deref(), Some("2026-12-19T00:00:00Z"));
    assert_eq!(last.status, Status::Overdue);
}

#[test]
#[trace("FR-262-AC-4")]
fn clock_notice_rows_in_the_incident_record_count_for_their_stage() {
    let notices = notice_rows(RECORD);
    let clock = read(
        &case("cra-exploited-vulnerability", "2026-12-01T09:00Z"),
        &notices,
        "2026-12-05T00:00Z",
    )
    .unwrap();
    let early = stage(&clock.stages, "CRA early warning");
    assert_eq!(early.status, Status::SentOnTime);
    assert_eq!(early.sent.as_deref(), Some("2026-12-01T20:00Z"));
    assert_eq!(
        stage(&clock.stages, "CRA notification").status,
        Status::SentLate
    );
}

#[test]
#[trace("FR-262-AC-4")]
fn clock_ignores_notice_sent_after_the_read_in_historical_output() {
    let clock = read(
        &case("cra-exploited-vulnerability", "2026-12-01T09:00Z"),
        &notice_rows(RECORD),
        "2026-12-04T09:30Z",
    )
    .unwrap();
    let notification = stage(&clock.stages, "CRA notification");
    assert_eq!(notification.status, Status::Overdue);
    assert!(notification.sent.is_none());
}

#[test]
#[trace("FR-262-AC-4", "FR-262-AC-7")]
fn clock_record_fields_resolve_and_same_recipient_notices_use_stage() {
    let result = read_record(include_str!("fixtures/incident-v1.md"), "2026-12-04T11:00Z").unwrap();
    assert_eq!(result.status, RecordStatus::Resolved);
    let clock = result.clock.unwrap();
    assert_eq!(
        stage(&clock.stages, "CRA early warning").pack_ref,
        "eu/cra-2024-2847@2024-11-20"
    );
    assert_eq!(
        stage(&clock.stages, "CRA early warning").clause_id,
        "Art14(4)(a)"
    );
    assert_eq!(
        stage(&clock.stages, "CRA early warning").status,
        Status::SentOnTime
    );
    assert_eq!(
        stage(&clock.stages, "CRA notification").status,
        Status::SentLate
    );
}

#[test]
#[trace("FR-262-AC-7")]
fn clock_missing_applicability_or_awareness_is_unresolved() {
    let result = read_record_with_pack_files(
        "---\nid: INC-7\ntype: incident\n---\n# INC-7\n",
        "2026-12-01T00:00Z",
        None,
        Path::new("/missing-reporting-rules.json"),
    )
    .unwrap();
    assert_eq!(result.status, RecordStatus::Unresolved);
    assert!(
        result
            .unresolved
            .contains(&"Regime applicability decision".to_owned())
    );
    assert!(result.unresolved.contains(&"Aware at".to_owned()));
    assert!(
        result
            .unresolved
            .contains(&"Applicability decided by".to_owned())
    );
    assert!(
        result
            .unresolved
            .contains(&"Reporting clock schema quoin.reporting-clock/v1".to_owned())
    );
}

#[test]
#[trace("FR-262-AC-7")]
fn clock_frontmatter_and_reporting_table_ignore_unfenced_strays() {
    let record = "---\nid: \"INC-quote\"\ntype: incident\nreporting_clock_schema: \"quoin.reporting-clock/v1\"\n---\n\nid: INC-stray\n```md\n## Reporting clock\n| Field | Value |\n|---|---|\n| Regime | bogus-regime |\n```\n## Reporting clock\n\n| Field | Value |\n|---|---|\n| Regime | nis2-significant-incident |\n| Applicability decided by | Reviewer |\n| Aware at | 2026-12-01T09:00Z |\n";
    let result = read_record(record, "2026-12-01T10:00Z").unwrap();
    assert_eq!(result.incident, "INC-quote");
    assert_eq!(result.status, RecordStatus::Resolved);
}

#[test]
#[trace("FR-262-AC-7")]
fn clock_requires_incident_identity_and_type_in_frontmatter() {
    let result = read_record(
        "---\nid: INC-7\ntype: vulnerability\nreporting_clock_schema: quoin.reporting-clock/v1\n---\n## Reporting clock\n\n| Field | Value |\n|---|---|\n| Regime | nis2-significant-incident |\n| Applicability decided by | Reviewer |\n| Aware at | 2026-12-01T09:00Z |\n",
        "2026-12-01T10:00Z",
    )
    .unwrap();
    assert_eq!(result.status, RecordStatus::Unresolved);
    assert!(
        result
            .unresolved
            .contains(&"Incident type incident".to_owned())
    );
}

#[test]
#[trace("FR-262-AC-1", "FR-262-AC-8")]
fn clock_missing_rule_or_cra_pack_is_a_named_refusal() {
    let error = read_with_pack_files(
        &case("cra-exploited-vulnerability", "2026-12-01T09:00Z"),
        &[],
        "2026-12-01T10:00Z",
        Some(Path::new("/missing-cra-module-root")),
        &reporting_pack_path(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "clock.pack_unavailable");
    let error = read_with_pack_files(
        &case("nis2-significant-incident", "2026-12-01T09:00Z"),
        &[],
        "2026-12-01T10:00Z",
        Some(cra_module_root()),
        Path::new("/missing-reporting-rules.json"),
    )
    .unwrap_err();
    assert_eq!(error.code(), "clock.pack_unavailable");
}

#[test]
#[trace("FR-262-AC-8")]
fn clock_reads_changed_external_reporting_pack_data_in_the_same_process() {
    let source = std::fs::read_to_string(reporting_pack_path()).unwrap();
    let changed = source
        .replace("CRA early warning", "CRA early warning revised")
        .replace("cra-severe-incident", "externally-added-regime");
    let path =
        std::env::temp_dir().join(format!("quoin-reporting-pack-{}.json", std::process::id()));
    std::fs::write(&path, changed).unwrap();
    let baseline = read_with_pack_files(
        &case("cra-severe-incident", "2026-12-01T09:00Z"),
        &[],
        "2026-12-02T00:00Z",
        Some(cra_module_root()),
        &reporting_pack_path(),
    )
    .unwrap();
    let changed = read_with_pack_files(
        &case("externally-added-regime", "2026-12-01T09:00Z"),
        &[],
        "2026-12-02T00:00Z",
        Some(cra_module_root()),
        &path,
    )
    .unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(stage(&baseline.stages, "CRA early warning").due.is_some());
    assert!(
        stage(&changed.stages, "CRA early warning revised")
            .due
            .is_some()
    );
}

#[test]
#[trace("FR-262-AC-8")]
fn clock_rejects_unbounded_external_deadline_values() {
    let source = std::fs::read_to_string(reporting_pack_path()).unwrap();
    let invalid = source.replace("\"hours\": 24", "\"hours\": 999999999");
    let path = std::env::temp_dir().join(format!(
        "quoin-reporting-pack-invalid-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, invalid).unwrap();
    let result = read_with_pack_files(
        &case("nis2-significant-incident", "2026-12-01T09:00Z"),
        &[],
        "2026-12-02T00:00Z",
        Some(cra_module_root()),
        &path,
    );
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err().code(), "clock.pack_unavailable");
}

#[test]
#[trace("FR-262-AC-2")]
fn clock_severe_incident_final_report_is_due_one_month_after_notification() {
    let mut incident = case("cra-severe-incident", "2026-12-01T09:00Z");
    let clock = read(&incident, &[], "2026-12-02T00:00Z").unwrap();
    let last = stage(&clock.stages, "CRA final report");
    assert_eq!(last.status, Status::Waiting);
    assert_eq!(
        last.waits_on.as_deref(),
        Some("the time the notification is sent")
    );
    incident.notification_sent_at = Some("2026-12-03T10:00Z".to_owned());
    let clock = read(&incident, &[], "2026-12-04T00:00Z").unwrap();
    assert_eq!(
        stage(&clock.stages, "CRA final report").due.as_deref(),
        Some("2027-01-03T10:00:00Z")
    );
    assert!(
        stage(&clock.stages, "CRA early warning")
            .contents
            .iter()
            .any(|line| line.contains("unlawful or malicious"))
    );
}

#[test]
#[trace("FR-262-AC-2")]
fn clock_nis2_shortens_trust_service_notification_and_adds_handled_report() {
    let mut incident = case("nis2-significant-incident", "2026-12-01T09:00Z");
    let clock = read(&incident, &[], "2026-12-01T10:00Z").unwrap();
    assert_eq!(
        stage(&clock.stages, "NIS2 notification").due.as_deref(),
        Some("2026-12-04T09:00:00Z")
    );
    assert_eq!(
        stage(&clock.stages, "NIS2 intermediate report").status,
        Status::NoDeadline
    );
    incident.trust_service = true;
    incident.handled_at = Some("2027-01-20T00:00Z".to_owned());
    let clock = read(&incident, &[], "2026-12-01T10:00Z").unwrap();
    assert_eq!(
        stage(&clock.stages, "NIS2 notification").due.as_deref(),
        Some("2026-12-02T09:00:00Z")
    );
    assert_eq!(
        stage(&clock.stages, "NIS2 final report after handling")
            .due
            .as_deref(),
        Some("2027-02-20T00:00:00Z")
    );
}

#[test]
#[trace("FR-262-AC-3")]
fn clock_cip_008_runs_one_hour_next_day_and_seven_days_for_updates() {
    let clock = read(
        &case("cip008-reportable", "2026-12-01T09:00Z"),
        &[],
        "2026-12-01T09:30Z",
    )
    .unwrap();
    let initial = stage(&clock.stages, "CIP-008 initial notification");
    assert_eq!(initial.due.as_deref(), Some("2026-12-01T10:00:00Z"));
    assert_eq!(initial.minutes_left, Some(30));
    let mut attempt = case("cip008-attempt", "2026-12-01T09:00Z");
    attempt.new_information_at = vec!["2026-12-03T00:00Z".to_owned()];
    let clock = read(&attempt, &[], "2026-12-01T09:30Z").unwrap();
    assert_eq!(
        stage(&clock.stages, "CIP-008 initial notification")
            .due
            .as_deref(),
        Some("2026-12-02T23:59:59Z")
    );
    assert_eq!(
        stage(&clock.stages, "CIP-008 update").due.as_deref(),
        Some("2026-12-10T00:00:00Z")
    );
    assert!(clock.notes.iter().any(|note| note.contains("UTC")));
}

#[test]
#[trace("FR-262-AC-6")]
fn clock_case_before_cra_reporting_date_carries_a_note() {
    let clock = read(
        &case("cra-severe-incident", "2026-08-01T00:00Z"),
        &[],
        "2026-08-01T01:00Z",
    )
    .unwrap();
    assert!(clock.notes.iter().any(|note| note.contains("2026-09-11")));
}

#[test]
#[trace("FR-262-AC-5")]
fn clock_rejects_malformed_instant_and_renders_deterministically() {
    let error = read(
        &case("cra-severe-incident", "yesterday"),
        &[],
        "2026-12-01T00:00Z",
    )
    .unwrap_err();
    assert_eq!(error.code(), "clock.bad_instant");
    assert!(matches!(error, ClockError::BadInstant { .. }));
    let clock = read(
        &case("cra-exploited-vulnerability", "2026-12-01T09:00Z"),
        &[],
        "2026-12-02T10:00Z",
    )
    .unwrap();
    let markdown = render_markdown(&clock);
    assert_eq!(markdown, render_markdown(&clock));
    assert!(markdown.contains("| CRA early warning | eu/cra-2024-2847@2024-11-20 | Art14\\(2\\)\\(a\\) | CRA Art 14\\(2\\)\\(a\\) | 2026-12-02T09:00:00Z | overdue by 1 h 0 min | - |"));
    assert!(markdown.contains("| Stage | Recipient | Kind | Due | Sent | Reference |"));
    assert!(markdown.contains("| CRA notification | The coordinator CSIRT and ENISA at the same time, through ENISA's single reporting platform \\(CRA Art 14\\(1\\), \\(3\\), \\(7\\), Art 16\\) | regulator | 2026-12-04T09:00:00Z |  |  |"));
}
