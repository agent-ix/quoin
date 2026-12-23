// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A reference model of "which recorded tests still count" (FR-030) and of the
//! verdict the audit gives from them (FR-032).
//!
//! It is written from the text of the two requirements, and for tests of equal
//! names from the design of PLAT-2544 ([`Ruling`]), not from the product, so that
//! a mistake in the product is not repeated here. It favours the shortest
//! statement of a rule over speed. Do not change it to agree with the product:
//! change it only when the text says something else.
//!
//! Where the text has two readings, the model gives [`Open`] and no answer.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The folder that holds the repository when results are recorded.
pub(crate) const ROOT: &str = "/repo";

/// A place where neither the text nor the design of PLAT-2544 decides the case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Open {
    /// OQ-1: results that name several files of the test say different things
    /// about its tag.
    NameTwiceInOneRun,
    /// Whether garbage collection deleted the run that is recorded again. Only the
    /// names of the runs that it must keep are given (FR-030-AC-53 to AC-56).
    CollectedRun,
    /// OQ-4: whether another suite's test of that name is the same test.
    WhichNamesake,
}

/// A clause of the PLAT-2544 design that an answer rests on. The text of FR-030
/// and FR-032 did not decide the case, or the product is known to differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Ruling {
    /// "A result belongs to a bound test when it states the criterion by a
    /// trace id, or when its file is the test's file and every test of that
    /// name in the file carries the criterion. A result of another file neither
    /// supports nor blames the test. The order of results never matters."
    NameAndFile,
    /// "A result without a file belongs to the test only when the source holds
    /// one test of that name, tagged or not. Otherwise it is ambiguous."
    NameNotUnique,
    /// "What was not read is neither absent nor passed": the file that the
    /// result names, or the stored one, is unread; while a file that may hold
    /// the tag is unread, recording does not join by the name alone; and an
    /// unread file whose bytes hold the test's name, or cannot be had, is a
    /// possible namesake.
    UnreadIsUnknown,
    /// "An absolute path counts as the file when it lies under the repository
    /// root, or when it ends, at a folder boundary, with the full repository
    /// path of exactly one candidate file." Any other path that is no candidate
    /// is ambiguous. A backslash separates folders, and `.` and `..` are resolved
    /// (FR-030-AC-65).
    PathOfNoCandidate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Outcome {
    Pass,
    Fail,
    Error,
    Skip,
}

