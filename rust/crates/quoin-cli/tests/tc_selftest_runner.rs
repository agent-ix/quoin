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

use installed_binary::quoin_binary;

#[cfg(target_os = "linux")]
use std::net::TcpListener;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

use ix_trace_rs::trace;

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
        assert_eq!(
            result["criteria"],
            serde_json::json!(["FR-235-AC-1", "FR-235-AC-10"])
        );
    }
}

#[cfg(target_os = "linux")]
fn installed_version() -> String {
    let version = Command::new(quoin_binary())
        .arg("--version")
        .output()
        .expect("the selected Quoin binary starts");
    String::from_utf8(version.stdout)
        .expect("version output is UTF-8")
        .trim()
        .to_owned()
}

#[cfg(target_os = "linux")]
fn read_json(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).expect("the record was written"))
        .expect("the record is JSON")
}

/// The reviewer's stated tool and the programs the verifier runs, with the
/// version of one that reports it.
#[cfg(target_os = "linux")]
fn assert_external_tools(record: &serde_json::Value) {
    let tools = record["externalTools"].as_array().expect("external tools");
    let stated = serde_json::json!({"name": "sh", "version": "5.1", "statedBy": "reviewer"});
    assert!(tools.contains(&stated), "{record:#}");
    for name in [
        "/bin/sh",
        "/usr/bin/find",
        "/usr/bin/cksum",
        "/usr/bin/sort",
        "/usr/bin/comm",
    ] {
        assert!(
            tools
                .iter()
                .any(|tool| tool["name"] == name && tool["statedBy"] == "verifier"),
            "{name}: {record:#}"
        );
    }
    let find = tools.iter().find(|tool| tool["name"] == "/usr/bin/find");
    assert!(
        find.and_then(|tool| tool["version"].as_str())
            .is_some_and(|version| version.contains("find")),
        "{record:#}"
    );
}

/// This test executable is the runner, so the two cases of this target run
/// unmodified and under each seeded mismatch against the built binary.
#[cfg(target_os = "linux")]
#[trace("FR-237-AC-1", "FR-237-AC-3", "FR-237-AC-6")]
#[test]
fn tc_237_verify_records_identities_outcomes_and_detected_mismatches() {
    const VERSION_CASE: &str = "tc_selftest_runner_cli_reports_exact_installed_version";
    const LIST_CASE: &str = "tc_selftest_runner_cli_lists_configured_test_ids";
    let root = tempfile::tempdir().expect("temporary self-test root");
    let version = installed_version();
    let target = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    let directory = root
        .path()
        .join(format!("cache/quoin/selftest/v{version}/{target}"));
    std::fs::create_dir_all(&directory).expect("runner cache");
    let real = std::env::current_exe().expect("this test executable");
    write_runner(
        &directory.join("tc_selftest_runner"),
        &format!("#!/bin/sh\nexec '{}' \"$@\"\n", real.display()),
    );
    let authors = root.path().join("authors.json");
    std::fs::write(
        &authors,
        serde_json::json!({VERSION_CASE: ["Ada Author"], LIST_CASE: ["Ada Author"]}).to_string(),
    )
    .expect("case authors");
    let out = root.path().join("verification.json");

    let output = Command::new(quoin_binary())
        .current_dir(root.path())
        .args(["selftest", "--verify", "--out"])
        .arg(&out)
        .args(["--case", VERSION_CASE, "--case", LIST_CASE])
        .args(["--reviewer", "Rhea Viewer", "--case-authors"])
        .arg(&authors)
        .args(["--source-revision", "revision-1"])
        .args(["--external-tool", "sh=5.1"])
        .env("QUOIN_SELFTEST_CACHE_DIR", root.path().join("cache"))
        .output()
        .expect("the selected Quoin binary starts");

    // Whatever this binary was built from, it was not "revision-1", and two
    // cases are not the kit: the outcome can only be incomplete.
    let record = read_json(&out);
    assert_eq!(record["outcome"], "incomplete", "{record:#}");
    assert!(!output.status.success(), "{record:#}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "verification: incomplete"
    );
    assert_eq!(record["independence"], "incomplete");
    assert_eq!(
        record["kit"],
        serde_json::json!({"release": version, "target": target, "sourceRevision": "revision-1"})
    );
    assert_eq!(record["tools"][0]["name"], "quoin");
    assert_eq!(record["tools"][0]["version"], version.as_str());
    assert_eq!(record["tools"][0]["sourceRevision"], "revision-1");
    assert_ne!(record["tools"][0]["builtFromRevision"], "revision-1");
    assert_eq!(record["os"], std::env::consts::OS);
    assert_eq!(record["architecture"], std::env::consts::ARCH);
    assert_external_tools(&record);
    assert_eq!(record["reviewer"], "Rhea Viewer");
    assert!(
        record["unselectedCases"]
            .as_array()
            .is_some_and(|cases| !cases.is_empty()),
        "{record:#}"
    );

    let seeded = [
        (VERSION_CASE, &["exit", "stdout", "stderr"][..]),
        (LIST_CASE, &["exit", "stdout"][..]),
    ];
    for (index, (id, channels)) in seeded.into_iter().enumerate() {
        let case = &record["cases"][index];
        assert_eq!(case["id"], id);
        assert_eq!(case["authors"], serde_json::json!(["Ada Author"]));
        assert_eq!(case["status"], "pass", "{record:#}");
        assert_eq!(case["runRecord"], "verification.run.json");
        let mismatches = case["mismatches"].as_array().expect("mismatches");
        assert_eq!(mismatches.len(), channels.len(), "{record:#}");
        for (mismatch, channel) in mismatches.iter().zip(channels) {
            assert_eq!(mismatch["channel"], *channel);
            assert_eq!(mismatch["status"], "fail", "{record:#}");
            assert_eq!(mismatch["detected"], true, "{record:#}");
            assert!(
                mismatch["assertion"]
                    .as_str()
                    .is_some_and(|text| text.starts_with("panicked at")),
                "{record:#}"
            );
            assert_eq!(
                mismatch["runRecord"],
                format!("verification.seeded-{channel}.run.json")
            );
        }
    }

    let unmodified = read_json(&root.path().join("verification.run.json"));
    assert_eq!(unmodified["suite"], "SELFTEST");
    assert_eq!(unmodified["results"][1]["id"], LIST_CASE);
    assert_eq!(unmodified["results"][1]["status"], "pass");
    assert!(
        unmodified.get("sourceRevision").is_none(),
        "the run record carries no source revision"
    );
    let faulted = read_json(&root.path().join("verification.seeded-stderr.run.json"));
    assert_eq!(faulted["suite"], "SELFTEST-SEEDED-STDERR");
    assert_eq!(faulted["results"].as_array().map(Vec::len), Some(1));
    assert_eq!(faulted["results"][0]["status"], "fail");
}

