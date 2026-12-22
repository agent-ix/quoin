// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bounded Quire paths over named local or in-memory snapshots.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use quire_rs::corpus::walk::{RepoLoad, load_documents, load_repo};
use quire_rs::corpus::{CorpusMember, Spec};
use quire_rs::path_query::{PathQueryCorpus, PathQueryModules, query_paths};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{ModuleSelection, Notice, NoticeKind, ScopeRoot};

pub use quire_rs::path_query::{
    Address, Coverage, Direction, GapCode, JoinedEvidence, Occurrence, PathGap, PathHop,
    PathQueryError, PathQueryErrorCode, PathQueryReport, PathQueryRequest, PathWitness,
    PolicyIdentity, QueryLimits, QueryMember, ReportStatus, Truncation, UtcTime,
};

/// A named snapshot and, when available, its repository root.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotRoot {
    /// Identity, revision and source-declared coverage.
    pub snapshot: QueryMember,
    /// Local repository root. Omit only for unavailable sources.
    pub root: Option<PathBuf>,
}

/// A named snapshot supplied as repository-relative Markdown files.
#[derive(Debug, Clone)]
pub struct SnapshotDocuments {
    /// Identity, revision and source-declared coverage.
    pub snapshot: QueryMember,
    /// Selected files. Unavailable sources have no files.
    pub documents: Vec<(PathBuf, String)>,
}

