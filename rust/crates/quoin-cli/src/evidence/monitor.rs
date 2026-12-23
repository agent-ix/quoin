// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence monitor`: read numbered events, run `fsl monitor` once on
//! each window, and record one monitoring session (FR-280).
//!
//! The rules of a session are `quoin_evidence::monitoring`. This is what they
//! leave out: the input, the clock, the signals and the processes. No content of
//! an event leaves it, except to the stdin of `fsl`.

mod process;
mod reader;
mod rule;
mod run;
mod signals;
mod summary;

use std::ffi::OsString;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    Contracts, DifferingKind, End, Limits, Line, Moment, Period, Plan, Record, SESSION_ADAPTER,
    Session, SessionEvents, SessionIdentity, SessionKey, SessionOutcome, SessionResult,
    read_result, session_run, session_tool,
};
use quoin_evidence::source::DiskEvidence;
use quoin_evidence::store::{SuiteSubject, check_session_suite, validate_run_record};
use quoin_store::attachment::sha256_hex;
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;

use self::reader::{Next, Reader, Received};
use self::rule::RuleFiles;
use self::run::Monitor;
use self::signals::Signals;
use self::summary::Notes;
use super::{canonical_timestamp, json_arg, repo_arg, required};
use crate::core_runtime::invoke;

/// How long to wait for a line between two looks at the signals and the clock.
const LOOK: Duration = Duration::from_millis(50);

const ACCESS: &str = "access";
const SINK_WRITE: &str = "sink-write";

const ABOUT: &str = "Run fsl monitor on numbered events and record one monitoring session";
const LONG_ABOUT: &str = "Run fsl monitor on numbered events and record one monitoring session.

Reads numbered events from stdin or a file, one on each line, runs `fsl monitor` once on each window that a window close ends, and records one run with its monitoring-session-result/v1 document. The record says what the session covered, so that silence is not read as compliance.

With --record access the events are numbered-monitor-event/v1. With --record sink-write they are numbered-sink-event/v1, and the rule is one that `quoin evidence monitor-rule` wrote: its clause name states the kinds of sink that it is about.

Exit code 0 is a recorded pass. Exit code 1 is every other recorded outcome (violation, incomplete, nothing observed that the rule is about) and a refusal, which records nothing. Each window with a violation is named on stderr at once.

The first interrupt stops the reading, judges the windows received so far and records the session. The second also stops the monitor that is running.";

pub(super) fn command() -> Command {
    let argument = |name: &'static str, value: &'static str, help: &'static str| {
        Arg::new(name).long(name).value_name(value).help(help)
    };
    Command::new("monitor")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .arg(argument("suite", "SUITE", "Suite that holds the sessions of one source, one rule and one criterion, and nothing else.").required(true))
        .arg(argument("source", "NAME", "Source of the events, from the configuration of the deployment. An event of another source is refused.").required(true))
        .arg(argument("request", "FILE", "native-monitor/1 request with one clause. It names the rule file.").required(true))
        .arg(argument("discharges", "ID", "The one criterion that the rule checks.").required(true))
        .arg(
            argument("record", "RECORD", "What the events state: accesses to records, or writes to data sinks.")
                .value_parser([ACCESS, SINK_WRITE])
                .default_value(ACCESS),
        )
        .arg(argument("input", "FILE", "File of numbered events. Without it, or with -, they come from stdin."))
        .arg(
            Arg::new("join")
                .long("join")
                .action(ArgAction::SetTrue)
                .help("The stream was already running: begin after the next window close. Not with a file."),
        )
        .arg(argument("from", "TIME", "Start of the period asked for, as an RFC 3339 time. Needs --to. Required on stdin."))
        .arg(argument("to", "TIME", "End of the period asked for. The session ends at the first window close that reaches it. Needs --from. Required on stdin."))
        .arg(argument("grace", "SECONDS", "How long after --to to wait for that window close. Only on stdin. Default 300."))
        .arg(argument("fsl", "PATH", "The fsl executable. Without it, fsl is looked up on PATH."))
        .arg(repo_arg().help("Repository root."))
        .arg(argument("module", "DIR", "Module directory supplying the traceability model."))
        .arg(json_arg().help("Emit the two record paths and the document as JSON."))
}

/// Where the events come from.
enum Input {
    Stdin,
    File(String),
}

/// What the arguments ask for, checked against each other.
struct Asked {
    input: Input,
    period: Option<Period>,
    join: bool,
    grace: Duration,
}

