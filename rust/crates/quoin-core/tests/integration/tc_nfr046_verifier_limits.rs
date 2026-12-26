// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A verifier that hangs or floods is refused within its limits (NFR-046).

#![cfg(unix)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::path::Path;
use std::process::Output;
use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use quoin_core::runtime::{
    VerifierLimits, engineering_assurance_call_offline_within, engineering_assurance_version_within,
};
use serde_json::json;

const TIME_REFUSAL: &str = "engineering-assurance exceeded the time limit of 300 ms";

/// Larger than any pipe buffer, so an unread request blocks its writer.
const REQUEST_BYTES: usize = 1024 * 1024;

fn short() -> VerifierLimits {
    VerifierLimits {
        timeout: Duration::from_millis(300),
        max_stream_bytes: 4096,
    }
}

/// A generous time limit, so that only the byte limit can refuse.
fn capped() -> VerifierLimits {
    VerifierLimits {
        timeout: Duration::from_secs(60),
        max_stream_bytes: 4096,
    }
}

/// Run `body` as the verifier, and require it to return well before the
/// stand-in would end on its own.
fn call(directory: &Path, body: &str, limits: VerifierLimits) -> Result<Output, String> {
    let verifier = directory.join("verifier");
    quoin_test_support::write_script(&verifier, format!("#!/bin/sh\n{body}\n").as_bytes())
        .expect("publish verifier script fixture");
    let started = Instant::now();
    let result = engineering_assurance_call_offline_within(
        &verifier,
        "probe",
        &json!({"padding": "x".repeat(REQUEST_BYTES)}),
        limits,
    );
    assert!(started.elapsed() < Duration::from_secs(20), "{body}");
    result
}

#[trace("NFR-046-AC-1")]
#[test]
fn a_hanging_verifier_is_refused_at_the_time_limit() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    for body in [
        // Never reads its request, never answers.
        "exec sleep 30",
        // A verdict already written is not returned from an unfinished run.
        "printf verified; exec sleep 30",
        // Closes both streams and stays alive.
        "cat >/dev/null; exec >&- 2>&-; exec sleep 30",
    ] {
        let refusal = call(directory.path(), body, short()).unwrap_err();
        assert_eq!(refusal, TIME_REFUSAL, "{body}");
    }
}

#[trace("NFR-046-AC-2")]
#[test]
fn a_flooding_verifier_is_refused_at_the_output_limit() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    for (body, stream) in [
        ("exec cat /dev/zero", "stdout"),
        ("exec cat /dev/zero >&2", "stderr"),
    ] {
        let refusal = call(directory.path(), body, capped()).unwrap_err();
        assert_eq!(
            refusal,
            format!("engineering-assurance {stream} exceeded the output limit of 4096 bytes")
        );
    }
}

#[trace("NFR-046-AC-3")]
#[test]
fn a_child_holding_the_pipes_does_not_hold_the_call() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    let survived = directory.path().join("survived");
    // The child outlives an exited parent, then a killed one.
    for tail in ["exit 0", "exec sleep 30"] {
        let body = format!(
            "(sleep 1; : >'{}') & printf verified; {tail}",
            survived.display()
        );
        let refusal = call(directory.path(), &body, short()).unwrap_err();
        assert_eq!(refusal, TIME_REFUSAL, "{tail}");
    }
    std::thread::sleep(Duration::from_secs(2));
    assert!(!survived.exists(), "the verifier's child was left running");
}

/// A child in another session is beyond the group kill; the call still returns.
#[cfg(target_os = "linux")]
#[trace("NFR-046-AC-3")]
#[test]
fn a_detached_child_holding_the_pipes_does_not_hold_the_call() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    let refusal = call(directory.path(), "setsid sleep 30 & exit 0", short()).unwrap_err();
    assert_eq!(refusal, TIME_REFUSAL);
}

#[trace("NFR-046-AC-4")]
#[test]
fn output_at_the_limit_is_returned_whole_and_one_byte_more_is_refused() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    for status in [0, 7] {
        let body = format!("head -c 4096 /dev/zero; head -c 4096 /dev/zero >&2; exit {status}");
        let output = call(directory.path(), &body, capped()).expect("output at the limit");
        assert_eq!(output.status.code(), Some(status));
        assert_eq!(output.stdout, vec![0; 4096]);
        assert_eq!(output.stderr, vec![0; 4096]);
    }
    for (body, stream) in [
        ("head -c 4097 /dev/zero", "stdout"),
        ("head -c 4097 /dev/zero >&2; exit 7", "stderr"),
    ] {
        let refusal = call(directory.path(), body, capped()).unwrap_err();
        assert_eq!(
            refusal,
            format!("engineering-assurance {stream} exceeded the output limit of 4096 bytes")
        );
    }
}

#[trace("NFR-046-AC-5")]
#[test]
fn a_missing_verifier_is_unavailable() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    let refusal = engineering_assurance_call_offline_within(
        &directory.path().join("absent"),
        "probe",
        &json!({}),
        short(),
    )
    .unwrap_err();
    assert!(
        refusal.starts_with("engineering-assurance is unavailable: "),
        "{refusal}"
    );
}

#[trace("NFR-046-AC-6")]
#[test]
fn a_hanging_or_flooding_version_call_is_refused() {
    let directory = tempfile::tempdir().expect("temporary verifier directory");
    let verifier = directory.path().join("verifier");
    for (body, limits, expected) in [
        ("exec sleep 30", short(), TIME_REFUSAL),
        (
            "exec cat /dev/zero",
            capped(),
            "engineering-assurance stdout exceeded the output limit of 4096 bytes",
        ),
        (
            "exec cat /dev/zero >&2",
            capped(),
            "engineering-assurance stderr exceeded the output limit of 4096 bytes",
        ),
    ] {
        quoin_test_support::write_script(&verifier, format!("#!/bin/sh\n{body}\n").as_bytes())
            .expect("publish verifier script fixture");
        let started = Instant::now();
        let refusal = engineering_assurance_version_within(&verifier, limits).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(20), "{body}");
        assert_eq!(refusal, expected, "{body}");
    }
}

