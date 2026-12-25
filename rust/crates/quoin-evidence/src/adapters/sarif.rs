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
use serde_json::Value;

use super::shape::{Members, no_repeated_member};
use super::{FindingResult, UNCLASSIFIED, UnrepresentedResult, lockfile};
use crate::error::EvidenceError;
use crate::types::Finding;

const SARIF: Members<'static> = Members::of("sarif");
const AUDIT: Members<'static> = Members::of("cargo-audit");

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
/// external results, and a member of another type than the format gives it.
#[implements(
    "FR-034-AC-3",
    "FR-034-AC-28",
    "FR-034-AC-30",
    "FR-034-AC-33",
    "FR-034-AC-35",
    "FR-034-AC-39",
    "FR-033-AC-45"
)]
pub fn parse_sarif(raw: &str) -> Result<FindingResult, EvidenceError> {
    no_repeated_member(raw, refuse_sarif)?;
    let log = quoin_store::parse_external(raw.as_bytes())
        .map_err(|error| refuse_sarif(format!("input is not JSON: {error}")))?;
    let runs = SARIF
        .objects(&log, "runs")?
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
    for part in listed(SARIF, &log, "inlineExternalProperties")? {
        for member in ["results", "invocations"] {
            let path = format!("inlineExternalProperties.{member}");
            if !listed(SARIF, part, &path)?.is_empty() {
                return Err(refuse_sarif(
                    "`inlineExternalProperties` holds results or invocations outside `runs`, which quoin does not read; write the log with them in its runs",
                ));
            }
        }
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
        let members = SARIF.at(&label);
        let tool = Tool::read(members, run)?;
        notes.extend(refuse_unfinished(members, &label, run, &tool)?);
        for invocation in listed(members, run, "invocations")? {
            for (level, message) in notifications(members, invocation, &tool)? {
                unrepresented.push(UnrepresentedResult {
                    symbol: tool.name.clone().unwrap_or_else(|| label.clone()),
                    state: level,
                    reason: message,
                });
            }
        }
        let rules = tool.rule_count(members)?;
        if let Some(count) = rules {
            rules_evaluated = Some(rules_evaluated.unwrap_or(0).saturating_add(count));
        }
        let results = members.list(run, "results")?.ok_or_else(|| {
            refuse_sarif(format!(
                "{label} has no `results` array — a scan that ran and found nothing states an empty one"
            ))
        })?;
        let mut places = Places::default();
        for (index, result) in results.iter().enumerate() {
            let label = format!("{label}, result {}", index.saturating_add(1));
            let members = SARIF.at(&label);
            let finding = sarif_finding(members, result, &tool)?;
            places.count(listed(members, result, "locations")?.len(), &finding);
            findings.push(finding);
        }
        unrepresented.extend(places.named(&label, tool.name.as_deref()));
        if results.is_empty() && rules.is_none() {
            notes.push(format!(
                "{label} of {} declares no rules and has no results, so the report does not say what was checked",
                tool.name.as_deref().unwrap_or("a tool without a name")
            ));
        }
        tools.extend(tool.name);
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

/// The level of a result for which nothing states one.
const DEFAULT_LEVEL: &str = "warning";

fn refuse_sarif(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("sarif", message)
}

/// The list of objects that `path` ends with, empty where it is absent.
fn listed<'a>(
    members: Members<'_>,
    object: &'a Value,
    path: &str,
) -> Result<&'a [Value], EvidenceError> {
    Ok(members.objects(object, path)?.unwrap_or_default())
}

/// The results whose locations the record does not hold whole.
#[derive(Default)]
struct Places {
    further: u64,
    without_file: u64,
}

impl Places {
    fn count(&mut self, stated: usize, finding: &Finding) {
        self.further = self.further.saturating_add(u64::from(stated > 1));
        let lost = stated > 0 && finding.path.is_none();
        self.without_file = self.without_file.saturating_add(u64::from(lost));
    }

