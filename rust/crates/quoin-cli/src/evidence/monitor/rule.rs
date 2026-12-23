// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `fsl monitor` request of a session and the rule file it names.

use std::path::{Path, PathBuf};

use agent_ix_flow_monitor::{CATEGORIES, kinds};
use ix_trace_rs::implements;
use quoin_evidence::monitoring::{Rule, Watches, reading_watches_forms, watches, watches_line};
use quoin_store::attachment::sha256_hex;
use serde::Deserialize;
use serde::de::IgnoredAny;

use super::super::bounded_input;

const FORMAT: &str = "native-monitor/1";
/// The most bytes of a request or a rule file.
const LARGEST_FILE: u64 = 4 * 1024 * 1024;
/// The access rule as spec-objects-security published it up to 0.30.0, without a
/// `watches` line. The digest tells it from a copy that somebody adapted.
const PUBLISHED_WITHOUT_LINE: &str =
    "sha256:859711dec90875a0f3b163e7446c8bd15ee7cfdc70482098741bb0a3ae429ebb";

/// A `native-monitor/1` request, as far as this command accepts one. A member
/// that is not listed is refused, because it could name another file, whose
/// change nobody would see.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MonitorRequest {
    format: String,
    request: Body,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    #[serde(default)]
    models: Vec<IgnoredAny>,
    #[serde(default)]
    libraries: Vec<IgnoredAny>,
    program: Program,
    #[serde(default, rename = "clocks")]
    _clocks: Option<IgnoredAny>,
    clauses: Vec<Clause>,
    #[serde(rename = "trace")]
    _trace: Trace,
    #[serde(default, rename = "integer_division")]
    _integer_division: Option<IgnoredAny>,
    #[serde(default, rename = "deadline_ms")]
    _deadline_ms: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    source: Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    file: String,
    authority: String,
    identity: String,
    #[serde(rename = "document")]
    _document: IgnoredAny,
    #[serde(rename = "formal_revision")]
    _formal_revision: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clause {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trace {
    #[serde(rename = "kind")]
    _kind: IgnoredAny,
    #[serde(default, rename = "lower_boundary")]
    _lower_boundary: Option<IgnoredAny>,
}

/// The request and the rule file, as they were when the session began.
#[derive(Debug)]
pub(super) struct RuleFiles {
    /// Without a symbolic link, so that `fsl` and this command read one file.
    pub(super) request: PathBuf,
    file: PathBuf,
    /// The text of the rule file.
    text: String,
    pub(super) rule: Rule,
}

impl RuleFiles {
    /// Read both files.
    #[implements("FR-280-AC-13")]
    pub(super) fn read(request: &str) -> Result<Self, String> {
        let path = Path::new(request)
            .canonicalize()
            .map_err(|error| format!("--request {request}: {error}"))?;
        let refuse = |message: String| format!("--request {request}: {message}");
        let bytes = read(&path).map_err(refuse)?;
        quoin_store::parse_strict_json(&bytes).map_err(|error| refuse(error.to_string()))?;
        let read_request: MonitorRequest =
            serde_json::from_slice(&bytes).map_err(|error| refuse(error.to_string()))?;
        if read_request.format != FORMAT {
            return Err(refuse(format!("format is not {FORMAT}")));
        }
        let body = read_request.request;
        if !body.models.is_empty() || !body.libraries.is_empty() {
            return Err(refuse(
                "it names a model file or a further source file, and only the rule file is watched for changes".to_owned(),
            ));
        }
        let [clause] = body.clauses.as_slice() else {
            return Err(refuse(
                "it does not have exactly one clause; write one request for each clause and record each in its own suite".to_owned(),
            ));
        };
        let source = body.program.source;
        let file = path.parent().unwrap_or(&path).join(&source.file);
        let rule = read(&file).map_err(|error| refuse(format!("rule file {error}")))?;
        let digest_of_rule = digest(&rule);
        let text = String::from_utf8(rule)
            .map_err(|_| refuse(format!("rule file {} is not UTF-8 text", file.display())))?;
        Ok(Self {
            text,
            rule: Rule {
                authority: source.authority,
                identity: source.identity,
                clause: clause.name.clone(),
                digest: digest_of_rule,
                request_digest: digest(&bytes),
            },
            request: path,
            file,
        })
    }

    /// What the rule has to check. The rule file has to say it, about readings
    /// when the session reads them and about categories when it does not.
    #[implements("FR-280-AC-50", "FR-292-AC-9")]
    pub(super) fn watches(&self, of_readings: bool) -> Result<Watches, String> {
        let clause = &self.rule.clause;
        let refuse = |fault: &str| Err(format!("rule file {}: {fault}", self.file.display()));
        let how = || {
            if of_readings {
                let [any, with] = reading_watches_forms(clause);
                format!("add the line \"{any}\", or \"{with}\"")
            } else {
                self.how_to_get_a_line().unwrap_or_else(|error| error)
            }
        };
        match watches(&self.text, clause) {
            Ok(Some(watches)) if watches.is_about_readings() == of_readings => Ok(watches),
            Ok(Some(_)) => {
                let (found, read) = if of_readings {
                    ("categories", "readings")
                } else {
                    ("readings", "accesses or writes")
                };
                refuse(&format!(
                    "the `watches` line of the clause {clause} is about {found}, and the session reads {read}; in its place, {}",
                    how()
                ))
            }
            Ok(None) => refuse(&format!(
                "no `watches` line says what the clause {clause} has to check; {}",
                how()
            )),
            Err(error) => refuse(&format!("{error}; correct that line")),
        }
    }

    /// The way to a `watches` line. A new copy of the file would take back what its
    /// owner changed in it, so only the published text itself is to be replaced.
    #[implements("FR-280-AC-50")]
    fn how_to_get_a_line(&self) -> Result<String, String> {
        if self.rule.digest == PUBLISHED_WITHOUT_LINE {
            return Ok(
                "update spec-objects-security to a release after 0.30.0, whose rule has the line"
                    .to_owned(),
            );
        }
        let clause = &self.rule.clause;
        let line = |categories: &[&str]| {
            watches_line(clause, categories).map_err(|error| error.to_string())
        };
        let add = format!(
            "add the line \"{}\" with only the categories that the rule is about, or \"{}\" when it is about every subject event",
            line(&CATEGORIES)?,
            line(&[])?
        );
        Ok(if kinds(clause).is_some() {
            format!(
                "write the rule again with quoin evidence monitor-rule, or, when you changed it by hand, {add}"
            )
        } else {
            add
        })
    }

    /// Whether both files still have the content they had at the start.
    #[implements("FR-280-AC-7")]
    pub(super) fn are_unchanged(&self) -> bool {
        let is_still =
            |path: &Path, expected: &str| read(path).is_ok_and(|b| digest(&b) == expected);
        is_still(&self.file, &self.rule.digest)
            && is_still(&self.request, &self.rule.request_digest)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let shown = path.display();
    // A pipe would block, and a second read of it gives something else.
    if !path.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(format!("{shown} is no readable file"));
    }
    let path = path
        .to_str()
        .ok_or_else(|| format!("{shown} is not a UTF-8 path"))?;
    bounded_input(path, LARGEST_FILE)
}
