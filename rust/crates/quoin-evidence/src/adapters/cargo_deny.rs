// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `cargo deny --format json check` → findings (FR-034).
//!
//! The output is JSON lines on stderr: one `diagnostic` object per problem the
//! run found, closed by a single `summary` object counting what each check
//! (`advisories`, `bans`, `licenses`, `sources`) reported. **The summary is the
//! proof the scan executed**, the same job the SARIF `run` envelope does and
//! `vulnerabilities.found` does for cargo-audit. A clean run is a summary with
//! zero diagnostics before it; a run that never completed has no summary and is
//! refused rather than read as clean. A summary counting more errors and
//! warnings than the diagnostics read is refused too: `--log-level off` prints
//! the summary alone, so the summary's presence is not enough.
//!
//! cargo-deny reports an advisory that `deny.toml` ignores as a note, and the
//! default log level prints no note. Only the note count of the summary shows
//! that something was left out, so it is compared with the notes read.
//!
//! cargo-deny reports no count of the rules it evaluated, so `rules_evaluated`
//! stays unset: the vacuity question cannot be asked, and the check stays
//! silent rather than guess (FR-034-AC-11).

use ix_trace_rs::implements;
use serde_json::Value;

use super::shape::{Members, no_repeated_member};
use super::{FindingResult, UNCLASSIFIED, UnrepresentedResult, lockfile};
use crate::error::EvidenceError;
use crate::types::Finding;

const DENY: Members<'static> = Members::of("cargo-deny");

/// Parse `cargo deny --format json check` output.
///
/// The `summary` must be the last non-empty line and appear once; it must name
/// at least one check, which is recorded as the `ruleset` so the evidence says
/// which checks ran. Its error and warning counts must be accounted for by the
/// diagnostics read: a run whose diagnostics were suppressed (`--log-level off`)
/// reports `"errors":1` beside no diagnostic, and reading that as clean would
/// turn a failed run into a discharge.
///
/// # Errors
///
/// Refuses a line that is not JSON, a diagnostic without `fields`, output
/// without exactly one trailing `summary`, a summary naming no check or with a
/// count that cannot be read, a summary counting more errors and warnings than
/// the diagnostics read, and a member of another type than the tool writes.
pub fn parse_cargo_deny(raw: &str) -> Result<FindingResult, EvidenceError> {
    read(raw).map(|(result, _)| result)
}

/// The scan, and whether the output leaves out notes of the `advisories` check.
#[implements("FR-034-AC-31", "FR-034-AC-39", "FR-034-AC-40", "FR-033-AC-45")]
fn read(raw: &str) -> Result<(FindingResult, bool), EvidenceError> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut unrepresented: Vec<UnrepresentedResult> = Vec::new();
    let mut counted_diagnostics: u64 = 0;
    let mut notes_read: u64 = 0;
    let mut summary: Option<Value> = None;
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        no_repeated_member(line, |message| {
            refuse(format!("line {}: {message}", index.saturating_add(1)))
        })?;
        let object: Value = serde_json::from_str(line).map_err(|error| {
            EvidenceError::adapter(
                "cargo-deny",
                format!("line {} is not JSON: {error}", index.saturating_add(1)),
            )
        })?;
        if summary.is_some() {
            return Err(refuse(
                "the `summary` object must be the last line and appear once",
            ));
        }
        let label = format!("line {}", index.saturating_add(1));
        let members = DENY.at(&label);
        match members.text(&object, "type")? {
            Some("summary") => summary = Some(object),
            Some("diagnostic") => {
                let fields = members
                    .object(&object, "fields")?
                    .ok_or_else(|| refuse(format!("{label} is a diagnostic without `fields`")))?;
                match members.text(fields, "fields.severity")? {
                    Some("error" | "warning") => {
                        counted_diagnostics = counted_diagnostics.saturating_add(1);
                    }
                    Some("note") => notes_read = notes_read.saturating_add(1),
                    _ => {}
                }
                findings.push(diagnostic_finding(members, fields)?);
            }
            other => {
                let field = |name: &str| object.get("fields")?.get(name)?.as_str();
                unrepresented.push(UnrepresentedResult {
                    symbol: "cargo-deny".to_owned(),
                    state: field("level").or(other).unwrap_or("unknown").to_owned(),
                    reason: field("message").unwrap_or(line.trim()).to_owned(),
                });
            }
        }
    }
    let Some(summary) = summary else {
        return Err(refuse(
            "no `summary` object — expected complete `cargo deny --format json check` output; a run that never finished proves no scan executed",
        ));
    };
    let counts = Counts::read(&summary)?;
    let reported = counts.reported;
    if reported > counted_diagnostics {
        return Err(refuse(format!(
            "the `summary` counts {reported} error and warning diagnostics but only {counted_diagnostics} were read — the run failed or its diagnostics were suppressed (`--log-level off`), so it is not a clean scan"
        )));
    }
    let hidden = counts.hidden_notes(notes_read);
    let hides_advisories = hidden.is_some() && counts.advisory_notes > 0;
    let result = FindingResult {
        findings,
        tool: Some("cargo-deny".to_owned()),
        evaluated: None,
        ruleset: Some(counts.checks.join(",")),
        rules_evaluated: None,
        unrepresented: (!unrepresented.is_empty()).then_some(unrepresented),
        notes: hidden.into_iter().collect(),
        security_test: None,
    };
    Ok((result, hides_advisories))
}

