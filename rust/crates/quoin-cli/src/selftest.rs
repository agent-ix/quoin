// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Run selected command-level tests against the installed binary (FR-235).

use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;
use std::collections::BTreeSet;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
#[cfg(target_os = "linux")]
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const CASE_TIMEOUT: Duration = Duration::from_secs(60);
const TERMINATION_GRACE: Duration = Duration::from_millis(100);

#[cfg(target_os = "linux")]
static PROCESS_SUPERVISION_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[cfg(target_os = "linux")]
struct SubreaperGuard {
    previous: Option<rustix::process::Pid>,
    _lock: MutexGuard<'static, ()>,
}

#[cfg(target_os = "linux")]
impl SubreaperGuard {
    fn acquire() -> Result<Self, String> {
        let lock = PROCESS_SUPERVISION_LOCK.get_or_init(|| Mutex::new(()));
        let lock = lock
            .lock()
            .map_err(|_| "case process supervision lock is poisoned".to_owned())?;
        let previous = rustix::process::child_subreaper()
            .map_err(|error| format!("read child-subreaper setting: {error}"))?;
        if previous.is_none() {
            let enabled = rustix::process::Pid::from_raw(1)
                .ok_or_else(|| "invalid child-subreaper setting".to_owned())?;
            rustix::process::set_child_subreaper(Some(enabled))
                .map_err(|error| format!("enable child-subreaper cleanup: {error}"))?;
        }
        Ok(Self {
            previous,
            _lock: lock,
        })
    }
}

#[cfg(target_os = "linux")]
impl Drop for SubreaperGuard {
    fn drop(&mut self) {
        let _ = rustix::process::set_child_subreaper(self.previous);
    }
}

const RUNNER_NAME: &str = "quoin-selftest-runner";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SelfTestCase {
    id: &'static str,
    criterion: &'static str,
}

const SELF_TEST_CASES: &[SelfTestCase] = &[
    SelfTestCase {
        id: "tc_selftest_runner_cli_reports_exact_installed_version",
        criterion: "FR-235-AC-10",
    },
    SelfTestCase {
        id: "tc_selftest_runner_cli_lists_configured_test_ids",
        criterion: "FR-235-AC-6",
    },
];

/// The concise command description used in root help.
pub(crate) const ABOUT: &str = "Run command checks against this installed quoin binary.";

/// The `quoin selftest` grammar.
pub(crate) fn command() -> Command {
    Command::new("selftest")
        .about(ABOUT)
        .arg(
            Arg::new("list")
                .long("list")
                .help("List configured self-test test ids")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("run")
                .long("run")
                .help("Run all configured tests or the selected tests")
                .action(ArgAction::SetTrue),
        )
        .group(
            ArgGroup::new("mode")
                .args(["list", "run"])
                .required(true)
                .multiple(false),
        )
        .arg(
            Arg::new("case")
                .long("case")
                .value_name("ID")
                .help("Select a test id to run; may be repeated")
                .action(ArgAction::Append)
                .requires("run")
                .conflicts_with("list"),
        )
        .arg(
            Arg::new("out")
                .long("out")
                .value_name("PATH")
                .help("Write the run record to a file")
                .requires("run")
                .conflicts_with("list"),
        )
}

/// Execute `quoin selftest`.
#[implements("FR-235-AC-1")]
#[implements("FR-235-AC-6")]
#[implements("FR-235-AC-10")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    if arguments.get_flag("list") {
        return Ok(list());
    }

    ensure_supported_platform(std::env::consts::OS)?;

    let selected = select_cases(arguments)?;
    let working_directory =
        std::env::current_dir().map_err(|error| format!("resolve current directory: {error}"))?;
    let run_environment = crate::validation::capture_run_environment(&working_directory);
    let evidence_store = find_evidence_store(&working_directory);
    let requested_output = arguments.get_one::<String>("out").map(PathBuf::from);
    require_retained_destination(evidence_store.as_deref(), requested_output.as_deref())?;

    let binary = std::env::current_exe()
        .map_err(|error| format!("resolve running quoin binary: {error}"))?;
    let tool_version = version_output(&binary)?;
    let release_version = semver::Version::parse(tool_version.trim())
        .map_err(|error| format!("installed quoin version is not a release version: {error}"))?;
    let target = linux_target(std::env::consts::OS, std::env::consts::ARCH)?;
    let runner = cached_runner_path(&release_version, target)?;
    if !runner.is_file() {
        return Err(missing_runner_instructions(
            &release_version,
            target,
            &runner,
        ));
    }
    ensure_executable(&runner)?;
    let runner_tests = runner_test_ids(&runner)?;
    if let Some(missing) = selected.iter().find(|case| !runner_tests.contains(case.id)) {
        return Err(format!(
            "matching self-test runner {} does not contain configured test id {:?}",
            runner.display(),
            missing.id
        ));
    }
    let results = selected
        .iter()
        .map(|case| run_case(case, &runner, &binary, &tool_version, CASE_TIMEOUT))
        .collect::<Vec<_>>();
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| format!("format self-test timestamp: {error}"))?;

    let store_path = evidence_store.map(|root| record_path(&root, &timestamp));
    let explicit_output = requested_output
        .as_deref()
        .map(|path| absolute_path(&working_directory, path));
    let retained_location = store_path
        .as_deref()
        .or(explicit_output.as_deref())
        .ok_or_else(|| "self-test run record destination was not selected".to_owned())?;
    let retained_location = retained_location
        .to_str()
        .ok_or_else(|| "self-test run record destination is not valid UTF-8".to_owned())?;
    let record = run_record(
        &tool_version,
        &timestamp,
        &results,
        retained_location,
        &run_environment,
    );
    let mut bytes = serde_json::to_string_pretty(&record)
        .map_err(|error| format!("serialize self-test run record: {error}"))?
        .into_bytes();
    bytes.push(b'\n');

    let stdout_record =
        retain_run_record(&bytes, store_path.as_deref(), explicit_output.as_deref())?;

    let failed = record
        .get("results")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|results| results.iter().any(|result| result["status"] != "pass"));
    let rendered = stdout_record.unwrap_or_default();
    let payload = serde_json::json!({
        "rendered": rendered.trim_end_matches('\n'),
        "renderedStream": "stdout",
    });
    if failed {
        Ok(Response::partial(
            payload,
            &CoreError::new(
                CoreErrorCode::Rejected,
                "one or more self-test cases failed or errored",
            ),
        ))
    } else {
        Ok(Response::ok(payload))
    }
}

