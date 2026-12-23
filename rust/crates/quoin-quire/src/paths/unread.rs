// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a snapshot holds and its load does not (FR-268).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use ix_trace_rs::implements;
use quire_rs::corpus::walk::RepoLoad;
use quire_rs::diagnostic::Diagnostic;

const FENCE: &str = "---";
/// The frontmatter members that make a file a record.
const MEMBERS: [&str; 4] = ["id:", "type:", "object:", "relationships:"];

/// Whether a file without a readable frontmatter block can be a damaged
/// record. Prose, such as a README, is none.
#[implements("FR-268-AC-12")]
pub(super) fn may_be_record(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let first = text.lines().next().unwrap_or_default().trim_end();
    if first.starts_with(FENCE) || FENCE.starts_with(first) {
        return true;
    }
    prose(text).any(|line| MEMBERS.iter().any(|member| line.starts_with(member)))
}

/// Whether a file that is not loaded can hold a record, damaged or whole. One
/// that cannot be read can.
#[implements("FR-268-AC-12", "FR-268-AC-13")]
pub(super) fn may_hold_record(path: &Path) -> bool {
    !path.is_file() || fs::read_to_string(path).map_or(true, |text| may_be_record(&text))
}

/// The lines outside code blocks.
fn prose(text: &str) -> impl Iterator<Item = &str> {
    let mut in_code = false;
    text.lines().filter(move |line| {
        let is_fence = ["```", "~~~"]
            .iter()
            .any(|fence| line.trim_start().starts_with(fence));
        in_code ^= is_fence;
        !in_code && !is_fence
    })
}

/// The verbs in the relation table of a record: the table below the heading
/// `## Relationships`. A table there without a `Verb` column has an empty
/// verb.
#[implements("FR-268-AC-16")]
pub(super) fn relation_rows(text: &str) -> BTreeSet<String> {
    let mut verbs = BTreeSet::new();
    let mut is_section = false;
    let mut column = None;
    for line in prose(text) {
        if let Some(heading) = line.strip_prefix("## ") {
            is_section = heading
                .trim_end_matches(['#', ' '])
                .trim()
                .eq_ignore_ascii_case("relationships");
            column = None;
        } else if !is_section || !line.contains('|') {
            column = None;
        } else if let Some(column) = column {
            verbs.extend(
                cells(line)
                    .nth(column)
                    .filter(|verb| verb.is_empty() || !verb.chars().all(|c| matches!(c, '-' | ':')))
                    .map(str::to_owned),
            );
        } else {
            column = cells(line).position(|cell| cell.eq_ignore_ascii_case("verb"));
            if column.is_none() {
                verbs.insert(String::new());
            }
        }
    }
    verbs
}

/// The cells of one table line.
fn cells(line: &str) -> impl Iterator<Item = &str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    line.strip_suffix('|')
        .unwrap_or(line)
        .split('|')
        .map(|cell| cell.trim().trim_matches('`'))
}

/// The files that the load left out or could not place, below `root`.
/// `may_be_record` answers for a file that has no frontmatter block.
#[implements("FR-268-AC-12")]
pub(super) fn files(
    load: &RepoLoad,
    root: &Path,
    may_be_record: impl Fn(&Path) -> bool,
) -> BTreeSet<PathBuf> {
    let refused = load
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::DocumentUnreadable { path, .. }
            | Diagnostic::SearchPathMissing { path }
            | Diagnostic::SearchPathNotADirectory { path }
            | Diagnostic::SearchPathUnreadable { path, .. } => Some(path),
            Diagnostic::DocumentWithoutFrontmatter { path, malformed } => {
                (*malformed || may_be_record(path)).then_some(path)
            }
            _ => None,
        });
    // Quire lowers the coverage for these and does not say which file it was.
    let unplaced = load.documents.iter().filter(|document| {
        document
            .frontmatter()
            .and_then(|fields| fields.get("relationships"))
            .is_some_and(|relations| document.id.is_empty() || !relations.is_array())
    });
    refused
        .chain(unplaced.map(|document| &document.path))
        .map(|path| below(root, path))
        .collect()
}

