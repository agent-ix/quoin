// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Command-level test IDs shipped in the Quoin self-test runner (FR-235).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

mod installed_binary;
#[cfg(unix)]
mod seeded_fault;

use installed_binary::quoin_binary;

#[cfg(target_os = "linux")]
use std::net::TcpListener;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

use ix_trace_rs::trace;

#[trace("FR-235-AC-1")]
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
    let shipped = include_str!("../selftest-tests.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .map(|(_, name)| name)
        .collect::<Vec<_>>();
    assert_eq!(
        actual.lines().collect::<Vec<_>>(),
        shipped,
        "the listed ids differ"
    );

    // Self-tests run on Linux only, so only there is the id reached.
    if cfg!(target_os = "linux") {
        let root = tempfile::tempdir().expect("a temporary directory");
        let record = root.path().join("record.json");
        let refused = Command::new(quoin_binary())
            .current_dir(root.path())
            .args(["selftest", "--run", "--case", "no-such-case", "--out"])
            .arg(&record)
            .output()
            .expect("the selected Quoin binary starts");
        assert!(!refused.status.success());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("no-such-case"),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
        assert!(!record.exists(), "a record was written");
    }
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

/// Write an executable runner script. A child shell writes the file, so this
/// process never holds it open for writing while another test forks.
#[cfg(target_os = "linux")]
fn write_runner(path: &std::path::Path, script: &str) {
    use std::io::Write as _;
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("the script writer starts");
    writer
        .stdin
        .take()
        .expect("script writer stdin")
        .write_all(script.as_bytes())
        .expect("the script is written");
    assert!(writer.wait().expect("script writer exits").success());
}

/// This test executable stands in the runner cache behind a wrapper that
/// changes one byte of the stdout the version test expects.
#[cfg(target_os = "linux")]
#[trace("FR-235-AC-2")]
#[test]
fn a_one_byte_stdout_mismatch_fails_the_case_and_names_it_and_its_criteria() {
    const CASE: &str = "tc_selftest_runner_cli_reports_exact_installed_version";
    let root = tempfile::tempdir().expect("temporary self-test root");
    let version = Command::new(quoin_binary())
        .arg("--version")
        .output()
        .expect("the selected Quoin binary starts");
    let version = String::from_utf8(version.stdout).expect("version output is UTF-8");
    // The same output with its first byte changed.
    let mut expected = version.clone().into_bytes();
    expected[0] = if expected[0] == b'9' { b'8' } else { b'9' };
    let expected = String::from_utf8(expected).expect("still UTF-8");
    let target = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    let directory = root
        .path()
        .join(format!("cache/quoin/selftest/v{}/{target}", version.trim()));
    std::fs::create_dir_all(&directory).expect("runner cache");
    let real = std::env::current_exe().expect("this test executable");
    let real = real.display();

    for (wrapper, status) in [
        (format!("#!/bin/sh\nexec '{real}' \"$@\"\n"), "pass"),
        (
            format!(
                "#!/bin/sh\nif [ \"$1\" = --list ]; then exec '{real}' \"$@\"; fi\n\
                 QUOIN_SELFTEST_EXPECT_VERSION='{expected}' exec '{real}' \"$@\"\n"
            ),
            "fail",
        ),
    ] {
        write_runner(&directory.join("tc_selftest_runner"), &wrapper);
        let out = root.path().join(format!("{status}.json"));
        let output = Command::new(quoin_binary())
            .current_dir(root.path())
            .args(["selftest", "--run", "--case", CASE, "--out"])
            .arg(&out)
            .env("QUOIN_SELFTEST_CACHE_DIR", root.path().join("cache"))
            .output()
            .expect("the selected Quoin binary starts");
        assert_eq!(output.status.success(), status == "pass");
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&out).expect("run record"))
                .expect("run record is JSON");
        let result = &record["results"][0];
        assert_eq!(result["status"], status, "{record}");
        assert_eq!(result["id"], CASE);
        assert_eq!(result["criteria"], serde_json::json!(["FR-235-AC-1"]));
    }
}

/// A faulted tool, seen by the real shipped check, fails the kit. The runner
/// installed here is this test executable, which holds that check. The fault
/// is in what the check reads: a tool that states another version.
#[cfg(target_os = "linux")]
#[trace("FR-297-AC-5")]
#[test]
fn tc_selftest_kit_reports_fail_for_a_tool_with_a_seeded_fault() {
    const CHECK: &str = "tc_selftest_runner_cli_reports_exact_installed_version";
    let quoin = quoin_binary();
    let version = Command::new(&quoin)
        .arg("--version")
        .output()
        .expect("quoin starts");
    let version = String::from_utf8(version.stdout).expect("version is UTF-8");
    for (faulted, expected) in [(false, "pass"), (true, "fail")] {
        let root = tempfile::tempdir().expect("a temporary root");
        let directory = root.path().join(format!(
            "cache/quoin/selftest/v{}/{}-unknown-linux-gnu",
            version.trim(),
            std::env::consts::ARCH
        ));
        std::fs::create_dir_all(&directory).expect("runner cache");
        let runner = std::env::current_exe().expect("this test executable");
        let tool = root.path().join("tool");
        let fault = if faulted {
            "if [ \"$1\" = --version ]; then echo 0.0.0-seeded; exit 0; fi\n"
        } else {
            ""
        };
        write_runner(
            &tool,
            &format!("#!/bin/sh\n{fault}exec '{}' \"$@\"\n", quoin.display()),
        );
        write_runner(
            &directory.join("tc_selftest_runner"),
            &format!(
                "#!/bin/sh\nQUOIN_SELFTEST_BINARY='{}' exec '{}' \"$@\"\n",
                tool.display(),
                runner.display()
            ),
        );
        let kit = root.path().join("kit.md");
        let output = Command::new(&quoin)
            .current_dir(root.path())
            .args([
                "selftest",
                "--run",
                "--case",
                CHECK,
                "--out",
                "selftest.json",
                "--kit",
            ])
            .arg(&kit)
            .env("QUOIN_SELFTEST_CACHE_DIR", root.path().join("cache"))
            .output()
            .expect("quoin starts");
        assert_eq!(
            output.status.success(),
            !faulted,
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let kit = std::fs::read_to_string(&kit).expect("the kit");
        let row = kit
            .lines()
            .find(|line| line.starts_with(&format!("| `{CHECK}` |")))
            .expect("the check's row");
        assert!(row.ends_with(&format!("| {expected} |")), "{row}");
        // The function's other test was not selected, so it did not run.
        let function = if faulted { "fail" } else { "not run" };
        assert!(
            kit.contains(&format!("| Self-test | {function} |")),
            "{kit}"
        );
    }
}

/// The Self-test function: a tool that leaves tests off its list.
#[cfg(unix)]
#[trace("FR-297-AC-5")]
#[test]
fn a_list_that_drops_tests_fails_the_self_test_check() {
    seeded_fault::require_failure(
        "tc_selftest_runner_cli_lists_configured_test_ids",
        "the listed ids differ",
        r#"if [ "$1" = selftest ] && [ "$2" = --list ]; then
  cut=$("$REAL" "$@" | head -2) && [ -n "$cut" ] && { printf '%s\n' "$cut"; exit 0; }
fi
exec "$REAL" "$@""#,
    );
}
