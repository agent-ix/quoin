// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercise the private reader through the installed command boundary.
#![allow(clippy::unwrap_used, reason = "fixture setup failures stop the case")]

use crate::pack_support::{
    SENTINEL, install_clause_set, quoin, scratch, snapshot, text, write_module,
};
use ix_trace_rs::trace;
use std::fs;
use std::path::Path;
use std::process::Output;

const KEY: &str = "example.invalid/widgets@1";
const FILE: &str = "clause-text/example.invalid/widgets@1.yaml";

fn run(home: &Path, action: &str, key: &str, extra: &[&str]) -> Output {
    let mut args = vec!["clauses", "text", action, "--set", key];
    args.extend_from_slice(extra);
    quoin(home, home.parent().unwrap(), &args, &[])
}

fn install(home: &Path) {
    install_clause_set(home, "example.invalid", "widgets", "1", &["Z", "A", "T"]);
}

#[test]
#[trace("FR-242-AC-1")]
fn init_lists_every_clause_in_set_order() {
    let root = scratch();
    let home = root.path().join("home");
    install(&home);
    let output = run(&home, "init", KEY, &[]);
    assert!(output.status.success(), "{}", text(&output));
    let yaml = fs::read_to_string(home.join(FILE)).unwrap();
    assert_eq!(
        yaml,
        format!(
            "schemaVersion: clause-text-overlay-v1\nset: \"{KEY}\"\nentries:\n  \"Z\":\n    title: \"\"\n    text: \"\"\n  \"A\":\n    title: \"\"\n    text: \"\"\n  \"T\":\n    title: \"\"\n    text: \"\"\n"
        )
    );
    let check = run(&home, "check", KEY, &[]);
    assert!(
        check.status.success() && text(&check).contains("without text: 3"),
        "{}",
        text(&check)
    );
}

#[test]
#[trace("FR-242-AC-1")]
fn relative_config_root_survives_a_change_of_directory() {
    let root = scratch();
    let home = root.path().join("store");
    let module = write_module(root.path(), "relative-set", "none");
    let output = quoin(
        &home,
        root.path(),
        &[
            "module",
            "install",
            &format!("path:{}", module.display()),
            "--config-root",
            "store",
        ],
        &[],
    );
    assert!(output.status.success(), "{}", text(&output));
    let output = quoin(
        &home,
        &module,
        &[
            "clauses",
            "text",
            "init",
            "--set",
            "example.invalid/rules@2",
        ],
        &[],
    );
    assert!(output.status.success(), "{}", text(&output));
    assert!(
        home.join("clause-text/example.invalid/rules@2.yaml")
            .is_file()
    );
}

fn refused(home: &Path, key: &str) {
    let before = snapshot(home);
    let output = run(home, "init", key, &[]);
    assert!(
        !output.status.success() && text(&output).contains(key),
        "{}",
        text(&output)
    );
    assert!(!text(&output).contains(SENTINEL));
    assert_eq!(snapshot(home), before);
}

#[test]
#[trace("FR-242-AC-2")]
fn refusal_preserves_the_entire_home() {
    let root = scratch();
    let home = root.path().join("home");
    install(&home);
    refused(&home, "example.invalid/widgets@2");
    let module = write_module(root.path(), "original-set", "original");
    let output = quoin(
        &home,
        root.path(),
        &["module", "install", &format!("path:{}", module.display())],
        &[],
    );
    assert!(output.status.success(), "{}", text(&output));
    refused(&home, "example.invalid/rules@2");
    let git = root.path().join(".git");
    fs::create_dir(&git).unwrap();
    refused(&home, KEY);
    fs::remove_dir(&git).unwrap();
    fs::write(&git, "gitdir: elsewhere").unwrap();
    refused(&home, KEY);
    fs::remove_file(&git).unwrap();
    assert!(run(&home, "init", KEY, &[]).status.success());
    fs::write(home.join(FILE), SENTINEL).unwrap();
    refused(&home, KEY);
}

fn filled(home: &Path, extra: &str) {
    install(home);
    assert!(run(home, "init", KEY, &[]).status.success());
    fs::write(home.join(FILE),format!("schemaVersion: clause-text-overlay-v1\nset: {KEY}\nentries:\n  Z: {{title: private-title, text: {SENTINEL}}}\n  A: {{title: second-title, text: other-private-body}}\n{extra}")).unwrap();
}

#[test]
#[trace("FR-242-AC-3")]
fn show_displays_only_the_requested_clauses() {
    let root = scratch();
    let home = root.path().join("home");
    filled(&home, "");
    let all = run(&home, "show", KEY, &[]);
    assert!(all.status.success(), "{}", text(&all));
    for item in [
        "Z private-title",
        SENTINEL,
        "A second-title",
        "other-private-body",
        "T",
        "[no text]",
    ] {
        assert!(text(&all).contains(item), "{}", text(&all));
    }
    let one = run(&home, "show", KEY, &["--clause", "A"]);
    assert!(one.status.success() && text(&one).contains("other-private-body"));
    assert!(!text(&one).contains(SENTINEL) && !text(&one).contains("[no text]"));
}

#[test]
#[trace("FR-242-AC-4")]
fn check_counts_and_errors_never_show_private_fields() {
    let root = scratch();
    let home = root.path().join("home");
    filled(
        &home,
        "  UNKNOWN: {title: private-title, text: extra-private-body}\n",
    );
    let check = run(&home, "check", KEY, &[]);
    assert!(check.status.success(), "{}", text(&check));
    assert!(
        text(&check).contains("UNKNOWN") && text(&check).contains("without text: 1"),
        "{}",
        text(&check)
    );
    for item in [
        SENTINEL,
        "private-title",
        "second-title",
        "other-private-body",
        "extra-private-body",
    ] {
        assert!(!text(&check).contains(item));
    }
    fs::write(home.join(FILE), format!("entries: [{SENTINEL}")).unwrap();
    for action in ["check", "show"] {
        let output = run(&home, action, KEY, &[]);
        assert!(!output.status.success() && !text(&output).contains(SENTINEL));
    }
}

#[cfg(unix)]
#[test]
#[trace("FR-242-AC-2", "FR-242-AC-3")]
fn overlay_links_do_not_redirect_reads_or_writes() {
    use std::os::unix::fs::symlink;
    let root = scratch();
    let home = root.path().join("home");
    install(&home);
    let outside = root.path().join("other");
    fs::create_dir(&outside).unwrap();
    symlink(&outside, home.join("clause-text")).unwrap();
    assert!(!run(&home, "init", KEY, &[]).status.success());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    fs::remove_file(home.join("clause-text")).unwrap();
    assert!(run(&home, "init", KEY, &[]).status.success());
    fs::rename(home.join(FILE), outside.join("private")).unwrap();
    symlink(outside.join("private"), home.join(FILE)).unwrap();
    assert!(!run(&home, "show", KEY, &[]).status.success());
}
