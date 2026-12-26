// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! From the figures of a coverage report to what a coverage record holds.
//!
//! The rules that are the same for each format (FR-290): when branches count as
//! measured, what an empty report is, and where a path belongs in the
//! repository.

use std::collections::BTreeSet;

use ix_trace_rs::implements;

use crate::error::EvidenceError;
use crate::paths::is_repository_path;
use crate::types::{Branches, Count, FileCoverage, StatedTotals};

/// The largest coverage report an adapter reads.
pub(super) const MAX_REPORT_BYTES: usize = 64 * 1024 * 1024;

/// What a coverage adapter produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageResult {
    /// The figures of each file, sorted by path. The path is as the report
    /// writes it until [`CoverageResult::relative_to`] was called.
    pub files: Vec<FileCoverage>,
    /// The totals of the report, when they differ from its files and the
    /// adapter accepts the difference.
    pub stated_totals: Option<StatedTotals>,
}

/// What a report lists for one file.
#[derive(Debug)]
pub(super) struct ListedFile {
    pub(super) path: String,
    pub(super) lines: Count,
    pub(super) branches: Count,
    /// The report says of this file that it has no branch. Read only when the
    /// report shows that the tool looked for branches.
    pub(super) says_no_branch: bool,
}

/// Refuse a report that is empty or too large to read.
#[implements("FR-290-AC-9")]
pub(super) fn check_size(adapter: &str, raw: &str) -> Result<(), EvidenceError> {
    if raw.trim().is_empty() {
        return Err(EvidenceError::adapter(adapter, "the report is empty"));
    }
    if raw.len() > MAX_REPORT_BYTES {
        return Err(EvidenceError::adapter(
            adapter,
            format!("the report is larger than {MAX_REPORT_BYTES} bytes"),
        ));
    }
    Ok(())
}

impl CoverageResult {
    /// The figures of `files`. `states_branches` is whether a total of the
    /// report states a branch, listed or not.
    ///
    /// # Errors
    ///
    /// Refuses a report that names no file or lists no line in any file.
    #[implements("FR-290-AC-4", "FR-290-AC-5", "FR-290-AC-9")]
    pub(super) fn new(
        adapter: &str,
        files: Vec<ListedFile>,
        states_branches: bool,
        stated_totals: Option<StatedTotals>,
    ) -> Result<Self, EvidenceError> {
        if files.is_empty() {
            return Err(EvidenceError::adapter(adapter, "the report names no file"));
        }
        if files.iter().all(|file| file.lines.valid == 0) {
            return Err(EvidenceError::adapter(
                adapter,
                "the report lists no line in any file — nothing was measured",
            ));
        }
        // No rate and no zero total proves that the tool looked: writers put
        // both 0 and 1 there for a run without branch measurement.
        let is_measured = states_branches || files.iter().any(|file| file.branches.valid > 0);
        let mut files: Vec<FileCoverage> = files
            .into_iter()
            .map(|file| FileCoverage {
                branches: if file.branches.valid > 0 || (is_measured && file.says_no_branch) {
                    Branches::Measured(file.branches)
                } else {
                    Branches::NotMeasured
                },
                path: file.path,
                lines: file.lines,
            })
            .collect();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(Self {
            files,
            stated_totals,
        })
    }

    /// The same figures with each path relative to `root`, the absolute path of
    /// the repository. Nothing is looked up on a disk.
    ///
    /// # Errors
    ///
    /// Refuses a path outside `root`, one with a `..` part, and two paths that
    /// name one file.
    #[implements("FR-290-AC-12")]
    pub fn relative_to(mut self, adapter: &str, root: &str) -> Result<Self, EvidenceError> {
        let mut seen = BTreeSet::new();
        for file in &mut self.files {
            let path = repository_path(&file.path, root).ok_or_else(|| {
                EvidenceError::adapter(
                    adapter,
                    format!("{:?} is no path in the repository {root}", file.path),
                )
            })?;
            if !seen.insert(path.clone()) {
                return Err(EvidenceError::adapter(
                    adapter,
                    format!("the report names {path} twice"),
                ));
            }
            file.path = path;
        }
        self.files.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(self)
    }
}

