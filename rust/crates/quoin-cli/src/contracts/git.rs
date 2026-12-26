// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bounded reads of immutable Git objects for FR-271 and FR-272.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use ix_trace_rs::implements;
use quoin_store::trusted_git;

pub(super) const MAX_FILE_BYTES: usize = 1024 * 1024;
pub(super) const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
const MAX_TREE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, thiserror::Error)]
pub(super) enum ReadError {
    #[error("Git did not return the requested data")]
    Git,
    #[error("Git output exceeds the byte limit")]
    TooLarge,
    #[error("Git returned an unsupported object or path")]
    Object,
    #[error("Git data is not UTF-8")]
    Encoding,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) oid: String,
    regular: bool,
}

impl Entry {
    /// Whether Git records an ordinary file, not a symbolic link or submodule.
    pub(super) fn is_regular(&self) -> bool {
        self.regular
    }
}

/// The files of a tree by path.
pub(super) type Entries = BTreeMap<String, Entry>;

pub(super) struct Tree {
    pub(super) revision: String,
    pub(super) entries: Result<Entries, ReadError>,
}

#[implements("FR-271-AC-3", "FR-272-AC-2")]
pub(super) fn tree(repo: &Path, revision: &str) -> Result<Tree, ReadError> {
    let revision = bytes(
        &mut trusted_git::command(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ],
        ),
        128,
    )?;
    let revision = std::str::from_utf8(&revision)
        .map_err(|_| ReadError::Encoding)?
        .trim();
    if !object_id(revision) {
        return Err(ReadError::Object);
    }
    let entries = bytes(
        &mut trusted_git::command(repo, &["ls-tree", "-rz", "--full-tree", revision]),
        MAX_TREE_BYTES,
    )
    .and_then(|result| entries(&result));
    Ok(Tree {
        revision: revision.to_owned(),
        entries,
    })
}

pub(super) fn merge_base(repo: &Path, base: &Tree, head: &Tree) -> Result<Tree, ReadError> {
    let common = bytes(
        &mut trusted_git::command(
            repo,
            &["merge-base", "--all", &base.revision, &head.revision],
        ),
        128,
    )?;
    let common = std::str::from_utf8(&common)
        .map_err(|_| ReadError::Encoding)?
        .trim();
    if !object_id(common) {
        return Err(ReadError::Object);
    }
    tree(repo, common)
}

fn entries(raw: &[u8]) -> Result<Entries, ReadError> {
    let raw = std::str::from_utf8(raw).map_err(|_| ReadError::Encoding)?;
    raw.split_terminator('\0')
        .map(|line| {
            let (header, path) = line.split_once('\t').ok_or(ReadError::Object)?;
            let (mode, oid) = header.split_once(' ').ok_or(ReadError::Object)?;
            let (_, oid) = oid.split_once(' ').ok_or(ReadError::Object)?;
            if !object_id(oid) || path.is_empty() {
                return Err(ReadError::Object);
            }
            Ok((
                path.to_owned(),
                Entry {
                    oid: oid.to_owned(),
                    regular: matches!(mode, "100644" | "100755"),
                },
            ))
        })
        .collect()
}

fn object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn blob(repo: &Path, entry: &Entry, budget: &mut usize) -> Result<String, ReadError> {
    if !entry.regular {
        return Err(ReadError::Object);
    }
    let limit = (*budget).min(MAX_FILE_BYTES);
    let data = bytes(
        &mut trusted_git::command(repo, &["cat-file", "blob", &entry.oid]),
        limit,
    )?;
    *budget -= data.len();
    String::from_utf8(data).map_err(|_| ReadError::Encoding)
}

pub(super) fn diff(repo: &Path, base: &str, head: &str, path: &str) -> Result<String, ReadError> {
    let mut command = trusted_git::command(
        repo,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--text",
            "--diff-algorithm=myers",
            "--unified=0",
            "--no-color",
            base,
            head,
            "--",
            path,
        ],
    );
    command.env("GIT_LITERAL_PATHSPECS", "1");
    String::from_utf8(bytes(&mut command, 3 * MAX_FILE_BYTES)?).map_err(|_| ReadError::Encoding)
}

fn bytes(command: &mut Command, limit: usize) -> Result<Vec<u8>, ReadError> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ReadError::Git)?;
    let mut output = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or(ReadError::Git)
        .and_then(|stdout| {
            stdout
                .take(u64::try_from(limit).map_err(|_| ReadError::TooLarge)? + 1)
                .read_to_end(&mut output)
                .map_err(|_| ReadError::Git)
        });
    if read.is_err() || output.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return read.and(Err(ReadError::TooLarge));
    }
    if child.wait().is_ok_and(|status| status.success()) {
        Ok(output)
    } else {
        Err(ReadError::Git)
    }
}
