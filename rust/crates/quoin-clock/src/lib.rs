// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Reporting deadlines for incidents and exploited vulnerabilities (FR-262).
//!
//! A person states the case: which rule applies, when they became aware and,
//! as they happen, when the notification went out, when a fix became
//! available and when the incident was handled. The clock lists every report
//! the rule asks for, when each is due, what each must contain and who
//! receives it, and compares that with the notices the incident record says
//! were sent.
//!
//! The deadlines and contents are taken from the rules' own text, read on
//! 2026-12-21: Regulation (EU) 2024/2847 Article 14 (CRA), Directive (EU)
//! 2022/2555 Article 23 (NIS2) and NERC CIP-008-6 Requirement R4. The clock
//! does not decide whether a rule applies, whether an incident is severe or
//! significant, or whether a report's content is adequate, and it submits
//! nothing: people decide and file.

use std::fmt::Write as _;
use std::path::Path;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use time::{Date, Month, PrimitiveDateTime, Time};

mod packs;

/// The result schema and its major version.
pub const SCHEMA: &str = "quoin.reporting-clock/v1";

/// The date from which CRA Article 14 reporting applies, as the Commission's
/// and ENISA's pages state it (2026-09-11).
pub const CRA_REPORTING_FROM: &str = "2026-09-11T00:00:00Z";

/// Relative path to the external reporting data pack in a Quoin checkout.
pub const DEFAULT_PACK_DATA: &str = "spec/packs/reporting-rules-v1.json";

/// The rule and the kind of event a case is reported under.
/// What the person states about the case. Every instant is
/// `YYYY-MM-DDTHH:MM[:SS[.fraction]]Z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// The incident or vulnerability record id the case is about.
    pub case: String,
    /// The rule.
    pub regime: String,
    /// When the manufacturer or entity became aware; for CIP-008, when the
    /// incident was determined reportable or an attempt.
    pub aware_at: String,
    /// When the 72-hour notification was sent, once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_sent_at: Option<String>,
    /// CRA vulnerabilities: when a corrective or mitigating measure became
    /// available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix_available_at: Option<String>,
    /// NIS2: when the incident was handled, if it was still ongoing when the
    /// final report fell due.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handled_at: Option<String>,
    /// NIS2: the entity is a trust service provider and the incident affects
    /// its trust services, which shortens the notification to 24 hours.
    #[serde(default)]
    pub trust_service: bool,
    /// CIP-008: when new or changed information on an attribute was
    /// determined, each starting a 7-day update.
    #[serde(default)]
    pub new_information_at: Vec<String>,
}

/// One notice row of an incident record's `## Notices` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoticeRow {
    /// The report stage recorded by the incident record.
    pub stage: String,
    /// The Recipient cell.
    pub recipient: String,
    /// The Kind cell.
    pub kind: String,
    /// The Due cell.
    pub due: String,
    /// The Sent cell.
    pub sent: String,
    /// The Reference cell.
    pub reference: String,
}

/// Where a required report stands at `as_of`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// A notice row for the stage was sent at or before the due time.
    SentOnTime,
    /// A notice row for the stage was sent after the due time.
    SentLate,
    /// Not sent and the due time has passed.
    Overdue,
    /// Not sent and the due time is still ahead.
    Due,
    /// The due time depends on a fact the case does not state yet.
    Waiting,
    /// Sent only on request, or with no deadline in the rule.
    NoDeadline,
}

/// One report the rule asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stage {
    /// The stage's label; a notice row counts for the stage when its
    /// Stage cell exactly matches this key.
    pub label: String,
    /// The versioned regulation pack that supplied the report data.
    pub pack_ref: String,
    /// The exact source clause key from the reporting pack record.
    pub clause_id: String,
    /// Where the rule states it.
    pub basis: String,
    /// The due instant, when it can be computed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// What the due time is waiting on, for [`Status::Waiting`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_on: Option<String>,
    /// Who receives it, in the rule's terms.
    pub recipient: String,
    /// What it must contain, in our own words.
    pub contents: Vec<String>,
    /// Where it stands.
    pub status: Status,
    /// The Sent time of the notice row that counted for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<String>,
    /// Minutes from `as_of` to `due`, negative when overdue.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes_left: Option<i64>,
}

/// The clock's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Clock {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The case as stated.
    pub case: Case,
    /// The instant the clock was read at.
    pub as_of: String,
    /// Every required report, in the rule's order.
    pub stages: Vec<Stage>,
    /// Notes the person should read, such as a date the rule does not cover.
    pub notes: Vec<String>,
}

/// Whether the record has enough person-authored facts to calculate deadlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    /// Applicability and awareness are recorded and the clock was calculated.
    Resolved,
    /// Applicability or awareness is absent; no regime was inferred.
    Unresolved,
}

