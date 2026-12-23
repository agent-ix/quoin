// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a snapshot holds and its load does not (FR-268).

use std::collections::BTreeSet;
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
    let mut in_code = false;
    text.lines().any(|line| {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            in_code = !in_code;
        }
        !in_code && MEMBERS.iter().any(|member| line.starts_with(member))
    })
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
/// cannot be listed, a link that leads out of `root`, and a Markdown file with
/// another extension than `.md`. The walk is the one of Quire's `load_repo`, so
/// an ignored or hidden file is none of them.
#[implements("FR-268-AC-13")]
pub(super) fn passed_over(root: &Path) -> BTreeSet<PathBuf> {
    let real_root = root.canonicalize().ok();
    let leaves = |link: &Path| {
        let Ok(target) = link.canonicalize() else {
            return is_markdown(link);
        };
        (target.is_dir() || is_markdown(link))
            && !real_root
                .as_ref()
                .is_some_and(|root| target.starts_with(root))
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
            || (kind.is_file() && is_markdown(path) && path.extension() != Some("md".as_ref()))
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

    use super::may_be_record;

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
}
