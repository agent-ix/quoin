// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a snapshot holds and its load does not (FR-268).

use std::cell::LazyCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use ix_trace_rs::implements;
use quire_rs::corpus::walk::RepoLoad;
use quire_rs::diagnostic::Diagnostic;

const FENCE: &str = "---";
/// Stands for the repeated keys of a frontmatter that cannot be checked for them.
pub(super) const UNCHECKED: &str = "";
/// The frontmatter members that make a file a record.
const MEMBERS: [&str; 4] = ["id:", "type:", "object:", "relationships:"];

/// Whether a file without a readable frontmatter block can be a damaged
/// record. Prose, such as a README, is none. Text with a NUL byte is no prose.
#[implements("FR-268-AC-12")]
pub(super) fn may_be_record(text: &str) -> bool {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let first = text.lines().next().unwrap_or_default().trim_end();
    if first.starts_with(FENCE) || FENCE.starts_with(first) || text.contains('\0') {
        return true;
    }
    prose(text).any(|line| MEMBERS.iter().any(|member| line.starts_with(member)))
}

/// Whether a file that is not loaded can hold a record, damaged or whole. One
/// that cannot be read can.
#[implements("FR-268-AC-12", "FR-268-AC-13", "FR-275-AC-24")]
pub(crate) fn may_hold_record(path: &Path) -> bool {
    !path.is_file() || fs::read_to_string(path).map_or(true, |text| may_be_record(&text))
}

/// Which files without frontmatter below the snapshot `root` can be records. In
/// the `spec` directory every file but a `README.md` can be one. Quire is given
/// paths from the root, so it cannot tell that the root is in `spec`.
#[implements("FR-268-AC-31")]
pub(super) fn may_be_record_below(root: &Path) -> impl Fn(&Path) -> bool {
    let in_spec = is_in_spec(root);
    move |path| {
        let is_readme = path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("README.md"));
        (in_spec && !is_readme) || may_hold_record(path)
    }
}

