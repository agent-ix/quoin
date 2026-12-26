// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-272 source impact and explicit joins to written Quire artifacts.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_quire::contract_impact::{
    ChangedSymbol, DeclaredIds, DeclaredRow, FileChange, ImpactFinding, ImpactInput, ImpactReport,
    LineRange, Mark, MarkKind, QuireSection, RevisionSide, SourceSnapshot, SymbolSite, TagRelation,
    TraceMarks, TraceModel, TraceScope, TraceabilityModel, analyze, opens_with_an_id,
    parse_document, parse_tables,
};
use quoin_quire::ids::ScopeRoot;
use serde::Serialize;
use serde_json::Value;

use super::git;
use super::inventory::{self, Gap, GapCode, Id};
use super::names::{Named, Names, held_by, qualify};
use super::{LocatedGap, Side, Site, changed, shared_tests};

const MAX_DOCUMENTS: usize = 4096;
const MAX_CODE_FILES: usize = 512;
const MAX_JOINS: usize = 64_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Requirement,
    Contract,
    Service,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(super) struct Hit {
    pub(super) kind: Kind,
    pub(super) id: String,
    pub(super) site: Site,
    pub(super) reason: String,
}

struct Artifact {
    id: String,
    kind: Kind,
    path: String,
    criteria: BTreeSet<String>,
    links: BTreeSet<Link>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Link {
    verb: String,
    target: String,
}

enum Document {
    Artifact(Artifact),
    NotAnalysed {
        kind: String,
        id: Option<String>,
        /// The targets that the record says it verifies.
        verifies: BTreeSet<String>,
    },
    Other,
}

#[derive(Default)]
pub(super) struct Catalog {
    artifacts: BTreeMap<String, Artifact>,
    owners: BTreeMap<String, String>,
    pub(super) path_ids: BTreeMap<String, String>,
    pub(super) not_analysed: BTreeMap<String, String>,
    /// The path and id of each analysed record whose id another one repeats.
    pub(super) repeated: BTreeMap<String, String>,
    /// Each id of a typed record, of any type, with the files that hold it.
    pub(super) records: BTreeMap<String, BTreeSet<String>>,
    /// Each id that a typed record declares, such as that of a criterion, with the
    /// files that declare it.
    pub(super) declared: BTreeMap<String, BTreeSet<String>>,
    /// The test cases declared by matrix rows.
    pub(super) test_cases: BTreeMap<String, BTreeSet<String>>,
    pub(super) case_rows: Vec<DeclaredRow>,
    pub(super) verification_rows: Vec<DeclaredRow>,
    /// The targets that each standalone test case says it verifies, by path.
    pub(super) verifies: BTreeMap<String, BTreeSet<String>>,
    /// The text of each document that was read.
    texts: BTreeMap<String, String>,
    /// Markdown under `spec/` without a type, which is no record.
    pub(super) untyped: BTreeSet<String>,
    pub(super) gaps: Vec<Gap>,
}

#[derive(Default)]
pub(super) struct Seeds {
    pub(super) base: BTreeMap<String, BTreeSet<String>>,
    pub(super) head: BTreeMap<String, BTreeSet<String>>,
    pub(super) gaps: Vec<LocatedGap>,
}

pub(super) type NativeLinks = BTreeMap<Id, BTreeSet<String>>;

#[implements("FR-272-AC-3")]
pub(super) fn catalog(repo: &Path, tree: &git::Tree) -> Catalog {
    let Ok(entries) = &tree.entries else {
        return Catalog::default();
    };
    let mut catalog = Catalog::default();
    let mut budget = git::MAX_INPUT_BYTES;
    let mut ambiguous = BTreeSet::new();
    for (index, (path, entry)) in entries
        .iter()
        .filter(|(path, _)| spec_path(path))
        .enumerate()
    {
        if index >= MAX_DOCUMENTS || budget == 0 {
            catalog.gaps.push(inventory::gap(
                GapCode::InputLimit,
                path,
                "written corpus limit",
            ));
            break;
        }
        let text = match git::blob(repo, entry, &mut budget) {
            Ok(text) => text,
            Err(error) => {
                catalog.gaps.push(inventory::gap(
                    GapCode::WrittenUnavailable,
                    path,
                    error.to_string(),
                ));
                continue;
            }
        };
        let read = artifact(path, &text);
        catalog.texts.insert(path.clone(), text);
        let artifact = match read {
            Ok(Document::Artifact(artifact)) => artifact,
            Ok(Document::NotAnalysed { kind, id, verifies }) => {
                if let Some(id) = id {
                    catalog.records.entry(id).or_default().insert(path.clone());
                }
                if matches!(kind.as_str(), "TC" | "IT") {
                    catalog.verifies.insert(path.clone(), verifies);
                }
                catalog.not_analysed.insert(path.clone(), kind);
                continue;
            }
            Ok(Document::Other) => {
                catalog.untyped.insert(path.clone());
                continue;
            }
            Err(error) => {
                catalog
                    .gaps
                    .push(inventory::gap(GapCode::WrittenUnavailable, path, error));
                continue;
            }
        };
        let files = catalog.records.entry(artifact.id.clone()).or_default();
        files.insert(path.clone());
        for criterion in &artifact.criteria {
            let files = catalog.declared.entry(criterion.clone()).or_default();
            files.insert(path.clone());
        }
        if let Some(first) = catalog.artifacts.get(&artifact.id) {
            ambiguous.insert(artifact.id.clone());
            catalog.gaps.push(inventory::gap(
                GapCode::WrittenUnavailable,
                path,
                format!("duplicate artifact {}, also in {}", artifact.id, first.path),
            ));
            catalog.repeated.extend([
                (first.path.clone(), artifact.id.clone()),
                (path.clone(), artifact.id),
            ]);
        } else {
            catalog.artifacts.insert(artifact.id.clone(), artifact);
        }
    }
    catalog.artifacts.retain(|id, _| !ambiguous.contains(id));
    let mut ambiguous_ids = BTreeSet::new();
    for (id, artifact) in &catalog.artifacts {
        catalog.path_ids.insert(artifact.path.clone(), id.clone());
        if artifact.kind == Kind::Requirement {
            for item in std::iter::once(id).chain(&artifact.criteria) {
                if catalog.owners.insert(item.clone(), id.clone()).is_some() {
                    ambiguous_ids.insert(item.clone());
                }
            }
        }
    }
    for id in ambiguous_ids {
        catalog.owners.remove(&id);
        catalog.gaps.push(inventory::gap(
            GapCode::WrittenUnavailable,
            "",
            format!("duplicate requirement or criterion {id}"),
        ));
    }
    catalog
}

impl Catalog {
    /// Add what Quire says that the documents of this revision declare.
    #[implements("FR-272-AC-16")]
    fn declare(&mut self, ids: DeclaredIds) {
        let is_record = |path: &String| {
            self.path_ids.contains_key(path)
                || self.not_analysed.contains_key(path)
                || self.repeated.contains_key(path)
        };
        for (id, files) in ids.documents {
            let files: BTreeSet<_> = files.into_iter().filter(is_record).collect();
            if !files.is_empty() {
                self.declared.entry(id).or_default().extend(files);
            }
        }
        self.test_cases = ids.test_cases;
        self.case_rows = ids.case_rows;
        self.verification_rows = ids.verification_rows;
    }
}

/// The model of the active modules, with the ids that it declares on both sides
/// added to the catalogs. Quoin follows links without a model too, by the ids of
/// criteria tables.
#[implements("FR-272-AC-13", "FR-272-AC-16")]
pub(super) fn declare_ids(
    repo: &Path,
    sides: [(Side, &str, &mut Catalog); 2],
    gaps: &mut Vec<LocatedGap>,
) -> Result<TraceModel, String> {
    let model = module_model(repo)?;
    for (side, revision, catalog) in sides {
        let texts = std::mem::take(&mut catalog.texts);
        let documents = texts
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()));
        match model.declared_ids(documents) {
            Ok(ids) => catalog.declare(ids),
            Err(error) => gaps.push(LocatedGap::new(
                side,
                revision,
                inventory::gap(
                    GapCode::TraceIncomplete,
                    "spec",
                    format!("the ids that the records declare are unknown: {error}"),
                ),
            )),
        }
    }
    Ok(model)
}

