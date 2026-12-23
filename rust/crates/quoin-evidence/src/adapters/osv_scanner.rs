// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! OSV-Scanner's finding adapter (FR-149), kept pure over the supplied producer
//! result and report text.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use ix_trace_rs::implements;
use serde_json::Value;

use super::{FindingResult, UNCLASSIFIED};
use crate::error::EvidenceError;
use crate::purl::PurlIdentity;
use crate::types::Finding;

/// The result protocol `engineering-assurance producer-execute` writes.
const RESULT_PROTOCOL: &str = "engineering-assurance.producer-execution-result/v1";
/// The output role the advisory-scan request declares for the report.
const REPORT_ROLE: &str = "advisory-report";

/// The report artifact a completed advisory-scan result names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvisoryReportArtifact {
    /// Relative path beneath the request's capability root.
    pub path: String,
    /// The byte length the executor observed.
    pub byte_length: u64,
}

/// Read the Engineering Assurance producer result of an OSV-Scanner run and
/// name its report artifact.
///
/// Only a run the executor reports `completed` with exit status 0 (no
/// vulnerability) or 1 (vulnerabilities) is accepted: a failed run can write a
/// report with the same content as a clean one.
///
/// # Errors
///
/// Refuses anything that is not a producer result (a bare OSV-Scanner report
/// included), another producer, any other state or exit status, and a result
/// without exactly one `advisory-report` artifact under the capability root.
#[implements("FR-149-AC-15")]
pub fn osv_advisory_artifact(result: &str) -> Result<AdvisoryReportArtifact, EvidenceError> {
    completed_run(result).map(|(artifact, _)| artifact)
}

/// The report artifact of a completed run, and whether its exit status says
/// that the scanner found something.
fn completed_run(result: &str) -> Result<(AdvisoryReportArtifact, bool), EvidenceError> {
    let result: Value = serde_json::from_str(result)
        .map_err(|error| refuse(format!("producer result is not JSON: {error}")))?;
    let text = |pointer: &str| result.pointer(pointer).and_then(Value::as_str);
    if text("/protocol") != Some(RESULT_PROTOCOL) {
        return Err(refuse(format!(
            "--results is not an {RESULT_PROTOCOL} line; run OSV-Scanner through \
             `engineering-assurance producer-execute` and record its result. A bare OSV-Scanner \
             report is refused"
        )));
    }
    if text("/producer/name") != Some("osv-scanner") {
        return Err(refuse("the producer result is not of an osv-scanner run"));
    }
    let state = text("/state/kind").unwrap_or("not stated");
    if state != "completed" {
        return Err(refuse(format!(
            "the producer result state is {state:?}, not \"completed\""
        )));
    }
    let exit = result
        .pointer("/state/observation/exitCode")
        .and_then(Value::as_i64);
    if !matches!(exit, Some(0 | 1)) {
        return Err(refuse("the completed run did not exit with status 0 or 1"));
    }
    let mut reports = result
        .get("artifacts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|artifact| artifact.get("role").and_then(Value::as_str) == Some(REPORT_ROLE));
    let (Some(report), None) = (reports.next(), reports.next()) else {
        return Err(refuse(format!(
            "the producer result does not name exactly one {REPORT_ROLE:?} artifact"
        )));
    };
    let path = report
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| {
            !path.is_empty()
                && Path::new(path)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
        })
        .ok_or_else(|| refuse("the report artifact path is not a relative path"))?;
    let byte_length = report
        .get("byteLength")
        .and_then(Value::as_u64)
        .ok_or_else(|| refuse("the report artifact states no byte length"))?;
    let artifact = AdvisoryReportArtifact {
        path: path.to_owned(),
        byte_length,
    };
    Ok((artifact, exit == Some(1)))
}

