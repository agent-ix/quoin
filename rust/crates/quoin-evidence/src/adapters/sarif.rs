// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! SARIF 2.1.0 and `cargo audit --json` → findings.
//!
//! **SARIF is the primary finding adapter** because many scanners converge on
//! it — semgrep (`--sarif`), `CodeQL`, `ESLint`, ZAP via its converter — so one
//! robust reader subsumes several bespoke ones. Bespoke adapters are kept only
//! where a tool emits no SARIF at all, which is why `cargo-audit` lives here
//! beside it rather than under it.
//!
//! A `run` with an empty `results` array is a scan that **happened and found
//! nothing**. That is the whole reason this record type exists, and SARIF
//! already models it: the run envelope is the proof of execution, independent
//! of whether anything was reported.

use ix_trace_rs::implements;
use serde_json::{Map, Value};

use super::{FindingResult, UNCLASSIFIED, UnrepresentedResult, lockfile};
use crate::error::EvidenceError;
use crate::types::Finding;

/// Parse a SARIF 2.1.0 log.
///
/// Every result becomes a finding. A run that says that it failed, or that its
/// results are elsewhere, is refused: a stored scan discharges its criterion
/// whatever it found.
///
/// # Errors
///
/// Refuses input that is not JSON, a log with no `runs` array or an empty one,
/// a run without a `results` array, a run that states a failure or names
/// external results, and a result whose shape cannot be read.
#[implements(
    "FR-034-AC-3",
    "FR-034-AC-28",
    "FR-034-AC-30",
    "FR-034-AC-33",
    "FR-034-AC-35"
)]
pub fn parse_sarif(raw: &str) -> Result<FindingResult, EvidenceError> {
    let log = quoin_store::parse_external(raw.as_bytes())
        .map_err(|error| refuse_sarif(format!("input is not JSON: {error}")))?;
    let runs = log
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| refuse_sarif("no `runs` array — expected a SARIF 2.1.0 log"))?;
    if runs.is_empty() {
        // Not the same as a run with no results. A log carrying no run at all
        // is a file that proves nothing executed, and recording it would
        // manufacture exactly the evidence this record type exists to
        // distinguish.
        return Err(refuse_sarif(
            "`runs` is empty — a log with no run proves no scan executed",
        ));
    }
    if list(&log, "inlineExternalProperties")
        .iter()
        .any(|part| !list(part, "results").is_empty() || !list(part, "invocations").is_empty())
    {
        return Err(refuse_sarif(
            "`inlineExternalProperties` holds results or invocations outside `runs`, which quoin does not read; write the log with them in its runs",
        ));
    }

    let mut findings: Vec<Finding> = Vec::new();
    let mut unrepresented: Vec<UnrepresentedResult> = Vec::new();
    let mut tools: Vec<String> = Vec::new();
    // `None` until some tool component declares a `rules` array. The distinction
    // between "the tool reported ZERO rules" and "the tool reported NO count"
    // is the one FR-034 turns on: the first is a vacuous scan, the second is a
    // question that cannot be asked. Defaulting to 0 and omitting it when 0
    // erased exactly that difference.
    let mut rules_evaluated: Option<u64> = None;
    let mut notes: Vec<String> = Vec::new();
    for (index, run) in runs.iter().enumerate() {
        let label = format!("run {}", index.saturating_add(1));
        let tool = run.get("tool");
        let driver = tool.and_then(|tool| tool.get("driver"));
        let extensions = tool.map_or_default(|tool| list(tool, "extensions"));
        let name = driver.and_then(|driver| text(driver, "name")).map(|name| {
            match driver.and_then(|driver| driver.get("version")?.as_str()) {
                Some(version) => format!("{name} {version}"),
                None => name.to_owned(),
            }
        });
        refuse_unfinished(&label, run)?;
        unrepresented.extend(
            notifications(run).map(|(level, message)| UnrepresentedResult {
                symbol: name.clone().unwrap_or_else(|| label.clone()),
                state: level.to_owned(),
                reason: message,
            }),
        );
        let mut states_rules = false;
        for rules in driver
            .into_iter()
            .chain(extensions)
            .filter_map(|component| component.get("rules")?.as_array())
        {
            let count = u64::try_from(rules.len()).unwrap_or(u64::MAX);
            rules_evaluated = Some(rules_evaluated.unwrap_or(0).saturating_add(count));
            states_rules = true;
        }
        let results = run.get("results").and_then(Value::as_array).ok_or_else(|| {
            refuse_sarif(format!(
                "{label} has no `results` array — a scan that ran and found nothing states an empty one"
            ))
        })?;
        for (index, result) in results.iter().enumerate() {
            let label = format!("{label}, result {}", index.saturating_add(1));
            findings.push(sarif_finding(&label, result, driver, extensions)?);
        }
        if results.is_empty() && !states_rules {
            notes.push(format!(
                "{label} of {} declares no rules and has no results, so the report does not say what was checked",
                name.as_deref().unwrap_or("a tool without a name")
            ));
        }
        tools.extend(name);
    }

    Ok(FindingResult {
        findings,
        tool: (!tools.is_empty()).then(|| tools.join(", ")),
        evaluated: None,
        ruleset: None,
        rules_evaluated,
        unrepresented: (!unrepresented.is_empty()).then_some(unrepresented),
        notes,
        security_test: None,
    })
}

