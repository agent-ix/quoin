// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! One process with a bound on its time and its output, and nothing on stderr.

use std::io::{Read as _, Write as _};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ix_trace_rs::implements;

/// How long to wait between two looks at a running process.
const LOOK: Duration = Duration::from_millis(5);

/// What a process may use.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    pub(super) time: Duration,
    pub(super) output: u64,
}

/// How a process ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ended {
    /// By itself, or by a signal that did not come from here: then without a
    /// status.
    Exited {
        status: Option<i32>,
        output: Vec<u8>,
    },
    /// Stopped at the limit of time.
    TimeLimit,
    /// Stopped at the limit of output.
    OutputLimit,
    /// Stopped because `cancelled` said so.
    Cancelled,
    /// It could not be started.
    NotStarted,
}

enum Captured {
    Whole(Vec<u8>),
    TooMuch,
}

/// Run `command` with `input` on its stdin.
#[implements("FR-280-AC-10", "FR-280-AC-12")]
pub(super) fn run(
    mut command: Command,
    input: Vec<u8>,
    bounds: Bounds,
    cancelled: &mut dyn FnMut() -> bool,
) -> Ended {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // It can quote an event.
        .stderr(Stdio::null());
    apart(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Ended::NotStarted;
    };
    if let Some(mut stdin) = child.stdin.take() {
        // A process that ends before it has read everything breaks the pipe,
        // and its status and summary say what that means.
        thread::spawn(move || stdin.write_all(&input));
    }
    let mut reader = child
        .stdout
        .take()
        .map(|stdout| thread::spawn(move || capture(stdout, bounds.output)));
    let deadline = Instant::now() + bounds.time;
    let ended = wait(&mut child, &mut reader, deadline, cancelled);
    if !matches!(ended, Ended::Exited { .. }) {
        stop(&mut child);
    }
    ended
}

fn capture(stdout: ChildStdout, limit: u64) -> Captured {
    let mut output = Vec::new();
    // An output that breaks off is no valid summary, so the error adds nothing.
    let _ = stdout
        .take(limit.saturating_add(1))
        .read_to_end(&mut output);
    if output.len() as u64 > limit {
        Captured::TooMuch
    } else {
        Captured::Whole(output)
    }
}

fn wait(
    child: &mut Child,
    reader: &mut Option<JoinHandle<Captured>>,
    deadline: Instant,
    cancelled: &mut dyn FnMut() -> bool,
) -> Ended {
    let mut status = None;
    let mut output = None;
    loop {
        if reader.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(finished) = reader.take()
        {
            match finished.join() {
                Ok(Captured::TooMuch) => return Ended::OutputLimit,
                Ok(Captured::Whole(bytes)) => output = Some(bytes),
                Err(_) => output = Some(Vec::new()),
            }
        }
        if status.is_none() {
            // Without an answer of the system there is no status either.
            status = child
                .try_wait()
                .map_or(Some(None), |ended| ended.map(|status| status.code()));
        }
        // Both, because a process can end before its output has been read.
        if let (Some(status), Some(output)) = (status, &mut output) {
            return Ended::Exited {
                status,
                output: std::mem::take(output),
            };
        }
        if cancelled() {
            return Ended::Cancelled;
        }
        if Instant::now() >= deadline {
            return Ended::TimeLimit;
        }
        thread::sleep(LOOK);
    }
}

/// Keep the signals of the terminal away from the process: the first one stops
/// only the reading.
#[cfg(unix)]
fn apart(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0);
}

#[cfg(windows)]
fn apart(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0200;
    command.creation_flags(CREATE_NEW_PROCESS_GROUP);
}

/// Stop the process and what it started. An error means that it has ended.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::process::Command;
    use std::time::{Duration, Instant};

    use ix_trace_rs::trace;

    use super::{Bounds, Ended, run};

    const LONG: Duration = Duration::from_secs(60);

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    fn ended(script: &str, time: Duration, output: u64) -> Ended {
        let bounds = Bounds { time, output };
        run(shell(script), b"in\n".to_vec(), bounds, &mut || false)
    }

    #[trace("FR-280-AC-14")]
    #[test]
    fn tc_1555_106_input_output_and_status_are_passed_on() {
        let exited = |status, output: &str| Ended::Exited {
            status,
            output: output.as_bytes().to_vec(),
        };
        assert_eq!(ended("cat; exit 10", LONG, 100), exited(Some(10), "in\n"));
        assert_eq!(ended("kill -9 $$", LONG, 100), exited(None, ""));
        let missing = Command::new("/nonexistent/fsl");
        let bounds = Bounds {
            time: LONG,
            output: 1,
        };
        assert_eq!(
            run(missing, Vec::new(), bounds, &mut || false),
            Ended::NotStarted
        );
    }

    #[trace("FR-280-AC-10")]
    #[test]
    fn tc_1555_107_each_limit_stops_the_process_and_what_it_started() {
        let begun = Instant::now();
        let short = Duration::from_millis(200);
        assert_eq!(ended("sleep 300 & wait", short, 100), Ended::TimeLimit);
        // The child of the shell holds stdout open after the shell has ended.
        assert_eq!(ended("sleep 300 &", short, 100), Ended::TimeLimit);
        assert_eq!(ended("exec cat /dev/zero", LONG, 100), Ended::OutputLimit);
        assert!(matches!(
            ended("printf 0123456789", LONG, 10),
            Ended::Exited {
                status: Some(0),
                ..
            }
        ));
        assert_eq!(ended("printf 0123456789", LONG, 9), Ended::OutputLimit);
        assert!(begun.elapsed() < LONG, "nothing waited for the sleep");
    }

    #[trace("FR-280-AC-12")]
    #[test]
    fn tc_1555_108_a_cancelled_process_is_stopped() {
        let begun = Instant::now();
        let bounds = Bounds {
            time: LONG,
            output: 100,
        };
        let mut looks = 0;
        let mut cancelled = || {
            looks += 1;
            looks > 3
        };
        assert_eq!(
            run(shell("sleep 300"), Vec::new(), bounds, &mut cancelled),
            Ended::Cancelled
        );
        assert!(begun.elapsed() < LONG);
    }
}
