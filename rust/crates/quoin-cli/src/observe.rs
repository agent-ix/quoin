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
use quoin_cli_support::core_runtime::settings;
use quoin_core::protocol::Response;
use quoin_evidence::observation::{
    DoctestCase, DoctestMode, DoctestOutcome, ExecutionObservation, Invocation, InvocationResult,
    PREDICATE_VERSION, Selection, Tool, cargo_features, parse_libtest_doctests,
};
use quoin_evidence::qualify::acts::{DOCTEST_CODES_PROCEDURE, DOCTEST_PROCEDURE};
use quoin_quire_types::TargetLocus;
use serde::{Deserialize, Serialize};

pub(crate) const ABOUT: &str = "Record the execution observation a CI job signs.";

/// The environment values an observation records, beside the per-target
/// `CARGO_TARGET_*` flags and runners. None of them is a secret.
const ENVIRONMENT: &[&str] = &[
    "CARGO_BUILD_RUSTC",
    "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    "CARGO_BUILD_RUSTC_WRAPPER",
    "CARGO_BUILD_RUSTDOC",
    "CARGO_BUILD_RUSTDOCFLAGS",
    "CARGO_BUILD_RUSTFLAGS",
    "CARGO_ENCODED_RUSTDOCFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "CARGO_INCREMENTAL",
    "CARGO_PROFILE_DEV_DEBUG",
    "CARGO_PROFILE_TEST_DEBUG",
    "CI",
    "CLIPPY_CONF_DIR",
    "GITHUB_ACTIONS",
    "RUNNER_ARCH",
    "RUNNER_OS",
    "RUSTC",
    "RUSTC_BOOTSTRAP",
    "RUSTC_WORKSPACE_WRAPPER",
    "RUSTC_WRAPPER",
    "RUSTDOC",
    "RUSTDOCFLAGS",
    "RUSTFLAGS",
    "RUSTUP_TOOLCHAIN",
    "RUST_TEST_NOCAPTURE",
];
/// The analyzer reports `filament-analyze <version>` when it reports a version
/// at all.
const ANALYZER: &str = "filament-analyze";

/// Programs whose `--version` only prints a version. No other program is run a
/// second time to be identified.
const VERSIONED_PROGRAMS: &[&str] = &[
    "cargo",
    "cvc5",
    "engineering-assurance",
    ANALYZER,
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
        .subcommand(crate::lean_proofs::command())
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
            Command::new("results")
                .about("Write the run results of the observed documentation examples")
                .arg(journal_argument())
                .arg(
                    option("root", "DIR", "Directory the example paths are relative to")
                        .default_value("."),
                )
                .arg(option("out", "FILE", "Results output").required(true)),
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
                    option(
                        "results",
                        "FILE",
                        "The run results whose trace ids select the targets",
                    )
                    .required(true),
                )
                .arg(
                    option(
                        "repo",
                        "DIR",
                        "Repository whose FR-078 selection resolves the ids",
                    )
                    .default_value("."),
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
        Some(("results", arguments)) => results(arguments),
        Some(("seal", arguments)) => seal(arguments),
        Some(("lean-proofs", arguments)) => crate::lean_proofs::run(arguments),
        _ => Err("observe needs exec, doctest, results, seal, or lean-proofs".to_owned()),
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
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut version = stdout.lines().next().map_or("", str::trim);
    if name == ANALYZER {
        version = version.strip_prefix(ANALYZER).map_or("", str::trim);
    }
    (output.status.success() && !version.is_empty()).then(|| Tool {
        name,
        version: version.to_owned(),
    })
}

/// One finished sub-invocation.
struct Ran {
    exit_code: Option<i32>,
    spawned: bool,
    stdout: Vec<u8>,
}

/// Run `argv`, keeping its standard output when `capture` asks for it.
fn execute(argv: &[String], bootstrap: Option<bool>, capture: bool) -> Result<Ran, String> {
    let (program, rest) = argv.split_first().ok_or("the argument vector is empty")?;
    let mut process = Process::new(program);
    process.args(rest);
    match bootstrap {
        Some(true) => {
            process.env("RUSTC_BOOTSTRAP", "1");
        }
        Some(false) => {
            process.env_remove("RUSTC_BOOTSTRAP");
        }
        None => {}
    }
    let output = if capture {
        process
            .stderr(Stdio::inherit())
            .output()
            .map(|output| (output.status, output.stdout))
    } else {
        process.status().map(|status| (status, Vec::new()))
    };
    Ok(match output {
        Ok((status, stdout)) => Ran {
            exit_code: status.code(),
            spawned: true,
            stdout,
        },
        Err(_) => Ran {
            exit_code: None,
            spawned: false,
            stdout: Vec::new(),
        },
    })
}