/// What Quire's walk of `root` passes over without a word: a folder that
/// cannot be listed, a link to a folder outside `root`, and a possible record
/// behind such a link or in a Markdown file with another extension than `.md`.
/// The walk is the one of Quire's `load_repo`, so an ignored or hidden file is
/// none of them.
#[implements("FR-268-AC-13")]
pub(super) fn passed_over(root: &Path) -> BTreeSet<PathBuf> {
    let real_root = root.canonicalize().ok();
    let leaves = |link: &Path| {
        let Ok(target) = link.canonicalize() else {
            return is_markdown(link);
        };
        let is_outside = !real_root
            .as_ref()
            .is_some_and(|root| target.starts_with(root));
        is_outside && (target.is_dir() || (is_markdown(link) && may_hold_record(link)))
    };
    let mut found = BTreeSet::new();
    let walk = WalkBuilder::new(root)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0 || !(name.starts_with("{{") && name.ends_with("}}"))
        })
        .build();
    for entry in walk {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                found.insert(below(root, place(&error).unwrap_or(root)));
                continue;
            }
        };
        let path = entry.path();
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if (kind.is_symlink() && entry.depth() > 0 && leaves(path))
            || (kind.is_file()
                && is_markdown(path)
                && path.extension() != Some("md".as_ref())
                && may_hold_record(path))
        {
            found.insert(below(root, path));
        }
    }
    found
}

fn is_markdown(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
    })
}

/// The path that a walk error names.
fn place(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
            place(err)
        }
        _ => None,
    }
}

fn below(root: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix(root) {
        Ok(inner) if inner.as_os_str().is_empty() => PathBuf::from("."),
        Ok(inner) => inner.to_path_buf(),
        Err(_) => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::{may_be_record, relation_rows};

    #[trace("FR-268-AC-12")]
    #[test]
    fn every_cut_of_a_record_can_be_one_and_prose_is_none() {
        let record = "---\nid: G-T7\ntype: grant\nrelationships:\n  - {type: granted_to}\n---\n";
        for end in 0..record.len() {
            assert!(may_be_record(&record[..end]), "cut at {end}");
        }
        for damaged in [
            "\u{feff}---\nid: G-T7\n",
            "\n\n---\nid: G-T7\n",
            "<<<<<<< ours\n---\nid: G-T7\n",
            "id: G-T7\ntype: grant\n---\n",
        ] {
            assert!(may_be_record(damaged), "{damaged:?}");
        }
        for prose in [
            "# Sources\n\nThe records come from the directory export.\n",
            "# Format\n\n```yaml\n---\nid: G-T7\ntype: grant\n---\n```\n",
            "Setext title\n---\n\nText with a fence below its title.\n",
            "- one\n- two\n",
        ] {
            assert!(!may_be_record(prose), "{prose:?}");
        }
    }

    #[trace("FR-268-AC-16")]
    #[test]
    fn the_relation_table_is_found_by_its_heading_and_column() {
        let table = "| Name | Verb | Target |\n|---|:--|---|\n| a | granted_to | B |\n| c | `in_scope` | D |\n";
        let verbs = |text: &str| relation_rows(text).into_iter().collect::<Vec<_>>();
        assert_eq!(
            verbs(&format!(
                "---\nid: G\n---\n# G\n\n## Relationships\n\n{table}"
            )),
            ["granted_to", "in_scope"]
        );
        assert_eq!(
            verbs("## Relationships\n\n| Relation | Target |\n|---|---|\n| granted_to | B |\n"),
            [""]
        );
        for other in [
            format!("## Notes\n\n{table}"),
            format!("## Relationships\n\n```\n{table}```\n"),
            format!("## Relationships\n\nNone.\n\n## History\n\n{table}"),
            "## Relationships\n\n| Name | Verb |\n|---|---|\n".to_owned(),
        ] {
            assert!(verbs(&other).is_empty(), "{other}");
        }
    }
}
