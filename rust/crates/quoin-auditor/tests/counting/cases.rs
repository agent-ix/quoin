// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Hand-worked histories with the answer that FR-030 and FR-032 give.
//!
//! Each expected answer was worked out on paper from the clause that `clause`
//! names. The same cases judge the reference model and the product.
//!
//! Those of [`cases`] rest on the text and were first written before the
//! product's code was read. Those of [`ruled_cases`] rest on the design of
//! PLAT-2544 and were written after that.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    Bytes, Cause, Criterion, Entry, File, Origin, Outcome, Reason, Run, Step, Verdict,
};

pub(crate) const C1: &str = "FR-001-AC-1";
pub(crate) const C2: &str = "FR-001-AC-2";
/// Begins with the text of [`C1`].
pub(crate) const C12: &str = "FR-001-AC-12";
/// The test case that the rows of [`C2`] and [`C12`] name.
pub(crate) const TC: &str = "TC-001";
pub(crate) const S1: &str = "SUITE-001";
pub(crate) const S2: &str = "SUITE-002";
pub(crate) const A: &str = "tests/a.rs";
pub(crate) const B: &str = "tests/b.rs";
pub(crate) const T: &str = "test_t";
pub(crate) const U: &str = "test_u";

pub(crate) struct Case {
    pub(crate) name: &'static str,
    pub(crate) clause: &'static str,
    pub(crate) steps: Vec<Step>,
    pub(crate) want: Vec<Want>,
}

/// The expected answer for one criterion.
pub(crate) struct Want {
    pub(crate) criterion: &'static str,
    pub(crate) verdict: Verdict,
    pub(crate) counted: Vec<(&'static str, &'static str)>,
    /// Suite, test, reason, and whether it failed.
    pub(crate) unbacked: Vec<(&'static str, &'static str, Reason, bool)>,
    /// Suite, test, outcome and instant of each standing failure.
    pub(crate) failures: Vec<(&'static str, &'static str, Outcome, u32)>,
    /// Suite, test, origin and files, for the cases about what is stored.
    pub(crate) stored: Vec<(
        &'static str,
        &'static str,
        Option<Origin>,
        Vec<&'static str>,
    )>,
}