    /// Each count above zero in words, for the run `label` of `tool`.
    #[implements("FR-034-AC-41", "FR-034-AC-45")]
    fn named(&self, label: &str, tool: Option<&str>) -> Vec<UnrepresentedResult> {
        let (further, without_file) = (self.further, self.without_file);
        [
            (
                further,
                "further locations",
                format!(
                    "{label} has results with more than one location: {further}; the record holds the first location of each"
                ),
            ),
            (
                without_file,
                "location without a file",
                format!(
                    "{label} has results with a first location that names no file: {without_file}; the record holds them without a path"
                ),
            ),
        ]
        .into_iter()
        .filter(|(count, _, _)| *count > 0)
        .map(|(_, state, reason)| UnrepresentedResult {
            symbol: tool.unwrap_or(label).to_owned(),
            state: state.to_owned(),
            reason,
        })
        .collect()
    }
}

/// How a log names a rule or a notification: by its id, or by its place in the
/// list of a tool component.
struct Reference<'a> {
    id: Option<&'a str>,
    place: Option<i64>,
    component: Option<&'a Value>,
}

/// The tool of a run: its driver and its extensions, which are components.
struct Tool<'a> {
    driver: Option<&'a Value>,
    extensions: &'a [Value],
    name: Option<String>,
    /// The invocations of the run, which can configure the rules of the tool.
    invocations: &'a [Value],
    /// The files of the run, which a location can name by their place.
    artifacts: &'a [Value],
}

impl<'a> Tool<'a> {
    fn read(members: Members<'_>, run: &'a Value) -> Result<Self, EvidenceError> {
        let invocations = listed(members, run, "invocations")?;
        let artifacts = listed(members, run, "artifacts")?;
        let Some(tool) = members.object(run, "tool")? else {
            return Ok(Self {
                driver: None,
                extensions: &[],
                name: None,
                invocations,
                artifacts,
            });
        };
        let driver = members.object(tool, "tool.driver")?;
        let mut name = None;
        if let Some(driver) = driver {
            let version = members.text(driver, "tool.driver.version")?;
            name = members
                .name(driver, "tool.driver.name")?
                .map(|name| match version {
                    Some(version) => format!("{name} {version}"),
                    None => name.to_owned(),
                });
        }
        Ok(Self {
            driver,
            extensions: listed(members, tool, "tool.extensions")?,
            name,
            invocations,
            artifacts,
        })
    }

    fn components(&self) -> impl Iterator<Item = &'a Value> + use<'a> {
        self.driver.into_iter().chain(self.extensions)
    }

    /// The number of rules that the components declare, where one of them
    /// declares any list of rules.
    fn rule_count(&self, members: Members<'_>) -> Result<Option<u64>, EvidenceError> {
        let mut total: Option<u64> = None;
        for component in self.components() {
            if let Some(rules) = members.objects(component, "tool component.rules")? {
                let count = u64::try_from(rules.len()).unwrap_or(u64::MAX);
                total = Some(total.unwrap_or(0).saturating_add(count));
            }
        }
        Ok(total)
    }

    /// The text of a message: its own, or the one that its `id` names in the
    /// entry `named` of the components' `list`, or in the messages that a
    /// component states for all of them. An id without a text is named.
    #[implements("FR-034-AC-41")]
    fn message(
        &self,
        members: Members<'_>,
        message: &Value,
        path: &str,
        list: &str,
        named: &Reference<'a>,
    ) -> Result<Option<String>, EvidenceError> {
        let text = members.name(message, &format!("{path}.text"))?;
        let markdown = members.name(message, &format!("{path}.markdown"))?;
        let id = members.name(message, &format!("{path}.id"))?;
        let arguments = members.texts(message, &format!("{path}.arguments"))?;
        if let Some(text) = text.or(markdown) {
            return Ok(Some(filled(text, &arguments)));
        }
        let Some(id) = id else {
            return Ok(None);
        };
        let text = self.message_string(members, list, named, id)?;
        Ok(Some(text.map_or_else(
            || format!("message id {id}"),
            |text| filled(text, &arguments),
        )))
    }

