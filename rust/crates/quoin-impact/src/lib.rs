// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! The clauses and evidence a change between two revisions reaches (FR-260).
//!
//! A change reaches a clause in three steps, each read from git:
//!
//! 1. **Seeds.** A record under the scope whose file differs between the two
//!    revisions is a seed, body changes included. A changed file outside the
//!    scope seeds every record whose id it names as a whole token, which is
//!    how a trace tag such as `#[trace("FR-001-AC-2")]` ties code to the
//!    record it implements.
//! 2. **Citing records.** Every record that cites a reached record in its
//!    `relationships` is reached in turn, so a change to a policy reaches the
//!    controls and procedures that cite it, and theirs.
//! 3. **Clauses.** Every reached record's `## Mappings` table (a Set and a
//!    Clause column) names the clauses it answers, at head and, for a seed, at
//!    base too, so a mapping the change removed is still shown.
//!
//! For each clause reached, the stored discharge fact (FR-133) is read from
//! the work tree's evidence store and compared with the head commit's time: a
//! fact attested before the change is `stale` and its evidence needs running
//! and attesting again, no fact is `missing`. Nothing here decides compliance,
//! changes a fact or treats a crosswalk as evidence: it lists what a person
//! has to look at again.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::Stdio;

use ix_trace_rs::implements;
use quoin_assurance::discharge::{DischargeFact, read_discharge_facts};
use quoin_evidence::source::DiskEvidence;
use quoin_quire_types::ClauseSetKey;
use serde::Serialize;
use serde_json::{Map, Value};

/// The report schema and its major version.
pub const SCHEMA: &str = "quoin.change-impact/v1";

/// The largest file read from git, in bytes. A larger file is skipped.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// What one `quoin impact` run reads.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// The checkout.
    pub repo: &'a Path,
    /// The base revision, any form git resolves.
    pub base: &'a str,
    /// The head revision, any form git resolves.
    pub head: &'a str,
    /// The directory inside the checkout that holds the records.
    pub scope: &'a str,
    /// The repository identity written into the report, as `owner/name`.
    pub repository: Option<&'a str>,
}

/// The clauses and evidence a change reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Always [`SCHEMA`].
    pub schema: &'static str,
    /// The repository as `owner/name`, when one was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// Full commit id of the base revision.
    pub base: String,
    /// Full commit id of the head revision.
    pub head: String,
    /// The head commit's committer time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub changed_at: String,
    /// Every record the change reaches, in id order.
    pub records: Vec<ReachedRecord>,
    /// Every clause a reached record maps, in set and clause order.
    pub clauses: Vec<ReachedClause>,
}

/// How a record was reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The record's file was added.
    Created,
    /// The record's file changed.
    Changed,
    /// The record's file was removed.
    Removed,
    /// A changed file outside the scope names the record's id.
    NamedInChangedFile,
    /// The record cites a reached record.
    Cites,
}

/// One reached record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReachedRecord {
    /// The frontmatter `id`.
    pub id: String,
    /// The frontmatter `type`.
    #[serde(rename = "type")]
    pub record_type: String,
    /// The frontmatter `title`, or empty.
    pub title: String,
    /// The path from the repository root.
    pub path: String,
    /// How it was reached.
    pub reason: Reason,
    /// The changed files that name it, for [`Reason::NamedInChangedFile`];
    /// the reached record it cites, for [`Reason::Cites`]; otherwise empty.
    pub via: Vec<String>,
}

/// The state of a reached clause's stored evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceState {
    /// No discharge fact is stored for the clause.
    Missing,
    /// The stored fact was attested before the head commit.
    Stale,
    /// The stored fact was attested at or after the head commit.
    AttestedAfterChange,
    /// The evidence store holds facts for the set that could not be read.
    Unreadable,
}

impl EvidenceState {
    /// The wire spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Stale => "stale",
            Self::AttestedAfterChange => "attested_after_change",
            Self::Unreadable => "unreadable",
        }
    }
}