impl Asked {
    #[implements("FR-280-AC-13")]
    fn read(arguments: &ArgMatches) -> Result<Self, String> {
        let text = |name: &str| arguments.get_one::<String>(name);
        let input = match text("input").map(String::as_str) {
            None | Some("-") => Input::Stdin,
            Some(path) => Input::File(path.to_owned()),
        };
        let moment = |name: &str| {
            text(name)
                .map(|value| {
                    Moment::parse(value)
                        .ok_or_else(|| format!("--{name} {value}: no RFC 3339 time with an offset"))
                })
                .transpose()
        };
        let period = match (moment("from")?, moment("to")?) {
            (None, None) => None,
            (Some(start), Some(end)) if end < start => {
                return Err("--to is before --from".to_owned());
            }
            (Some(start), Some(end)) => Some(Period { start, end }),
            _ => return Err("--from and --to are given together or not at all".to_owned()),
        };
        let is_live = matches!(input, Input::Stdin);
        if is_live && period.is_none() {
            return Err(
                "events on stdin need --from and --to, so that the session has an end".to_owned(),
            );
        }
        let join = arguments.get_flag("join");
        if join && !is_live {
            return Err(
                "--join is for a stream on stdin; a file is read from its beginning".to_owned(),
            );
        }
        let grace = match text("grace") {
            Some(_) if !is_live => return Err("--grace is for a stream on stdin".to_owned()),
            Some(value) => value
                .parse::<u32>()
                .map_err(|_| format!("--grace {value}: no whole number of seconds"))?,
            None => 300,
        };
        Ok(Self {
            input,
            period,
            join,
            grace: Duration::from_secs(u64::from(grace)),
        })
    }

    const fn is_live(&self) -> bool {
        matches!(self.input, Input::Stdin)
    }

    /// When to stop waiting: the grace after `--to`, or after the beginning of
    /// the session when `--to` had passed by then.
    #[implements("FR-280-AC-11")]
    fn deadline(&self, begun: OffsetDateTime) -> Option<OffsetDateTime> {
        let end = self.period.as_ref().filter(|_| self.is_live())?;
        end.end
            .instant()
            .max(begun)
            .checked_add(time::Duration::try_from(self.grace).ok()?)
    }

    fn open(&self) -> Result<Box<dyn Read + Send>, String> {
        let Input::File(path) = &self.input else {
            return Ok(Box::new(std::io::stdin()));
        };
        if !Path::new(path)
            .metadata()
            .is_ok_and(|metadata| metadata.is_file())
        {
            return Err(format!(
                "--input {path} is no readable file; give a stream on stdin"
            ));
        }
        let file = std::fs::File::open(path).map_err(|error| format!("--input {path}: {error}"))?;
        Ok(Box::new(file))
    }
}

/// Everything about a session that is fixed before its first event.
struct Prepared {
    repo: String,
    suite: String,
    criterion: String,
    /// The coverage read that the record is checked against.
    coverage: Value,
    fsl: PathBuf,
    files: RuleFiles,
    identity: SessionIdentity,
    plan: Plan,
}

impl Prepared {
    /// Refuse whatever could not be recorded in the end.
    #[implements("FR-280-AC-13", "FR-280-AC-27")]
    fn check(&self, contracts: &Contracts) -> Result<(), String> {
        let is_known = self
            .coverage
            .get("obligations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|obligation| {
                obligation.get("id").and_then(Value::as_str) == Some(&self.criterion)
            });
        if !is_known {
            return Err(format!(
                "--discharges {}: no requirement states this criterion",
                self.criterion
            ));
        }
        // The schema decides which names it accepts, so an empty session with
        // these names is held against it.
        let (now, timestamp) = now()?;
        let empty = Session::new(contracts, self.plan.clone()).finish(&now);
        let empty = SessionResult::new(self.identity.clone(), empty);
        let bytes = empty.bytes().map_err(|error| error.to_string())?;
        read_result(contracts, &bytes)
            .map_err(|refusal| format!("--source or --request cannot be recorded: {refusal}"))?;
        let key = SessionKey {
            suite: SuiteId::new(&self.suite),
            timestamp,
            criterion: self.criterion.clone(),
        };
        validate_run_record(&session_run(&key, &empty, &sha256_hex(&bytes)))
            .map_err(|error| error.to_string())?;
        let subject = SuiteSubject {
            source: &self.identity.source,
            authority: &self.identity.rule.authority,
            identity: &self.identity.rule.identity,
            clause: &self.identity.rule.clause,
            criterion: &self.criterion,
        };
        let store = DiskEvidence::new(&self.repo);
        check_session_suite(&store, &key.suite, subject).map_err(|error| error.to_string())
    }

    /// Record the session through the operation that `evidence record` uses.
    #[implements("FR-280-AC-17", "FR-280-AC-43")]
    fn record(
        &self,
        timestamp: &str,
        document: &str,
        events: &SessionEvents,
    ) -> Result<Value, String> {
        let list = |name: &str| {
            self.coverage
                .get(name)
                .cloned()
                .unwrap_or_else(|| json!([]))
        };
        let response = invoke(
            "evidence.record",
            &json!({
                "repo": self.repo, "suite": self.suite, "tool": session_tool(&self.identity.fsl_version),
                "kind": null, "lineage": null, "timestamp": timestamp, "adapter": SESSION_ADAPTER,
                "policy": null, "artifact": null, "results": document, "log": null,
                "discharges": [self.criterion], "obligations": list("obligations"),
                "run_kind": null, "formal_rule_selection": null,
                "coverage_matrix": list("coverage_matrix"), "session_events": events,
            }),
        )?;
        if response.outcome.carries_payload() {
            Ok(response.payload)
        } else {
            let messages: Vec<String> = response
                .diagnostics
                .into_iter()
                .map(|diagnostic| diagnostic.message)
                .collect();
            Err(messages.join("; "))
        }
    }

    /// How to record a document that the store did not take.
    fn repair(&self, timestamp: &str) -> String {
        format!(
            "quoin evidence record --adapter {SESSION_ADAPTER} --suite {} --discharges {} --timestamp {timestamp} --tool \"{}\" --results <file with the document>",
            self.suite,
            self.criterion,
            session_tool(&self.identity.fsl_version)
        )
    }
}