/// The journal entry of one run, identified only after it so that asking cannot
/// affect it. An invocation nobody can identify, or that did not start, is an
/// error; a `filament-analyze` that reports no version keeps its result and an
/// empty version, which leaves its act unevaluated.
fn invocation(
    id: String,
    procedure: &str,
    argv: Vec<String>,
    ran: &Ran,
    env: BTreeMap<String, String>,
    config_sources: Vec<String>,
) -> Invocation {
    let identified = ran.spawned.then(|| queried_tool(&argv)).flatten();
    let versionless = identified.is_none() && program_name(&argv) == Some(ANALYZER);
    let result = match (identified.is_some() || versionless, ran.exit_code) {
        (true, Some(0)) => InvocationResult::Pass,
        (true, Some(_)) => InvocationResult::Fail,
        _ => InvocationResult::Error,
    };
    let tool = identified.unwrap_or_else(|| Tool {
        name: program_name(&argv).unwrap_or_default().to_owned(),
        version: String::new(),
    });
    Invocation {
        id,
        procedure: procedure.to_owned(),
        features: cargo_features(&argv).0,
        argv,
        tool,
        env,
        config_sources,
        exit_code: ran.exit_code,
        result,
    }
}

/// Run the examples again under `RUSTC_BOOTSTRAP=1`, which makes rustdoc compare
/// declared error codes, and give each passing `compile_fail` example the
/// outcome of that pass. The first pass stays as it ran.
#[implements("FR-116-AC-5")]
fn check_error_codes(argv: &[String], cases: &mut [DoctestCase]) -> Result<(Ran, bool), String> {
    let ran = execute(argv, Some(true), true)?;
    std::io::stderr()
        .write_all(&ran.stdout)
        .map_err(|error| error.to_string())?;
    let checked = parse_libtest_doctests(&String::from_utf8_lossy(&ran.stdout));
    let mut confirmed = true;
    for case in cases
        .iter_mut()
        .filter(|case| case.mode == DoctestMode::CompileFail && case.outcome == DoctestOutcome::Ok)
    {
        case.outcome = checked
            .iter()
            .find(|other| other.example == case.example && other.mode == case.mode)
            .map_or(DoctestOutcome::NotRun, |other| other.outcome);
        confirmed &= case.outcome == DoctestOutcome::Ok;
    }
    Ok((ran, confirmed))
}

#[implements("FR-116-AC-20")]
fn record(arguments: &ArgMatches, procedure: &str, doctest: bool) -> Result<Response, String> {
    let path = required(arguments, "journal")?;
    let id = required(arguments, "id")?;
    let argv = values(arguments, "argv");
    let codes_id = format!("{id}-error-codes");
    let mut journal = read_journal(&path)?;
    if journal
        .invocations
        .iter()
        .any(|invocation| invocation.id == id || (doctest && invocation.id == codes_id))
    {
        return Err(format!("journal {path} already records invocation {id}"));
    }
    let config_sources = values(arguments, "config-source");
    let mut env = recorded_environment();
    if doctest {
        // The examples prove what an ordinary toolchain accepts.
        env.remove("RUSTC_BOOTSTRAP");
    }
    let ran = execute(&argv, doctest.then_some(false), doctest)?;
    let mut cases = Vec::new();
    if doctest {
        std::io::stdout()
            .write_all(&ran.stdout)
            .map_err(|error| error.to_string())?;
        cases = parse_libtest_doctests(&String::from_utf8_lossy(&ran.stdout));
    }
    let mut check = None;
    let mut confirmed = true;
    if cases
        .iter()
        .any(|case| case.mode == DoctestMode::CompileFail)
    {
        let (checked, all) = check_error_codes(&argv, &mut cases)?;
        confirmed = all;
        let mut env = env.clone();
        env.insert("RUSTC_BOOTSTRAP".to_owned(), "1".to_owned());
        check = Some(invocation(
            codes_id,
            DOCTEST_CODES_PROCEDURE,
            argv.clone(),
            &checked,
            env,
            config_sources.clone(),
        ));
    }
    let recorded = invocation(id.clone(), procedure, argv, &ran, env, config_sources);
    let (result, unidentified) = (recorded.result, recorded.tool.version.is_empty());
    journal.doctests.extend(cases);
    journal.invocations.push(recorded);
    journal.invocations.extend(check);
    write_json(&path, &journal)?;
    if result == InvocationResult::Pass && confirmed {
        Ok(Response::ok(serde_json::json!({ "rendered": "" })))
    } else if !ran.spawned {
        Err(format!("invocation {id} could not be run"))
    } else if result == InvocationResult::Error && unidentified {
        Err(format!(
            "invocation {id}: the tool could not be identified; recorded as an error"
        ))
    } else if !confirmed {
        Err(format!(
            "invocation {id}: a compile_fail example was not refused with its declared error code"
        ))
    } else {
        Err(format!(
            "invocation {id} did not pass (exit {})",
            ran.exit_code
                .map_or_else(|| "none".to_owned(), |code| code.to_string())
        ))
    }
}

