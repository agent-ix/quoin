// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which file of the repository a result means by the path it names.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ix_trace_rs::implements;

use super::lexer::{Language, Lexed};
use super::markers::pattern;
use crate::error::EvidenceError;
use crate::source::EvidenceSource;
use crate::types::UninspectedReason;

/// The files that were read, and the folders a runner's path can start in.
pub(super) struct Files<'s, S: ?Sized> {
    source: &'s S,
    read: BTreeSet<String>,
    /// The repository, each package folder, and Playwright's test folders.
    starts: BTreeSet<String>,
    resolved: HashMap<String, Named>,
}

/// What a named path comes to.
#[derive(Debug, Clone)]
pub(super) enum Named {
    /// The result is a test of one of these files.
    Read(Vec<String>),
    /// It cannot be inspected.
    NotRead(UninspectedReason, Option<String>),
}

/// `path` without `.` and `..`, or `None` when it leaves the repository.
pub(super) fn normal(path: &str) -> Option<String> {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    Some(segments.join("/"))
}

fn is_absolute(path: &str) -> bool {
    let mut characters = path.chars();
    let drive = characters.next().is_some_and(|c| c.is_ascii_alphabetic());
    path.starts_with('/') || (drive && characters.next() == Some(':'))
}

impl<'s, S: EvidenceSource + ?Sized> Files<'s, S> {
    pub(super) fn new(source: &'s S, read: BTreeSet<String>) -> Result<Self, EvidenceError> {
        let mut starts: BTreeSet<String> = source.package_folders()?.into_iter().collect();
        starts.insert(String::new());
        Ok(Self {
            source,
            read,
            starts,
            resolved: HashMap::new(),
        })
    }

    /// Also let paths start where a Playwright config puts its tests.
    pub(super) fn add_config(&mut self, path: &str, config: &Lexed<'_>) {
        self.starts.extend(playwright_folders(path, config));
    }

    /// The files that a result means by `reported`.
    #[implements("FR-032-AC-44")]
    pub(super) fn named(&mut self, reported: &str) -> Named {
        if let Some(known) = self.resolved.get(reported) {
            return known.clone();
        }
        let named = self.resolve(reported);
        self.resolved.insert(reported.to_owned(), named.clone());
        named
    }

    fn resolve(&self, reported: &str) -> Named {
        let recorded = || {
            let is_text = !reported.contains(char::is_control) && reported.trim() == reported;
            is_text.then(|| reported.to_owned())
        };
        let written = reported.strip_prefix("file://").unwrap_or(reported);
        let mut written = written.replace('\\', "/");
        let root = BTreeSet::from([String::new()]);
        let mut starts = &self.starts;
        if is_absolute(&written) {
            let Some(inside) = self.source.path_in_repository(&written) else {
                return Named::NotRead(UninspectedReason::PathOutsideRepository, recorded());
            };
            written = inside;
            starts = &root;
        }
        let (mut read, mut unread) = (Vec::new(), Vec::new());
        for start in starts {
            let Some(path) = normal(&format!("{start}/{written}")) else {
                continue;
            };
            if self.read.contains(&path) {
                read.push(path);
            } else if self.source.has_file(&path) {
                unread.push(path);
            }
        }
        let unread = unread.into_iter().next();
        match (read.is_empty(), unread) {
            (false, None) => Named::Read(read),
            (false, Some(other)) => Named::NotRead(UninspectedReason::SeveralTests, Some(other)),
            (true, other) => {
                let reason = if Language::of(&written).is_some() {
                    UninspectedReason::FileNotRead
                } else {
                    UninspectedReason::LanguageNotRead
                };
                Named::NotRead(reason, other.or_else(recorded))
            }
        }
    }

    /// The file at the start of a script test's name, and the rest of the name:
    /// `src/a.test.ts.press > stops`.
    pub(super) fn split_script_name(name: &str) -> Option<(&str, &str)> {
        let found = SCRIPT_FILE.captures(name)?;
        let (whole, file) = (found.get(0)?, found.get(1)?);
        Some((file.as_str(), name.get(whole.end()..)?))
    }

    /// The Cargo packages: the folder of each, and its name.
    pub(super) fn packages(&self) -> Result<BTreeMap<String, Option<String>>, EvidenceError> {
        let mut packages = BTreeMap::new();
        for folder in &self.starts {
            let manifest = normal(&format!("{folder}/Cargo.toml")).unwrap_or_default();
            if self.source.has_file(&manifest) {
                let text = self.source.source_text_lossy(&manifest)?;
                let package = text.split_once("[package]").map(|(_, package)| package);
                let name = package.and_then(|package| {
                    let own = package.split("\n[").next()?;
                    Some(PACKAGE_NAME.captures(own)?.get(1)?.as_str().to_owned())
                });
                packages.insert(folder.clone(), name);
            }
        }
        Ok(packages)
    }
}

pattern!(PACKAGE_NAME, r#"(?m)^\s*name\s*=\s*["']([^"']+)["']"#);
pattern!(SCRIPT_FILE, r"^(\S+\.(?:ts|tsx|mts|cts|js|jsx|mjs|cjs))\.");
pattern!(TEST_DIR, r"\btestDir\b(\s*:\s*)?");

/// Where the tests of a Playwright config are: each `testDir` that is one plain
/// string, or the config's own folder when it states none.
fn playwright_folders(path: &str, config: &Lexed<'_>) -> Vec<String> {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    if file.split_once('.').map(|(name, _)| name) != Some("playwright")
        || !file.contains(".config.")
    {
        return Vec::new();
    }
    let is_quoted = ["'testDir'", "\"testDir\""];
    let is_quoted = is_quoted.iter().any(|key| config.text.contains(key));
    let mut stated = TEST_DIR.captures_iter(&config.code).peekable();
    if stated.peek().is_none() && !is_quoted {
        return vec![folder.to_owned()];
    }
    stated
        .filter_map(|found| {
            let at = config.next_code(found.get(1)?.end());
            if !config.code_from(at).starts_with(['"', '\'']) {
                return None;
            }
            let close = config.closing(at)?;
            let after = config.code_from(config.next_code(close + 1));
            if !after.starts_with([',', '}']) {
                return None;
            }
            normal(&format!("{folder}/{}", config.text.get(at + 1..close)?))
        })
        .collect()
}
