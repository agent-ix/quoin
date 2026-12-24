// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The documents below a scope, read with the engine's own walker and parser.
//!
//! [`read`] loads every document with the engine's repository walker and
//! returns, per document, the identity and edges the engine harvests and its
//! tables as the engine's parser reads them. For the types a caller names it also
//! validates the document against its type as
//! `quire validate` does, so a document that breaks its own type's contract (a
//! header that is not the declared one, a value outside the declared choices,
//! an unfilled placeholder) is reported as [`Contract::Violated`] with the
//! engine's reason and is never read as an empty record.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use ix_trace_rs::implements;
use quire_rs::{
    Diagnostic, QuireDocument, QuireSection, Registry, WalkOptions, diagrams_from_content,
    load_repo_with, parse_table, parse_tables, sections, validate_document_in_registry,
};
use rayon::prelude::*;
use rayon::{ThreadPool, ThreadPoolBuilder};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::ids::ScopeRoot;
use crate::modules::ModuleSelection;
use crate::paths::may_hold_record;

const PARALLEL_READ_THRESHOLD: usize = 64;
const MAX_READ_WORKERS: usize = 4;

/// Whether a document passes the engine's validation for its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contract {
    /// The caller named no check for this document's type.
    NotChecked,
    /// The engine finds no error.
    Satisfied,
    /// The engine's first error.
    Violated(String),
}

/// A table as the engine's parser reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The header cells.
    pub headers: Vec<String>,
    /// The data rows, one cell per header.
    pub rows: Vec<Vec<String>>,
}

/// A heading above a table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1 for the document title, 2 for a section, 3 to 6 below it.
    pub level: u8,
    /// The heading text, as in the keys of [`Document::tables`].
    pub text: String,
}

/// A table with the place where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedTable {
    /// The headings above the table, outermost first. Empty for a table before
    /// the first heading.
    pub headings: Vec<Heading>,
    /// The table.
    pub table: Table,
}

impl PlacedTable {
    /// The heading of the level-2 section that holds the table, at any depth.
    /// `None` for a table outside every such section.
    #[must_use]
    pub fn section(&self) -> Option<&str> {
        section_of(&self.headings)
    }
}

/// The text directly below a heading, up to the next heading of any level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedText {
    /// The headings above the text, outermost first. The last one is its own.
    /// Empty for the text before the first heading.
    pub headings: Vec<Heading>,
    /// The text, as the engine's parser reads it.
    pub text: String,
}

impl PlacedText {
    /// The heading of the level-2 section that holds the text, at any depth.
    /// `None` for a text outside every such section.
    #[must_use]
    pub fn section(&self) -> Option<&str> {
        section_of(&self.headings)
    }
}

fn section_of(headings: &[Heading]) -> Option<&str> {
    headings
        .iter()
        .find(|heading| heading.level == 2)
        .map(|heading| heading.text.as_str())
}

impl From<quire_rs::TableResult> for Table {
    fn from(table: quire_rs::TableResult) -> Self {
        Self {
            headers: table.headers,
            rows: table.rows,
        }
    }
}

/// One entry of the frontmatter `relationships`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Link {
    /// The target exactly as written: a bare id, or
    /// `ix://<owner>/<repository>/<id>`. The owner and the repository are to be
    /// compared without regard to ASCII case.
    pub target: String,
    /// The last `/`-segment of the target. It alone does not identify a record:
    /// another repository can hold the same id.
    pub id: String,
    /// The edge type, `references` where the entry states none.
    pub kind: String,
}

/// One document below the scope.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// Where it was read.
    pub path: PathBuf,
    /// The frontmatter `id`.
    pub id: String,
    /// The frontmatter `type`.
    pub kind: String,
    /// The whole frontmatter mapping.
    pub frontmatter: Map<String, Value>,
    /// The edges the frontmatter `relationships` declare, as the engine reads
    /// them: the last part of the target and the edge type, sorted and
    /// distinct. Links in the body are not edges here.
    ///
    /// That last part does not identify a record: a link to another repository
    /// has the same one as a link to the local record with this id.
    /// [`Document::links`] gives the whole target.
    pub edges: Vec<(String, String)>,
    /// The first table of each level-2 section, by section heading. It leaves
    /// out the other tables of a section, a table under a deeper heading and,
    /// of two sections with the same heading, the first.
    /// [`Document::all_tables`] has them.
    pub tables: BTreeMap<String, Table>,
    /// Every table of the document, in document order. A table in a fenced code
    /// block is an example and not data, and is not here.
    pub all_tables: Vec<PlacedTable>,
    /// The text of each level-2 section, by section heading, as the engine's
    /// parser reads it. It leaves out the text under a deeper heading and, of
    /// two sections with the same heading, the first.
    /// [`Document::all_sections`] has them.
    pub sections: BTreeMap<String, String>,
    /// The text below every heading of the document, in document order.
    pub all_sections: Vec<PlacedText>,
    /// The verbatim file text.
    pub raw: String,
    /// The result of the declared-contract check.
    pub contract: Contract,
}