/// The clock result for a complete incident record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordClock {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The incident record id.
    pub incident: String,
    /// The person who recorded the applicability decision, when present.
    pub applicability_decided_by: Option<String>,
    /// The instant the clock was read at.
    pub as_of: String,
    /// Whether the record supplied the facts needed to calculate deadlines.
    pub status: RecordStatus,
    /// Missing person-authored facts, when unresolved.
    pub unresolved: Vec<String>,
    /// The calculated reporting stages, absent while unresolved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<Clock>,
}

/// Why the clock gave no answer.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ClockError {
    /// An instant is not `YYYY-MM-DDTHH:MM[:SS]Z`.
    #[error("{field} is not an instant of the form YYYY-MM-DDTHH:MM[:SS]Z: {value}")]
    BadInstant {
        /// The field.
        field: String,
        /// The value.
        value: String,
    },
    /// The exact installed regulation pack is missing or unreadable.
    #[error("could not read the CRA reporting pack: {detail}")]
    PackUnavailable {
        /// The pack lookup diagnostic.
        detail: String,
    },
}

impl ClockError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadInstant { .. } => "clock.bad_instant",
            Self::PackUnavailable { .. } => "clock.pack_unavailable",
        }
    }
}

/// Parse `YYYY-MM-DDTHH:MM[:SS[.fff]]Z`, the form incident records and the
/// evidence store use. Seconds' fractions are dropped.
#[must_use]
#[implements("FR-262")]
pub fn parse_instant(value: &str) -> Option<PrimitiveDateTime> {
    let value = value.trim().strip_suffix('Z')?;
    let (date, clock) = value.split_once('T')?;
    let mut date_parts = date.split('-');
    let year = date_parts.next()?.parse::<i32>().ok()?;
    let month = date_parts.next()?.parse::<u8>().ok()?;
    let day = date_parts.next()?.parse::<u8>().ok()?;
    if date_parts.next().is_some() || date.len() != 10 {
        return None;
    }
    let mut clock_parts = clock.split(':');
    let hour = clock_parts.next()?.parse::<u8>().ok()?;
    let minute = clock_parts.next()?.parse::<u8>().ok()?;
    let second = match clock_parts.next() {
        Some(seconds) => {
            let (whole, fraction) = match seconds.split_once('.') {
                Some((whole, fraction))
                    if !fraction.is_empty()
                        && fraction.len() <= 9
                        && fraction.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    (whole, Some(fraction))
                }
                Some(_) => return None,
                None => (seconds, None),
            };
            let _ = fraction;
            whole.parse::<u8>().ok()?
        }
        None => 0,
    };
    if clock_parts.next().is_some() {
        return None;
    }
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    let time = Time::from_hms(hour, minute, second).ok()?;
    Some(PrimitiveDateTime::new(date, time))
}

/// An instant as `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn format_instant(instant: PrimitiveDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        instant.year(),
        u8::from(instant.month()),
        instant.day(),
        instant.hour(),
        instant.minute(),
        instant.second()
    )
}

/// The same day and time one calendar month later, or the last day of that
/// month when it is shorter.
#[must_use]
#[implements("FR-262")]
pub fn one_month_after(instant: PrimitiveDateTime) -> PrimitiveDateTime {
    let (year, month) = match instant.month() {
        Month::December => (instant.year() + 1, Month::January),
        other => (instant.year(), other.next()),
    };
    let last = month.length(year);
    let day = instant.day().min(last);
    Date::from_calendar_date(year, month, day)
        .map_or(instant, |date| PrimitiveDateTime::new(date, instant.time()))
}

/// The end (23:59:59) of the calendar day after the instant's day, in UTC.
fn end_of_next_day(instant: PrimitiveDateTime) -> PrimitiveDateTime {
    let next = instant.date().next_day().unwrap_or(instant.date());
    PrimitiveDateTime::new(next, Time::from_hms(23, 59, 59).unwrap_or(Time::MIDNIGHT))
}

fn hours(instant: PrimitiveDateTime, count: i64) -> PrimitiveDateTime {
    instant.saturating_add(time::Duration::hours(count))
}

fn days(instant: PrimitiveDateTime, count: i64) -> PrimitiveDateTime {
    instant.saturating_add(time::Duration::days(count))
}

fn instant(field: &str, value: &str) -> Result<PrimitiveDateTime, ClockError> {
    parse_instant(value).ok_or_else(|| ClockError::BadInstant {
        field: field.to_owned(),
        value: value.to_owned(),
    })
}

fn optional(field: &str, value: Option<&String>) -> Result<Option<PrimitiveDateTime>, ClockError> {
    value.map(|value| instant(field, value)).transpose()
}

struct Plan {
    label: String,
    pack_ref: String,
    clause_id: String,
    basis: String,
    recipient: String,
    contents: Vec<String>,
    due: Due,
}

