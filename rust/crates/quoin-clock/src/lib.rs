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

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use time::{Date, Month, PrimitiveDateTime, Time};

/// The result schema and its major version.
pub const SCHEMA: &str = "quoin.reporting-clock/v1";

/// The date from which CRA Article 14 reporting applies, as the Commission's
/// and ENISA's pages state it (2026-09-11).
pub const CRA_REPORTING_FROM: &str = "2026-09-11T00:00:00Z";

/// The rule and the kind of event a case is reported under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Regime {
    /// CRA Article 14(1)-(2): an actively exploited vulnerability.
    CraExploitedVulnerability,
    /// CRA Article 14(3)-(4): a severe incident affecting a product's security.
    CraSevereIncident,
    /// NIS2 Article 23: a significant incident.
    Nis2SignificantIncident,
    /// CIP-008-6 R4: a Reportable Cyber Security Incident.
    Cip008Reportable,
    /// CIP-008-6 R4: a Cyber Security Incident that was an attempt to
    /// compromise an applicable system.
    Cip008Attempt,
}

/// What the person states about the case. Every instant is
/// `YYYY-MM-DDTHH:MM[:SS]Z`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// The incident or vulnerability record id the case is about.
    pub case: String,
    /// The rule.
    pub regime: Regime,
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
    /// Recipient cell contains this label.
    pub label: String,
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
}

impl ClockError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadInstant { .. } => "clock.bad_instant",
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
        Some(seconds) => seconds.split('.').next()?.parse::<u8>().ok()?,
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

const CRA_RECIPIENT: &str = "The coordinator CSIRT and ENISA at the same time, through ENISA's single reporting platform (CRA Art 14(1), (3), (7), Art 16)";
const NIS2_RECIPIENT: &str =
    "The national CSIRT or, where applicable, the competent authority (NIS2 Art 23(1))";
const CIP_RECIPIENT: &str = "E-ISAC and, for entities under US jurisdiction, CISA (named NCCIC in the standard) (CIP-008-6 R4)";

struct Plan {
    label: &'static str,
    basis: &'static str,
    recipient: &'static str,
    contents: &'static [&'static str],
    due: Due,
}