impl Want {
    fn counts(mut self, suite: &'static str, test: &'static str) -> Self {
        self.counted.push((suite, test));
        self
    }
    fn out(mut self, suite: &'static str, test: &'static str, reason: Reason) -> Self {
        self.unbacked.push((suite, test, reason, false));
        self
    }
    /// A test that is kept only because it failed.
    fn kept(mut self, suite: &'static str, test: &'static str, reason: Reason) -> Self {
        self.counted.push((suite, test));
        self.unbacked.push((suite, test, reason, true));
        self
    }
    fn failure(
        mut self,
        suite: &'static str,
        test: &'static str,
        outcome: Outcome,
        at: u32,
    ) -> Self {
        self.failures.push((suite, test, outcome, at));
        self
    }
    fn stores(
        mut self,
        suite: &'static str,
        test: &'static str,
        origin: Origin,
        files: &[&'static str],
    ) -> Self {
        self.stored
            .push((suite, test, Some(origin), files.to_vec()));
        self
    }
    fn stores_no_origin(mut self, suite: &'static str, test: &'static str) -> Self {
        self.stored.push((suite, test, None, Vec::new()));
        self
    }
}

fn want(criterion: &'static str, verdict: Verdict) -> Want {
    Want {
        criterion,
        verdict,
        counted: Vec::new(),
        unbacked: Vec::new(),
        failures: Vec::new(),
        stored: Vec::new(),
    }
}

pub(crate) fn criteria() -> Vec<Criterion> {
    let row = |id: &str, cases: &[&str]| Criterion {
        id: id.to_owned(),
        test_cases: cases.iter().map(|&id| id.to_owned()).collect(),
    };
    vec![row(C1, &[]), row(C12, &[TC]), row(C2, &[TC])]
}

pub(crate) fn file(path: &str, tests: &[(&str, &[&str])]) -> File {
    File {
        path: path.to_owned(),
        bytes: Bytes::Read,
        tests: tests
            .iter()
            .map(|(test, tags)| {
                let tags = tags.iter().map(|&id| id.to_owned()).collect();
                ((*test).to_owned(), tags)
            })
            .collect::<BTreeMap<_, _>>(),
        mentions: BTreeSet::new(),
    }
}

fn unread(path: &str, mentions: &[&str]) -> File {
    File {
        bytes: Bytes::Unread,
        mentions: mentions.iter().map(|&id| id.to_owned()).collect(),
        ..file(path, &[])
    }
}

/// An unread file whose bytes hold a test of this name and no id.
fn unread_with(path: &str, test: &str) -> File {
    File {
        bytes: Bytes::Unread,
        ..file(path, &[(test, &[])])
    }
}

fn opaque(path: &str) -> File {
    File {
        bytes: Bytes::Opaque,
        ..file(path, &[])
    }
}

fn source(files: Vec<File>) -> Step {
    Step::Source(files)
}

/// The source in which `test_t` of file A carries the first criterion.
fn tagged() -> Step {
    source(vec![file(A, &[(T, &[C1])])])
}

fn entry(test: &str, outcome: Outcome) -> Entry {
    Entry {
        test: test.to_owned(),
        path: None,
        traces: BTreeSet::new(),
        outcome,
    }
}
fn pass(test: &str) -> Entry {
    entry(test, Outcome::Pass)
}
fn fail(test: &str) -> Entry {
    entry(test, Outcome::Fail)
}
fn error(test: &str) -> Entry {
    entry(test, Outcome::Error)
}
fn skip(test: &str) -> Entry {
    entry(test, Outcome::Skip)
}

impl Entry {
    fn at(mut self, path: &str) -> Self {
        self.path = Some(path.to_owned());
        self
    }
    fn names(mut self, id: &str) -> Self {
        self.traces.insert(id.to_owned());
        self
    }
}

fn run(suite: &str, at: u32, entries: Vec<Entry>) -> Step {
    Step::Record(Run {
        suite: suite.to_owned(),
        at,
        millis: false,
        entries,
    })
}

fn run_with_millis(suite: &str, at: u32, entries: Vec<Entry>) -> Step {
    Step::Record(Run {
        suite: suite.to_owned(),
        at,
        millis: true,
        entries,
    })
}

fn case(name: &'static str, clause: &'static str, steps: Vec<Step>, want: Vec<Want>) -> Case {
    Case {
        name,
        clause,
        steps,
        want,
    }
}

pub(crate) fn cases() -> Vec<Case> {
    let mut all = recordings();
    all.extend(source_changes());
    all.extend(unread_files());
    all.extend(origins());
    all.extend(suites_and_names());
    all.extend(unbound_failures());
    all
}

use Outcome::{Error, Fail};
use Reason::{
    AbsentWhenRecorded, CriterionUntagged, OriginNotRecorded, SeveralTests, SourceUnreadable,
    TagRemoved, TestRemoved,
};
use Verdict::{Healthy, NotEvaluated, Stale, Undischarged, Vacuous};

/// Runs that come, fail, are cut short, repeat or change their order.
fn recordings() -> Vec<Case> {
    vec![
        case(
            "a tagged test that passes",
            "FR-030-AC-4, FR-032-AC-1, row 3",
            vec![tagged(), run(S1, 1, vec![pass(T).at(A)])],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Tagged, &[A]),
                want(C2, Undischarged),
            ],
        ),
        case(
            "nothing recorded",
            "FR-030-AC-9, FR-032-AC-5",
            vec![tagged()],
            vec![want(C1, Undischarged)],
        ),
        case(
            "a first run that fails binds nothing",
            "FR-030-AC-4, FR-032-AC-23",
            vec![tagged(), run(S1, 1, vec![fail(T).at(A)])],
            vec![want(C1, Undischarged).failure(S1, T, Fail, 1)],
        ),
        case(
            "a first run that skips binds nothing",
            "FR-030-AC-4",
            vec![tagged(), run(S1, 1, vec![skip(T).at(A)])],
            vec![want(C1, Undischarged)],
        ),
        case(
            "a missing suite",
            "row 1, FR-032-AC-18",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::DropRuns(S1.to_owned()),
            ],
            vec![want(C1, Stale(Cause::MissingRun)).counts(S1, T)],
        ),
        case(
            "a missing suite keeps a test whose tag is gone",
            "row 1: 'a suite without a run record keeps its tests'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::DropRuns(S1.to_owned()),
                source(vec![file(A, &[(T, &[])])]),
            ],
            vec![want(C1, Stale(Cause::MissingRun)).counts(S1, T)],
        ),
        case(
            "a missing suite beside a healthy one",
            "FR-032: at most one stale-evidence, the first stale suite",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S2, 1, vec![pass(T).at(A)]),
                Step::DropRuns(S2.to_owned()),
            ],
            vec![
                want(C1, Stale(Cause::MissingRun))
                    .counts(S1, T)
                    .counts(S2, T),
            ],
        ),
        case(
            "the first stale suite in name order gives the cause",
            "FR-032-AC-20",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S2, 1, vec![pass(T).at(A)]),
                Step::DropRuns(S2.to_owned()),
                run(S1, 2, vec![fail(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .counts(S2, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "a truncated run that lacks the only test",
            "'also when the run does not report it', FR-032-AC-4",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C2])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                run(S1, 2, vec![pass(U).at(A)]),
            ],
            vec![
                want(C1, Vacuous).counts(S1, T),
                want(C2, Healthy).counts(S1, U),
            ],
        ),
        case(
            "a truncated run without entries",
            "FR-032-AC-4, FR-030-AC-34",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![]),
            ],
            vec![want(C1, Vacuous).counts(S1, T)],
        ),
        case(
            "one passing test beside one that the newest run lacks",
            "FR-032: 'one passing symbol is evidence'",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                run(S1, 2, vec![pass(U).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, T).counts(S1, U)],
        ),
        case(
            "the only test is skipped in the newest run",
            "FR-032-AC-4",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![skip(T).at(A)]),
            ],
            vec![want(C1, Vacuous).counts(S1, T)],
        ),
        case(
            "skipped in one suite and passing in another",
            "FR-032-AC-8",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S2, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![skip(T).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, T).counts(S2, T)],
        ),
        case(
            "a failure and then a pass",
            "FR-032-AC-25",
            vec![
                tagged(),
                run(S1, 1, vec![fail(T).at(A)]),
                run(S1, 2, vec![pass(T).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a pass and then a failure",
            "row 2, FR-032-AC-17, FR-032-AC-19",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![fail(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "a pass and then an error",
            "row 2, FR-032-AC-17",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![error(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Error, 2),
            ],
        ),
        case(
            "an older failure recorded after a newer pass",
            "FR-030-AC-12: the latest run is the newest by instant",
            vec![
                tagged(),
                run(S1, 2, vec![pass(T).at(A)]),
                run(S1, 1, vec![fail(T).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "an older pass recorded after a newer failure",
            "FR-030-AC-12, FR-032-AC-17",
            vec![
                tagged(),
                run(S1, 2, vec![fail(T).at(A)]),
                run(S1, 1, vec![pass(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "an older run removes nothing",
            "'a run that is the suite's newest … decides again'",
            vec![
                tagged(),
                run(S1, 2, vec![pass(T).at(A)]),
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![]),
            ],
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the same run twice",
            "FR-030-AC-22, FR-030-AC-3",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 1, vec![pass(T).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a pass does not replace a failure at its key",
            "FR-030-AC-22",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![fail(T).at(A)]),
                run(S1, 2, vec![pass(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "another spelling of an occupied instant",
            "FR-030-AC-31",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![fail(T).at(A)]),
                run_with_millis(S1, 2, vec![pass(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "a test that passes and fails in one run",
            "FR-032-AC-17, FR-032-AC-25: a pass in the same run does not help",
            vec![tagged(), run(S1, 1, vec![fail(T).at(A), pass(T).at(A)])],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 1),
            ],
        ),
        case(
            "a failure and an error at one instant",
            "FR-032-AC-26",
            vec![tagged(), run(S1, 1, vec![error(T).at(A), fail(T).at(A)])],
            vec![want(C1, Undischarged).failure(S1, T, Error, 1)],
        ),
        case(
            "a pass in another suite does not end a failure",
            "FR-032-AC-25, FR-032-AC-34",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![fail(T).at(A)]),
                run(S2, 3, vec![pass(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .counts(S2, T)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "a trace id that no criterion states",
            "FR-030-AC-7",
            vec![
                tagged(),
                run(S1, 1, vec![pass("elsewhere").names("FR-009-AC-9")]),
            ],
            vec![want(C1, Undischarged)],
        ),
    ]
}

/// Tests that lose their tag, their name, their file or themselves.
fn source_changes() -> Vec<Case> {
    let recorded = || vec![tagged(), run(S1, 1, vec![pass(T).at(A)])];
    let then = |mut steps: Vec<Step>, more: Vec<Step>| {
        steps.extend(more);
        steps
    };
    vec![
        case(
            "the tag is removed",
            "row 4",
            then(recorded(), vec![source(vec![file(A, &[(T, &[])])])]),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the tag names a longer id now",
            "row 4: a tag binds the exact id",
            then(recorded(), vec![source(vec![file(A, &[(T, &[C12])])])]),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the tag comes back",
            "row 3: the table decides from the source of the day",
            then(
                recorded(),
                vec![source(vec![file(A, &[(T, &[])])]), tagged()],
            ),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "the tag moves to another test",
            "row 4: 'criterion tagged on another test' is any",
            then(
                recorded(),
                vec![source(vec![file(A, &[(T, &[]), (U, &[C1])])])],
            ),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the test is deleted",
            "row 5",
            then(recorded(), vec![source(vec![file(A, &[])])]),
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "the file is deleted",
            "row 5",
            then(recorded(), vec![source(vec![])]),
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "the test is renamed with its tag",
            "row 5: a renamed test no longer counts",
            then(recorded(), vec![source(vec![file(A, &[(U, &[C1])])])]),
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "the renamed test is recorded",
            "row 3, and 'leaves the binding' for the old name",
            then(
                recorded(),
                vec![
                    source(vec![file(A, &[(U, &[C1])])]),
                    run(S1, 2, vec![pass(U).at(A)]),
                ],
            ),
            vec![want(C1, Healthy).counts(S1, U)],
        ),
        case(
            "the test moves to another file with its name and tag",
            "'so a test that moved to another file … still counts'",
            then(recorded(), vec![source(vec![file(B, &[(T, &[C1])])])]),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "the test moves to another file without its tag",
            "row 4, by the name alone",
            then(recorded(), vec![source(vec![file(B, &[(T, &[])])])]),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the tag moves to a namesake in another file",
            "'matched together with its file when the result has a path'",
            then(
                recorded(),
                vec![source(vec![file(A, &[(T, &[])]), file(B, &[(T, &[C1])])])],
            ),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "without a path the name alone decides",
            "'Results without a path name a test by its name only'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T)]),
                source(vec![file(A, &[]), file(B, &[(T, &[C1])])]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "one test counts beside a withdrawn one",
            "FR-032-AC-33: 'one test that counts is enough'",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                source(vec![file(A, &[(T, &[]), (U, &[C1])])]),
            ],
            vec![want(C1, Healthy).counts(S1, U).out(S1, T, TagRemoved)],
        ),
        case(
            "a withdrawn test does not hide that the counted one is absent",
            "FR-032: 'a test that is not counted takes no part in any other check'",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                run(S1, 2, vec![pass(T).at(A)]),
                source(vec![file(A, &[(T, &[]), (U, &[C1])])]),
            ],
            vec![want(C1, Vacuous).counts(S1, U).out(S1, T, TagRemoved)],
        ),
        case(
            "a new run drops the withdrawn test only",
            "'does not count, in every other case: leaves the binding'",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                source(vec![file(A, &[(T, &[]), (U, &[C1])])]),
                run(S1, 2, vec![pass(U).at(A)]),
            ],
            vec![want(C1, Healthy).counts(S1, U)],
        ),
        case(
            "a binding whose last test left is no evidence",
            "'A criterion whose last test leaves has no evidence'",
            then(
                recorded(),
                vec![
                    source(vec![file(A, &[(T, &[])])]),
                    run(S1, 2, vec![skip(T).at(A)]),
                ],
            ),
            vec![want(C1, Undischarged)],
        ),
        case(
            "a pass that the source no longer connects does not keep the test",
            "'does not count, in every other case: leaves the binding'",
            then(
                recorded(),
                vec![
                    source(vec![file(A, &[(T, &[])])]),
                    run(S1, 2, vec![pass(T).at(A)]),
                ],
            ),
            vec![want(C1, Undischarged)],
        ),
        case(
            "a pass that names the criterion stays withdrawn",
            "'stays, with the origin of the table': tagged before, untagged now",
            then(
                recorded(),
                vec![
                    source(vec![file(A, &[(T, &[])])]),
                    run(S1, 2, vec![pass(T).at(A).names(C1)]),
                ],
            ),
            vec![
                want(C1, Undischarged)
                    .out(S1, T, TagRemoved)
                    .stores(S1, T, Origin::Tagged, &[A]),
            ],
        ),
        case(
            "a failing test stays when its tag is removed",
            "row 2, FR-032-AC-34",
            then(
                recorded(),
                vec![
                    source(vec![file(A, &[(T, &[])])]),
                    run(S1, 2, vec![fail(T).at(A)]),
                ],
            ),
            vec![want(C1, Stale(Cause::FailedRun)).kept(S1, T, TagRemoved)],
        ),
        case(
            "a failing test stays when it is deleted, also beside a passing suite",
            "row 2, FR-032-AC-34",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![fail(T).at(A).names(C1)]),
                run(S2, 3, vec![pass(U).at(A)]),
                source(vec![file(A, &[(U, &[C1])])]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .kept(S1, T, TestRemoved)
                    .counts(S2, U)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "a failure that names no criterion leaves it with the tag",
            "FR-030 'what this cannot tell', FR-032-AC-29",
            vec![
                tagged(),
                run(S1, 1, vec![fail(T).at(A)]),
                source(vec![file(A, &[(T, &[])])]),
            ],
            vec![want(C1, Undischarged)],
        ),
        case(
            "a failure that names the criterion keeps naming it",
            "FR-032-AC-29",
            vec![
                tagged(),
                run(S1, 1, vec![fail(T).at(A).names(C1)]),
                source(vec![]),
            ],
            vec![want(C1, Undischarged).failure(S1, T, Fail, 1)],
        ),
        case(
            "a test moves with its tag, fails in the new file and is deleted",
            "row 2, FR-032-AC-34: a name that no file holds keeps its failure",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![file(A, &[(U, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 2, vec![fail(T).at(B)]),
                run(S2, 3, vec![pass(U).at(A)]),
                source(vec![file(A, &[(U, &[C1])])]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .kept(S1, T, TestRemoved)
                    .counts(S2, U),
            ],
        ),
        case(
            "the tag moves to a namesake and the run has a result of a third one",
            "line 4: 'the stored files that still hold the test'",
            vec![
                source(vec![file(A, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![
                    file(A, &[(T, &[])]),
                    file(B, &[(T, &[C1])]),
                    file("tests/c.rs", &[(T, &[])]),
                ]),
                run(S1, 2, vec![pass(T).at("tests/c.rs")]),
            ],
            vec![want(C1, Undischarged)],
        ),
    ]
}

/// Files that Quire cannot read.
fn unread_files() -> Vec<Case> {
    let recorded = |more: Vec<Step>| {
        let mut steps = vec![tagged(), run(S1, 1, vec![pass(T).at(A)])];
        steps.extend(more);
        steps
    };
    vec![
        case(
            "the test's own file becomes unread",
            "row 6, second case of 'matters'",
            recorded(vec![source(vec![unread(A, &[])])]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "the test's own file is unread and holds the id",
            "row 6",
            recorded(vec![source(vec![unread(A, &[C1])])]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "a tagged namesake does not take the place of an unread file's test",
            "'also when the namesake carries the tag'",
            recorded(vec![source(vec![unread(A, &[]), file(B, &[(T, &[C1])])])]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "the unread file is deleted",
            "'is deleted, the table decides as usual': row 5",
            recorded(vec![source(vec![unread(A, &[])]), source(vec![])]),
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "the unread file can be read again",
            "row 3",
            recorded(vec![source(vec![unread(A, &[])]), tagged()]),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "deleted, and an unread file holds the id",
            "row 6, first case of 'matters'",
            recorded(vec![source(vec![unread(B, &[C1])])]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "deleted, and an unread file holds only a longer id",
            "'FR-001-AC-1 is not contained in FR-001-AC-12'",
            recorded(vec![source(vec![unread(B, &[C12])])]),
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "deleted, and an unread file has a NUL byte",
            "'can hold every tag and matters for every criterion'",
            recorded(vec![source(vec![opaque(B)])]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "an unread file does not excuse a tag that is seen to be gone",
            "row 4: 'an unread file matters' is any",
            recorded(vec![source(vec![file(A, &[(T, &[])]), unread(B, &[C1])])]),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "an unread file with the id of a test case of the row",
            "row 6 through FR-030-AC-49",
            vec![
                source(vec![file(A, &[(T, &[C2])])]),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![unread(B, &[TC])]),
            ],
            vec![want(C2, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "one of several stored files is unread and another still holds the test",
            "'only when another file of the same test still holds it'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                source(vec![unread(A, &[]), file(B, &[(T, &[C1])])]),
            ],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Tagged, &[A, B]),
            ],
        ),
        case(
            "no test leaves while an unread file holds the id",
            "'If an unread file can hold a tag for the criterion, no test of it leaves'",
            recorded(vec![
                source(vec![file(A, &[(T, &[])]), unread(B, &[C1])]),
                run(S1, 2, vec![]),
            ]),
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "no test leaves while its own file is unread",
            "'a test that was last found in an unread file does not leave either'",
            recorded(vec![
                source(vec![unread(A, &[])]),
                run(S1, 2, vec![]),
                tagged(),
                run(S1, 3, vec![pass(T).at(A)]),
            ]),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a recording in that state keeps the origin and the files",
            "FR-030-AC-49: 'no such test, and an unread file matters: as before'",
            recorded(vec![
                source(vec![unread(A, &[])]),
                run(S1, 2, vec![pass(T).at(A).names(C1)]),
            ]),
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable).stores(
                S1,
                T,
                Origin::Tagged,
                &[A],
            )],
        ),
        case(
            "a first result in an unread file with the id stores no origin",
            "FR-030-AC-49, row 19",
            vec![
                source(vec![unread(A, &[C1])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, SourceUnreadable)
                    .stores_no_origin(S1, T),
            ],
        ),
        case(
            "a first result in an unread file without the id is no such test",
            "'stored as no such test, whatever a namesake says', row 11",
            vec![
                source(vec![unread(A, &[]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::AbsentCriterionTagged, &[]),
            ],
        ),
    ]
}

/// What a recording stores about a test, and what follows from it.
fn origins() -> Vec<Case> {
    vec![
        case(
            "a test that never carried the tag",
            "row 7",
            vec![
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Untagged, &[A]),
            ],
        ),
        case(
            "a test that never carried the tag is deleted",
            "row 8",
            vec![
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![]),
            ],
            vec![want(C1, Undischarged).out(S1, T, TestRemoved)],
        ),
        case(
            "a test that never carried the tag is in an unread file",
            "row 9",
            vec![
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![unread(A, &[])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "a name that is not in the source, while the criterion is tagged",
            "row 11, 'a generated name'",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
            ],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::AbsentCriterionTagged, &[]),
            ],
        ),
        case(
            "and then the criterion is tagged nowhere",
            "row 12",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                source(vec![file(A, &[(U, &[])])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, CriterionUntagged)],
        ),
        case(
            "and an unread file may hold the tag",
            "row 13",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                source(vec![unread(A, &[C1])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "and then the test itself is tagged",
            "row 10",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                source(vec![file(A, &[(T, &[C1])])]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a name that is not in the source, for a criterion tagged nowhere",
            "row 14",
            vec![source(vec![]), run(S1, 1, vec![pass(T).names(C1)])],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Absent, &[]),
            ],
        ),
        case(
            "old results of a deleted test recorded as a new run",
            "row 15: tagged, then 'no such test' gives lost-tagged",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 2, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, AbsentWhenRecorded)
                    .stores(S1, T, Origin::LostTagged, &[]),
            ],
        ),
        case(
            "the lost test comes back without its tag and is recorded",
            "origin table: lost-tagged and untagged gives tagged, row 4",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![]),
                run(S1, 2, vec![pass(T).at(A).names(C1)]),
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 3, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, Undischarged)
                    .out(S1, T, TagRemoved)
                    .stores(S1, T, Origin::Tagged, &[A]),
            ],
        ),
        case(
            "the lost test comes back with its tag and is not recorded",
            "row 15: 'test now' is any",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![]),
                run(S1, 2, vec![pass(T).at(A).names(C1)]),
                tagged(),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, AbsentWhenRecorded)],
        ),
        case(
            "old results of a deleted untagged test recorded as a new run",
            "row 15: untagged, then 'no such test' gives lost",
            vec![
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![]),
                run(S1, 2, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, AbsentWhenRecorded)
                    .stores(S1, T, Origin::Lost, &[]),
            ],
        ),
        case(
            "an older store while the tag is in place",
            "row 16",
            vec![tagged(), run(S1, 1, vec![pass(T).at(A)]), Step::Forget],
            vec![want(C1, Healthy).counts(S1, T).stores_no_origin(S1, T)],
        ),
        case(
            "an older store and a test without the tag",
            "row 17",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::Forget,
                source(vec![file(A, &[(T, &[])])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, OriginNotRecorded)],
        ),
        case(
            "an older store and a deleted test",
            "row 18",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::Forget,
                source(vec![]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, OriginNotRecorded)],
        ),
        case(
            "an older store, its test in an unread file without the id",
            "row 18: 'neither has a store of an earlier version' files",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::Forget,
                source(vec![unread(A, &[])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, OriginNotRecorded)],
        ),
        case(
            "an older store and an unread file with the id",
            "row 19",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::Forget,
                source(vec![unread(B, &[C1])]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "the stored run of an older store recorded again",
            "FR-030-AC-48: an origin only when the tag is there, and no files",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                Step::Forget,
                run(S1, 1, vec![pass(T).at(A)]),
            ],
            vec![
                want(C1, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Tagged, &[]),
            ],
        ),
        case(
            "a stored run recorded again after the tag is gone",
            "FR-030-AC-48: keeps the origin and removes nothing",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, Undischarged)
                    .out(S1, T, TagRemoved)
                    .stores(S1, T, Origin::Tagged, &[A]),
            ],
        ),
        case(
            "a run of another release: its test has another name now",
            "row 11; that this counts is a trust assumption, in design review",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a run replayed from another project, without trace ids",
            "FR-030-AC-18: 'an entry with a path joins only the symbol at that path'",
            vec![tagged(), run(S1, 1, vec![pass(T).at("other/tests/a.rs")])],
            vec![want(C1, Undischarged)],
        ),
        case(
            "a run replayed from another project, with the same trace id",
            "row 14; that this counts is a trust assumption, in design review",
            vec![
                source(vec![file(A, &[(U, &[C2])])]),
                run(S1, 1, vec![pass(T).at("other/tests/a.rs").names(C1)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
    ]
}

/// Several suites, test cases, and tests that share a name.
fn suites_and_names() -> Vec<Case> {
    vec![
        case(
            "old results under another suite id bring nothing back",
            "FR-030-AC-47: stored before looks at every suite",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![file(A, &[(T, &[])])]),
                run(S2, 2, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, Undischarged)
                    .out(S1, T, TagRemoved)
                    .out(S2, T, TagRemoved)
                    .stores(S2, T, Origin::Tagged, &[A]),
            ],
        ),
        case(
            "the same after the test was deleted",
            "FR-030-AC-47: tagged elsewhere and 'no such test' gives lost-tagged",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![]),
                run(S2, 2, vec![pass(T).at(A).names(C1)]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, TestRemoved)
                    .out(S2, T, AbsentWhenRecorded),
            ],
        ),
        case(
            "a second test of that name in another file is judged by itself",
            "FR-030-AC-47",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                run(S2, 2, vec![pass(T).at(B).names(C1)]),
                source(vec![file(A, &[(T, &[])]), file(B, &[(T, &[])])]),
            ],
            vec![
                want(C1, Healthy)
                    .out(S1, T, TagRemoved)
                    .counts(S2, T)
                    .stores(S2, T, Origin::Untagged, &[B]),
            ],
        ),
        case(
            "the first test of that name is gone, so the two are one",
            "'when a file … no longer holds the test, the two count as one test'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![file(B, &[(T, &[])])]),
                run(S2, 2, vec![pass(T).at(B).names(C1)]),
            ],
            vec![
                want(C1, Undischarged)
                    .out(S1, T, TagRemoved)
                    .out(S2, T, TagRemoved),
            ],
        ),
        case(
            "an unread file still holds the first test of that name",
            "'An unread file counts as still holding the test here'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).at(A).names(C1)]),
                source(vec![unread(A, &[]), file(B, &[(T, &[])])]),
                run(S2, 2, vec![pass(T).at(B).names(C1)]),
            ],
            vec![want(C1, Healthy).out(S1, T, SourceUnreadable).counts(S2, T)],
        ),
        case(
            "lost-tagged of one suite goes before tagged of another",
            "'the order is lost-tagged, tagged, lost, untagged'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).names(C1)]),
                run(S2, 1, vec![pass(T).names(C1)]),
                source(vec![]),
                run(S1, 2, vec![pass(T).names(C1)]),
                run("SUITE-003", 3, vec![pass(T).names(C1)]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, AbsentWhenRecorded)
                    .out(S2, T, TestRemoved)
                    .out("SUITE-003", T, AbsentWhenRecorded)
                    .stores("SUITE-003", T, Origin::LostTagged, &[]),
            ],
        ),
        case(
            "a new run of one suite leaves the other suite's binding",
            "FR-030-AC-46: 'the bindings of other suites stay'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S2, 1, vec![pass(T).at(A)]),
                source(vec![file(A, &[(T, &[])])]),
                run(S2, 2, vec![]),
            ],
            vec![want(C1, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "a result that names a test case binds every criterion of it",
            "FR-030-AC-15",
            vec![
                source(vec![file(A, &[(T, &[TC])])]),
                run(S1, 1, vec![pass(T).at(A).names(TC)]),
            ],
            vec![
                want(C1, Undischarged),
                want(C2, Healthy)
                    .counts(S1, T)
                    .stores(S1, T, Origin::Tagged, &[A]),
                want(C12, Healthy).counts(S1, T),
            ],
        ),
        case(
            "a source tag with the test case's id, and no trace id on the result",
            "FR-030-AC-50: 'change neither binders nor status', so no join",
            vec![
                source(vec![file(A, &[(T, &[TC])])]),
                run(S1, 1, vec![pass(T).at(A)]),
            ],
            vec![want(C2, Undischarged)],
        ),
        case(
            "the tag with the test case's id is removed",
            "FR-030-AC-50",
            vec![
                source(vec![file(A, &[(T, &[TC])])]),
                run(S1, 1, vec![pass(T).at(A).names(TC)]),
                source(vec![file(A, &[(T, &[])])]),
            ],
            vec![want(C2, Undischarged).out(S1, T, TagRemoved)],
        ),
        case(
            "the tag changes from the criterion to its test case",
            "FR-030-AC-50: either id carries the criterion",
            vec![
                source(vec![file(A, &[(T, &[C2])])]),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![file(A, &[(T, &[TC])])]),
            ],
            vec![want(C2, Healthy).counts(S1, T)],
        ),
        case(
            "a result without a path whose name is tagged in two files",
            "FR-030-AC-57: an ambiguous pass that no recording bound is listed",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "the same with a trace id",
            "FR-030-AC-18: 'its trace ids still bind'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "a failure at one path and a later pass at another",
            "FR-032-AC-25",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![fail(T).at(A)]),
                run(S1, 2, vec![pass(T).at(B)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, T, Fail, 1),
            ],
        ),
        case(
            "withdrawn and not evaluated together",
            "FR-032-AC-33: 'at least one that is not evaluated'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), file(B, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(B)]),
                source(vec![file(A, &[(T, &[])]), unread(B, &[])]),
            ],
            vec![
                want(C1, NotEvaluated)
                    .out(S1, T, TagRemoved)
                    .out(S1, U, SourceUnreadable),
            ],
        ),
    ]
}

/// A failure that no test is bound to.
fn unbound_failures() -> Vec<Case> {
    let recorded = || {
        vec![
            tagged(),
            run(S1, 1, vec![pass(T).at(A), fail("elsewhere").names(C1)]),
        ]
    };
    vec![
        case(
            "a failure bound to no test beside a passing test",
            "FR-032-AC-24",
            recorded(),
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, "elsewhere", Fail, 1),
            ],
        ),
        case(
            "garbage collection keeps that failure",
            "FR-030-AC-53",
            {
                let mut steps = recorded();
                steps.push(run(S1, 2, vec![pass(T).at(A)]));
                steps.push(Step::Gc);
                steps
            },
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .failure(S1, "elsewhere", Fail, 1),
            ],
        ),
        case(
            "a failure that a pass had ended does not stand again after gc",
            "FR-030-AC-54",
            vec![
                source(vec![file(A, &[]), file(B, &[])]),
                run(S1, 2, vec![fail(T).names(C1)]),
                run(S1, 4, vec![skip(T).names(C1)]),
                run(S1, 6, vec![pass(T).at(B)]),
                Step::Gc,
                run(S1, 8, vec![pass(T).at(A)]),
            ],
            vec![want(C1, Undischarged)],
        ),
    ]
}