enum Due {
    At(PrimitiveDateTime),
    WaitsOn(&'static str),
    None,
}

fn plans(
    case: &Case,
    aware: PrimitiveDateTime,
    modules_root: Option<&Path>,
    records: &[packs::PackRecord],
) -> Result<Vec<Plan>, ClockError> {
    let sent = optional("notification_sent_at", case.notification_sent_at.as_ref())?;
    let fix = optional("fix_available_at", case.fix_available_at.as_ref())?;
    let handled = optional("handled_at", case.handled_at.as_ref())?;
    let mut stages = Vec::new();
    for record in records.iter().filter(|record| record.regime == case.regime) {
        if record.pack_ref.starts_with("eu/cra-") {
            if record.pack_ref != "eu/cra-2024-2847@2024-11-20" {
                return Err(ClockError::PackUnavailable {
                    detail: format!("unsupported CRA reporting pack `{}`", record.pack_ref),
                });
            }
            packs::validate_cra_clause(&record.clause_id, modules_root)
                .map_err(|detail| ClockError::PackUnavailable { detail })?;
        }
        let deadline = record.deadline;
        let due = match deadline {
            packs::Deadline::AwareHours { hours: count } => Due::At(hours(aware, count)),
            packs::Deadline::FixDays { days: count } => fix.map_or(
                Due::WaitsOn("the time a corrective or mitigating measure is available"),
                |fix| Due::At(days(fix, count)),
            ),
            packs::Deadline::AfterNotificationMonth => sent
                .map_or(Due::WaitsOn("the time the notification is sent"), |sent| {
                    Due::At(one_month_after(sent))
                }),
            packs::Deadline::TrustAwareHours {
                ordinary_hours,
                trust_hours,
            } => Due::At(hours(
                aware,
                if case.trust_service {
                    trust_hours
                } else {
                    ordinary_hours
                },
            )),
            packs::Deadline::OnRequest => Due::None,
            packs::Deadline::NoDeadline => Due::None,
            packs::Deadline::HandledMonth => match handled {
                Some(handled) => Due::At(one_month_after(handled)),
                None => continue,
            },
            packs::Deadline::CipAttemptNextDay => Due::At(end_of_next_day(aware)),
            packs::Deadline::InformationDays { .. } => continue,
        };
        stages.push(Plan {
            label: record.stage.clone(),
            pack_ref: record.pack_ref.clone(),
            clause_id: record.clause_id.clone(),
            basis: record.clause.clone(),
            recipient: record.recipient.clone(),
            contents: record.contents.clone(),
            due,
        });
    }
    Ok(stages)
}

/// Read the clock for a case at `as_of`, against the notice rows of its
/// incident record.
///
/// # Errors
///
/// [`ClockError::BadInstant`] when `as_of` or a case instant is malformed,
/// [`ClockError::PackUnavailable`] when CRA pack data is absent or inconsistent.
#[implements("FR-262")]
pub fn read(case: &Case, notices: &[NoticeRow], as_of: &str) -> Result<Clock, ClockError> {
    read_with_pack_root(case, notices, as_of, None)
}

/// Read the clock using the installed CRA clause pack under `modules_root`.
/// `None` uses the ambient module install location.
#[implements("FR-262")]
pub fn read_with_pack_root(
    case: &Case,
    notices: &[NoticeRow],
    as_of: &str,
    modules_root: Option<&Path>,
) -> Result<Clock, ClockError> {
    read_with_pack_files(
        case,
        notices,
        as_of,
        modules_root,
        Path::new(DEFAULT_PACK_DATA),
    )
}

/// Read using explicit external reporting data and installed module paths.
#[implements("FR-262")]
pub fn read_with_pack_files(
    case: &Case,
    notices: &[NoticeRow],
    as_of: &str,
    modules_root: Option<&Path>,
    pack_data: &Path,
) -> Result<Clock, ClockError> {
    let now = instant("as_of", as_of)?;
    let aware = instant("aware_at", &case.aware_at)?;
    let records =
        packs::records(pack_data).map_err(|detail| ClockError::PackUnavailable { detail })?;
    if !records.iter().any(|record| record.regime == case.regime) {
        return Err(ClockError::PackUnavailable {
            detail: format!("reporting pack has no records for regime `{}`", case.regime),
        });
    }
    let mut stages = Vec::new();
    for plan in plans(case, aware, modules_root, &records)? {
        stages.push(stage(plan, notices, now));
    }
    if records.iter().any(|record| {
        record.regime == case.regime
            && matches!(record.deadline, packs::Deadline::InformationDays { .. })
    }) {
        let update_pack = records.iter().find(|record| {
            record.regime == case.regime
                && matches!(record.deadline, packs::Deadline::InformationDays { .. })
        });
        for (index, at) in case.new_information_at.iter().enumerate() {
            let determined = instant(&format!("new_information_at[{index}]"), at)?;
            if let Some(pack) = update_pack {
                if let packs::Deadline::InformationDays { days: count } = pack.deadline {
                    stages.push(stage(
                        Plan {
                            label: pack.stage.clone(),
                            pack_ref: pack.pack_ref.clone(),
                            clause_id: pack.clause_id.clone(),
                            basis: pack.clause.clone(),
                            recipient: pack.recipient.clone(),
                            contents: pack.contents.clone(),
                            due: Due::At(days(determined, count)),
                        },
                        &notices_after(notices, determined),
                        now,
                    ));
                }
            }
        }
    }
    let mut notes = Vec::new();
    if records
        .iter()
        .any(|record| record.regime == case.regime && record.pack_ref.starts_with("eu/cra-"))
        && parse_instant(CRA_REPORTING_FROM).is_some_and(|from| aware < from)
    {
        notes.push(format!(
            "aware_at is before {CRA_REPORTING_FROM}, the date the Commission and ENISA give for CRA Article 14 reporting to apply"
        ));
    }
    notes.extend(
        records
            .iter()
            .filter(|record| record.regime == case.regime)
            .filter_map(|record| record.note.clone()),
    );
    Ok(Clock {
        schema: SCHEMA,
        case: case.clone(),
        as_of: format_instant(now),
        stages,
        notes,
    })
}

/// Read the reporting facts from the incident's `## Reporting clock` table.
/// The table has `Field | Value` columns and uses the fields `Regime`,
/// `Applicability decided by`, `Aware at`, `Notification sent at`, `Fix
/// available at`, `Handled at`, `Trust service`, and `New information at`.
/// Missing `Regime` or `Aware at` yields an explicit unresolved result.
#[implements("FR-262")]
pub fn read_record(record: &str, as_of: &str) -> Result<RecordClock, ClockError> {
    read_record_with_pack_root(record, as_of, None)
}

/// Read a record with an explicit installed module root.
#[implements("FR-262")]
pub fn read_record_with_pack_root(
    record: &str,
    as_of: &str,
    modules_root: Option<&Path>,
) -> Result<RecordClock, ClockError> {
    read_record_with_pack_files(record, as_of, modules_root, Path::new(DEFAULT_PACK_DATA))
}

/// Read an incident record using explicit external pack data.
#[implements("FR-262")]
pub fn read_record_with_pack_files(
    record: &str,
    as_of: &str,
    modules_root: Option<&Path>,
    pack_data: &Path,
) -> Result<RecordClock, ClockError> {
    let metadata = frontmatter(record);
    let incident = metadata
        .get("id")
        .filter(|value| !value.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "unknown".to_owned());
    let fields = reporting_fields(record);
    let mut unresolved = Vec::new();
    if incident == "unknown" {
        unresolved.push("Incident id".to_owned());
    }
    if metadata.get("type").map(String::as_str) != Some("incident") {
        unresolved.push("Incident type incident".to_owned());
    }
    if metadata.get("reporting_clock_schema").map(String::as_str)
        != Some("quoin.reporting-clock/v1")
    {
        unresolved.push("Reporting clock schema quoin.reporting-clock/v1".to_owned());
    }
    let regime_value = fields.get("regime").filter(|value| !value.is_empty());
    if regime_value.is_none() {
        unresolved.push("Regime applicability decision".to_owned());
    }
    let aware_at = fields.get("aware at").filter(|value| !value.is_empty());
    if aware_at.is_none() {
        unresolved.push("Aware at".to_owned());
    }
    let decided_by = optional_field(&fields, "applicability decided by");
    if decided_by.is_none() {
        unresolved.push("Applicability decided by".to_owned());
    }
    let now = format_instant(instant("as_of", as_of)?);
    if !unresolved.is_empty() {
        return Ok(RecordClock {
            schema: SCHEMA,
            incident,
            applicability_decided_by: decided_by,
            as_of: now,
            status: RecordStatus::Unresolved,
            unresolved,
            clock: None,
        });
    }
    let available_regimes =
        packs::records(pack_data).map_err(|detail| ClockError::PackUnavailable { detail })?;
    let Some(regime) = regime_value.filter(|value| {
        available_regimes
            .iter()
            .any(|item| item.regime.as_str() == value.as_str())
    }) else {
        return Ok(RecordClock {
            schema: SCHEMA,
            incident,
            applicability_decided_by: decided_by,
            as_of: now,
            status: RecordStatus::Unresolved,
            unresolved: vec!["Regime applicability decision".to_owned()],
            clock: None,
        });
    };
    let case = Case {
        case: incident.clone(),
        regime: regime.clone(),
        aware_at: aware_at
            .cloned()
            .ok_or_else(|| ClockError::PackUnavailable {
                detail: "aware-at was unresolved after the unresolved result check".to_owned(),
            })?,
        notification_sent_at: optional_field(&fields, "notification sent at"),
        fix_available_at: optional_field(&fields, "fix available at"),
        handled_at: optional_field(&fields, "handled at"),
        trust_service: fields
            .get("trust service")
            .is_some_and(|value| value.eq_ignore_ascii_case("true")),
        new_information_at: fields
            .get("new information at")
            .map_or_else(Vec::new, |value| {
                value
                    .split(',')
                    .map(|item| item.trim().to_owned())
                    .filter(|item| !item.is_empty())
                    .collect()
            }),
    };
    let clock = read_with_pack_files(&case, &notice_rows(record), as_of, modules_root, pack_data)?;
    Ok(RecordClock {
        schema: SCHEMA,
        incident,
        applicability_decided_by: decided_by,
        as_of: clock.as_of.clone(),
        status: RecordStatus::Resolved,
        unresolved,
        clock: Some(clock),
    })
}

fn frontmatter(record: &str) -> std::collections::BTreeMap<String, String> {
    let lines = record.lines().collect::<Vec<_>>();
    if lines.first().map(|line| line.trim()) != Some("---") {
        return std::collections::BTreeMap::new();
    }
    let Some(end) = lines.iter().skip(1).position(|line| line.trim() == "---") else {
        return std::collections::BTreeMap::new();
    };
    let yaml = lines[1..end + 1].join("\n");
    let Ok(values) =
        serde_yaml_ng::from_str::<std::collections::BTreeMap<String, serde_yaml_ng::Value>>(&yaml)
    else {
        return std::collections::BTreeMap::new();
    };
    values
        .into_iter()
        .filter_map(|(key, value)| value.as_str().map(|value| (key, value.to_owned())))
        .collect()
}

fn optional_field(
    fields: &std::collections::BTreeMap<String, String>,
    name: &str,
) -> Option<String> {
    fields
        .get(name)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("none"))
        .cloned()
}