enum Due {
    At(PrimitiveDateTime),
    WaitsOn(&'static str),
    None,
}

fn plans(case: &Case, aware: PrimitiveDateTime) -> Result<Vec<Plan>, ClockError> {
    let sent = optional("notification_sent_at", case.notification_sent_at.as_ref())?;
    let fix = optional("fix_available_at", case.fix_available_at.as_ref())?;
    let handled = optional("handled_at", case.handled_at.as_ref())?;
    let after_notification = |label: &'static str| {
        sent.map_or(Due::WaitsOn(label), |sent| Due::At(one_month_after(sent)))
    };
    Ok(match case.regime {
        Regime::CraExploitedVulnerability => vec![
            Plan {
                label: "CRA early warning",
                basis: "CRA Art 14(2)(a)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "Where applicable, the Member States where the manufacturer knows the product is available",
                ],
                due: Due::At(hours(aware, 24)),
            },
            Plan {
                label: "CRA notification",
                basis: "CRA Art 14(2)(b)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "General information about the product",
                    "The general nature of the exploit and of the vulnerability",
                    "Corrective or mitigating measures taken, and those users can take",
                    "Where applicable, how sensitive the manufacturer considers the information",
                ],
                due: Due::At(hours(aware, 72)),
            },
            Plan {
                label: "CRA final report",
                basis: "CRA Art 14(2)(c)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "A description of the vulnerability, with its severity and impact",
                    "Where available, information on any malicious actor exploiting it",
                    "Details of the security update or other corrective measures made available",
                ],
                due: fix.map_or(
                    Due::WaitsOn("the time a corrective or mitigating measure is available"),
                    |fix| Due::At(days(fix, 14)),
                ),
            },
            cra_user_notice(),
        ],
        Regime::CraSevereIncident => vec![
            Plan {
                label: "CRA early warning",
                basis: "CRA Art 14(4)(a)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "At least whether the incident is suspected to be caused by unlawful or malicious acts",
                    "Where applicable, the Member States where the product is known to be available",
                ],
                due: Due::At(hours(aware, 24)),
            },
            Plan {
                label: "CRA notification",
                basis: "CRA Art 14(4)(b)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "General information on the nature of the incident",
                    "An initial assessment of the incident",
                    "Corrective or mitigating measures taken, and those users can take",
                    "Where applicable, how sensitive the manufacturer considers the information",
                ],
                due: Due::At(hours(aware, 72)),
            },
            Plan {
                label: "CRA final report",
                basis: "CRA Art 14(4)(c)",
                recipient: CRA_RECIPIENT,
                contents: &[
                    "A detailed description of the incident, with its severity and impact",
                    "The type of threat or root cause likely to have triggered it",
                    "Applied and ongoing mitigation measures",
                ],
                due: after_notification("the time the notification is sent"),
            },
            cra_user_notice(),
        ],
        Regime::Nis2SignificantIncident => {
            let mut stages = vec![
                Plan {
                    label: "NIS2 early warning",
                    basis: "NIS2 Art 23(4)(a)",
                    recipient: NIS2_RECIPIENT,
                    contents: &[
                        "Whether the incident is suspected to be caused by unlawful or malicious acts",
                        "Whether it could have a cross-border impact",
                    ],
                    due: Due::At(hours(aware, 24)),
                },
                Plan {
                    label: "NIS2 notification",
                    basis: "NIS2 Art 23(4)(b)",
                    recipient: NIS2_RECIPIENT,
                    contents: &[
                        "An update of the early warning",
                        "An initial assessment, with severity and impact",
                        "Indicators of compromise, where available",
                    ],
                    due: Due::At(hours(aware, if case.trust_service { 24 } else { 72 })),
                },
                Plan {
                    label: "NIS2 intermediate report",
                    basis: "NIS2 Art 23(4)(c)",
                    recipient: NIS2_RECIPIENT,
                    contents: &["Relevant status updates, when the CSIRT or authority asks"],
                    due: Due::None,
                },
                Plan {
                    label: "NIS2 final report",
                    basis: "NIS2 Art 23(4)(d)",
                    recipient: NIS2_RECIPIENT,
                    contents: &[
                        "A detailed description of the incident, with severity and impact",
                        "The type of threat or root cause likely to have triggered it",
                        "Applied and ongoing mitigation measures",
                        "Where applicable, the cross-border impact",
                    ],
                    due: after_notification("the time the notification is sent"),
                },
            ];
            if let Some(handled) = handled {
                stages.push(Plan {
                    label: "NIS2 final report after handling",
                    basis: "NIS2 Art 23(4)(e)",
                    recipient: NIS2_RECIPIENT,
                    contents: &[
                        "The final report, when the incident was still ongoing when it first fell due; a progress report is due at that first date",
                    ],
                    due: Due::At(one_month_after(handled)),
                });
            }
            stages
        }
        Regime::Cip008Reportable => vec![Plan {
            label: "CIP-008 initial notification",
            basis: "CIP-008-6 R4 Part 4.2",
            recipient: CIP_RECIPIENT,
            contents: CIP_CONTENTS,
            due: Due::At(hours(aware, 1)),
        }],
        Regime::Cip008Attempt => vec![Plan {
            label: "CIP-008 initial notification",
            basis: "CIP-008-6 R4 Part 4.2",
            recipient: CIP_RECIPIENT,
            contents: CIP_CONTENTS,
            due: Due::At(end_of_next_day(aware)),
        }],
    })
}

const CIP_CONTENTS: &[&str] = &[
    "Functional impact, to the extent known",
    "Attack vector used, to the extent known",
    "Level of intrusion achieved or attempted, to the extent known",
];

fn cra_user_notice() -> Plan {
    Plan {
        label: "CRA user notice",
        basis: "CRA Art 14(8)",
        recipient: "The impacted users and, where appropriate, all users; machine-readable where appropriate",
        contents: &[
            "The vulnerability or incident",
            "Risk-mitigation and corrective measures users can deploy",
        ],
        due: Due::None,
    }
}