fn refuse_sarif(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("sarif", message)
}

/// The array member `name`, empty where it is absent.
fn list<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value
        .get(name)
        .and_then(Value::as_array)
        .map_or_default(Vec::as_slice)
}

/// The text member `name`, where it is stated and not empty.
fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// Refuse a run that states that it failed or that its results are in another
/// file, with the words of the report.
fn refuse_unfinished(label: &str, run: &Value) -> Result<(), EvidenceError> {
    for invocation in list(run, "invocations") {
        match invocation.get("executionSuccessful") {
            None | Some(Value::Null | Value::Bool(true)) => {}
            Some(stated) => {
                let mut said = vec![format!("executionSuccessful {stated}")];
                if let Some(code) = invocation.get("exitCode").filter(|code| !code.is_null()) {
                    said.push(format!("exitCode {code}"));
                }
                said.extend(
                    [
                        "exitCodeDescription",
                        "exitSignalName",
                        "processStartFailureMessage",
                    ]
                    .into_iter()
                    .filter_map(|name| text(invocation, name))
                    .map(ToOwned::to_owned),
                );
                said.extend(
                    stated_in(invocation).map(|(level, message)| format!("{level}: {message}")),
                );
                return Err(refuse_sarif(format!(
                    "{label} says that the scan did not succeed ({}); a failed scan proves nothing about what it did not reach",
                    said.join("; ")
                )));
            }
        }
    }
    let external = run.get("externalPropertyFileReferences");
    for member in ["results", "invocations"] {
        let files = external.map_or_default(|external| list(external, member));
        if !files.is_empty() {
            let named: Vec<&str> = files
                .iter()
                .filter_map(|file| text(file.get("location")?, "uri"))
                .collect();
            return Err(refuse_sarif(format!(
                "{label} keeps its {member} in another file ({}), which quoin does not read; write the log with them inline",
                named.join(", ")
            )));
        }
    }
    Ok(())
}

/// The error and warning notifications of a run: level and text.
fn notifications(run: &Value) -> impl Iterator<Item = (&str, String)> {
    list(run, "invocations").iter().flat_map(stated_in)
}