    fn message_string(
        &self,
        members: Members<'_>,
        list: &str,
        named: &Reference<'a>,
        id: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        if let Some(entry) = self.descriptor(members, list, named)? {
            let strings = format!("tool component.{list}.messageStrings");
            let text = stated_text(members, entry, &strings, id)?;
            if text.is_some() {
                return Ok(text);
            }
        }
        for component in self.components() {
            let text = stated_text(
                members,
                component,
                "tool component.globalMessageStrings",
                id,
            )?;
            if text.is_some() {
                return Ok(text);
            }
        }
        Ok(None)
    }

    /// The entry of the components' `list` that `named` means: the one at its
    /// place, else the one with its id, else the nearest parent of this id. Of
    /// two with the same id, the one of the named component goes first.
    #[implements("FR-034-AC-42")]
    fn descriptor(
        &self,
        members: Members<'_>,
        list: &str,
        named: &Reference<'a>,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        let path = format!("tool component.{list}");
        let id_path = format!("{path}.id");
        let place = named.place.and_then(|place| usize::try_from(place).ok());
        if let (Some(component), Some(place)) = (named.component, place)
            && let Some(entry) = listed(members, component, &path)?.get(place)
        {
            let name = members.name(entry, &id_path)?;
            // A place that contradicts the id is no better than none.
            if name
                .zip(named.id)
                .is_none_or(|(name, id)| describes(name, id))
            {
                return Ok(Some(entry));
            }
        }
        let Some(id) = named.id else {
            return Ok(None);
        };
        let mut nearest: Option<(usize, &'a Value)> = None;
        for component in named.component.into_iter().chain(self.components()) {
            for entry in listed(members, component, &path)? {
                let Some(name) = members.name(entry, &id_path)? else {
                    continue;
                };
                if describes(name, id) && nearest.is_none_or(|(length, _)| name.len() > length) {
                    nearest = Some((name.len(), entry));
                }
            }
        }
        Ok(nearest.map(|(_, entry)| entry))
    }

    /// The id that `named` states, else the one of the entry at its place.
    fn id_of(
        &self,
        members: Members<'_>,
        list: &str,
        named: &Reference<'a>,
    ) -> Result<Option<&'a str>, EvidenceError> {
        if named.id.is_some() {
            return Ok(named.id);
        }
        match self.descriptor(members, list, named)? {
            Some(entry) => members.name(entry, &format!("tool component.{list}.id")),
            None => Ok(None),
        }
    }