fn reporting_fields(record: &str) -> std::collections::BTreeMap<String, String> {
    let mut in_section = false;
    let mut fence = None;
    let mut fields = std::collections::BTreeMap::new();
    let mut table_started = false;
    for line in record.lines() {
        let trimmed = line.trim();
        if fence_line(line, &mut fence) {
            continue;
        }
        if is_indented_code(line) {
            continue;
        }
        if trimmed.starts_with("## ") {
            if in_section {
                break;
            }
            in_section = trimmed.trim_start_matches('#').trim() == "Reporting clock";
            continue;
        }
        if !in_section || !trimmed.contains('|') {
            continue;
        }
        let cells = trimmed
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().trim_matches('`').trim())
            .collect::<Vec<_>>();
        if !table_started {
            if cells
                .first()
                .is_some_and(|cell| cell.eq_ignore_ascii_case("field"))
            {
                table_started = true;
            }
            continue;
        }
        if cells
            .iter()
            .all(|cell| cell.chars().all(|c| matches!(c, '-' | ':' | ' ')))
        {
            continue;
        }
        if let (Some(key), Some(value)) = (cells.first(), cells.get(1)) {
            fields.insert(key.to_ascii_lowercase(), (*value).to_owned());
        }
    }
    fields
}

fn fence_line(line: &str, fence: &mut Option<(char, usize)>) -> bool {
    let indentation = line
        .chars()
        .take_while(|character| *character == ' ')
        .count();
    if indentation > 3 || line.starts_with('\t') {
        return fence.is_some();
    }
    let line = line.trim_start_matches(' ');
    let Some(marker @ ('`' | '~')) = line.chars().next() else {
        return fence.is_some();
    };
    let run_length = line
        .chars()
        .take_while(|character| *character == marker)
        .count();
    if run_length < 3 {
        return fence.is_some();
    }
    let trailing = line.chars().skip(run_length).collect::<String>();
    match *fence {
        Some((opened_marker, opened_length)) => {
            if marker == opened_marker && run_length >= opened_length && trailing.trim().is_empty()
            {
                *fence = None;
            }
        }
        None => *fence = Some((marker, run_length)),
    }
    true
}

