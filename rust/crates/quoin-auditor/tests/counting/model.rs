// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A reference model of "which recorded tests still count" (FR-030) and of the
//! verdict the audit gives from them (FR-032).
//!
//! It is written from the text of the two requirements, not from the product, so
//! that a mistake in the product is not repeated here. It favours the shortest
//! statement of a rule over speed. Do not change it to agree with the product:
//! change it only when the text says something else.
//!
//! Where the text has two readings, the model gives [`Open`] and no answer.

use std::collections::{BTreeMap, BTreeSet};

/// The folder that holds the repository when results are recorded.
pub(crate) const ROOT: &str = "/repo";

/// A place where the text does not decide the case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Open {
    /// OQ-1: results that name several files of the test say different things
    /// about its tag.
    NameTwiceInOneRun,
    /// Whether garbage collection deleted the run that is recorded again, or one that
    /// a later run is judged with. Only the names of the runs that it must keep are
    /// given (FR-030-AC-53 to AC-56).
    CollectedRun,
    /// Whether a pass that no recording bound, and that names a file in which no
    /// test of the name was found, is ambiguous for a test of the name in another file. The lines
    /// that choose the files speak of a bound test only.
    UnboundInAnotherFile,
    /// OQ-4: whether another suite's test of that name is the same test.
    WhichNamesake,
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
    /// The results do not say which test of the name ran.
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

/// The file that a result names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    Unnamed,
    /// A path relative to the repository, or one that means no file of it.
    File(String),
    /// The path fits several files, or does not tell its folder.
    Unclear,
}

/// What the results of one name say about their files.
struct Said {
    named: BTreeSet<String>,
    /// The files of the results that state the criterion.
    stating: BTreeSet<String>,
    /// Whether a result states the criterion, with or without a file.
    is_stated: bool,
}

/// What one run says about one bound test.
#[derive(Default)]
struct Results<'a> {
    /// The results that are of the test and not ambiguous.
    own: Vec<&'a Entry>,
    ambiguous: Vec<&'a Entry>,
    /// The files of the test that the run names.
    named: BTreeSet<String>,
    /// The bound test is gone, whatever a test of the same name says.
    gone: bool,
    /// "What was not read is never taken for absent."
    unread: bool,
}

impl Results<'_> {
    fn has_own_failure(&self) -> bool {
        self.own.iter().any(|entry| entry.outcome.failed())
    }

    fn has_failed(&self) -> bool {
        self.has_own_failure() || self.ambiguous.iter().any(|entry| entry.outcome.failed())
    }

    fn has_passed(&self) -> bool {
        self.own.iter().any(|entry| entry.outcome == Outcome::Pass)
    }

    /// The last line of the table of results: "an ambiguous one passed".
    fn is_undecided(&self) -> bool {
        let mut ambiguous = self.ambiguous.iter();
        !self.has_failed()
            && !self.has_passed()
            && ambiguous.any(|entry| entry.outcome == Outcome::Pass)
    }
}

/// The mark in the stored files for an ambiguous pass or skip of the newest run.
fn mark(entry: &Entry) -> String {
    format!("?{}", entry.path.as_deref().unwrap_or_default())
}

fn is_mark(file: &str) -> bool {
    file.starts_with('?')
}