/// Failure to assemble the named corpus.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// Invalid source identity, revision, coverage or root.
    #[error("invalid_snapshot: {0}")]
    InvalidSnapshot(String),
    /// Quire declined the configured module set.
    #[error("module_load: {0}")]
    Modules(#[from] crate::Error),
    /// A module loaded with missing definitions.
    #[error("module_load: {0}")]
    ModuleFailure(String),
    /// Quire declined the named member set.
    #[error("invalid_corpus: {0}")]
    InvalidCorpus(String),
    /// The path index refused the supplied corpus.
    #[error(transparent)]
    Paths(#[from] PathQueryError),
}

/// A uniquely identified source document's parsed frontmatter and location.
#[derive(Debug, Clone)]
pub struct Record {
    /// Repository-relative source file.
    pub path: PathBuf,
    /// Source snapshot revision.
    pub revision: String,
    /// Quire's parsed frontmatter fields.
    pub fields: Map<String, Value>,
}

impl Record {
    /// The object or artifact type Quire uses for path traversal.
    #[must_use]
    pub fn kind(&self) -> Option<&str> {
        self.fields
            .get("object")
            .or_else(|| self.fields.get("type"))
            .and_then(Value::as_str)
    }
}

type Relations = BTreeMap<Address, BTreeMap<String, BTreeSet<Address>>>;

/// An immutable corpus prepared once for repeated path queries.
pub struct Corpus {
    modules: PathQueryModules,
    index: Option<PathQueryCorpus>,
    members: Vec<QueryMember>,
    records: BTreeMap<Address, Option<Record>>,
    incoming: Relations,
    outgoing: Relations,
}

impl Corpus {
    /// Load explicitly named repository roots.
    ///
    /// # Errors
    /// Returns a typed error if the module set, member list or root is invalid.
    pub fn open(
        modules: &ModuleSelection,
        scope: &ScopeRoot,
        sources: Vec<SnapshotRoot>,
    ) -> Result<Self, LoadError> {
        let loaded = sources
            .into_iter()
            .map(|source| match (source.snapshot.coverage, source.root) {
                (Coverage::Unavailable, None) => Ok((source.snapshot, None)),
                (Coverage::Unavailable, Some(_)) | (_, None) => {
                    Err(LoadError::InvalidSnapshot(source.snapshot.repo))
                }
                (_, Some(root)) if root.is_dir() => {
                    Ok((source.snapshot, Some((load_repo(&root), root))))
                }
                (_, Some(root)) => Err(LoadError::InvalidSnapshot(format!(
                    "{}: {}",
                    source.snapshot.repo,
                    root.display()
                ))),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::load(modules, scope, loaded)
    }

    /// Load supplied immutable Markdown snapshots using Quire's parser.
    ///
    /// # Errors
    /// Returns a typed error for invalid module or snapshot inputs, or for
    /// document paths that are not repository-relative.
    pub fn from_documents(
        modules: &ModuleSelection,
        scope: &ScopeRoot,
        sources: Vec<SnapshotDocuments>,
    ) -> Result<Self, LoadError> {
        let loaded = sources
            .into_iter()
            .map(|source| {
                let mut paths = BTreeSet::new();
                if source.documents.iter().any(|(path, _)| {
                    path.as_os_str().is_empty()
                        || path
                            .components()
                            .any(|part| !matches!(part, Component::Normal(_)))
                        || !paths.insert(path)
                }) || (source.snapshot.coverage == Coverage::Unavailable
                    && !source.documents.is_empty())
                {
                    return Err(LoadError::InvalidSnapshot(source.snapshot.repo));
                }
                let load = (source.snapshot.coverage != Coverage::Unavailable)
                    .then(|| (load_documents(source.documents), PathBuf::new()));
                Ok((source.snapshot, load))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::load(modules, scope, loaded)
    }

    fn load(
        selection: &ModuleSelection,
        scope: &ScopeRoot,
        loaded: Vec<(QueryMember, Option<(RepoLoad, PathBuf)>)>,
    ) -> Result<Self, LoadError> {
        let mut notices: Vec<Notice> = Vec::new();
        let registry = selection.resolve(scope, &mut notices)?;
        if let Some(notice) = notices
            .iter()
            .find(|notice| notice.kind == NoticeKind::ModuleFailure)
        {
            return Err(LoadError::ModuleFailure(notice.message.clone()));
        }
        let modules = PathQueryModules::from_registry(&registry);
        let mut members = BTreeMap::new();
        let mut records = BTreeMap::new();
        let mut corpus = Vec::new();
        for (mut snapshot, load) in loaded {
            let Some(sample) = Address::new(&snapshot.repo, "identity") else {
                return Err(LoadError::InvalidSnapshot(snapshot.repo));
            };
            sample.repo().clone_into(&mut snapshot.repo);
            if snapshot.revision.trim().is_empty() || members.contains_key(&snapshot.repo) {
                return Err(LoadError::InvalidSnapshot(snapshot.repo));
            }
            if let Some((load, root)) = load {
                index_records(&snapshot, &load, &root, &mut records);
                corpus.push(CorpusMember {
                    identity: Some(snapshot.repo.clone()),
                    load,
                });
            }
            members.insert(snapshot.repo.clone(), snapshot);
        }
        if members.is_empty() {
            return Err(LoadError::InvalidSnapshot(
                "no members specified".to_owned(),
            ));
        }
        let members: Vec<_> = members.into_values().collect();
        let mut incoming = Relations::new();
        let mut outgoing = Relations::new();
        let index = if corpus.is_empty() {
            None
        } else {
            let spec = Spec::from_members(corpus)
                .map_err(|error| LoadError::InvalidCorpus(error.to_string()))?;
            for edge in spec.edges() {
                let endpoints = edge
                    .source_repo
                    .as_deref()
                    .and_then(|repo| Address::new(repo, &edge.source))
                    .zip(
                        edge.target_repo
                            .as_deref()
                            .and_then(|repo| Address::new(repo, &edge.target)),
                    );
                if let Some((from, to)) = endpoints
                    && records.get(&from).is_some_and(Option::is_some)
                    && records.get(&to).is_some_and(Option::is_some)
                {
                    incoming
                        .entry(to.clone())
                        .or_default()
                        .entry(edge.edge_type.clone())
                        .or_default()
                        .insert(from.clone());
                    outgoing
                        .entry(from)
                        .or_default()
                        .entry(edge.edge_type.clone())
                        .or_default()
                        .insert(to);
                }
            }
            Some(PathQueryCorpus::from_spec(&spec, &registry, &members)?)
        };
        Ok(Self {
            modules,
            index,
            members,
            records,
            incoming,
            outgoing,
        })
    }

    /// The named snapshot premises initially supplied by the caller.
    #[must_use]
    pub fn members(&self) -> &[QueryMember] {
        &self.members
    }

    /// The record at an available, unique qualified address.
    #[must_use]
    pub fn record(&self, address: &Address) -> Option<&Record> {
        self.records.get(address).and_then(Option::as_ref)
    }

    /// Sources of a resolved corpus relation whose endpoints are unique.
    ///
    /// This projects the ordinary corpus graph for declaration context.
    /// Use a typed path query for occurrence witnesses and policy traversal.
    pub fn related_sources(&self, target: &Address, verb: &str) -> impl Iterator<Item = &Address> {
        self.incoming
            .get(target)
            .and_then(|edges| edges.get(verb))
            .into_iter()
            .flatten()
    }

    /// Targets of a resolved corpus relation whose endpoints are unique.
    ///
    /// Use a typed path query for occurrence witnesses and policy traversal.
    pub fn related_targets(&self, source: &Address, verb: &str) -> impl Iterator<Item = &Address> {
        self.outgoing
            .get(source)
            .and_then(|edges| edges.get(verb))
            .into_iter()
            .flatten()
    }

    /// Execute a native Quire path request over this prepared corpus.
    ///
    /// # Errors
    /// Returns the native Quire request, policy or source mismatch error.
    pub fn query(&self, request: &PathQueryRequest) -> Result<PathQueryReport, PathQueryError> {
        query_paths(self.index.as_ref(), &self.modules, request)
    }

    /// Execute a typed sequence against all of this corpus's members.
    ///
    /// # Errors
    /// Returns the native Quire request or policy error.
    pub fn search(&self, search: &Search<'_>) -> Result<PathQueryReport, PathQueryError> {
        let wire = json!({
            "schema": "quire.path-query/v1",
            "policy": search.policy,
            "members": self.members,
            "scope": search.scope,
            "as_of": search.as_of,
            "seeds": search.seeds,
            "steps": search.steps,
            "limits": search.limits,
        });
        self.query(&PathQueryRequest::from_json(wire.to_string().as_bytes())?)
    }
}

fn index_records(
    snapshot: &QueryMember,
    load: &RepoLoad,
    root: &Path,
    records: &mut BTreeMap<Address, Option<Record>>,
) {
    for document in &load.documents {
        let Some(address) = Address::new(&snapshot.repo, &document.id) else {
            continue;
        };
        let record = document.frontmatter().and_then(|fields| {
            let path = document.path.strip_prefix(root).ok()?;
            Some(Record {
                path: path.to_path_buf(),
                revision: snapshot.revision.clone(),
                fields: fields.clone(),
            })
        });
        records
            .entry(address)
            .and_modify(|value| *value = None)
            .or_insert(record);
    }
}

/// Typed inputs for an unfiltered structural traversal.
pub struct Search<'a> {
    /// Exact module policy.
    pub policy: &'a PolicyIdentity,
    /// Evidence binding scope.
    pub scope: &'a str,
    /// Point in time.
    pub as_of: &'a UtcTime,
    /// Qualified seeds.
    pub seeds: &'a [Address],
    /// Sequence of module steps.
    pub steps: &'a [Step],
    /// Bounds applied to this search by Quire.
    pub limits: QueryLimits,
}

/// One unfiltered traversal step over a module path family.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    /// Unique step name in the sequence.
    pub name: &'static str,
    /// Qualified module family.
    pub family: &'static str,
    /// Requested traversal direction.
    pub direction: Direction,
    /// Permitted starting node types.
    pub from_types: &'static [&'static str],
    /// Permitted reached node types.
    pub to_types: &'static [&'static str],
    /// Number of times to repeat the step.
    pub repeat: Repeat,
    #[serde(rename = "where")]
    filters: [(); 0],
}

impl Step {
    /// Construct an unfiltered step with the given ranges and orientation.
    #[must_use]
    pub const fn new(
        name: &'static str,
        family: &'static str,
        direction: Direction,
        from_types: &'static [&'static str],
        to_types: &'static [&'static str],
        repeat: Repeat,
    ) -> Self {
        Self {
            name,
            family,
            direction,
            from_types,
            to_types,
            repeat,
            filters: [],
        }
    }

    /// Use the same declaration family in the opposite direction.
    #[must_use]
    pub const fn reversed(&self) -> Self {
        let direction = match self.direction {
            Direction::Forward => Direction::Reverse,
            Direction::Reverse => Direction::Forward,
        };
        Self::new(
            self.name,
            self.family,
            direction,
            self.to_types,
            self.from_types,
            self.repeat,
        )
    }
}

/// Inclusive repetition bounds for a step.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Repeat {
    /// Minimum number of occurrences.
    pub min: usize,
    /// Maximum number of occurrences.
    pub max: usize,
}