    /// The reference `object` to an entry of the components' `list`.
    fn reference(
        &self,
        members: Members<'_>,
        list: &str,
        object: &'a Value,
        path: &str,
    ) -> Result<Reference<'a>, EvidenceError> {
        let component = match members.object(object, &format!("{path}.toolComponent"))? {
            Some(reference) => self.named(members, reference)?,
            None => self.driver,
        };
        let mut named = Reference {
            id: members.name(object, &format!("{path}.id"))?,
            place: members.integer(object, &format!("{path}.index"))?,
            component,
        };
        named.id = self.id_of(members, list, &named)?;
        Ok(named)
    }

    /// The rule a result names, by `ruleId` and `ruleIndex` or by `rule`.
    #[implements("FR-034-AC-4")]
    fn rule(
        &self,
        members: Members<'_>,
        result: &'a Value,
    ) -> Result<Reference<'a>, EvidenceError> {
        let id = members.name(result, "ruleId")?;
        // `-1` is the default of the format for "no index".
        let place = members
            .integer(result, "ruleIndex")?
            .filter(|place| *place >= 0);
        let nested = match members.object(result, "rule")? {
            Some(rule) => self.reference(members, "rules", rule, "rule")?,
            None => Reference {
                id: None,
                place: None,
                component: self.driver,
            },
        };
        let mut rule = Reference {
            id: id.or(nested.id),
            place: place.or(nested.place),
            component: nested.component,
        };
        rule.id = self.id_of(members, "rules", &rule)?;
        Ok(rule)
    }

    /// The path of the file that a location names: its own `uri`, or the one of
    /// the file at its `index` in the files of the run.
    #[implements("FR-034-AC-45")]
    fn file(
        &self,
        members: Members<'_>,
        artifact: &'a Value,
        path: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        let uri = members.name(artifact, &format!("{path}.uri"))?;
        let place = members.integer(artifact, &format!("{path}.index"))?;
        if uri.is_some() {
            return Ok(uri);
        }
        let Some(file) = place
            .and_then(|place| usize::try_from(place).ok())
            .and_then(|place| self.artifacts.get(place))
        else {
            return Ok(None);
        };
        match members.object(file, "artifacts.location")? {
            Some(location) => members.name(location, "artifacts.location.uri"),
            None => Ok(None),
        }
    }

    /// The level of a result, in the order of SARIF 2.1.0, section 3.27.10: its
    /// own, `none` for a `kind` other than `fail`, an override of its invocation,
    /// the default of its rule, `warning`.
    #[implements("FR-034-AC-42")]
    fn level(
        &self,
        members: Members<'_>,
        result: &Value,
        rule: &Reference<'a>,
    ) -> Result<String, EvidenceError> {
        let kind = members.name(result, "kind")?;
        if let Some(level) = members.name(result, "level")? {
            return Ok(level.to_owned());
        }
        if kind.is_some_and(|kind| kind != "fail") {
            return Ok("none".to_owned());
        }
        let entry = self.descriptor(members, "rules", rule)?;
        if let Some(level) = self.overridden_level(members, result, rule, entry)? {
            return Ok(level.to_owned());
        }
        let path = "tool component.rules.defaultConfiguration";
        if let Some(entry) = entry
            && let Some(configuration) = members.object(entry, path)?
            && let Some(level) = members.name(configuration, &format!("{path}.level"))?
        {
            return Ok(level.to_owned());
        }
        Ok(DEFAULT_LEVEL.to_owned())
    }

    /// The level that the invocation of a result sets for `rule`, which `entry`
    /// describes. A result that names no invocation comes from the only one of
    /// its run.
    fn overridden_level(
        &self,
        members: Members<'_>,
        result: &Value,
        rule: &Reference<'a>,
        entry: Option<&'a Value>,
    ) -> Result<Option<&'a str>, EvidenceError> {
        let stated = match members.object(result, "provenance")? {
            Some(provenance) => members.integer(provenance, "provenance.invocationIndex")?,
            None => None,
        };
        // `-1` is the default of the format for "no index".
        let invocation = match (stated.filter(|index| *index >= 0), self.invocations) {
            (None, [only]) => Some(only),
            (None, _) => None,
            (Some(index), all) => usize::try_from(index).ok().and_then(|index| all.get(index)),
        };
        let Some(invocation) = invocation else {
            return Ok(None);
        };
        let path = "invocations.ruleConfigurationOverrides";
        let mut nearest: Option<(usize, &'a str)> = None;
        for set in listed(members, invocation, path)? {
            let (Some(descriptor), Some(configuration)) = (
                members.object(set, &format!("{path}.descriptor"))?,
                members.object(set, &format!("{path}.configuration"))?,
            ) else {
                continue;
            };
            let set =
                self.reference(members, "rules", descriptor, &format!("{path}.descriptor"))?;
            let same = match (self.descriptor(members, "rules", &set)?, entry) {
                (Some(set), Some(entry)) => std::ptr::eq(set, entry),
                _ => set.id.is_some(),
            };
            // With `a` and `a/b` set, the second one counts for `a/b`.
            let length = match (set.id, rule.id) {
                (Some(set), Some(rule)) => describes(set, rule).then_some(set.len()),
                (None, None) => Some(0),
                _ => None,
            };
            let level = members.name(configuration, &format!("{path}.configuration.level"))?;
            if let (true, Some(level), Some(length)) = (same, level, length)
                && nearest.is_none_or(|(other, _)| length > other)
            {
                nearest = Some((length, level));
            }
        }
        Ok(nearest.map(|(_, level)| level))
    }

    /// The component that a `toolComponent` reference names: an extension by
    /// index, or any component by guid or name. A reference that names nothing
    /// means the driver.
    fn named(
        &self,
        members: Members<'_>,
        reference: &Value,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        if let Some(index) = members
            .integer(reference, "rule.toolComponent.index")?
            .and_then(|index| usize::try_from(index).ok())
        {
            return Ok(self.extensions.get(index));
        }
        for member in ["guid", "name"] {
            let path = format!("rule.toolComponent.{member}");
            if let Some(wanted) = members.name(reference, &path)? {
                return Ok(self.components().find(|component| {
                    component.get(member).and_then(Value::as_str) == Some(wanted)
                }));
            }
        }
        Ok(self.driver)
    }
}