/// Cases that rest on the design of PLAT-2544: "a test is its name and its
/// file; what was not read is neither absent nor passed".
pub(crate) fn ruled_cases() -> Vec<Case> {
    let mut all = namesakes();
    all.extend(results_without_a_file());
    all.extend(spelled_paths());
    all
}

/// The test of file A carries the criterion and its namesake in B does not.
fn one_tagged() -> Step {
    source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[])])])
}

/// Both tests pass in a first run, and then comes this one.
fn both_ran(first: Step, newest: Vec<Entry>) -> Vec<Step> {
    vec![
        first,
        run(S1, 1, vec![pass(T).at(A), pass(T).at(B)]),
        run(S1, 2, newest),
    ]
}

fn namesakes() -> Vec<Case> {
    let both_tagged = || source(vec![file(A, &[(T, &[C1])]), file(B, &[(T, &[C1])])]);
    let vacuous = || vec![want(C1, Vacuous).counts(S1, T)];
    let healthy = || vec![want(C1, Healthy).counts(S1, T)];
    let failed = || {
        vec![
            want(C1, Stale(Cause::FailedRun))
                .counts(S1, T)
                .failure(S1, T, Fail, 2),
        ]
    };
    vec![
        case(
            "the tagged test is skipped, its namesake listed first passes",
            "FR-032-AC-4",
            both_ran(one_tagged(), vec![pass(T).at(B), skip(T).at(A)]),
            vacuous(),
        ),
        case(
            "the tagged test is skipped, its namesake listed last passes",
            "FR-032-AC-4",
            both_ran(one_tagged(), vec![skip(T).at(A), pass(T).at(B)]),
            vacuous(),
        ),
        case(
            "only the namesake ran",
            "'a test without a result of its own is absent'",
            both_ran(one_tagged(), vec![pass(T).at(B)]),
            vacuous(),
        ),
        case(
            "the tagged test passes, its namesake listed first is skipped",
            "FR-032-AC-1",
            both_ran(one_tagged(), vec![skip(T).at(B), pass(T).at(A)]),
            healthy(),
        ),
        case(
            "the tagged test passes, its namesake listed first fails",
            "'a result of another file neither supports nor blames the test'",
            both_ran(one_tagged(), vec![fail(T).at(B), pass(T).at(A)]),
            healthy(),
        ),
        case(
            "the tagged test passes, its namesake listed last fails",
            "'a result of another file neither supports nor blames the test'",
            both_ran(one_tagged(), vec![pass(T).at(A), fail(T).at(B)]),
            healthy(),
        ),
        case(
            "the tagged test fails, its namesake passes",
            "FR-032-AC-17",
            both_ran(one_tagged(), vec![pass(T).at(B), fail(T).at(A)]),
            failed(),
        ),
        case(
            "both are tagged, one is skipped and the other passes",
            "FR-032: 'one passing symbol is evidence'",
            both_ran(both_tagged(), vec![skip(T).at(A), pass(T).at(B)]),
            healthy(),
        ),
        case(
            "both are tagged and one fails",
            "FR-032-AC-17",
            both_ran(both_tagged(), vec![pass(T).at(A), fail(T).at(B)]),
            failed(),
        ),
        case(
            "a second suite passes beside a skipped tagged test",
            "FR-032-AC-8: a pass in any suite is evidence",
            {
                let mut steps = both_ran(one_tagged(), vec![pass(T).at(B), skip(T).at(A)]);
                steps.push(run(S2, 3, vec![pass(T).at(A)]));
                steps
            },
            vec![want(C1, Healthy).counts(S1, T).counts(S2, T)],
        ),
        case(
            "a retried test that is skipped and then passes",
            "'the order of results never matters'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S1, 2, vec![skip(T).at(A), pass(T).at(A)]),
            ],
            healthy(),
        ),
        case(
            "H1: the test moved with its tag and fails, another test passes",
            "the test's files are the stored ones and those of the tagged test today",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                source(vec![file(A, &[(U, &[C1])]), file(B, &[(T, &[C1])])]),
                run(S1, 2, vec![fail(T).at(B), pass(U).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .counts(S1, T)
                    .counts(S1, U)
                    .failure(S1, T, Fail, 2),
            ],
        ),
        case(
            "H1: the test lost its tag and fails, another test passes",
            "FR-032-AC-34: the tag limits only what supports the test",
            vec![
                source(vec![file(A, &[(T, &[C1]), (U, &[C1])])]),
                run(S1, 1, vec![pass(T).at(A), pass(U).at(A)]),
                source(vec![file(A, &[(T, &[]), (U, &[C1])])]),
                run(S1, 2, vec![fail(T).at(A), pass(U).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::FailedRun))
                    .kept(S1, T, TagRemoved)
                    .counts(S1, U),
            ],
        ),
        case(
            "the test is gone and one of its name without the tag fails elsewhere",
            "another test, because the tag did not move with it",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![file(A, &[]), file(B, &[(T, &[])])]),
                run(S1, 2, vec![fail(T).at(B)]),
            ],
            vec![want(C1, Undischarged)],
        ),
        case(
            "G2: a store without files, and a result without a trace id",
            "the file of the tagged test today is the test's file",
            vec![
                one_tagged(),
                run(S1, 1, vec![pass(T).at(A), pass(T).at(B)]),
                Step::Forget,
            ],
            healthy(),
        ),
        case(
            "the result names an unread file and the stored file holds the test",
            "FR-030-AC-58: not evaluated and names the unread file",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![file(A, &[(T, &[C1])]), unread(B, &[])]),
                run(S1, 2, vec![skip(T).at(B)]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "the stored file is unread and the result names another without the test",
            "OQ-3: not evaluated",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                source(vec![unread(A, &[]), file(B, &[(T, &[C1])])]),
                run(S1, 2, vec![skip(T).at("tests/c.rs")]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SourceUnreadable)],
        ),
        case(
            "a missing suite beside one whose only test is skipped",
            "OQ-7: the first disqualifying finding and no other",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T).at(A)]),
                run(S2, 1, vec![pass(T).at(A)]),
                Step::DropRuns(S1.to_owned()),
                run(S2, 2, vec![skip(T).at(A)]),
            ],
            vec![
                want(C1, Stale(Cause::MissingRun))
                    .counts(S1, T)
                    .counts(S2, T),
            ],
        ),
    ]
}