fn is_indented_code(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with("\t")
}

/// Notice rows sent at or after `at`, so an update counts only once its
/// information exists.
fn notices_after(notices: &[NoticeRow], at: PrimitiveDateTime) -> Vec<NoticeRow> {
    notices
        .iter()
        .filter(|row| parse_instant(&row.sent).is_some_and(|sent| sent >= at))
        .cloned()
        .collect()
}

fn stage(plan: Plan, notices: &[NoticeRow], now: PrimitiveDateTime) -> Stage {
    let sent = notices
        .iter()
        .filter(|row| row.stage == plan.label)
        .filter_map(|row| parse_instant(&row.sent).map(|at| (at, row.sent.clone())))
        .filter(|(sent, _)| *sent <= now)
        .min_by_key(|(at, _)| *at);
    let (due, waits_on) = match plan.due {
        Due::At(at) => (Some(at), None),
        Due::WaitsOn(reason) => (None, Some(reason.to_owned())),
        Due::None => (None, None),
    };
    let status = match (&sent, due, &waits_on) {
        (Some((at, _)), Some(due), _) if *at <= due => Status::SentOnTime,
        (Some(_), Some(_), _) => Status::SentLate,
        (Some(_), None, None) => Status::SentOnTime,
        (_, None, Some(_)) => Status::Waiting,
        (None, None, None) => Status::NoDeadline,
        (None, Some(due), _) if now > due => Status::Overdue,
        (None, Some(_), _) => Status::Due,
    };
    Stage {
        label: plan.label,
        pack_ref: plan.pack_ref,
        clause_id: plan.clause_id,
        basis: plan.basis,
        due: due.map(format_instant),
        waits_on,
        recipient: plan.recipient,
        contents: plan.contents,
        status,
        sent: sent.map(|(_, text)| text),
        minutes_left: due
            .filter(|_| matches!(status, Status::Due | Status::Overdue))
            .map(|due| (due - now).whole_minutes()),
    }
}