/// One clause the change reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReachedClause {
    /// The clause set key, `authority/id@version`.
    pub set: String,
    /// The clause id in that set.
    pub clause: String,
    /// The reached records that map it, in id order.
    pub mapped_by: Vec<String>,
    /// The state of its stored evidence.
    pub evidence: EvidenceState,
    /// The stored fact, when one was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fact: Option<FactSummary>,
    /// Why the store could not be read, for [`EvidenceState::Unreadable`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What the stored fact says, without its rationale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FactSummary {
    /// `direct` or `disposition`.
    pub kind: String,
    /// The attestation's `attestedAt`.
    pub attested_at: String,
    /// The attestation's `expiresAt`.
    pub expires_at: String,
    /// The evidence references of a direct fact; empty for a disposition.
    pub evidence_refs: Vec<String>,
}

/// Why a run produced no report.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ImpactError {
    /// A revision does not resolve to a commit.
    #[error("revision {0} does not resolve to a commit")]
    UnknownRevision(String),
    /// The scope is absolute or climbs out of the checkout.
    #[error("scope {0} must be a relative path inside the checkout")]
    BadScope(String),
    /// Git could not list or read the files of a revision.
    #[error("git could not read {0}")]
    Git(String),
}

impl ImpactError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownRevision(_) => "impact.unknown_revision",
            Self::BadScope(_) => "impact.bad_scope",
            Self::Git(_) => "impact.git_failed",
        }
    }
}

/// One record as read from a revision.
#[derive(Debug, Clone, Default)]
struct Record {
    id: String,
    kind: String,
    title: String,
    path: String,
    /// The record ids its `relationships` targets name.
    cites: BTreeSet<String>,
    /// `(set, clause)` rows of its `## Mappings` table.
    mappings: BTreeSet<(String, String)>,
}

/// Compare two revisions and list the records, clauses and evidence the
/// change reaches.
///
/// # Errors
///
/// [`ImpactError::UnknownRevision`] when either revision does not resolve,
/// [`ImpactError::BadScope`] for an absolute or escaping scope, and
/// [`ImpactError::Git`] when git cannot list or read a revision's files.
#[implements("FR-260")]
pub fn compute(request: &Request<'_>) -> Result<Report, ImpactError> {
    let scope = checked_scope(request.scope)?;
    let base = resolve(request.repo, request.base)?;
    let head = resolve(request.repo, request.head)?;
    let changed_at = commit_time(request.repo, &head)?;
    let changed = changed_files(request.repo, &base, &head)?;

    let head_records = records_at(request.repo, &head, &scope)?;
    let base_records = records_at(request.repo, &base, &scope)?;
    let by_id = index_by_id(&head_records);
    let base_by_path = index_by_path(&base_records);
    let head_by_path = index_by_path(&head_records);

    let mut walk = Walk::default();
    let in_scope = |path: &str| Path::new(path).starts_with(&scope);
    for path in changed.iter().filter(|path| in_scope(path)) {
        walk.seed_changed(
            base_by_path.get(path.as_str()).copied(),
            head_by_path.get(path.as_str()).copied(),
        );
    }
    let outside = changed
        .iter()
        .filter(|path| !in_scope(path))
        .collect::<Vec<_>>();
    for (id, files) in names_in_files(request.repo, &base, &head, &outside, &by_id)? {
        if let Some(record) = by_id.get(id.as_str()) {
            walk.reach(
                record,
                Reason::NamedInChangedFile,
                files.into_iter().collect(),
            );
        }
    }
    walk.follow_citers(&citers_index(&head_records));
    let Walk {
        reached, mappings, ..
    } = walk;

    let clauses = clauses_for(request.repo, &mappings, &changed_at);
    Ok(Report {
        schema: SCHEMA,
        repository: request.repository.map(str::to_owned),
        base,
        head,
        changed_at,
        records: reached.into_values().collect(),
        clauses,
    })
}

/// The records reached so far, their mapping rows and the records still to
/// walk from.
#[derive(Default)]
struct Walk {
    reached: BTreeMap<String, ReachedRecord>,
    mappings: BTreeMap<String, BTreeSet<(String, String)>>,
    queue: VecDeque<String>,
}

