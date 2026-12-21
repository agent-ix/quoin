// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Crosswalks between installed clause sets, as related clauses and as
//! suggested mappings a person confirms (FR-243, FR-264).
//!
//! A crosswalk is someone's mapping from a clause of one set to a clause of
//! another, carried inline in a clause set. Here it is used two ways, and in
//! neither does it count as evidence:
//!
//! - **List**: every crosswalk entry of the installed sets, with whether both
//!   ends resolve.
//! - **Suggest**: for each record whose `## Mappings` table maps a clause,
//!   the clauses crosswalks relate that clause to, in either direction, that
//!   the record does not map yet and nobody rejected. A suggestion is only
//!   text until a person confirms it, which appends an ordinary row to the
//!   record's Mappings table; that mapping then needs its own evidence and
//!   its own attested discharge fact, like any other.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

/// Where rejected suggestions are kept, under the repository.
pub const REJECTIONS: &str = "spec/evidence/crosswalk/rejected.json";

/// One crosswalk entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Entry {
    /// The set key, `authority/id@version`, of the clause set that states it.
    pub origin: String,
    /// The source clause's set key.
    pub from_set: String,
    /// The source clause id.
    pub from_clause: String,
    /// The target clause's set key.
    pub to_set: String,
    /// The target clause id.
    pub to_clause: String,
    /// The relation in the crosswalk's own vocabulary.
    pub relation: String,
    /// The crosswalk's rationale; omitted when the origin set's text is
    /// licensed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// `available`, `unavailable` (the target set is not installed) or
    /// `unknown-clause` (the target set has no such clause).
    pub resolution: String,
}

/// The crosswalks of a set of module roots and the clauses each set holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Crosswalks {
    /// Every entry, in origin, source and target order.
    pub entries: Vec<Entry>,
    /// The installed sets and their clause ids.
    pub sets: BTreeMap<String, BTreeSet<String>>,
}

/// Why crosswalks could not be read or a change could not be written.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CrosswalkError {
    /// A module root failed to load.
    #[error("module {path} failed to load: {reason}")]
    Module {
        /// The root.
        path: String,
        /// What quire reported.
        reason: String,
    },
    /// An input could not be read or does not fit.
    #[error("{0}")]
    BadInput(String),
    /// The mapping is already in the record.
    #[error("{record} already maps {set} {clause}")]
    AlreadyMapped {
        /// The record id.
        record: String,
        /// The set key.
        set: String,
        /// The clause id.
        clause: String,
    },
}

impl CrosswalkError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Module { .. } => "crosswalk.module_failed",
            Self::BadInput(_) => "crosswalk.bad_input",
            Self::AlreadyMapped { .. } => "crosswalk.already_mapped",
        }
    }
}

fn key_text(key: &quire_rs::ClauseSetKey) -> String {
    format!("{}/{}@{}", key.authority, key.id, key.version)
}

/// Load the module roots together, as an installed set, and collect every
/// clause set's crosswalks.
///
/// # Errors
///
/// [`CrosswalkError::Module`] when a root does not load strictly.
#[implements("FR-243")]
pub fn load(roots: &[PathBuf]) -> Result<Crosswalks, CrosswalkError> {
    let mut raw = Vec::new();
    let mut sets = BTreeMap::new();
    let paths = roots.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    let outcome = quire_rs::loader::load_module_set(&paths);
    if let Some(failure) = outcome.manifest_errors.first() {
        return Err(CrosswalkError::Module {
            path: failure.path.display().to_string(),
            reason: failure.message.clone(),
        });
    }
    if let Some(failure) = outcome.failures.first() {
        return Err(CrosswalkError::Module {
            path: failure.path.display().to_string(),
            reason: failure.reason.clone(),
        });
    }
    for module in &outcome.modules {
        for set in &module.clause_sets {
            let origin = key_text(&set.key());
            sets.insert(
                origin.clone(),
                set.clauses
                    .iter()
                    .map(|clause| clause.id.clone())
                    .collect::<BTreeSet<_>>(),
            );
            let licensed = matches!(set.rights.text, quire_rs::clauses::TextRights::Licensed);
            for crosswalk in &set.crosswalks {
                raw.push((
                    origin.clone(),
                    crosswalk.source_clause.clone(),
                    key_text(&crosswalk.target.set),
                    crosswalk.target.clause.clone(),
                    serde_json::to_value(&crosswalk.relation)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_owned))
                        .unwrap_or_default(),
                    if licensed {
                        None
                    } else {
                        crosswalk.rationale.clone()
                    },
                ));
            }
        }
    }
    Ok(from_raw(raw, sets))
}

