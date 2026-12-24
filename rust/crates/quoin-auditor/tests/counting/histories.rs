// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Generated histories of source changes, runs and store operations.
//!
//! An [`Act`] refers to what the history holds so far ("where the test is
//! now", "one of the runs recorded before"), so that a random act often means
//! something and stays meaningful while a failing history shrinks.

use std::collections::{BTreeMap, BTreeSet};

use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::{Index, select};

use crate::cases::{A, B, C1, C2, C12, S1, S2, T, TC, U};
use crate::model::{Bytes, Entry, File, Outcome, Run, Step};

const FILES: [&str; 3] = [A, B, "tests/c.rs"];
/// The last one is a name that the source seldom holds.
const TESTS: [&str; 3] = [T, U, "test_v[1]"];

/// Where a test is and what it is tagged with.
type Home = (Index, &'static [&'static str]);

#[derive(Clone, Debug)]
pub(crate) struct Tree {
    /// The homes of each test.
    tests: [Vec<Home>; 3],
    /// Whether each file is there, how it reads, and an id outside a tag.
    files: [(Option<Bytes>, Option<&'static str>); 3],
}

#[derive(Clone, Debug)]
enum Place {
    /// The result names no file.
    Unnamed,
    /// The file that holds the test now, or the first one.
    Home,
    File(Index),
}

#[derive(Clone, Debug)]
pub(crate) struct Result {
    test: Index,
    place: Place,
    traces: &'static [&'static str],
    outcome: Outcome,
    /// The outcome of a second result of the same test.
    again: Option<Outcome>,
}

#[derive(Clone, Debug)]
pub(crate) enum When {
    /// After every run so far.
    Next,
    /// At this instant, which may be before other runs or taken.
    At(u32),
}

#[derive(Clone, Debug)]
pub(crate) enum Act {
    Tree(Tree),
    MoveTest(Index, Vec<Home>),
    ChangeFile(Index, (Option<Bytes>, Option<&'static str>)),
    Record(&'static str, When, Vec<Result>),
    /// Record a run of the history once more; with other results or with
    /// another spelling of its instant when stated.
    Again(Index, Option<Vec<Result>>, bool),
    Forget,
    DropRuns(&'static str),
    Gc,
}

fn tags() -> impl Strategy<Value = &'static [&'static str]> {
    prop_oneof![
        3 => Just(&[][..]),
        6 => Just(&[C1][..]),
        1 => Just(&[C2][..]),
        1 => Just(&[C12][..]),
        1 => Just(&[TC][..]),
        1 => Just(&[C1, C2][..]),
    ]
}

fn homes() -> impl Strategy<Value = Vec<Home>> {
    let home = || (any::<Index>(), tags());
    prop_oneof![
        2 => Just(Vec::new()),
        7 => vec(home(), 1),
        2 => vec(home(), 2),
    ]
}

fn file_state() -> impl Strategy<Value = (Option<Bytes>, Option<&'static str>)> {
    let bytes = prop_oneof![
        1 => Just(None),
        8 => Just(Some(Bytes::Read)),
        4 => Just(Some(Bytes::Unread)),
        1 => Just(Some(Bytes::Opaque)),
    ];
    (bytes, option::weighted(0.2, select(vec![C1, C12, TC])))
}

fn readable() -> impl Strategy<Value = (Option<Bytes>, Option<&'static str>)> {
    prop_oneof![5 => Just((Some(Bytes::Read), None)), 1 => file_state()]
}

fn tree() -> impl Strategy<Value = Tree> {
    let rare = prop_oneof![5 => Just(Vec::new()), 1 => homes()];
    let tests = (homes(), homes(), rare).prop_map(|(t, u, v)| [t, u, v]);
    let files = [readable().boxed(), readable().boxed(), readable().boxed()];
    (tests, files).prop_map(|(tests, files)| Tree { tests, files })
}

fn outcome() -> impl Strategy<Value = Outcome> {
    prop_oneof![
        6 => Just(Outcome::Pass),
        2 => Just(Outcome::Fail),
        1 => Just(Outcome::Error),
        2 => Just(Outcome::Skip),
    ]
}

fn result() -> impl Strategy<Value = Result> {
    let place = prop_oneof![
        3 => Just(Place::Unnamed),
        6 => Just(Place::Home),
        1 => any::<Index>().prop_map(Place::File),
    ];
    let traces = prop_oneof![
        4 => Just(&[][..]),
        5 => Just(&[C1][..]),
        1 => Just(&[TC][..]),
        1 => Just(&[C2][..]),
        1 => Just(&["FR-009-AC-9"][..]),
    ];
    (
        any::<Index>(),
        place,
        traces,
        outcome(),
        option::weighted(0.05, outcome()),
    )
        .prop_map(|(test, place, traces, outcome, again)| Result {
            test,
            place,
            traces,
            outcome,
            again,
        })
}

fn act() -> impl Strategy<Value = Act> {
    let suite = || prop_oneof![3 => Just(S1), 1 => Just(S2)];
    let when = prop_oneof![7 => Just(When::Next), 1 => (1..20_u32).prop_map(When::At)];
    let other = option::weighted(0.3, vec(result(), 0..3));
    prop_oneof![
        1 => tree().prop_map(Act::Tree),
        4 => (any::<Index>(), homes()).prop_map(|(test, homes)| Act::MoveTest(test, homes)),
        3 => (any::<Index>(), file_state()).prop_map(|(file, state)| Act::ChangeFile(file, state)),
        9 => (suite(), when, vec(result(), 0..4))
            .prop_map(|(suite, when, results)| Act::Record(suite, when, results)),
        1 => (any::<Index>(), other, any::<bool>())
            .prop_map(|(run, other, respell)| Act::Again(run, other, respell)),
        1 => Just(Act::Forget),
        1 => suite().prop_map(Act::DropRuns),
        1 => Just(Act::Gc),
    ]
}

/// One act, or a test that is deleted and then passes once more, which random acts
/// seldom put together.
fn acts() -> impl Strategy<Value = Vec<Act>> {
    let deleted = (any::<Index>(), any::<bool>()).prop_map(|(test, is_named)| {
        let passed = Result {
            test,
            place: if is_named {
                Place::Home
            } else {
                Place::Unnamed
            },
            traces: &[C1],
            outcome: Outcome::Pass,
            again: None,
        };
        vec![
            Act::MoveTest(test, Vec::new()),
            Act::Record(S1, When::Next, vec![passed]),
        ]
    });
    prop_oneof![
        9 => act().prop_map(|act| vec![act]),
        2 => deleted,
    ]
}

/// Histories over the whole state space.
pub(crate) fn histories() -> impl Strategy<Value = Vec<Step>> {
    // A first run on a first tree, so that most histories bind something.
    let first = vec(result(), 1..4).prop_map(|results| Act::Record(S1, When::Next, results));
    (tree(), first, vec(acts(), 1..10)).prop_map(|(tree, first, acts)| {
        let mut all = vec![Act::Tree(tree), first];
        all.extend(acts.into_iter().flatten());
        steps(&all)
    })
}

/// Histories of two tests with one name in two files: one, both or neither
/// tagged, results with and without a file, in both orders, with every pair of
/// outcomes, of one or both of them, and a second suite that passes.
pub(crate) fn namesakes() -> impl Strategy<Value = Vec<Step>> {
    let tag = || prop_oneof![2 => Just(&[C1][..]), 1 => Just(&[][..])];
    let source = (tag(), tag()).prop_map(|(a, b)| {
        let other = file(FILES[2], [(U.to_owned(), &[C1][..])]);
        Step::Source(vec![
            file(A, [(T.to_owned(), a)]),
            file(B, [(T.to_owned(), b)]),
            other,
        ])
    });
    let entry = (
        prop_oneof![Just(None), select(vec![Some(A), Some(B)])],
        prop_oneof![3 => Just(&[][..]), 1 => Just(&[C1][..])],
        select(vec![
            Outcome::Pass,
            Outcome::Fail,
            Outcome::Error,
            Outcome::Skip,
        ]),
    );
    let entry = entry.prop_map(|(path, traces, outcome)| new_entry(T, path, traces, outcome));
    let first = select(vec![vec![A], vec![B], vec![A, B], vec![B, A]]);
    let second_suite = any::<bool>();
    let runs = vec(
        (option::weighted(0.3, source.clone()), vec(entry, 0..4)),
        1..4,
    );
    (source, first, second_suite, runs).prop_map(|(source, first, second_suite, runs)| {
        let first = first.into_iter();
        let first = first.map(|path| new_entry(T, Some(path), &[], Outcome::Pass));
        let mut steps = vec![source, record(S1, 1, first.collect())];
        if second_suite {
            let entry = new_entry(U, Some(FILES[2]), &[], Outcome::Pass);
            steps.push(record(S2, 2, vec![entry]));
        }
        for (at, (source, entries)) in (3..).zip(runs) {
            steps.extend(source);
            steps.push(record(S1, at, entries));
        }
        steps
    })
}

fn record(suite: &str, at: u32, entries: Vec<Entry>) -> Step {
    Step::Record(Run {
        suite: suite.to_owned(),
        at,
        millis: false,
        entries,
    })
}

fn new_entry(test: &str, path: Option<&str>, traces: &[&str], outcome: Outcome) -> Entry {
    Entry {
        test: test.to_owned(),
        path: path.map(str::to_owned),
        traces: traces.iter().map(|&id| id.to_owned()).collect(),
        outcome,
    }
}

fn file<'a>(path: &str, tests: impl IntoIterator<Item = (String, &'a [&'a str])>) -> File {
    let tests = tests.into_iter().map(|(test, tags)| {
        let tags: BTreeSet<_> = tags.iter().map(|&id| id.to_owned()).collect();
        (test, tags)
    });
    File {
        path: path.to_owned(),
        bytes: Bytes::Read,
        tests: tests.collect::<BTreeMap<_, _>>(),
        mentions: BTreeSet::new(),
    }
}

impl Tree {
    fn files(&self) -> Vec<File> {
        let mut files = Vec::new();
        for (number, (path, (bytes, mention))) in FILES.iter().zip(&self.files).enumerate() {
            let Some(bytes) = *bytes else { continue };
            let here = TESTS.iter().zip(&self.tests).flat_map(|(test, homes)| {
                let homes = homes
                    .iter()
                    .filter(move |home| home.0.index(FILES.len()) == number);
                homes.map(|home| ((*test).to_owned(), home.1))
            });
            files.push(File {
                bytes,
                mentions: mention.iter().map(|&id| id.to_owned()).collect(),
                ..file(path, here)
            });
        }
        files
    }

    /// The first file that is there and holds the test, unread ones included.
    fn home(&self, test: usize) -> &'static str {
        let mut files = self.files().into_iter();
        let home = files.find(|file| {
            TESTS
                .get(test)
                .is_some_and(|it| file.tests.contains_key(*it))
        });
        let known = FILES
            .into_iter()
            .find(|path| home.as_ref().is_some_and(|it| it.path == *path));
        known.unwrap_or(A)
    }

    fn entries(&self, results: &[Result]) -> Vec<Entry> {
        let mut entries = Vec::new();
        for result in results {
            let test = result.test.index(TESTS.len());
            let path = match &result.place {
                Place::Unnamed => None,
                Place::Home => Some(self.home(test)),
                Place::File(file) => Some(*file.get(&FILES)),
            };
            let name = result.test.get(&TESTS);
            for outcome in [Some(result.outcome), result.again].into_iter().flatten() {
                entries.push(new_entry(name, path, result.traces, outcome));
            }
        }
        entries
    }
}

fn steps(acts: &[Act]) -> Vec<Step> {
    let mut tree = Tree {
        tests: Default::default(),
        files: [(Some(Bytes::Read), None); 3],
    };
    let mut runs: Vec<Run> = Vec::new();
    let mut steps = Vec::new();
    for act in acts {
        let run = match act {
            Act::Tree(next) => {
                tree = next.clone();
                None
            }
            Act::MoveTest(test, homes) => {
                let mut tests = tree.tests.iter_mut();
                if let Some(test) = tests.nth(test.index(TESTS.len())) {
                    test.clone_from(homes);
                }
                None
            }
            Act::ChangeFile(file, state) => {
                let mut files = tree.files.iter_mut();
                if let Some(file) = files.nth(file.index(FILES.len())) {
                    *file = *state;
                }
                None
            }
            Act::Record(suite, when, results) => Some(Run {
                suite: (*suite).to_owned(),
                at: match when {
                    // Every second instant stays free for an older run.
                    When::Next => runs.iter().map(|run| run.at + 2).max().unwrap_or(2),
                    When::At(at) => *at,
                },
                millis: false,
                entries: tree.entries(results),
            }),
            Act::Again(run, results, respell) => {
                if runs.is_empty() {
                    continue;
                }
                let mut run = run.get(&runs).clone();
                if let Some(results) = results {
                    run.entries = tree.entries(results);
                    run.millis ^= *respell;
                }
                Some(run)
            }
            Act::Forget => {
                steps.push(Step::Forget);
                continue;
            }
            Act::DropRuns(suite) => {
                steps.push(Step::DropRuns((*suite).to_owned()));
                continue;
            }
            Act::Gc => {
                steps.push(Step::Gc);
                continue;
            }
        };
        if let Some(run) = run {
            runs.push(run.clone());
            steps.push(Step::Record(run));
        } else {
            steps.push(Step::Source(tree.files()));
        }
    }
    steps
}