impl Walk {
    /// A record file under the scope that differs between the revisions.
    fn seed_changed(&mut self, before: Option<&Record>, after: Option<&Record>) {
        let (reason, shown) = match (before, after) {
            (None, None) => return,
            (None, Some(after)) => (Reason::Created, after),
            (Some(before), None) => (Reason::Removed, before),
            (Some(_), Some(after)) => (Reason::Changed, after),
        };
        let rows = self.mappings.entry(shown.id.clone()).or_default();
        for record in [before, after].into_iter().flatten() {
            rows.extend(record.mappings.iter().cloned());
        }
        if !self.reached.contains_key(&shown.id) {
            self.reached
                .insert(shown.id.clone(), reached_record(shown, reason, Vec::new()));
            self.queue.push_back(shown.id.clone());
        }
    }

    /// Reach `record` for `reason`, unless it is already reached.
    fn reach(&mut self, record: &Record, reason: Reason, via: Vec<String>) {
        if self.reached.contains_key(&record.id) {
            return;
        }
        self.mappings
            .entry(record.id.clone())
            .or_default()
            .extend(record.mappings.iter().cloned());
        self.reached
            .insert(record.id.clone(), reached_record(record, reason, via));
        self.queue.push_back(record.id.clone());
    }

    /// Reach every record that cites a reached one, until none is new.
    fn follow_citers(&mut self, citers: &BTreeMap<&str, Vec<&Record>>) {
        while let Some(id) = self.queue.pop_front() {
            for source in citers.get(id.as_str()).into_iter().flatten() {
                self.reach(source, Reason::Cites, vec![id.clone()]);
            }
        }
    }
}

/// For each known record id, the changed files outside the scope that name
/// it at either revision.
fn names_in_files(
    repo: &Path,
    base: &str,
    head: &str,
    outside: &[&String],
    by_id: &BTreeMap<&str, &Record>,
) -> Result<BTreeMap<String, BTreeSet<String>>, ImpactError> {
    let known: BTreeSet<&str> = by_id.keys().copied().collect();
    let objects = outside
        .iter()
        .flat_map(|path| [format!("{head}:{path}"), format!("{base}:{path}")])
        .collect::<Vec<_>>();
    let texts = read_texts(repo, &objects)?;
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (path, sides) in outside.iter().zip(texts.chunks(2)) {
        for text in sides.iter().flatten() {
            for id in named_ids(text, &known) {
                named.entry(id).or_default().insert((*path).clone());
            }
        }
    }
    Ok(named)
}

fn reached_record(record: &Record, reason: Reason, via: Vec<String>) -> ReachedRecord {
    ReachedRecord {
        id: record.id.clone(),
        record_type: record.kind.clone(),
        title: record.title.clone(),
        path: record.path.clone(),
        reason,
        via,
    }
}

fn index_by_id(records: &[Record]) -> BTreeMap<&str, &Record> {
    let mut index = BTreeMap::new();
    for record in records {
        index.entry(record.id.as_str()).or_insert(record);
    }
    index
}

fn index_by_path(records: &[Record]) -> BTreeMap<&str, &Record> {
    records
        .iter()
        .map(|record| (record.path.as_str(), record))
        .collect()
}

/// For each record id, the records that cite it, in path order.
fn citers_index(records: &[Record]) -> BTreeMap<&str, Vec<&Record>> {
    let mut index: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
    for record in records {
        for target in &record.cites {
            if target != &record.id {
                index.entry(target.as_str()).or_default().push(record);
            }
        }
    }
    index
}

fn clauses_for(
    repo: &Path,
    mappings: &BTreeMap<String, BTreeSet<(String, String)>>,
    changed_at: &str,
) -> Vec<ReachedClause> {
    let mut by_clause: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (record, rows) in mappings {
        for row in rows {
            by_clause
                .entry(row.clone())
                .or_default()
                .insert(record.clone());
        }
    }
    let source = DiskEvidence::new(repo);
    let mut facts: BTreeMap<String, Result<BTreeMap<String, DischargeFact>, String>> =
        BTreeMap::new();
    let change = instant_key(changed_at);
    by_clause
        .into_iter()
        .map(|((set, clause), mapped_by)| {
            let stored = facts
                .entry(set.clone())
                .or_insert_with(|| stored_facts(&source, &set));
            let (evidence, fact, detail) = match stored {
                Err(detail) => (EvidenceState::Unreadable, None, Some(detail.clone())),
                Ok(stored) => match stored.get(&clause) {
                    None => (EvidenceState::Missing, None, None),
                    Some(fact) => {
                        let summary = summary(fact);
                        let attested = instant_key(&summary.attested_at);
                        let state = match (attested, &change) {
                            (Some(attested), Some(change)) if &attested >= change => {
                                EvidenceState::AttestedAfterChange
                            }
                            _ => EvidenceState::Stale,
                        };
                        (state, Some(summary), None)
                    }
                },
            };
            ReachedClause {
                set,
                clause,
                mapped_by: mapped_by.into_iter().collect(),
                evidence,
                fact,
                detail,
            }
        })
        .collect()
}