/// The error and warning notifications of one invocation. `warning` is the
/// level of a notification that states none.
fn stated_in(invocation: &Value) -> impl Iterator<Item = (&str, String)> {
    [
        "toolExecutionNotifications",
        "toolConfigurationNotifications",
    ]
    .into_iter()
    .flat_map(|member| list(invocation, member))
    .map(|notification| {
        let message = notification.get("message");
        let said = ["text", "markdown", "id"]
            .into_iter()
            .find_map(|name| text(message?, name))
            .or_else(|| text(notification.get("exception")?, "message"))
            .or_else(|| text(notification.get("descriptor")?, "id"))
            .unwrap_or("no text");
        (
            text(notification, "level").unwrap_or("warning"),
            said.to_owned(),
        )
    })
    .filter(|(level, _)| !matches!(*level, "note" | "none"))
}

/// One SARIF result as a finding.
#[implements("FR-034-AC-4")]
fn sarif_finding(
    label: &str,
    result: &Value,
    driver: Option<&Value>,
    extensions: &[Value],
) -> Result<Finding, EvidenceError> {
    let object = result
        .as_object()
        .ok_or_else(|| refuse_sarif(format!("{label} is not an object")))?;
    let rule_id = rule_id(label, object, driver, extensions)?;
    let location = result
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|locations| locations.first())
        .and_then(|location| location.get("physicalLocation"));
    let mut finding = Finding::new(rule_id.unwrap_or(UNCLASSIFIED));
    finding.severity = result
        .get("level")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    finding.message = result
        .get("message")
        .and_then(|message| message.get("text"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    finding.path = location
        .and_then(|location| location.get("artifactLocation"))
        .and_then(|artifact| artifact.get("uri"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    finding.line = location
        .and_then(|location| location.get("region"))
        .and_then(|region| region.get("startLine"))
        .and_then(Value::as_u64);
    Ok(finding)
}

/// The id of the rule a result names, by id or by its place in the rules of a
/// tool component. `None` when it names none that the log declares.
fn rule_id<'a>(
    label: &str,
    result: &'a Map<String, Value>,
    driver: Option<&'a Value>,
    extensions: &'a [Value],
) -> Result<Option<&'a str>, EvidenceError> {
    let wrong = |member: &str| refuse_sarif(format!("{label} has a `{member}` of the wrong type"));
    let stated = |object: &'a Map<String, Value>, member: &str| {
        object.get(member).filter(|value| !value.is_null())
    };
    let id = |object: &'a Map<String, Value>, member: &str, name: &str| {
        stated(object, member)
            .map(|value| value.as_str().ok_or_else(|| wrong(name)))
            .transpose()
            .map(|id| id.filter(|id| !id.is_empty()))
    };
    let index = |object: &'a Map<String, Value>, member: &str, name: &str| {
        stated(object, member)
            .map(|value| value.as_i64().ok_or_else(|| wrong(name)))
            .transpose()
            // `-1` is the default of the format for "no index".
            .map(|index| index.and_then(|index| usize::try_from(index).ok()))
    };
    let rule = stated(result, "rule")
        .map(|rule| rule.as_object().ok_or_else(|| wrong("rule")))
        .transpose()?;
    let nested = rule.map(|rule| id(rule, "id", "rule.id")).transpose()?;
    if let Some(id) = id(result, "ruleId", "ruleId")?.or(nested.flatten()) {
        return Ok(Some(id));
    }
    let nested = rule
        .map(|rule| index(rule, "index", "rule.index"))
        .transpose()?;
    let Some(place) = index(result, "ruleIndex", "ruleIndex")?.or(nested.flatten()) else {
        return Ok(None);
    };
    let component = match rule.and_then(|rule| stated(rule, "toolComponent")) {
        None => driver,
        Some(reference) => component_named(reference, driver, extensions),
    };
    Ok(component
        .and_then(|component| list(component, "rules").get(place))
        .and_then(|rule| text(rule, "id")))
}