impl Outcome {
    pub(crate) fn failed(self) -> bool {
        matches!(self, Self::Fail | Self::Error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) test: String,
    pub(crate) path: Option<String>,
    pub(crate) traces: BTreeSet<String>,
    pub(crate) outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) suite: String,
    /// The instant, in seconds after some start.
    pub(crate) at: u32,
    /// Whether the timestamp is spelled with `.000`.
    pub(crate) millis: bool,
    pub(crate) entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bytes {
    /// Quire reads the file.
    Read,
    /// Quire cannot read the file, but its bytes can be had.
    Unread,
    /// The bytes cannot be had, or one of them is NUL.
    Opaque,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    pub(crate) path: String,
    pub(crate) bytes: Bytes,
    /// Each test of the file with the ids of its tags. Nobody sees them while
    /// the file is unread, but its bytes hold the ids.
    pub(crate) tests: BTreeMap<String, BTreeSet<String>>,
    /// Ids that the bytes hold outside a tag.
    pub(crate) mentions: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Criterion {
    pub(crate) id: String,
    /// The ids that the criterion's row names as test cases.
    pub(crate) test_cases: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The source tree is now this one.
    Source(Vec<File>),
    /// Record a run on the source of the moment.
    Record(Run),
    /// The store is now as an earlier version would have written it: without
    /// origins and files.
    Forget,
    /// The run records of a suite are gone.
    DropRuns(String),
    /// Collect garbage.
    Gc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Origin {
    Tagged,
    Untagged,
    AbsentCriterionTagged,
    Absent,
    Lost,
    LostTagged,
}

/// What the store holds for one test of one binding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) origin: Option<Origin>,
    pub(crate) files: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Now {
    Tagged,
    Untagged,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reason {
    TagRemoved,
    TestRemoved,
    SourceUnreadable,
    CriterionUntagged,
    AbsentWhenRecorded,
    OriginNotRecorded,
    /// The results without a file can be of several tests.
    SeveralTests,
}

impl Reason {
    fn withdrawn(self) -> bool {
        matches!(self, Self::TagRemoved | Self::TestRemoved)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Newest {
    NoRecord,
    Failed,
    NotFailed,
}

/// What the table says about one stored test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Judgement {
    Counts,
    /// It failed in the newest run and stays, with the reason why it would not
    /// count without the failure.
    Stays(Option<Reason>),
    Out(Reason),
}

/// The five questions of the table in "Which recorded tests still count".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Facts {
    pub(crate) origin: Option<Origin>,
    pub(crate) now: Now,
    pub(crate) elsewhere: bool,
    pub(crate) unread: bool,
    pub(crate) newest: Newest,
}

/// The table, as a rule.
pub(crate) fn judge(facts: Facts) -> Judgement {
    let gone_or = |reason| {
        Some(if facts.unread {
            Reason::SourceUnreadable
        } else {
            reason
        })
    };
    let reason = match (facts.origin, facts.now) {
        (Some(Origin::Lost | Origin::LostTagged), _) => Some(Reason::AbsentWhenRecorded),
        (Some(Origin::Absent), _) | (_, Now::Tagged) | (Some(Origin::Untagged), Now::Untagged) => {
            None
        }
        (Some(Origin::Tagged), Now::Untagged) => Some(Reason::TagRemoved),
        (Some(Origin::Tagged | Origin::Untagged), Now::Gone) => gone_or(Reason::TestRemoved),
        (Some(Origin::AbsentCriterionTagged), _) if facts.elsewhere => None,
        (Some(Origin::AbsentCriterionTagged), _) => gone_or(Reason::CriterionUntagged),
        (None, Now::Untagged) => Some(Reason::OriginNotRecorded),
        (None, Now::Gone) => gone_or(Reason::OriginNotRecorded),
    };
    match (facts.newest, reason) {
        (Newest::NoRecord, _) | (Newest::NotFailed, None) => Judgement::Counts,
        (Newest::Failed, reason) => Judgement::Stays(reason),
        (Newest::NotFailed, Some(reason)) => Judgement::Out(reason),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    MissingRun,
    FailedRun,
}

/// What the audit says about a criterion when no other check (method, class,
/// stand-ins) has anything against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verdict {
    Healthy,
    Stale(Cause),
    Vacuous,
    Undischarged,
    /// The check `test-origin` in `unevaluated`.
    NotEvaluated,
}

/// A stored test that the source no longer backs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Unbacked {
    pub(crate) criterion: String,
    pub(crate) suite: String,
    pub(crate) test: String,
    pub(crate) reason: Reason,
    pub(crate) failed: bool,
}

/// One item of `recordedFailures`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Failure {
    pub(crate) criterion: String,
    pub(crate) suite: String,
    pub(crate) test: String,
    pub(crate) outcome: Outcome,
    pub(crate) at: u32,
}

/// A criterion, a suite and a test.
pub(crate) type Triple = (String, String, String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) verdicts: BTreeMap<String, Verdict>,
    /// The tests that a reader of the bindings gets, failed ones included.
    pub(crate) counted: BTreeSet<Triple>,
    pub(crate) unbacked: BTreeSet<Unbacked>,
    pub(crate) failures: BTreeSet<Failure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// With the trace ids that no criterion states.
    Accepted {
        unmatched: BTreeSet<String>,
    },
    Refused,
}

/// What one run says about one stored test.
#[derive(Default)]
struct Results<'a> {
    /// The results that belong to the test.
    own: Vec<&'a Entry>,
    /// Those that may belong to it or to a namesake.
    ambiguous: Vec<&'a Entry>,
    /// The files of the test that the run names.
    named: BTreeSet<String>,
}

impl Results<'_> {
    fn has_failed(&self) -> bool {
        let mut all = self.own.iter().chain(&self.ambiguous);
        all.any(|entry| entry.outcome.failed())
    }

    fn has_passed(&self) -> bool {
        self.own.iter().any(|entry| entry.outcome == Outcome::Pass)
    }

    /// "Not evaluated (several-tests), unless an ambiguous result failed or all
    /// were skipped."
    fn is_undecided(&self) -> bool {
        self.own.is_empty()
            && !self.has_failed()
            && self
                .ambiguous
                .iter()
                .any(|entry| entry.outcome == Outcome::Pass)
    }
}

/// The tests of a binding.
type Tests = BTreeMap<String, Stored>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) criteria: Vec<Criterion>,
    pub(crate) source: Vec<File>,
    pub(crate) runs: Vec<Run>,
    /// The suite and instant of the runs that garbage collection may have deleted.
    /// They stay in `runs`, because the audit "prints the same before and after
    /// `gc`" (FR-030-AC-56).
    collected: BTreeSet<(String, u32)>,
    /// By criterion and suite.
    pub(crate) bindings: BTreeMap<(String, String), Tests>,
    /// The rulings that an answer has rested on so far.
    rulings: RefCell<BTreeSet<Ruling>>,
}

