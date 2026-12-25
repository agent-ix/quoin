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
use quoin_core::runtime::{VerifierLimits, engineering_assurance_call_offline_within};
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