fn run_record(
    tool_version: &str,
    timestamp: &str,
    results: &[CaseResult],
    retained_location: &str,
    run_environment: &crate::validation::RunEnvironment,
) -> serde_json::Value {
    run_record_with_anomaly_documents(
        tool_version,
        timestamp,
        results,
        retained_location,
        crate::validation::EMBEDDED_ANOMALIES,
        run_environment,
    )
}

#[implements("FR-217-AC-13")]
#[implements("FR-217-AC-14")]
fn run_record_with_anomaly_documents(
    tool_version: &str,
    timestamp: &str,
    results: &[CaseResult],
    retained_location: &str,
    anomaly_documents: Option<&[crate::validation::EmbeddedFile]>,
    run_environment: &crate::validation::RunEnvironment,
) -> serde_json::Value {
    serde_json::json!({
        "schemaVersion": 1,
        "tool": "quoin",
        "toolVersion": tool_version,
        "os": std::env::consts::OS,
        "architecture": std::env::consts::ARCH,
        "suite": "SELFTEST",
        "timestamp": timestamp,
        "results": results,
        "retainedLocation": retained_location,
        "runEnvironment": run_environment,
        "validationInputs": crate::validation::embedded_inputs_value(),
        "anomalySet": crate::validation::anomaly_set_value(tool_version, anomaly_documents),
    })
}

fn ensure_supported_platform(os: &str) -> Result<(), String> {
    match os {
        "linux" => Ok(()),
        other => Err(format!(
            "unsupported-platform: quoin self-tests run on Linux only; current platform is {other}"
        )),
    }
}

fn find_evidence_store(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(|ancestor| {
        let evidence = ancestor.join("spec/evidence");
        evidence.is_dir().then_some(evidence)
    })
}

fn require_retained_destination(
    evidence_store: Option<&Path>,
    requested_output: Option<&Path>,
) -> Result<(), String> {
    if evidence_store.is_none() && requested_output.is_none() {
        return Err(
            "no repository evidence store; provide --out <path> to retain the run record"
                .to_owned(),
        );
    }
    Ok(())
}

fn record_path(evidence_store: &Path, timestamp: &str) -> PathBuf {
    let key = timestamp
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        .map(char::from)
        .collect::<String>();
    evidence_store
        .join("runs")
        .join("SELFTEST")
        .join(format!("{key}.json"))
}

fn absolute_path(working_directory: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_owned()
    } else {
        working_directory.join(path)
    }
}

fn write_record(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("run record path has no parent: {}", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("create run record directory {}: {error}", parent.display()))?;
    std::fs::write(path, bytes)
        .map_err(|error| format!("write run record {}: {error}", path.display()))
}

fn retain_run_record(
    bytes: &[u8],
    store_path: Option<&Path>,
    explicit_output: Option<&Path>,
) -> Result<Option<String>, String> {
    if let Some(path) = store_path {
        write_record(path, bytes)?;
    }
    if let Some(path) = explicit_output
        && store_path != Some(path)
    {
        write_record(path, bytes)?;
    }
    if explicit_output.is_some() {
        return Ok(None);
    }
    String::from_utf8(bytes.to_vec())
        .map(Some)
        .map_err(|error| format!("canonical run record is not UTF-8: {error}"))
}