impl Document {
    /// Every table of the sections with this level-2 heading, in document
    /// order: also those under a deeper heading, and those of a second section
    /// with the same heading.
    #[implements("FR-029-AC-28")]
    pub fn tables_of<'a>(&'a self, heading: &'a str) -> impl Iterator<Item = &'a Table> {
        self.all_tables
            .iter()
            .filter(move |placed| placed.section() == Some(heading))
            .map(|placed| &placed.table)
    }

    /// Every text of the sections with this level-2 heading, in document order:
    /// also those under a deeper heading, and those of a second section with the
    /// same heading.
    #[implements("FR-029-AC-30")]
    pub fn sections_of<'a>(&'a self, heading: &'a str) -> impl Iterator<Item = &'a PlacedText> {
        self.all_sections
            .iter()
            .filter(move |placed| placed.section() == Some(heading))
    }

    /// The links the frontmatter `relationships` declare, sorted and distinct
    /// by the target as written. An entry without a text target is left out, as
    /// in [`Document::edges`].
    #[must_use]
    #[implements("FR-029-AC-27")]
    pub fn links(&self) -> Vec<Link> {
        links(&self.frontmatter)
    }

    /// The software safety class this document records, exactly as written, in
    /// its frontmatter field `software_safety_class` (the field the engine maps
    /// to the record key `softwareSafetyClass`, spec-artifacts-iso FR-009).
    /// `None` when it records none: a class is never inferred, defaulted or
    /// inherited from another document.
    #[must_use]
    pub fn software_safety_class(&self) -> Option<&Value> {
        self.frontmatter
            .get("software_safety_class")
            .filter(|value| !value.is_null())
    }
}

/// A file the engine's walker could not load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The file.
    pub path: PathBuf,
    /// The engine's reason.
    pub reason: String,
}

/// What [`read`] found below the scope.
#[derive(Debug, Clone, PartialEq)]
pub struct Corpus {
    /// The documents, ordered by path.
    pub documents: Vec<Document>,
    /// The files the walker could not load, ordered by path.
    pub unreadable: Vec<Unreadable>,
    /// The files that can be a record and give none, ordered by path: the
    /// frontmatter cannot be parsed, omits a non-empty `type`, or fails the
    /// identity fields of a checked type's declared contract. A file without
    /// frontmatter is one if it is empty, has a NUL byte, starts with a fence
    /// (`---`) or a part of one, or has a line outside a code block that starts
    /// with `id:`, `type:`, `object:` or `relationships:`. Other prose is not
    /// listed.
    pub malformed: Vec<PathBuf>,
}

/// Every document below `scope` that carries an `id` and a `type`, ordered by
/// path. Documents missing `type` are listed in [`Corpus::malformed`]; a
/// missing `id` is malformed when the declared contract for a checked type
/// rejects it. Documents whose `type` is in `checked_types` are checked against
/// validation for their type.
///
/// # Errors
/// [`Error::ScopeNotADirectory`] when `scope` is not a directory,
/// [`Error::ModuleLoad`] or [`Error::ModuleSetEmpty`] when the modules do not
/// load, and [`Error::ArchetypeUnknown`] when a checked type has no registered
/// archetype.
pub fn read(scope: &Path, selection: &ModuleSelection, checked_types: &[&str]) -> Result<Corpus> {
    let root = ScopeRoot::open(scope)?;
    read_below(&root, root.as_path(), selection, checked_types)
}

/// The records of a repository scope: every document below its document root
/// `<scope>/spec` ([`ScopeRoot::document_root`]) and nothing else, so a
/// requirement-shaped file under `skills/`, `docs/` or `tests/fixtures/` is
/// not a record. [`read`] keeps the directory form for a records directory.
///
/// # Errors
/// [`Error::DocumentRootMissing`] when `<scope>/spec` is not a directory, and
/// the errors of [`read`].
#[implements("FR-191-AC-41")]
pub fn read_documents(
    scope: &Path,
    selection: &ModuleSelection,
    checked_types: &[&str],
) -> Result<Corpus> {
    let root = ScopeRoot::open(scope)?;
    let document_root = root.document_root()?;
    read_below(&root, &document_root, selection, checked_types)
}