/// The tool component that a `toolComponent` reference names: an extension by
/// index, or any component by guid or name.
fn component_named<'a>(
    reference: &Value,
    driver: Option<&'a Value>,
    extensions: &'a [Value],
) -> Option<&'a Value> {
    if let Some(index) = reference
        .get("index")
        .and_then(Value::as_u64)
        .and_then(|index| usize::try_from(index).ok())
    {
        return extensions.get(index);
    }
    let Some((member, wanted)) = ["guid", "name"]
        .into_iter()
        .find_map(|member| Some((member, text(reference, member)?)))
    else {
        // A reference that names nothing means the driver.
        return driver;
    };
    driver
        .into_iter()
        .chain(extensions)
        .find(|component| text(component, member) == Some(wanted))
}

/// Parse `cargo audit --json` output.
///
/// Kept as a bespoke adapter for one measured reason: **cargo-audit emits no
/// SARIF**, so the SARIF reader cannot subsume it. Its native output is what a
/// consumer's CI actually produces. It also models clean-versus-unrun natively
/// — `vulnerabilities.found: false` beside the `database` and `lockfile` it
/// consulted — which is the same shape this record type generalizes.
///
/// # Errors
///
/// Refuses input that is not JSON, input with no `vulnerabilities` object or no
/// `list` in it, a report that states more vulnerabilities than it lists, one
/// that read a lock file without packages, and an entry that is not an object.
pub fn parse_cargo_audit(raw: &str) -> Result<FindingResult, EvidenceError> {
    cargo_audit_scan(raw, None)
}

/// [`parse_cargo_audit`] with the `Cargo.lock` that the run read, which gives
/// the packages it covered.
///
/// # Errors
///
/// As [`parse_cargo_audit`], and refuses a file that is no known `Cargo.lock`.
#[implements(
    "FR-034-AC-6",
    "FR-034-AC-8",
    "FR-034-AC-20",
    "FR-034-AC-29",
    "FR-034-AC-34",
    "FR-034-AC-36",
    "FR-034-AC-37"
)]
pub(super) fn cargo_audit_scan(
    raw: &str,
    lockfile: Option<&str>,
) -> Result<FindingResult, EvidenceError> {
    let report = quoin_store::parse_external(raw.as_bytes())
        .map_err(|error| refuse_audit(format!("input is not JSON: {error}")))?;
    let vulnerabilities = report.get("vulnerabilities").ok_or_else(|| {
        refuse_audit("no `vulnerabilities` object — expected `cargo audit --json` output")
    })?;
    let listed = vulnerabilities
        .get("list")
        .and_then(Value::as_array)
        .ok_or_else(|| refuse_audit("`vulnerabilities` has no `list` array"))?;
    let count = vulnerabilities.get("count").and_then(Value::as_u64);
    let held = u64::try_from(listed.len()).unwrap_or(u64::MAX);
    if let Some(count) = count.filter(|count| *count > held) {
        return Err(refuse_audit(format!(
            "`vulnerabilities` counts {count} but lists {held} — the report is not complete"
        )));
    }
    if listed.is_empty() && vulnerabilities.get("found") == Some(&Value::Bool(true)) {
        return Err(refuse_audit(
            "`vulnerabilities` says found: true but lists none — the report is not complete",
        ));
    }

    let dependencies = dependency_count(&report)?;
    let limits = audit_limits(&report);

    let mut findings: Vec<Finding> = Vec::new();
    for entry in listed {
        findings.push(audit_finding(entry, "vulnerability")?);
    }
    // Warnings keep their own kind (`unsound`, `unmaintained`, `yanked`) as the
    // severity string. Flattening them to one word would discard the
    // distinction the tool drew, and quoin normalizes no scanner's severities
    // (FR-034-CON-2).
    //
    // The KINDS are walked in the order the document declares them, which is
    // what `Object.entries` gives the retained reader and what decides the
    // order of the findings this adapter writes into the store. `serde_json::Map`'s
    // backing (`BTreeMap`, sorted, or an insertion-ordered `IndexMap` under
    // `preserve_order` -- ON in this workspace since PLAT-837, whose five
    // `typesafe-sdk-*` dependencies request it directly; see `quoin-core/src/protocol.rs`'s
    // `canonical_json` doc) is not something this code depends on either way: the
    // order is recovered from the raw text by `warning_kind_order`, which
    // deserializes straight from `raw` through `MapAccess` (document order,
    // independent of `Map`'s backing) rather than reading it from the parsed
    // value. Without this the record's `findings` array would be re-ordered for
    // any report whose warning kinds are not already in byte order, which
    // NFR-025 forbids.
    match report.get("warnings") {
        None | Some(Value::Null) => {}
        Some(Value::Array(warnings)) if warnings.is_empty() => {}
        Some(Value::Object(warnings)) => {
            for kind in warning_kind_order(raw, warnings) {
                let entries = warnings
                    .get(&kind)
                    .and_then(Value::as_array)
                    .ok_or_else(|| refuse_audit(format!("the {kind} `warnings` are not a list")))?;
                for entry in entries {
                    findings.push(audit_finding(entry, &kind)?);
                }
            }
        }
        Some(_) => return Err(refuse_audit("`warnings` is not an object")),
    }
    let withheld = (!limits.is_empty()).then_some("its settings limited the run");
    let mut notes = limits;
    if dependencies.is_none() {
        notes.push("the report does not state how many packages it read".to_owned());
    }

    let mut result = FindingResult {
        findings,
        tool: Some("cargo-audit".to_owned()),
        evaluated: None,
        ruleset: None,
        rules_evaluated: report
            .get("database")
            .and_then(|database| database.get("advisory-count"))
            .and_then(Value::as_u64),
        unrepresented: None,
        notes,
        security_test: None,
    };
    lockfile::cover("cargo-audit", &mut result, lockfile, dependencies, withheld)?;
    Ok(result)
}

