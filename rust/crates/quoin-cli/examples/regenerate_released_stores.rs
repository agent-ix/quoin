// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Writes `tests/fixtures/released-stores` anew, with the packages that npmjs
//! serves. From `rust/`, with `npm` on `PATH`:
//!
//! ```text
//! cargo build -p quoin-cli
//! cargo run -p quoin-cli --example regenerate_released_stores
//! ```
//!
//! `v<release>` holds what that release alone wrote. `mixed/v<release>` and
//! `mixed/v<release>-gc` hold what a team gets that uses this version and that
//! release on one store: this version records two suites, the tag of a test is
//! removed, `-gc` records both again and collects, and the release records a third
//! one. A release refuses to record a suite that holds a run of this version.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::print_stdout,
    reason = "a developer command: a panic names the step that failed"
)]

#[path = "../tests/suite_registry/mod.rs"]
mod suite_registry;
#[path = "../tests/released_store_support/mod.rs"]
mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use support::{
    LOG, MONITOR_RELEASE, RECORDED_SOURCE, RELEASES, SARIF, SPEC, TESTS, VIOLATION, results,
};

const MODULE: &str = include_str!("../tests/fixtures/recorded-failures-module.yaml");
const REFUTED: &str = include_str!(
    "../../../../tests/fixtures/evidence/differential-report-v2/agreement-refuted.json"
);
const NPMJS: &str = "https://registry.npmjs.org/";

struct Repository {
    folder: tempfile::TempDir,
}

impl Repository {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let root = folder.path();
        for sub in ["repo/spec", "repo/tests", "home"] {
            fs::create_dir_all(root.join(sub)).expect("a folder");
        }
        fs::write(root.join("repo/manifest.yaml"), MODULE).expect("the module");
        fs::write(root.join("repo/spec/FR-001.md"), SPEC).expect("the spec");
        let repository = Self { folder };
        repository.source(RECORDED_SOURCE);
        repository
    }

    fn root(&self) -> PathBuf {
        self.folder.path().join("repo")
    }

    fn source(&self, text: &str) {
        fs::write(self.root().join("tests/t.rs"), text).expect("the tests");
    }

    /// Run `quoin`; the caller judges the exit status.
    fn quoin(&self, quoin: &Path, arguments: &[&str]) -> bool {
        let output = Command::new(quoin)
            .args(arguments)
            .current_dir(self.root())
            .env("IX_HOME", self.folder.path().join("home"))
            .env("GIT_CEILING_DIRECTORIES", self.folder.path())
            .output()
            .expect("quoin runs");
        println!(
            "  {arguments:?}: {} {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
        output.status.success()
    }

    fn record(
        &self,
        quoin: &Path,
        (suite, second): (&str, u32),
        [adapter, tool]: [&str; 2],
        content: &str,
        extra: &[&str],
    ) {
        let input = self.folder.path().join("results");
        fs::write(&input, content).expect("the results");
        let timestamp = format!("2026-12-20T00:00:{second:02}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", suite];
        arguments.extend(["--adapter", adapter, "--tool", tool]);
        arguments.extend(["--timestamp", &timestamp]);
        arguments.extend(["--results", input.to_str().expect("a UTF-8 path")]);
        arguments.extend(extra);
        self.quoin(quoin, &arguments);
    }

    fn save(&self, to: &Path) {
        if to.exists() {
            fs::remove_dir_all(to).expect("the old store is removed");
        }
        copy(&self.root().join("spec/evidence"), to);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("a folder");
    for entry in fs::read_dir(from).expect("a readable store") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("a copy");
        }
    }
}

/// The binary of the published platform package of this host.
fn install(release: &str, into: &Path) -> PathBuf {
    let status = Command::new("npm")
        .args(["install", "--no-audit", "--no-fund", "--prefix"])
        .arg(into)
        .arg(format!("@agent-ix/quoin@{release}"))
        .args(["--userconfig", "/dev/null", "--registry", NPMJS])
        .arg(format!("--@agent-ix:registry={NPMJS}"))
        .status()
        .expect("npm runs");
    assert!(status.success(), "npm install of {release}");
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "aarch64") => Some("darwin-arm64"),
        _ => None,
    };
    let platform = platform.expect("a released package is named for this host");
    into.join(format!("node_modules/@agent-ix/quoin-{platform}/bin/quoin"))
}

