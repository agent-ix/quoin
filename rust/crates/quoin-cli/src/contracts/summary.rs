// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Render an FR-272 check summary from the typed report.

use std::collections::BTreeSet;
use std::fmt::Write;

use ix_trace_rs::implements;

use super::Report;
use super::inventory::{Format, Id};
use super::written;

const MAX_SUMMARY_BYTES: usize = 900 * 1024;

#[implements("FR-272-AC-1", "FR-272-AC-5", "FR-272-AC-8")]
pub(super) fn render(report: &Report<'_>) -> String {
    let mut output = format!(
        "# Contract and specification impact\n\nComparison: `{}` → `{}`\n\nAuthor: {}\n\nCoverage: {}\n",
        report.base_revision,
        report.head_revision,
        report.attribution.label(),
        if report.complete {
            "complete"
        } else {
            "incomplete"
        },
    );
    if !report.set_aside.is_empty() {
        let _ = writeln!(
            output,
            "\nChanged files set aside, of a kind that carries neither a contract nor a trace marker: {}",
            report.set_aside.len()
        );
    }
    let mut services = BTreeSet::new();
    output.push_str("\n## Contracts\n\n");
    for hit in &report.contracts {
        if let Some(service) = &hit.service {
            services.insert(text(service));
        }
        let _ = writeln!(
            output,
            "- {} · {} · {} · {}",
            hit.change.label(),
            text(&contract(&hit.id)),
            text(&hit.id.path),
            text(&hit.reason)
        );
        if output.len() > MAX_SUMMARY_BYTES {
            return truncated(output);
        }
    }
    for (kind, title) in [
        (written::Kind::Contract, "Written contracts"),
        (written::Kind::Requirement, "Requirements"),
        (written::Kind::Service, "Services"),
    ] {
        let _ = writeln!(output, "\n## {title}\n");
        if kind == written::Kind::Service {
            for service in &services {
                let _ = writeln!(output, "- {service}");
                if output.len() > MAX_SUMMARY_BYTES {
                    return truncated(output);
                }
            }
        }
        for hit in report.written.iter().filter(|hit| hit.kind == kind) {
            let _ = writeln!(
                output,
                "- {} · {} · {}",
                text(&hit.id),
                text(&hit.site.path),
                text(&hit.reason)
            );
            if output.len() > MAX_SUMMARY_BYTES {
                return truncated(output);
            }
        }
    }
    if !report.gaps.is_empty() {
        output.push_str("\n## Coverage gaps\n\n");
        for item in &report.gaps {
            let location = item.side.zip(item.revision.as_deref()).map_or_else(
                || "comparison".to_owned(),
                |(side, revision)| format!("{side:?} {revision}"),
            );
            let _ = writeln!(
                output,
                "- {} · {:?} · {} · {}",
                location,
                item.gap.code,
                text(&item.gap.path),
                text(&item.gap.detail)
            );
            if output.len() > MAX_SUMMARY_BYTES {
                return truncated(output);
            }
        }
    }
    output.trim_end().to_owned()
}

fn contract(id: &Id) -> String {
    if id.format == Format::OpenApi
        && let Some(path) = id
            .locator
            .strip_prefix("#/paths/")
            .or_else(|| id.locator.strip_prefix("#/webhooks/"))
        && let Some((route, method)) = path.split_once('/')
    {
        let route = route.replace("~1", "/").replace("~0", "~");
        let method = method
            .strip_prefix("additionalOperations/")
            .unwrap_or(method);
        return format!("{} {route}", method.to_ascii_uppercase());
    }
    id.locator.clone()
}

fn text(value: &str) -> String {
    let mut escaped = String::new();
    for character in value.chars().take(1024) {
        if character.is_control() {
            escaped.push(' ');
        } else if matches!(
            character,
            '&' | '<' | '>' | '@' | '[' | ']' | '|' | '`' | '*' | '_' | '\\' | '~'
        ) {
            let _ = write!(escaped, "&#{};", u32::from(character));
        } else {
            escaped.push(character);
        }
    }
    if value.chars().nth(1024).is_some() {
        escaped.push('…');
    }
    escaped
}

fn truncated(mut output: String) -> String {
    let boundary = output.floor_char_boundary(MAX_SUMMARY_BYTES);
    output.truncate(boundary);
    output.push_str("\n\nSummary truncated. Use the JSON report for all rows.");
    output
}
