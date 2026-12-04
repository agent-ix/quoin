// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Skills write every review to `reviews/YYYY-MM-DD-<slug>-<analysis>.md`, and
//! the README names only skills and commands that exist.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::path::{Path, PathBuf};

/// Slash commands the host coding agents provide; they are not quoin skills.
const HOST_COMMANDS: &[&str] = &["plugin", "plugins"];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("repository root")
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
}

fn skill_names() -> Vec<String> {
    std::fs::read_dir(repo_root().join("skills"))
        .unwrap()
        .filter_map(|e| {
            let path = e.unwrap().path();
            path.is_dir()
                .then(|| path.file_name().unwrap().to_string_lossy().into_owned())
        })
        .collect()
}

/// True when `text` contains a review path of the form `reviews/<name>`
/// whose `<name>` does not start with `YYYY-MM-DD-`.
fn bad_review_name(line: &str) -> Option<String> {
    let mut rest = line;
    while let Some(at) = rest.find("reviews/") {
        let before = &rest[..at];
        let after = &rest[at + "reviews/".len()..];
        rest = after;
        // `spec/reviews/` and other prefixed forms are a different location.
        if before.ends_with("spec/") {
            return Some(format!("spec/reviews/{}", &after[..after.len().min(12)]));
        }
        if before.ends_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        let name: String = after
            .chars()
            .take_while(|c| !c.is_whitespace() && !"`\")'*,".contains(*c))
            .collect();
        // A directory, a glob or a placeholder is not a file name.
        if name.is_empty() || name.starts_with('*') || name.starts_with('<') {
            continue;
        }
        let bytes = name.as_bytes();
        let dated = bytes.len() >= 11
            && bytes[..4].iter().all(u8::is_ascii_digit)
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[10] == b'-';
        let templated = name.starts_with("YYYY-MM-DD-");
        if !(dated || templated) {
            return Some(format!("reviews/{name}"));
        }
    }
    None
}

#[trace("FR-238-AC-1")]
#[test]
fn skills_name_one_review_location_and_file_name() {
    let mut files = Vec::new();
    markdown_files(&repo_root().join("skills"), &mut files);
    let mut violations = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (n, line) in text.lines().enumerate() {
            if line.contains("spec/analysis") {
                violations.push(format!("{}:{}: spec/analysis", file.display(), n + 1));
            }
            if let Some(bad) = bad_review_name(line) {
                violations.push(format!("{}:{}: {bad}", file.display(), n + 1));
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[trace("FR-238-AC-1")]
#[test]
fn review_name_check_rejects_the_old_forms() {
    assert!(bad_review_name("write to spec/reviews/ears.md").is_some());
    assert!(bad_review_name("write to reviews/26-09-04-x.md").is_some());
    assert!(bad_review_name("write to reviews/ears-conformance.md").is_some());
    assert!(bad_review_name("write to reviews/YYYY-MM-DD-<slug>-gap-analysis.md").is_none());
    assert!(bad_review_name("write to reviews/2026-12-04-x-integrity.md").is_none());
}

#[trace("FR-238-AC-2")]
#[test]
fn readme_names_only_existing_skills() {
    let readme = std::fs::read_to_string(repo_root().join("README.md")).unwrap();
    let skills = skill_names();
    let mut missing = Vec::new();
    for line in readme.lines() {
        let mut rest = line;
        while let Some(at) = rest.find('/') {
            let before = rest[..at].chars().last();
            let word: String = rest[at + 1..]
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '-')
                .collect();
            let next = rest[at + 1 + word.len()..].chars().next();
            rest = &rest[at + 1..];
            let command_position = before.is_none_or(|c| " `>(".contains(c));
            let ends = next.is_none_or(|c| " `.,:)".contains(c));
            if command_position
                && ends
                && !word.is_empty()
                && !HOST_COMMANDS.contains(&word.as_str())
                && !skills.contains(&word)
            {
                missing.push(word);
            }
        }
    }
    assert!(missing.is_empty(), "README names unknown skills: {missing:?}");
}

#[trace("FR-238-AC-3")]
#[test]
fn readme_names_no_deprecated_plugin_command() {
    let readme = std::fs::read_to_string(repo_root().join("README.md")).unwrap();
    assert!(!readme.contains("quoin plugin "), "README names `quoin plugin`");
}
