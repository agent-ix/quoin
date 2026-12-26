// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Source declarations for test evidence imported from another repository.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use ix_trace_rs::implements;
use serde::Deserialize;

use crate::error::EvidenceError;
use crate::source::EvidenceSource;
use crate::types::{SourceMode, SourceObject};

const FILE: &str = "external-suites.json";
const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;

/// The source and command associated with one retained external run.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalSuite {
    /// The Git repository's origin URL.
    pub repository: String,
    /// The full commit ID of the source used in the run.
    pub revision: String,
    /// The timestamp of the retained run to which these facts belong.
    pub run: String,
    /// The actual command when it was retained.
    pub command: Option<String>,
}

/// Read the declarations beside the stored binding graph.
///
/// # Errors
/// Returns an error if the declarations cannot be read or decoded.
#[implements("FR-030-AC-82")]
pub fn suites(
    source: &(impl EvidenceSource + ?Sized),
) -> Result<BTreeMap<String, ExternalSuite>, EvidenceError> {
    let Some(text) = source.read(FILE)? else {
        return Ok(BTreeMap::new());
    };
    let problem = |detail: &str| EvidenceError::StoreRead {
        path: FILE.to_owned(),
        detail: detail.to_owned(),
    };
    let suites: BTreeMap<String, ExternalSuite> =
        serde_json::from_str(&text).map_err(|error| problem(&error.to_string()))?;
    for (name, definition) in &suites {
        let sha = &definition.revision;
        let full = matches!(sha.len(), 40 | 64)
            && sha
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        if name.trim().is_empty()
            || !full
            || definition.repository.trim().is_empty()
            || crate::parse_timestamp(&definition.run).is_none()
        {
            return Err(problem(&format!(
                "suite {name:?} must name an origin, a full lowercase commit ID and a run timestamp"
            )));
        }
    }
    Ok(suites)
}

fn identity(url: &str) -> (bool, &str) {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))
    .map_or((false, url), |name| (true, name))
}

/// A local checkout verified for reading the declared, immutable source.
pub struct ExternalCheckout<'a> {
    root: &'a Path,
    revision: &'a str,
}

impl<'a> ExternalCheckout<'a> {
    /// Verify the checkout root, repository identity and presence of the commit.
    ///
    /// # Errors
    /// Returns a reason if the host cannot establish the declared identity.
    #[implements("FR-030-AC-82")]
    pub fn open(root: &'a Path, suite: &'a ExternalSuite) -> Result<Self, &'static str> {
        let git = |args: &[&str]| quoin_store::trusted_git::read(root, args);
        let top = git(&["rev-parse", "--show-toplevel"])
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|path| Path::new(path.trim()).canonicalize().ok());
        if top.is_none() || top != root.canonicalize().ok() {
            return Err("the external source path is not a readable repository root");
        }
        let origin = git(&["config", "--local", "--get-all", "remote.origin.url"])
            .and_then(|bytes| String::from_utf8(bytes).ok());
        if !origin.as_deref().is_some_and(|origin| {
            origin.lines().count() == 1 && identity(origin) == identity(&suite.repository)
        }) {
            return Err("the external source checkout has a different or missing origin");
        }
        let commit = format!("{}^{{commit}}", suite.revision);
        let actual = git(&["rev-parse", "--verify", "--end-of-options", &commit])
            .and_then(|bytes| String::from_utf8(bytes).ok());
        if !actual.is_some_and(|revision| revision.trim() == suite.revision) {
            return Err("the declared external commit is not available locally");
        }
        Ok(Self {
            root,
            revision: &suite.revision,
        })
    }

    /// Read one regular source file from the declared commit. Working-tree
    /// bytes and replacement refs cannot provide the answer.
    ///
    /// # Errors
    /// Returns a reason if the file cannot be inspected safely.
    #[implements("FR-030-AC-82")]
    pub fn source(&self, path: &str) -> Result<(SourceObject, String), &'static str> {
        if path.is_empty()
            || path.contains(['\\', ':'])
            || path.chars().any(char::is_control)
            || !Path::new(path)
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err("the external test path is not repository-relative");
        }
        let git = |args: &[&str]| quoin_store::trusted_git::read(self.root, args);
        let tree = git(&[
            "--literal-pathspecs",
            "ls-tree",
            "-z",
            self.revision,
            "--",
            path,
        ])
        .ok_or("the external tree could not be read")?;
        let entry = std::str::from_utf8(&tree).map_err(|_| "the external path is not UTF-8")?;
        let object = entry
            .strip_suffix('\0')
            .and_then(|entry| entry.split_once('\t'))
            .filter(|(_, name)| *name == path)
            .and_then(|(mode, _)| {
                let (mode, id) = mode.split_once(" blob ")?;
                let mode = match mode {
                    "100644" => SourceMode::File,
                    "100755" => SourceMode::Executable,
                    _ => return None,
                };
                Some(SourceObject {
                    mode,
                    id: id.to_owned(),
                })
            })
            .ok_or(
                "the pinned revision does not contain a regular file at the external test path",
            )?;
        let size = git(&["cat-file", "-s", &object.id])
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|size| size.trim().parse::<usize>().ok());
        if !size.is_some_and(|size| size <= MAX_SOURCE_BYTES) {
            return Err("the external test source was unreadable or exceeded the size limit");
        }
        let text = git(&["cat-file", "blob", &object.id])
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or("the committed external test source could not be read as UTF-8")?;
        Ok((object, text))
    }
}
