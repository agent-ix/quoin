// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `cargo clippy --message-format=json` → findings (FR-310).
//!
//! Clippy writes no SARIF. Cargo prints one JSON object per line: a
//! `compiler-message` per diagnostic, a `compiler-artifact` per crate it
//! finished, and one trailing `build-finished`. **`build-finished` with
//! `success: true` is the proof that the run reached every crate.** A lint at
//! level `deny` makes its crate fail, and Cargo then never checks the crates
//! that need it, so such a run is refused and its findings with it.
//!
//! `cargo check` writes the same lines, and nothing says which lints were on.
//! `rules_evaluated` stays unset and a note says both.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde_json::Value;

use super::shape::{Members, no_repeated_member};
use super::{FindingResult, UNCLASSIFIED, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::Finding;

const CLIPPY: Members<'static> = Members::of("cargo-clippy");

/// Parse the standard output of `cargo clippy --message-format=json`.
///
/// The `ruleset` names the local packages that Cargo finished.
///
/// # Errors
///
/// Refuses a line that is not JSON, output without exactly one trailing
/// `build-finished`, a run that did not succeed, a run that finished no local
/// package, and a member of another type than Cargo writes.
#[implements("FR-310-AC-1", "FR-310-AC-2")]
pub fn parse_cargo_clippy(raw: &str) -> Result<FindingResult, EvidenceError> {
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();
    let mut unrepresented = Vec::new();
    let mut packages = BTreeSet::new();
    let mut success = None;
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let label = format!("line {}", index.saturating_add(1));
        let members = CLIPPY.at(&label);
        no_repeated_member(line, |message| members.refuse(&message))?;
        let object: Value = serde_json::from_str(line)
            .map_err(|error| members.refuse(&format!("not JSON: {error}")))?;
        if success.is_some() {
            return Err(members.refuse("`build-finished` must be the last line and appear once"));
        }
        match members.text(&object, "reason")? {
            Some("build-finished") => {
                let stated = members.flag(&object, "success")?;
                success = Some(stated.ok_or_else(|| {
                    members.refuse("`build-finished` does not say whether the run succeeded")
                })?);
            }
            Some("compiler-artifact") => {
                packages.extend(members.text(&object, "package_id")?.and_then(local_package));
            }
            Some("compiler-message") => {
                let message = members
                    .object(&object, "message")?
                    .ok_or_else(|| members.refuse("a `compiler-message` without `message`"))?;
                match diagnostic(members, message)? {
                    // Cargo repeats a diagnostic for each target of the crate.
                    Read::Finding(finding, at) => {
                        let key = (finding.rule_id.clone(), finding.path.clone(), at);
                        if seen.insert((key, finding.message.clone())) {
                            findings.push(finding);
                        }
                    }
                    Read::Beside(said) => unrepresented.push(said),
                }
            }
            Some(_) => {}
            None => return Err(members.refuse("no `reason`; this is no output of Cargo")),
        }
    }
    match success {
        Some(true) => {}
        Some(false) => {
            return Err(CLIPPY.refuse(
                "the run failed, so it did not reach the crates that need the failed one; run it again without `-D warnings`, with `-- --cap-lints warn`",
            ));
        }
        None => {
            return Err(CLIPPY.refuse("no `build-finished` line: nothing shows that the run ended"));
        }
    }
    if packages.is_empty() {
        return Err(CLIPPY.refuse("the run finished no local package, so it checked nothing"));
    }
    let packages: Vec<String> = packages.into_iter().collect();
    Ok(FindingResult {
        findings,
        ruleset: Some(format!("packages {}", packages.join(", "))),
        unrepresented: Some(unrepresented).filter(|said| !said.is_empty()),
        notes: vec![
            "the output does not say which lints were on, nor that clippy and not `cargo check` wrote it".to_owned(),
        ],
        ..FindingResult::default()
    })
}

/// What one diagnostic is.
enum Read {
    /// A problem at a place, and the byte at which its first span starts.
    Finding(Finding, Option<u64>),
    /// A statement about the run, such as `2 warnings emitted`.
    Beside(UnrepresentedResult),
}

fn diagnostic(members: Members<'_>, message: &Value) -> Result<Read, EvidenceError> {
    let level = members.text(message, "message.level")?;
    let text = members.text(message, "message.message")?;
    let code = match members.object(message, "message.code")? {
        Some(code) => members.name(code, "message.code.code")?,
        None => None,
    };
    let spans = members
        .objects(message, "message.spans")?
        .unwrap_or_default();
    let mut primary = spans.first();
    for span in spans {
        if members.flag(span, "message.spans[].is_primary")? == Some(true) {
            primary = Some(span);
            break;
        }
    }
    if code.is_none() && primary.is_none() {
        return Ok(Read::Beside(UnrepresentedResult {
            symbol: "cargo-clippy".to_owned(),
            state: level.unwrap_or("unknown").to_owned(),
            reason: text.unwrap_or("a diagnostic without text").to_owned(),
        }));
    }
    let mut finding = Finding::new(code.unwrap_or(UNCLASSIFIED));
    finding.severity = level.map(ToOwned::to_owned);
    finding.message = text.map(ToOwned::to_owned);
    let mut at = None;
    if let Some(span) = primary {
        finding.path = members
            .text(span, "message.spans[].file_name")?
            .map(ToOwned::to_owned);
        finding.line = members.count(span, "message.spans[].line_start")?;
        at = members.count(span, "message.spans[].byte_start")?;
    }
    Ok(Read::Finding(finding, at))
}

/// `name@version` of a package that Cargo read from a local folder. Its id is
/// `path+file:///folder#version`, or `#name@version` where the two names differ.
fn local_package(id: &str) -> Option<String> {
    let (folder, fragment) = id.strip_prefix("path+file://")?.split_once('#')?;
    if fragment.contains('@') {
        return Some(fragment.to_owned());
    }
    let name = folder.trim_end_matches('/').rsplit('/').next()?;
    Some(format!("{name}@{fragment}"))
}
