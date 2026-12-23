// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The source that a recorded run covered (FR-296).

use std::collections::BTreeMap;
use std::fmt;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

/// What a run record says about the files that the run covered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-296-AC-1")]
pub enum RunSource {
    /// The covered files were read when the result was recorded.
    Read {
        /// The Git object at each covered path, relative to the repository given.
        objects: BTreeMap<String, SourceObject>,
        /// Each covered path without an object, and why it has none.
        unstated: BTreeMap<String, UnstatedReason>,
        /// Each test that the run connects to a criterion and whose file is not
        /// among the paths, and why.
        #[serde(
            rename = "unstatedTests",
            default,
            skip_serializing_if = "BTreeMap::is_empty"
        )]
        unstated_tests: BTreeMap<String, UnstatedReason>,
    },
    /// Nobody can say which files the run covered.
    NotKnown {
        /// Why not.
        reason: NotKnownReason,
    },
}

/// A Git object, as `git ls-tree` shows it for a commit with the same content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SourceObject {
    /// What is at the path.
    pub mode: SourceMode,
    /// The object id, in lower-case hexadecimal.
    pub id: String,
}

/// The modes that Git gives to a path, without that of a submodule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum SourceMode {
    /// A folder.
    #[serde(rename = "040000")]
    Folder,
    /// A file.
    #[serde(rename = "100644")]
    File,
    /// A file that can be executed.
    #[serde(rename = "100755")]
    Executable,
    /// A symbolic link.
    #[serde(rename = "120000")]
    Link,
}

impl SourceMode {
    /// The spelling that Git uses.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "040000",
            Self::File => "100644",
            Self::Executable => "100755",
            Self::Link => "120000",
        }
    }
}

/// Why the source of a whole run is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum NotKnownReason {
    /// The files are in no Git repository.
    NotAGitRepository,
    /// They are in one, and Git is missing or could not read it.
    GitFailed,
    /// The caller says that the results come from another checkout.
    ImportedResult,
    /// Nobody knows when the results were written.
    ResultsTimeNotKnown,
}

impl NotKnownReason {
    /// The spelling in a record.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotAGitRepository => "not-a-git-repository",
            Self::GitFailed => "git-failed",
            Self::ImportedResult => "imported-result",
            Self::ResultsTimeNotKnown => "results-time-not-known",
        }
    }
}

impl fmt::Display for NotKnownReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why one covered path has no object in the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum UnstatedReason {
    /// No file is there, or only files that the repository ignores.
    NoFile,
    /// Something there was changed after the results were written.
    ChangedAfterResults,
    /// It is in the evidence store or contains it.
    EvidenceStore,
    /// A submodule or another repository is there or below it.
    Submodule,
    /// An attribute makes Git store other content than the file has.
    ConvertedByGit,
    /// A file name there, or the target of the link, is not UTF-8.
    NameNotUtf8,
    /// The link leads out of the repository given.
    OutsideRepository,
    /// The link leads back to itself.
    LinkLoop,
    /// The file or the link could not be read.
    Unreadable,
    /// The user's own Git configuration ignores it, so no commit of this user has it.
    IgnoredByUserConfig,
    /// No test of this name is in the source, so its file is not known.
    NameNotInSource,
}

impl UnstatedReason {
    /// The spelling in a record.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoFile => "no-file",
            Self::ChangedAfterResults => "changed-after-results",
            Self::EvidenceStore => "evidence-store",
            Self::Submodule => "submodule",
            Self::ConvertedByGit => "converted-by-git",
            Self::NameNotUtf8 => "name-not-utf8",
            Self::OutsideRepository => "outside-repository",
            Self::LinkLoop => "link-loop",
            Self::Unreadable => "unreadable",
            Self::IgnoredByUserConfig => "ignored-by-user-config",
            Self::NameNotInSource => "name-not-in-source",
        }
    }
}

impl fmt::Display for UnstatedReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether `path` names something below a folder in one spelling only: relative,
/// with `/`, and with no empty, `.` or `..` part.
#[must_use]
pub fn is_source_path(path: &str) -> bool {
    path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

impl RunSource {
    /// What is wrong with it, if anything: a path in both lists or in another
    /// spelling, or a malformed object id.
    #[implements("FR-296-AC-11")]
    pub(crate) fn problem(&self) -> Option<String> {
        let Self::Read {
            objects, unstated, ..
        } = self
        else {
            return None;
        };
        let is_id = |id: &str| {
            matches!(id.len(), 40 | 64)
                && id.bytes().all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'))
        };
        if let Some(path) = objects
            .keys()
            .chain(unstated.keys())
            .find(|path| !is_source_path(path))
        {
            return Some(format!("source: {path:?} is not a path in the repository"));
        }
        if let Some(path) = objects.keys().find(|path| unstated.contains_key(*path)) {
            return Some(format!("source: {path:?} is both stated and unstated"));
        }
        objects
            .iter()
            .find(|(_, object)| !is_id(&object.id))
            .map(|(path, _)| format!("source.objects[{path:?}].id: not a Git object id"))
    }
}