/// Whether the entry `name` describes `id`: `CA1000/1` is a part of the rule
/// `CA1000`.
fn describes(name: &str, id: &str) -> bool {
    id.strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The text of the entry `id` in the map of messages that `path` ends with.
fn stated_text<'a>(
    members: Members<'_>,
    object: &'a Value,
    path: &str,
    id: &str,
) -> Result<Option<&'a str>, EvidenceError> {
    let Some(entry) = members
        .object(object, path)?
        .and_then(|strings| strings.get(id))
    else {
        return Ok(None);
    };
    let text = members.name(entry, &format!("{path}.text"))?;
    Ok(text.or(members.name(entry, &format!("{path}.markdown"))?))
}

/// `text` with its placeholders `{0}`, `{1}` replaced by the arguments. A
/// doubled brace stands for one. Without arguments the text has no placeholder.
fn filled(text: &str, arguments: &[&str]) -> String {
    if arguments.is_empty() {
        return text.to_owned();
    }
    let mut done = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let (before, from) = rest.split_at(at);
        done.push_str(before);
        if let Some(after) = from.strip_prefix("{{") {
            done.push('{');
            rest = after;
        } else if let Some(after) = from.strip_prefix("}}") {
            done.push('}');
            rest = after;
        } else if let Some((argument, after)) = placeholder(from, arguments) {
            done.push_str(argument);
            rest = after;
        } else {
            let mut letters = from.chars();
            done.extend(letters.next());
            rest = letters.as_str();
        }
    }
    done.push_str(rest);
    done
}

/// The argument that the placeholder at the start of `text` names, and the text
/// after it.
fn placeholder<'a>(text: &'a str, arguments: &[&'a str]) -> Option<(&'a str, &'a str)> {
    let inner = text.strip_prefix('{')?;
    let (number, after) = inner.split_at(inner.find(|letter: char| !letter.is_ascii_digit())?);
    let argument = arguments.get(number.parse::<usize>().ok()?)?;
    Some((argument, after.strip_prefix('}')?))
}