pub(super) fn spec_path(path: &str) -> bool {
    path.starts_with("spec/") && Path::new(path).extension().is_some_and(|ext| ext == "md")
}

#[implements("FR-272-AC-3", "FR-272-AC-4", "FR-272-AC-6")]
fn artifact(path: &str, text: &str) -> Result<Document, &'static str> {
    let parsed = parse_document(text);
    let Some(frontmatter) = parsed.frontmatter else {
        return if text.trim_start_matches('\u{feff}').starts_with("---") {
            Err("unparseable artifact frontmatter")
        } else {
            Ok(Document::Other)
        };
    };
    let Some(declared) = frontmatter.get("type").filter(|value| !value.is_null()) else {
        return Ok(Document::Other);
    };
    let not_analysed = |kind: String| Document::NotAnalysed {
        kind,
        id: frontmatter
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        verifies: verified_targets(&frontmatter),
    };
    let Some(kind) = declared.as_str() else {
        return Ok(not_analysed(declared.to_string()));
    };
    let kind = match kind {
        "FR" | "NFR" | "StR" | "US" => Kind::Requirement,
        "api_endpoint" | "interface" | "contract" | "external_contract" | "api_contract"
        | "data_schema" => Kind::Contract,
        "service" => Kind::Service,
        "part"
            if frontmatter
                .get("tags")
                .and_then(Value::as_array)
                .is_some_and(|tags| tags.iter().any(|tag| tag.as_str() == Some("service"))) =>
        {
            Kind::Service
        }
        "component" if frontmatter.get("object").and_then(Value::as_str) == Some("service") => {
            Kind::Service
        }
        _ => return Ok(not_analysed(kind.to_owned())),
    };
    let id = frontmatter
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| valid_id(id))
        .ok_or("missing or invalid artifact identity")?
        .to_owned();
    let mut criteria = BTreeSet::new();
    if kind == Kind::Requirement {
        criterion_ids(&id, &parsed.sections, &mut criteria);
    }
    let mut links = BTreeSet::new();
    if let Some(relations) = frontmatter.get("relationships") {
        let relations = relations
            .as_array()
            .ok_or("relationships must be an array")?;
        for relation in relations {
            let target = relation
                .get("target")
                .and_then(Value::as_str)
                .ok_or("relationship is missing a target")?;
            let verb = match relation.get("type") {
                None => "references",
                Some(verb) => verb.as_str().ok_or("relationship type must be a string")?,
            };
            links.insert(link(verb, target)?);
        }
    }
    if kind != Kind::Requirement {
        relationship_rows(&parsed.sections, &mut links)?;
    }
    Ok(Document::Artifact(Artifact {
        id,
        kind,
        path: path.to_owned(),
        criteria,
        links,
    }))
}

/// The relationships by which a test case says what it verifies.
const VERIFIES: [&str; 3] = [
    "verifies",
    "verifies_implementation",
    "verifies_effectiveness",
];