/// A process standing in for quoin, to be signalled.
mod signals {
    use std::os::unix::process::ExitStatusExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use ix_trace_rs::trace;
    use quoin_core::runtime::engineering_assurance_call_offline;
    use rustix::process::{Pid, Signal, kill_process};
    use serde_json::json;

    const ROLE: &str = "QUOIN_SIGNALLED_DIRECTORY";
    const ROLE_TEST: &str = "tc_nfr046_verifier_limits::signals::stand_in_quoin";

    fn script(directory: &Path, name: &str, body: &str) -> PathBuf {
        let path = directory.join(name);
        quoin_test_support::write_script(&path, format!("#!/bin/sh\n{body}\n").as_bytes())
            .expect("publish verifier script fixture");
        path
    }

    fn wait_for(path: &Path) {
        let started = Instant::now();
        while !path.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "{}",
                path.display()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Not a test by itself: the process the tests below signal. It completes
    /// one call, then either holds two hanging calls at once or idles.
    #[test]
    #[ignore = "run as a child process by the signal tests"]
    fn stand_in_quoin() {
        let Some(directory) = std::env::var_os(ROLE).map(PathBuf::from) else {
            return;
        };
        let quick = script(&directory, "quick", "exit 0");
        engineering_assurance_call_offline(&quick, "probe", &json!({})).expect("quick call");
        if directory.join("idle").exists() {
            std::fs::write(directory.join("ready-0"), "").expect("ready");
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let calls: Vec<_> = (0..2)
            .map(|call| {
                // The verifier's own child leaves a mark unless it is ended.
                let body = format!(
                    "(sleep 2; : >'{0}/survived-{call}') & : >'{0}/ready-{call}'; wait",
                    directory.display()
                );
                let verifier = script(&directory, &format!("hang-{call}"), &body);
                std::thread::spawn(move || {
                    engineering_assurance_call_offline(&verifier, "probe", &json!({}))
                })
            })
            .collect();
        for call in calls {
            let _ = call.join();
        }
    }

    /// Start the stand-in, optionally under a shell that first ignores SIGHUP.
    fn stand_in(directory: &Path, ignore_hangup: bool) -> Child {
        let test = std::env::current_exe().expect("test binary path");
        let mut command = if ignore_hangup {
            let mut shell = Command::new("/bin/sh");
            shell
                .args(["-c", "trap '' HUP; exec \"$0\" \"$@\""])
                .arg(test);
            shell
        } else {
            Command::new(test)
        };
        command
            .args(["--exact", ROLE_TEST, "--ignored"])
            .env(ROLE, directory)
            .stdout(Stdio::null())
            .spawn()
            .expect("start the stand-in")
    }

    fn send(child: &Child, signal: Signal) {
        let pid = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        kill_process(pid.expect("child pid"), signal).expect("signal the stand-in");
    }

    /// The signal that ended the child; a child that outlives it is killed.
    fn ending_signal(child: &mut Child) -> Option<i32> {
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait().expect("wait for the stand-in") {
                return status.signal();
            }
            if started.elapsed() > Duration::from_secs(10) {
                child.kill().expect("kill the stand-in");
                child.wait().expect("reap the stand-in");
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[trace("NFR-046-AC-7")]
    #[test]
    fn a_signal_ends_every_running_verifier_and_then_quoin() {
        for signal in [Signal::INT, Signal::TERM, Signal::HUP] {
            let directory = tempfile::tempdir().expect("temporary verifier directory");
            let mut child = stand_in(directory.path(), false);
            wait_for(&directory.path().join("ready-0"));
            wait_for(&directory.path().join("ready-1"));
            send(&child, signal);
            assert_eq!(
                ending_signal(&mut child),
                Some(signal.as_raw()),
                "{signal:?}"
            );
            std::thread::sleep(Duration::from_secs(3));
            for call in 0..2 {
                let survived = directory.path().join(format!("survived-{call}"));
                assert!(
                    !survived.exists(),
                    "{signal:?} left verifier {call} running"
                );
            }
        }
    }

    #[trace("NFR-046-AC-7")]
    #[test]
    fn a_signal_after_the_calls_still_ends_quoin() {
        let directory = tempfile::tempdir().expect("temporary verifier directory");
        std::fs::write(directory.path().join("idle"), "").expect("role");
        let mut child = stand_in(directory.path(), false);
        wait_for(&directory.path().join("ready-0"));
        send(&child, Signal::TERM);
        assert_eq!(ending_signal(&mut child), Some(Signal::TERM.as_raw()));
    }

    #[cfg(target_os = "linux")]
    #[trace("NFR-046-AC-7")]
    #[test]
    fn a_signal_quoin_was_started_to_ignore_stays_ignored() {
        let directory = tempfile::tempdir().expect("temporary verifier directory");
        std::fs::write(directory.path().join("idle"), "").expect("role");
        let mut child = stand_in(directory.path(), true);
        wait_for(&directory.path().join("ready-0"));
        send(&child, Signal::HUP);
        std::thread::sleep(Duration::from_secs(1));
        assert!(child.try_wait().expect("poll the stand-in").is_none());
        send(&child, Signal::TERM);
        assert_eq!(ending_signal(&mut child), Some(Signal::TERM.as_raw()));
    }
}