/// The rows of a record's `## Notices` table, read by the headings `Stage`,
/// `Recipient`, `Kind`, `Due`, `Sent` and `Reference` (spec-objects-operational
/// FR-007). Backticks around a cell are removed.
#[must_use]
#[implements("FR-262")]
pub fn notice_rows(record: &str) -> Vec<NoticeRow> {
    let mut in_section = false;
    let mut fence = None;
    let mut header: Option<Vec<String>> = None;
    let mut separator_seen = false;
    let mut rows = Vec::new();
    for line in record.lines() {
        let trimmed = line.trim();
        let was_fenced = fence.is_some();
        if fence_line(line, &mut fence) {
            if (separator_seen && !was_fenced) || (header.is_some() && !separator_seen) {
                break;
            }
            continue;
        }
        if is_indented_code(line) {
            if header.is_some() || separator_seen {
                break;
            }
            continue;
        }
        if trimmed.starts_with("## ") {
            if in_section {
                break;
            }
            in_section = trimmed.trim_start_matches('#').trim() == "Notices";
            continue;
        }
        if !in_section {
            continue;
        }
        if header.is_some() && !separator_seen && (trimmed.is_empty() || !trimmed.contains('|')) {
            break;
        }
        if separator_seen && (trimmed.is_empty() || !trimmed.contains('|')) {
            break;
        }
        if !trimmed.contains('|') {
            continue;
        }
        let cells = split_markdown_cells(trimmed);
        if header.is_none() {
            if ["Stage", "Recipient", "Kind", "Due", "Sent", "Reference"]
                .iter()
                .all(|name| cells.iter().any(|cell| cell.eq_ignore_ascii_case(name)))
            {
                header = Some(cells);
            }
            continue;
        }
        if !separator_seen {
            separator_seen = cells.len() == header.as_ref().map_or(0, |columns| columns.len())
                && cells.iter().all(|cell| {
                    let divider = cell.trim().trim_matches(':');
                    !divider.is_empty() && divider.chars().all(|character| character == '-')
                });
            if !separator_seen {
                break;
            }
            continue;
        }
        if cells
            .iter()
            .all(|cell| cell.chars().all(|c| matches!(c, '-' | ':' | ' ')))
        {
            continue;
        }
        if cells.len() != header.as_ref().map_or(0, |columns| columns.len()) {
            break;
        }
        rows.push(cells);
    }
    let Some(header) = header else {
        return Vec::new();
    };
    let column = |name: &str| {
        header
            .iter()
            .position(|cell| cell.eq_ignore_ascii_case(name))
    };
    let cell = |row: &[String], name: &str| {
        column(name)
            .and_then(|index| row.get(index))
            .cloned()
            .unwrap_or_default()
    };
    rows.iter()
        .map(|row| NoticeRow {
            stage: cell(row, "stage"),
            recipient: cell(row, "recipient"),
            kind: cell(row, "kind"),
            due: cell(row, "due"),
            sent: cell(row, "sent"),
            reference: cell(row, "reference"),
        })
        .collect()
}

