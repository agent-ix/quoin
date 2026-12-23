// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A person-authored `licence-policy-v1` file evaluated over the licences an
//! SBOM states → findings (FR-150).
//!
//! Pure: the evaluation is a function of two texts, the SBOM (read through the
//! FR-041 reader, [`super::read_inventory`]) and the policy. No registry,
//! licence database or package file is consulted, and no licence list ships
//! with quoin: which licences a project accepts is the person's to say
//! (FR-150-CON-2). Matching is verbatim and ASCII case-insensitive; no
//! expression is parsed.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde_json::{Map, Value};

use super::FindingResult;
use super::sbom::{DeclaredLicence, Inventory, SbomComponent, read_inventory};
use crate::error::EvidenceError;
use crate::purl::PurlIdentity;
use crate::types::Finding;

const NAME: &str = "licence-policy";
const FORMAT: &str = "licence-policy-v1";

/// One `ban` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ban {
    purl: String,
    identity: PurlIdentity,
    reason: Option<String>,
}

/// A parsed policy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Policy {
    allow: Vec<String>,
    deny: Vec<String>,
    ban: Vec<Ban>,
}

fn refuse(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter(NAME, message)
}

/// Read a list of non-empty strings under `key`.
fn texts(object: &Map<String, Value>, key: &str) -> Result<Vec<String>, EvidenceError> {
    let Some(value) = object.get(key) else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .filter(|text| !text.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        })
        .ok_or_else(|| {
            refuse(format!(
                "policy `{key}` must be a list of non-empty strings"
            ))
        })
}

fn parse_ban(entry: &Value) -> Result<Ban, EvidenceError> {
    let object = entry
        .as_object()
        .ok_or_else(|| refuse("policy `ban` entries must be objects with a `purl`"))?;
    if let Some(key) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "purl" | "reason"))
    {
        return Err(refuse(format!(
            "policy `ban` entry has an unknown key `{key}`"
        )));
    }
    let purl = object
        .get("purl")
        .and_then(Value::as_str)
        .ok_or_else(|| refuse("policy `ban` entry has no `purl` string"))?;
    let identity = PurlIdentity::parse(purl).ok_or_else(|| {
        refuse(format!(
            "policy `ban` purl {purl:?} is not a parseable purl"
        ))
    })?;
    let reason = match object.get("reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(reason)) => Some(reason.clone()),
        Some(_) => return Err(refuse("policy `ban` reason must be a string")),
    };
    Ok(Ban {
        purl: purl.to_owned(),
        identity,
        reason,
    })
}

fn parse_policy(text: &str) -> Result<Policy, EvidenceError> {
    let document = quoin_yaml::from_str(text)
        .map_err(|error| refuse(format!("policy is not valid YAML: {error}")))?;
    let object = document
        .as_object()
        .ok_or_else(|| refuse("policy must be a YAML mapping"))?;
    if let Some(key) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "format" | "allow" | "deny" | "ban"))
    {
        return Err(refuse(format!("policy has an unknown key `{key}`")));
    }
    if object.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(refuse(format!("policy must state `format: {FORMAT}`")));
    }
    let allow = texts(object, "allow")?;
    if allow.is_empty() {
        return Err(refuse("policy `allow` is required and must not be empty"));
    }
    let ban = match object.get("ban") {
        None => Vec::new(),
        Some(Value::Array(entries)) => entries.iter().map(parse_ban).collect::<Result<_, _>>()?,
        Some(_) => return Err(refuse("policy `ban` must be a list")),
    };
    Ok(Policy {
        allow,
        deny: texts(object, "deny")?,
        ban,
    })
}

/// Parse the SBOM `sbom` and evaluate it against the policy `policy`.
///
/// # Errors
///
/// Refuses a policy that is not valid YAML, lacks `format: licence-policy-v1`,
/// has an absent or empty `allow`, an unknown key, or a `ban` entry with no
/// parseable purl; and an SBOM the FR-041 reader refuses. Nothing is recorded
/// from a refused input.
pub fn parse_licence_policy(sbom: &str, policy: &str) -> Result<FindingResult, EvidenceError> {
    let policy = parse_policy(policy)?;
    Ok(evaluate(&read_inventory(sbom)?, &policy))
}

fn listed(list: &[String], text: &str) -> bool {
    list.iter().any(|entry| entry.eq_ignore_ascii_case(text))
}

/// The ruleset: the policy's own entries, as canonical JSON.
fn ruleset(policy: &Policy) -> String {
    let ban: Vec<Value> = policy
        .ban
        .iter()
        .map(|ban| match &ban.reason {
            Some(reason) => serde_json::json!({ "purl": ban.purl, "reason": reason }),
            None => serde_json::json!({ "purl": ban.purl }),
        })
        .collect();
    serde_json::json!({
        "format": FORMAT, "allow": policy.allow, "deny": policy.deny, "ban": ban,
    })
    .to_string()
}