/// 0.40.1 reads the report as its analyzer wrote it, with `pgm01Envelope`.
fn refuted(release: &str) -> String {
    if release != "0.40.1" {
        return REFUTED.to_owned();
    }
    let mut report: serde_json::Value = serde_json::from_str(REFUTED).expect("the report");
    let envelope = serde_json::json!({
        "dependency": "agent-ix/filament-contract-ir#20",
        "status": "unavailable",
    });
    let members = report.as_object_mut().expect("an object");
    members.insert("pgm01Envelope".to_owned(), envelope);
    *report.pointer_mut("/producer/version").expect("a version") = "0.1.0".into();
    report.to_string()
}

fn alone(release: &str, quoin: &Path, to: &Path) {
    let repository = Repository::new();
    let nextest = ["entries", "cargo-nextest 0.9.100"];
    repository.record(quoin, ("UNIT", 1), nextest, &results(&TESTS, &[]), &[]);
    repository.record(
        quoin,
        ("UNIT", 2),
        nextest,
        &results(&TESTS, &["holds"]),
        &[],
    );
    repository.record(
        quoin,
        ("DIFF", 3),
        ["differential-report", "filament-analyze 0.1.0"],
        &refuted(release),
        &["--discharges", "FR-001-AC-5", "--run-kind", "analysis"],
    );
    repository.record(quoin, ("SCAN", 4), ["sarif", "scanner 1.0.0"], SARIF, &[]);
    let mut inspected = vec!["UNIT"];
    if release == MONITOR_RELEASE {
        let log = repository.folder.path().join("log");
        fs::write(&log, LOG).expect("the log");
        repository.record(
            quoin,
            ("MON", 5),
            ["fsl-monitor", "fsl monitor 1.0.0"],
            VIOLATION,
            &[
                "--discharges",
                "FR-001-AC-6",
                "--log",
                log.to_str().expect("a UTF-8 path"),
            ],
        );
        inspected.push("MON");
    }
    for suite in inspected {
        let arguments = ["evidence", "inspect-mocks", "--suite", suite];
        assert!(repository.quoin(quoin, &arguments), "inspect-mocks");
    }
    repository.save(to);
}

fn mixed(current: &Path, quoin: &Path, collect: bool, to: &Path) {
    let repository = Repository::new();
    // This version records only declared suites (FR-030-AC-80).
    suite_registry::declare_suites(&repository.root(), &["SUITE-1", "SUITE-2"]);
    let nextest = ["entries", "cargo-nextest 0.9.100"];
    let works = results(&[("works", "FR-001-AC-1")], &[]);
    repository.record(current, ("SUITE-1", 1), nextest, &works, &[]);
    repository.record(current, ("SUITE-2", 2), nextest, &works, &[]);
    repository.source(&RECORDED_SOURCE.replacen("#[trace(\"FR-001-AC-1\")]\n", "", 1));
    if collect {
        repository.record(current, ("SUITE-1", 3), nextest, &works, &[]);
        repository.record(current, ("SUITE-2", 4), nextest, &works, &[]);
        assert!(repository.quoin(current, &["evidence", "gc"]), "gc");
    }
    repository.record(quoin, ("OLD", 5), nextest, &works, &[]);
    repository.save(to);
}

fn main() {
    let current = std::env::current_exe()
        .expect("this program's path")
        .ancestors()
        .nth(2)
        .expect("the build folder")
        .join("quoin");
    assert!(current.is_file(), "run `cargo build -p quoin-cli` first");
    let stores = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/released-stores");
    for release in RELEASES {
        println!("{release}");
        let package = tempfile::tempdir().expect("a temporary folder");
        let quoin = install(release, package.path());
        alone(release, &quoin, &stores.join(format!("v{release}")));
        for (collect, suffix) in [(false, ""), (true, "-gc")] {
            let to = stores.join(format!("mixed/v{release}{suffix}"));
            mixed(&current, &quoin, collect, &to);
        }
    }
}
