// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A reference model of "which recorded tests still count" (FR-030) and of the
//! verdict the audit gives from them (FR-032).
//!
//! It is written from the text of the two requirements and from nothing else,
//! so that a mistake in the product is not repeated here. It favours the
//! shortest statement of a rule over speed. Do not change it to agree with the
//! product: change it only when the text says something else.
//!
//! Where the text has two readings, the model gives [`Open`] and no answer.

use std::collections::{BTreeMap, BTreeSet};

/// A place where the text does not decide the case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Open {
    /// OQ-1: one run reports the test's name for several files, and the stored
    /// files do not say which of them is the stored test, or its namesake is
    /// the one that failed.
    NameTwiceInOneRun,
    /// OQ-2: the result names an unread file, and the test was last found in
    /// another file that still holds it.
    NamedFileUnread,
    /// OQ-3: the result names a readable file without the test, the stored
    /// file is unread, and a namesake exists.
    StoredFileUnread,
    /// OQ-4: whether another suite's test is the same one, when several tagged
    /// tests have its name and one of them is in the recorded test's file.
    WhichNamesake,
    /// OQ-5: whether a result without a trace id joins a criterion through a
    /// source test that carries only the id of a test case.
    JoinByTestCaseTag,
    /// OQ-6: whether a namesake without the criterion's tag makes the join of
    /// a result without a path ambiguous.
    AmbiguousWithUntagged,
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
        (Some(Origin::Absent), _) | (_, Now::Tagged) => None,
        (Some(Origin::Tagged), Now::Untagged) => Some(Reason::TagRemoved),
        (Some(Origin::Untagged), Now::Untagged) => None,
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