#[implements("FR-272-AC-16")]
fn verified_targets(frontmatter: &serde_json::Map<String, Value>) -> BTreeSet<String> {
    let relations = frontmatter.get("relationships").and_then(Value::as_array);
    relations
        .into_iter()
        .flatten()
        .filter(|relation| {
            let verb = relation.get("type").and_then(Value::as_str);
            verb.is_some_and(|verb| VERIFIES.contains(&verb))
        })
        .filter_map(|relation| relation.get("target").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn link(verb: &str, target: &str) -> Result<Link, &'static str> {
    if !valid_id(verb) || !(valid_id(target) || target.starts_with("ix://")) {
        return Err("unsupported relationship verb or target address");
    }
    Ok(Link {
        verb: verb.to_owned(),
        target: target.to_owned(),
    })
}

#[implements("FR-272-AC-3", "FR-272-AC-4")]
fn relationship_rows(
    sections: &[QuireSection],
    links: &mut BTreeSet<Link>,
) -> Result<(), &'static str> {
    for section in sections {
        if section.heading == "Relationships" {
            for table in parse_tables(&section.content) {
                let headers: Vec<_> = table
                    .headers
                    .iter()
                    .map(|cell| relationship_cell(cell))
                    .collect();
                if !matches!(
                    headers.as_slice(),
                    ["Name", "Verb", "Target", "Multiplicity"]
                        | [
                            "Name",
                            "Verb",
                            "Target",
                            "Multiplicity",
                            "Source Multiplicity"
                        ]
                ) {
                    return Err(
                        "expected Name, Verb, Target, Multiplicity and optional final Source Multiplicity",
                    );
                }
                for row in table.rows {
                    let [name, verb, target, multiplicity, source @ ..] = row.as_slice() else {
                        return Err("incomplete relationship table row");
                    };
                    if relationship_cell(name).is_empty() {
                        return Err("relationship row is missing Name");
                    }
                    if !valid_multiplicity(relationship_cell(multiplicity)) {
                        return Err("invalid relationship Multiplicity");
                    }
                    if let Some(source) = source.first().map(|cell| relationship_cell(cell))
                        && !source.is_empty()
                        && !valid_multiplicity(source)
                    {
                        return Err("invalid relationship Source Multiplicity");
                    }
                    links.insert(link(relationship_cell(verb), relationship_cell(target))?);
                }
            }
        }
        relationship_rows(&section.children, links)?;
    }
    Ok(())
}

fn relationship_cell(cell: &str) -> &str {
    let trimmed = cell.trim();
    trimmed
        .strip_prefix('`')
        .and_then(|body| body.strip_suffix('`'))
        .unwrap_or(trimmed)
        .trim()
}

/// FR-104 bounds use the FR-071 authored syntax and the located carrier's
/// nonnegative int32 range. The impact projection needs only admission.
fn valid_multiplicity(cell: &str) -> bool {
    let mut parts = cell.split_whitespace();
    let Some(bounds) = parts.next() else {
        return false;
    };
    let Some((lower, upper)) = multiplicity_bounds(bounds) else {
        return false;
    };
    if upper.is_some_and(|maximum| lower > maximum) {
        return false;
    }
    let collection = upper.is_none_or(|maximum| maximum > 1);
    parts.all(|flag| collection && matches!(flag, "ordered" | "unique"))
}