/// The values that the loaded contract of `kind` allows in its frontmatter list
/// `field`, in the module's order. Empty when no module declares that type or a
/// closed set for the field.
///
/// # Errors
/// [`Error::ScopeNotADirectory`] when `scope` is not a directory, and
/// [`Error::ModuleLoad`] or [`Error::ModuleSetEmpty`] when the modules do not
/// load.
pub fn declared_choices(
    scope: &Path,
    selection: &ModuleSelection,
    kind: &str,
    field: &str,
) -> Result<Vec<String>> {
    let registry = selection.resolve(&ScopeRoot::open(scope)?, &mut Vec::new())?;
    Ok(registry
        .archetype(kind)
        .and_then(|archetype| archetype.frontmatter_schema.as_deref())
        .and_then(|schema| {
            schema
                .get("properties")?
                .get(field)?
                .get("items")?
                .get("enum")
        })
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect())
}

fn read_below(
    root: &ScopeRoot,
    walk_root: &Path,
    selection: &ModuleSelection,
    checked_types: &[&str],
) -> Result<Corpus> {
    let registry = selection.resolve(root, &mut Vec::new())?;
    let loaded = load_repo_with(walk_root, &WalkOptions::default());
    let mut unreadable: Vec<Unreadable> = loaded
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::DocumentUnreadable { path, reason } => Some(Unreadable {
                path: path.clone(),
                reason: reason.clone(),
            }),
            _ => None,
        })
        .collect();
    unreadable.sort_by(|a, b| a.path.cmp(&b.path));
    let mut malformed: Vec<PathBuf> = loaded
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            Diagnostic::DocumentWithoutFrontmatter {
                path,
                malformed,
                stated_id,
            } => {
                (*malformed || stated_id.is_some() || may_hold_record(path)).then(|| path.clone())
            }
            _ => None,
        })
        .collect();
    malformed.extend(invalid_identity_paths(
        &loaded.documents,
        &registry,
        checked_types,
    )?);
    malformed.sort();
    malformed.dedup();
    let read_document =
        |found: &quire_rs::LoadedDocument| read_document(found, &registry, checked_types);
    let results: Vec<Result<Option<Document>>> =
        if loaded.documents.len() >= PARALLEL_READ_THRESHOLD {
            if let Some(pool) = validation_pool() {
                pool.install(|| loaded.documents.par_iter().map(read_document).collect())
            } else {
                loaded.documents.iter().map(read_document).collect()
            }
        } else {
            loaded.documents.iter().map(read_document).collect()
        };
    let mut documents: Vec<Document> = results
        .into_iter()
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect();
    documents.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Corpus {
        documents,
        unreadable,
        malformed,
    })
}

/// A small, process-local pool bounds CPU use and avoids creating workers for
/// the many small scopes. If the host cannot create the pool, the caller keeps
/// the same deterministic serial path.
fn validation_pool() -> Option<&'static ThreadPool> {
    static POOL: OnceLock<Option<ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(MAX_READ_WORKERS);
        (workers > 1)
            .then(|| ThreadPoolBuilder::new().num_threads(workers).build().ok())
            .flatten()
    })
    .as_ref()
}

/// Validate and materialize one engine-loaded document.
fn read_document(
    found: &quire_rs::LoadedDocument,
    registry: &Registry,
    checked_types: &[&str],
) -> Result<Option<Document>> {
    let Some(frontmatter) = found.frontmatter() else {
        return Ok(None);
    };
    let Some(kind) = frontmatter.get("type").and_then(Value::as_str) else {
        return Ok(None);
    };
    if found.id.is_empty() {
        return Ok(None);
    }
    let contract = if checked_types.contains(&kind) {
        check(registry, found, kind)?
    } else {
        Contract::NotChecked
    };
    let parsed = sections(found.body(), Some(2));
    let section_text = parsed
        .iter()
        .map(|section| (section.heading.clone(), section.content.clone()))
        .collect();
    let tables = parsed
        .into_iter()
        .filter_map(|section| {
            let table = parse_table(&section.content)?;
            Some((section.heading.clone(), Table::from(table)))
        })
        .collect();
    let all_sections = all_sections(found.body());
    Ok(Some(Document {
        path: found.path.clone(),
        id: found.id.clone(),
        kind: kind.to_owned(),
        frontmatter: frontmatter.clone(),
        edges: relationships(frontmatter),
        tables,
        all_tables: all_tables(&all_sections),
        sections: section_text,
        all_sections,
        raw: found.raw().to_owned(),
        contract,
    }))
}

/// The text below every heading, in document order.
#[implements("FR-029-AC-30")]
fn all_sections(body: &QuireDocument) -> Vec<PlacedText> {
    let mut found: Vec<PlacedText> = body
        .preamble
        .iter()
        .map(|text| PlacedText {
            headings: Vec::new(),
            text: text.clone(),
        })
        .collect();
    collect_sections(&body.sections, &mut Vec::new(), &mut found);
    found
}

