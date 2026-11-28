// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Command-level test IDs shipped in the Quoin self-test runner (FR-235).

#[cfg(target_os = "linux")]
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

use ix_trace_rs::trace;

fn quoin_binary() -> PathBuf {
    std::env::var_os("QUOIN_SELFTEST_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_quoin")))
}

#[trace("FR-235-AC-1", "FR-235-AC-10")]
#[test]
fn tc_selftest_runner_cli_reports_exact_installed_version() {
    let output = Command::new(quoin_binary())
        .arg("--version")
        .output()
        .expect("the selected Quoin binary starts");
    assert!(
        output.status.success(),
        "quoin --version exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "quoin --version wrote unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual = String::from_utf8(output.stdout).expect("version output is UTF-8");
    if let Some(expected) = std::env::var_os("QUOIN_SELFTEST_EXPECT_VERSION") {
        let expected = expected.to_string_lossy();
        assert_eq!(actual, expected, "installed command version differs");
    } else {
        assert!(
            actual.starts_with("0."),
            "unexpected Quoin version output: {actual:?}"
        );
    }
}

#[trace("FR-235-AC-6")]
#[test]
fn tc_selftest_runner_cli_lists_configured_test_ids() {
    let output = Command::new(quoin_binary())
        .args(["selftest", "--list"])
        .output()
        .expect("the selected Quoin binary starts");
    assert!(
        output.status.success(),
        "quoin selftest --list exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let actual = String::from_utf8(output.stdout).expect("self-test list is UTF-8");
    assert!(
        actual.contains("tc_selftest_runner_cli_reports_exact_installed_version"),
        "the configured version check is absent from selftest --list: {actual:?}"
    );
    assert!(
        actual.contains("tc_selftest_runner_cli_lists_configured_test_ids"),
        "the configured list check is absent from selftest --list: {actual:?}"
    );
}

#[cfg(target_os = "linux")]
#[trace("FR-235-AC-10")]
#[test]
fn tc_selftest_missing_runner_refuses_without_network_access() {
    let root = tempfile::tempdir().expect("temporary self-test root");
    let cache = root.path().join("empty-cache");
    let output_path = root.path().join("selftest.json");
    let proxy = TcpListener::bind("127.0.0.1:0").expect("local network sentinel binds");
    proxy
        .set_nonblocking(true)
        .expect("the network sentinel is nonblocking");
    let proxy_url = format!("http://{}", proxy.local_addr().expect("sentinel address"));

    let output = Command::new(quoin_binary())
        .current_dir(root.path())
        .args(["selftest", "--run", "--out"])
        .arg(&output_path)
        .env("QUOIN_SELFTEST_CACHE_DIR", &cache)
        .env("HTTPS_PROXY", &proxy_url)
        .env("https_proxy", &proxy_url)
        .env("HTTP_PROXY", &proxy_url)
        .env("http_proxy", &proxy_url)
        .env("ALL_PROXY", &proxy_url)
        .env("all_proxy", &proxy_url)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .expect("the installed Quoin binary starts");
    assert!(!output.status.success(), "a missing runner fails closed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("matching self-test runner is unavailable"),
        "{stderr}"
    );
    assert!(
        stderr.contains("makes no network requests and started no tests"),
        "{stderr}"
    );
    assert!(
        !output_path.exists(),
        "missing runner started no test and wrote no record"
    );
    let deadline = Instant::now() + Duration::from_millis(100);
    let mut received_request = false;
    while Instant::now() < deadline {
        match proxy.accept() {
            Ok((_stream, _address)) => {
                received_request = true;
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("inspect local network sentinel: {error}"),
        }
    }
    assert!(
        !received_request,
        "missing runner attempted an HTTP request before failing closed"
    );
}
