// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Bounded Quire paths over named local or in-memory snapshots.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, PathBuf};

use ix_trace_rs::implements;
use quire_rs::Registry;
use quire_rs::corpus::walk::{RepoLoad, load_documents, load_repo};
use quire_rs::corpus::{CorpusMember, Spec};
use quire_rs::path_query::{PathQueryCorpus, PathQueryModules, query_paths};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

mod age;
mod declarations;
mod declared;
mod evidence;
mod names;
mod outside;
mod unknown;
pub(crate) mod unread;

use self::declared::{Declared, Fault, Meeting};
use self::names::Names;
use self::outside::Outside;
use self::unknown::Unapplied;
use self::unread::Text;
pub(crate) use self::unread::may_hold_record;
use crate::{ModuleSelection, Notice, NoticeKind, ScopeRoot};

pub use self::age::{Dating, Observation, read_time};
pub use self::declarations::without_comments;
pub use self::evidence::ClauseNeed;
pub use self::unknown::{NotApplied, NotAppliedKind};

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
    /// The time for which the records count. Without it, no answer is complete.
    pub observation: Option<Observation>,
    /// Local repository root. Omit only for unavailable sources.
    pub root: Option<PathBuf>,
}

/// A named snapshot supplied as repository-relative Markdown files.
#[derive(Debug, Clone)]
pub struct SnapshotDocuments {
    /// Identity, revision and source-declared coverage.
    pub snapshot: QueryMember,
    /// The time for which the documents count.
    pub dating: Dating,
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

/// A named member, with its records if it is available.
struct Source {
    snapshot: QueryMember,
    dating: Dating,
    loaded: Option<Loaded>,
}

/// A loaded member, its root, and the files in it that were not read.
struct Loaded {
    load: RepoLoad,
    root: PathBuf,
    unread: BTreeSet<PathBuf>,
}

type Relations = BTreeMap<Address, BTreeMap<String, BTreeSet<Address>>>;

/// The records of the available members, before their relations are resolved.
#[derive(Default)]
struct Contents {
    records: BTreeMap<Address, Option<Record>>,
    /// The records of which another one has the address.
    doubled: Vec<(Address, Record)>,
    /// What the texts of the records show beside their fields.
    texts: BTreeMap<Address, Text>,
    /// The texts of the records whose sections a query reads.
    sources: BTreeMap<Address, String>,
    /// Files that were not read as records, by member.
    unread: BTreeMap<String, BTreeSet<PathBuf>>,
    /// The age of the records, by member.
    dating: BTreeMap<String, Dating>,
    corpus: Vec<CorpusMember>,
}

/// An immutable corpus prepared once for repeated path queries.
pub struct Corpus {
    modules: PathQueryModules,
    index: Option<PathQueryCorpus>,
    members: Vec<QueryMember>,
    records: BTreeMap<Address, Option<Record>>,
    texts: BTreeMap<Address, Text>,
    sources: BTreeMap<Address, String>,
    incoming: Relations,
    outgoing: Relations,
    /// Files that were not read as records, by member.
    unread: BTreeMap<String, BTreeSet<PathBuf>>,
    /// The age of the records, by available member.
    dating: BTreeMap<String, Dating>,
    outside: Outside,
    unapplied: Unapplied,
    /// Where a record departs from its type.
    faults: BTreeMap<Address, BTreeSet<Fault>>,
    /// What can hide a relation of a record that shares its address.
    doubled: Vec<PathGap>,
    /// The relation verb of each path family.
    verbs: BTreeMap<String, String>,
    /// What the clause sets ask records to show.
    needs: Vec<ClauseNeed>,
    /// What the records whose sections a query reads show.
    shown: evidence::Shown,
}

impl Corpus {
    /// Load explicitly named repository roots.
    ///
    /// A record file that cannot be read is no error: each query reports it as a
    /// gap of its member.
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
            .map(|source| {
                let loaded = match (source.snapshot.coverage, source.root) {
                    (Coverage::Unavailable, None) => None,
                    (Coverage::Unavailable, Some(_)) | (_, None) => {
                        return Err(LoadError::InvalidSnapshot(source.snapshot.repo));
                    }
                    (_, Some(root)) if root.is_dir() => {
                        let mut load = load_repo(&root);
                        unread::drop_linked_prose(&mut load);
                        let may_be_record = unread::may_be_record_below(&root);
                        let mut unread = unread::files(&load, &root, may_be_record);
                        unread.extend(unread::passed_over(&root, &load));
                        Some(Loaded { load, root, unread })
                    }
                    (_, Some(root)) => {
                        return Err(LoadError::InvalidSnapshot(format!(
                            "{}: {}",
                            source.snapshot.repo,
                            root.display()
                        )));
                    }
                };
                Ok(Source {
                    snapshot: source.snapshot,
                    dating: source.observation.into(),
                    loaded,
                })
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
                let loaded = (source.snapshot.coverage != Coverage::Unavailable).then(|| {
                    let suspects: BTreeSet<_> = source
                        .documents
                        .iter()
                        .filter(|(_, text)| unread::may_be_record(text))
                        .map(|(path, _)| path.clone())
                        .collect();
                    let load = load_documents(source.documents);
                    let root = PathBuf::new();
                    let unread = unread::files(&load, &root, |path| suspects.contains(path));
                    Loaded { load, root, unread }
                });
                Ok(Source {
                    snapshot: source.snapshot,
                    dating: source.dating,
                    loaded,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Self::load(modules, scope, loaded)
    }

    #[implements("FR-268-AC-24")]
    fn load(
        selection: &ModuleSelection,
        scope: &ScopeRoot,
        sources: Vec<Source>,
    ) -> Result<Self, LoadError> {
        let mut notices: Vec<Notice> = Vec::new();
        let registry = selection.resolve(scope, &mut notices)?;
        if let Some(notice) = notices
            .iter()
            .find(|notice| notice.kind == NoticeKind::ModuleFailure)
        {
            return Err(LoadError::ModuleFailure(notice.message.clone()));
        }
        let mut members = BTreeMap::new();
        let mut contents = Contents::default();
        for source in sources {
            let Source {
                mut snapshot,
                dating,
                loaded,
            } = source;
            let Some(sample) = Address::new(&snapshot.repo, "identity") else {
                return Err(LoadError::InvalidSnapshot(snapshot.repo));
            };
            sample.repo().clone_into(&mut snapshot.repo);
            if snapshot.revision.trim().is_empty() || members.contains_key(&snapshot.repo) {
                return Err(LoadError::InvalidSnapshot(snapshot.repo));
            }
            if let Some(observation) = dating.observation()
                && !observation.is_valid()
            {
                return Err(LoadError::InvalidSnapshot(format!(
                    "{}: the observation must end after it starts",
                    snapshot.repo
                )));
            }
            if let Some(loaded) = loaded {
                contents.add(&snapshot, loaded);
                contents.dating.insert(snapshot.repo.clone(), dating);
            }
            members.insert(snapshot.repo.clone(), snapshot);
        }
        if members.is_empty() {
            return Err(LoadError::InvalidSnapshot(
                "no members specified".to_owned(),
            ));
        }
        Self::resolve(&registry, members.into_values().collect(), contents)
    }

    /// Resolve the relations of the records and check each record against its
    /// type.
    fn resolve(
        registry: &Registry,
        members: Vec<QueryMember>,
        contents: Contents,
    ) -> Result<Self, LoadError> {
        let Contents {
            records,
            doubled,
            texts,
            sources,
            unread,
            dating,
            corpus,
        } = contents;
        let mut incoming = Relations::new();
        let mut outgoing = Relations::new();
        let mut resolved = unknown::Resolved::new();
        let index = if corpus.is_empty() {
            None
        } else {
            let spec = Spec::from_members(corpus)
                .map_err(|error| LoadError::InvalidCorpus(error.to_string()))?;
            for (from, verb, to, references) in resolved_edges(&spec, &records) {
                resolved.extend(
                    references
                        .iter()
                        .map(|reference| (from.clone(), verb.clone(), reference.clone())),
                );
                incoming
                    .entry(to.clone())
                    .or_default()
                    .entry(verb.clone())
                    .or_default()
                    .insert(from.clone());
                outgoing
                    .entry(from)
                    .or_default()
                    .entry(verb)
                    .or_default()
                    .insert(to);
            }
            let observed: Vec<_> = members
                .iter()
                .cloned()
                .map(|mut member| {
                    if unread.contains_key(&member.repo) {
                        member.coverage = member.coverage.max(Coverage::Partial);
                    }
                    member
                })
                .collect();
            Some(PathQueryCorpus::from_spec(&spec, registry, &observed)?)
        };
        let outside = Outside::read(&records, |repo| {
            members.iter().any(|member| member.repo == repo)
        });
        let families = path_families(registry);
        let (faults, doubled, unapplied) = {
            let declared = Declared::read(registry, &families);
            let names = Names::read(&records);
            let none = Text::default();
            let judge = |address: &Address, record: &Record| {
                let text = texts.get(address).unwrap_or(&none);
                declared.faults(address.repo(), record, text, &names)
            };
            let verbs = families
                .values()
                .filter_map(|family| family.get("verb")?.as_str())
                .collect();
            let loaded = unknown::Loaded {
                records: &records,
                texts: &texts,
                verbs: &verbs,
                declared: &declared,
                names: &names,
                resolved: &resolved,
            };
            (
                find_faults(&records, judge),
                doubled_gaps(&doubled, judge),
                Unapplied::read(&loaded, |repo| dating.contains_key(repo)),
            )
        };
        let needs = evidence::needs(registry);
        let shown = evidence::shown(registry, &records, &sources);
        Ok(Self {
            needs,
            shown,
            modules: PathQueryModules::from_registry(registry),
            index,
            members,
            records,
            texts,
            sources,
            incoming,
            outgoing,
            unread,
            dating,
            outside,
            unapplied,
            faults,
            doubled,
            verbs: families
                .into_iter()
                .filter_map(|(name, family)| Some((name, family.get("verb")?.as_str()?.to_owned())))
                .collect(),
        })
    }

    /// The named snapshot premises initially supplied by the caller.
    #[must_use]
    pub fn members(&self) -> &[QueryMember] {
        &self.members
    }

    /// The stated observation of each available member, by repository.
    #[must_use]
    pub fn observations(&self) -> BTreeMap<String, Observation> {
        self.dating
            .iter()
            .filter_map(|(repo, dating)| Some((repo.clone(), dating.observation()?.clone())))
            .collect()
    }

    /// Whether the records of every available member count at this time. If not,
    /// a declaration that was found can have been withdrawn since.
    #[must_use]
    #[implements("FR-268-AC-22", "FR-268-AC-23")]
    pub fn covers(&self, time: &UtcTime) -> bool {
        self.members
            .iter()
            .filter(|member| member.coverage != Coverage::Unavailable)
            .all(|member| {
                member.coverage != Coverage::Stale
                    && self
                        .dating
                        .get(&member.repo)
                        .is_some_and(|dating| dating.covers(time))
            })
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

    /// Whether a record declares a relation to a repository that is no member.
    #[must_use]
    pub fn names_outside(&self, source: &Address, verb: &str) -> bool {
        self.outside.repos(source, verb).next().is_some()
    }

    /// Whether a record departs from its type, or has relations that no query
    /// reads.
    #[must_use]
    pub fn is_faulty(&self, address: &Address) -> bool {
        self.faults.contains_key(address)
    }

    /// The records of the type `kind` that declare the relation `verb` to one of
    /// `targets`, over [`Self::related_sources`], and what a caller can miss there:
    /// a source of another type, each fault of a record that was found, and each
    /// that can hide the relation of another one.
    #[must_use]
    #[implements("FR-269-AC-10")]
    pub fn declared_sources(
        &self,
        kind: &str,
        verb: &str,
        targets: &BTreeSet<Address>,
    ) -> (BTreeSet<Address>, Vec<PathGap>) {
        if targets.is_empty() {
            return (BTreeSet::new(), Vec::new());
        }
        let is_kind = |address: &Address| self.is_one_of(address, &[kind]);
        let (sources, strangers): (BTreeSet<Address>, BTreeSet<Address>) = targets
            .iter()
            .flat_map(|target| self.related_sources(target, verb))
            .cloned()
            .partition(is_kind);
        let mut gaps: Vec<_> = strangers
            .iter()
            .filter_map(|address| Some((address, self.record(address)?)))
            .map(|(address, record)| {
                let reference = format!("{}: {verb}", record.path.display());
                gap(GapCode::TypeMismatch, address.repo(), reference)
            })
            .collect();
        for (address, faults) in &self.faults {
            let Some(record) = self.record(address) else {
                continue;
            };
            let meeting = Meeting {
                is_reached: sources.contains(address),
                followed: Vec::new(),
                searched: if is_kind(address) {
                    vec![verb]
                } else {
                    Vec::new()
                },
                is_search: true,
                is_asked: false,
            };
            gaps.extend(
                faults
                    .iter()
                    .filter(|fault| fault.counts(&meeting))
                    .map(|fault| fault.gap(address, record)),
            );
        }
        gaps.extend(self.doubled.iter().cloned());
        (sources, gaps)
    }

    /// The records of one object or artifact type.
    pub fn of_kind(&self, kind: &str) -> impl Iterator<Item = (&Address, &Record)> {
        self.records()
            .filter(move |(_, record)| record.kind() == Some(kind))
    }

    /// Every record with an address of its own.
    pub fn records(&self) -> impl Iterator<Item = (&Address, &Record)> {
        self.records
            .iter()
            .filter_map(|(address, record)| Some((address, record.as_ref()?)))
    }

    /// Execute a native Quire path request over this prepared corpus. Each file
    /// that was not read as a record is a gap of its member, and so are records
    /// that do not count at the time of the request.
    ///
    /// # Errors
    /// Returns the native Quire request, policy or source mismatch error.
    #[implements("FR-268-AC-12", "FR-268-AC-13")]
    pub fn query(&self, request: &PathQueryRequest) -> Result<PathQueryReport, PathQueryError> {
        let mut report = query_paths(self.index.as_ref(), &self.modules, request)?;
        let mut gaps = Vec::new();
        for member in &mut report.members {
            let files = self.unread.get(&member.repo).into_iter().flatten();
            gaps.extend(files.map(|file| {
                gap(
                    GapCode::PartialSource,
                    &member.repo,
                    file.display().to_string(),
                )
            }));
            let dating = self.dating.get(&member.repo);
            gaps.extend(dating.and_then(|dating| dating.judge(member, &report.as_of)));
        }
        add_gaps(&mut report, gaps);
        Ok(report)
    }

    /// Execute a typed sequence against all of this corpus's members.
    ///
    /// Two more things are gaps here: a declaration that the search needs and
    /// that names a record of a repository outside the members, as if that
    /// repository were unavailable, and each fault of a record that the search
    /// reaches or could have reached.
    ///
    /// # Errors
    /// Returns the native Quire request or policy error.
    #[implements("FR-268-AC-10", "FR-268-AC-11", "FR-268-AC-14")]
    pub fn search(&self, search: &Search<'_>) -> Result<PathQueryReport, PathQueryError> {
        let request = search.request(&self.members, search.seeds, search.steps, search.limits)?;
        let mut report = self.query(&request)?;
        add_gaps(&mut report, self.fault_gaps(search));
        for (position, sources) in self.needed(search) {
            if let Some(step) = search.steps.get(position) {
                self.locate_outside(search, step, sources, &mut report)?;
            }
        }
        Ok(report)
    }

    /// The faults that can change the answer of a search.
    ///
    /// Each fault of a reached record counts. Another record counts only where a
    /// reverse step looks for its declaration and the fault can be what hides it.
    /// A forward step finds a record by its id, so there a fault hides nothing.
    #[implements("FR-268-AC-17")]
    fn fault_gaps(&self, search: &Search<'_>) -> Vec<PathGap> {
        if self.faults.is_empty() && self.doubled.is_empty() {
            return Vec::new();
        }
        let reached = self.reached(search);
        let is_search = search
            .steps
            .iter()
            .any(|step| step.direction == Direction::Reverse);
        let mut gaps = Vec::new();
        if is_search {
            gaps.extend(self.doubled.iter().cloned());
        }
        for (address, faults) in &self.faults {
            let Some(record) = self.record(address) else {
                continue;
            };
            if !(search.admits)(address, record) {
                continue;
            }
            let mut meeting = Meeting {
                is_reached: reached
                    .range((address, 1)..=(address, usize::MAX))
                    .next()
                    .is_some(),
                is_search,
                is_asked: search.seeds.contains(address),
                ..Meeting::default()
            };
            for (position, step) in search.steps.iter().enumerate() {
                if !self.is_one_of(address, step.declaring_types()) {
                    continue;
                }
                let at = match step.direction {
                    Direction::Forward => position,
                    Direction::Reverse => {
                        meeting.searched.push(self.verb(step));
                        outside::after(position, step)
                    }
                };
                if reached.contains(&(address, at)) {
                    meeting.followed.push(self.verb(step));
                }
            }
            gaps.extend(
                faults
                    .iter()
                    .filter(|fault| fault.counts(&meeting))
                    .map(|fault| fault.gap(address, record)),
            );
        }
        gaps
    }

    /// Add the gaps that Quire reports for `sources` when the repositories that
    /// they name are unavailable members. Quire locates each declaration, and
    /// leaves out one whose own dates do not cover the query time.
    fn locate_outside(
        &self,
        search: &Search<'_>,
        step: &Step,
        sources: BTreeSet<&Address>,
        report: &mut PathQueryReport,
    ) -> Result<(), PathQueryError> {
        let unnamed: BTreeSet<_> = sources
            .iter()
            .flat_map(|source| self.outside.repos(source, self.verb(step)))
            .collect();
        let mut members = self.members.clone();
        members.extend(unnamed.iter().map(|repo| QueryMember {
            repo: (*repo).clone(),
            revision: "not in the request".to_owned(),
            coverage: Coverage::Unavailable,
        }));
        let seeds: Vec<_> = sources.into_iter().cloned().collect();
        let request = search.request(&members, &seeds, &[step.authored()], LOCATE_LIMITS)?;
        let located = query_paths(self.index.as_ref(), &self.modules, &request)?;
        let mut missing = BTreeSet::new();
        let mut gaps = Vec::new();
        for gap in &located.gaps {
            if gap.code == GapCode::DanglingTarget
                && let Some(repo) = gap.reference.as_deref().and_then(outside::repo)
                && unnamed.contains(&repo)
            {
                missing.insert(repo);
                gaps.push(gap.clone());
            }
        }
        gaps.extend(located.gaps.into_iter().filter(|gap| {
            gap.code == GapCode::MissingMember
                && gap.repo.as_ref().is_some_and(|repo| missing.contains(repo))
        }));
        add_gaps(report, gaps);
        if !located.truncation.is_empty() {
            let limits: BTreeSet<_> = std::mem::take(&mut report.truncation)
                .into_iter()
                .chain(located.truncation)
                .collect();
            report.truncation = limits.into_iter().collect();
            report.status = ReportStatus::Partial;
        }
        Ok(())
    }

    fn verb(&self, step: &Step) -> &str {
        self.verbs.get(step.family).map_or("", String::as_str)
    }

    fn is_one_of(&self, address: &Address, kinds: &[&str]) -> bool {
        self.record(address)
            .and_then(Record::kind)
            .is_some_and(|kind| kinds.contains(&kind))
    }

    fn admitted(&self, search: &Search<'_>, address: &Address) -> bool {
        self.record(address)
            .is_some_and(|record| (search.admits)(address, record))
    }
}

/// The widest limits that Quire accepts, for one step from known records.
const LOCATE_LIMITS: QueryLimits = QueryLimits {
    max_depth: 1,
    max_paths: 10_000,
    max_work: 100_000,
};

fn gap(code: GapCode, repo: &str, reference: String) -> PathGap {
    PathGap {
        code,
        repo: Some(repo.to_owned()),
        step: None,
        occurrence: None,
        reference: Some(reference),
        path: None,
        evidence_ref: None,
    }
}

fn add_gaps(report: &mut PathQueryReport, gaps: Vec<PathGap>) {
    if gaps.is_empty() {
        return;
    }
    let all: BTreeSet<_> = std::mem::take(&mut report.gaps)
        .into_iter()
        .chain(gaps)
        .collect();
    report.gaps = all.into_iter().collect();
    report.status = ReportStatus::Partial;
}

/// The declared path families in the form of the module manifest. Quire keeps
/// the entries to itself.
fn path_families(registry: &Registry) -> Map<String, Value> {
    let families = registry
        .traceability()
        .and_then(|model| serde_json::to_value(&model.path_families).ok());
    match families {
        Some(Value::Object(families)) => families,
        _ => Map::new(),
    }
}

fn find_faults(
    records: &BTreeMap<Address, Option<Record>>,
    judge: impl Fn(&Address, &Record) -> BTreeSet<Fault>,
) -> BTreeMap<Address, BTreeSet<Fault>> {
    records
        .iter()
        .filter_map(|(address, record)| {
            let faults = judge(address, record.as_ref()?);
            (!faults.is_empty()).then(|| (address.clone(), faults))
        })
        .collect()
}

/// The faults that can hide a relation of a record with a shared address. Quire
/// reports the address itself only where a readable relation leads to it.
#[implements("FR-268-AC-19")]
fn doubled_gaps(
    records: &[(Address, Record)],
    judge: impl Fn(&Address, &Record) -> BTreeSet<Fault>,
) -> Vec<PathGap> {
    records
        .iter()
        .flat_map(|(address, record)| {
            judge(address, record)
                .into_iter()
                .filter(Fault::can_hide)
                .map(|fault| fault.gap(address, record))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The relations between two known records.
fn resolved_edges(
    spec: &Spec,
    records: &BTreeMap<Address, Option<Record>>,
) -> Vec<(Address, String, Address, Vec<String>)> {
    let known = |repo: Option<&str>, id: &str| {
        Address::new(repo?, id).filter(|address| records.get(address).is_some_and(Option::is_some))
    };
    spec.edges()
        .iter()
        .filter_map(|edge| {
            let from = known(edge.source_repo.as_deref(), &edge.source)?;
            let to = known(edge.target_repo.as_deref(), &edge.target)?;
            Some((from, edge.edge_type.clone(), to, edge.references.clone()))
        })
        .collect()
}

impl Contents {
    fn add(&mut self, snapshot: &QueryMember, loaded: Loaded) {
        let Loaded {
            mut load,
            root,
            unread,
        } = loaded;
        for document in &load.documents {
            let Some(address) = Address::new(&snapshot.repo, &document.id) else {
                continue;
            };
            let record = document.frontmatter().and_then(|fields| {
                let path = document.path.strip_prefix(&root).ok()?;
                Some(Record {
                    path: path.to_path_buf(),
                    revision: snapshot.revision.clone(),
                    fields: fields.clone(),
                })
            });
            let text = Text::read(document.raw());
            if !text.is_empty() {
                self.texts.entry(address.clone()).or_default().extend(text);
            }
            if record.as_ref().is_some_and(|record| {
                record
                    .kind()
                    .is_some_and(|kind| declarations::SECTIONED.contains(&kind))
            }) {
                self.sources
                    .insert(address.clone(), document.raw().to_owned());
            }
            match self.records.entry(address) {
                Entry::Vacant(entry) => {
                    entry.insert(record);
                }
                Entry::Occupied(mut entry) => {
                    let records = [entry.insert(None), record];
                    let address = entry.key();
                    self.doubled.extend(
                        records
                            .into_iter()
                            .flatten()
                            .map(|record| (address.clone(), record)),
                    );
                }
            }
        }
        if !unread.is_empty() {
            self.unread.insert(snapshot.repo.clone(), unread);
        }
        unread::place_below(&mut load, &root);
        self.corpus.push(CorpusMember {
            identity: Some(snapshot.repo.clone()),
            load,
        });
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
    /// Whether a record can take part in the answer. This does not change the
    /// paths. What is missing at, or behind, a record that cannot take part is no
    /// gap.
    pub admits: &'a dyn Fn(&Address, &Record) -> bool,
}

impl Search<'_> {
    /// The native request for `steps`, under the policy, scope and time of this
    /// search.
    fn request(
        &self,
        members: &[QueryMember],
        seeds: &[Address],
        steps: &[Step],
        limits: QueryLimits,
    ) -> Result<PathQueryRequest, PathQueryError> {
        let wire = json!({
            "schema": "quire.path-query/v1",
            "policy": self.policy,
            "members": members,
            "scope": self.scope,
            "as_of": self.as_of,
            "seeds": seeds,
            "steps": steps,
            "limits": limits,
        });
        PathQueryRequest::from_json(wire.to_string().as_bytes())
    }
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

    /// The types on the authoring side of the relation.
    fn declaring_types(&self) -> &'static [&'static str] {
        match self.direction {
            Direction::Forward => self.from_types,
            Direction::Reverse => self.to_types,
        }
    }

    /// One occurrence of this step in the direction of its declaration.
    fn authored(&self) -> Self {
        let mut step = match self.direction {
            Direction::Forward => self.clone(),
            Direction::Reverse => self.reversed(),
        };
        step.repeat = Repeat { min: 1, max: 1 };
        step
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