/// Build [`Crosswalks`] from entries `(origin, from_clause, to_set,
/// to_clause, relation, rationale)` and the installed sets' clause ids.
#[must_use]
#[implements("FR-243")]
pub fn from_raw(
    raw: Vec<(String, String, String, String, String, Option<String>)>,
    sets: BTreeMap<String, BTreeSet<String>>,
) -> Crosswalks {
    let mut entries = raw
        .into_iter()
        .map(
            |(origin, from_clause, to_set, to_clause, relation, rationale)| {
                let resolution = match sets.get(&to_set) {
                    None => "unavailable",
                    Some(clauses) if clauses.contains(&to_clause) => "available",
                    Some(_) => "unknown-clause",
                };
                Entry {
                    from_set: origin.clone(),
                    origin,
                    from_clause,
                    to_set,
                    to_clause,
                    relation,
                    rationale,
                    resolution: resolution.to_owned(),
                }
            },
        )
        .collect::<Vec<_>>();
    entries.sort();
    Crosswalks { entries, sets }
}

/// One record with its mappings, read from the work tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedRecord {
    /// The frontmatter `id`.
    pub id: String,
    /// The path.
    pub path: PathBuf,
    /// Its `(set, clause)` mappings.
    pub mappings: BTreeSet<(String, String)>,
}

/// One suggested mapping.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Suggestion {
    /// The record that would gain the mapping.
    pub record: String,
    /// The record's path.
    pub path: String,
    /// The set of the suggested clause.
    pub set: String,
    /// The suggested clause.
    pub clause: String,
    /// The record's existing mapping the crosswalk starts from, as
    /// `set clause`.
    pub because_of: String,
    /// The crosswalk's relation.
    pub relation: String,
    /// The set that states the crosswalk.
    pub origin: String,
}

/// A person's rejection of one suggestion.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rejection {
    /// The record id.
    pub record: String,
    /// The set key.
    pub set: String,
    /// The clause id.
    pub clause: String,
    /// Who rejected it.
    pub by: String,
    /// Why, as they wrote it.
    pub reason: String,
}

/// The suggestions for `records`: for every mapping a record holds, each
/// available crosswalk from or to that clause gives the clause at its other
/// end, unless the record maps it already or a rejection names it.
#[must_use]
#[implements("FR-264")]
pub fn suggest(
    records: &[MappedRecord],
    crosswalks: &Crosswalks,
    rejections: &[Rejection],
) -> Vec<Suggestion> {
    let rejected = rejections
        .iter()
        .map(|r| (r.record.as_str(), r.set.as_str(), r.clause.as_str()))
        .collect::<BTreeSet<_>>();
    let mut out = BTreeSet::new();
    for record in records {
        for (set, clause) in &record.mappings {
            for entry in crosswalks
                .entries
                .iter()
                .filter(|entry| entry.resolution == "available")
            {
                let other = if &entry.from_set == set && &entry.from_clause == clause {
                    (&entry.to_set, &entry.to_clause)
                } else if &entry.to_set == set && &entry.to_clause == clause {
                    (&entry.from_set, &entry.from_clause)
                } else {
                    continue;
                };
                if record
                    .mappings
                    .contains(&(other.0.clone(), other.1.clone()))
                    || rejected.contains(&(record.id.as_str(), other.0.as_str(), other.1.as_str()))
                {
                    continue;
                }
                out.insert(Suggestion {
                    record: record.id.clone(),
                    path: record.path.display().to_string(),
                    set: other.0.clone(),
                    clause: other.1.clone(),
                    because_of: format!("{set} {clause}"),
                    relation: entry.relation.clone(),
                    origin: entry.origin.clone(),
                });
            }
        }
    }
    out.into_iter().collect()
}

