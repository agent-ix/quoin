// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The report as Markdown for a person.

use std::fmt::Write as _;

use ix_trace_rs::implements;
use quoin_quire::paths::ReportStatus;
use serde::Serialize;

use super::log::RowNumbers;
use super::report::{ComparisonReport, Entry, List};
use crate::effective_access::Decision;

impl List {
    const fn title(self) -> &'static str {
        match self {
            Self::AllowedAndDone => "Allowed and done",
            Self::DoneWithoutPermission => "Done without permission",
            Self::SentToUnexpectedPlace => "Sent to an unexpected place",
            Self::DeniedButDone => "Denied but done",
            Self::DeniedNotReportedDone => "Denied, no execution reported",
            Self::Undecided => "Undecided",
        }
    }
}

impl ComparisonReport {
    /// Write the report as Markdown tables.
    #[must_use]
    #[implements("FR-293-AC-9", "FR-293-AC-14")]
    pub fn to_markdown(&self) -> String {
        let mut text = String::new();
        let status = match self.status {
            ReportStatus::Complete => "complete",
            ReportStatus::Partial => {
                "partial. Something below is undecided, not covered or damaged"
            }
        };
        let (start, end) = (self.window.start.as_str(), self.window.end.as_str());
        let scope = code(&self.scope);
        let _ = write!(
            text,
            "## Reported actions beside approved access\n\nTenant {scope}, from {start} to {end}.\nStatus: {status}.\n",
        );
        for list in List::ALL {
            let _ = write!(text, "\n### {}\n\n", list.title());
            let rows: Vec<_> = self.in_list(list).map(|entry| cells(entry, list)).collect();
            let heading = if list == List::Undecided {
                "Reason"
            } else {
                "Approved access"
            };
            table(
                &mut text,
                [
                    "Time",
                    "Source and rows",
                    "Actor",
                    "Action",
                    "Item",
                    "Destination",
                    heading,
                ],
                &rows,
                "None in the supplied rows.",
            );
        }
        self.covered(&mut text);
        self.read_logs(&mut text);
        self.snapshots(&mut text);
        text.push_str("\n### What this does not show\n\n");
        for RowNumbers {
            source,
            first,
            last,
        } in &self.row_numbers
        {
            let source = code(source);
            let _ = writeln!(
                text,
                "- The numbers of {source} go from {first} to {last}. Rows before the first and after the last can be missing without a hole."
            );
        }
        for sentence in &self.not_established {
            let _ = writeln!(text, "- {sentence}");
        }
        text.truncate(text.trim_end().len());
        text
    }

    fn covered(&self, text: &mut String) {
        text.push_str("\n### Covered time\n\n");
        let rows: Vec<_> = (self.coverage.iter())
            .flat_map(|item| {
                item.periods.iter().map(move |period| {
                    [
                        code(&item.source),
                        code(&item.item),
                        period.start.clone(),
                        period.end.clone(),
                        code(period.state.as_str()),
                    ]
                })
            })
            .collect();
        table(text, ["Source", "Item", "From", "To", "State"], &rows, "");
    }

    fn read_logs(&self, text: &mut String) {
        text.push_str("\n### Logs\n\n");
        let rows: Vec<_> = (self.logs.iter())
            .map(|log| {
                [
                    code(&log.source),
                    code(&log.log),
                    log.export_id.as_deref().map_or_else(unknown, code),
                    log.exported_at.clone().unwrap_or_else(unknown),
                    log.rows.to_string(),
                ]
            })
            .collect();
        table(
            text,
            ["Source", "Log", "Export", "Exported at", "Rows"],
            &rows,
            "No log was supplied.",
        );

        text.push_str("\n### Problems in the logs\n\n");
        let rows: Vec<_> = (self.problems.iter())
            .map(|found| {
                [
                    code(&found.log),
                    found.line.map_or_default(|line| line.to_string()),
                    match found.missing {
                        Some(numbers) if numbers.first == numbers.last => {
                            format!("{}: {}", code(found.problem.as_str()), numbers.first)
                        }
                        Some(numbers) => {
                            let (first, last) = (numbers.first, numbers.last);
                            format!("{}: {first} to {last}", code(found.problem.as_str()))
                        }
                        None => code(found.problem.as_str()),
                    },
                ]
            })
            .collect();
        table(text, ["Log", "Line", "Problem"], &rows, "None found.");

        text.push_str("\n### Rows outside the window\n\n");
        let rows: Vec<_> = (self.outside_window.iter())
            .map(|row| {
                [
                    code(&row.source),
                    code(&row.id),
                    row.event.as_str().to_owned(),
                    row.time.as_deref().map_or_default(plain),
                ]
            })
            .collect();
        table(
            text,
            ["Source", "Row", "Event", "Time"],
            &rows,
            "None in the supplied rows.",
        );
    }

    fn snapshots(&self, text: &mut String) {
        text.push_str("\n### Approved snapshots\n\n");
        let rows: Vec<_> = (self.approved.iter())
            .flat_map(|approved| {
                approved.members.iter().map(move |member| {
                    [
                        approved.in_force.start.to_string(),
                        approved.in_force.end.to_string(),
                        code(&member.repo),
                        code(&member.revision),
                        code(member.coverage.as_str()),
                    ]
                })
            })
            .collect();
        let columns = ["In force from", "To", "Repository", "Revision", "Coverage"];
        table(text, columns, &rows, "");
        self.conditions(text);
        self.gaps(text);
    }