/// Parse the OSV-Scanner JSON report of a producer run into one finding per
/// vulnerability per package.
///
/// A package with no `vulnerabilities` member is a clean package: that is how
/// OSV-Scanner writes one under `--all-packages`.
///
/// The report does not identify its database or how many rules were evaluated;
/// both facts stay unset. Every package it names is listed as evaluated. A finding's path is the package purl where present,
/// otherwise its `name@version` identity.
///
/// # Errors
///
/// Refuses what [`osv_advisory_artifact`] refuses, a missing report or one
/// whose byte length is not the artifact's, malformed JSON, missing or empty
/// result/package collections, a package entry without a valid identity, a
/// non-array `vulnerabilities`, vulnerabilities without ids, and a report that
/// lists nothing although the run ended with status 1.
#[implements(
    "FR-034-AC-32",
    "FR-149",
    "FR-149-AC-2",
    "FR-149-AC-14",
    "FR-149-AC-15",
    "FR-149-AC-16"
)]
pub fn parse_osv_scanner(
    result: &str,
    report: Option<&str>,
) -> Result<FindingResult, EvidenceError> {
    let (artifact, found) = completed_run(result)?;
    let raw = report_text(&artifact, report)?;
    let report: Value =
        serde_json::from_str(raw).map_err(|error| refuse(format!("input is not JSON: {error}")))?;
    if !report.is_object() {
        return Err(refuse("expected a JSON object report"));
    }
    let results = report
        .get("results")
        .and_then(Value::as_array)
        .filter(|results| !results.is_empty())
        .ok_or_else(|| {
            refuse(
                "missing or empty `results` array: no package is named, so no scan is proven; \
                 run osv-scanner with --all-packages",
            )
        })?;

    let mut findings = Vec::new();
    let mut evaluated: Vec<String> = Vec::new();
    let mut listed = BTreeSet::new();
    for (source_index, source) in results.iter().enumerate() {
        let source_label = format!("source {}", source_index.saturating_add(1));
        let packages = source
            .get("packages")
            .and_then(Value::as_array)
            .filter(|packages| !packages.is_empty())
            .ok_or_else(|| refuse(format!("{source_label} has no non-empty `packages` array")))?;
        for (package_index, item) in packages.iter().enumerate() {
            let label = format!(
                "{source_label}, package {}",
                package_index.saturating_add(1)
            );
            let item = item
                .as_object()
                .ok_or_else(|| refuse(format!("{label} is not a package result object")))?;
            let package = item
                .get("package")
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    refuse(format!("{label} has no package object or package identity"))
                })?;
            let path = package_path(package).ok_or_else(|| {
                refuse(format!(
                    "{label} has no valid package identity (purl or name and version)"
                ))
            })?;
            if listed.insert(path.clone()) {
                evaluated.push(path.clone());
            }
            let vulnerabilities: &[Value] = match item.get("vulnerabilities") {
                None => &[],
                Some(Value::Array(vulnerabilities)) => vulnerabilities,
                Some(_) => {
                    return Err(refuse(format!(
                        "{label} has a `vulnerabilities` member that is not an array"
                    )));
                }
            };
            let group_severities = group_severities(item.get("groups"));

            for (vulnerability_index, vulnerability) in vulnerabilities.iter().enumerate() {
                let label = format!(
                    "{label}, vulnerability {}",
                    vulnerability_index.saturating_add(1)
                );
                findings.push(vulnerability_finding(
                    &label,
                    vulnerability,
                    &path,
                    &group_severities,
                )?);
            }
            findings.extend(
                item.get("license_violations")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|violation| licence_violation(violation, &path)),
            );
        }
    }
    if found && findings.is_empty() {
        return Err(refuse(
            "the run ended with status 1, which says that it found something, but the report lists nothing",
        ));
    }

    Ok(FindingResult {
        findings,
        tool: Some("osv-scanner".to_owned()),
        evaluated: Some(evaluated),
        ruleset: None,
        rules_evaluated: None,
        unrepresented: None,
        notes: Vec::new(),
        security_test: None,
    })
}