#[implements("FR-235-AC-10")]
fn linux_target(os: &str, architecture: &str) -> Result<&'static str, String> {
    if os != "linux" {
        return Err(format!(
            "unsupported-platform: self-test runner requires Linux, got {os}"
        ));
    }
    match architecture {
        "x86_64" => Ok("x86_64-unknown-linux-gnu"),
        "aarch64" => Ok("aarch64-unknown-linux-gnu"),
        other => Err(format!(
            "unsupported-platform: no self-test runner for Linux {other}"
        )),
    }
}

#[implements("FR-235-AC-10")]
fn cached_runner_path(version: &semver::Version, target: &str) -> Result<PathBuf, String> {
    let cache_root = std::env::var_os("QUOIN_SELFTEST_CACHE_DIR")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .ok_or_else(|| "cannot locate self-test runner cache: HOME is not set".to_owned())?;
    Ok(cached_runner_path_for_root(&cache_root, version, target))
}

fn cached_runner_path_for_root(
    cache_root: &Path,
    version: &semver::Version,
    target: &str,
) -> PathBuf {
    cache_root
        .join("quoin")
        .join("selftest")
        .join(format!("v{version}"))
        .join(target)
        .join(RUNNER_NAME)
}

#[implements("FR-235-AC-10")]
fn runner_asset_name(version: &semver::Version, target: &str) -> String {
    format!("{RUNNER_NAME}-v{version}-{target}.tar.gz")
}

#[implements("FR-235-AC-10")]
fn missing_runner_instructions(
    version: &semver::Version,
    target: &str,
    runner_path: &Path,
) -> String {
    let asset = runner_asset_name(version, target);
    let url = format!("https://github.com/agent-ix/quoin/releases/download/v{version}/{asset}");
    let cache_directory = runner_path.parent().unwrap_or_else(|| Path::new("."));
    format!(
        "matching self-test runner is unavailable for Quoin {version} on {target}; `quoin selftest --run` makes no network requests and started no tests. Download {url} and extract its {RUNNER_NAME} file to {} before running self-test again",
        cache_directory.display()
    )
}