/// Refuse a run that states that it failed or that its results are in another
/// file, with the words of the report. The answer is a note for each invocation
/// that does not say whether it succeeded, which the format demands.
#[implements("FR-034-AC-28", "FR-034-AC-35")]
fn refuse_unfinished(
    members: Members<'_>,
    label: &str,
    run: &Value,
    tool: &Tool<'_>,
) -> Result<Vec<String>, EvidenceError> {
    let mut notes = Vec::new();
    for invocation in listed(members, run, "invocations")? {
        let succeeded = members.flag(invocation, "invocations.executionSuccessful")?;
        let mut said: Vec<String> = succeeded
            .map(|stated| format!("executionSuccessful {stated}"))
            .into_iter()
            .collect();
        if let Some(code) = members.integer(invocation, "invocations.exitCode")? {
            said.push(format!("exitCode {code}"));
        }
        said.extend(
            members
                .name(invocation, "invocations.exitCodeDescription")?
                .map(ToOwned::to_owned),
        );
        let signal = members
            .integer(invocation, "invocations.exitSignalNumber")?
            .filter(|number| *number != 0)
            .map(|number| format!("exitSignalNumber {number}"));
        let stopped: Vec<String> = [
            members.name(invocation, "invocations.exitSignalName")?,
            members.name(invocation, "invocations.processStartFailureMessage")?,
        ]
        .into_iter()
        .flatten()
        .map(ToOwned::to_owned)
        .chain(signal)
        .collect();
        if succeeded == Some(false) || !stopped.is_empty() {
            said.extend(stopped);
            said.extend(
                notifications(members, invocation, tool)?
                    .into_iter()
                    .map(|(level, message)| format!("{level}: {message}")),
            );
            return Err(refuse_sarif(format!(
                "{label} says that the scan did not succeed ({}); a failed scan proves nothing about what it did not reach",
                said.join("; ")
            )));
        }
        if succeeded.is_none() {
            let stated = if said.is_empty() {
                String::new()
            } else {
                format!(" ({})", said.join("; "))
            };
            notes.push(format!(
                "{label} does not say whether the scan succeeded{stated}"
            ));
        }
    }
    let Some(external) = members.object(run, "externalPropertyFileReferences")? else {
        return Ok(notes);
    };
    for member in ["results", "invocations"] {
        let path = format!("externalPropertyFileReferences.{member}");
        let files = listed(members, external, &path)?;
        if !files.is_empty() {
            let mut named = Vec::new();
            for file in files {
                if let Some(location) = members.object(file, &format!("{path}.location"))? {
                    named.extend(members.name(location, &format!("{path}.location.uri"))?);
                }
            }
            return Err(refuse_sarif(format!(
                "{label} keeps its {member} in another file ({}), which quoin does not read; write the log with them inline",
                named.join(", ")
            )));
        }
    }
    Ok(notes)
}

/// The error and warning notifications of one invocation: level and text.
/// `warning` is the level of a notification that states none.
#[implements("FR-034-AC-30")]
fn notifications<'a>(
    members: Members<'_>,
    invocation: &'a Value,
    tool: &Tool<'a>,
) -> Result<Vec<(String, String)>, EvidenceError> {
    let mut stated = Vec::new();
    for list in [
        "toolExecutionNotifications",
        "toolConfigurationNotifications",
    ] {
        let path = format!("invocations.{list}");
        for notification in listed(members, invocation, &path)? {
            let level = members
                .name(notification, &format!("{path}.level"))?
                .unwrap_or("warning");
            if matches!(level, "note" | "none") {
                continue;
            }
            let place = format!("{path}.descriptor");
            let named = match members.object(notification, &place)? {
                Some(descriptor) => tool.reference(members, "notifications", descriptor, &place)?,
                None => Reference {
                    id: None,
                    place: None,
                    component: None,
                },
            };
            let place = format!("{path}.exception");
            let exception = match members.object(notification, &place)? {
                Some(exception) => members.name(exception, &format!("{place}.message"))?,
                None => None,
            };
            let place = format!("{path}.message");
            let said = match members.object(notification, &place)? {
                Some(message) => tool.message(members, message, &place, "notifications", &named)?,
                None => None,
            };
            // The exception says more than the id of the descriptor.
            let said = said.or_else(|| exception.or(named.id).map(ToOwned::to_owned));
            stated.push((
                level.to_owned(),
                said.unwrap_or_else(|| "no text".to_owned()),
            ));
        }
    }
    Ok(stated)
}