impl File {
    fn read(&self) -> bool {
        self.bytes == Bytes::Read
    }

    fn holds(&self, test: &str) -> bool {
        self.read() && self.tests.contains_key(test)
    }

    /// "It can hold a tag for a criterion only when its raw bytes contain the
    /// criterion's id or the id of a test case that the criterion's row names."
    fn may_hide_tag(&self, criterion: &Criterion) -> bool {
        match self.bytes {
            Bytes::Read => false,
            Bytes::Opaque => true,
            Bytes::Unread => self
                .tests
                .values()
                .flatten()
                .chain(&self.mentions)
                .any(|id| criterion.is_named_by(id)),
        }
    }
}

impl Criterion {
    fn is_named_by(&self, id: &str) -> bool {
        self.id == id || self.test_cases.contains(id)
    }
}

impl Model {
    pub(crate) fn new(criteria: Vec<Criterion>) -> Self {
        Self {
            criteria,
            source: Vec::new(),
            runs: Vec::new(),
            collected: BTreeSet::new(),
            bindings: BTreeMap::new(),
            rulings: RefCell::default(),
        }
    }

    pub(crate) fn rulings(&self) -> BTreeSet<Ruling> {
        self.rulings.borrow().clone()
    }

    fn rests_on(&self, ruling: Ruling) {
        self.rulings.borrow_mut().insert(ruling);
    }

    /// Take one step. `None` for a step that is no recording.
    pub(crate) fn step(&mut self, step: &Step) -> Result<Option<Recorded>, Open> {
        match step {
            Step::Source(files) => self.source.clone_from(files),
            Step::Record(run) => return self.record(run).map(Some),
            Step::Forget => {
                for stored in self.bindings.values_mut().flat_map(BTreeMap::values_mut) {
                    *stored = Stored::default();
                }
            }
            Step::DropRuns(suite) => {
                self.runs.retain(|run| run.suite != *suite);
                self.collected.retain(|(other, _)| other != suite);
            }
            Step::Gc => {
                let older = self.runs.iter().filter(|run| {
                    self.newest(&run.suite)
                        .is_some_and(|newest| newest.at > run.at)
                });
                let older: Vec<_> = older.map(|run| (run.suite.clone(), run.at)).collect();
                self.collected.extend(older);
            }
        }
        Ok(None)
    }

    // ---- the source of the day ------------------------------------------

    fn file(&self, path: &str) -> Option<&File> {
        self.source.iter().find(|file| file.path == path)
    }

    fn is_unread(&self, path: &str) -> bool {
        self.file(path).is_some_and(|file| !file.read())
    }

    fn is_held_by(&self, test: &str, path: &str) -> bool {
        self.file(path).is_some_and(|file| file.holds(test))
    }

    /// The files that can be read and hold a test of this name.
    fn holders(&self, test: &str) -> BTreeSet<String> {
        self.source
            .iter()
            .filter(|file| file.holds(test))
            .map(|file| file.path.clone())
            .collect()
    }

    /// Whether one of these files holds the test, and whether with the tag.
    fn state_in(&self, criterion: &Criterion, test: &str, files: &BTreeSet<String>) -> Now {
        let held: Vec<_> = self
            .source
            .iter()
            .filter(|file| file.read() && files.contains(&file.path))
            .filter_map(|file| file.tests.get(test))
            .collect();
        if held.is_empty() {
            Now::Gone
        } else if held
            .iter()
            .any(|tags| tags.iter().any(|id| criterion.is_named_by(id)))
        {
            Now::Tagged
        } else {
            Now::Untagged
        }
    }

    /// Whether the file holds the test or may hold it unseen.
    fn may_hold(&self, test: &str, path: &str) -> bool {
        self.is_unread(path) || self.is_held_by(test, path)
    }