fn stored_facts(
    source: &DiskEvidence,
    set: &str,
) -> Result<BTreeMap<String, DischargeFact>, String> {
    let Some(key) = parse_set_key(set) else {
        return Err(format!(
            "{set} is not an authority/id@version clause set key"
        ));
    };
    read_discharge_facts(source, &key, None)
        .map(|facts| {
            facts
                .into_iter()
                .map(|fact| (fact.clause_id().to_owned(), fact))
                .collect()
        })
        .map_err(|error| error.to_string())
}

/// A `YYYY-MM-DDTHH:MM:SS[.fff...]Z` instant as a key that compares by time:
/// the 19 date and time characters, then the fraction padded to nine digits.
/// Any other form is `None`.
#[must_use]
#[implements("FR-260")]
pub fn instant_key(value: &str) -> Option<(String, String)> {
    let bytes = value.as_bytes();
    let shape = bytes.len() >= 20
        && bytes
            .iter()
            .take(19)
            .enumerate()
            .all(|(index, byte)| match index {
                4 | 7 => *byte == b'-',
                10 => *byte == b'T',
                13 | 16 => *byte == b':',
                _ => byte.is_ascii_digit(),
            })
        && bytes.last() == Some(&b'Z');
    if !shape {
        return None;
    }
    let fraction = value.get(19..value.len() - 1)?;
    let digits = match fraction.strip_prefix('.') {
        Some(digits) if !digits.is_empty() && digits.len() <= 9 => digits,
        None if fraction.is_empty() => "",
        _ => return None,
    };
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((value.get(..19)?.to_owned(), format!("{digits:0<9}")))
}

/// `authority/id@version`, each part non-empty and free of `/` and `@`.
#[must_use]
#[implements("FR-260")]
pub fn parse_set_key(key: &str) -> Option<ClauseSetKey> {
    let (authority, rest) = key.split_once('/')?;
    let (id, version) = rest.split_once('@')?;
    let part = |text: &str| !text.is_empty() && !text.contains('/') && !text.contains('@');
    (part(authority) && part(id) && part(version)).then(|| ClauseSetKey {
        authority: authority.to_owned(),
        id: id.to_owned(),
        version: version.to_owned(),
    })
}

fn summary(fact: &DischargeFact) -> FactSummary {
    let attestation = fact.attestation();
    let evidence_refs = match fact {
        DischargeFact::Direct(direct) => direct.evidence_refs.clone(),
        DischargeFact::Disposition(_) => Vec::new(),
    };
    FactSummary {
        kind: fact.kind().as_str().to_owned(),
        attested_at: attestation.attested_at.clone(),
        expires_at: attestation.expires_at.clone(),
        evidence_refs,
    }
}

/// The ids in `known` that `text` names as whole tokens. A token is a run of
/// ASCII letters, digits, `_`, `-` and `.`, with trailing `.` and `-`
/// trimmed. A token that is not an id but ends in `-AC-<digits>` names the id
/// before that suffix, the acceptance criterion form trace tags use.
#[must_use]
#[implements("FR-260")]
pub fn named_ids(text: &str, known: &BTreeSet<&str>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let is_token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    for raw in text.split(|c: char| !is_token(c)) {
        let token = raw.trim_end_matches(['.', '-']);
        if token.is_empty() {
            continue;
        }
        if known.contains(token) {
            found.insert(token.to_owned());
        } else if let Some(stem) = criterion_stem(token)
            && known.contains(stem)
        {
            found.insert(stem.to_owned());
        }
    }
    found
}