/// The time on Quoin's own clock, and its text as a record has it.
fn now() -> Result<(Moment, String), String> {
    let text = canonical_timestamp(OffsetDateTime::now_utc())?;
    let moment = Moment::parse(&text).ok_or_else(|| "the clock gives no real time".to_owned())?;
    Ok((moment, text))
}

/// The `fsl` to run, as a path that a change of the directory does not change.
fn find_fsl(given: Option<&String>) -> Result<PathBuf, String> {
    let found = if let Some(path) = given {
        PathBuf::from(path)
    } else {
        let name = format!("fsl{}", std::env::consts::EXE_SUFFIX);
        let path: OsString = std::env::var_os("PATH").unwrap_or_default();
        crate::flow::find_executable(&name, &path)
            .ok_or_else(|| "fsl is not on PATH; name it with --fsl".to_owned())?
    };
    found
        .canonicalize()
        .map_err(|error| format!("--fsl {}: {error}", found.display()))
}

fn one_criterion(arguments: &ArgMatches) -> Result<String, String> {
    let stated = required(arguments, "discharges")?;
    let mut ids = stated.split(',').map(str::trim).filter(|id| !id.is_empty());
    match (ids.next(), ids.next()) {
        (Some(criterion), None) => Ok(criterion.to_owned()),
        _ => Err("--discharges takes exactly one criterion".to_owned()),
    }
}

/// The record that the session reads, for a rule with this clause.
#[implements("FR-280-AC-35", "FR-280-AC-36")]
fn record_of(stated: &str, clause: &str) -> Result<Record, String> {
    if stated != SINK_WRITE {
        return Ok(Record::access());
    }
    Record::sink_write(clause).ok_or_else(|| {
        format!(
            "--request: the clause {clause} does not state the kinds of sink that the rule is about, as in _kinds_56; write the rule with quoin evidence monitor-rule"
        )
    })
}

/// Run and record one session.
pub(super) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let asked = Asked::read(arguments)?;
    let criterion = one_criterion(arguments)?;
    let repo = required(arguments, "repo")?;
    let modules: Vec<&String> = arguments.get_one::<String>("module").into_iter().collect();
    let coverage = invoke(
        "quire.coverage",
        &json!({ "scope": repo, "modules": modules }),
    )?;
    if !coverage.outcome.carries_payload() {
        return Ok(coverage);
    }
    let files = RuleFiles::read(&required(arguments, "request")?)?;
    let record_read = record_of(&required(arguments, "record")?, &files.rule.clause)?;
    let watches = files.watches()?;
    let fsl = find_fsl(arguments.get_one::<String>("fsl"))?;
    let source = required(arguments, "source")?;
    let prepared = Prepared {
        repo,
        suite: required(arguments, "suite")?,
        criterion,
        coverage: coverage.payload,
        identity: SessionIdentity {
            source: source.clone(),
            rule: files.rule.clone(),
            fsl_version: run::version(&fsl)?,
        },
        fsl,
        files,
        plan: Plan {
            record: record_read,
            watches,
            source,
            asked: asked.period.clone(),
            join: asked.join,
            limits: Limits::default(),
        },
    };
    let contracts = Contracts::load().map_err(|error| error.to_string())?;
    prepared.check(&contracts)?;
    let input = asked.open()?;
    let signals = Signals::listen()?;
    let reader = Reader::start(input, prepared.plan.limits.line_bytes);
    let mut monitor = Monitor::new(&prepared.fsl, &prepared.files, signals);
    let mut session = Session::new(&contracts, prepared.plan.clone());
    let mut notes = Notes::default();
    let deadline = asked.deadline(OffsetDateTime::now_utc());
    read_events(
        &asked,
        deadline,
        &reader,
        &mut session,
        &mut monitor,
        &mut notes,
    );
    if !session.has_changed_rule() && !prepared.files.are_unchanged() {
        session.rule_changed();
    }
    let (ended, timestamp) = now()?;
    let findings = session.finish(&ended);
    notes.limits.clone_from(&findings.limits);
    notes.differing.clone_from(&findings.differing);
    notes.failed = monitor.failed;
    let events = findings.taken.clone();
    let result = SessionResult::new(prepared.identity.clone(), findings);
    record(
        &prepared,
        &timestamp,
        &result,
        &events,
        &notes,
        arguments.get_flag("json"),
    )
}