fn multiplicity_bounds(bounds: &str) -> Option<(i32, Option<i32>)> {
    let numeric = |text: &str| i32::try_from(text.parse::<u32>().ok()?).ok();
    if bounds == "*" {
        Some((0, None))
    } else if let Some((lower, upper)) = bounds.split_once("..") {
        let upper = if upper == "*" {
            None
        } else {
            Some(numeric(upper)?)
        };
        Some((numeric(lower)?, upper))
    } else {
        let value = numeric(bounds)?;
        Some((value, Some(value)))
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// The criteria of the artifact `owner`: the column `ID`, or, in a table with
/// other headings, the first column in which every cell is an id below `owner`.
#[implements("FR-272-AC-10")]
fn criterion_ids(owner: &str, sections: &[QuireSection], ids: &mut BTreeSet<String>) {
    let belongs = |cell: &String| {
        valid_id(cell)
            && cell
                .strip_prefix(owner)
                .is_some_and(|rest| rest.starts_with('-'))
    };
    for section in sections {
        if matches!(
            section.heading.as_str(),
            "Acceptance Criteria" | "Verification Criteria" | "Examples"
        ) {
            for table in parse_tables(&section.content) {
                let column = table
                    .headers
                    .iter()
                    .position(|header| header.eq_ignore_ascii_case("ID"))
                    .or_else(|| {
                        (0..table.headers.len()).find(|column| {
                            !table.rows.is_empty()
                                && table
                                    .rows
                                    .iter()
                                    .all(|row| row.get(*column).is_some_and(belongs))
                        })
                    });
                if let Some(column) = column {
                    ids.extend(
                        table
                            .rows
                            .iter()
                            .filter_map(|row| row.get(column))
                            .filter(|id| valid_id(id))
                            .cloned(),
                    );
                }
            }
        }
        criterion_ids(owner, &section.children, ids);
    }
}

pub(super) fn code_path(path: &str) -> bool {
    !path.starts_with("spec/")
        && [
            ".rs", ".ts", ".tsx", ".js", ".py", ".go", ".java", ".cs", ".sh", ".c", ".cc", ".cpp",
            ".cxx", ".h", ".hh", ".hpp", ".hxx",
        ]
        .iter()
        .any(|ext| path.ends_with(ext))
}

pub(super) struct Input<'a> {
    pub(super) repo: &'a Path,
    pub(super) base: &'a git::Tree,
    pub(super) head: &'a git::Tree,
    pub(super) base_catalog: &'a Catalog,
    pub(super) head_catalog: &'a Catalog,
    pub(super) base_names: &'a Names<'a>,
    pub(super) head_names: &'a Names<'a>,
    /// The model of the active modules, or why there is none.
    pub(super) model: &'a Result<TraceModel, String>,
}

#[implements("FR-272-AC-3", "FR-272-AC-4", "FR-272-AC-6")]
pub(super) fn seeds(input: &Input<'_>) -> Seeds {
    let mut seeds = Seeds::default();
    let (Ok(base), Ok(head)) = (&input.base.entries, &input.head.entries) else {
        return seeds;
    };
    let changed = changed::paths(base, head);
    for path in changed.iter().copied() {
        if !(path == "spec" || path.starts_with("spec/")) {
            continue;
        }
        for (catalog, entries, target, side, revision) in [
            (
                input.base_catalog,
                base,
                &mut seeds.base,
                Side::Base,
                &input.base.revision,
            ),
            (
                input.head_catalog,
                head,
                &mut seeds.head,
                Side::Head,
                &input.head.revision,
            ),
        ] {
            if let Some(id) = catalog.path_ids.get(path) {
                target
                    .entry(id.clone())
                    .or_default()
                    .insert(format!("written artifact changed: {path}"));
            }
            let unread = if let Some(kind) = catalog.not_analysed.get(path) {
                Some(format!("record type {kind} is not analysed"))
            } else {
                // A Markdown entry that is not a file already has a read gap.
                entries
                    .get(path)
                    .filter(|entry| !entry.is_regular() && !spec_path(path))
                    .map(|_| "symbolic link or submodule is not analysed".to_owned())
            };
            if let Some(detail) = unread {
                seeds.gaps.push(LocatedGap::new(
                    side,
                    revision,
                    inventory::gap(GapCode::RecordNotAnalysed, path, detail),
                ));
            }
        }
    }
    if changed.iter().any(|path| code_path(path)) {
        let touched = changed.into_iter().filter(|path| code_path(path));
        match input.model {
            Ok(model) => traced_code(input, model.traceability(), touched, &mut seeds),
            Err(error) => seeds.gaps.extend(touched.map(|path| {
                LocatedGap::comparison(inventory::gap(
                    GapCode::TraceIncomplete,
                    path,
                    error.clone(),
                ))
            })),
        }
    }
    seeds
}

fn traced_code<'a>(
    input: &Input<'_>,
    model: &TraceabilityModel,
    touched_paths: impl Iterator<Item = &'a String>,
    seeds: &mut Seeds,
) {
    let mut base = SourceSnapshot {
        revision: input.base.revision.clone(),
        files: BTreeMap::new(),
    };
    let mut head = SourceSnapshot {
        revision: input.head.revision.clone(),
        files: BTreeMap::new(),
    };
    let mut changes = Vec::new();
    let mut budget = git::MAX_INPUT_BYTES;
    let mut base_scope = TraceScope::new(&model.source_exclude);
    let mut head_scope = TraceScope::new(&model.source_exclude);
    for (index, path) in touched_paths.enumerate() {
        if index >= MAX_CODE_FILES || budget == 0 {
            seeds.gaps.push(LocatedGap::comparison(inventory::gap(
                GapCode::InputLimit,
                path,
                "traced code source limit",
            )));
            continue;
        }
        load_code(
            input,
            path,
            [(&mut base, &mut base_scope), (&mut head, &mut head_scope)],
            &mut changes,
            &mut budget,
            &mut seeds.gaps,
        );
    }
    let of_both = |ids: fn(&Catalog) -> Vec<String>| -> BTreeSet<String> {
        [input.base_catalog, input.head_catalog]
            .into_iter()
            .flat_map(ids)
            .collect()
    };
    let available_spec_ids = of_both(|catalog| catalog.owners.keys().cloned().collect());
    let known_ids = of_both(|catalog| {
        let ids = catalog.owners.keys().chain(catalog.declared.keys());
        ids.cloned().collect()
    });
    let report = analyze(ImpactInput {
        base: Some(&base),
        head: Some(&head),
        changes: &changes,
        traceability: model,
        available_spec_ids: &available_spec_ids,
        unavailable_spec_ids: &BTreeSet::new(),
        caller_search_depth: None,
    });
    let report = match report {
        Ok(report)
            if report.base_revision == base.revision && report.head_revision == head.revision =>
        {
            report
        }
        Ok(_) => {
            seeds.gaps.push(LocatedGap::comparison(inventory::gap(
                GapCode::TraceIncomplete,
                "",
                "Quire returned a different revision pair",
            )));
            return;
        }
        Err(error) => {
            seeds.gaps.push(LocatedGap::comparison(inventory::gap(
                GapCode::TraceIncomplete,
                "",
                error.to_string(),
            )));
            return;
        }
    };
    let sides = [
        (RevisionSide::Base, &base, &head),
        (RevisionSide::Head, &head, &base),
    ];
    let mut runs = shared_tests::Runs::new();
    if shared_tests::has_shared_code(&report) {
        for (side, snapshot, other) in sides {
            match shared_tests::revision_runs(
                side,
                snapshot,
                other,
                &changes,
                model,
                &available_spec_ids,
            ) {
                Ok(found) => runs.extend(found),
                Err(error) => seeds.gaps.push(trace_gap(
                    &report,
                    side,
                    "",
                    format!("shared test code users are unknown: {error}"),
                )),
            }
        }
    }
    let marks = sides
        .map(|(side, snapshot, _)| marks_of(&report, side, snapshot, model, &known_ids, &runs));
    let mut answered = Answered::default();
    seed_changed_symbols(input, &report, &marks, seeds, &mut answered);
    seed_shared_tests(input, &report, &runs, &marks, seeds, &mut answered);
    let mut is_outside = |side, path: &str| {
        let (entries, scope) = match side {
            RevisionSide::Base => (&input.base.entries, &mut base_scope),
            RevisionSide::Head => (&input.head.entries, &mut head_scope),
        };
        entries
            .as_ref()
            .is_ok_and(|entries| outside_trace_scope(input.repo, entries, scope, path).is_some())
    };
    for (side, path, why) in shared_tests::gaps(
        input.repo,
        &report,
        [(&base, input.base), (&head, input.head)],
        &runs,
        &mut is_outside,
    ) {
        seeds.gaps.push(trace_gap(&report, side, &path, why));
    }
    collect_trace_gaps(seeds, &report, &changes, &answered);
}

/// The ids of the marks that were followed or are a gap, by side and path.
#[derive(Default)]
struct Answered(BTreeMap<(RevisionSide, String), BTreeSet<String>>);