fn ensure_executable(path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("inspect self-test runner {}: {error}", path.display()))?;
    if !metadata.file_type().is_file() {
        return Err(format!(
            "self-test runner is not a regular file: {}",
            path.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(format!(
                "self-test runner is not executable: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

#[implements("FR-235-AC-6", "FR-235-AC-10")]
fn runner_test_ids(runner: &Path) -> Result<BTreeSet<String>, String> {
    let directory = tempfile::tempdir()
        .map_err(|error| format!("create runner inspection directory: {error}"))?;
    let home =
        tempfile::tempdir().map_err(|error| format!("create runner inspection HOME: {error}"))?;
    let mut command = ProcessCommand::new(runner);
    command.args(["--list", "--format", "terse"]);
    let output = execute_command(command, directory.path(), home.path(), CASE_TIMEOUT, &[])?;
    if output.timed_out {
        return Err("self-test runner test list timed out".to_owned());
    }
    if !output.status.success() {
        return Err(format!(
            "self-test runner could not list tests ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let listing = String::from_utf8(output.stdout)
        .map_err(|error| format!("self-test runner test list is not UTF-8: {error}"))?;
    Ok(listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .map(str::to_owned)
        .collect())
}

fn version_output(binary: &Path) -> Result<String, String> {
    let output = ProcessCommand::new(binary)
        .arg("--version")
        .output()
        .map_err(|error| format!("read quoin version: {error}"))?;
    if !output.status.success() {
        return Err(format!("quoin --version exited with {}", output.status));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("quoin version is not UTF-8: {error}"))
}

#[implements("FR-235-AC-6")]
fn list() -> Response {
    let rendered = SELF_TEST_CASES
        .iter()
        .map(|case| case.id)
        .collect::<Vec<_>>()
        .join("\n");
    Response::ok(serde_json::json!({
        "rendered": rendered,
        "renderedStream": "stdout",
    }))
}

fn select_cases(arguments: &ArgMatches) -> Result<Vec<&'static SelfTestCase>, String> {
    let requested = arguments
        .get_many::<String>("case")
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>();
    select_case_ids(SELF_TEST_CASES, &requested)
}

#[implements("FR-235-AC-6")]
fn select_case_ids<'a>(
    cases: &'a [SelfTestCase],
    requested: &[String],
) -> Result<Vec<&'a SelfTestCase>, String> {
    if requested.is_empty() {
        return Ok(cases.iter().collect());
    }

    let available = cases.iter().map(|case| case.id).collect::<BTreeSet<_>>();
    if let Some(unknown) = requested
        .iter()
        .map(String::as_str)
        .find(|id| !available.contains(id))
    {
        return Err(format!("unknown self-test case id {unknown:?}"));
    }

    let requested = requested
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    Ok(cases
        .iter()
        .filter(|case| requested.contains(case.id))
        .collect())
}

#[derive(Debug, serde::Serialize)]
struct CaseResult {
    id: String,
    status: &'static str,
    criteria: Vec<String>,
    detail: String,
    stderr: String,
}

struct ProcessOutput {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
}

#[implements("FR-235-AC-1")]
#[implements("FR-235-AC-3")]
#[implements("FR-235-AC-7")]
fn run_case(
    case: &SelfTestCase,
    runner_binary: &Path,
    quoin_binary: &Path,
    tool_version: &str,
    timeout: Duration,
) -> CaseResult {
    let timeout = timeout.min(CASE_TIMEOUT);
    let case_dir = match tempfile::tempdir() {
        Ok(directory) => directory,
        Err(error) => {
            return case_error(case, format!("create case directory: {error}"), "");
        }
    };
    let home = match tempfile::tempdir() {
        Ok(directory) => directory,
        Err(error) => {
            return case_error(case, format!("create empty HOME: {error}"), "");
        }
    };

    let mut command = ProcessCommand::new(runner_binary);
    command
        .args(["--exact", case.id, "--nocapture", "--test-threads=1"])
        .env("QUOIN_SELFTEST_BINARY", quoin_binary)
        .env("QUOIN_SELFTEST_EXPECT_VERSION", tool_version);
    let output = match execute_command(
        command,
        case_dir.path(),
        home.path(),
        timeout,
        &[
            ("QUOIN_SELFTEST_BINARY", quoin_binary.as_os_str()),
            (
                "QUOIN_SELFTEST_EXPECT_VERSION",
                std::ffi::OsStr::new(tool_version),
            ),
        ],
    ) {
        Ok(output) => output,
        Err(error) => return case_error(case, error, ""),
    };
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.timed_out {
        return case_error(
            case,
            format!("timeout after {} seconds", timeout.as_secs_f64()),
            &stderr,
        );
    }
    let runner_stdout = String::from_utf8_lossy(&output.stdout);
    let case_line = format!("test {} ", case.id);
    let case_passed = runner_stdout
        .lines()
        .any(|line| line.starts_with(&case_line) && line.trim_end().ends_with("ok"));
    let case_failed = runner_stdout
        .lines()
        .any(|line| line.starts_with(&case_line) && line.trim_end().ends_with("FAILED"));
    if !case_passed && !case_failed {
        return case_error(
            case,
            "runner did not report the selected test outcome".to_owned(),
            &stderr,
        );
    }
    CaseResult {
        id: case.id.to_owned(),
        status: if output.status.success() && case_passed {
            "pass"
        } else {
            "fail"
        },
        criteria: vec![case.criterion.to_owned()],
        detail: if output.status.success() {
            String::new()
        } else {
            format!(
                "runner test exited with {}: {}",
                output.status, runner_stdout
            )
        },
        stderr,
    }
}

fn case_error(case: &SelfTestCase, detail: String, stderr: &str) -> CaseResult {
    CaseResult {
        id: case.id.to_owned(),
        status: "error",
        criteria: vec![case.criterion.to_owned()],
        detail,
        stderr: stderr.to_owned(),
    }
}

#[implements("FR-235-AC-7")]
fn execute_command(
    mut command: ProcessCommand,
    case_tmp: &Path,
    home: &Path,
    timeout: Duration,
    extra_env: &[(&str, &std::ffi::OsStr)],
) -> Result<ProcessOutput, String> {
    #[cfg(target_os = "linux")]
    let _subreaper = SubreaperGuard::acquire()?;
    command
        .current_dir(case_tmp)
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("TMPDIR", case_tmp)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra_env {
        command.env(key, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("execute selected test: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "case stdout pipe was not created".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "case stderr pipe was not created".to_owned())?;
    #[cfg(target_os = "linux")]
    let pipe_links = [
        pipe_link(stdout.as_raw_fd())?,
        pipe_link(stderr.as_raw_fd())?,
    ];
    let stdout_reader = thread::spawn(move || read_pipe(stdout));
    let stderr_reader = thread::spawn(move || read_pipe(stderr));
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let mut status = None;
    loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(result) => status = result,
                Err(error) => {
                    terminate_process_group(&mut child)?;
                    let _ = child.wait();
                    return Err(format!("wait for case process: {error}"));
                }
            }
        }
        if status.is_some() && stdout_reader.is_finished() && stderr_reader.is_finished() {
            break;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            #[cfg(target_os = "linux")]
            let timeout_status = {
                let descendants = case_processes(child.id(), &pipe_links);
                cleanup_timed_out_case(&mut child, descendants)?
            };
            #[cfg(not(target_os = "linux"))]
            let timeout_status = {
                terminate_process_group(&mut child)?;
                child
                    .wait()
                    .map_err(|error| format!("reap timed-out case process: {error}"))?
            };
            status = Some(timeout_status);
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let status = status.ok_or_else(|| "case process exited without a status".to_owned())?;
    let stdout = stdout_reader
        .join()
        .map_err(|_| "case stdout reader panicked".to_owned())?
        .map_err(|error| format!("read case stdout: {error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "case stderr reader panicked".to_owned())?
        .map_err(|error| format!("read case stderr: {error}"))?;
    Ok(ProcessOutput {
        status,
        stdout,
        stderr,
        timed_out,
    })
}

#[cfg(test)]
fn execute_script(
    script: &Path,
    quoin_binary: &Path,
    case_tmp: &Path,
    home: &Path,
    timeout: Duration,
) -> Result<ProcessOutput, String> {
    let mut command = ProcessCommand::new("/bin/sh");
    command
        .args([
            "-c",
            "trap 'case_status=$?; trap - EXIT; wait; exit \"$case_status\"' EXIT; case_script=$1; shift; . \"$case_script\"",
        ])
        .arg(script)
        .arg(script);
    execute_command(
        command,
        case_tmp,
        home,
        timeout,
        &[("QUOIN", quoin_binary.as_os_str())],
    )
}

#[cfg(target_os = "linux")]
fn cleanup_timed_out_case(
    child: &mut std::process::Child,
    descendants: Result<BTreeSet<i32>, String>,
) -> Result<std::process::ExitStatus, String> {
    let mut cleanup_errors = Vec::new();
    let descendants = match descendants {
        Ok(descendants) => Some(descendants),
        Err(error) => {
            cleanup_errors.push(format!("enumerate timed-out case descendants: {error}"));
            None
        }
    };
    if let Err(error) = terminate_process_group(child) {
        cleanup_errors.push(format!("terminate timed-out case process group: {error}"));
    }
    let reaped_status = match child.wait() {
        Ok(status) => Some(status),
        Err(error) => {
            cleanup_errors.push(format!("reap timed-out case process: {error}"));
            None
        }
    };
    if let Some(descendants) = descendants {
        if let Err(error) = terminate_case_descendants(&descendants) {
            cleanup_errors.push(format!("terminate timed-out case descendants: {error}"));
        }
    }
    if !cleanup_errors.is_empty() {
        return Err(format!(
            "timeout cleanup failed: {}",
            cleanup_errors.join("; ")
        ));
    }
    reaped_status.ok_or_else(|| "timed-out case process was not reaped".to_owned())
}

#[cfg(target_os = "linux")]
fn pipe_link(fd: std::os::fd::RawFd) -> Result<std::path::PathBuf, String> {
    std::fs::read_link(format!("/proc/self/fd/{fd}"))
        .map_err(|error| format!("read case output pipe: {error}"))
}

#[cfg(target_os = "linux")]
fn case_processes(root: u32, pipe_links: &[std::path::PathBuf]) -> Result<BTreeSet<i32>, String> {
    let root = i32::try_from(root).map_err(|_| "case process id is invalid".to_owned())?;
    let mut roots = direct_children()?;
    roots.insert(root);
    let mut processes = BTreeSet::new();
    for candidate in roots {
        let tree = process_tree(candidate)?;
        if candidate == root || tree.iter().any(|pid| holds_case_pipe(*pid, pipe_links)) {
            processes.extend(tree);
        }
    }
    Ok(processes)
}

#[cfg(target_os = "linux")]
fn direct_children() -> Result<BTreeSet<i32>, String> {
    let tasks = std::fs::read_dir("/proc/self/task")
        .map_err(|error| format!("list case supervisor threads: {error}"))?;
    let mut children = BTreeSet::new();
    for task in tasks {
        let task = task.map_err(|error| format!("read case supervisor thread: {error}"))?;
        let contents = match std::fs::read_to_string(task.path().join("children")) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("read case supervisor children: {error}")),
        };
        for child in contents.split_whitespace() {
            let pid = child
                .parse::<i32>()
                .map_err(|error| format!("parse case child process id: {error}"))?;
            children.insert(pid);
        }
    }
    Ok(children)
}

#[cfg(target_os = "linux")]
fn process_tree(root: i32) -> Result<BTreeSet<i32>, String> {
    let mut pending = vec![root];
    let mut processes = BTreeSet::new();
    while let Some(parent) = pending.pop() {
        if processes.contains(&parent) {
            continue;
        }
        let tasks = match std::fs::read_dir(format!("/proc/{parent}/task")) {
            Ok(tasks) => tasks,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("list case process tasks: {error}")),
        };
        processes.insert(parent);
        for task in tasks {
            let task = task.map_err(|error| format!("read case process task: {error}"))?;
            let contents = match std::fs::read_to_string(task.path().join("children")) {
                Ok(contents) => contents,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("read case descendants: {error}")),
            };
            for child in contents.split_whitespace() {
                let pid = child
                    .parse::<i32>()
                    .map_err(|error| format!("parse case descendant process id: {error}"))?;
                pending.push(pid);
            }
        }
    }
    Ok(processes)
}

#[cfg(target_os = "linux")]
fn holds_case_pipe(pid: i32, pipe_links: &[std::path::PathBuf]) -> bool {
    let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    fds.filter_map(Result::ok)
        .filter_map(|fd| std::fs::read_link(fd.path()).ok())
        .any(|target| pipe_links.contains(&target))
}

#[cfg(target_os = "linux")]
fn terminate_case_descendants(descendants: &BTreeSet<i32>) -> Result<(), String> {
    for child in descendants {
        if let Some(pid) = rustix::process::Pid::from_raw(*child) {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
    for child in descendants {
        if let Some(pid) = rustix::process::Pid::from_raw(*child) {
            match rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::empty()) {
                Ok(_) | Err(rustix::io::Errno::CHILD) => {}
                Err(error) => return Err(format!("reap case descendant: {error}")),
            }
        }
    }
    Ok(())
}

fn read_pipe(mut pipe: impl std::io::Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(unix)]
fn terminate_process_group(child: &mut std::process::Child) -> Result<(), String> {
    let pid = i32::try_from(child.id()).map_err(|_| "case process id is invalid".to_owned())?;
    let pid =
        rustix::process::Pid::from_raw(pid).ok_or_else(|| "case process id is zero".to_owned())?;
    let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
    let deadline = Instant::now() + TERMINATION_GRACE;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => thread::sleep(Duration::from_millis(5)),
        }
    }
    let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    Ok(())
}

#[cfg(not(unix))]
fn terminate_process_group(_child: &mut std::process::Child) -> Result<(), String> {
    Err("self-tests require a Unix process-group API".to_owned())
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "in a test, a panic is the failure report"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    fn unavailable_run_environment() -> crate::validation::RunEnvironment {
        crate::validation::RunEnvironment {
            checkouts: [
                "agent-ix/spec-objects-safety",
                "agent-ix/spec-objects-security",
            ]
            .into_iter()
            .map(
                |expected_repository| crate::validation::RepositoryCheckout {
                    expected_repository: expected_repository.to_owned(),
                    repository: None,
                    revision: None,
                    path: None,
                    available: false,
                },
            )
            .collect(),
            temporary_directory: crate::validation::TemporaryDirectory {
                path: None,
                writable: false,
            },
        }
    }

    #[trace("FR-235-AC-6")]
    #[test]
    fn tc_229_case_selection_is_unique_and_follows_release_configuration_order() {
        let matches = command()
            .try_get_matches_from([
                "selftest",
                "--run",
                "--case",
                SELF_TEST_CASES[1].id,
                "--case",
                SELF_TEST_CASES[0].id,
                "--case",
                SELF_TEST_CASES[1].id,
            ])
            .expect("the repeated case flags parse");
        let selected = select_cases(&matches).expect("the case ids are configured");
        assert_eq!(selected, [&SELF_TEST_CASES[0], &SELF_TEST_CASES[1],]);
    }

    #[trace("FR-235-AC-6")]
    #[test]
    fn tc_229_command_requires_one_mode_and_cases_require_run() {
        assert!(command().try_get_matches_from(["selftest"]).is_err());
        assert!(
            command()
                .try_get_matches_from(["selftest", "--list", "--run"])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from(["selftest", "--list", "--case", SELF_TEST_CASES[0].id])
                .is_err()
        );
        assert!(
            command()
                .try_get_matches_from(["selftest", "--run", "--out", "result.json"])
                .is_ok()
        );
    }

    #[trace("FR-235-AC-10")]
    #[test]
    fn tc_229_runner_target_requires_supported_linux_architecture() {
        assert_eq!(
            linux_target("linux", "x86_64"),
            Ok("x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            linux_target("linux", "aarch64"),
            Ok("aarch64-unknown-linux-gnu")
        );
        assert!(linux_target("macos", "aarch64").is_err());
        assert!(linux_target("linux", "riscv64").is_err());
    }

    #[trace("FR-235-AC-10")]
    #[test]
    fn tc_229_runner_cache_is_keyed_by_exact_version_and_target() {
        let root = tempfile::tempdir().expect("temporary cache root");
        let version = semver::Version::parse("0.38.2").expect("release version parses");
        let path = cached_runner_path_for_root(root.path(), &version, "x86_64-unknown-linux-gnu");
        assert_eq!(
            path,
            root.path()
                .join("quoin/selftest/v0.38.2/x86_64-unknown-linux-gnu/quoin-selftest-runner")
        );
        assert_eq!(
            runner_asset_name(&version, "x86_64-unknown-linux-gnu"),
            "quoin-selftest-runner-v0.38.2-x86_64-unknown-linux-gnu.tar.gz"
        );
        let missing = missing_runner_instructions(&version, "x86_64-unknown-linux-gnu", &path);
        assert!(missing.contains("makes no network requests and started no tests"));
        assert!(missing.contains("https://github.com/agent-ix/quoin/releases/download/v0.38.2/quoin-selftest-runner-v0.38.2-x86_64-unknown-linux-gnu.tar.gz"));
        assert!(
            missing.contains(
                path.parent()
                    .expect("runner parent")
                    .to_str()
                    .expect("utf-8 path")
            )
        );
    }

    #[trace("FR-235-AC-6")]
    #[test]
    fn tc_229_unknown_case_is_rejected_before_execution() {
        let matches = command()
            .try_get_matches_from(["selftest", "--run", "--case", "missing-case"])
            .expect("case selection parses before semantic validation");
        let error = select_cases(&matches).expect_err("unknown case ids are rejected");
        assert!(error.contains("missing-case"));
    }

    #[trace("FR-235-AC-6")]
    #[test]
    fn tc_229_list_shows_release_configuration_order() {
        let listed = list();
        assert_eq!(
            listed
                .payload
                .get("rendered")
                .and_then(serde_json::Value::as_str),
            Some(
                "tc_selftest_runner_cli_reports_exact_installed_version\ntc_selftest_runner_cli_lists_configured_test_ids"
            )
        );
    }

    #[trace("FR-235-AC-10")]
    #[test]
    fn tc_229_runner_test_list_is_read_from_compiled_target() {
        let root = tempfile::tempdir().expect("temporary runner root");
        let runner = root.path().join("runner");
        std::fs::write(
            &runner,
            "#!/bin/sh\nprintf 'tc_selftest_runner_cli_reports_exact_installed_version: test\\ntc_selftest_runner_cli_lists_configured_test_ids: test\\n'\n",
        )
        .expect("the fake test target is written");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mut permissions = std::fs::metadata(&runner)
                .expect("runner metadata")
                .permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&runner, permissions).expect("runner is executable");
        }
        assert!(
            runner_test_ids(&runner)
                .expect("the list command succeeds")
                .contains("tc_selftest_runner_cli_reports_exact_installed_version")
        );
    }

    #[trace("FR-236-AC-6")]
    #[test]
    fn tc_230_evidence_store_search_uses_nearest_ancestor() {
        let root = tempfile::tempdir().expect("a temporary repository");
        let outer_evidence = root.path().join("spec/evidence");
        std::fs::create_dir_all(&outer_evidence).expect("the outer evidence store exists");
        let nested = root.path().join("nested");
        std::fs::create_dir_all(nested.join("spec/evidence"))
            .expect("the nested evidence store exists");
        let start = nested.join("worktree");
        std::fs::create_dir_all(&start).expect("the nested working directory exists");
        assert_eq!(
            find_evidence_store(&start),
            Some(nested.join("spec/evidence"))
        );
        assert_eq!(
            record_path(Path::new("/repo/spec/evidence"), "2026-11-24T19:30:01.123Z"),
            PathBuf::from("/repo/spec/evidence/runs/SELFTEST/2026-11-24T193001123Z.json")
        );
    }

    #[trace("FR-236-AC-5")]
    #[test]
    fn tc_230_no_store_requires_explicit_run_record_destination() {
        assert!(require_retained_destination(None, None).is_err());
        assert!(require_retained_destination(None, Some(Path::new("result.json"))).is_ok());
        assert!(require_retained_destination(Some(Path::new("spec/evidence")), None).is_ok());
    }

    #[trace("FR-236-AC-1", "FR-236-AC-2", "FR-236-AC-4")]
    #[trace("FR-217-AC-1")]
    #[test]
    fn tc_230_run_record_serializes_run_context_and_case_outcomes() {
        let results = vec![
            CaseResult {
                id: "passing-case".to_owned(),
                status: "pass",
                criteria: vec!["FR-235-AC-10".to_owned()],
                detail: String::new(),
                stderr: String::new(),
            },
            CaseResult {
                id: "unavailable-case".to_owned(),
                status: "error",
                criteria: vec!["FR-235-AC-10".to_owned()],
                detail: "matching runner is unavailable".to_owned(),
                stderr: String::new(),
            },
        ];
        let record = run_record(
            "0.38.2\n",
            "2026-11-25T12:00:00Z",
            &results,
            "/repo/spec/evidence/runs/SELFTEST/run.json",
            &unavailable_run_environment(),
        );
        assert_eq!(record["tool"], "quoin");
        assert_eq!(record["toolVersion"], "0.38.2\n");
        assert_eq!(record["os"], std::env::consts::OS);
        assert_eq!(record["architecture"], std::env::consts::ARCH);
        assert_eq!(record["suite"], "SELFTEST");
        assert_eq!(record["timestamp"], "2026-11-25T12:00:00Z");
        assert_eq!(record["results"].as_array().expect("case results").len(), 2);
        assert_eq!(record["results"][0]["status"], "pass");
        assert_eq!(record["results"][1]["status"], "error");
        assert_eq!(
            record["results"][1]["detail"],
            "matching runner is unavailable"
        );
        assert!(record["runEnvironment"].is_object());
        assert!(record["validationInputs"].is_object());
        assert_eq!(
            record["anomalySet"]["producerVersion"],
            record["toolVersion"]
        );
    }

    #[trace("FR-235-AC-8")]
    #[test]
    fn tc_229_out_and_stdout_preserve_exact_run_record_bytes() {
        let root = tempfile::tempdir().expect("a temporary evidence root");
        let bytes = b"{\n  \"status\": \"pass\"\n}\n";
        let store_path = root.path().join("spec/evidence/runs/SELFTEST/run.json");
        let output_path = root.path().join("requested.json");
        let stdout = retain_run_record(bytes, Some(&store_path), Some(&output_path))
            .expect("the run record is retained");
        assert_eq!(stdout, None);
        assert_eq!(
            std::fs::read(&store_path).expect("store record exists"),
            bytes
        );
        assert_eq!(
            std::fs::read(&output_path).expect("output record exists"),
            bytes
        );
        let stdout_path = root.path().join("stdout.json");
        let stdout = retain_run_record(bytes, Some(&stdout_path), None)
            .expect("stdout is retained at the evidence store");
        assert_eq!(
            stdout.as_deref(),
            Some(std::str::from_utf8(bytes).expect("record is UTF-8"))
        );
        assert_eq!(
            std::fs::read(&stdout_path).expect("stdout record exists"),
            bytes
        );
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-235-AC-7")]
    #[test]
    fn tc_229_timeout_cleanup_preserves_an_unrelated_child_process() {
        let mut unrelated = ProcessCommand::new("/bin/sh")
            .args(["-c", "sleep 5"])
            .spawn()
            .expect("the unrelated child starts");
        let case_tmp = tempfile::tempdir().expect("a temporary case directory");
        let home = tempfile::tempdir().expect("an empty home directory");
        let script_path = case_tmp.path().join("run.sh");
        std::fs::write(&script_path, "#!/bin/sh\nsleep 5\n").expect("timeout script is written");
        let output = execute_script(
            &script_path,
            Path::new("/bin/true"),
            case_tmp.path(),
            home.path(),
            Duration::from_millis(100),
        )
        .expect("the timed-out child is terminated and reaped");
        assert!(output.timed_out);
        let unrelated_status = unrelated
            .try_wait()
            .expect("the unrelated child can be checked");
        let _ = unrelated.kill();
        let _ = unrelated.wait();
        assert!(
            unrelated_status.is_none(),
            "timeout cleanup killed an unrelated child"
        );
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-235-AC-7")]
    #[test]
    fn tc_229_timeout_kills_detached_descendant_after_it_closes_both_pipes() {
        let root = tempfile::tempdir().expect("a temporary test root");
        let pid_path = root.path().join("detached.pid");
        let script = format!(
            "#!/bin/sh\nsetsid sh -c 'echo $$ > \"{}\"; exec sleep 5' >/dev/null 2>&1 &\nsleep 5 &\nexit 0\n",
            pid_path.display()
        );
        let case_tmp = tempfile::tempdir().expect("a temporary case directory");
        let home = tempfile::tempdir().expect("an empty home directory");
        let script_path = case_tmp.path().join("run.sh");
        std::fs::write(&script_path, script).expect("the timeout script is written");
        let output = execute_script(
            &script_path,
            Path::new("/bin/true"),
            case_tmp.path(),
            home.path(),
            Duration::from_millis(100),
        )
        .expect("the timed-out case and detached descendants are terminated");
        assert!(output.timed_out);
        let pid = std::fs::read_to_string(&pid_path)
            .expect("the detached child's pid was recorded")
            .trim()
            .parse::<u32>()
            .expect("the recorded pid is numeric");
        let survived = Path::new(&format!("/proc/{pid}")).exists();
        if survived {
            if let Some(pid) = rustix::process::Pid::from_raw(i32::try_from(pid).expect("pid fits"))
            {
                let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
            }
        }
        assert!(
            !survived,
            "detached child {pid} survived after closing both case pipes"
        );
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-235-AC-7")]
    #[test]
    fn tc_229_timeout_cleanup_reaps_case_when_proc_scan_fails() {
        let mut command = ProcessCommand::new("/bin/sh");
        command.args(["-c", "sleep 5"]);
        {
            use std::os::unix::process::CommandExt as _;
            command.process_group(0);
        }
        let mut child = command.spawn().expect("the case process starts");
        let pid = child.id();
        let error = cleanup_timed_out_case(
            &mut child,
            Err("simulated proc enumeration failure".to_owned()),
        )
        .expect_err("the scan failure is reported after cleanup");
        assert!(error.contains("simulated proc enumeration failure"));
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "case process was not reaped"
        );
    }
}