/// Give the session its lines until it ends.
#[implements("FR-280-AC-1", "FR-280-AC-11", "FR-280-AC-12")]
fn read_events(
    asked: &Asked,
    deadline: Option<OffsetDateTime>,
    reader: &Reader,
    session: &mut Session<'_>,
    monitor: &mut Monitor<'_>,
    notes: &mut Notes,
) {
    let mut is_stopping = false;
    loop {
        let is_over = monitor.signals.stops_reading()
            || deadline.is_some_and(|deadline| OffsetDateTime::now_utc() >= deadline)
            || (asked.is_live() && session.has_changed_rule());
        if is_over && !is_stopping {
            reader.stop();
            is_stopping = true;
        }
        let received = if is_stopping {
            let Some(received) = reader.rest() else {
                return;
            };
            received
        } else {
            match reader.next(LOOK) {
                Next::Received(received) => received,
                Next::Nothing => continue,
                Next::End => return,
            }
        };
        let line = match &received {
            Received::Line(bytes) => Line::Bytes(bytes),
            Received::TooLong => Line::TooLong,
            Received::Broken => {
                notes.is_broken = true;
                // No whole event, so the session cannot pass.
                Line::Bytes(&[])
            }
        };
        let step = session.line(line, &mut |window| monitor.judge(window));
        if let Some(violation) = step.violation {
            // At once, so that it is known also when nothing is recorded.
            let _ = writeln!(
                std::io::stderr(),
                "violation: window close {}, event {}",
                violation.window_sequence,
                violation.event_sequence
            );
        }
        if let Some(refused) = step.refused {
            notes.refuse(refused);
        }
        if let Some(end) = step.end {
            notes.goes_on = end == End::PeriodReached && !asked.is_live() && reader.goes_on();
            reader.stop();
            return;
        }
    }
}

/// What `--json` shows.
#[derive(Serialize)]
struct Shown<'a> {
    run_path: Value,
    document_path: Value,
    document: &'a SessionResult,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    differing_kinds: &'a [DifferingKind],
}

/// Store the session and say what it found.
#[implements("FR-280-AC-4", "FR-280-AC-5", "FR-280-AC-6", "FR-280-AC-17")]
fn record(
    prepared: &Prepared,
    timestamp: &str,
    result: &SessionResult,
    events: &SessionEvents,
    notes: &Notes,
    as_json: bool,
) -> Result<Response, String> {
    let bytes = result.bytes().map_err(|error| error.to_string())?;
    let document = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    let stored = match prepared.record(timestamp, &document, events) {
        Ok(stored) => stored,
        Err(error) => {
            return Ok(Response {
                payload: json!({
                    "rendered": document.trim_end(),
                    "warning": format!(
                        "nothing was recorded: {error}\nThe session is the document on stdout. Record it with:\n  {}",
                        prepared.repair(timestamp)
                    ),
                }),
                diagnostics: Vec::new(),
                outcome: Outcome::Partial,
            });
        }
    };
    let path = |name: &str| stored.get(name).cloned().unwrap_or(Value::Null);
    let rendered = if as_json {
        serde_json::to_string_pretty(&Shown {
            run_path: path("run_path"),
            document_path: path("document_path"),
            document: result,
            differing_kinds: &notes.differing,
        })
        .map_err(|error| error.to_string())?
    } else {
        let mut lines = vec![
            format!("recorded {}", prepared.suite),
            format!("  run: {}", path("run_path").as_str().unwrap_or_default()),
            format!(
                "  document: {}",
                path("document_path").as_str().unwrap_or_default()
            ),
        ];
        lines.extend(summary::lines(result, notes));
        lines.join("\n")
    };
    Ok(Response {
        outcome: if result.outcome == SessionOutcome::Pass {
            Outcome::Ok
        } else {
            Outcome::Partial
        },
        ..Response::ok(json!({ "rendered": rendered }))
    })
}