fn split_markdown_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let mut characters = line.chars().peekable();
    if characters.peek() == Some(&'|') {
        characters.next();
    }
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut consecutive_backslashes = 0;
    let mut collected = characters.collect::<Vec<_>>();
    if collected.last() == Some(&'|') {
        let preceding_backslashes = collected
            .iter()
            .rev()
            .skip(1)
            .take_while(|character| **character == '\\')
            .count();
        if preceding_backslashes % 2 == 0 {
            collected.pop();
        }
    }
    for character in collected {
        if character == '|' && consecutive_backslashes % 2 == 0 {
            cells.push(cell.trim().trim_matches('`').trim().replace("\\|", "|"));
            cell.clear();
            consecutive_backslashes = 0;
            continue;
        }
        cell.push(character);
        if character == '\\' {
            consecutive_backslashes += 1;
        } else {
            consecutive_backslashes = 0;
        }
    }
    cells.push(cell.trim().trim_matches('`').trim().replace("\\|", "|"));
    cells
}

/// The clock as Markdown for a person, with the notice rows to add to the
/// incident record for reports not yet sent.
#[must_use]
#[implements("FR-262")]
pub fn render_markdown(clock: &Clock) -> String {
    let mut out = format!(
        "# Reporting clock for {}\n\nRead at {}. Aware at {}. This lists what the rule asks for; people decide whether it applies and file each report.\n\n",
        escape(&clock.case.case),
        escape(&clock.as_of),
        escape(&clock.case.aware_at)
    );
    for note in &clock.notes {
        let _ = writeln!(out, "Note: {}\n", escape(note));
    }
    let _ = writeln!(
        out,
        "| Report | Pack | Clause | Basis | Due | Status | Sent |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|");
    for stage in &clock.stages {
        let due = stage
            .due
            .clone()
            .or_else(|| stage.waits_on.as_ref().map(|w| format!("waits on {w}")))
            .unwrap_or_else(|| "no deadline".to_owned());
        let status = match (stage.status, stage.minutes_left) {
            (Status::Due, Some(minutes)) => format!("due in {}", span(minutes)),
            (Status::Overdue, Some(minutes)) => format!("overdue by {}", span(-minutes)),
            (status, _) => serde_json::to_value(status)
                .ok()
                .and_then(|value| value.as_str().map(|s| s.replace('_', " ")))
                .unwrap_or_default(),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} |",
            escape(&stage.label),
            escape(&stage.pack_ref),
            escape(&stage.clause_id),
            escape(&stage.basis),
            escape(&due),
            escape(&status),
            escape(stage.sent.as_deref().unwrap_or("-"))
        );
    }
    for stage in &clock.stages {
        let _ = writeln!(out, "\n## {}\n", escape(&stage.label));
        let _ = writeln!(out, "To: {}\n", escape(&stage.recipient));
        for line in &stage.contents {
            let _ = writeln!(out, "- {}", escape(line));
        }
    }
    let unsent = clock
        .stages
        .iter()
        .filter(|stage| matches!(stage.status, Status::Due | Status::Overdue))
        .collect::<Vec<_>>();
    if !unsent.is_empty() {
        let _ = writeln!(
            out,
            "\n## Notice rows to add to the incident record\n\nAdd the Sent time and Reference when each report is filed.\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|"
        );
        for stage in unsent {
            let _ = writeln!(
                out,
                "| {} | {} | regulator | {} |  |  |",
                escape(&stage.label),
                escape(&stage.recipient),
                escape(stage.due.as_deref().unwrap_or_default())
            );
        }
    }
    out
}

fn span(minutes: i64) -> String {
    let (hours, minutes) = (minutes / 60, minutes % 60);
    if hours >= 48 {
        format!("{} days {} h", hours / 24, hours % 24)
    } else {
        format!("{hours} h {minutes} min")
    }
}