/// One SARIF result as a finding.
#[implements("FR-034-AC-4", "FR-034-AC-39", "FR-034-AC-41", "FR-034-AC-42")]
fn sarif_finding<'a>(
    members: Members<'_>,
    result: &'a Value,
    tool: &Tool<'a>,
) -> Result<Finding, EvidenceError> {
    let rule = tool.rule(members, result)?;
    let mut finding = Finding::new(rule.id.unwrap_or(UNCLASSIFIED));
    finding.severity = Some(tool.level(members, result, &rule)?);
    finding.closed = closed(members, result)?;
    if let Some(message) = members.object(result, "message")? {
        finding.message = tool.message(members, message, "message", "rules", &rule)?;
    }
    let Some(location) = listed(members, result, "locations")?.first() else {
        return Ok(finding);
    };
    let path = "locations[0].physicalLocation";
    let Some(location) = members.object(location, path)? else {
        return Ok(finding);
    };
    if let Some(artifact) = members.object(location, &format!("{path}.artifactLocation"))? {
        finding.path = tool
            .file(members, artifact, &format!("{path}.artifactLocation"))?
            .map(ToOwned::to_owned);
    }
    if let Some(region) = members.object(location, &format!("{path}.region"))? {
        // Lines count from 1. A negative number is how some tools write that
        // they know no line.
        finding.line = members
            .integer(region, &format!("{path}.region.startLine"))?
            .and_then(|line| u64::try_from(line).ok());
    }
    Ok(finding)
}