    /// "Test now, by its own file while that is unread."
    ///
    /// `named` are the files that the test's results name and `stored` those in
    /// which it was last found.
    fn test_now(
        &self,
        criterion: &Criterion,
        test: &str,
        named: &BTreeSet<String>,
        stored: &BTreeSet<String>,
    ) -> Result<Now, Open> {
        // "A test name is matched together with its file when the result has a
        // path and that file still holds the test".
        if !named.is_empty() && named.iter().all(|path| self.is_held_by(test, path)) {
            let states: BTreeSet<_> = named
                .iter()
                .map(|path| self.state_in(criterion, test, &BTreeSet::from([path.clone()])))
                .collect();
            return match states.first() {
                Some(state) if states.len() == 1 => Ok(*state),
                _ => Err(Open::NameTwiceInOneRun),
            };
        }
        if named.len() > 1 {
            return Err(Open::NameTwiceInOneRun);
        }
        // "While it is unread, a test of the same name in another file does not
        // take its place. Only when another file of the same test still holds
        // it, which needs a store with several files for it, does that file
        // decide."
        let by_stored = self.state_in(criterion, test, stored);
        if let Some(path) = named.iter().find(|path| self.is_unread(path)) {
            if stored.contains(path) {
                return Ok(by_stored);
            }
            if !stored.is_empty() {
                self.rests_on(Ruling::UnreadIsUnknown);
            }
            return Ok(Now::Gone);
        }
        if stored.iter().any(|path| self.is_unread(path)) {
            if !named.is_empty() {
                self.rests_on(Ruling::UnreadIsUnknown);
            }
            return Ok(by_stored);
        }
        // "otherwise the name alone decides".
        Ok(self.state_in(criterion, test, &self.holders(test)))
    }

    /// Whether any test of the source carries the criterion.
    fn is_tagged_somewhere(&self, criterion: &Criterion) -> bool {
        self.source.iter().any(|file| {
            file.read()
                && file
                    .tests
                    .values()
                    .flatten()
                    .any(|id| criterion.is_named_by(id))
        })
    }

    fn may_hide_tag(&self, criterion: &Criterion) -> bool {
        self.source.iter().any(|file| file.may_hide_tag(criterion))
    }

    /// "It matters in two cases: it can hold a tag for the criterion, or the
    /// stored test was last found in it." By the ruling on OQ-2 also when the
    /// results of a test that was once found name it.
    fn unread_matters(
        &self,
        criterion: &Criterion,
        stored: &Stored,
        named: &BTreeSet<String>,
    ) -> bool {
        let was_found = matches!(stored.origin, Some(Origin::Tagged | Origin::Untagged));
        self.may_hide_tag(criterion)
            || stored.files.iter().any(|path| self.is_unread(path))
            || (was_found && named.iter().any(|path| self.is_unread(path)))
    }

    // ---- runs -------------------------------------------------------------

    pub(crate) fn newest(&self, suite: &str) -> Option<&Run> {
        self.runs
            .iter()
            .filter(|run| run.suite == suite)
            .max_by_key(|run| run.at)
    }

    /// Whether the entry states the criterion by one of its trace ids.
    fn states(&self, entry: &Entry, criterion: &Criterion) -> bool {
        let mut ids = entry.traces.iter().flat_map(|id| self.named_by(id));
        ids.any(|id| id == criterion.id)
    }

    /// The repository path that a result's path stands for, or `None` when it
    /// matches no file that can hold the test.
    fn resolve(&self, path: &str, test: &str, stored: &BTreeSet<String>) -> Option<String> {
        let mut candidates = self.holders(test);
        candidates.extend(stored.iter().cloned());
        let unread = self.source.iter().filter(|file| !file.read());
        candidates.extend(unread.map(|file| file.path.clone()));
        let path = path.replace('\\', "/");
        let mut parts: Vec<&str> = Vec::new();
        for part in path.split('/') {
            match (part, parts.last()) {
                (".", _) => {}
                ("..", Some(last)) if !matches!(*last, "" | "..") => {
                    parts.pop();
                }
                _ => parts.push(part),
            }
        }
        let path = parts.join("/");
        let under_root = path.strip_prefix(ROOT).and_then(|it| it.strip_prefix('/'));
        let relative = under_root.unwrap_or(&path);
        if !relative.starts_with('/') {
            return candidates.take(relative);
        }
        candidates.retain(|file| path.ends_with(&format!("/{file}")));
        let file = candidates.pop_first();
        file.filter(|_| candidates.is_empty())
    }

