// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A document or source file that was not read, through the real binary: it is
//! named, and a strict audit does not pass (FR-029). So is a requirement that
//! cannot be told apart, and a test that names nothing.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::Value;

use crate::tc_2512_recorded_failures::Fixture;

const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const RESULTS: &str =
    r#"{"entries":[{"symbol":"works","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;

/// Each input that cannot be read, with the code that names it.
const UNREAD: [(&str, &[u8], &str); 4] = [
    (
        "spec/FR-002.md",
        b"---\nid: FR-002\ntype: FR\ntitle: Caf\xe9\n---\n",
        "document-unreadable",
    ),
    (
        "spec/FR-003.md",
        b"---\nid: FR-003\ntype: FR\ntitle: Open\n\n## Acceptance Criteria\n",
        "document-unreadable",
    ),
    ("tests/broken.rs", b"fn broken( {{{\n", "source-unreadable"),
    ("src/app.min.js", b"var a=1;\n", "source-warning"),
];

/// What `quoin advise` needs of a module beside the fixture's own.
const CATALOG: &str = "verification_catalog:\n  unit-testing:\n    name: Unit testing\n    class: Test\n    definition: Exercise the behavior under test.\n";

/// A tree whose strict audit is clean.
fn clean() -> Fixture {
    let tree = Fixture::new();
    let manifest = tree.repo.path().join("manifest.yaml");
    let module = fs::read_to_string(&manifest).unwrap();
    fs::write(manifest, module + CATALOG).unwrap();
    fs::write(tree.repo.path().join("tests/a.rs"), TAGGED).unwrap();
    tree.record("SUITE-1", 1, ["entries", "cargo 1.0.0"], RESULTS, &[]);
    tree.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
    tree
}

fn put(tree: &Fixture, path: &str, bytes: &[u8]) {
    let path = tree.repo.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// The diagnostics of `code`, as their text.
fn named(output: &Output, code: &str) -> Vec<String> {
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| serde_json::from_str::<Vec<Value>>(line).ok())
        .flatten()
        .filter(|one| one["code"] == code)
        .map(|one| one.to_string())
        .collect()
}

fn assert_named(tree: &Fixture, command: &[&str], path: &str, code: &str) {
    assert_names(&tree.quoin(command), command, path, code);
}