fn recorded_environment() -> BTreeMap<String, String> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, _)| {
            ENVIRONMENT.contains(&name.as_str())
                || (name.starts_with("CARGO_TARGET_")
                    && ["_RUSTFLAGS", "_RUSTDOCFLAGS", "_RUNNER"]
                        .iter()
                        .any(|suffix| name.ends_with(suffix)))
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
    let targets = selected_targets(arguments)?;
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

/// Hidden example line that names the criteria an example covers:
/// `# // trace: FR-001-AC-1, FR-001-AC-2`.
const TRACE_MARKER: &str = "# // trace:";

/// The criteria an example names, read from the source lines of its code block.
/// The harness names an example `<path> - <item> (line <n>)`, with `<n>` the
/// opening fence.
fn example_trace_ids(root: &Path, example: &str) -> Vec<String> {
    let Some((path, rest)) = example.split_once(" - ") else {
        return Vec::new();
    };
    let Some(line) = rest
        .rsplit_once("(line ")
        .and_then(|(_, number)| number.strip_suffix(')'))
        .and_then(|number| number.parse::<usize>().ok())
        .filter(|line| *line > 0)
    else {
        return Vec::new();
    };
    let relative = Path::new(path);
    if !relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Vec::new();
    }
    let Ok(source) = std::fs::read_to_string(root.join(relative)) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for text in source.lines().skip(line).map(str::trim_start) {
        let text = ["///", "//!", "*"]
            .iter()
            .find_map(|prefix| text.strip_prefix(prefix))
            .unwrap_or(text)
            .trim();
        if text.starts_with("```") {
            break;
        }
        if let Some(named) = text.strip_prefix(TRACE_MARKER) {
            ids.extend(
                named
                    .split(|character: char| character == ',' || character.is_whitespace())
                    .filter(|id| !id.is_empty())
                    .map(ToOwned::to_owned),
            );
        }
    }
    ids
}

/// The run results of the examples the journal observed, in the normalized
/// shape `quoin evidence record --results` takes: every example keeps its own
/// outcome, so a failing run is recorded as failing.
#[implements("FR-116-AC-5", "FR-116-AC-20")]
fn results(arguments: &ArgMatches) -> Result<Response, String> {
    let journal = read_journal(&required(arguments, "journal")?)?;
    let root = required(arguments, "root")?;
    if journal.doctests.is_empty() {
        return Err("the journal records no documentation example".to_owned());
    }
    let entries = journal
        .doctests
        .iter()
        .map(|case| {
            let outcome = match case.outcome {
                DoctestOutcome::Ok => "pass",
                DoctestOutcome::Failed => "fail",
                DoctestOutcome::Error => "error",
                DoctestOutcome::Ignored | DoctestOutcome::NotRun => "skip",
            };
            serde_json::json!({
                "symbol": case.example,
                "outcome": outcome,
                "traceIds": example_trace_ids(Path::new(&root), &case.example),
            })
        })
        .collect::<Vec<_>>();
    write_json(
        &required(arguments, "out")?,
        &serde_json::json!({ "entries": entries }),
    )?;
    Ok(Response::ok(serde_json::json!({ "rendered": "" })))
}

/// The targets of the trace ids a results file states, resolved through the
/// FR-078 selection. An id that names no single selected target, or no id at
/// all, refuses the seal.
#[implements("FR-116-AC-13", "FR-116-AC-14")]
fn selected_targets(arguments: &ArgMatches) -> Result<Vec<TargetLocus>, String> {
    #[derive(Deserialize)]
    struct Entry {
        #[serde(default, rename = "traceIds")]
        trace_ids: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Results {
        entries: Vec<Entry>,
    }
    let path = required(arguments, "results")?;
    let bytes = std::fs::read(&path).map_err(|error| format!("cannot read {path}: {error}"))?;
    let parsed: Results = serde_json::from_slice(&bytes)
        .map_err(|error| format!("results {path} are malformed: {error}"))?;
    let ids = parsed
        .entries
        .into_iter()
        .flat_map(|entry| entry.trace_ids)
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Err(format!(
            "results {path} name no criterion; nothing to observe"
        ));
    }
    let repo = required(arguments, "repo")?;
    let scope = quoin_quire::coverage::Request {
        scope: quoin_quire::ids::ScopeRoot::open(&repo).map_err(|error| error.to_string())?,
        modules: quoin_quire::modules::ModuleSelection::ScopeOrAmbient(settings().ix_home),
    };
    let (targets, unresolved) =
        quoin_quire::evidence::select_targets(&scope, &ids).map_err(|error| error.to_string())?;
    if !unresolved.is_empty() {
        return Err(unresolved
            .iter()
            .map(|item| format!("{}: {} ({})", item.id, item.cause, item.detail))
            .collect::<Vec<_>>()
            .join("; "));
    }
    Ok(targets)
}