/// With `\` as `/`, and `.` and `..` resolved.
fn normal(path: &str) -> String {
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
    parts.join("/")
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
    /// Those of `collected` that nothing can have asked `gc` to keep, so that they are
    /// gone for every run that is recorded later (FR-030-AC-54).
    deleted: BTreeSet<(String, u32)>,
    /// The suite and instant of the runs recorded after a `gc` of their suite.
    late: BTreeSet<(String, u32)>,
    /// The failed entries, by suite, instant and number, that a later run had passed
    /// at a `gc` that need not keep their run, and whether nothing asks to keep it. Such a one is not listed
    /// again, "if its run was deleted" (FR-030-AC-54).
    ended: BTreeMap<(String, u32, usize), bool>,
    /// The suite, instant and test of the results that no longer say which files the
    /// test had, if `gc` deleted their run.
    forgotten: BTreeSet<(String, u32, String)>,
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
            collected: BTreeSet::new(),
            deleted: BTreeSet::new(),
            late: BTreeSet::new(),
            ended: BTreeMap::new(),
            forgotten: BTreeSet::new(),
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
            Step::DropRuns(suite) => {
                self.runs.retain(|run| run.suite != *suite);
                self.collected.retain(|(other, _)| other != suite);
                self.deleted.retain(|(other, _)| other != suite);
                self.late.retain(|(other, _)| other != suite);
                self.ended.retain(|(other, ..), _| other != suite);
                self.forgotten.retain(|(other, ..)| other != suite);
            }
            Step::Gc => {
                let mut ended = Vec::new();
                let mut standing = BTreeSet::new();
                let mut kept: BTreeSet<_> = self.newest_runs().collect();
                for run in &self.runs {
                    for (number, entry) in run.entries.iter().enumerate() {
                        let key = (run.suite.clone(), run.at, number);
                        if !entry.outcome.failed() || self.ended.get(&key) == Some(&true) {
                            continue;
                        }
                        if self.is_ended(run, entry)? {
                            ended.push((key, run));
                        } else {
                            standing.insert((&run.suite, &entry.test));
                            if !self.fails_again(run, entry) {
                                kept.insert((&run.suite, run.at));
                            }
                        }
                    }
                }
                // "For each test with a failure in a kept run it also keeps the latest
                // run of each file that the results of the test name" (FR-030-AC-53).
                let is_kept = |run: &Run| kept.contains(&(&run.suite, run.at));
                let judged = self.runs.iter().filter(|run| is_kept(run)).flat_map(|run| {
                    let failed = run.entries.iter().filter(|entry| entry.outcome.failed());
                    failed.map(|entry| (&run.suite, &entry.test))
                });
                let judged: BTreeSet<_> = judged.chain(standing.iter().copied()).collect();
                let ended = ended.into_iter().filter(|(_, run)| !is_kept(run));
                let ended: Vec<_> = ended
                    .map(|(key, run)| (key, !self.may_be_kept(run, &standing)))
                    .collect();
                let forgotten = self.runs.iter().flat_map(|run| {
                    let is_older = |newest: &Run| newest.at > run.at;
                    let is_older = self.newest(&run.suite).is_some_and(is_older);
                    let tests = run.entries.iter().map(|entry| &entry.test);
                    let tests = tests.filter(|test| !judged.contains(&(&run.suite, *test)));
                    tests
                        .filter(move |_| is_older)
                        .map(|test| (run.suite.clone(), run.at, test.clone()))
                });
                let forgotten: Vec<_> = forgotten.collect();
                let entries = self.runs.iter().flat_map(|run| {
                    let entries = run.entries.iter();
                    entries.map(move |entry| (&run.suite, entry))
                });
                let failed: BTreeSet<_> = entries
                    .filter(|(_, entry)| entry.outcome.failed())
                    .map(|(suite, entry)| (suite, &entry.test))
                    .collect();
                let deleted = self.runs.iter().filter(|run| !self.can_stay(run, &failed));
                let deleted: Vec<_> = deleted.map(|run| (run.suite.clone(), run.at)).collect();
                self.deleted.extend(deleted);
                self.ended.extend(ended);
                self.forgotten.extend(forgotten);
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
            return Ok(Now::Gone);
        }
        if stored.iter().any(|path| self.is_unread(path)) {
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

    /// The file that a result of this test names.
    fn place(&self, path: Option<&String>, test: &str) -> Place {
        let Some(given) = path else {
            return Place::Unnamed;
        };
        if self.file(given).is_some() {
            return Place::File(given.clone());
        }
        if given.starts_with("**/") {
            return Place::Unclear;
        }
        let path = normal(given);
        let under_root = path.strip_prefix(ROOT).and_then(|it| it.strip_prefix('/'));
        let relative = under_root.unwrap_or(&path);
        if !relative.starts_with('/') {
            return Place::File(relative.to_owned());
        }
        let fits = |file: &&File| path.ends_with(&format!("/{}", file.path));
        let of_name = |file: &&File| !file.read() || file.holds(test);
        let mut found = self.source.iter().filter(fits).filter(of_name);
        match (found.next(), found.next()) {
            (None, _) => Place::File(path),
            (Some(file), None) => {
                let mut others = self.source.iter().filter(fits);
                if others.any(|other| other.path.len() > file.path.len()) {
                    Place::Unclear
                } else {
                    Place::File(file.path.clone())
                }
            }
            (Some(_), Some(_)) => Place::Unclear,
        }
    }

    fn tagged_holders(&self, criterion: &Criterion, test: &str) -> BTreeSet<String> {
        let mut holders = self.holders(test);
        holders.retain(|path| {
            self.state_in(criterion, test, &BTreeSet::from([path.clone()])) == Now::Tagged
        });
        holders
    }

    /// The five lines that choose the files of the bound test from those that the
    /// results name, with the number of the line.
    fn files_of_the_test(
        &self,
        criterion: &Criterion,
        test: &str,
        stored: &BTreeSet<String>,
        said: &Said,
    ) -> (u8, BTreeSet<String>) {
        let Said { named, stating, .. } = said;
        let holders = self.holders(test);
        let tagged = self.tagged_holders(criterion, test);
        let pick = |fits: &dyn Fn(&String) -> bool| -> BTreeSet<String> {
            named.iter().filter(|path| fits(path)).cloned().collect()
        };
        let first = pick(&|path| tagged.contains(path) || stating.contains(path));
        if !first.is_empty() {
            return (1, first);
        }
        if stored.is_disjoint(&tagged) {
            let second = pick(&|path| stored.contains(path));
            let left = pick(&|path| stored.contains(path) && !holders.contains(path));
            if !tagged.is_empty() && !left.is_empty() {
                return (2, left);
            }
            if !second.is_empty() {
                return (2, second);
            }
        }
        let third = pick(&|path| {
            let is_another_tests = self.file(path).is_some_and(File::read)
                && !holders.is_empty()
                && !stored.is_empty();
            !holders.contains(path) && !path.starts_with("..") && !is_another_tests
        });
        if !third.is_empty() {
            return (3, third);
        }
        if !stored.is_empty() || said.is_stated {
            return (4, BTreeSet::new());
        }
        (5, named.clone())
    }

    /// "Which result belongs to a bound test", for a test with these stored files.
    fn results_of<'a>(
        &self,
        run: &'a Run,
        criterion: &Criterion,
        test: &str,
        files: &BTreeSet<String>,
    ) -> Results<'a> {
        let (marks, stored): (BTreeSet<_>, BTreeSet<_>) =
            files.iter().cloned().partition(|file| is_mark(file));
        let holders = self.holders(test);
        let tagged = self.tagged_holders(criterion, test);
        let entries: Vec<_> = run
            .entries
            .iter()
            .filter(|entry| entry.test == test)
            .map(|entry| {
                let place = self.place(entry.path.as_ref(), test);
                (entry, place, self.states(entry, criterion))
            })
            .collect();
        let paths = |wanted: Option<bool>| -> BTreeSet<String> {
            let of_kind = entries
                .iter()
                .filter(|(_, _, states)| wanted.is_none_or(|wanted| wanted == *states));
            of_kind
                .filter_map(|(_, place, _)| match place {
                    Place::File(path) => Some(path.clone()),
                    Place::Unnamed | Place::Unclear => None,
                })
                .collect()
        };
        let said = Said {
            named: paths(None),
            stating: paths(Some(true)),
            is_stated: entries.iter().any(|(_, _, states)| *states),
        };
        let (line, chosen) = self.files_of_the_test(criterion, test, &stored, &said);
        let Said {
            named,
            stating,
            is_stated,
        } = said;
        // "It is not the only one that fits": for line 2 also a stored file that no
        // result names and that holds the name.
        let is_other_stored = |path: &String| holders.contains(path) && !chosen.contains(path);
        let is_left = chosen.iter().all(|path| !holders.contains(path)) && !tagged.is_empty();
        // "When the test of line 2 or 3 moved, the one that carries the criterion now
        // is the one that moved"; for line 3 while at most one holder has no result.
        let is_moved =
            is_left && (line == 2 || (line == 3 && holders.difference(&named).count() <= 1));
        let fits_more =
            chosen.len() > 1 || (line == 2 && !is_left && stored.iter().any(is_other_stored));

        let was_read = |path: &String| !self.is_unread(path) && !holders.contains(path);
        let did_not_move =
            (!is_stated && named.is_disjoint(&stored)) || holders.is_subset(&paths(Some(false)));
        let gone = !stored.is_empty()
            && !holders.is_empty()
            && stored.iter().all(was_read)
            && tagged.is_empty()
            && did_not_move;

        let mut candidates = Vec::new();
        let mut results = Results {
            gone,
            ..Results::default()
        };
        for (entry, place, states) in &entries {
            let (entry, states) = (*entry, *states);
            let belongs = match place {
                Place::Unnamed | Place::Unclear => !gone,
                Place::File(path) if gone => stored.contains(path),
                Place::File(path) => chosen.contains(path),
            };
            let is_blamed = entry.outcome.failed()
                && matches!(place, Place::File(path)
                    if stored.contains(path) || tagged.contains(path));
            if states || is_blamed {
                results.own.push(entry);
            } else if belongs {
                candidates.push((entry, place));
            }
        }
        // "The run both passed and skipped it": the run, so every result of the name.
        let has = |outcome| entries.iter().any(|(entry, _, _)| entry.outcome == outcome);
        let is_mixed = has(Outcome::Pass) && has(Outcome::Skip);
        let is_nowhere_and_unclear = holders.is_empty() && (is_stated || is_mixed);
        for (entry, place) in candidates {
            let is_ambiguous = is_nowhere_and_unclear
                || marks.contains(&mark(entry))
                || match place {
                    Place::Unclear => true,
                    Place::Unnamed => {
                        holders.len() > 1 || (!holders.is_empty() && self.may_be_unseen(test))
                    }
                    Place::File(path) => {
                        let is_old_file_of_several =
                            !self.is_held_by(test, path) && holders.len() > 1;
                        let is_read = self.file(path).is_some_and(File::read);
                        (line != 1 && (fits_more || (is_old_file_of_several && !is_moved)))
                            || (line == 3
                                && (!stored.is_empty() || (is_read && !holders.is_empty())))
                            || (stating.contains(path)
                                && !holders.contains(path)
                                && !stored.contains(path))
                    }
                };
            if is_ambiguous {
                results.ambiguous.push(entry);
            } else {
                results.own.push(entry);
            }
        }
        // A result of the test that names no file: the name alone decides.
        let is_nameless = entries.iter().any(|(entry, place, _)| {
            !matches!(place, Place::File(_))
                && results.own.iter().any(|own| std::ptr::eq(*own, *entry))
        });
        results.named = if is_nameless {
            BTreeSet::new()
        } else if gone {
            named.intersection(&stored).cloned().collect()
        } else if line == 4 {
            // "The stored files that still hold the test".
            stored.intersection(&holders).cloned().collect()
        } else {
            chosen
        };
        let names_unread = results.named.iter().any(|path| self.is_unread(path));
        let is_held = results.named.iter().any(|path| holders.contains(path));
        let names_other = named
            .iter()
            .any(|path| !holders.contains(path) && self.file(path).is_some_and(File::read));
        results.unread = (names_unread && !stored.is_disjoint(&holders))
            || (!is_held && names_other && stored.iter().any(|path| self.is_unread(path)));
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
        match self.place(entry.path.as_ref(), &entry.test) {
            Place::Unnamed => {}
            Place::Unclear => holders.clear(),
            Place::File(path) => holders.retain(|holder| *holder == path),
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
                continue;
            }
            if entry.path.is_none() && self.may_be_unseen(&entry.test) {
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

    /// The run with the paths that the recording finds.
    fn found(&self, run: &Run) -> Run {
        let mut run = run.clone();
        for entry in &mut run.entries {
            if let Place::File(path) = self.place(entry.path.as_ref(), &entry.test) {
                entry.path = Some(path);
            }
        }
        run
    }

    /// "A given path is the same file when it is the stored path, ends with it at
    /// a folder boundary, or means it now."
    fn is_same_run(&self, given: &Run, stored: &Run) -> bool {
        let found = self.found(given);
        let paths = given
            .entries
            .iter()
            .zip(&found.entries)
            .zip(&stored.entries);
        let same_paths =
            paths.into_iter().all(
                |((given, found), stored)| match (&given.path, &stored.path) {
                    (Some(path), Some(stored)) => {
                        path == stored
                            || normal(path).ends_with(&format!("/{stored}"))
                            || found.path.as_ref() == Some(stored)
                    }
                    (given, stored) => given == stored,
                },
            );
        let unnamed = |run: &Run| {
            let mut run = run.clone();
            run.entries.iter_mut().for_each(|entry| entry.path = None);
            run
        };
        same_paths && unnamed(given) == unnamed(stored)
    }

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
            Some(stored) if !self.is_same_run(run, stored) => return Ok(Recorded::Refused),
            occupied => occupied.is_some(),
        };
        let run = &occupied.cloned().unwrap_or_else(|| self.found(run));
        if !again && self.collected.iter().any(|(suite, _)| *suite == run.suite) {
            self.late.insert((run.suite.clone(), run.at));
        }
        let decides = !again
            && self
                .newest(&run.suite)
                .is_none_or(|newest| newest.at < run.at);

        let mut unmatched = BTreeSet::new();
        // The passes of this run, by criterion and test.
        let mut passed: BTreeSet<(String, String)> = BTreeSet::new();
        for entry in &run.entries {
            let (criteria, unknown) = self.join(entry);
            unmatched.extend(unknown);
            if entry.outcome != Outcome::Pass {
                continue;
            }
            for criterion in criteria {
                // "Such a recording also binds no new test for a result without a
                // path that does not state the criterion."
                let key = (criterion.clone(), run.suite.clone());
                let is_bound = self
                    .bindings
                    .get(&key)
                    .is_some_and(|tests| tests.contains_key(&entry.test));
                let states = self.states(entry, self.criterion(&criterion));
                if again && entry.path.is_none() && !states && !is_bound {
                    continue;
                }
                passed.insert((criterion, entry.test.clone()));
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
                for stored in tests.values_mut() {
                    stored.files.retain(|file| !is_mark(file));
                }
                let criterion = next.criterion(id);
                let mut leaving = BTreeSet::new();
                for (test, stored) in &*tests {
                    let stays = passed.contains(&(id.clone(), test.clone()))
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
        for (id, test) in passed {
            let criterion = next.criterion(&id);
            let mut stored = next.origin(criterion, run, &test, again)?;
            let own = bindings.get(&(id.clone(), run.suite.clone()));
            if let Some(own) = own.and_then(|tests| tests.get(&test)) {
                let marks = own.files.iter().filter(|file| is_mark(file));
                stored.files.extend(marks.cloned());
            }
            bindings
                .entry((id, run.suite.clone()))
                .or_default()
                .insert(test, stored);
        }
        // "A criterion whose last test leaves has no evidence."
        bindings.retain(|_, tests| !tests.is_empty());
        if !again {
            next.write_marks(&run.suite, decides, &self.bindings, &mut bindings);
        }
        next.bindings = bindings;
        *self = next;
        Ok(Recorded::Accepted { unmatched })
    }

    /// Mark the ambiguous passes and skips of the newest run in the stored files.
    fn write_marks(
        &self,
        suite: &str,
        decides: bool,
        before: &BTreeMap<(String, String), Tests>,
        bindings: &mut BTreeMap<(String, String), Tests>,
    ) {
        let Some(newest) = self.newest(suite) else {
            return;
        };
        for (key, tests) in bindings.iter_mut().filter(|(key, _)| key.1 == suite) {
            let criterion = self.criterion(&key.0);
            for (test, stored) in tests {
                let was_bound = before
                    .get(key)
                    .is_some_and(|tests| tests.contains_key(test));
                let ambiguous: Vec<_> = if decides || was_bound {
                    self.results_of(newest, criterion, test, &stored.files)
                        .ambiguous
                } else {
                    // "That run did not bind the test."
                    let of_test = newest.entries.iter().filter(|entry| entry.test == *test);
                    of_test
                        .filter(|entry| !self.states(entry, criterion))
                        .collect()
                };
                let unfailed = ambiguous.iter().filter(|entry| !entry.outcome.failed());
                stored.files.extend(unfailed.map(|entry| mark(entry)));
            }
        }
    }

    /// The table "The origin that a recording stores", with the files.
    fn origin(
        &self,
        criterion: &Criterion,
        run: &Run,
        test: &str,
        again: bool,
    ) -> Result<Stored, Open> {
        let suite = run.suite.as_str();
        let mut own = self
            .bindings
            .get(&(criterion.id.clone(), suite.to_owned()))
            .and_then(|tests| tests.get(test))
            .cloned()
            .unwrap_or_default();
        let results = again.then(|| self.results_of(run, criterion, test, &own.files));
        own.files.retain(|file| !is_mark(file));
        if let Some(results) = results {
            // "Recording a stored run again keeps every stored origin and all
            // stored files, stores an origin for a test that has none only when
            // the test carries the tag now."
            let is_found = !results.unread && !results.gone;
            let now = self.test_now(criterion, test, &results.named, &own.files)?;
            let origin = own
                .origin
                .or((is_found && now == Now::Tagged).then_some(Origin::Tagged));
            return Ok(Stored { origin, ..own });
        }

        // "Stored before" looks at every suite that binds this test.
        let mut origins = BTreeSet::from([own.origin]);
        let mut files = own.files.clone();
        // "The file of the test being recorded is the one that its result names. It is
        // not known when one of its own results names no file."
        let here = self
            .results_of(run, criterion, test, &BTreeSet::new())
            .named;
        for ((id, other), tests) in &self.bindings {
            let Some(stored) = tests.get(test) else {
                continue;
            };
            if id != &criterion.id || other == suite {
                continue;
            }
            if self.same_test(criterion, test, &here, other, stored)? {
                origins.insert(stored.origin);
                files.extend(stored.files.iter().filter(|file| !is_mark(file)).cloned());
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
        let results = self.results_of(run, criterion, test, &stored.files);
        // "A recording that does not find it keeps the files if the origin stays
        // `tagged` or `untagged`, and stores none otherwise."
        let mut as_before = stored.clone();
        if !matches!(before, Some(Origin::Tagged | Origin::Untagged)) {
            as_before.files.clear();
        }
        // A recording that cannot read what it needs does not find the test.
        if results.unread {
            return Ok(as_before);
        }
        let now = if results.gone {
            Now::Gone
        } else {
            self.test_now(criterion, test, &results.named, &stored.files)?
        };
        let found = match now {
            Now::Tagged => Origin::Tagged,
            Now::Untagged if was_tagged => Origin::Tagged,
            Now::Untagged => Origin::Untagged,
            Now::Gone if self.unread_matters(criterion, &stored, &results.named) => {
                return Ok(as_before);
            }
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
        // "The files that its results name and that hold the test. When there is none,
        // and for a result without a path, also every file in which a test of the name
        // carries the criterion, or that holds the name when none carries it."
        let own = results.own.iter();
        let places: Vec<_> = own
            .map(|entry| self.place(entry.path.as_ref(), test))
            .collect();
        let held = places.iter().filter_map(|place| match place {
            Place::File(path) if self.is_held_by(test, path) => Some(path.clone()),
            _ => None,
        });
        let mut files: BTreeSet<_> = held.collect();
        if files.is_empty() || !places.iter().all(|it| matches!(it, Place::File(_))) {
            let tagged = self.tagged_holders(criterion, test);
            files.extend(if tagged.is_empty() {
                self.holders(test)
            } else {
                tagged
            });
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
        let tagged = self.tagged_holders(criterion, test);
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
            Judgement::Counts if results.unread => Judgement::Out(Reason::SourceUnreadable),
            Judgement::Stays(None) if results.unread => {
                Judgement::Stays(Some(Reason::SourceUnreadable))
            }
            Judgement::Counts if results.is_undecided() => Judgement::Out(Reason::SeveralTests),
            Judgement::Stays(None) if !results.has_own_failure() => {
                Judgement::Stays(Some(Reason::SeveralTests))
            }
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
        let mut files = stored.files.clone();
        files.retain(|file| !is_mark(file));
        Ok(Facts {
            origin: stored.origin,
            now: if results.gone {
                Now::Gone
            } else {
                self.test_now(criterion, test, named, &files)?
            },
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
        unbacked.extend(self.unbound_and_undecided()?);
        let failures = self.failures()?;
        let mut verdicts = BTreeMap::new();
        for criterion in &self.criteria {
            let verdict = self.verdict(criterion, &counted, &unbacked, &failures);
            verdicts.insert(criterion.id.clone(), verdict);
        }
        Ok(Report {
            verdicts,
            counted,
            unbacked,
            failures,
        })
    }

    /// "A passing result that is ambiguous for a criterion and that no recording
    /// bound is listed in the same way" (FR-030-AC-57).
    fn unbound_and_undecided(&self) -> Result<BTreeSet<Unbacked>, Open> {
        let suites: BTreeSet<_> = self.runs.iter().map(|run| run.suite.as_str()).collect();
        let mut found = BTreeSet::new();
        for run in suites.into_iter().filter_map(|suite| self.newest(suite)) {
            for criterion in &self.criteria {
                let bound = self
                    .bindings
                    .get(&(criterion.id.clone(), run.suite.clone()));
                let tests: BTreeSet<_> = run.entries.iter().map(|entry| &entry.test).collect();
                for test in tests {
                    if bound.is_some_and(|tests| tests.contains_key(test))
                        || self.tagged_holders(criterion, test).is_empty()
                    {
                        continue;
                    }
                    let results = self.results_of(run, criterion, test, &BTreeSet::new());
                    let passes = results.ambiguous.iter();
                    let mut passes = passes
                        .filter(|entry| entry.outcome == Outcome::Pass)
                        .peekable();
                    let is_elsewhere = |entry: &&Entry| {
                        entry.test == *test
                            && entry.outcome == Outcome::Pass
                            && !self.states(entry, criterion)
                            && matches!(self.place(entry.path.as_ref(), test),
                                Place::File(path) if !self.is_held_by(test, &path))
                    };
                    if passes.peek().is_none()
                        && self.holders(test).len() > 1
                        && run.entries.iter().any(|it| is_elsewhere(&it))
                    {
                        return Err(Open::UnboundInAnotherFile);
                    }
                    if passes.peek().is_some() {
                        if passes.all(|entry| {
                            matches!(self.place(entry.path.as_ref(), test), Place::File(_))
                        }) {
                            return Err(Open::UnboundInAnotherFile);
                        }
                        found.insert(Unbacked {
                            criterion: criterion.id.clone(),
                            suite: run.suite.clone(),
                            test: test.clone(),
                            reason: Reason::SeveralTests,
                            failed: false,
                        });
                    }
                }
            }
        }
        Ok(found)
    }

    fn verdict(
        &self,
        criterion: &Criterion,
        counted: &BTreeSet<Triple>,
        unbacked: &BTreeSet<Unbacked>,
        failures: &BTreeSet<Failure>,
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
        if failures.iter().any(|failure| failure.criterion == *id) {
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
        match self.place(entry.path.as_ref(), &entry.test) {
            Place::Unnamed => None,
            Place::Unclear => entry.path.clone(),
            Place::File(path) => Some(path),
        }
    }

    /// Whether a later pass of the suite ends a failure of this file (FR-032-AC-25).
    ///
    /// "When both entries carry a path, only a pass at the same path counts. While
    /// the history names several files for the name, a pass or a failure without a
    /// path matches no other entry." Passes and failures name files, skips do not.
    ///
    /// Open when that rests on the files of a run that `gc` may have deleted.
    fn is_ended(&self, failed: &Run, failure: &Entry) -> Result<bool, Open> {
        let (suite, at, test) = (&failed.suite, failed.at, &failure.test);
        let file = self.file_of(failure);
        let runs = self.runs.iter().filter(|run| run.suite == *suite);
        let results: Vec<_> = runs
            .filter(|run| !self.deleted.contains(&(run.suite.clone(), run.at)))
            .flat_map(|run| run.entries.iter().map(move |entry| (run.at, entry)))
            .filter(|(_, entry)| entry.test == *test && entry.outcome != Outcome::Skip)
            .map(|(at, entry)| (at, entry.outcome, self.file_of(entry)))
            .collect();
        let is_kept = |at| {
            let result = (suite.clone(), at, test.clone());
            !self.forgotten.contains(&result)
        };
        let named = results.iter().filter_map(|it| Some((it.0, it.2.as_ref()?)));
        let files: BTreeSet<_> = named.clone().map(|(_, file)| file).collect();
        let kept = named.filter(|(at, _)| is_kept(*at)).map(|(_, file)| file);
        let kept: BTreeSet<_> = kept.collect();
        let mut later = results
            .iter()
            .filter(|(later, outcome, _)| *later > at && *outcome == Outcome::Pass);
        let same = |passed: &Option<String>| passed.is_some() && *passed == file;
        // A run recorded after `gc` is judged on the runs that are left. Open while every
        // pass that could end its failure is in a run that `gc` may have deleted.
        if self.late.contains(&(suite.clone(), at)) {
            let alone = files.len() <= 1;
            let ending = later.clone().filter(|(.., passed)| {
                same(passed) || alone && (passed.is_none() || file.is_none())
            });
            let is_gone = |later: u32| self.collected.contains(&(suite.clone(), later));
            let mut ending = ending.map(|(later, ..)| *later).peekable();
            if ending.peek().is_some() && ending.all(is_gone) {
                return Err(Open::CollectedRun);
            }
        }
        if later.clone().any(|(.., passed)| same(passed)) {
            return Ok(true);
        }
        if !later.any(|(.., passed)| passed.is_none() || file.is_none()) {
            return Ok(false);
        }
        if files.len() > 1 && kept.len() <= 1 {
            return Err(Open::CollectedRun);
        }
        Ok(files.len() <= 1)
    }

    /// The suite and instant of the newest run of each suite, which `gc` keeps.
    fn newest_runs(&self) -> impl Iterator<Item = (&String, u32)> {
        let runs = self.runs.iter();
        let is_newest = |run: &&Run| self.newest(&run.suite).is_some_and(|it| it.at == run.at);
        runs.filter(is_newest).map(|run| (&run.suite, run.at))
    }

    /// Whether a later run holds the failure too, so that `gc` need not keep this one:
    /// "for each symbol, path and set of trace ids with a standing failure it keeps the
    /// latest failing run" (FR-030-AC-53).
    fn fails_again(&self, run: &Run, failure: &Entry) -> bool {
        let later = self.runs.iter().filter(|it| it.suite == run.suite);
        let mut later = later.filter(|it| it.at > run.at).flat_map(|it| &it.entries);
        later.any(|entry| {
            entry.outcome.failed()
                && (&entry.test, &entry.path, &entry.traces)
                    == (&failure.test, &failure.path, &failure.traces)
        })
    }

    /// Whether something can ask `gc` to keep a run: it is the newest of its suite, a
    /// test of it failed in a run of the suite or is bound, or the newest run does not
    /// pass a test for an id that this run names for it.
    fn can_stay(&self, run: &Run, failed: &BTreeSet<(&String, &String)>) -> bool {
        let Some(newest) = self.newest(&run.suite) else {
            return true;
        };
        let is_passed_again = |test: &String, id: &String| {
            newest
                .entries
                .iter()
                .any(|it| it.test == *test && it.outcome == Outcome::Pass && it.traces.contains(id))
        };
        let is_bound = |test: &String| {
            let mut bindings = self.bindings.iter();
            bindings.any(|((_, suite), tests)| *suite == run.suite && tests.contains_key(test))
        };
        newest.at == run.at
            || run.entries.iter().any(|entry| {
                let mut ids = entry.traces.iter();
                failed.contains(&(&run.suite, &entry.test))
                    || is_bound(&entry.test)
                    || !ids.all(|id| is_passed_again(&entry.test, id))
            })
    }

    /// Whether something can ask `gc` to keep an older run, one of whose failures ended.
    /// `standing` are the suites and tests with a failure that stands.
    fn may_be_kept(&self, run: &Run, standing: &BTreeSet<(&String, &String)>) -> bool {
        let is_newest = self.newest(&run.suite).is_some_and(|it| it.at == run.at);
        let is_named_later = |id: &String| {
            let later = self.runs.iter().filter(|it| it.suite == run.suite);
            let mut later = later.filter(|it| it.at > run.at).flat_map(|it| &it.entries);
            later.any(|entry| entry.traces.contains(id))
        };
        let is_bound = |test: &String| {
            let mut bindings = self.bindings.iter();
            bindings.any(|((_, suite), tests)| *suite == run.suite && tests.contains_key(test))
        };
        is_newest
            || run.entries.iter().any(|entry| {
                !entry.outcome.failed()
                    || standing.contains(&(&run.suite, &entry.test))
                    || is_bound(&entry.test)
                    || !entry.traces.iter().all(is_named_later)
            })
    }

    /// `recordedFailures`: "a failure stands until a later run of the same suite
    /// passes the same symbol".
    fn failures(&self) -> Result<BTreeSet<Failure>, Open> {
        let mut latest: BTreeMap<Triple, (u32, Outcome)> = BTreeMap::new();
        for run in &self.runs {
            for (number, entry) in run.entries.iter().enumerate() {
                if !entry.outcome.failed() {
                    continue;
                }
                let was_ended = self.ended.get(&(run.suite.clone(), run.at, number));
                if was_ended == Some(&true) || self.is_ended(run, entry)? {
                    continue;
                }
                if was_ended.is_some() {
                    return Err(Open::CollectedRun);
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
        let latest = latest.into_iter();
        let failures = latest.map(|((criterion, suite, test), (at, outcome))| Failure {
            criterion,
            suite,
            test,
            outcome,
            at,
        });
        Ok(failures.collect())
    }
}