/// Whether `root`, as given or as resolved, is a directory called `spec`, or
/// stands below the `spec` directory of its Git repository.
fn is_in_spec(root: &Path) -> bool {
    let is_spec = |path: &Path| path.file_name().is_some_and(|name| name == "spec");
    let resolved = root.canonicalize();
    let resolved = resolved.as_deref().unwrap_or(root);
    is_spec(root)
        || is_spec(resolved)
        || resolved
            .ancestors()
            .find(|above| above.join(".git").exists())
            .and_then(|repository| resolved.strip_prefix(repository).ok())
            .is_some_and(|inner| inner.starts_with("spec"))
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

/// What the text of a record shows and its loaded fields do not.
#[derive(Debug, Default)]
pub(super) struct Text {
    /// The verb and the target of each row of the relation table in the body.
    pub(super) rows: BTreeSet<(String, String)>,
    /// The keys of the frontmatter, and of an entry in `relationships`, that
    /// stand more than once, as places.
    pub(super) repeated: BTreeSet<String>,
    /// The words of the body outside code blocks and the relation table, which
    /// can be ids of records.
    pub(super) words: BTreeSet<String>,
}

impl Text {
    pub(super) fn read(raw: &str) -> Self {
        Self {
            rows: relation_rows(raw),
            repeated: repeated_keys(raw),
            words: body_words(raw),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.repeated.is_empty() && self.words.is_empty()
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.rows.extend(other.rows);
        self.repeated.extend(other.repeated);
        self.words.extend(other.words);
    }
}

/// The keys that stand more than once. Quire keeps the last value. It accepted
/// the frontmatter, so one that cannot be checked here is [`UNCHECKED`].
#[implements("FR-268-AC-20")]
fn repeated_keys(raw: &str) -> BTreeSet<String> {
    let Some(yaml) = frontmatter(raw) else {
        return BTreeSet::new();
    };
    let Ok(repeated) = quoin_yaml::repeated_keys(yaml) else {
        return [UNCHECKED.to_owned()].into();
    };
    repeated
        .iter()
        .filter_map(|path| match path.as_slice() {
            [key] => Some(key.clone()),
            [list, index, key] if list == "relationships" => Some(format!("{list}[{index}].{key}")),
            _ => None,
        })
        .collect()
}

/// The frontmatter by the rule of Quire's parser: it ends at the first line that
/// starts with a fence.
fn frontmatter(raw: &str) -> Option<&str> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let raw = raw.strip_prefix(FENCE)?;
    let raw = raw
        .strip_prefix('\n')
        .or_else(|| raw.strip_prefix("\r\n"))?;
    raw.split_once("\n---").map(|(yaml, _)| yaml)
}

/// The rows in the relation table of a record: the table below the heading
/// `## Relationships`. Each is a verb and a target. A table there without a
/// `Verb` column has one row with an empty verb.
#[implements("FR-268-AC-16")]
pub(super) fn relation_rows(text: &str) -> BTreeSet<(String, String)> {
    let mut rows = BTreeSet::new();
    let mut is_section = false;
    let mut columns: Option<(usize, Option<usize>)> = None;
    for line in prose(text) {
        if let Some(heading) = line.strip_prefix("## ") {
            is_section = is_relationships(heading);
            columns = None;
        } else if !is_section || !line.contains('|') {
            columns = None;
        } else if let Some((verb, target)) = columns {
            let cell = |column: usize| cells(line).nth(column).unwrap_or_default().to_owned();
            let verb = cell(verb);
            if verb.is_empty() || !verb.chars().all(|c| matches!(c, '-' | ':')) {
                rows.insert((verb, target.map_or_default(cell)));
            }
        } else {
            let column = |name| cells(line).position(|cell| cell.eq_ignore_ascii_case(name));
            columns = column("verb").map(|verb| (verb, column("target")));
            if columns.is_none() {
                rows.insert((String::new(), String::new()));
            }
        }
    }
    rows
}

fn body_words(raw: &str) -> BTreeSet<String> {
    let body = frontmatter(raw)
        .and_then(|yaml| raw.split_once(yaml))
        .map_or(raw, |(_, body)| body);
    let mut is_section = false;
    let mut words = BTreeSet::new();
    for line in prose(body) {
        if let Some(heading) = line.strip_prefix("## ") {
            is_section = is_relationships(heading);
        }
        if is_section && line.contains('|') {
            continue;
        }
        words.extend(
            line.split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'))
                .map(|word| word.trim_matches('.'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned),
        );
    }
    words
}

fn is_relationships(heading: &str) -> bool {
    heading
        .trim_end_matches(['#', ' '])
        .trim()
        .eq_ignore_ascii_case("relationships")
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

/// Take the links to prose out of what `load` did not read: Quire names each link
/// to a file that it has no document of.
#[implements("FR-268-AC-13")]
pub(crate) fn drop_linked_prose(load: &mut RepoLoad) {
    load.diagnostics.retain(|diagnostic| {
        !matches!(
            diagnostic,
            Diagnostic::DocumentUnreadable { path, .. }
                if path.is_symlink() && !may_hold_record(path)
        )
    });
}

/// Write the paths of `load` from `root`, the snapshot root. Quire writes an
/// absolute path from the Git repository that it is in, which can be one around
/// the snapshot, and would name a file by another path than Quoin does.
#[implements("FR-268-AC-12", "FR-268-AC-13")]
pub(super) fn place_below(load: &mut RepoLoad, root: &Path) {
    let documents = load.documents.iter_mut().map(|document| &mut document.path);
    let unread = load
        .diagnostics
        .iter_mut()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::DocumentUnreadable { path, .. }
            | Diagnostic::SearchPathMissing { path }
            | Diagnostic::SearchPathNotADirectory { path }
            | Diagnostic::SearchPathUnreadable { path, .. }
            | Diagnostic::DocumentWithoutFrontmatter { path, .. } => Some(path),
            _ => None,
        });
    for path in documents.chain(unread) {
        *path = below(root, path);
    }
}

/// The files that the load left out or could not place, below `root`.
/// `may_be_record` answers for a file that has no frontmatter block.
#[implements("FR-268-AC-12")]
pub(crate) fn files(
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
            Diagnostic::DocumentWithoutFrontmatter {
                path, malformed, ..
            } => (*malformed || may_be_record(path)).then_some(path),
            _ => None,
        });
    // Quire lowers the coverage for these and does not say which file it was.
    let unplaced = load.documents.iter().filter(|document| {
        let relations = document
            .frontmatter()
            .and_then(|fields| fields.get("relationships"));
        if document.id.is_empty() {
            relations.is_some() || !relation_rows(document.raw()).is_empty()
        } else {
            relations.is_some_and(|relations| !relations.is_array())
        }
    });
    refused
        .chain(unplaced.map(|document| &document.path))
        .map(|path| below(root, path))
        .collect()
}