fn criterion_stem(token: &str) -> Option<&str> {
    let (stem, number) = token.rsplit_once("-AC-")?;
    (!stem.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then_some(stem)
}

/// The `(set, clause)` rows of the first `## Mappings` table in a record's
/// body: a Markdown table under a heading named `Mappings`, with a column
/// headed `Set` and one headed `Clause`, compared without case. Backticks
/// around a cell are removed; rows with an empty cell are skipped.
#[must_use]
#[implements("FR-260")]
pub fn mapping_rows(body: &str) -> BTreeSet<(String, String)> {
    let mut rows = BTreeSet::new();
    let mut lines = body.lines().skip_while(|line| !is_mappings_heading(line));
    if lines.next().is_none() {
        return rows;
    }
    let table = lines
        .skip_while(|line| line.trim().is_empty())
        .take_while(|line| line.trim_start().starts_with('|'))
        .map(cells)
        .collect::<Vec<_>>();
    let Some(header) = table.first() else {
        return rows;
    };
    let column = |name: &str| {
        header
            .iter()
            .position(|cell| cell.eq_ignore_ascii_case(name))
    };
    let (Some(set), Some(clause)) = (column("set"), column("clause")) else {
        return rows;
    };
    for row in table.iter().skip(1) {
        if row
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| matches!(c, '-' | ':')))
        {
            continue;
        }
        if let (Some(set), Some(clause)) = (row.get(set), row.get(clause))
            && !set.is_empty()
            && !clause.is_empty()
        {
            rows.insert((set.clone(), clause.clone()));
        }
    }
    rows
}

fn is_mappings_heading(line: &str) -> bool {
    let trimmed = line.trim();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    (2..=6).contains(&hashes)
        && trimmed
            .get(hashes..)
            .is_some_and(|rest| rest.starts_with(' ') && rest.trim() == "Mappings")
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

/// The record ids a frontmatter `relationships` list targets: each entry's
/// `target` string, taking the part after the last `/` and before any `#`.
fn cited_ids(frontmatter: &Map<String, Value>) -> BTreeSet<String> {
    let Some(Value::Array(entries)) = frontmatter.get("relationships") else {
        return BTreeSet::new();
    };
    entries
        .iter()
        .filter_map(|entry| entry.get("target").and_then(Value::as_str))
        .filter_map(|target| {
            let target = target.split('#').next().unwrap_or(target);
            let id = target.rsplit('/').next().unwrap_or(target).trim();
            (!id.is_empty()).then(|| id.to_owned())
        })
        .collect()
}

/// Every Markdown record under `scope` at `commit`.
fn records_at(repo: &Path, commit: &str, scope: &str) -> Result<Vec<Record>, ImpactError> {
    let listing = quoin_store::trusted_git::read(
        repo,
        &["ls-tree", "-r", "-z", "--name-only", commit, "--", scope],
    )
    .ok_or_else(|| ImpactError::Git(format!("the files of {commit}")))?;
    let paths = listing
        .split(|byte| *byte == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
        })
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let objects = paths
        .iter()
        .map(|path| format!("{commit}:{path}"))
        .collect::<Vec<_>>();
    let texts = read_texts(repo, &objects)?;
    Ok(paths
        .into_iter()
        .zip(texts)
        .filter_map(|(path, text)| record_from(&path, text.as_deref()?))
        .collect())
}

fn record_from(path: &str, text: &str) -> Option<Record> {
    let frontmatter = quoin_events::record_frontmatter(text)?;
    let field = |key: &str| {
        frontmatter
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Some(Record {
        id: field("id"),
        kind: field("type"),
        title: field("title"),
        path: path.to_owned(),
        cites: cited_ids(&frontmatter),
        mappings: mapping_rows(body_of(text)),
    })
}

/// The text after the closing frontmatter line.
fn body_of(text: &str) -> &str {
    let mut offset = 0;
    let mut fences = 0;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end() == "---" {
            fences += 1;
            if fences == 2 {
                return text.get(offset..).unwrap_or_default();
            }
        }
    }
    ""
}