/// Every record under `scope` with a `## Mappings` table, read from the work
/// tree.
///
/// # Errors
///
/// [`CrosswalkError::BadInput`] when the scope cannot be walked.
#[implements("FR-264")]
pub fn mapped_records(scope: &Path) -> Result<Vec<MappedRecord>, CrosswalkError> {
    let mut found = Vec::new();
    let mut stack = vec![scope.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let entries = std::fs::read_dir(&directory).map_err(|error| {
            CrosswalkError::BadInput(format!("{}: {error}", directory.display()))
        })?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Some(frontmatter) = quoin_events::record_frontmatter(&text)
            {
                let mappings = mapping_rows(&text);
                if !mappings.is_empty() {
                    found.push(MappedRecord {
                        id: frontmatter
                            .get("id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        path,
                        mappings,
                    });
                }
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// The `(set, clause)` rows of the first `## Mappings` table: read by its
/// `Set` and `Clause` headings, backticks removed, separator and incomplete
/// rows skipped (spec-objects-security FR-014).
#[must_use]
#[implements("FR-264")]
pub fn mapping_rows(text: &str) -> BTreeSet<(String, String)> {
    let Some((_, table)) = mappings_table(text) else {
        return BTreeSet::new();
    };
    let rows = table.iter().map(|line| cells(line)).collect::<Vec<_>>();
    let Some(header) = rows.first() else {
        return BTreeSet::new();
    };
    let column = |name: &str| {
        header
            .iter()
            .position(|cell| cell.eq_ignore_ascii_case(name))
    };
    let (Some(set), Some(clause)) = (column("set"), column("clause")) else {
        return BTreeSet::new();
    };
    rows.iter()
        .skip(1)
        .filter_map(|row| {
            let set = row.get(set)?;
            let clause = row.get(clause)?;
            let separator = set.chars().all(|c| matches!(c, '-' | ':'));
            (!set.is_empty() && !clause.is_empty() && !separator)
                .then(|| (set.clone(), clause.clone()))
        })
        .collect()
}

/// The index of the line after the last table row of the Mappings table, and
/// the table's lines.
fn mappings_table(text: &str) -> Option<(usize, Vec<&str>)> {
    let lines = text.lines().collect::<Vec<_>>();
    let heading = lines.iter().position(|line| {
        let trimmed = line.trim();
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        (2..=6).contains(&hashes)
            && trimmed
                .get(hashes..)
                .is_some_and(|rest| rest.starts_with(' ') && rest.trim() == "Mappings")
    })?;
    let start = (heading + 1..lines.len()).find(|index| {
        lines
            .get(*index)
            .is_some_and(|line| !line.trim().is_empty())
    })?;
    let table = lines
        .iter()
        .skip(start)
        .take_while(|line| line.trim_start().starts_with('|'))
        .copied()
        .collect::<Vec<_>>();
    (!table.is_empty()).then(|| (start + table.len(), table))
}

fn cells(line: &str) -> Vec<String> {
    let inner = line.trim();
    let inner = inner.strip_prefix('|').unwrap_or(inner);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner
        .split('|')
        .map(|cell| cell.trim().trim_matches('`').trim().to_owned())
        .collect()
}

/// Confirm a mapping: append one row to the record's `## Mappings` table, or
/// add the section with a Set and Clause header when the record has none.
/// Returns the record's new text; the caller writes it.
///
/// # Errors
///
/// [`CrosswalkError::AlreadyMapped`] when the record maps the clause, and
/// [`CrosswalkError::BadInput`] when the text is not a record, a value holds
/// a `|` or a line break, or the table has no Set and Clause columns.
#[implements("FR-264")]
pub fn confirm(text: &str, set: &str, clause: &str) -> Result<String, CrosswalkError> {
    let Some(frontmatter) = quoin_events::record_frontmatter(text) else {
        return Err(CrosswalkError::BadInput("not a record".to_owned()));
    };
    if [set, clause]
        .iter()
        .any(|value| value.is_empty() || value.contains(['|', '\n', '\r', '`']))
    {
        return Err(CrosswalkError::BadInput(
            "a set or clause is empty or holds |, ` or a line break".to_owned(),
        ));
    }
    let id = frontmatter
        .get("id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if mapping_rows(text).contains(&(set.to_owned(), clause.to_owned())) {
        return Err(CrosswalkError::AlreadyMapped {
            record: id.to_owned(),
            set: set.to_owned(),
            clause: clause.to_owned(),
        });
    }
    let mut lines = text.lines().map(str::to_owned).collect::<Vec<_>>();
    if let Some((end, table)) = mappings_table(text) {
        {
            let header = table.first().map_or_else(Vec::new, |line| cells(line));
            let position = |name: &str| header.iter().position(|c| c.eq_ignore_ascii_case(name));
            let (Some(set_at), Some(clause_at)) = (position("set"), position("clause")) else {
                return Err(CrosswalkError::BadInput(
                    "the Mappings table has no Set and Clause columns".to_owned(),
                ));
            };
            let mut row = vec![String::new(); header.len()];
            if let Some(cell) = row.get_mut(set_at) {
                *cell = format!("`{set}`");
            }
            if let Some(cell) = row.get_mut(clause_at) {
                *cell = format!("`{clause}`");
            }
            lines.insert(end, format!("| {} |", row.join(" | ")));
        }
    } else {
        {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("## Mappings".to_owned());
            lines.push(String::new());
            lines.push("| Set | Clause |".to_owned());
            lines.push("|---|---|".to_owned());
            lines.push(format!("| `{set}` | `{clause}` |"));
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    Ok(out)
}

/// Read the rejections file, or none when it does not exist.
///
/// # Errors
///
/// [`CrosswalkError::BadInput`] when it exists and is not a list of
/// rejections.
pub fn read_rejections(repo: &Path) -> Result<Vec<Rejection>, CrosswalkError> {
    let path = repo.join(REJECTIONS);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|error| CrosswalkError::BadInput(format!("{}: {error}", path.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(CrosswalkError::BadInput(format!(
            "{}: {error}",
            path.display()
        ))),
    }
}

/// Add a rejection to the rejections file, keeping it sorted.
///
/// # Errors
///
/// [`CrosswalkError::BadInput`] when the file cannot be read or written, or
/// `by` or `reason` is empty.
#[implements("FR-264")]
pub fn reject(repo: &Path, rejection: Rejection) -> Result<(), CrosswalkError> {
    if rejection.by.trim().is_empty() || rejection.reason.trim().is_empty() {
        return Err(CrosswalkError::BadInput(
            "a rejection needs who rejected it and why".to_owned(),
        ));
    }
    let mut all = read_rejections(repo)?;
    all.retain(|r| {
        (&r.record, &r.set, &r.clause) != (&rejection.record, &rejection.set, &rejection.clause)
    });
    all.push(rejection);
    all.sort();
    let path = repo.join(REJECTIONS);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| CrosswalkError::BadInput(format!("{}: {error}", parent.display())))?;
    }
    let mut text = serde_json::to_string_pretty(&all)
        .map_err(|error| CrosswalkError::BadInput(error.to_string()))?;
    text.push('\n');
    std::fs::write(&path, text)
        .map_err(|error| CrosswalkError::BadInput(format!("{}: {error}", path.display())))
}

/// One inline Markdown escape.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            out.push(' ');
        } else if matches!(
            c,
            '\\' | '|'
                | '`'
                | '<'
                | '>'
                | '['
                | ']'
                | '('
                | ')'
                | '!'
                | '*'
                | '_'
                | '~'
                | '#'
                | '&'
        ) {
            out.push('\\');
            out.push(c);
        } else {
            out.push(c);
        }
    }
    out
}

/// The suggestions as Markdown.
#[must_use]
pub fn render_suggestions(suggestions: &[Suggestion]) -> String {
    let mut out = String::from(
        "# Suggested mappings from crosswalks\n\nA crosswalk is someone's mapping, not evidence. Each row is a clause a crosswalk relates to one this record already maps. Confirm it to add an ordinary mapping that then needs its own evidence, or reject it.\n\n",
    );
    if suggestions.is_empty() {
        out.push_str("No suggestions.\n");
        return out;
    }
    out.push_str("| Record | Suggested set | Clause | Because it maps | Relation | Crosswalk from |\n|---|---|---|---|---|---|\n");
    for s in suggestions {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            escape(&s.record),
            escape(&s.set),
            escape(&s.clause),
            escape(&s.because_of),
            escape(&s.relation),
            escape(&s.origin)
        );
    }
    out
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    use ix_trace_rs::trace;

    use super::{
        CrosswalkError, MappedRecord, Rejection, confirm, from_raw, mapping_rows, suggest,
    };

    const A: &str = "example.invalid/alpha@1";
    const B: &str = "example.invalid/beta@2";

    fn crosswalks() -> super::Crosswalks {
        let sets = BTreeMap::from([
            (
                A.to_owned(),
                BTreeSet::from(["A-1".to_owned(), "A-2".to_owned()]),
            ),
            (B.to_owned(), BTreeSet::from(["B-1".to_owned()])),
        ]);
        from_raw(
            vec![
                (
                    A.into(),
                    "A-1".into(),
                    B.into(),
                    "B-1".into(),
                    "partial".into(),
                    Some("why".into()),
                ),
                (
                    A.into(),
                    "A-2".into(),
                    B.into(),
                    "B-9".into(),
                    "equivalent".into(),
                    None,
                ),
                (
                    A.into(),
                    "A-2".into(),
                    "example.invalid/gamma@1".into(),
                    "G-1".into(),
                    "informative".into(),
                    None,
                ),
            ],
            sets,
        )
    }

    #[test]
    #[trace("FR-243-AC-1", "FR-243-AC-2")]
    fn entries_resolve_available_unknown_clause_or_unavailable() {
        let resolutions = crosswalks()
            .entries
            .iter()
            .map(|entry| (entry.to_clause.clone(), entry.resolution.clone()))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(resolutions["B-1"], "available");
        assert_eq!(resolutions["B-9"], "unknown-clause");
        assert_eq!(resolutions["G-1"], "unavailable");
    }

    #[test]
    #[trace("FR-264-AC-1")]
    fn suggestions_go_both_ways_and_skip_mapped_and_rejected_clauses() {
        let forward = MappedRecord {
            id: "CTL-1".into(),
            path: PathBuf::from("spec/CTL-1.md"),
            mappings: BTreeSet::from([(A.to_owned(), "A-1".to_owned())]),
        };
        let backward = MappedRecord {
            id: "CTL-2".into(),
            path: PathBuf::from("spec/CTL-2.md"),
            mappings: BTreeSet::from([(B.to_owned(), "B-1".to_owned())]),
        };
        let both = MappedRecord {
            id: "CTL-3".into(),
            path: PathBuf::from("spec/CTL-3.md"),
            mappings: BTreeSet::from([
                (A.to_owned(), "A-1".to_owned()),
                (B.to_owned(), "B-1".to_owned()),
            ]),
        };
        let suggestions = suggest(
            &[forward.clone(), backward.clone(), both],
            &crosswalks(),
            &[],
        );
        let pairs = suggestions
            .iter()
            .map(|s| (s.record.as_str(), s.clause.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(pairs, [("CTL-1", "B-1"), ("CTL-2", "A-1")]);
        let rejected = Rejection {
            record: "CTL-1".into(),
            set: B.into(),
            clause: "B-1".into(),
            by: "ada".into(),
            reason: "not the same control".into(),
        };
        let suggestions = suggest(&[forward, backward], &crosswalks(), &[rejected]);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].record, "CTL-2");
    }

    #[test]
    #[trace("FR-264-AC-2")]
    fn confirming_appends_a_row_or_adds_the_section() {
        let with_table = format!(
            "---\nid: CTL-1\ntype: control\n---\n# CTL-1\n\n## Mappings\n\n| Set | Clause |\n|---|---|\n| `{A}` | `A-1` |\n\n## Effectiveness\n\n`effective`\n"
        );
        let updated = confirm(&with_table, B, "B-1").unwrap();
        assert_eq!(
            mapping_rows(&updated),
            BTreeSet::from([
                (A.to_owned(), "A-1".to_owned()),
                (B.to_owned(), "B-1".to_owned())
            ])
        );
        assert!(updated.contains("## Effectiveness\n\n`effective`"));
        assert!(matches!(
            confirm(&updated, B, "B-1").unwrap_err(),
            CrosswalkError::AlreadyMapped { .. }
        ));
        let bare = "---\nid: CTL-9\ntype: control\n---\n# CTL-9\n";
        let added = confirm(bare, B, "B-1").unwrap();
        assert_eq!(
            mapping_rows(&added),
            BTreeSet::from([(B.to_owned(), "B-1".to_owned())])
        );
        assert!(confirm(bare, B, "B|1").is_err());
    }
}