/// `path` from the repository root, without `.` and empty parts.
fn repository_path(path: &str, root: &str) -> Option<String> {
    let inside = if path.starts_with('/') {
        path.strip_prefix(root.trim_end_matches('/'))?
            .strip_prefix('/')?
    } else {
        path
    };
    let parts: Vec<&str> = inside
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    Some(parts.join("/")).filter(|path| is_repository_path(path))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use ix_trace_rs::trace;

    use super::{CoverageResult, ListedFile, check_size, repository_path};
    use crate::types::{Branches, Count};

    fn listed(path: &str, valid: u64, branches: u64, says_no_branch: bool) -> ListedFile {
        ListedFile {
            path: path.to_owned(),
            lines: Count { covered: 0, valid },
            branches: Count {
                covered: 0,
                valid: branches,
            },
            says_no_branch,
        }
    }

    fn branches(files: Vec<ListedFile>, states_branches: bool) -> Vec<Branches> {
        let result = CoverageResult::new("test", files, states_branches, None).unwrap();
        result.files.iter().map(|file| file.branches).collect()
    }

    #[trace("FR-290-AC-4", "FR-290-AC-5")]
    #[test]
    fn branches_are_measured_only_where_the_report_shows_it() {
        let of = |valid| Branches::Measured(Count { covered: 0, valid });
        let files = |third| {
            vec![
                listed("a", 1, 0, true),
                listed("b", 1, 0, false),
                listed("c", 1, third, false),
            ]
        };
        assert_eq!(branches(files(0), false), [Branches::NotMeasured; 3]);
        assert_eq!(
            branches(files(2), false),
            [of(0), Branches::NotMeasured, of(2)]
        );
        assert_eq!(
            branches(files(0), true),
            [of(0), Branches::NotMeasured, Branches::NotMeasured]
        );
    }

    #[trace("FR-290-AC-9")]
    #[test]
    fn a_report_with_nothing_to_count_is_refused() {
        for (files, reason) in [
            (vec![], "names no file"),
            (vec![listed("a", 0, 0, true)], "lists no line"),
        ] {
            let refusal = CoverageResult::new("test", files, false, None).unwrap_err();
            assert!(refusal.to_string().contains(reason), "{refusal}");
        }
        assert!(check_size("test", " \n").is_err());
        assert!(check_size("test", "SF:a").is_ok());
        assert!(check_size("test", &"#".repeat(super::MAX_REPORT_BYTES)).is_ok());
        assert!(check_size("test", &"#".repeat(super::MAX_REPORT_BYTES + 1)).is_err());
    }

    #[trace("FR-290-AC-12")]
    #[test]
    fn a_path_is_stored_from_the_repository_root() {
        for (path, root, stored) in [
            ("src/a.ts", "/work", Some("src/a.ts")),
            ("./src//a.ts", "/work", Some("src/a.ts")),
            ("/work/src/a.ts", "/work", Some("src/a.ts")),
            ("/work/src/a.ts", "/work/", Some("src/a.ts")),
            ("/work/a.ts", "/", Some("work/a.ts")),
            ("/workshop/a.ts", "/work", None),
            ("/other/a.ts", "/work", None),
            ("/work", "/work", None),
            ("/work/../a.ts", "/work", None),
            ("../a.ts", "/work", None),
            ("src/../a.ts", "/work", None),
            ("C:\\src\\a.ts", "/work", None),
            (".", "/work", None),
        ] {
            assert_eq!(repository_path(path, root).as_deref(), stored, "{path}");
        }
    }

    #[trace("FR-290-AC-9", "FR-290-AC-12")]
    #[test]
    fn two_spellings_of_one_file_are_refused() {
        let result = |paths: [&str; 2]| {
            let files = paths.map(|path| listed(path, 1, 0, false)).into();
            let result = CoverageResult::new("test", files, false, None).unwrap();
            result.relative_to("test", "/work")
        };
        let paths: Vec<String> = result(["/work/b", "c"])
            .unwrap()
            .files
            .into_iter()
            .map(|file| file.path)
            .collect();
        assert_eq!(paths, ["b", "c"]);
        let refusal = result(["/work/a", "./a"]).unwrap_err();
        assert!(refusal.to_string().contains("names a twice"), "{refusal}");
        assert!(result(["a", "/etc/b"]).is_err());
    }
}
