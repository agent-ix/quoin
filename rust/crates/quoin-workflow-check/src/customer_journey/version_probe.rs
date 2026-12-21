// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A bounded prerequisite probe whose output never enters retained evidence.

use ix_trace_rs::implements;
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const MAX_VERSION_BYTES: u64 = 4096;

pub(super) enum Probe {
    Completed { status: ExitStatus, stdout: Vec<u8> },
    Unavailable,
    Failed,
    TimedOut,
}

// The output file avoids blocking on a full pipe, or a pipe inherited by a
// launcher descendant. The file is anonymous and the read is bounded.
#[implements("IT-004-SC-04")]
pub(super) fn run(mut command: Command, root: &Path, timeout: Duration) -> Probe {
    let Ok(mut output) = tempfile::tempfile_in(root) else {
        return Probe::Failed;
    };
    let Ok(writer) = output.try_clone() else {
        return Probe::Failed;
    };
    command.stdout(Stdio::from(writer)).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let Ok(mut child) = command.spawn() else {
        return Probe::Unavailable;
    };
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Err(_) => {
                terminate(&mut child);
                return Probe::Failed;
            }
            Ok(None) if Instant::now() >= deadline => {
                terminate(&mut child);
                return Probe::TimedOut;
            }
            Ok(None) => thread::sleep(POLL_INTERVAL),
        }
    };
    let mut stdout = Vec::new();
    if output.seek(SeekFrom::Start(0)).is_err()
        || output
            .take(MAX_VERSION_BYTES + 1)
            .read_to_end(&mut stdout)
            .is_err()
        || u64::try_from(stdout.len()).is_ok_and(|length| length > MAX_VERSION_BYTES)
    {
        return Probe::Failed;
    }
    Probe::Completed { status, stdout }
}

fn terminate(child: &mut Child) {
    // The published npm launchers can spawn a native CLI. Terminate their
    // whole process group on expiry, then reap the immediate child.
    #[cfg(unix)]
    if let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}
