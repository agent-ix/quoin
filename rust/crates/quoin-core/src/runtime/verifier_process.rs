// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Verifier process groups, and the signals that end quoin while one runs.
//!
//! A verifier has its own process group, so a signal sent to quoin or to its
//! foreground group does not reach it. From the first verifier call on, a
//! thread ends every running verifier group on such a signal and then takes
//! the signal's default action, so quoin still dies of it. The thread stays for
//! the life of the process: `signal-hook` cannot put a default disposition
//! back, so an idle listener has to keep acting as the default.

use std::process::{Child, Command};

#[cfg(unix)]
mod unix {
    use std::process::{Child, Command};
    use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError, mpsc};

    use rustix::process::{Pid, Signal, kill_process_group};
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::iterator::Signals;

    static RUNNING: Mutex<Vec<Pid>> = Mutex::new(Vec::new());
    static LISTENER: OnceLock<Result<(), String>> = OnceLock::new();

    fn running() -> MutexGuard<'static, Vec<Pid>> {
        RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn group_of(child: &Child) -> Option<Pid> {
        i32::try_from(child.id()).ok().and_then(Pid::from_raw)
    }

    pub(super) fn kill_group(group: Pid) {
        // The group is already gone when nothing is left to end.
        let _ = kill_process_group(group, Signal::KILL);
    }

    /// The ignored-signal mask, so that a signal quoin was started to ignore
    /// (`nohup`, a background shell job) stays ignored. Only Linux reports it
    /// without unsafe code.
    fn ignored_mask() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|status| {
                status
                    .lines()
                    .find_map(|line| line.strip_prefix("SigIgn:"))
                    .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok())
            })
            .unwrap_or(0)
    }

    fn listen() -> Result<(), String> {
        let (ready, registered) = mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let ignored = ignored_mask();
                let ending = [SIGINT, SIGTERM, SIGHUP]
                    .into_iter()
                    .filter(|signal| ignored & (1_u64 << (signal - 1)) == 0);
                let mut signals = match Signals::new(ending) {
                    Ok(signals) => signals,
                    Err(error) => {
                        let _ = ready.send(Err(error.to_string()));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                for signal in signals.forever() {
                    // Held to the end, so that no verifier starts meanwhile.
                    let groups = running();
                    groups.iter().copied().for_each(kill_group);
                    let _ = signal_hook::low_level::emulate_default_handler(signal);
                    drop(groups);
                }
            })
            .map_err(|error| error.to_string())?;
        registered.recv().map_err(|error| error.to_string())?
    }

    /// A verifier group that a signal must end, until this is dropped.
    pub(crate) struct Running(Option<Pid>);

    impl Drop for Running {
        fn drop(&mut self) {
            let mut groups = running();
            if let Some(at) = groups.iter().position(|group| Some(*group) == self.0) {
                groups.swap_remove(at);
            }
        }
    }

    pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, Running)> {
        LISTENER
            .get_or_init(listen)
            .clone()
            .map_err(std::io::Error::other)?;
        std::os::unix::process::CommandExt::process_group(command, 0);
        // Held across the spawn, so that a signal cannot miss the new group.
        let mut groups = running();
        let child = command.spawn()?;
        let group = group_of(&child);
        groups.extend(group);
        Ok((child, Running(group)))
    }
}

/// Spawn a verifier; keep the second value until the child has been reaped.
#[cfg(unix)]
pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, unix::Running)> {
    unix::spawn(command)
}

#[cfg(not(unix))]
pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, ())> {
    command.spawn().map(|child| (child, ()))
}

/// End a refused verifier and, on Unix, its process group.
pub(super) fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = unix::group_of(child) {
        unix::kill_group(group);
    }
    let _ = child.kill();
    let _ = child.wait();
}