fn assert_names(output: &Output, command: &[&str], path: &str, code: &str) {
    let found = named(output, code);
    assert!(
        found.iter().any(|one| one.contains(path)),
        "{command:?} does not name {path} under {code}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const COMMANDS: [&[&str]; 3] = [
    &["matrix", "--module", "."],
    &["advise", "--module", "."],
    &["evidence", "audit", "--module", "."],
];
const STRICT: &[&str] = &["evidence", "audit", "--module", ".", "--strict"];
const JSON: &[&str] = &["evidence", "audit", "--module", ".", "--json"];

/// `quoin evidence record` of a further run.
const RECORD: &[&str] = &[
    "evidence",
    "record",
    "--module",
    ".",
    "--suite",
    "SUITE-2",
    "--adapter",
    "entries",
    "--tool",
    "cargo 1.0.0",
    "--timestamp",
    "2026-12-22T00:00:02Z",
    "--results",
    "results.json",
];

/// Commit the tree and run `quoin formal-rules coverage`, which asks for a
/// verifier that identifies itself and a signer file.
fn formal_rules_coverage(tree: &Fixture) -> Output {
    let tools = tempfile::tempdir().unwrap();
    let tool = tools.path().join("engineering-assurance");
    quoin_test_support::write_script(&tool, b"#!/bin/sh\necho 'engineering-assurance 0.0.0'\n")
        .unwrap();
    let signers = tools.path().join("allowed-signers");
    fs::write(&signers, "").unwrap();
    let commit = "-c user.name=test -c user.email=test@example.invalid \
                  -c commit.gpgsign=false commit -qm fixture";
    for arguments in ["init -q", "add -A", commit] {
        let status = Command::new("git")
            .current_dir(tree.repo.path())
            .args(arguments.split_whitespace())
            .status()
            .unwrap();
        assert!(status.success(), "git {arguments}");
    }
    tree.quoin(&[
        "formal-rules",
        "coverage",
        "--module",
        ".",
        "--engineering-assurance",
        tool.to_str().unwrap(),
        "--allowed-signers",
        signers.to_str().unwrap(),
    ])
}

#[trace("FR-029-AC-36", "FR-029-AC-37")]
#[test]
fn an_input_that_was_not_read_is_named_and_fails_a_strict_audit() {
    let tree = clean();
    let output = tree.quoin(STRICT);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(named(&output, "document-unreadable"), Vec::<String>::new());
    for (path, bytes, code) in UNREAD {
        let tree = clean();
        put(&tree, path, bytes);
        for command in COMMANDS {
            assert_named(&tree, command, path, code);
        }
        let strict = tree.quoin(STRICT);
        assert_ne!(strict.status.code(), Some(0), "{path}");
        let text = String::from_utf8_lossy(&strict.stdout);
        assert!(
            text.contains("Inputs that this audit did not read:"),
            "{text}"
        );
        assert!(text.contains(path), "{path}: {text}");
        assert!(!text.contains("nothing to report"), "{text}");
        let report: Value = serde_json::from_slice(&tree.quoin(JSON).stdout).unwrap();
        let unread = report["unreadInputs"].to_string();
        assert!(unread.contains(path), "{path}: {report}");
        let plain = tree.quoin(COMMANDS[2]);
        assert_eq!(plain.status.code(), Some(0), "{path}");
        put(&tree, "results.json", RESULTS.as_bytes());
        assert_named(&tree, RECORD, path, code);
        let coverage = formal_rules_coverage(&tree);
        assert_names(&coverage, &["formal-rules", "coverage"], path, code);
    }
}

/// Ten unread documents are named, then the number of the others.
#[trace("FR-029-AC-36")]
#[test]
fn no_more_than_ten_unread_documents_are_named() {
    let tree = clean();
    for number in 10..22 {
        let path = format!("spec/BAD-{number}.md");
        put(&tree, &path, b"---\nid: BAD\ntitle: Caf\xe9\n---\n");
    }
    let found = named(&tree.quoin(COMMANDS[0]), "document-unreadable");
    assert_eq!(found.len(), 11, "{found:?}");
    assert!(
        found[..10].iter().all(|one| one.contains("spec/BAD-")),
        "{found:?}"
    );
    assert!(found[10].contains("2 more documents"), "{found:?}");
}

/// A link in the document tree is not followed, and is named.
#[cfg(unix)]
#[trace("FR-029-AC-36", "FR-029-AC-37")]
#[test]
fn a_linked_document_is_named_and_fails_a_strict_audit() {
    let tree = clean();
    put(
        &tree,
        "elsewhere/FR-004.md",
        b"---\nid: FR-004\ntype: FR\n---\n",
    );
    std::os::unix::fs::symlink(
        tree.repo.path().join("elsewhere/FR-004.md"),
        tree.repo.path().join("spec/FR-004.md"),
    )
    .unwrap();
    for command in COMMANDS {
        assert_named(&tree, command, "spec/FR-004.md", "document-unreadable");
    }
    assert_ne!(tree.quoin(STRICT).status.code(), Some(0));
}

/// One criterion number on two rows that say the opposite.
#[trace("FR-029-AC-38", "FR-029-AC-39")]
#[test]
fn a_number_on_two_rows_is_named_and_fails_a_strict_audit() {
    const CODE: &str = "requirement-ambiguous";
    let tree = clean();
    for command in COMMANDS {
        assert_eq!(named(&tree.quoin(command), CODE), Vec::<String>::new());
    }
    let path = "spec/FR-001.md";
    let text = fs::read_to_string(tree.repo.path().join(path)).unwrap();
    let row = "| FR-001-AC-1 | It never works. | Test |\n";
    put(
        &tree,
        path,
        format!("{}\n{row}", text.trim_end()).as_bytes(),
    );
    for command in COMMANDS {
        assert_named(&tree, command, path, CODE);
        assert!(named(&tree.quoin(command), CODE)[0].contains("repeated-row-id"));
    }
    assert_eq!(tree.quoin(COMMANDS[2]).status.code(), Some(0));
    let strict = tree.quoin(STRICT);
    assert_ne!(strict.status.code(), Some(0));
    let text = String::from_utf8_lossy(&strict.stdout);
    let heading = "Requirements that this audit cannot tell apart or read whole:";
    assert!(text.contains(heading), "{text}");
    assert!(!text.contains("nothing to report"), "{text}");
    let report: Value = serde_json::from_slice(&tree.quoin(JSON).stdout).unwrap();
    let listed = report["ambiguousRequirements"].to_string();
    assert!(listed.contains("FR-001-AC-1"), "{report}");
}

/// One criterion number that a second requirement gives too, with the opposite
/// words (PLAT-3581).
#[trace("FR-029-AC-38", "FR-029-AC-39")]
#[test]
fn a_number_in_two_requirements_is_named_and_fails_a_strict_audit() {
    const CODE: &str = "requirement-ambiguous";
    let tree = clean();
    let first = fs::read_to_string(tree.repo.path().join("spec/FR-001.md")).unwrap();
    let path = "spec/FR-002.md";
    let second = first.replace("id: FR-001", "id: FR-002");
    assert_ne!(first, second);
    put(&tree, path, second.as_bytes());
    for command in COMMANDS {
        assert_named(&tree, command, path, CODE);
        assert!(named(&tree.quoin(command), CODE)[0].contains("FR-001-AC-1 is a row of"));
    }
    let strict = tree.quoin(STRICT);
    assert_ne!(strict.status.code(), Some(0));
    let text = String::from_utf8_lossy(&strict.stdout);
    assert!(!text.contains("nothing to report"), "{text}");
}

/// A test for a number that belongs to no criterion is named, and gates nothing.
#[trace("FR-029-AC-40")]
#[test]
fn a_test_for_a_number_that_nobody_wrote_is_named() {
    const CODE: &str = "trace-id-unknown";
    let tree = clean();
    for command in COMMANDS {
        assert_eq!(named(&tree.quoin(command), CODE), Vec::<String>::new());
    }
    let strays = (10..22)
        .map(|n| format!("#[trace(\"FR-0{n}-AC-1\")]\n#[test]\nfn stray_{n}() {{}}\n"))
        .collect::<Vec<_>>()
        .concat();
    put(&tree, "tests/b.rs", strays.as_bytes());
    for command in COMMANDS {
        let output = tree.quoin(command);
        assert_eq!(output.status.code(), Some(0), "{command:?}");
        let found = named(&output, CODE);
        assert_eq!(found.len(), 11, "{found:?}");
        assert!(found[0].contains("stray_10 names FR-010-AC-1"), "{found:?}");
        assert!(found[0].contains("tests/b.rs"), "{found:?}");
        assert!(found[10].contains("2 more"), "{found:?}");
    }
    assert_eq!(tree.quoin(STRICT).status.code(), Some(0));
}

/// What a requirement leaves out: every criterion, or whose number it is.
#[trace("FR-029-AC-36", "FR-029-AC-37", "FR-029-AC-38", "FR-029-AC-39")]
#[test]
fn an_empty_requirement_and_a_number_given_twice_fail_a_strict_audit() {
    let table = "## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|---|---|---|\n";
    let text = |id: &str| format!("---\nid: {id}\ntype: FR\ntitle: Brake\n---\n\n{table}");
    for (id, code) in [
        ("FR-002", "document-unreadable"),
        ("FR-001", "requirement-ambiguous"),
    ] {
        let tree = clean();
        put(&tree, "spec/other.md", text(id).as_bytes());
        for command in COMMANDS {
            assert_named(&tree, command, "spec/other.md", code);
        }
        let strict = tree.quoin(STRICT);
        assert_ne!(strict.status.code(), Some(0), "{id}");
        let text = String::from_utf8_lossy(&strict.stdout);
        assert!(!text.contains("nothing to report"), "{id}: {text}");
    }
}