    /// What a run says about a stored test whose files are `stored`.
    fn results_of<'a>(
        &self,
        run: &'a Run,
        criterion: &Criterion,
        test: &str,
        stored: &BTreeSet<String>,
    ) -> Results<'a> {
        let holders = self.holders(test);
        // "The test's files are the stored files plus the files that hold the
        // tagged test today."
        let mut files = stored.clone();
        files.extend(
            holders
                .iter()
                .filter(|path| {
                    self.state_in(criterion, test, &BTreeSet::from([(*path).clone()]))
                        == Now::Tagged
                })
                .cloned(),
        );
        let mut results = Results::default();
        // The results of a name that the source does not hold at all.
        let mut by_name = Vec::new();
        for entry in run.entries.iter().filter(|entry| entry.test == test) {
            let states = self.states(entry, criterion);
            let failed = entry.outcome.failed();
            let Some(path) = &entry.path else {
                if states {
                    results.own.push(entry);
                } else if holders.is_empty() {
                    by_name.push(entry);
                } else if holders.len() > 1 {
                    self.rests_on(Ruling::NameNotUnique);
                    results.ambiguous.push(entry);
                } else if self.may_be_unseen(test) {
                    self.rests_on(Ruling::UnreadIsUnknown);
                    results.ambiguous.push(entry);
                } else {
                    results.own.push(entry);
                }
                continue;
            };
            let resolved = self.resolve(path, test, stored);
            if resolved.as_ref() != Some(path) {
                self.rests_on(Ruling::PathOfNoCandidate);
            }
            let Some(path) = resolved else {
                if states {
                    results.own.push(entry);
                } else if holders.is_empty() {
                    by_name.push(entry);
                } else {
                    results.ambiguous.push(entry);
                }
                continue;
            };
            // Without a known file, the name is all there is.
            let is_its_file = files.is_empty() || files.contains(&path);
            if !is_its_file && !states {
                // Also when no file of the test holds it any more: "the tag did
                // not move with it".
                self.rests_on(Ruling::NameAndFile);
                continue;
            }
            results.named.insert(path.clone());
            // The tag limits what supports the test. What blames it stays, also
            // when the tag is removed (FR-032-AC-34).
            let state = self.state_in(criterion, test, &BTreeSet::from([path]));
            if states || failed || state != Now::Untagged {
                results.own.push(entry);
            } else {
                self.rests_on(Ruling::NameAndFile);
            }
        }
        let has = |entries: &[&Entry], outcome| entries.iter().any(|it| it.outcome == outcome);
        // "A mix of pass and skip is ambiguous" for a name that is nowhere.
        if has(&by_name, Outcome::Pass) && has(&by_name, Outcome::Skip) {
            self.rests_on(Ruling::NameAndFile);
            results.ambiguous.extend(by_name);
        } else {
            results.own.extend(by_name);
        }
        if has(&results.own, Outcome::Pass) && has(&results.own, Outcome::Skip) {
            self.rests_on(Ruling::NameAndFile);
        }
        if results.named.iter().any(|path| files.contains(path)) {
            results.named.retain(|path| files.contains(path));
        }
        results
    }

    /// Whether an unread file holds a test of this name, or its bytes cannot be
    /// had.
    fn may_be_unseen(&self, test: &str) -> bool {
        self.source.iter().any(|file| match file.bytes {
            Bytes::Read => false,
            Bytes::Unread => file.tests.contains_key(test),
            Bytes::Opaque => true,
        })
    }

    /// The criteria that a trace id names: "a direct obligation id wins", and a
    /// test case binds every criterion whose row names it.
    fn named_by(&self, id: &str) -> Vec<String> {
        if self.criteria.iter().any(|c| c.id == *id) {
            return vec![id.to_owned()];
        }
        let named = self.criteria.iter().filter(|c| c.test_cases.contains(id));
        named.map(|c| c.id.clone()).collect()
    }

    /// The criteria that an entry speaks to, and its ids that name none.
    fn join(&self, entry: &Entry) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut criteria = BTreeSet::new();
        let mut unmatched = BTreeSet::new();
        for id in &entry.traces {
            let named = self.named_by(id);
            if named.is_empty() {
                unmatched.insert(id.clone());
            }
            criteria.extend(named);
        }
        // "The store SHALL join a run entry to a declared symbol by the entry's
        // path and qualified name."
        let mut holders = self.holders(&entry.test);
        if let Some(path) = &entry.path {
            let resolved = self.resolve(path, &entry.test, &BTreeSet::new());
            if resolved.as_ref() != Some(path) {
                self.rests_on(Ruling::PathOfNoCandidate);
            }
            holders.retain(|holder| Some(holder) == resolved.as_ref());
        }
        for criterion in &self.criteria {
            if criteria.contains(&criterion.id) {
                continue;
            }
            let tags: Vec<_> = holders
                .iter()
                .filter_map(|path| self.file(path)?.tests.get(&entry.test))
                .flatten()
                .filter(|id| criterion.is_named_by(id))
                .collect();
            if tags.is_empty() {
                continue;
            }
            // "For an entry with no path whose qualified name matches symbols in
            // more than one file, the store SHALL join the entry to none."
            if holders.len() > 1 {
                self.rests_on(Ruling::NameNotUnique);
                continue;
            }
            let is_uncertain = self.may_hide_tag(criterion) || self.may_be_unseen(&entry.test);
            if entry.path.is_none() && is_uncertain {
                self.rests_on(Ruling::UnreadIsUnknown);
                continue;
            }
            // Only a tag with the criterion's own id joins by the symbol. One
            // with a test case's id needs the trace id on the result.
            if tags.contains(&&criterion.id) {
                criteria.insert(criterion.id.clone());
            }
        }
        (criteria, unmatched)
    }

    // ---- recording ----------------------------------------------------------

    fn record(&mut self, run: &Run) -> Result<Recorded, Open> {
        if self.collected.contains(&(run.suite.clone(), run.at)) {
            return Err(Open::CollectedRun);
        }
        let occupied = self
            .runs
            .iter()
            .find(|other| other.suite == run.suite && other.at == run.at);
        let again = match occupied {
            // Another content at the key, or another spelling of the instant.
            Some(stored) if stored != run => return Ok(Recorded::Refused),
            occupied => occupied.is_some(),
        };
        let decides = !again
            && self
                .newest(&run.suite)
                .is_none_or(|newest| newest.at < run.at);

        let mut unmatched = BTreeSet::new();
        // The passes of this run, by criterion and test, with the files named.
        let mut named: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        for entry in &run.entries {
            let (criteria, unknown) = self.join(entry);
            unmatched.extend(unknown);
            if entry.outcome != Outcome::Pass {
                continue;
            }
            let path = entry.path.as_ref().map(|path| {
                let resolved = self.resolve(path, &entry.test, &BTreeSet::new());
                resolved.unwrap_or_else(|| path.clone())
            });
            for criterion in criteria {
                let paths = named.entry((criterion, entry.test.clone())).or_default();
                paths.extend(path.clone());
            }
        }

        let mut next = self.clone();
        if !again {
            next.runs.push(run.clone());
        }
        // From here `next` holds the run and the bindings from before it.
        let mut bindings = self.bindings.clone();
        if decides {
            for ((id, suite), tests) in &mut bindings {
                if suite != &run.suite {
                    continue;
                }
                let criterion = next.criterion(id);
                let mut leaving = BTreeSet::new();
                for (test, stored) in &*tests {
                    let stays = named.contains_key(&(id.clone(), test.clone()))
                        || next.unread_matters(criterion, stored, &BTreeSet::new())
                        || !matches!(
                            next.judge(criterion, suite, test, stored)?,
                            Judgement::Out(reason)
                                if !matches!(reason, Reason::SourceUnreadable | Reason::SeveralTests)
                        );
                    if !stays {
                        leaving.insert(test.clone());
                    }
                }
                tests.retain(|test, _| !leaving.contains(test));
            }
        }
        for ((id, test), paths) in named {
            let criterion = next.criterion(&id);
            let stored = next.origin(criterion, &run.suite, &test, &paths, again)?;
            bindings
                .entry((id, run.suite.clone()))
                .or_default()
                .insert(test, stored);
        }
        // "A criterion whose last test leaves has no evidence."
        bindings.retain(|_, tests| !tests.is_empty());
        next.bindings = bindings;
        *self = next;
        Ok(Recorded::Accepted { unmatched })
    }

    /// The table "The origin that a recording stores", with the files.
    fn origin(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        named: &BTreeSet<String>,
        again: bool,
    ) -> Result<Stored, Open> {
        let own = self
            .bindings
            .get(&(criterion.id.clone(), suite.to_owned()))
            .and_then(|tests| tests.get(test))
            .cloned()
            .unwrap_or_default();
        if again {
            // "Recording a stored run again keeps every stored origin and all
            // stored files, stores an origin for a test that has none only when
            // the test carries the tag now."
            let now = self.test_now(criterion, test, named, &own.files)?;
            let origin = own
                .origin
                .or((now == Now::Tagged).then_some(Origin::Tagged));
            return Ok(Stored { origin, ..own });
        }

        // "Stored before" looks at every suite that binds this test.
        let mut origins = BTreeSet::from([own.origin]);
        let mut files = own.files.clone();
        for ((id, other), tests) in &self.bindings {
            let Some(stored) = tests.get(test) else {
                continue;
            };
            if id != &criterion.id || other == suite {
                continue;
            }
            if self.same_test(criterion, test, named, other, stored)? {
                origins.insert(stored.origin);
                files.extend(stored.files.iter().cloned());
            }
        }
        let before = [
            Origin::LostTagged,
            Origin::Tagged,
            Origin::Lost,
            Origin::Untagged,
        ]
        .into_iter()
        .find(|origin| origins.contains(&Some(*origin)))
        .or(own.origin);
        let stored = Stored {
            origin: before,
            files,
        };

        let was_tagged = matches!(before, Some(Origin::Tagged | Origin::LostTagged));
        let was_found = matches!(before, Some(Origin::Untagged | Origin::Lost));
        let found = match self.test_now(criterion, test, named, &stored.files)? {
            Now::Tagged => Origin::Tagged,
            Now::Untagged if was_tagged => Origin::Tagged,
            Now::Untagged => Origin::Untagged,
            Now::Gone if self.unread_matters(criterion, &stored, named) => return Ok(stored),
            Now::Gone => {
                let origin = if was_tagged {
                    Origin::LostTagged
                } else if was_found {
                    Origin::Lost
                } else if self.is_tagged_somewhere(criterion) {
                    Origin::AbsentCriterionTagged
                } else {
                    Origin::Absent
                };
                return Ok(Stored {
                    origin: Some(origin),
                    files: BTreeSet::new(),
                });
            }
        };
        // "The file that its result names, if that file holds the test, and
        // otherwise every file that holds a test of that name."
        let mut files = named.clone();
        files.retain(|path| self.is_held_by(test, path));
        if files.is_empty() {
            files = self.holders(test);
        }
        Ok(Stored {
            origin: Some(found),
            files,
        })
    }

    /// Whether another suite's stored test is the one being recorded. It is
    /// not "only when the source still holds both tests, in different files".
    fn same_test(
        &self,
        criterion: &Criterion,
        test: &str,
        named: &BTreeSet<String>,
        suite: &str,
        stored: &Stored,
    ) -> Result<bool, Open> {
        if named.len() > 1 {
            return Err(Open::NameTwiceInOneRun);
        }
        let Some(recorded) = named.first().filter(|path| self.may_hold(test, path)) else {
            return Ok(true);
        };
        let theirs = match self.newest(suite) {
            Some(run) => self.results_of(run, criterion, test, &stored.files).named,
            None => BTreeSet::new(),
        };
        if theirs.len() > 1 {
            return Err(Open::WhichNamesake);
        }
        if let Some(theirs) = theirs.first() {
            return Ok(!self.may_hold(test, theirs) || theirs == recorded);
        }
        // "If that run names none, it is a file whose test of that name carries
        // the criterion."
        let mut tagged = self.holders(test);
        tagged.retain(|path| {
            self.state_in(criterion, test, &BTreeSet::from([path.clone()])) == Now::Tagged
        });
        if tagged.contains(recorded) && tagged.len() > 1 {
            return Err(Open::WhichNamesake);
        }
        Ok(tagged.is_empty() || tagged.contains(recorded))
    }

    // ---- reading ------------------------------------------------------------

    fn criterion(&self, id: &str) -> &Criterion {
        self.criteria
            .iter()
            .find(|criterion| criterion.id == id)
            .expect("a binding names a criterion of the model")
    }

    /// The table for one stored test, and then the results that can be of
    /// several tests.
    fn judge(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        stored: &Stored,
    ) -> Result<Judgement, Open> {
        let judgement = judge(self.facts(criterion, suite, test, stored)?);
        let results = self.newest_results(criterion, suite, test, stored);
        Ok(match judgement {
            Judgement::Counts if results.is_undecided() => Judgement::Out(Reason::SeveralTests),
            judgement => judgement,
        })
    }

    fn newest_results(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        stored: &Stored,
    ) -> Results<'_> {
        self.newest(suite).map_or_else(Results::default, |run| {
            self.results_of(run, criterion, test, &stored.files)
        })
    }

    /// The answers to the table's questions.
    pub(crate) fn facts(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        stored: &Stored,
    ) -> Result<Facts, Open> {
        let results = self.newest_results(criterion, suite, test, stored);
        let newest = if self.newest(suite).is_none() {
            Newest::NoRecord
        } else if results.has_failed() {
            Newest::Failed
        } else {
            Newest::NotFailed
        };
        let named = &results.named;
        Ok(Facts {
            origin: stored.origin,
            now: self.test_now(criterion, test, named, &stored.files)?,
            elsewhere: self.is_tagged_somewhere(criterion),
            unread: self.unread_matters(criterion, stored, named),
            newest,
        })
    }

    pub(crate) fn report(&self) -> Result<Report, Open> {
        let mut counted = BTreeSet::new();
        let mut unbacked = BTreeSet::new();
        for ((id, suite), tests) in &self.bindings {
            for (test, stored) in tests {
                let (counts, reason) = match self.judge(self.criterion(id), suite, test, stored)? {
                    Judgement::Counts => (true, None),
                    Judgement::Stays(reason) => (true, reason),
                    Judgement::Out(reason) => (false, Some(reason)),
                };
                if counts {
                    counted.insert((id.clone(), suite.clone(), test.clone()));
                }
                if let Some(reason) = reason {
                    unbacked.insert(Unbacked {
                        criterion: id.clone(),
                        suite: suite.clone(),
                        test: test.clone(),
                        reason,
                        failed: counts,
                    });
                }
            }
        }
        let mut verdicts = BTreeMap::new();
        for criterion in &self.criteria {
            let verdict = self.verdict(criterion, &counted, &unbacked);
            verdicts.insert(criterion.id.clone(), verdict);
        }
        Ok(Report {
            verdicts,
            counted,
            unbacked,
            failures: self.failures(),
        })
    }

    fn verdict(
        &self,
        criterion: &Criterion,
        counted: &BTreeSet<Triple>,
        unbacked: &BTreeSet<Unbacked>,
    ) -> Verdict {
        let id = &criterion.id;
        // In suite and then test order, bytewise.
        let mut bound = counted.iter().filter(|triple| triple.0 == *id).peekable();
        if bound.peek().is_none() {
            let undecided = unbacked
                .iter()
                .any(|item| item.criterion == *id && !item.reason.withdrawn());
            return if undecided {
                Verdict::NotEvaluated
            } else {
                Verdict::Undischarged
            };
        }
        let mut passed = false;
        for (_, suite, test) in bound {
            // The first stale suite, and in it the first failing test, decides.
            if self.newest(suite).is_none() {
                return Verdict::Stale(Cause::MissingRun);
            }
            let stored = self
                .bindings
                .get(&(id.clone(), suite.clone()))
                .and_then(|tests| tests.get(test))
                .cloned()
                .unwrap_or_default();
            let results = self.newest_results(criterion, suite, test, &stored);
            if results.has_failed() {
                return Verdict::Stale(Cause::FailedRun);
            }
            passed |= results.has_passed();
        }
        // "While a test that names a criterion has failed last, the criterion is
        // not healthy: the finding is `stale-evidence` with the cause `failed-run`,
        // also when another test of the criterion passes" (FR-032-AC-24).
        if self
            .failures()
            .iter()
            .any(|failure| failure.criterion == *id)
        {
            return Verdict::Stale(Cause::FailedRun);
        }
        // "Evidence is vacuous only when every symbol in every suite was
        // skipped or absent."
        if passed {
            Verdict::Healthy
        } else {
            Verdict::Vacuous
        }
    }

    /// The file that a result of a stored run names.
    fn file_of(&self, entry: &Entry) -> Option<String> {
        let path = entry.path.as_ref()?;
        let resolved = self.resolve(path, &entry.test, &BTreeSet::new());
        Some(resolved.unwrap_or_else(|| path.clone()))
    }

    /// Whether a later pass of the suite ends a failure of this file (FR-032-AC-25).
    ///
    /// "When both entries carry a path, only a pass at the same path counts. While
    /// the history names several files for the name, a pass or a failure without a
    /// path matches no other entry." Passes and failures name files, skips do not.
    fn is_ended(&self, suite: &str, at: u32, test: &str, file: Option<&String>) -> bool {
        let runs = self.runs.iter().filter(|run| run.suite == suite);
        let results: Vec<_> = runs
            .flat_map(|run| run.entries.iter().map(move |entry| (run.at, entry)))
            .filter(|(_, entry)| entry.test == test && entry.outcome != Outcome::Skip)
            .map(|(at, entry)| (at, entry.outcome, self.file_of(entry)))
            .collect();
        let files: BTreeSet<_> = results.iter().filter_map(|it| it.2.as_ref()).collect();
        results.iter().any(|(later, outcome, passed)| {
            *later > at
                && *outcome == Outcome::Pass
                && match (passed.as_ref(), file) {
                    (Some(passed), Some(failed)) => passed == failed,
                    _ => files.len() <= 1,
                }
        })
    }

    /// `recordedFailures`: "a failure stands until a later run of the same suite
    /// passes the same symbol".
    fn failures(&self) -> BTreeSet<Failure> {
        let mut latest: BTreeMap<Triple, (u32, Outcome)> = BTreeMap::new();
        for run in &self.runs {
            for entry in run.entries.iter().filter(|entry| entry.outcome.failed()) {
                let file = self.file_of(entry);
                if self.is_ended(&run.suite, run.at, &entry.test, file.as_ref()) {
                    continue;
                }
                for criterion in self.join(entry).0 {
                    let item = latest
                        .entry((criterion, run.suite.clone(), entry.test.clone()))
                        .or_insert((run.at, entry.outcome));
                    // The latest one, and `error` before `fail` at one instant.
                    *item = (*item).max((run.at, entry.outcome));
                }
            }
        }
        latest
            .into_iter()
            .map(|((criterion, suite, test), (at, outcome))| Failure {
                criterion,
                suite,
                test,
                outcome,
                at,
            })
            .collect()
    }
}