/// How many packages the run read, where the report states it.
#[implements("FR-034-AC-34")]
fn dependency_count(report: &Value) -> Result<Option<u64>, EvidenceError> {
    let Some(stated) = report
        .get("lockfile")
        .and_then(|lockfile| lockfile.get("dependency-count"))
        .filter(|count| !count.is_null())
    else {
        return Ok(None);
    };
    match stated.as_u64() {
        Some(count) if count > 0 => Ok(Some(count)),
        _ => Err(refuse_audit(format!(
            "`lockfile.dependency-count` is {stated}, so the run read no package and proves nothing"
        ))),
    }
}

/// The settings by which a run left advisories out, each as a note.
#[implements("FR-034-AC-34")]
fn audit_limits(report: &Value) -> Vec<String> {
    let settings = report.get("settings");
    ["ignore", "severity", "target_arch", "target_os"]
        .into_iter()
        .filter_map(|name| {
            let value = settings?.get(name)?;
            let unset = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
            (!unset).then(|| {
                format!("the run was limited by its setting `{name}`: {value}; what this left out is not in the report")
            })
        })
        .collect()
}

fn refuse_audit(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("cargo-audit", message)
}

/// One `vulnerabilities` or `warnings` entry as a finding. A `yanked` warning
/// has no advisory, so it is kept as [`UNCLASSIFIED`] with its kind.
fn audit_finding(entry: &Value, severity: &str) -> Result<Finding, EvidenceError> {
    if !entry.is_object() {
        return Err(refuse_audit(format!(
            "a {severity} entry is not an object: {entry}"
        )));
    }
    let advisory = entry.get("advisory");
    let mut finding = Finding::new(
        advisory
            .and_then(|advisory| text(advisory, "id"))
            .unwrap_or(UNCLASSIFIED),
    );
    finding.severity = Some(severity.to_owned());
    finding.message = advisory
        .and_then(|advisory| advisory.get("title"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    finding.path = entry.get("package").and_then(|package| {
        let name = package.get("name")?.as_str()?;
        Some(match package.get("version").and_then(Value::as_str) {
            Some(version) => format!("{name}@{version}"),
            None => name.to_owned(),
        })
    });
    Ok(finding)
}

/// The `warnings` member names in the order the document declares them.
///
/// `serde`'s `MapAccess` yields entries in document order when deserializing
/// straight from the text, which is the one place that order still exists once
/// the document has become a `serde_json::Value`. Falls back to the parsed
/// value's own (byte-ordered) names if the shape is not a map of arrays, which
/// is the only case where nothing is lost by doing so.
fn warning_kind_order(raw: &str, parsed: &serde_json::Map<String, Value>) -> Vec<String> {
    struct KindOrder(Vec<String>);

    impl<'de> serde::Deserialize<'de> for KindOrder {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Names;

            impl<'de> serde::de::Visitor<'de> for Names {
                type Value = KindOrder;

                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("the cargo-audit `warnings` object")
                }

                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut map: A,
                ) -> Result<Self::Value, A::Error> {
                    let mut names = Vec::new();
                    while let Some(name) = map.next_key::<String>()? {
                        map.next_value::<serde::de::IgnoredAny>()?;
                        names.push(name);
                    }
                    Ok(KindOrder(names))
                }
            }

            deserializer.deserialize_map(Names)
        }
    }

    #[derive(serde::Deserialize)]
    struct Document {
        #[serde(default)]
        warnings: Option<KindOrder>,
    }

    serde_json::from_str::<Document>(raw)
        .ok()
        .and_then(|document| document.warnings)
        .map_or_else(
            || parsed.keys().cloned().collect(),
            |KindOrder(names)| names,
        )
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{parse_cargo_audit, parse_sarif};
    use ix_trace_rs::trace;

    /// A SARIF run carrying no result is a scan that HAPPENED, and a driver
    /// declaring `rules: []` reported ZERO rules rather than saying nothing.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-1", "FR-034-AC-20")]
    #[test]
    fn tc_458_200_a_run_with_no_results_is_a_clean_scan_and_not_a_refusal() {
        let result = parse_sarif(
            r#"{"runs":[{"tool":{"driver":{"name":"semgrep","version":"1.2.3","rules":[]}},"results":[]}]}"#,
        )
        .unwrap();
        assert_eq!(result.findings.len(), 0);
        assert_eq!(result.tool.as_deref(), Some("semgrep 1.2.3"));
        // `rules: []` is a tool that reported ZERO rules, not one that said
        // nothing. The two are different facts and FR-034 turns on it.
        assert_eq!(result.rules_evaluated, Some(0));
    }

    /// A driver that names no ruleset leaves the count unset: the question
    /// cannot be asked, so the record says nothing rather than something wrong.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-20")]
    #[test]
    fn tc_458_201_rules_evaluated_stays_absent_until_a_driver_declares_rules() {
        let result =
            parse_sarif(r#"{"runs":[{"tool":{"driver":{"name":"x"}},"results":[]}]}"#).unwrap();
        assert_eq!(result.rules_evaluated, None);
        assert_eq!(result.tool.as_deref(), Some("x"));
    }

    /// Rule id, level, message and location are read; the nested `rule.id`
    /// form is accepted and a result naming no rule at all is kept.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-3", "FR-034-AC-4")]
    #[test]
    fn tc_458_202_reads_rule_id_severity_message_path_and_line() {
        let result = parse_sarif(
            r#"{"runs":[{"tool":{"driver":{"name":"t"}},"results":[
                {"ruleId":"r1","level":"error","message":{"text":"m"},
                 "locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.ts"},"region":{"startLine":7}}}]},
                {"rule":{"id":"r2"}},
                {"level":"note"}
            ]}]}"#,
        )
        .unwrap();
        assert_eq!(result.findings.len(), 3);
        assert_eq!(result.findings[0].rule_id, "r1");
        assert_eq!(result.findings[0].severity.as_deref(), Some("error"));
        assert_eq!(result.findings[0].path.as_deref(), Some("a.ts"));
        assert_eq!(result.findings[0].line, Some(7));
        assert_eq!(result.findings[1].rule_id, "r2");
        assert_eq!(result.findings[2].rule_id, "unclassified");
        assert_eq!(result.findings[2].severity.as_deref(), Some("note"));
    }

    /// A log with no run proves nothing executed, and text that is not JSON is
    /// named as such rather than read as an empty scan.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-2", "FR-034-AC-5")]
    #[test]
    fn tc_458_203_refuses_a_log_with_no_run_and_text_that_is_not_json() {
        assert_eq!(
            parse_sarif(r#"{"runs":[]}"#).unwrap_err().to_string(),
            "sarif: `runs` is empty — a log with no run proves no scan executed"
        );
        assert_eq!(
            parse_sarif("{}").unwrap_err().to_string(),
            "sarif: no `runs` array — expected a SARIF 2.1.0 log"
        );
        assert!(
            parse_sarif("{")
                .unwrap_err()
                .to_string()
                .contains("not JSON"),
            "a malformed document must be named as malformed"
        );
    }

    /// `unsound`, `unmaintained` and `yanked` are distinctions cargo-audit
    /// drew; collapsing them would discard what the tool produced.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-7", "FR-034-CON-2")]
    #[test]
    fn tc_458_204_cargo_audit_keeps_each_warning_kind_as_its_own_severity() {
        let result = parse_cargo_audit(
            r#"{"database":{"advisory-count":700},
                "vulnerabilities":{"found":true,"list":[
                  {"advisory":{"id":"RUSTSEC-1","title":"t"},"package":{"name":"p","version":"1"}}]},
                "warnings":{"unmaintained":[{"advisory":{"id":"RUSTSEC-2"},"package":{"name":"q"}}],
                            "yanked":[{"advisory":{"id":"RUSTSEC-3"}}]}}"#,
        )
        .unwrap();
        assert_eq!(result.rules_evaluated, Some(700));
        assert_eq!(result.tool.as_deref(), Some("cargo-audit"));
        let severities: Vec<&str> = result
            .findings
            .iter()
            .map(|f| f.severity.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(severities, ["vulnerability", "unmaintained", "yanked"]);
        assert_eq!(result.findings[0].path.as_deref(), Some("p@1"));
        assert_eq!(result.findings[1].path.as_deref(), Some("q"));
        assert_eq!(result.findings[2].path, None);
    }

    /// A count of `-0` is a database of ZERO advisories, not an unstated count.
    #[trace("FR-034-AC-6", "FR-034-AC-20")]
    #[test]
    fn a_negative_zero_advisory_count_is_a_count_of_zero() {
        let result = parse_cargo_audit(
            r#"{"database":{"advisory-count":-0},"vulnerabilities":{"list":[]}}"#,
        )
        .unwrap();
        assert_eq!(result.rules_evaluated, Some(0));
    }

    /// A line of `-0` stays the line the result states.
    #[trace("FR-034-AC-3")]
    #[test]
    fn a_negative_zero_start_line_is_line_zero() {
        let result = parse_sarif(
            r#"{"runs":[{"results":[{"ruleId":"r","locations":[
                {"physicalLocation":{"region":{"startLine":-0}}}]}]}]}"#,
        )
        .unwrap();
        assert_eq!(result.findings[0].line, Some(0));
    }

    /// Output that is not cargo-audit's, and text that is not JSON at all.
    ///
    /// Provenance: quoin#458
    #[trace("FR-034-AC-8")]
    #[test]
    fn tc_458_205_refuses_output_that_is_not_cargo_audits() {
        assert_eq!(
            parse_cargo_audit("{}").unwrap_err().to_string(),
            "cargo-audit: no `vulnerabilities` object — expected `cargo audit --json` output"
        );
        assert!(
            parse_cargo_audit("{")
                .unwrap_err()
                .to_string()
                .contains("not JSON")
        );
    }
}