    /// What the caller said about the conditions of grants, if anything.
    #[implements("FR-293-AC-15")]
    fn conditions(&self, text: &mut String) {
        let rows: Vec<_> = (self.approved.iter())
            .flat_map(|approved| {
                approved.conditions.iter().map(move |input| {
                    let answer = if input.satisfied { "yes" } else { "no" };
                    [
                        approved.in_force.start.to_string(),
                        approved.in_force.end.to_string(),
                        code(input.grant.as_str()),
                        code(&input.condition),
                        answer.to_owned(),
                    ]
                })
            })
            .collect();
        if !rows.is_empty() {
            text.push_str("\n### Conditions that Quoin did not check\n\n");
            let columns = [
                "In force from",
                "To",
                "Grant",
                "Condition",
                "Held, as stated",
            ];
            table(text, columns, &rows, "");
        }
    }

    /// What the queries missed in the approved records, if anything.
    #[implements("FR-293-AC-7")]
    fn gaps(&self, text: &mut String) {
        let rows: Vec<_> = (self.approved.iter())
            .flat_map(|approved| {
                let from = approved.in_force.start.to_string();
                let sources = approved.gaps.iter().map(|gap| {
                    let place = [&gap.repo, &gap.reference].into_iter().flatten();
                    let place: Vec<_> = place.map(|part| code(part)).collect();
                    (gap.code.as_str().to_owned(), place.join(" "))
                });
                let flows = (approved.flow_gaps.iter())
                    .map(|gap| (token(&gap.code), code(gap.address.as_str())));
                let limits = (approved.truncation.iter())
                    .map(|limit| (limit.as_str().to_owned(), String::new()));
                sources
                    .chain(flows)
                    .chain(limits)
                    .map(move |(gap, place)| [from.clone(), code(&gap), place])
                    .collect::<Vec<_>>()
            })
            .collect();
        if !rows.is_empty() {
            text.push_str("\n### Gaps in the approved snapshots\n\n");
            table(text, ["In force from", "Gap", "Where"], &rows, "");
        }
    }
}

fn cells(entry: &Entry, list: List) -> [String; 7] {
    let word = |word: &Option<String>| word.as_deref().map_or_else(String::new, code);
    let judged = entry.rows.first();
    let source = judged.map_or_else(String::new, |row| code(&row.source));
    let time = judged.and_then(|row| row.time.as_deref().map(plain));
    let rows: Vec<_> = (entry.rows.iter())
        .map(|row| {
            let said = format!("{} {}", code(&row.id), row.event.as_str());
            match &row.destination {
                // The column shows the destination of the entry.
                Some(place) if entry.destination.as_ref() != Some(place) => {
                    format!("{said} to {}", code(place))
                }
                Some(_) | None => said,
            }
        })
        .collect();
    let remark = if list == List::Undecided {
        let reasons: Vec<_> = entry
            .reasons
            .iter()
            .map(|reason| code(reason.as_str()))
            .collect();
        reasons.join(", ")
    } else {
        access(entry)
    };
    [
        time.unwrap_or_default(),
        format!("{source}: {}", rows.join(", ")),
        word(&entry.actor),
        word(&entry.action),
        word(&entry.item),
        word(&entry.destination),
        remark,
    ]
}

fn access(entry: &Entry) -> String {
    let decision = match entry.access {
        Decision::Allow => "allowed",
        Decision::Deny if entry.grants.is_empty() => return "no grant".to_owned(),
        Decision::Deny => "denied",
        Decision::Unknown => return "unknown".to_owned(),
    };
    let grants: Vec<_> = entry
        .grants
        .iter()
        .map(|grant| {
            let name = code(grant.as_str());
            if entry.conditional_grants.contains(grant) {
                format!("{name} on a stated condition")
            } else {
                name
            }
        })
        .collect();
    format!("{decision} by {}", grants.join(", "))
}

fn unknown() -> String {
    "unknown".to_owned()
}

/// The serialized name of a code without a spelling of its own.
fn token(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// A time that is no RFC 3339 time is a word like any other.
fn plain(time: &str) -> String {
    if quoin_evidence::monitoring::Moment::parse(time).is_some() {
        time.to_owned()
    } else {
        code(time)
    }
}

fn table<const N: usize>(text: &mut String, columns: [&str; N], rows: &[[String; N]], none: &str) {
    if rows.is_empty() {
        let _ = writeln!(text, "{none}");
        return;
    }
    let _ = writeln!(text, "| {} |", columns.join(" | "));
    let _ = writeln!(text, "|{}", " --- |".repeat(N));
    for row in rows {
        let _ = writeln!(text, "| {} |", row.join(" | "));
    }
}

/// A word of the request or of a log as a code span that cannot end early or
/// start another cell.
fn code(word: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for character in word.chars() {
        run = if character == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    let pad = if longest > 0 { " " } else { "" };
    let word = word
        .replace(char::is_control, "\u{fffd}")
        .replace('|', "\\|");
    format!("{fence}{pad}{word}{pad}{fence}")
}
