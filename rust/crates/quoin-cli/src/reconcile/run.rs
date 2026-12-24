// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Runs the programs of a replay, each case in its own empty directory
//! (FR-302). Standard streams are files, so no pipe can block a run.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;
use quoin_core::error::CoreError;
use quoin_core::reconcile::replay::{Case, Outcome, Program, ReplayRequest, compare};
use quoin_core::reconcile::{Difference, Summary, refused};

/// The bytes of one stream, and of all files of one run.
const MAX_OUTPUT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const POLL: Duration = Duration::from_millis(5);
const TIMEOUT: &str = "timeout";

#[implements("FR-302-AC-1", "FR-302-AC-2")]
pub(super) fn replay(
    stage: &str,
    directory: &Path,
    request: &ReplayRequest,
    cases: &[Case],
) -> Result<(Vec<Difference>, Summary), CoreError> {
    let timeout = Duration::from_secs(request.timeout_seconds()?);
    let mut differences = Vec::new();
    let mut stderr_not_compared = 0;
    for case in cases {
        let run = |program: &Program| {
            execute(directory, program, case, timeout)
                .map_err(|error| refused(format!("case `{}`: {error}", case.id)))
        };
        let (old, compare_stderr) = match (&request.old, case.recorded()) {
            (Some(old), _) => {
                let old = run(old)?;
                if old.exit == TIMEOUT {
                    return Err(refused(format!(
                        "case `{}`: the old program reached the time limit",
                        case.id
                    )));
                }
                (old, true)
            }
            (None, Some(recorded)) => recorded,
            (None, None) => {
                return Err(refused(format!(
                    "case `{}` has no expected outputs",
                    case.id
                )));
            }
        };
        stderr_not_compared += usize::from(!compare_stderr);
        let new = run(&request.new)?;
        differences.extend(compare(
            stage,
            &case.id,
            &old,
            &new,
            compare_stderr,
            request.json_stdout,
        ));
    }
    let summary = Summary::Replay {
        cases: cases.len(),
        stderr_not_compared,
    };
    Ok((differences, summary))
}

/// A path with a separator is relative to the request; a bare name is found on
/// `PATH`.
fn program_path(directory: &Path, program: &str) -> PathBuf {
    if Path::new(program).components().count() > 1 || program.starts_with('.') {
        directory.join(program)
    } else {
        PathBuf::from(program)
    }
}

fn execute(
    directory: &Path,
    program: &Program,
    case: &Case,
    timeout: Duration,
) -> Result<Outcome, String> {
    let io = |error: std::io::Error| error.to_string();
    let scratch = tempfile::tempdir().map_err(io)?;
    let work = scratch.path().join("work");
    fs::create_dir(&work).map_err(io)?;
    for (path, content) in &case.files {
        let path = work.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        fs::write(path, content).map_err(io)?;
    }
    let [stdin, stdout, stderr] =
        ["stdin", "stdout", "stderr"].map(|name| scratch.path().join(name));
    fs::write(&stdin, &case.stdin).map_err(io)?;
    let mut command = Command::new(program_path(directory, &program.program));
    command
        .args(&program.args)
        .args(&case.args)
        .current_dir(&work)
        .stdin(Stdio::from(File::open(&stdin).map_err(io)?))
        .stdout(Stdio::from(File::create(&stdout).map_err(io)?))
        .stderr(Stdio::from(File::create(&stderr).map_err(io)?));
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start `{}`: {error}", program.program))?;
    let status = wait(&mut child, timeout, &[&stdout, &stderr]);
    stop(&mut child);
    let status = status?;
    let mut files = BTreeMap::new();
    let mut remaining = MAX_OUTPUT_BYTES;
    collect(&work, "", &mut files, &mut remaining)?;
    Ok(Outcome {
        exit: status.map_or_else(|| TIMEOUT.to_owned(), exit_text),
        stdout: bounded(&stdout, MAX_OUTPUT_BYTES)?,
        stderr: bounded(&stderr, MAX_OUTPUT_BYTES)?,
        files,
    })
}

/// The exit status, or `None` when the time limit ended the run.
#[implements("FR-302-AC-4")]
fn wait(
    child: &mut Child,
    timeout: Duration,
    streams: &[&PathBuf],
) -> Result<Option<ExitStatus>, String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Ok(Some(status));
        }
        let too_long = streams
            .iter()
            .any(|path| fs::metadata(path).is_ok_and(|file| file.len() > MAX_OUTPUT_BYTES));
        if too_long {
            return Err(format!("output exceeds {MAX_OUTPUT_BYTES} bytes"));
        }
        if started.elapsed() >= timeout {
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
}

/// End the run and what it started.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        // The group is already gone when nothing is left to end.
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn exit_text(status: ExitStatus) -> String {
    if let Some(code) = status.code() {
        return code.to_string();
    }
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("signal {signal}");
    }
    status.to_string()
}

fn bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err(format!("output exceeds {MAX_OUTPUT_BYTES} bytes"));
    }
    Ok(bytes)
}

/// Every file below `directory`, by its `/`-separated path.
fn collect(
    directory: &Path,
    prefix: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
    remaining: &mut u64,
) -> Result<(), String> {
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        let name = name.to_str().ok_or("a written file name is not UTF-8")?;
        let path = format!("{prefix}{name}");
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files, remaining)?;
        } else if kind.is_file() {
            if files.len() >= MAX_FILES {
                return Err(format!("the run left more than {MAX_FILES} files"));
            }
            let bytes = bounded(&entry.path(), *remaining)?;
            *remaining -= u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
            files.insert(path, bytes);
        } else {
            return Err(format!("`{path}` is a link or special file"));
        }
    }
    Ok(())
}