fn results_without_a_file() -> Vec<Case> {
    let several = || vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)];
    vec![
        case(
            "the name in two files, the first one tagged, binds nothing",
            "FR-030-AC-57: an ambiguous pass that no recording bound is listed",
            vec![one_tagged(), run(S1, 1, vec![pass(T)])],
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "the name in two files, the second one tagged, binds nothing",
            "FR-030-AC-57: an ambiguous pass that no recording bound is listed",
            vec![
                source(vec![file(A, &[(T, &[])]), file(B, &[(T, &[C1])])]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "an ambiguous pass of a bound test",
            "'the audit reports test-origin as not evaluated (several-tests)'",
            both_ran(one_tagged(), vec![pass(T)]),
            several(),
        ),
        case(
            "an ambiguous pass and an ambiguous skip",
            "several-tests: they are not all skipped",
            both_ran(one_tagged(), vec![skip(T), pass(T)]),
            several(),
        ),
        case(
            "an ambiguous failure",
            "'an ambiguous one failed: listed with the reason several-tests'",
            both_ran(one_tagged(), vec![pass(T), fail(T)]),
            vec![want(C1, Stale(Cause::FailedRun)).kept(S1, T, SeveralTests)],
        ),
        case(
            "only ambiguous skips",
            "'or all were skipped (vacuous-evidence)'",
            both_ran(one_tagged(), vec![skip(T)]),
            vec![want(C1, Vacuous).counts(S1, T)],
        ),
        case(
            "C1: the name in two files and the result states the criterion",
            "a result belongs to the test when it states the criterion by a trace id",
            both_ran(one_tagged(), vec![pass(T).names(C1)]),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "G1: the test's own pass beside an ambiguous failure",
            "'an ambiguous one failed: listed with the reason several-tests'",
            both_ran(one_tagged(), vec![pass(T).at(A), fail(T)]),
            vec![want(C1, Stale(Cause::FailedRun)).kept(S1, T, SeveralTests)],
        ),
        case(
            "G1: the test's own pass beside an ambiguous skip",
            "the own result decides",
            both_ran(one_tagged(), vec![skip(T), pass(T).at(A)]),
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "G1: the test's own skip beside an ambiguous pass",
            "'an ambiguous one passed: not evaluated'",
            both_ran(one_tagged(), vec![pass(T), skip(T).at(A)]),
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "an ambiguous pass of a name that was nowhere, after the source has the test",
            "FR-030-AC-57: 'the recording stores ? for each ambiguous result', so it stays so",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                run(S1, 2, vec![pass(T), skip(T).names(C1)]),
                source(vec![file(A, &[(U, &[C1]), (T, &[C1])])]),
            ],
            several(),
        ),
        case(
            "the same where the pass names the file that later holds the test",
            "FR-030-AC-57: 'the recording stores ? and the path'",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                run(S1, 2, vec![pass(T).at(A), skip(T).names(C1)]),
                source(vec![file(A, &[(U, &[C1]), (T, &[C1])])]),
            ],
            several(),
        ),
        case(
            "a test without the tag is deleted, and the run has no result of its namesake",
            "FR-030-AC-64: gone when 'no result states the criterion or names a stored file'",
            vec![
                source(vec![file(A, &[(T, &[])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                source(vec![file(B, &[(T, &[])])]),
                run(S1, 2, vec![]),
            ],
            vec![want(C1, Undischarged)],
        ),
        case(
            "a name that is nowhere passes and is skipped",
            "'a mix of pass and skip is ambiguous'",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![pass(T).names(C1)]),
                run(S1, 2, vec![pass(T), skip(T)]),
            ],
            several(),
        ),
        case(
            "C2: the same where both state the criterion",
            "that limit is for results without the trace id",
            vec![
                source(vec![file(A, &[(U, &[C1])])]),
                run(S1, 1, vec![skip(T).names(C1), pass(T).names(C1)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "H2: an unread file without an id holds the name too",
            "FR-030-AC-57: an ambiguous pass that no recording bound is listed",
            vec![
                source(vec![file(A, &[(T, &[C1])]), unread_with(B, T)]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "H2: the bytes of another file cannot be had",
            "FR-030-AC-57: an ambiguous pass that no recording bound is listed",
            vec![
                source(vec![file(A, &[(T, &[C1])]), opaque(B)]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)],
        ),
        case(
            "an unread file holds neither the id nor the name",
            "FR-029-AC-25",
            vec![
                source(vec![file(A, &[(T, &[C1])]), unread_with(B, U)]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "an unread file holds the id, and the result has no file",
            "FR-030-AC-62: 'an unread file without the name changes nothing'",
            vec![
                source(vec![file(A, &[(T, &[C1])]), unread(B, &[C1])]),
                run(S1, 1, vec![pass(T)]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
        case(
            "the same for a test that was bound earlier",
            "'a test bound earlier whose name is unique in the read files still counts'",
            vec![
                tagged(),
                run(S1, 1, vec![pass(T)]),
                source(vec![file(A, &[(T, &[C1])]), unread(B, &[C1])]),
            ],
            vec![want(C1, Healthy).counts(S1, T)],
        ),
    ]
}

/// The path of a file that ends with the whole path of [`INNER`].
const OUTER: &str = "src/a/t.rs";
const INNER: &str = "a/t.rs";

fn spelled_paths() -> Vec<Case> {
    // The outer file holds the tagged test and the inner one its namesake.
    let recorded = |path: &str| {
        vec![
            source(vec![file(OUTER, &[(T, &[C1])]), file(INNER, &[(T, &[])])]),
            run(S1, 1, vec![pass(T).at(OUTER)]),
            run(S1, 2, vec![pass(T).at(path)]),
        ]
    };
    let alone = |path: &str| vec![tagged(), run(S1, 1, vec![pass(T).at(path)])];
    let healthy = || vec![want(C1, Healthy).counts(S1, T)];
    let several = || vec![want(C1, NotEvaluated).out(S1, T, SeveralTests)];
    let unbound = || vec![want(C1, Undischarged)];
    let inner = || vec![want(C1, Vacuous).counts(S1, T)];
    vec![
        case(
            "an absolute path under the repository root",
            "'when it lies under the repository root'",
            alone("/repo/tests/a.rs"),
            healthy(),
        ),
        case(
            "an absolute path of another checkout",
            "'when it ends, at a folder boundary, with the full repository path'",
            alone("/ci/work/tests/a.rs"),
            healthy(),
        ),
        case(
            "an absolute path that does not end at a folder boundary",
            "'at a folder boundary'",
            alone("/ci/work/xtests/a.rs"),
            unbound(),
        ),
        case(
            "a folder whose name begins with the root's",
            "'/repo2' is not under '/repo', but the path ends with the file's",
            alone("/repo2/tests/a.rs"),
            healthy(),
        ),
        case(
            "a relative path that ends with the file's",
            "'a relative path that matches no candidate is ambiguous'",
            alone("work/tests/a.rs"),
            unbound(),
        ),
        case(
            "an absolute path that ends with two candidates",
            "'of exactly one candidate file'",
            recorded("/ci/src/a/t.rs"),
            several(),
        ),
        case(
            "the same under the repository root",
            "the root goes first",
            recorded("/repo/src/a/t.rs"),
            healthy(),
        ),
        case(
            "an absolute path that ends with the inner file only",
            "a result of another file",
            recorded("/ci/a/t.rs"),
            inner(),
        ),
        case(
            "the inner file under the repository root",
            "a result of another file",
            recorded("/repo/a/t.rs"),
            inner(),
        ),
        case(
            "a folder boundary is missing before the inner file",
            "'at a folder boundary'",
            recorded("/ci/xa/t.rs"),
            several(),
        ),
        case(
            "a relative path that is no candidate",
            "ambiguous",
            recorded("xa/t.rs"),
            several(),
        ),
        case(
            "the outer file with a leading './'",
            "'./' is dropped",
            recorded("./src/a/t.rs"),
            healthy(),
        ),
        case(
            "the inner file with a leading './'",
            "'./' is dropped, a result of another file",
            recorded("./a/t.rs"),
            inner(),
        ),
        case(
            "the inner file with '/./' under the repository root",
            "'./' is dropped, a result of another file",
            recorded("/repo/./a/t.rs"),
            inner(),
        ),
        case(
            "the outer file with the other separator",
            "a backslash separates folders",
            recorded("src\\a\\t.rs"),
            healthy(),
        ),
        case(
            "the inner file with the other separator",
            "a backslash separates folders, a result of another file",
            recorded(".\\a\\t.rs"),
            inner(),
        ),
        case(
            "a path to the inner file with '..'",
            "FR-030-AC-65: '..' is resolved, a result of another file",
            recorded("src/../a/t.rs"),
            inner(),
        ),
        case(
            "a path to the outer file with '..'",
            "FR-030-AC-65: '..' is resolved",
            recorded("a/../src/a/t.rs"),
            healthy(),
        ),
        case(
            "a path with '..' that ends with the inner file",
            "FR-030-AC-65, FR-030-AC-59: it ends with the inner file only",
            recorded("/ci/src/../a/t.rs"),
            inner(),
        ),
    ]
}