/// The UTF-8 text of each `<commit>:<path>` object, in order, through one
/// `git cat-file --batch`. A missing, non-UTF-8 or oversized object is `None`.
fn read_texts(repo: &Path, objects: &[String]) -> Result<Vec<Option<String>>, ImpactError> {
    if objects.is_empty() {
        return Ok(Vec::new());
    }
    let failed = || ImpactError::Git("objects through git cat-file".to_owned());
    let mut child = quoin_store::trusted_git::command(repo, &["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed())?;
    let mut input = String::new();
    for object in objects {
        input.push_str(object);
        input.push('\n');
    }
    let mut stdin = child.stdin.take().ok_or_else(failed)?;
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .ok_or_else(failed)?
        .read_to_end(&mut output)
        .map_err(|_| failed())?;
    let written = writer.join().map_err(|_| failed())?;
    let status = child.wait().map_err(|_| failed())?;
    if written.is_err() || !status.success() {
        return Err(failed());
    }
    parse_batch(&output, objects.len()).ok_or_else(failed)
}

fn parse_batch(output: &[u8], count: usize) -> Option<Vec<Option<String>>> {
    let mut texts = Vec::with_capacity(count);
    let mut rest = output;
    for _ in 0..count {
        let end = rest.iter().position(|byte| *byte == b'\n')?;
        let header = std::str::from_utf8(rest.get(..end)?).ok()?;
        rest = rest.get(end + 1..)?;
        if header.ends_with(" missing") || header.ends_with(" ambiguous") {
            texts.push(None);
            continue;
        }
        let mut parts = header.split(' ');
        let kind = parts.nth(1)?;
        let size = parts.next()?.parse::<usize>().ok()?;
        let content = rest.get(..size)?;
        rest = rest.get(size + 1..)?;
        let text = (kind == "blob" && size <= MAX_FILE_BYTES)
            .then(|| String::from_utf8(content.to_vec()).ok())
            .flatten();
        texts.push(text);
    }
    Some(texts)
}

fn changed_files(repo: &Path, base: &str, head: &str) -> Result<Vec<String>, ImpactError> {
    let output = quoin_store::trusted_git::read(
        repo,
        &["diff", "--no-renames", "--name-only", "-z", base, head],
    )
    .ok_or_else(|| ImpactError::Git(format!("the files changed between {base} and {head}")))?;
    let paths = output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    Ok(paths.into_iter().collect())
}

fn commit_time(repo: &Path, commit: &str) -> Result<String, ImpactError> {
    let failed = || ImpactError::Git(format!("the commit time of {commit}"));
    let output = quoin_store::trusted_git::read(repo, &["show", "-s", "--format=%ct", commit])
        .ok_or_else(failed)?;
    let seconds = String::from_utf8(output)
        .ok()
        .and_then(|text| text.trim().parse::<i64>().ok())
        .ok_or_else(failed)?;
    let instant = time::OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| failed())?;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        instant.year(),
        u8::from(instant.month()),
        instant.day(),
        instant.hour(),
        instant.minute(),
        instant.second()
    ))
}