/// The report text, which must be there and have the length the run recorded.
fn report_text<'a>(
    artifact: &AdvisoryReportArtifact,
    report: Option<&'a str>,
) -> Result<&'a str, EvidenceError> {
    let raw = report.ok_or_else(|| {
        refuse(
            "usage: --capability-root <dir> is required (the producer request's capabilityRoot, \
             which holds the advisory-report artifact)",
        )
    })?;
    if u64::try_from(raw.len()).ok() != Some(artifact.byte_length) {
        return Err(refuse(format!(
            "{} is {} bytes, but the producer result records {}",
            artifact.path,
            raw.len(),
            artifact.byte_length
        )));
    }
    Ok(raw)
}

/// One entry of `vulnerabilities` as a finding at its package.
fn vulnerability_finding(
    label: &str,
    vulnerability: &Value,
    path: &str,
    severities: &BTreeMap<String, String>,
) -> Result<Finding, EvidenceError> {
    let id = vulnerability
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| refuse(format!("{label} has no non-empty `id`")))?;
    let mut finding = Finding::new(id);
    finding.path = Some(path.to_owned());
    finding.severity = severities.get(id).cloned();
    finding.message = vulnerability
        .get("summary")
        .and_then(Value::as_str)
        .filter(|summary| !summary.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| Some(id.to_owned()));
    Ok(finding)
}

/// One entry of `license_violations`, which names a licence and no rule.
fn licence_violation(violation: &Value, path: &str) -> Finding {
    let mut finding = Finding::new(UNCLASSIFIED);
    finding.path = Some(path.to_owned());
    finding.severity = Some("license_violation".to_owned());
    finding.message = Some(
        violation
            .as_str()
            .map_or_else(|| violation.to_string(), ToOwned::to_owned),
    );
    finding
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("osv-scanner", message)
}

fn package_path(package: &serde_json::Map<String, Value>) -> Option<String> {
    if let Some(purl) = package.get("purl") {
        let purl = purl.as_str()?;
        return valid_purl(purl).then(|| purl.to_owned());
    }
    let name = package.get("name")?.as_str()?.trim();
    let version = package.get("version")?.as_str()?.trim();
    (!name.is_empty() && !version.is_empty()).then(|| format!("{name}@{version}"))
}

fn valid_purl(purl: &str) -> bool {
    if purl.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(identity) = PurlIdentity::parse(purl) else {
        return false;
    };
    if identity.kind.is_empty() || identity.name.is_empty() {
        return false;
    }
    if !purl.as_bytes().iter().enumerate().all(|(index, byte)| {
        *byte != b'%' || {
            let Some(hex) = purl
                .as_bytes()
                .get(index.saturating_add(1)..index.saturating_add(3))
            else {
                return false;
            };
            hex.len() == 2 && hex.iter().all(u8::is_ascii_hexdigit)
        }
    }) {
        return false;
    }
    let Some((_, components)) = purl
        .strip_prefix("pkg:")
        .and_then(|purl| purl.split_once('/'))
    else {
        return false;
    };
    let path = components.split(['?', '#']).next().unwrap_or_default();
    if path.ends_with('@') {
        return false;
    }
    let Some((_, qualifiers_and_subpath)) = components.split_once('?') else {
        return true;
    };
    let qualifiers = qualifiers_and_subpath
        .split_once('#')
        .map_or(qualifiers_and_subpath, |(qualifiers, _)| qualifiers);
    !qualifiers.is_empty()
        && qualifiers.split('&').all(|qualifier| {
            qualifier
                .split_once('=')
                .is_some_and(|(key, value)| !key.is_empty() && !value.is_empty())
        })
}

fn group_severities(groups: Option<&Value>) -> BTreeMap<String, String> {
    let mut severities = BTreeMap::new();
    let Some(groups) = groups.and_then(Value::as_array) else {
        return severities;
    };
    for group in groups {
        let Some(group) = group.as_object() else {
            continue;
        };
        let Some(severity) = group.get("max_severity").and_then(Value::as_str) else {
            continue;
        };
        let Some(ids) = group.get("ids").and_then(Value::as_array) else {
            continue;
        };
        for id in ids
            .iter()
            .filter_map(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            severities
                .entry(id.to_owned())
                .or_insert_with(|| severity.to_owned());
        }
    }
    severities
}
