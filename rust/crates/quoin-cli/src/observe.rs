// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin observe`: the producer of the execution observation a CI job signs
//! (FR-116). `exec` and `doctest` run one sub-invocation and journal what was
//! observed; `seal` writes the predicate and the checksum file the signing step
//! attests. Nothing here authenticates anything.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Write as _;
use std::path::{Component, Path};
use std::process::{Command as Process, Stdio};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::observation::{
    DoctestCase, ExecutionObservation, Invocation, InvocationResult, PREDICATE_VERSION, Selection,
    Tool, cargo_features, parse_libtest_doctests,
};
use quoin_evidence::qualify::acts::DOCTEST_PROCEDURE;
use quoin_quire_types::TargetLocus;
use serde::{Deserialize, Serialize};

pub(crate) const ABOUT: &str = "Record the execution observation a CI job signs.";

/// The environment values an observation records, beside the per-target
/// `CARGO_TARGET_*_RUSTFLAGS`. None of them is a secret.
const ENVIRONMENT: &[&str] = &[
    "CARGO_BUILD_RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_INCREMENTAL",
    "CARGO_PROFILE_DEV_DEBUG",
    "CARGO_PROFILE_TEST_DEBUG",
    "CI",
    "GITHUB_ACTIONS",
    "RUSTC_BOOTSTRAP",
    "RUNNER_ARCH",
    "RUNNER_OS",
    "RUSTDOCFLAGS",
    "RUSTFLAGS",
    "RUSTUP_TOOLCHAIN",
];

/// Programs whose `--version` only prints a version. No other program is run a
/// second time to be identified.
const VERSIONED_PROGRAMS: &[&str] = &[
    "cargo",
    "cvc5",
    "engineering-assurance",
    "git",
    "rustc",
    "rustdoc",
    "z3",
];
/// Cargo's own subcommands, which have no version of their own.
const CARGO_BUILTINS: &[&str] = &[
    "bench", "build", "check", "doc", "run", "rustc", "rustdoc", "test",
];
/// Cargo subcommands that report a version of their own.
const CARGO_PLUGINS: &[&str] = &["audit", "clippy", "deny", "fmt", "nextest"];

/// What has been observed so far in one job.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    invocations: Vec<Invocation>,
    #[serde(default)]
    doctests: Vec<DoctestCase>,
}

fn option(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

fn journal_argument() -> Arg {
    option("journal", "FILE", "The job's observation journal").required(true)
}

fn argv_argument() -> Arg {
    Arg::new("argv")
        .value_name("ARGV")
        .help("The program and its arguments, after --")
        .num_args(1..)
        .last(true)
        .required(true)
}

fn config_source_argument() -> Arg {
    option(
        "config-source",
        "PATH",
        "Repository path of a configuration file the invocation reads",
    )
    .action(ArgAction::Append)
}

pub(crate) fn command() -> Command {
    Command::new("observe")
        .about(ABOUT)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("exec")
                .about("Run one sub-invocation of a gate and record it")
                .arg(journal_argument())
                .arg(option("id", "ID", "Invocation id, unique in the job").required(true))
                .arg(option("procedure", "NAME", "The gate or act").required(true))
                .arg(config_source_argument())
                .arg(argv_argument()),
        )
        .subcommand(
            Command::new("doctest")
                .about("Run documentation examples and record each reported result")
                .arg(journal_argument())
                .arg(option("id", "ID", "Invocation id").default_value(DOCTEST_PROCEDURE))
                .arg(config_source_argument())
                .arg(argv_argument()),
        )
        .subcommand(
            Command::new("seal")
                .about("Write the predicate and the checksum file to attest")
                .arg(journal_argument())
                .arg(option(
                    "job",
                    "ID",
                    "Producing job id; GITHUB_JOB by default",
                ))
                .arg(
                    option("target", "JSON", "A requested FR-078 target")
                        .action(ArgAction::Append)
                        .required(true),
                )
                .arg(option("evidence", "DIR", "Evidence store").default_value("spec/evidence"))
                .arg(
                    option("subject", "PATH", "A store-relative file the job produced")
                        .action(ArgAction::Append)
                        .required(true),
                )
                .arg(option("out", "FILE", "Predicate output").required(true))
                .arg(option("checksums", "FILE", "Subject checksum output").required(true)),
        )
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    match arguments.subcommand() {
        Some(("exec", arguments)) => {
            let procedure = required(arguments, "procedure")?;
            record(arguments, &procedure, false)
        }
        Some(("doctest", arguments)) => record(arguments, DOCTEST_PROCEDURE, true),
        Some(("seal", arguments)) => seal(arguments),
        _ => Err("observe needs exec, doctest or seal".to_owned()),
    }
}