impl Answered {
    fn insert(&mut self, side: RevisionSide, path: &str, id: &str) {
        let marks = self.0.entry((side, path.to_owned())).or_default();
        marks.insert(id.to_owned());
    }

    /// Whether the finding is about such a mark. Quire knows only the ids of
    /// requirements and criteria, and it accepts one of either revision. It names
    /// the part of a mark that looks like an id to it: `FR-001` in
    /// `ix://example/shop/FR-001`, and `AC-1` in `interface_001-AC-1`.
    fn holds(&self, finding: &ImpactFinding) -> bool {
        let ImpactFinding::UnresolvedId {
            path,
            trace_id,
            side,
            ..
        } = finding
        else {
            return false;
        };
        let inside = |c: char| c.is_ascii_alphanumeric();
        let mut marks = self.0.get(&(*side, path.clone())).into_iter().flatten();
        marks.any(|mark| {
            mark.match_indices(trace_id.as_str()).any(|(at, part)| {
                let (before, rest) = mark.split_at(at);
                let after = rest.strip_prefix(part).unwrap_or_default();
                !before.ends_with(inside) && !after.starts_with(inside)
            })
        })
    }
}

/// Seed the records to which the marks on each changed symbol lead. A mark of either
/// kind that leads nowhere is a gap (FR-272-AC-14).
#[implements("FR-272-AC-3", "FR-272-AC-14")]
fn seed_changed_symbols(
    input: &Input<'_>,
    report: &ImpactReport,
    [base_marks, head_marks]: &[TraceMarks; 2],
    seeds: &mut Seeds,
    answered: &mut Answered,
) {
    for symbol in &report.changed_symbols {
        let marks = match symbol.side {
            RevisionSide::Base => base_marks,
            RevisionSide::Head => head_marks,
        };
        let at = format!("{}:{} {}", symbol.path, symbol.lines.start, symbol.name);
        let here = site(symbol);
        let mut found: BTreeMap<(MarkKind, &str), bool> = marks
            .of(&here)
            .map(|mark| ((mark.kind, mark.id), mark.binds))
            .collect();
        // What Quire's report itself binds.
        for id in &symbol.implemented_ids {
            found.insert((MarkKind::Implements, id), true);
        }
        for ((kind, id), binds) in found {
            answered.insert(symbol.side, &symbol.path, id);
            let place = Place {
                side: symbol.side,
                path: &symbol.path,
                at: &at,
                because: "",
            };
            seed_mark(input, report, &place, &Mark { kind, id, binds }, seeds);
        }
    }
}

/// Seed what the tests verify that run a changed fixture, suite or hook, on each
/// side that holds the changed code. The marks of a test are read once: not here when
/// the test itself changed, nor for a second piece of code that it runs.
#[implements("FR-272-AC-17")]
fn seed_shared_tests(
    input: &Input<'_>,
    report: &ImpactReport,
    runs: &shared_tests::Runs,
    [base_marks, head_marks]: &[TraceMarks; 2],
    seeds: &mut Seeds,
    answered: &mut Answered,
) {
    let changed: BTreeSet<_> = report
        .changed_symbols
        .iter()
        .map(|symbol| (symbol.side, site(symbol)))
        .collect();
    let mut read = BTreeSet::new();
    for ((side, code_path, code), tests) in runs {
        let side = *side;
        let marks = match side {
            RevisionSide::Base => base_marks,
            RevisionSide::Head => head_marks,
        };
        let because = format!(", and it runs the changed {code} of {code_path}");
        for (path, name) in tests {
            for (test, mark) in marks.of_test(path, name) {
                if changed.contains(&(side, test.clone()))
                    || !read.insert((side, test, mark.kind, mark.id))
                {
                    continue;
                }
                let line = test.2;
                answered.insert(side, path, mark.id);
                let place = Place {
                    side,
                    path,
                    at: &format!("{path}:{line} {name}"),
                    because: &because,
                };
                seed_mark(input, report, &place, &mark, seeds);
            }
        }
    }
}

/// Where a mark stands, for the reason or the gap that it gives.
struct Place<'a> {
    side: RevisionSide,
    path: &'a str,
    /// The path, line and name of the symbol.
    at: &'a str,
    /// Why the mark of an unchanged symbol counts, or nothing.
    because: &'a str,
}

/// Seed the records to which one mark leads, and report each part of it that leads
/// nowhere.
#[implements("FR-272-AC-14", "FR-272-AC-16")]
fn seed_mark(
    input: &Input<'_>,
    report: &ImpactReport,
    place: &Place<'_>,
    mark: &Mark<'_>,
    seeds: &mut Seeds,
) {
    let (target, names) = match place.side {
        RevisionSide::Base => (&mut seeds.base, input.base_names),
        RevisionSide::Head => (&mut seeds.head, input.head_names),
    };
    let Place { at, because, .. } = place;
    let id = mark.id;
    let (verb, holder) = match mark.kind {
        MarkKind::Implements => ("implements", "production code"),
        MarkKind::Verifies => ("verifies", "a test"),
    };
    let mut problems = Vec::new();
    if mark.binds {
        let lead = names.lead(id);
        for (record, through) in lead.records {
            let reasons = target.entry(record.to_owned()).or_default();
            let said = format!("{at} {verb} {id}");
            if through.is_empty() {
                reasons.insert(format!("{said}{because}"));
            }
            for verified in through {
                reasons.insert(format!("{said}, which verifies {verified}{because}"));
            }
        }
        let problem = |why| format!("unresolved trace id {id}: {at} {verb} it, {why}{because}");
        problems.extend(lead.problems.into_iter().map(problem));
    } else {
        problems.push(format!(
            "trace mark {id} binds nothing: {at} {verb} it, a mark of this kind binds on \
             {holder} only, and the changed files do not show this symbol to be that{because}"
        ));
    }
    seeds.gaps.extend(
        problems
            .into_iter()
            .map(|why| trace_gap(report, place.side, place.path, why)),
    );
}