/// The tests of a binding.
type Tests = BTreeMap<String, Stored>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) criteria: Vec<Criterion>,
    pub(crate) source: Vec<File>,
    pub(crate) runs: Vec<Run>,
    /// By criterion and suite.
    pub(crate) bindings: BTreeMap<(String, String), Tests>,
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
            bindings: BTreeMap::new(),
        }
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
            Step::DropRuns(suite) => self.runs.retain(|run| run.suite != *suite),
            Step::Gc => {
                let all = self.runs.clone();
                self.runs.retain(|run| {
                    !all.iter()
                        .any(|other| other.suite == run.suite && other.at > run.at)
                });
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

    /// "Test now, by its own file while that is unread."
    ///
    /// `named` is the file that the result names and `stored` the files in
    /// which the test was last found.
    fn test_now(
        &self,
        criterion: &Criterion,
        test: &str,
        named: Option<&str>,
        stored: &BTreeSet<String>,
    ) -> Result<Now, Open> {
        let by_name = self.state_in(criterion, test, &self.holders(test));
        let by_stored = self.state_in(criterion, test, stored);
        let stored_unread = stored.iter().any(|path| self.is_unread(path));
        match named {
            // "A test name is matched together with its file when the result has
            // a path and that file still holds the test".
            Some(path) if self.is_held_by(test, path) => {
                Ok(self.state_in(criterion, test, &BTreeSet::from([path.to_owned()])))
            }
            // "While it is unread, a test of the same name in another file does
            // not take its place. Only when another file of the same test still
            // holds it does that file decide."
            Some(path) if self.is_unread(path) => {
                if by_stored == Now::Gone || stored.contains(path) {
                    Ok(by_stored)
                } else {
                    Err(Open::NamedFileUnread)
                }
            }
            Some(_) if stored_unread && by_name != by_stored => Err(Open::StoredFileUnread),
            None if stored_unread => Ok(by_stored),
            // "otherwise the name alone decides".
            _ => Ok(by_name),
        }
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
    /// stored test was last found in it."
    fn unread_matters(&self, criterion: &Criterion, stored: &Stored) -> bool {
        self.may_hide_tag(criterion) || stored.files.iter().any(|path| self.is_unread(path))
    }

    // ---- runs -------------------------------------------------------------

    pub(crate) fn newest(&self, suite: &str) -> Option<&Run> {
        self.runs
            .iter()
            .filter(|run| run.suite == suite)
            .max_by_key(|run| run.at)
    }

    /// The entries of the newest run that report this stored test.
    fn entries_of<'a>(
        run: &'a Run,
        test: &str,
        files: &BTreeSet<String>,
    ) -> Result<Vec<&'a Entry>, Open> {
        let named: Vec<_> = run
            .entries
            .iter()
            .filter(|entry| entry.test == test)
            .collect();
        let paths: BTreeSet<_> = named.iter().map(|entry| entry.path.as_ref()).collect();
        if paths.len() < 2 {
            return Ok(named);
        }
        // Two tests with one name in two files are two tests (FR-032): the
        // stored one is the one in the file where it was found.
        // An entry without a path beside one with a path says nothing about it.
        if paths.contains(&None) {
            return Err(Open::NameTwiceInOneRun);
        }
        let mut own_paths = paths
            .into_iter()
            .flatten()
            .filter(|path| files.contains(*path));
        let (Some(own), None) = (own_paths.next(), own_paths.next()) else {
            return Err(Open::NameTwiceInOneRun);
        };
        let (mine, others): (Vec<_>, Vec<_>) = named
            .into_iter()
            .partition(|entry| entry.path.as_ref() == Some(own));
        let failed = |entries: &[&Entry]| entries.iter().any(|entry| entry.outcome.failed());
        if failed(&others) && !failed(&mine) {
            return Err(Open::NameTwiceInOneRun);
        }
        Ok(mine)
    }

    /// The criteria that an entry speaks to, and its ids that name none.
    fn join(&self, entry: &Entry) -> Result<(BTreeSet<String>, BTreeSet<String>), Open> {
        let mut criteria = BTreeSet::new();
        let mut unmatched = BTreeSet::new();
        for id in &entry.traces {
            // "A direct obligation id wins"; a test case binds every criterion
            // whose row names it.
            let named: Vec<_> = if self.criteria.iter().any(|c| c.id == *id) {
                vec![id.clone()]
            } else {
                self.criteria
                    .iter()
                    .filter(|c| c.test_cases.contains(id))
                    .map(|c| c.id.clone())
                    .collect()
            };
            if named.is_empty() {
                unmatched.insert(id.clone());
            }
            criteria.extend(named);
        }
        // "The store SHALL join a run entry to a declared symbol by the entry's
        // path and qualified name."
        let mut holders = self.holders(&entry.test);
        if let Some(path) = &entry.path {
            holders.retain(|holder| holder == path);
        }
        for criterion in &self.criteria {
            if criteria.contains(&criterion.id) {
                continue;
            }
            let carriers = holders
                .iter()
                .filter_map(|path| self.file(path)?.tests.get(&entry.test))
                .filter(|tags| tags.iter().any(|id| criterion.is_named_by(id)))
                .collect::<Vec<_>>();
            let [tags] = carriers.as_slice() else {
                // No symbol, or symbols in more than one file: joined to none.
                continue;
            };
            if holders.len() > 1 {
                return Err(Open::AmbiguousWithUntagged);
            }
            if !tags.contains(&criterion.id) {
                return Err(Open::JoinByTestCaseTag);
            }
            criteria.insert(criterion.id.clone());
        }
        Ok((criteria, unmatched))
    }

    // ---- recording ----------------------------------------------------------

    fn record(&mut self, run: &Run) -> Result<Recorded, Open> {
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
        // The passes of this run, by criterion and test, with the file named.
        let mut passes: BTreeMap<(String, String), Option<String>> = BTreeMap::new();
        for entry in &run.entries {
            let (criteria, unknown) = self.join(entry)?;
            unmatched.extend(unknown);
            if entry.outcome != Outcome::Pass {
                continue;
            }
            for criterion in criteria {
                let before = passes.insert((criterion, entry.test.clone()), entry.path.clone());
                if before.is_some_and(|path| path != entry.path) {
                    return Err(Open::NameTwiceInOneRun);
                }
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
                    let stays = passes.contains_key(&(id.clone(), test.clone()))
                        || next.unread_matters(criterion, stored)
                        || !matches!(
                            next.judge(criterion, suite, test, stored)?,
                            Judgement::Out(_)
                        );
                    if !stays {
                        leaving.insert(test.clone());
                    }
                }
                tests.retain(|test, _| !leaving.contains(test));
            }
        }
        for ((id, test), path) in passes {
            let criterion = next.criterion(&id);
            let stored = next.origin(criterion, &run.suite, &test, path.as_deref(), again)?;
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
        named: Option<&str>,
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
            Now::Gone if self.unread_matters(criterion, &stored) => return Ok(stored),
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
        let files = match named {
            Some(path) if self.is_held_by(test, path) => BTreeSet::from([path.to_owned()]),
            _ => self.holders(test),
        };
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
        named: Option<&str>,
        suite: &str,
        stored: &Stored,
    ) -> Result<bool, Open> {
        let holds = |path: &str| self.is_unread(path) || self.is_held_by(test, path);
        let Some(recorded) = named.filter(|path| holds(path)) else {
            return Ok(true);
        };
        let theirs = match self.newest(suite) {
            Some(run) => Self::entries_of(run, test, &stored.files)?
                .first()
                .and_then(|entry| entry.path.as_deref()),
            None => None,
        };
        if let Some(theirs) = theirs {
            return Ok(!holds(theirs) || theirs == recorded);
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

    /// The table for one stored test.
    fn judge(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        stored: &Stored,
    ) -> Result<Judgement, Open> {
        self.facts(criterion, suite, test, stored).map(judge)
    }

    pub(crate) fn facts(
        &self,
        criterion: &Criterion,
        suite: &str,
        test: &str,
        stored: &Stored,
    ) -> Result<Facts, Open> {
        let entries = match self.newest(suite) {
            Some(run) => Some(Self::entries_of(run, test, &stored.files)?),
            None => None,
        };
        let newest = match &entries {
            None => Newest::NoRecord,
            Some(entries) if entries.iter().any(|entry| entry.outcome.failed()) => Newest::Failed,
            Some(_) => Newest::NotFailed,
        };
        let named = entries
            .iter()
            .flatten()
            .find_map(|entry| entry.path.as_deref());
        Ok(Facts {
            origin: stored.origin,
            now: self.test_now(criterion, test, named, &stored.files)?,
            elsewhere: self.is_tagged_somewhere(criterion),
            unread: self.unread_matters(criterion, stored),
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
        let verdicts = self
            .criteria
            .iter()
            .map(|c| Ok((c.id.clone(), self.verdict(&c.id, &counted, &unbacked)?)))
            .collect::<Result<_, Open>>()?;
        Ok(Report {
            verdicts,
            counted,
            unbacked,
            failures: self.failures()?,
        })
    }

    fn verdict(
        &self,
        id: &str,
        counted: &BTreeSet<Triple>,
        unbacked: &BTreeSet<Unbacked>,
    ) -> Result<Verdict, Open> {
        // In suite and then test order, bytewise.
        let mut bound = counted.iter().filter(|triple| triple.0 == id).peekable();
        if bound.peek().is_none() {
            let undecided = unbacked
                .iter()
                .any(|item| item.criterion == id && !item.reason.withdrawn());
            return Ok(if undecided {
                Verdict::NotEvaluated
            } else {
                Verdict::Undischarged
            });
        }
        let mut passed = false;
        for (_, suite, test) in bound {
            // The first stale suite, and in it the first failing test, decides.
            let Some(run) = self.newest(suite) else {
                return Ok(Verdict::Stale(Cause::MissingRun));
            };
            let stored = self
                .bindings
                .get(&(id.to_owned(), suite.clone()))
                .and_then(|tests| tests.get(test))
                .cloned()
                .unwrap_or_default();
            let entries = Self::entries_of(run, test, &stored.files)?;
            if entries.iter().any(|entry| entry.outcome.failed()) {
                return Ok(Verdict::Stale(Cause::FailedRun));
            }
            passed |= entries.iter().any(|entry| entry.outcome == Outcome::Pass);
        }
        // "Evidence is vacuous only when every symbol in every suite was
        // skipped or absent."
        Ok(if passed {
            Verdict::Healthy
        } else {
            Verdict::Vacuous
        })
    }

    /// `recordedFailures`: "a failure stands until a later run of the same
    /// suite passes the same symbol", at the same path when both have one.
    fn failures(&self) -> Result<BTreeSet<Failure>, Open> {
        let mut latest: BTreeMap<Triple, (u32, Outcome)> = BTreeMap::new();
        for run in &self.runs {
            for entry in run.entries.iter().filter(|entry| entry.outcome.failed()) {
                let superseded = self
                    .runs
                    .iter()
                    .filter(|later| later.suite == run.suite && later.at > run.at)
                    .flat_map(|later| &later.entries)
                    .any(|pass| {
                        pass.outcome == Outcome::Pass
                            && pass.test == entry.test
                            && (pass.path.is_none()
                                || entry.path.is_none()
                                || pass.path == entry.path)
                    });
                if superseded {
                    continue;
                }
                for criterion in self.join(entry)?.0 {
                    let item = latest
                        .entry((criterion, run.suite.clone(), entry.test.clone()))
                        .or_insert((run.at, entry.outcome));
                    // The latest one, and `error` before `fail` at one instant.
                    *item = (*item).max((run.at, entry.outcome));
                }
            }
        }
        Ok(latest
            .into_iter()
            .map(|((criterion, suite, test), (at, outcome))| Failure {
                criterion,
                suite,
                test,
                outcome,
                at,
            })
            .collect())
    }
}