fn required(arguments: &ArgMatches, name: &str) -> Result<String, String> {
    arguments
        .get_one::<String>(name)
        .filter(|value| !value.is_empty())
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}

fn values(arguments: &ArgMatches, name: &str) -> Vec<String> {
    arguments
        .get_many::<String>(name)
        .into_iter()
        .flatten()
        .cloned()
        .collect()
}

fn read_journal(path: &str) -> Result<Journal, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("journal {path} is malformed: {error}")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Journal::default()),
        Err(error) => Err(format!("cannot read journal {path}: {error}")),
    }
}

fn write_json<T: Serialize>(path: &str, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    std::fs::write(path, bytes).map_err(|error| format!("cannot write {path}: {error}"))
}

/// The file name of the program an argument vector runs.
fn program_name(argv: &[String]) -> Option<&str> {
    Path::new(argv.first()?).file_name().and_then(OsStr::to_str)
}

/// The version a known tool reports; `None` for any other program, which is not
/// run to find out.
fn queried_tool(argv: &[String]) -> Option<Tool> {
    let base = program_name(argv)?;
    if !VERSIONED_PROGRAMS.contains(&base) {
        return None;
    }
    // The toolchain selector chooses which tool answers.
    let mut query = argv
        .iter()
        .skip(1)
        .take_while(|argument| argument.starts_with('+'))
        .map(String::as_str)
        .collect::<Vec<_>>();
    let subcommand = argv
        .iter()
        .skip(1)
        .find(|argument| !argument.starts_with(['+', '-']))
        .filter(|_| base == "cargo")
        .map(String::as_str)
        .filter(|subcommand| !CARGO_BUILTINS.contains(subcommand));
    let name = match subcommand {
        Some(subcommand) if CARGO_PLUGINS.contains(&subcommand) => {
            query.push(subcommand);
            format!("cargo-{subcommand}")
        }
        Some(_) => return None,
        None => base.to_owned(),
    };
    query.push("--version");
    let output = Process::new(argv.first()?).args(query).output().ok()?;
    let version = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map_or("", str::trim)
        .to_owned();
    (output.status.success() && !version.is_empty()).then_some(Tool { name, version })
}

/// The file an invocation names with `--output`.
fn output_argument(argv: &[String]) -> Option<&String> {
    argv.iter()
        .skip_while(|argument| *argument != "--output")
        .nth(1)
}

/// The identity a tool without `--version` states in the report it wrote to
/// `--output`, accepted only when that report names the program that ran.
/// `filament-analyze` is such a tool. The caller asks only when the invocation
/// created that file.
fn tool_from_report(argv: &[String]) -> Option<Tool> {
    let base = program_name(argv)?;
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(output_argument(argv)?).ok()?).ok()?;
    let name = report.pointer("/producer/name")?.as_str()?;
    let version = report.pointer("/producer/version")?.as_str()?;
    (name == base && !version.is_empty()).then(|| Tool {
        name: name.to_owned(),
        version: version.to_owned(),
    })
}