fn site(symbol: &ChangedSymbol) -> SymbolSite {
    (symbol.path.clone(), symbol.name.clone(), symbol.lines.start)
}

/// The marks of one side, with the functions that Quire's report calls a test.
fn marks_of(
    report: &ImpactReport,
    side: RevisionSide,
    snapshot: &SourceSnapshot,
    model: &TraceabilityModel,
    spec_ids: &BTreeSet<String>,
    runs: &shared_tests::Runs,
) -> TraceMarks {
    let changed = report
        .changed_symbols
        .iter()
        .filter(|symbol| symbol.side == side && symbol.kind == "test_function")
        .map(|symbol| (symbol.path.clone(), symbol.name.clone()));
    let selected = report.selected_tests.iter();
    let tests = selected
        .map(|test| (test.path.clone(), test.name.clone()))
        .chain(
            runs.iter()
                .filter(|((revision, _, _), _)| *revision == side)
                .flat_map(|(_, tests)| tests.iter().cloned()),
        )
        .chain(changed)
        .collect();
    TraceMarks::read(snapshot, model, &tests, spec_ids)
}

#[implements("FR-272-AC-4")]
fn collect_trace_gaps(
    seeds: &mut Seeds,
    report: &ImpactReport,
    changes: &[FileChange],
    answered: &Answered,
) {
    for finding in &report.findings {
        if concerns_test_selection(finding) || answered.holds(finding) {
            continue;
        }
        let detail = quoin_core::protocol::canonical_json(finding)
            .unwrap_or_else(|_| format!("{finding:?}"));
        let locations = finding_locations(finding, report, changes);
        if locations.is_empty() {
            let path = match finding {
                ImpactFinding::UnlinkedSymbol { path, .. }
                | ImpactFinding::UnsupportedSource { path } => path.as_str(),
                _ => "",
            };
            seeds.gaps.push(LocatedGap::comparison(inventory::gap(
                GapCode::TraceIncomplete,
                path,
                detail,
            )));
        } else {
            seeds.gaps.extend(
                locations
                    .into_iter()
                    .map(|(side, path)| trace_gap(report, side, path, detail.as_str())),
            );
        }
    }
    for change in &report.unmapped_changes {
        seeds.gaps.push(trace_gap(
            report,
            change.side,
            &change.path,
            format!(
                "no traced symbol at lines {}–{}",
                change.lines.start, change.lines.end
            ),
        ));
    }
}

/// Whether the finding qualifies Quire's choice of tests to run, which this
/// report does not state.
fn concerns_test_selection(finding: &ImpactFinding) -> bool {
    matches!(
        finding,
        ImpactFinding::SharedTestCodeChanged { .. }
            | ImpactFinding::UnreadTestTag { .. }
            | ImpactFinding::UnreadTags {
                relation: TagRelation::Verifies,
                ..
            }
            | ImpactFinding::UnreadLanguageTags {
                relation: TagRelation::Verifies,
                ..
            }
    )
}

fn trace_gap(
    report: &ImpactReport,
    side: RevisionSide,
    path: &str,
    detail: impl Into<String>,
) -> LocatedGap {
    let (side, revision) = match side {
        RevisionSide::Base => (Side::Base, &report.base_revision),
        RevisionSide::Head => (Side::Head, &report.head_revision),
    };
    LocatedGap::new(
        side,
        revision,
        inventory::gap(GapCode::TraceIncomplete, path, detail),
    )
}

fn finding_locations<'a>(
    finding: &'a ImpactFinding,
    report: &'a ImpactReport,
    changes: &'a [FileChange],
) -> BTreeSet<(RevisionSide, &'a str)> {
    match finding {
        ImpactFinding::ExtractionUnavailable { path, side, .. }
        | ImpactFinding::UnresolvedId { path, side, .. }
        | ImpactFinding::UnavailableSpecification { path, side, .. }
        | ImpactFinding::NonBindingMarker { path, side, .. }
        | ImpactFinding::UnreadTags { path, side, .. }
        | ImpactFinding::SharedTestCodeChanged { path, side, .. } => {
            BTreeSet::from([(*side, path.as_str())])
        }
        ImpactFinding::LanguagesUnavailable { side, .. } => BTreeSet::from([(*side, "")]),
        ImpactFinding::UnreadLanguageTags { .. } => BTreeSet::from([(RevisionSide::Head, "")]),
        ImpactFinding::CallerSearchIncomplete { path, .. }
        | ImpactFinding::UnreadTestTag { path, .. } => {
            BTreeSet::from([(RevisionSide::Head, path.as_str())])
        }
        ImpactFinding::UnlinkedSymbol {
            path,
            symbol,
            changed_lines,
        } => report
            .changed_symbols
            .iter()
            .filter(|changed| {
                changed.path == *path
                    && changed.name == *symbol
                    && changed.lines.start <= changed_lines.end
                    && changed_lines.start <= changed.lines.end
            })
            .map(|changed| (changed.side, changed.path.as_str()))
            .collect(),
        ImpactFinding::TraceSearchUnavailable { trace_id, .. } => report
            .changed_symbols
            .iter()
            .filter(|symbol| symbol.implemented_ids.contains(trace_id))
            .map(|symbol| (symbol.side, symbol.path.as_str()))
            .collect(),
        ImpactFinding::UnsupportedSource { path } => changes
            .iter()
            .filter(|change| change.path == *path)
            .flat_map(|change| {
                [
                    change.base.map(|_| (RevisionSide::Base, path.as_str())),
                    change.head.map(|_| (RevisionSide::Head, path.as_str())),
                ]
            })
            .flatten()
            .collect(),
    }
}