fn checked_scope(scope: &str) -> Result<String, ImpactError> {
    let path = Path::new(scope);
    let escapes = path.components().any(|component| {
        !matches!(
            component,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    if scope.is_empty() || escapes {
        return Err(ImpactError::BadScope(scope.to_owned()));
    }
    Ok(scope.trim_end_matches('/').to_owned())
}

fn resolve(repo: &Path, revision: &str) -> Result<String, ImpactError> {
    let unknown = || ImpactError::UnknownRevision(revision.to_owned());
    if revision.starts_with('-') {
        return Err(unknown());
    }
    let spec = format!("{revision}^{{commit}}");
    let output = quoin_store::trusted_git::read(repo, &["rev-parse", "--verify", "--quiet", &spec])
        .ok_or_else(unknown)?;
    let id = String::from_utf8(output).map_err(|_| unknown())?;
    let id = id.trim();
    if id.len() == 40 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(unknown())
    }
}

/// The report as Markdown for a person: the reached records, then one row per
/// reached clause with its evidence state. Every interpolated value goes
/// through [`escape`].
#[must_use]
#[implements("FR-260")]
pub fn render_markdown(report: &Report) -> String {
    let mut out = String::new();
    let short = |id: &str| id.get(..12).unwrap_or(id).to_owned();
    let _ = writeln!(out, "# Change impact\n");
    let _ = writeln!(
        out,
        "Between `{}` and `{}`, committed {}. Clauses reached through record mappings; \
         a stale or missing row is evidence to run and attest again. This report decides \
         no compliance.\n",
        short(&report.base),
        short(&report.head),
        escape(&report.changed_at)
    );
    let _ = writeln!(out, "## Records reached\n");
    if report.records.is_empty() {
        let _ = writeln!(out, "No record is reached by this change.\n");
    } else {
        let _ = writeln!(out, "| Record | Type | Path | Reached because |");
        let _ = writeln!(out, "|---|---|---|---|");
        for record in &report.records {
            let because = match record.reason {
                Reason::Created => "created".to_owned(),
                Reason::Changed => "changed".to_owned(),
                Reason::Removed => "removed".to_owned(),
                Reason::NamedInChangedFile => format!("named in {}", record.via.join(", ")),
                Reason::Cites => format!("cites {}", record.via.join(", ")),
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                escape(&record.id),
                escape(&record.record_type),
                escape(&record.path),
                escape(&because)
            );
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "## Clauses reached\n");
    if report.clauses.is_empty() {
        let _ = writeln!(out, "No reached record maps a clause.");
        return out;
    }
    let _ = writeln!(
        out,
        "| Set | Clause | Evidence | Attested | Evidence to run again | Mapped by |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|");
    for clause in &report.clauses {
        let (attested, refs) = clause.fact.as_ref().map_or_else(
            || ("-".to_owned(), "-".to_owned()),
            |fact| {
                let refs = if fact.evidence_refs.is_empty() {
                    format!("{} decision", fact.kind)
                } else {
                    fact.evidence_refs.join(", ")
                };
                (fact.attested_at.clone(), refs)
            },
        );
        let evidence = match &clause.detail {
            Some(detail) => format!("{}: {detail}", clause.evidence.as_str()),
            None => clause.evidence.as_str().to_owned(),
        };
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            escape(&clause.set),
            escape(&clause.clause),
            escape(&evidence),
            escape(&attested),
            escape(&refs),
            escape(&clause.mapped_by.join(", "))
        );
    }
    out
}

/// One inline escape: control characters become spaces and Markdown
/// punctuation is backslash-escaped, so a value cannot split a row or start a
/// link, image, HTML or heading.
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

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use std::collections::BTreeSet;

    use ix_trace_rs::trace;

    use super::{mapping_rows, named_ids, parse_set_key};

    #[test]
    #[trace("FR-260-AC-3")]
    fn a_mappings_table_reads_set_and_clause_by_header() {
        let body = "# Control\n\n## Mappings\n\n| Clause | Set |\n|---|---|\n| `AC-2` | `example.invalid/std@1` |\n| X-1 | example.invalid/other@2 |\n\n## Effectiveness\n\n`effective`\n";
        let rows = mapping_rows(body);
        assert_eq!(
            rows,
            BTreeSet::from([
                ("example.invalid/other@2".to_owned(), "X-1".to_owned()),
                ("example.invalid/std@1".to_owned(), "AC-2".to_owned()),
            ])
        );
        assert!(mapping_rows("## Mappings\n\nprose only\n").is_empty());
        assert!(
            mapping_rows("## Other\n\n| Set | Clause |\n|---|---|\n| a/b@1 | C |\n").is_empty()
        );
    }

    #[test]
    #[trace("FR-260-AC-2")]
    fn ids_are_named_as_whole_tokens_or_as_criteria() {
        let known = BTreeSet::from(["FR-001", "FR-01", "CTL-7"]);
        let text = "#[trace(\"FR-001-AC-2\")]\n// see CTL-7. and FR-0011, xFR-01\n";
        assert_eq!(
            named_ids(text, &known),
            BTreeSet::from(["CTL-7".to_owned(), "FR-001".to_owned()])
        );
    }

    #[test]
    #[trace("FR-260-AC-3")]
    fn a_set_key_has_three_non_empty_parts() {
        assert!(parse_set_key("example.invalid/std@1").is_some());
        assert!(
            super::instant_key("2026-12-01T12:00:00Z")
                < super::instant_key("2026-12-01T12:00:00.001Z")
        );
        assert!(super::instant_key("2026-12-01 12:00:00Z").is_none());
        assert!(super::instant_key("2026-12-01T12:00:00+00:00").is_none());
        for bad in ["std@1", "a/b/c@1", "a/@1", "a/b@", "/b@1", "a/b@1@2"] {
            assert!(parse_set_key(bad).is_none(), "{bad}");
        }
    }
}