/// Headings have six levels, so this recursion is at most six deep.
fn collect_sections(
    sections: &[QuireSection],
    above: &mut Vec<Heading>,
    found: &mut Vec<PlacedText>,
) {
    for section in sections {
        above.push(Heading {
            level: section.level,
            text: section.heading.clone(),
        });
        found.push(PlacedText {
            headings: above.clone(),
            text: section.content.clone(),
        });
        collect_sections(&section.children, above, found);
        above.pop();
    }
}

/// Every table of the document with the headings above it, in document order.
#[implements("FR-029-AC-28")]
fn all_tables(sections: &[PlacedText]) -> Vec<PlacedTable> {
    let mut found = Vec::new();
    for section in sections {
        place_tables(&section.text, &section.headings, &mut found);
    }
    found
}

/// Add the tables of `content`, the text below the last of `headings`.
fn place_tables(content: &str, headings: &[Heading], found: &mut Vec<PlacedTable>) {
    if !content.contains('|') {
        return;
    }
    let mut lines: Vec<&str> = content.split('\n').collect();
    for block in diagrams_from_content(content, None) {
        // The opening fence and the lines of the block, which hold the example.
        let length = block.source.split('\n').count().saturating_add(1);
        for line in lines
            .iter_mut()
            .skip(block.line.saturating_sub(1))
            .take(length)
        {
            *line = "";
        }
    }
    found.extend(
        parse_tables(&lines.join("\n"))
            .into_iter()
            .map(|table| PlacedTable {
                headings: headings.to_vec(),
                table: table.into(),
            }),
    );
}

/// Find parsed records with no usable type, or whose checked type's contract
/// rejects a missing `id`. Some valid record types do not use an `id`.
fn invalid_identity_paths(
    documents: &[quire_rs::LoadedDocument],
    registry: &Registry,
    checked_types: &[&str],
) -> Result<Vec<PathBuf>> {
    let mut malformed = Vec::new();
    for document in documents {
        let Some(frontmatter) = document.frontmatter() else {
            continue;
        };
        let kind = frontmatter
            .get("type")
            .and_then(Value::as_str)
            .filter(|kind| !kind.trim().is_empty());
        let Some(kind) = kind else {
            malformed.push(document.path.clone());
            continue;
        };
        let has_id = frontmatter
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.trim().is_empty());
        if !has_id
            && checked_types.contains(&kind)
            && matches!(check(registry, document, kind)?, Contract::Violated(_))
        {
            malformed.push(document.path.clone());
        }
    }
    Ok(malformed)
}

/// Whether the file holds a complete frontmatter block that is not a YAML
/// mapping, as the engine's walker reports it malformed: invalid YAML, or a
/// list or scalar.
///
/// An empty block, an unclosed fence and a mapping with no `type` or `id` are
/// not unparseable: they are documents the corpus does not carry, not damaged
/// ones.
#[must_use]
pub fn frontmatter_unparseable(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        quire_rs::parser::extract_frontmatter(&text).status
            == quire_rs::parser::FrontmatterStatus::Malformed
    })
}

/// The entries of the frontmatter `relationships`, read as the engine reads
/// them: the id is the last `/`-segment of an `ix://` URI or a bare id, and an
/// entry with no `type` is a `references` edge.
fn links(frontmatter: &Map<String, Value>) -> Vec<Link> {
    let mut links: Vec<Link> = frontmatter
        .get("relationships")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let target = entry.get("target")?.as_str()?;
            let path = target.strip_prefix("ix://").unwrap_or(target);
            let id = path.rsplit('/').next().unwrap_or(path);
            let kind = entry
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("references");
            Some(Link {
                target: target.to_owned(),
                id: id.to_owned(),
                kind: kind.to_owned(),
            })
        })
        .collect();
    links.sort();
    links.dedup();
    links
}

/// The `(target id, edge type)` pairs of [`links`].
fn relationships(frontmatter: &Map<String, Value>) -> Vec<(String, String)> {
    let mut edges: Vec<(String, String)> = links(frontmatter)
        .into_iter()
        .map(|link| (link.id, link.kind))
        .collect();
    edges.sort();
    edges.dedup();
    edges
}

/// Validate the document against its type as `quire validate` does, so the
/// type's declared `body_extraction` assertions, frontmatter and data schema
/// all apply.
fn check(registry: &Registry, found: &quire_rs::LoadedDocument, kind: &str) -> Result<Contract> {
    let archetype = registry
        .archetype(kind)
        .ok_or_else(|| Error::ArchetypeUnknown {
            document: found.path.display().to_string(),
            archetype: kind.to_owned(),
        })?;
    let result = validate_document_in_registry(registry, archetype, found.raw());
    Ok(match result.errors.first() {
        None => Contract::Satisfied,
        Some(error) => Contract::Violated(error.message.clone()),
    })
}