fn finding(rule: &str, severity: &str, message: String, path: &str) -> Finding {
    let mut finding = Finding::new(rule);
    finding.severity = Some(severity.to_owned());
    finding.message = Some(message);
    finding.path = Some(path.to_owned());
    finding
}

/// At most one licence finding for a component: denied, else not allowed, else
/// unknown (FR-150 precedence).
fn licence_finding(path: &str, licences: &[DeclaredLicence], policy: &Policy) -> Option<Finding> {
    let mut denied = Vec::new();
    let mut not_allowed = Vec::new();
    let mut unknown = Vec::new();
    let mut unreadable = false;
    for licence in licences {
        let (text, is_id) = match licence {
            DeclaredLicence::Unreadable => {
                unreadable = true;
                continue;
            }
            DeclaredLicence::Id(text) => (text.as_str(), true),
            DeclaredLicence::Name(text) | DeclaredLicence::Expression(text) => {
                (text.as_str(), false)
            }
        };
        if listed(&policy.deny, text) {
            denied.push(text);
        } else if !listed(&policy.allow, text) {
            if is_id {
                not_allowed.push(text);
            } else {
                unknown.push(text);
            }
        }
    }
    if !denied.is_empty() {
        Some(finding("licence-denied", "denied", denied.join(", "), path))
    } else if !not_allowed.is_empty() {
        Some(finding(
            "licence-not-allowed",
            "not-allowed",
            not_allowed.join(", "),
            path,
        ))
    } else if !unknown.is_empty() || unreadable {
        if unreadable {
            unknown.push("unreadable licence entry");
        }
        Some(finding(
            "licence-unknown",
            "unknown",
            unknown.join(", "),
            path,
        ))
    } else if licences.is_empty() {
        Some(finding(
            "licence-unknown",
            "unknown",
            "no licence declared".to_owned(),
            path,
        ))
    } else {
        None
    }
}

/// The entries that ban a component. Any purl of the component matches an entry
/// by identity; an entry without a version matches every version.
#[implements("FR-150-AC-20")]
fn banned_by<'a>(component: &SbomComponent, policy: &'a Policy) -> Vec<&'a Ban> {
    let identities: Vec<PurlIdentity> = component
        .purl
        .iter()
        .chain(&component.other_purls)
        .filter_map(|purl| PurlIdentity::parse(purl))
        .collect();
    policy
        .ban
        .iter()
        .filter(|ban| {
            identities.iter().any(|identity| {
                ban.identity.same_package(identity)
                    && (ban.identity.version.is_none() || ban.identity.version == identity.version)
            })
        })
        .collect()
}

#[implements("FR-150-AC-15", "FR-150-AC-18", "FR-150-AC-19")]
fn evaluate(inventory: &Inventory, policy: &Policy) -> FindingResult {
    let components = &inventory.components;
    let mut findings = Vec::new();
    for component in components {
        findings.extend(licence_finding(
            &component.symbol,
            &component.licences,
            policy,
        ));
        for ban in banned_by(component, policy) {
            let message = match &ban.reason {
                Some(reason) => format!("banned by {}: {reason}", ban.purl),
                None => format!("banned by {}", ban.purl),
            };
            findings.push(finding(
                "package-banned",
                "banned",
                message,
                &component.symbol,
            ));
        }
    }
    for component in &inventory.unidentified {
        findings.push(finding(
            "component-unidentified",
            "unknown",
            "the component has neither a purl nor a name".to_owned(),
            &component.place,
        ));
        findings.extend(licence_finding(
            &component.place,
            &component.licences,
            policy,
        ));
    }
    let judged = components
        .len()
        .saturating_add(inventory.unidentified.len());
    // A library in two parts of the product is judged twice and listed once.
    let mut listed = BTreeSet::new();
    let evaluated: Vec<String> = components
        .iter()
        .filter(|component| listed.insert(component.symbol.as_str()))
        .map(|component| component.symbol.clone())
        .collect();
    FindingResult {
        findings,
        tool: Some(NAME.to_owned()),
        ruleset: Some(ruleset(policy)),
        rules_evaluated: Some(u64::try_from(judged).unwrap_or(u64::MAX)),
        evaluated: Some(evaluated),
        unrepresented: (!inventory.incomplete.is_empty()).then(|| inventory.incomplete.clone()),
        notes: Vec::new(),
        security_test: None,
    }
}