/// What Quire's walk of `root` passes over without a word: a folder that
/// cannot be listed, a link to a folder outside `root`, and a possible record
/// behind a link or in a Markdown file with another extension than `.md`. A link
/// to a file that `load` has is harmless. An ignored or hidden file is none of them,
/// as Quire leaves it out on purpose.
#[implements("FR-268-AC-13")]
pub(crate) fn passed_over(root: &Path, load: &RepoLoad) -> BTreeSet<PathBuf> {
    let real_root = root.canonicalize().ok();
    let loaded = LazyCell::new(|| -> BTreeSet<PathBuf> {
        load.documents
            .iter()
            .filter_map(|document| document.path.canonicalize().ok())
            .collect()
    });
    let is_unread = |file: &Path| {
        is_markdown(file)
            && may_hold_record(file)
            && !file
                .canonicalize()
                .is_ok_and(|target| loaded.contains(&target))
    };
    let hides_records = |link: &Path| {
        let Ok(target) = link.canonicalize() else {
            return is_markdown(link);
        };
        let is_outside = !real_root
            .as_ref()
            .is_some_and(|root| target.starts_with(root));
        if !target.is_dir() {
            return is_unread(link);
        }
        // Quire would load the folder itself by the same walk.
        is_outside
            || walk(&target).any(|entry| {
                entry.map_or(true, |entry| {
                    entry.file_type().is_some_and(|kind| !kind.is_dir()) && is_unread(entry.path())
                })
            })
    };
    let mut found = BTreeSet::new();
    for entry in walk(root) {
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
        if (kind.is_symlink() && entry.depth() > 0 && hides_records(path))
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

/// The walk of Quire's `load_repo`.
fn walk(root: &Path) -> ignore::Walk {
    WalkBuilder::new(root)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0 || !(name.starts_with("{{") && name.ends_with("}}"))
        })
        .build()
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

    use super::{files, is_in_spec, may_be_record, may_hold_record, relation_rows, repeated_keys};

    #[trace("FR-268-AC-12")]
    #[test]
    fn every_cut_of_a_record_can_be_one_and_prose_is_none() {
        let record = "---\nid: G-T7\ntype: grant\nrelationships:\n  - {type: granted_to}\n---\n";
        for end in 0..record.len() {
            assert!(may_be_record(&record[..end]), "cut at {end}");
        }
        for damaged in [
            "\0\0\0\0",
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

    #[trace("FR-268-AC-12")]
    #[test]
    #[allow(clippy::unwrap_used, reason = "a panic here is a failing test")]
    fn a_note_whose_name_looks_like_an_id_is_no_unread_record() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("ISO-9001-notes.md"), "# Audit notes\n").unwrap();
        let load = quire_rs::load_repo_with(root.path(), &quire_rs::WalkOptions::default());
        assert!(load.diagnostics.iter().any(|diagnostic| matches!(
            diagnostic,
            quire_rs::Diagnostic::DocumentWithoutFrontmatter { stated_ids, .. }
                if !stated_ids.is_empty()
        )));
        assert!(files(&load, root.path(), may_hold_record).is_empty());
    }

    #[trace("FR-268-AC-31")]
    #[test]
    #[allow(clippy::unwrap_used, reason = "a panic here is a failing test")]
    fn a_root_below_the_spec_of_its_repository_is_in_spec() {
        let repository = tempfile::tempdir().unwrap();
        for folder in [".git", "spec/access", "docs/spec", "docs/access"] {
            std::fs::create_dir_all(repository.path().join(folder)).unwrap();
        }
        for inside in ["spec", "spec/access", "docs/spec"] {
            assert!(is_in_spec(&repository.path().join(inside)), "{inside}");
        }
        for outside in ["", "docs/access"] {
            assert!(!is_in_spec(&repository.path().join(outside)), "{outside}");
        }
    }

    #[trace("FR-268-AC-20")]
    #[test]
    fn a_repeated_key_is_named_at_the_top_and_in_an_entry() {
        let repeated = |raw: &str| repeated_keys(raw).into_iter().collect::<Vec<_>>();
        assert_eq!(
            repeated("---\r\nid: G\r\ndecision: deny\r\ndecision: allow\r\n---\r\nid: G\r\n"),
            ["decision"]
        );
        assert_eq!(
            repeated(
                "\u{feff}---\nrelationships:\n  - {type: a, target: B}\nrelationships:\n  - {type: a, type: b}\n---\n"
            ),
            ["relationships", "relationships[0].type"]
        );
        for single in [
            "---\nid: G\nnote: |\n  id: 1\n  id: 2\n---\nid: G\nid: G\n",
            "id: G\nid: G\n",
        ] {
            assert!(repeated(single).is_empty(), "{single}");
        }
    }

    #[trace("FR-268-AC-16")]
    #[test]
    fn the_relation_table_is_found_by_its_heading_and_column() {
        let table = "| Name | Verb | Target |\n|---|:--|---|\n| a | granted_to | B |\n| c | `in_scope` | D |\n";
        let verbs = |text: &str| -> Vec<String> {
            relation_rows(text)
                .into_iter()
                .map(|(verb, target)| format!("{verb} {target}"))
                .collect()
        };
        assert_eq!(
            verbs(&format!(
                "---\nid: G\n---\n# G\n\n## Relationships\n\n{table}"
            )),
            ["granted_to B", "in_scope D"]
        );
        assert_eq!(
            verbs("## Relationships\n\n| Relation | Target |\n|---|---|\n| granted_to | B |\n"),
            [" "]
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