#[implements("FR-116-AC-20")]
fn record(arguments: &ArgMatches, procedure: &str, doctest: bool) -> Result<Response, String> {
    let path = required(arguments, "journal")?;
    let id = required(arguments, "id")?;
    let argv = values(arguments, "argv");
    let mut journal = read_journal(&path)?;
    if journal
        .invocations
        .iter()
        .any(|invocation| invocation.id == id)
    {
        return Err(format!("journal {path} already records invocation {id}"));
    }
    // A report that was there before the run says nothing about this program.
    let reported_before = output_argument(&argv).is_some_and(|file| Path::new(file).exists());
    let (program, rest) = argv.split_first().ok_or("the argument vector is empty")?;
    let mut process = Process::new(program);
    process.args(rest);
    let mut env = recorded_environment();
    if doctest {
        // A stable rustdoc ignores the error code a `compile_fail` example
        // declares; this makes it check the code.
        process.env("RUSTC_BOOTSTRAP", "1");
        env.insert("RUSTC_BOOTSTRAP".to_owned(), "1".to_owned());
    }
    let (exit_code, spawned, cases) = if doctest {
        match process.stderr(Stdio::inherit()).output() {
            Ok(output) => {
                std::io::stdout()
                    .write_all(&output.stdout)
                    .map_err(|error| error.to_string())?;
                let cases = parse_libtest_doctests(&String::from_utf8_lossy(&output.stdout));
                (output.status.code(), true, cases)
            }
            Err(_) => (None, false, Vec::new()),
        }
    } else {
        match process.status() {
            Ok(status) => (status.code(), true, Vec::new()),
            Err(_) => (None, false, Vec::new()),
        }
    };
    // Identified only after the invocation, so asking cannot affect it.
    let identified = spawned
        .then(|| {
            queried_tool(&argv).or_else(|| {
                (!reported_before)
                    .then(|| tool_from_report(&argv))
                    .flatten()
            })
        })
        .flatten();
    // An invocation nobody can identify, or that did not start, is an error.
    let result = match (&identified, exit_code) {
        (Some(_), Some(0)) => InvocationResult::Pass,
        (Some(_), Some(_)) => InvocationResult::Fail,
        _ => InvocationResult::Error,
    };
    let unidentified = identified.is_none();
    let tool = identified.unwrap_or_else(|| Tool {
        name: program_name(&argv).unwrap_or_default().to_owned(),
        version: String::new(),
    });
    journal.doctests.extend(cases);
    journal.invocations.push(Invocation {
        id: id.clone(),
        procedure: procedure.to_owned(),
        features: cargo_features(&argv).0,
        argv,
        tool,
        env,
        config_sources: values(arguments, "config-source"),
        exit_code,
        result,
    });
    write_json(&path, &journal)?;
    if result == InvocationResult::Pass {
        Ok(Response::ok(serde_json::json!({ "rendered": "" })))
    } else if !spawned {
        Err(format!("invocation {id} could not be run"))
    } else if unidentified {
        Err(format!(
            "invocation {id}: the tool could not be identified; recorded as an error"
        ))
    } else {
        Err(format!(
            "invocation {id} did not pass (exit {})",
            exit_code.map_or_else(|| "none".to_owned(), |code| code.to_string())
        ))
    }
}

fn recorded_environment() -> BTreeMap<String, String> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| {
            ENVIRONMENT.contains(&name.as_str())
                || (name.starts_with("CARGO_TARGET_") && name.ends_with("_RUSTFLAGS"))
        })
        .collect()
}

#[implements("FR-116-AC-20")]
fn seal(arguments: &ArgMatches) -> Result<Response, String> {
    let path = required(arguments, "journal")?;
    let journal = read_journal(&path)?;
    if journal.invocations.is_empty() {
        return Err(format!("journal {path} records no invocation"));
    }
    let job = arguments
        .get_one::<String>("job")
        .cloned()
        .or_else(|| std::env::var("GITHUB_JOB").ok())
        .filter(|job| !job.is_empty())
        .ok_or("--job or GITHUB_JOB is required")?;
    let targets = values(arguments, "target")
        .iter()
        .map(|target| {
            serde_json::from_str::<TargetLocus>(target)
                .map_err(|error| format!("--target is not an FR-078 target: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let evidence = required(arguments, "evidence")?;
    let mut checksums = String::new();
    for subject in values(arguments, "subject") {
        let relative = !subject.contains(['\0', '\\', '\n'])
            && Path::new(&subject)
                .components()
                .all(|component| matches!(component, Component::Normal(_)));
        if !relative {
            return Err(format!("--subject {subject} is not store-relative"));
        }
        let bytes = std::fs::read(Path::new(&evidence).join(&subject))
            .map_err(|error| format!("cannot read subject {subject}: {error}"))?;
        checksums.extend([
            quoin_store::attachment::sha256_hex(&bytes).as_str(),
            "  ",
            subject.as_str(),
            "\n",
        ]);
    }
    write_json(
        &required(arguments, "out")?,
        &ExecutionObservation {
            version: PREDICATE_VERSION,
            job,
            selection: Selection { targets },
            invocations: journal.invocations,
            doctests: journal.doctests,
        },
    )?;
    let out = required(arguments, "checksums")?;
    std::fs::write(&out, checksums).map_err(|error| format!("cannot write {out}: {error}"))?;
    Ok(Response::ok(serde_json::json!({ "rendered": "" })))
}
