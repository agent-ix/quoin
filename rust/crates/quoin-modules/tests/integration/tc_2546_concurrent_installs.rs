// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Installs of two processes into one home (FR-019).
//!
//! The second process is this test binary, started again for the one ignored
//! test below. Its semantic gate stops while it judges the copy, which is the
//! longest part of an install and the one in which it holds the lock.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use quoin_modules::git::{GitResolver, ResolvedGitSource, Revision};
use quoin_modules::{
    InstallPaths, IxHome, ModuleInstaller, ModuleName, ModulesError, ModulesErrorCode, NoPacks,
    PermissiveGate, SemanticGate, SemanticVerdict, Source,
};

const SCRATCH: &str = "QUOIN_TEST_SECOND_INSTALL";
const LIMIT: Duration = Duration::from_secs(60);

struct NoGit;

impl GitResolver for NoGit {
    fn resolve(
        &self,
        _url: &str,
        _revision: Revision<'_>,
        _subdir: Option<&str>,
    ) -> Result<ResolvedGitSource, ModulesError> {
        panic!("these tests install from paths")
    }
}

/// Announces that it judges a copy, and accepts it after `release` exists.
struct WaitingGate {
    judging: PathBuf,
    release: PathBuf,
}

impl SemanticGate for WaitingGate {
    fn inspect(&self, _name: &ModuleName, _root: &Path) -> SemanticVerdict {
        fs::write(&self.judging, "").expect("announce the judgement");
        wait_for(&self.release);
        SemanticVerdict::default()
    }
}

fn wait_for(path: &Path) {
    let deadline = Instant::now() + LIMIT;
    while !path.exists() {
        assert!(Instant::now() < deadline, "no {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn paths(scratch: &Path) -> InstallPaths {
    InstallPaths::for_home(&IxHome::new(scratch.join("ixhome")))
}

fn source(scratch: &Path, name: &str) -> Source {
    let dir = scratch.join("src").join(name);
    fs::create_dir_all(&dir).expect("module directory");
    fs::write(dir.join("manifest.yaml"), format!("name: {name}\n")).expect("manifest");
    Source::Path {
        path: dir.to_string_lossy().into_owned(),
    }
}

/// Install `name` in this process.
fn install(scratch: &Path, name: &str) -> Result<(), ModulesError> {
    ModuleInstaller::new(paths(scratch), &NoGit, &PermissiveGate, &NoPacks)
        .install_ad_hoc(&source(scratch, name))
        .map(|_| ())
}

/// The registered modules whose folder holds a manifest.
fn installed(scratch: &Path) -> Vec<String> {
    let mut names = ModuleInstaller::new(paths(scratch), &NoGit, &PermissiveGate, &NoPacks)
        .list()
        .expect("registry")
        .into_iter()
        .filter(|module| {
            Path::new(&module.target_path)
                .join("manifest.yaml")
                .is_file()
        })
        .map(|module| module.name.to_string())
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn leftovers(scratch: &Path) -> Vec<PathBuf> {
    ModuleInstaller::new(paths(scratch), &NoGit, &PermissiveGate, &NoPacks)
        .leftovers()
        .expect("leftovers")
}

/// The second process: an install of `second` that stops in its gate.
struct SecondInstall(Child);

impl SecondInstall {
    fn start(scratch: &Path) -> Self {
        let child = Command::new(std::env::current_exe().expect("this test binary"))
            .args([
                "--exact",
                "--ignored",
                "tc_2546_concurrent_installs::second_process",
            ])
            .env(SCRATCH, scratch)
            .stdout(Stdio::null())
            .spawn()
            .expect("the second process starts");
        let second = Self(child);
        wait_for(&scratch.join("judging"));
        second
    }
}

impl Drop for SecondInstall {
    fn drop(&mut self) {
        // Already gone unless an assertion failed.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "the second process of the tests in this file"]
fn second_process() {
    let Some(scratch) = std::env::var_os(SCRATCH).map(PathBuf::from) else {
        return;
    };
    let gate = WaitingGate {
        judging: scratch.join("judging"),
        release: scratch.join("release"),
    };
    ModuleInstaller::new(paths(&scratch), &NoGit, &gate, &NoPacks)
        .install_ad_hoc(&source(&scratch, "second"))
        .expect("the second install");
}

#[trace("FR-019-AC-9")]
#[test]
fn tc_2546_040_two_installs_at_one_time_keep_both_modules_and_records() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let mut second = SecondInstall::start(scratch.path());

    let first = std::thread::scope(|scope| {
        let first = scope.spawn(|| install(scratch.path(), "first"));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!first.is_finished(), "the first install waits for the lock");
        assert_eq!(leftovers(scratch.path()), [] as [PathBuf; 0]);
        fs::write(scratch.path().join("release"), "").expect("release the second install");
        first.join().expect("no panic")
    });
    first.expect("the first install");
    assert!(second.0.wait().expect("second process").success());
    assert_eq!(installed(scratch.path()), ["first", "second"]);
    assert_eq!(leftovers(scratch.path()), [] as [PathBuf; 0]);
}

#[trace("FR-019-AC-9")]
#[test]
fn tc_2546_041_an_install_stops_when_another_process_keeps_the_lock() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    install(scratch.path(), "first").expect("a free store");
    let registry = fs::read(paths(scratch.path()).registry_path).expect("registry");
    let _second = SecondInstall::start(scratch.path());

    let started = Instant::now();
    let error = install(scratch.path(), "third").expect_err("the store is locked");
    assert_eq!(error.code(), ModulesErrorCode::StoreBusy);
    assert!(started.elapsed() < LIMIT, "the wait is bounded");
    let message = error.to_string();
    for part in [
        "another process",
        "within 10 seconds",
        "nothing was changed",
    ] {
        assert!(message.contains(part), "no {part}: {message}");
    }
    let name = ModuleName::new("first").expect("legal name");
    let error = ModuleInstaller::new(paths(scratch.path()), &NoGit, &PermissiveGate, &NoPacks)
        .remove(std::slice::from_ref(&name))
        .expect_err("a removal needs the lock too");
    assert_eq!(error.code(), ModulesErrorCode::StoreBusy);

    assert_eq!(installed(scratch.path()), ["first"]);
    assert_eq!(
        fs::read(paths(scratch.path()).registry_path).expect("registry"),
        registry
    );
}

#[trace("FR-019-AC-8", "FR-019-AC-9")]
#[test]
fn tc_2546_042_a_killed_install_blocks_nobody_and_its_folder_is_named() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let mut second = SecondInstall::start(scratch.path());
    second.0.kill().expect("kill the second process");
    second.0.wait().expect("the second process ended");

    let started = Instant::now();
    install(scratch.path(), "first").expect("the lock ended with its process");
    assert!(started.elapsed() < Duration::from_secs(5), "no wait");
    assert_eq!(installed(scratch.path()), ["first"]);

    // The install after it did not delete the folder.
    let staging = paths(scratch.path()).target_root.join(".quoin-install");
    let left = leftovers(scratch.path());
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].parent(), Some(staging.as_path()));
    assert!(left[0].join("new/second/manifest.yaml").is_file());
}