/// The traceability model of the active modules, the one `quoin matrix` binds with.
#[implements("FR-272-AC-13")]
fn module_model(repo: &Path) -> Result<TraceModel, String> {
    let selection = crate::analysis_evidence::module_selection(&[])?;
    let scope = ScopeRoot::open(repo).map_err(|error| error.to_string())?;
    TraceModel::load(&selection, &scope).map_err(|error| error.to_string())
}

fn load_code(
    input: &Input<'_>,
    path: &str,
    sides: [(&mut SourceSnapshot, &mut TraceScope<'_>); 2],
    changes: &mut Vec<FileChange>,
    budget: &mut usize,
    gaps: &mut Vec<LocatedGap>,
) {
    let [(base, base_scope), (head, head_scope)] = sides;
    let (Ok(base_entries), Ok(head_entries)) = (&input.base.entries, &input.head.entries) else {
        return;
    };
    for (entries, files, scope, side, revision) in [
        (
            base_entries,
            &mut base.files,
            base_scope,
            Side::Base,
            &base.revision,
        ),
        (
            head_entries,
            &mut head.files,
            head_scope,
            Side::Head,
            &head.revision,
        ),
    ] {
        if let Some(entry) = entries.get(path) {
            if let Some(why) = outside_trace_scope(input.repo, entries, scope, path) {
                gaps.push(LocatedGap::new(
                    side,
                    revision,
                    inventory::gap(GapCode::TraceIncomplete, path, why),
                ));
                continue;
            }
            match git::blob(input.repo, entry, budget) {
                Ok(text) => {
                    files.insert(path.to_owned(), text);
                }
                Err(error) => {
                    gaps.push(LocatedGap::new(
                        side,
                        revision,
                        inventory::gap(GapCode::TraceIncomplete, path, error.to_string()),
                    ));
                    return;
                }
            }
        }
    }
    // A side that was not loaded takes no part in the comparison.
    let (in_base, in_head) = (base.files.contains_key(path), head.files.contains_key(path));
    if !(in_base || in_head) {
        return;
    }
    match git::diff(input.repo, &input.base.revision, &input.head.revision, path) {
        Ok(diff) => {
            let hunks = diff.lines().filter_map(|line| hunk(path, line));
            changes.extend(hunks.filter_map(|mut change| {
                change.base = change.base.filter(|_| in_base);
                change.head = change.head.filter(|_| in_head);
                (change.base.is_some() || change.head.is_some()).then_some(change)
            }));
        }
        Err(error) => gaps.push(LocatedGap::comparison(inventory::gap(
            GapCode::TraceIncomplete,
            path,
            error.to_string(),
        ))),
    }
}

/// Why the trace marks of `path` do not count in the revision of `entries`.
#[implements("FR-272-AC-13")]
fn outside_trace_scope(
    repo: &Path,
    entries: &git::Entries,
    scope: &mut TraceScope<'_>,
    path: &str,
) -> Option<String> {
    let mut budget = git::MAX_INPUT_BYTES;
    let declares_a_document = |root: &str| {
        let below = format!("{root}/");
        entries
            .range(below.clone()..)
            .take_while(|(file, _)| file.starts_with(&below))
            .filter(|(file, entry)| {
                entry.is_regular() && Path::new(file).extension().is_some_and(|ext| ext == "md")
            })
            .any(|(_, entry)| {
                git::blob(repo, entry, &mut budget).is_ok_and(|text| opens_with_an_id(&text))
            })
    };
    let mut ignore_budget = git::MAX_INPUT_BYTES;
    let ignore_file = |name: &str| {
        let Some(entry) = entries.get(name) else {
            return Ok(None);
        };
        if !entry.is_regular() {
            return Err(std::io::Error::other(format!(
                "{name} is not a regular file"
            )));
        }
        git::blob(repo, entry, &mut ignore_budget)
            .map(Some)
            .map_err(|error| std::io::Error::other(format!("{name}: {error}")))
    };
    match scope.outside(path, declares_a_document, ignore_file) {
        Ok(why) => why.map(|why| format!("not bound: {why}")),
        Err(error) => Some(format!("not bound: the trace scope is unknown: {error}")),
    }
}

fn hunk(path: &str, line: &str) -> Option<FileChange> {
    let mut parts = line.strip_prefix("@@ -")?.split_whitespace();
    let base = range(parts.next()?).ok()?;
    let head = range(parts.next()?.strip_prefix('+')?).ok()?;
    Some(FileChange {
        path: path.to_owned(),
        base,
        head,
    })
}

fn range(value: &str) -> Result<Option<LineRange>, ()> {
    let (start, length) = value.split_once(',').unwrap_or((value, "1"));
    let start = start.parse::<usize>().map_err(|_| ())?;
    let length = length.parse::<usize>().map_err(|_| ())?;
    if length == 0 {
        Ok(None)
    } else {
        Ok(Some(LineRange {
            start,
            end: start.checked_add(length - 1).ok_or(())?,
        }))
    }
}

pub(super) struct Join<'a> {
    pub(super) catalog: &'a Catalog,
    pub(super) names: &'a Names<'a>,
    pub(super) namespace: &'a str,
    pub(super) revision: &'a str,
    pub(super) side: Side,
}

type Edges<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a Link)>>;