/// One inline escape: control characters become spaces and Markdown
/// punctuation is backslash-escaped.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.push(' ');
        } else if matches!(
            c,
            '\\' | '|'
                | '`'
                | '<'
                | '>'
                | '['
                | ']'
                | '('
                | ')'
                | '!'
                | '*'
                | '_'
                | '~'
                | '#'
                | '&'
        ) {
            out.push('\\');
            out.push(c);
        } else {
            out.push(c);
        }
    }
    out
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
    use ix_trace_rs::trace;

    use super::{format_instant, notice_rows, one_month_after, parse_instant};

    #[test]
    #[trace("FR-262-AC-5")]
    fn clock_instants_parse_with_or_without_seconds() {
        let at = parse_instant("2026-01-14T15:12Z").unwrap();
        assert_eq!(format_instant(at), "2026-01-14T15:12:00Z");
        assert!(parse_instant("2026-01-14T15:12:07.250Z").is_some());
        assert!(parse_instant("2026-01-14T15:12:07.Z").is_none());
        assert!(parse_instant("2026-01-14T15:12:07.2xZ").is_none());
        assert!(parse_instant("2026-01-14T15:12:07.1234567890Z").is_none());
        assert!(parse_instant("2026-01-14 15:12Z").is_none());
        assert!(parse_instant("2026-02-30T00:00Z").is_none());
        assert!(parse_instant("2026-01-14T15:12+01:00").is_none());
    }

    #[test]
    #[trace("FR-262-AC-2")]
    fn clock_one_month_later_keeps_day_or_uses_month_end() {
        let at = |text: &str| parse_instant(text).unwrap();
        assert_eq!(
            format_instant(one_month_after(at("2026-01-31T10:00Z"))),
            "2026-02-28T10:00:00Z"
        );
        assert_eq!(
            format_instant(one_month_after(at("2026-12-15T10:00Z"))),
            "2027-01-15T10:00:00Z"
        );
    }

    #[test]
    #[trace("FR-262-AC-4")]
    fn clock_notice_rows_parse_after_prose_and_without_outer_borders() {
        let record = "# INC\n\n## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| CRA early warning | ENISA | regulator | 2026-12-02T09:00Z | 2026-12-01T20:00Z | SRP-1 |\n\n## Recovery\n";
        let rows = notice_rows(record);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].stage, "CRA early warning");
        assert_eq!(rows[0].recipient, "ENISA");
        assert_eq!(rows[0].sent, "2026-12-01T20:00Z");
        let prose_and_unbordered = "## Notices\n\nRecorded after filing:\n\nStage | Recipient | Kind | Due | Sent | Reference\n--- | --- | --- | --- | --- | ---\nCRA early warning | ENISA | regulator | 2026-12-02T09:00Z | 2026-12-01T20:00Z | SRP-1\n\n## Recovery\n";
        assert_eq!(notice_rows(prose_and_unbordered).len(), 1);
        let detached = "## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| CRA early warning | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1 |\n\nDetached | pipe | text | due | 2026-12-01T21:00Z | SRP-2 |\n";
        assert_eq!(notice_rows(detached).len(), 1);
        let non_table = "## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| CRA early warning | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1 |\nNotes follow\n| Detached | pipe | row | due | 2026-12-01T21:00Z | SRP-2 |\n";
        assert_eq!(notice_rows(non_table).len(), 1);
        let fenced_example = "## Notices\n\n```md\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| Fake | ENISA | regulator | due | 2026-12-01T20:00Z | EXAMPLE |\n```\n\nStage | Recipient | Kind | Due | Sent | Reference\n--- | --- | --- | --- | --- | ---\nReal | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1\n";
        assert_eq!(notice_rows(fenced_example)[0].stage, "Real");
        let same_char_minimum = "## Notices\n\n````md\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| Fake | ENISA | regulator | due | 2026-12-01T20:00Z | EXAMPLE |\n~~~\n```\n````\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| Real | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1 |\n";
        assert_eq!(notice_rows(same_char_minimum)[0].stage, "Real");
        let unmatched_fence = "## Notices\n\n```md\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| Fake | ENISA | regulator | due | 2026-12-01T20:00Z | EXAMPLE |\n";
        assert!(notice_rows(unmatched_fence).is_empty());
        let no_delimiter = "## Notices\n\nStage | Recipient | Kind | Due | Sent | Reference\nCRA early warning | ENISA | regulator | 2026-12-02T09:00Z | 2026-12-01T20:00Z | SRP-1\n";
        assert!(notice_rows(no_delimiter).is_empty());
        let separated_delimiter = "## Notices\n\nStage | Recipient | Kind | Due | Sent | Reference\n\nA note interrupted the table.\n--- | --- | --- | --- | --- | ---\nCRA early warning | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1\n";
        assert!(notice_rows(separated_delimiter).is_empty());
        let escaped_pipe = "## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|---|\n| CRA early warning | Coordinator CSIRT \\| ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1 |\n| CRA notification | Coordinator CSIRT | regulator | due | 2026-12-01T21:00Z | SRP-2 |\n";
        let escaped_rows = notice_rows(escaped_pipe);
        assert_eq!(escaped_rows.len(), 2);
        assert_eq!(escaped_rows[0].recipient, "Coordinator CSIRT | ENISA");
        let single_dash = "## Notices\n\n| Stage | Recipient | Kind | Due | Sent | Reference |\n| - | - | - | - | - | - |\n| Real | ENISA | regulator | due | 2026-12-01T20:00Z | SRP-1 |\n";
        assert_eq!(notice_rows(single_dash).len(), 1);
        let indented_code_table = "## Notices\n\n    | Stage | Recipient | Kind | Due | Sent | Reference |\n    |---|---|---|---|---|---|\n    | Fake | ENISA | regulator | due | 2026-12-01T20:00Z | EXAMPLE |\n";
        assert!(notice_rows(indented_code_table).is_empty());
        assert!(notice_rows("# INC\n").is_empty());
    }
}