/// Read the clock for a case at `as_of`, against the notice rows of its
/// incident record.
///
/// # Errors
///
/// [`ClockError::BadInstant`] when `as_of` or a case instant is malformed.
#[implements("FR-262")]
pub fn read(case: &Case, notices: &[NoticeRow], as_of: &str) -> Result<Clock, ClockError> {
    let now = instant("as_of", as_of)?;
    let aware = instant("aware_at", &case.aware_at)?;
    let mut stages = Vec::new();
    for plan in plans(case, aware)? {
        stages.push(stage(plan, notices, now));
    }
    if matches!(
        case.regime,
        Regime::Cip008Reportable | Regime::Cip008Attempt
    ) {
        for (index, at) in case.new_information_at.iter().enumerate() {
            let determined = instant(&format!("new_information_at[{index}]"), at)?;
            stages.push(stage(
                Plan {
                    label: "CIP-008 update",
                    basis: "CIP-008-6 R4 Part 4.3",
                    recipient: CIP_RECIPIENT,
                    contents: CIP_CONTENTS,
                    due: Due::At(days(determined, 7)),
                },
                &notices_after(notices, determined),
                now,
            ));
        }
    }
    let mut notes = Vec::new();
    if matches!(
        case.regime,
        Regime::CraExploitedVulnerability | Regime::CraSevereIncident
    ) && parse_instant(CRA_REPORTING_FROM).is_some_and(|from| aware < from)
    {
        notes.push(format!(
            "aware_at is before {CRA_REPORTING_FROM}, the date the Commission and ENISA give for CRA Article 14 reporting to apply"
        ));
    }
    if case.regime == Regime::Cip008Attempt {
        notes.push(
            "The end of the next calendar day is computed in UTC; the entity's own time zone may move it".to_owned(),
        );
    }
    Ok(Clock {
        schema: SCHEMA,
        case: case.clone(),
        as_of: format_instant(now),
        stages,
        notes,
    })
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
        .filter(|row| row.recipient.contains(plan.label))
        .filter_map(|row| parse_instant(&row.sent).map(|at| (at, row.sent.clone())))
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
        label: plan.label.to_owned(),
        basis: plan.basis.to_owned(),
        due: due.map(format_instant),
        waits_on,
        recipient: plan.recipient.to_owned(),
        contents: plan
            .contents
            .iter()
            .map(|line| (*line).to_owned())
            .collect(),
        status,
        sent: sent.map(|(_, text)| text),
        minutes_left: due
            .filter(|_| matches!(status, Status::Due | Status::Overdue))
            .map(|due| (due - now).whole_minutes()),
    }
}

/// The rows of a record's `## Notices` table, read by the headings
/// `Recipient`, `Kind`, `Due`, `Sent` and `Reference` (spec-objects-operational
/// FR-007). Backticks around a cell are removed.
#[must_use]
#[implements("FR-262")]
pub fn notice_rows(record: &str) -> Vec<NoticeRow> {
    let mut lines = record.lines().skip_while(|line| {
        let trimmed = line.trim();
        !(trimmed.starts_with("## ") && trimmed.trim_start_matches('#').trim() == "Notices")
    });
    if lines.next().is_none() {
        return Vec::new();
    }
    let table = lines
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| line.trim_start().starts_with('|'))
        .map(|line| {
            let inner = line.trim();
            let inner = inner.strip_prefix('|').unwrap_or(inner);
            let inner = inner.strip_suffix('|').unwrap_or(inner);
            inner
                .split('|')
                .map(|cell| cell.trim().trim_matches('`').trim().to_owned())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let Some(header) = table.first() else {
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
    table
        .iter()
        .skip(1)
        .filter(|row| {
            !row.iter()
                .all(|cell| !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':')))
        })
        .map(|row| NoticeRow {
            recipient: cell(row, "recipient"),
            kind: cell(row, "kind"),
            due: cell(row, "due"),
            sent: cell(row, "sent"),
            reference: cell(row, "reference"),
        })
        .collect()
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
    let _ = writeln!(out, "| Report | Basis | Due | Status | Sent |");
    let _ = writeln!(out, "|---|---|---|---|---|");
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
            "| {} | {} | {} | {} | {} |",
            escape(&stage.label),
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
            "\n## Notice rows to add to the incident record\n\nAdd the Sent time and Reference when each report is filed.\n\n| Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|"
        );
        for stage in unsent {
            let _ = writeln!(
                out,
                "| {} | regulator | {} |  |  |",
                escape(&stage.label),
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
    fn instants_parse_with_or_without_seconds() {
        let at = parse_instant("2026-01-14T15:12Z").unwrap();
        assert_eq!(format_instant(at), "2026-01-14T15:12:00Z");
        assert!(parse_instant("2026-01-14T15:12:07.250Z").is_some());
        assert!(parse_instant("2026-01-14 15:12Z").is_none());
        assert!(parse_instant("2026-02-30T00:00Z").is_none());
        assert!(parse_instant("2026-01-14T15:12+01:00").is_none());
    }

    #[test]
    #[trace("FR-262-AC-2")]
    fn one_month_later_keeps_the_day_or_takes_the_last_day() {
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
    fn notice_rows_are_read_by_heading() {
        let record = "# INC\n\n## Notices\n\n| Recipient | Kind | Due | Sent | Reference |\n|---|---|---|---|---|\n| CRA early warning to ENISA | regulator | 2026-12-02T09:00Z | 2026-12-01T20:00Z | SRP-1 |\n\n## Recovery\n";
        let rows = notice_rows(record);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].recipient, "CRA early warning to ENISA");
        assert_eq!(rows[0].sent, "2026-12-01T20:00Z");
        assert!(notice_rows("# INC\n").is_empty());
    }
}