#[implements("FR-272-AC-3", "FR-272-AC-4")]
pub(super) fn join(
    input: &Join<'_>,
    seeds: &BTreeMap<String, BTreeSet<String>>,
    hits: &mut BTreeSet<Hit>,
    native: &mut NativeLinks,
    gaps: &mut Vec<super::LocatedGap>,
) {
    let mut reach = BTreeMap::new();
    let mut pending = VecDeque::new();
    let mut local_gaps = input.catalog.gaps.clone();
    let (edges, native_edges, unresolved) = edges(input, &mut local_gaps);
    broken_own_links(input, &unresolved, &mut local_gaps);
    for (id, reasons) in seeds {
        if input.catalog.artifacts.contains_key(id) {
            reach.insert(id.as_str(), reasons.clone());
            pending.push_back(id.as_str());
        }
    }
    let mut steps = 0;
    while let Some(id) = pending.pop_front() {
        let Some(artifact) = input.catalog.artifacts.get(id) else {
            continue;
        };
        steps += 1;
        if steps > MAX_JOINS {
            local_gaps.push(inventory::gap(
                GapCode::InputLimit,
                "",
                "written impact walk limit",
            ));
            break;
        }
        for reason in reach.get(id).into_iter().flatten() {
            hits.insert(Hit {
                kind: artifact.kind,
                id: qualify(input.namespace, id),
                site: Site::at(input.side, input.revision, &artifact.path),
                reason: reason.clone(),
            });
        }
        for link in unresolved.get(id).into_iter().flatten() {
            local_gaps.push(unresolved_gap(&artifact.path, link));
        }
        let mut connected = false;
        for (other, relation) in edges.get(id).into_iter().flatten() {
            if let Some(target) = input.catalog.artifacts.get(*other)
                && (artifact.kind != Kind::Requirement || target.kind != Kind::Requirement)
            {
                connected = true;
                if !reach.contains_key(other) {
                    let reason = format!(
                        "linked to {} by {} {}",
                        qualify(input.namespace, id),
                        relation.verb,
                        relation.target
                    );
                    reach.insert(other, BTreeSet::from([reason]));
                    pending.push_back(other);
                }
            }
        }
        for (target, relation) in native_edges.get(id).into_iter().flatten() {
            connected = true;
            native.entry((*target).clone()).or_default().insert(format!(
                "linked to {} by {}",
                qualify(input.namespace, id),
                relation.verb
            ));
        }
        if !connected && artifact.kind == Kind::Requirement {
            local_gaps.push(inventory::gap(
                GapCode::UnlinkedRequirement,
                &artifact.path,
                qualify(input.namespace, id),
            ));
        }
    }
    gaps.extend(
        local_gaps
            .into_iter()
            .map(|gap| super::LocatedGap::new(input.side, input.revision, gap)),
    );
}

fn unresolved_gap(path: &str, unresolved: &UnresolvedLink<'_>) -> Gap {
    let UnresolvedLink { link, held_by, .. } = unresolved;
    let held_by = held_by.as_ref().map(|files| format!(", {files}"));
    inventory::gap(
        GapCode::WrittenLinkUnresolved,
        path,
        format!(
            "{} {}{}",
            link.verb,
            link.target,
            held_by.unwrap_or_default()
        ),
    )
}

/// A target in this repository's namespace that names nothing is a gap even
/// when no change reaches the record that declares it.
#[implements("FR-272-AC-12")]
fn broken_own_links(input: &Join<'_>, unresolved: &Unresolved<'_>, gaps: &mut Vec<Gap>) {
    for (id, links) in unresolved {
        let Some(artifact) = input.catalog.artifacts.get(*id) else {
            continue;
        };
        let own = links.iter().filter(|link| link.is_own);
        gaps.extend(own.map(|link| unresolved_gap(&artifact.path, link)));
    }
}

/// A link that leads to no record.
struct UnresolvedLink<'a> {
    link: &'a Link,
    /// Whether the target is in the namespace of this repository.
    is_own: bool,
    /// The files that hold the id, where there is more than one.
    held_by: Option<String>,
}

type NativeEdges<'a> = BTreeMap<&'a str, Vec<(&'a Id, &'a Link)>>;
type Unresolved<'a> = BTreeMap<&'a str, Vec<UnresolvedLink<'a>>>;

/// Read each link once, for the walk and for the gaps.
#[implements("FR-272-AC-12", "FR-272-AC-15")]
fn edges<'a>(
    input: &Join<'a>,
    gaps: &mut Vec<Gap>,
) -> (Edges<'a>, NativeEdges<'a>, Unresolved<'a>) {
    let mut edges: Edges<'_> = BTreeMap::new();
    let mut native_edges: NativeEdges<'_> = BTreeMap::new();
    let mut unresolved: Unresolved<'_> = BTreeMap::new();
    for (index, (id, relation)) in input
        .catalog
        .artifacts
        .iter()
        .flat_map(|(id, artifact)| {
            artifact
                .links
                .iter()
                .map(move |relation| (id.as_str(), relation))
        })
        .enumerate()
    {
        if index >= MAX_JOINS {
            gaps.push(inventory::gap(
                GapCode::InputLimit,
                "",
                "written relationship limit",
            ));
            break;
        }
        let (is_own, held_by) = match input.names.resolve(&relation.target) {
            Named::Record(target) => {
                edges.entry(id).or_default().push((target, relation));
                edges.entry(target).or_default().push((id, relation));
                continue;
            }
            Named::Contract(key) => {
                native_edges.entry(id).or_default().push((key, relation));
                continue;
            }
            Named::NotAnalysed(_) => continue,
            Named::Elsewhere => (false, None),
            Named::Repeated(files) => (true, Some(held_by(&files))),
            Named::Nothing => (true, None),
        };
        unresolved.entry(id).or_default().push(UnresolvedLink {
            link: relation,
            is_own,
            held_by,
        });
    }
    (edges, native_edges, unresolved)
}

/// Seed each record with a link to a changed contract of the FR-271 inventory.
pub(super) fn seed_native_links(
    catalog: &Catalog,
    names: &Names<'_>,
    side: Side,
    contracts: &BTreeSet<super::impact::Hit>,
    seeds: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let impacted: BTreeSet<_> = contracts
        .iter()
        .filter(|hit| hit.site.side == side)
        .map(|hit| &hit.id)
        .collect();
    for artifact in catalog.artifacts.values() {
        for relation in &artifact.links {
            if let Named::Contract(id) = names.resolve(&relation.target)
                && impacted.contains(id)
            {
                seeds
                    .entry(artifact.id.clone())
                    .or_default()
                    .insert(format!(
                        "linked by {} to changed native contract {}",
                        relation.verb, relation.target
                    ));
            }
        }
    }
}