/// Why the result is not open: its kind when that states no problem, or `suppressed` when
/// every suppression is accepted. SARIF reads an absent status as accepted.
#[implements("FR-034-AC-39", "FR-034-AC-44")]
fn closed(members: Members<'_>, result: &Value) -> Result<Option<String>, EvidenceError> {
    let kind = members.name(result, "kind")?;
    if let Some(kind @ ("pass" | "notApplicable" | "informational")) = kind {
        return Ok(Some(kind.to_owned()));
    }
    let suppressions = listed(members, result, "suppressions")?;
    let mut accepted = !suppressions.is_empty();
    for suppression in suppressions {
        let status = members.name(suppression, "suppressions.status")?;
        accepted &= status.is_none_or(|status| status == "accepted");
    }
    Ok(accepted.then(|| "suppressed".to_owned()))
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
/// that read a lock file without packages, and a member of another type than
/// the tool writes.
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
    "FR-034-AC-37",
    "FR-034-AC-39",
    "FR-033-AC-45"
)]
pub(super) fn cargo_audit_scan(
    raw: &str,
    lockfile: Option<&str>,
) -> Result<FindingResult, EvidenceError> {
    no_repeated_member(raw, refuse_audit)?;
    let report = quoin_store::parse_external(raw.as_bytes())
        .map_err(|error| refuse_audit(format!("input is not JSON: {error}")))?;
    let vulnerabilities = AUDIT.object(&report, "vulnerabilities")?.ok_or_else(|| {
        refuse_audit("no `vulnerabilities` object — expected `cargo audit --json` output")
    })?;
    let listed = AUDIT
        .objects(vulnerabilities, "vulnerabilities.list")?
        .ok_or_else(|| refuse_audit("`vulnerabilities` has no `list` array"))?;
    let held = u64::try_from(listed.len()).unwrap_or(u64::MAX);
    if let Some(count) = AUDIT
        .count(vulnerabilities, "vulnerabilities.count")?
        .filter(|count| *count > held)
    {
        return Err(refuse_audit(format!(
            "`vulnerabilities` counts {count} but lists {held} — the report is not complete"
        )));
    }
    if AUDIT.flag(vulnerabilities, "vulnerabilities.found")? == Some(true) && listed.is_empty() {
        return Err(refuse_audit(
            "`vulnerabilities` says found: true but lists none — the report is not complete",
        ));
    }

    let dependencies = dependency_count(&report)?;
    let limits = audit_limits(&report)?;
    let rules_evaluated = match AUDIT.object(&report, "database")? {
        Some(database) => AUDIT.count(database, "database.advisory-count")?,
        None => None,
    };

    let mut findings: Vec<Finding> = Vec::new();
    for entry in listed {
        findings.push(audit_finding(
            "vulnerabilities.list",
            entry,
            "vulnerability",
        )?);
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
    match AUDIT.stated(&report, "warnings")? {
        None => {}
        // An older release writes an empty list where it has no warnings.
        Some(Value::Array(warnings)) if warnings.is_empty() => {}
        Some(Value::Object(warnings)) => {
            for kind in warning_kind_order(raw, warnings) {
                let path = format!("warnings.{kind}");
                let Some(entries) = warnings.get(&kind) else {
                    continue;
                };
                for entry in AUDIT.each_object(entries, &path)? {
                    findings.push(audit_finding(&path, entry, &kind)?);
                }
            }
        }
        Some(warnings) => return Err(AUDIT.wrong("warnings", "an object", warnings)),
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
        rules_evaluated,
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
    let Some(lockfile) = AUDIT.object(report, "lockfile")? else {
        return Ok(None);
    };
    let count = AUDIT.count(lockfile, "lockfile.dependency-count")?;
    if count == Some(0) {
        return Err(refuse_audit(
            "`lockfile.dependency-count` is 0, so the run read no package and proves nothing",
        ));
    }
    Ok(count)
}

/// The kinds of advisories without a vulnerability that cargo-audit reports as
/// warnings, unless its setting names fewer.
const INFORMATIONAL: [&str; 3] = ["unmaintained", "unsound", "notice"];

/// The settings by which a run left advisories out, each as a note.
#[implements("FR-034-AC-34")]
fn audit_limits(report: &Value) -> Result<Vec<String>, EvidenceError> {
    let Some(settings) = AUDIT.object(report, "settings")? else {
        return Ok(Vec::new());
    };
    let note = |name: &str, value: &Value| {
        format!(
            "the run was limited by its setting `{name}`: {value}; what this left out is not in the report"
        )
    };
    let mut limits = Vec::new();
    for name in ["ignore", "severity", "target_arch", "target_os"] {
        let path = format!("settings.{name}");
        if let Some(value) = AUDIT.stated(settings, &path)?
            && value.as_array().is_none_or(|list| !list.is_empty())
        {
            limits.push(note(name, value));
        }
    }
    let path = "settings.informational_warnings";
    if let Some(value) = AUDIT.stated(settings, path)? {
        let kinds = AUDIT.texts(settings, path)?;
        if !INFORMATIONAL.iter().all(|kind| kinds.contains(kind)) {
            limits.push(note("informational_warnings", value));
        }
    }
    Ok(limits)
}

fn refuse_audit(message: impl Into<String>) -> EvidenceError {
    EvidenceError::adapter("cargo-audit", message)
}

/// One `vulnerabilities` or `warnings` entry as a finding. A `yanked` warning
/// has no advisory, so it is kept as [`UNCLASSIFIED`] with its kind.
fn audit_finding(path: &str, entry: &Value, severity: &str) -> Result<Finding, EvidenceError> {
    let mut finding = Finding::new(UNCLASSIFIED);
    if let Some(advisory) = AUDIT.object(entry, &format!("{path}.advisory"))? {
        if let Some(id) = AUDIT.name(advisory, &format!("{path}.advisory.id"))? {
            finding = Finding::new(id);
        }
        finding.message = AUDIT
            .text(advisory, &format!("{path}.advisory.title"))?
            .map(ToOwned::to_owned);
    }
    finding.severity = Some(severity.to_owned());
    if let Some(package) = AUDIT.object(entry, &format!("{path}.package"))? {
        let version = AUDIT.text(package, &format!("{path}.package.version"))?;
        finding.path = AUDIT
            .text(package, &format!("{path}.package.name"))?
            .map(|name| match version {
                Some(version) => format!("{name}@{version}"),
                None => name.to_owned(),
            });
    }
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