/// What the `summary` counts.
struct Counts {
    /// The checks that ran, in order of their names.
    checks: Vec<String>,
    /// The errors and warnings of all checks.
    reported: u64,
    /// The checks with notes, and their number.
    notes: Vec<(String, u64)>,
    /// The notes of the `advisories` check.
    advisory_notes: u64,
}

impl Counts {
    fn read(summary: &Value) -> Result<Self, EvidenceError> {
        let members = DENY.at("the `summary`");
        let fields = members.object(summary, "fields")?;
        let mut counts = Self {
            checks: Vec::new(),
            reported: 0,
            notes: Vec::new(),
            advisory_notes: 0,
        };
        for (name, stated) in fields.and_then(Value::as_object).into_iter().flatten() {
            for key in ["errors", "warnings"] {
                let path = format!("{name}.{key}");
                let count = members.count(stated, &path)?.ok_or_else(|| {
                    refuse(format!(
                        "the `summary` states no number of {key} for the check {name}"
                    ))
                })?;
                counts.reported = counts.reported.saturating_add(count);
            }
            if let Some(notes) = members
                .count(stated, &format!("{name}.notes"))?
                .filter(|notes| *notes > 0)
            {
                counts.notes.push((name.clone(), notes));
                if name == "advisories" {
                    counts.advisory_notes = notes;
                }
            }
            counts.checks.push(name.clone());
        }
        if counts.checks.is_empty() {
            return Err(refuse(
                "the `summary` names no check — it proves nothing was evaluated",
            ));
        }
        counts.checks.sort_unstable();
        counts.notes.sort_unstable();
        Ok(counts)
    }

    /// The note of the record about the notes that the summary counts and the
    /// output does not show. The log level holds for all checks alike.
    #[implements("FR-034-AC-40")]
    fn hidden_notes(&self, read: u64) -> Option<String> {
        let counted = self
            .notes
            .iter()
            .fold(0_u64, |total, (_, notes)| total.saturating_add(*notes));
        if counted <= read {
            return None;
        }
        let stated: Vec<String> = self
            .notes
            .iter()
            .map(|(check, notes)| format!("{check} {notes}"))
            .collect();
        let ignored = if self.advisory_notes > 0 {
            "; a note of `advisories` can be an advisory that deny.toml ignores"
        } else {
            ""
        };
        Some(format!(
            "the summary counts notes that the output does not show ({}){ignored}; `--log-level info` shows them",
            stated.join(", ")
        ))
    }
}

/// [`parse_cargo_deny`] with the `Cargo.lock` that the run read, which gives the
/// packages it covered.
///
/// # Errors
///
/// As [`parse_cargo_deny`], and refuses a file that is no known `Cargo.lock`.
#[implements("FR-034-AC-36", "FR-034-AC-37", "FR-034-AC-40")]
pub(super) fn cargo_deny_scan(
    raw: &str,
    lockfile: Option<&str>,
) -> Result<FindingResult, EvidenceError> {
    let (mut result, hides_advisories) = read(raw)?;
    let advisories = result
        .ruleset
        .as_deref()
        .is_some_and(|checks| checks.split(',').any(|check| check == "advisories"));
    let withheld = if !advisories {
        Some("the run did not include the `advisories` check")
    } else if hides_advisories {
        Some("the output leaves out notes of the `advisories` check")
    } else {
        None
    };
    lockfile::cover("cargo-deny", &mut result, lockfile, None, withheld)?;
    if result.evaluated.is_some() {
        result.notes.push(
            "cargo-deny does not report what its configuration left out: packages ([graph] targets, exclusions, features) and advisories ([advisories] `unmaintained` and `unsound`; without a setting, `unsound` covers only packages on which the workspace depends directly); the list of covered packages holds for a run without such a limit".to_owned(),
        );
    }
    Ok(result)
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("cargo-deny", message)
}

/// One diagnostic as a finding. An advisory is identified by its RUSTSEC id,
/// anything else by the check's own `code`, and a diagnostic with neither is
/// kept as `unclassified` rather than dropped. The severity is the tool's word,
/// never normalized (FR-034-CON-2).
fn diagnostic_finding(members: Members<'_>, fields: &Value) -> Result<Finding, EvidenceError> {
    let code = members.name(fields, "fields.code")?;
    let advisory = match members.object(fields, "fields.advisory")? {
        Some(advisory) => members.name(advisory, "fields.advisory.id")?,
        None => None,
    };
    let mut finding = Finding::new(advisory.or(code).unwrap_or(UNCLASSIFIED));
    finding.severity = members
        .text(fields, "fields.severity")?
        .map(ToOwned::to_owned);
    finding.message = members
        .text(fields, "fields.message")?
        .map(ToOwned::to_owned);
    let graph = members
        .objects(fields, "fields.graphs")?
        .unwrap_or_default()
        .first();
    if let Some(graph) = graph
        && let Some(krate) = members.object(graph, "fields.graphs[0].Krate")?
    {
        let version = members.text(krate, "fields.graphs[0].Krate.version")?;
        finding.path =
            members
                .text(krate, "fields.graphs[0].Krate.name")?
                .map(|name| match version {
                    Some(version) => format!("{name}@{version}"),
                    None => name.to_owned(),
                });
    }
    Ok(finding)
}