#[cfg(target_os = "linux")]
#[trace("FR-237-AC-2", "FR-237-AC-4", "FR-237-CON-4")]
#[test]
fn tc_237_verify_without_a_runner_or_identities_records_every_case_as_not_executed() {
    let root = tempfile::tempdir().expect("temporary self-test root");
    let out = root.path().join("verification.json");
    // What an earlier run at the same destination would have left.
    let stale = root.path().join("verification.seeded-files.run.json");
    std::fs::write(&stale, "{}").expect("stale record");
    let output = Command::new(quoin_binary())
        .current_dir(root.path())
        .args(["selftest", "--verify", "--out"])
        .arg(&out)
        .env("QUOIN_SELFTEST_CACHE_DIR", root.path().join("empty"))
        .output()
        .expect("the selected Quoin binary starts");

    assert!(!output.status.success());
    assert!(!stale.exists(), "a seeded record of an earlier run remains");
    let record = read_json(&out);
    assert_eq!(record["outcome"], "incomplete", "{record:#}");
    assert_eq!(record["independence"], "incomplete");
    assert_eq!(record["reviewer"], serde_json::Value::Null);
    let listed = Command::new(quoin_binary())
        .args(["selftest", "--list"])
        .output()
        .expect("the selected Quoin binary starts");
    let listed = String::from_utf8(listed.stdout).expect("list is UTF-8");
    let cases = record["cases"].as_array().expect("cases");
    assert_eq!(
        cases
            .iter()
            .filter_map(|case| case["id"].as_str())
            .collect::<Vec<_>>(),
        listed.lines().collect::<Vec<_>>()
    );
    assert!(
        cases
            .iter()
            .all(|case| case["status"] == "not-executed"
                && case["runRecord"] == serde_json::Value::Null),
        "{record:#}"
    );
    let unmodified = read_json(&root.path().join("verification.run.json"));
    assert_eq!(
        unmodified["results"].as_array().map(Vec::len),
        Some(cases.len())
    );
    assert_eq!(unmodified["results"][0]["status"], "not-executed");
}
