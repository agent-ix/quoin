// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The reference model against the hand-worked cases and the printed table.
//! These tests judge the model, not the product, and so carry no criterion.

use std::collections::BTreeSet;

use crate::cases::{Case, cases, criteria, ruled_cases};
use crate::model::{
    Facts, Failure, Judgement, Model, Newest, Now, Origin, Reason, Report, Ruling, Unbacked, judge,
};

/// Every difference between a report and what a case expects.
pub(crate) fn differences(case: &Case, report: &Report) -> Vec<String> {
    let mut found = Vec::new();
    let mut compare = |criterion: &str, what: &str, got: String, want: String| {
        if got != want {
            found.push(format!(
                "{} ({})\n  {criterion}: {what} is {got}, not {want}",
                case.name, case.clause
            ));
        }
    };
    for want in &case.want {
        let id = want.criterion;
        compare(
            id,
            "verdict",
            format!("{:?}", report.verdicts.get(id)),
            format!("{:?}", Some(want.verdict)),
        );
        let counted: BTreeSet<_> = want
            .counted
            .iter()
            .map(|&(suite, test)| (id.to_owned(), suite.to_owned(), test.to_owned()))
            .collect();
        let got: BTreeSet<_> = report
            .counted
            .iter()
            .filter(|triple| triple.0 == id)
            .cloned()
            .collect();
        compare(id, "counted", format!("{got:?}"), format!("{counted:?}"));
        let unbacked: BTreeSet<_> = want
            .unbacked
            .iter()
            .map(|&(suite, test, reason, failed)| Unbacked {
                criterion: id.to_owned(),
                suite: suite.to_owned(),
                test: test.to_owned(),
                reason,
                failed,
            })
            .collect();
        let got: BTreeSet<_> = report
            .unbacked
            .iter()
            .filter(|item| item.criterion == id)
            .cloned()
            .collect();
        compare(id, "unbacked", format!("{got:?}"), format!("{unbacked:?}"));
        let failures: BTreeSet<_> = want
            .failures
            .iter()
            .map(|&(suite, test, outcome, at)| Failure {
                criterion: id.to_owned(),
                suite: suite.to_owned(),
                test: test.to_owned(),
                outcome,
                at,
            })
            .collect();
        let got: BTreeSet<_> = report
            .failures
            .iter()
            .filter(|item| item.criterion == id)
            .cloned()
            .collect();
        compare(id, "failures", format!("{got:?}"), format!("{failures:?}"));
    }
    found
}

/// What the model says differently, and the clauses that its answers rest on.
fn judge_model(cases: Vec<Case>) -> (Vec<String>, BTreeSet<Ruling>) {
    let mut found = Vec::new();
    let mut rulings = BTreeSet::new();
    for case in cases {
        let mut model = Model::new(criteria());
        for step in &case.steps {
            model
                .step(step)
                .unwrap_or_else(|open| panic!("{}: open question {open:?}", case.name));
        }
        let report = model
            .report()
            .unwrap_or_else(|open| panic!("{}: open question {open:?}", case.name));
        found.extend(differences(&case, &report));
        rulings.extend(model.rulings());
        for want in &case.want {
            for (suite, test, origin, files) in &want.stored {
                let stored = model
                    .bindings
                    .get(&(want.criterion.to_owned(), (*suite).to_owned()))
                    .and_then(|tests| tests.get(*test));
                let files: BTreeSet<_> = files.iter().map(|&file| file.to_owned()).collect();
                if stored.is_none_or(|got| got.origin != *origin || got.files != files) {
                    found.push(format!(
                        "{}: stores {stored:?}, not {origin:?} {files:?}",
                        case.name
                    ));
                }
            }
        }
    }
    (found, rulings)
}

#[test]
fn the_model_gives_the_hand_worked_answers() {
    let (found, _) = judge_model(cases());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_model_follows_the_design_for_equal_names() {
    let (found, rulings) = judge_model(ruled_cases());
    assert!(found.is_empty(), "{}", found.join("\n"));
    let all = BTreeSet::from([
        Ruling::NameAndFile,
        Ruling::NameNotUnique,
        Ruling::UnreadIsUnknown,
        Ruling::PathOfNoCandidate,
    ]);
    assert_eq!(rulings, all, "each clause decides a case");
}

/// The printed table, row by row. `None` in a column is "any".
struct Row {
    number: usize,
    origins: &'static [Option<Origin>],
    now: &'static [Now],
    elsewhere: Option<bool>,
    unread: Option<bool>,
    newest: Newest,
    result: Judgement,
}

const ANY_ORIGIN: &[Option<Origin>] = &[
    Some(Origin::Tagged),
    Some(Origin::Untagged),
    Some(Origin::AbsentCriterionTagged),
    Some(Origin::Absent),
    Some(Origin::Lost),
    Some(Origin::LostTagged),
    None,
];
const ANY_NOW: &[Now] = &[Now::Tagged, Now::Untagged, Now::Gone];

impl Row {
    fn holds(&self, facts: Facts) -> bool {
        self.origins.contains(&facts.origin)
            && self.now.contains(&facts.now)
            && self.elsewhere.is_none_or(|yes| yes == facts.elsewhere)
            && self.unread.is_none_or(|yes| yes == facts.unread)
            && self.newest == facts.newest
    }
}

/// The number of the printed row that holds these facts.
pub(crate) fn row_number(facts: Facts) -> usize {
    let mut rows = table().into_iter();
    rows.find(|row| row.holds(facts))
        .map_or(0, |row| row.number)
}

fn table() -> Vec<Row> {
    use Judgement::{Counts, Out, Stays};
    use Newest::NotFailed;
    let row = |number, origins, now, elsewhere, unread, newest, result| Row {
        number,
        origins,
        now,
        elsewhere,
        unread,
        newest,
        result,
    };
    let tagged: &[_] = &[Some(Origin::Tagged)];
    let untagged: &[_] = &[Some(Origin::Untagged)];
    let absent_tagged: &[_] = &[Some(Origin::AbsentCriterionTagged)];
    let absent: &[_] = &[Some(Origin::Absent)];
    let lost: &[_] = &[Some(Origin::Lost), Some(Origin::LostTagged)];
    let nothing: &[_] = &[None];
    let (yes, no) = (Some(true), Some(false));
    vec![
        row(1, ANY_ORIGIN, ANY_NOW, None, None, Newest::NoRecord, Counts),
        // The reason in a "stays" is that of the row without the failure.
        row(
            2,
            ANY_ORIGIN,
            ANY_NOW,
            None,
            None,
            Newest::Failed,
            Stays(None),
        ),
        row(3, tagged, &[Now::Tagged], None, None, NotFailed, Counts),
        row(
            4,
            tagged,
            &[Now::Untagged],
            None,
            None,
            NotFailed,
            Out(Reason::TagRemoved),
        ),
        row(
            5,
            tagged,
            &[Now::Gone],
            None,
            no,
            NotFailed,
            Out(Reason::TestRemoved),
        ),
        row(
            6,
            tagged,
            &[Now::Gone],
            None,
            yes,
            NotFailed,
            Out(Reason::SourceUnreadable),
        ),
        row(
            7,
            untagged,
            &[Now::Tagged, Now::Untagged],
            None,
            None,
            NotFailed,
            Counts,
        ),
        row(
            8,
            untagged,
            &[Now::Gone],
            None,
            no,
            NotFailed,
            Out(Reason::TestRemoved),
        ),
        row(
            9,
            untagged,
            &[Now::Gone],
            None,
            yes,
            NotFailed,
            Out(Reason::SourceUnreadable),
        ),
        row(
            10,
            absent_tagged,
            &[Now::Tagged],
            None,
            None,
            NotFailed,
            Counts,
        ),
        row(
            11,
            absent_tagged,
            &[Now::Untagged, Now::Gone],
            yes,
            None,
            NotFailed,
            Counts,
        ),
        row(
            12,
            absent_tagged,
            &[Now::Untagged, Now::Gone],
            no,
            no,
            NotFailed,
            Out(Reason::CriterionUntagged),
        ),
        row(
            13,
            absent_tagged,
            &[Now::Untagged, Now::Gone],
            no,
            yes,
            NotFailed,
            Out(Reason::SourceUnreadable),
        ),
        row(14, absent, ANY_NOW, None, None, NotFailed, Counts),
        row(
            15,
            lost,
            ANY_NOW,
            None,
            None,
            NotFailed,
            Out(Reason::AbsentWhenRecorded),
        ),
        row(16, nothing, &[Now::Tagged], None, None, NotFailed, Counts),
        row(
            17,
            nothing,
            &[Now::Untagged],
            None,
            None,
            NotFailed,
            Out(Reason::OriginNotRecorded),
        ),
        row(
            18,
            nothing,
            &[Now::Gone],
            None,
            no,
            NotFailed,
            Out(Reason::OriginNotRecorded),
        ),
        row(
            19,
            nothing,
            &[Now::Gone],
            None,
            yes,
            NotFailed,
            Out(Reason::SourceUnreadable),
        ),
    ]
}

#[test]
fn the_model_is_the_printed_table() {
    let table = table();
    let lookup = |facts: Facts| {
        let rows: Vec<_> = table.iter().filter(|row| row.holds(facts)).collect();
        let [row] = rows.as_slice() else {
            let numbers: Vec<_> = rows.iter().map(|row| row.number).collect();
            panic!("{facts:?} is in the rows {numbers:?}, not in one");
        };
        row.result
    };
    for &origin in ANY_ORIGIN {
        for &now in ANY_NOW {
            for (elsewhere, unread) in [(false, false), (false, true), (true, false), (true, true)]
            {
                for newest in [Newest::NoRecord, Newest::Failed, Newest::NotFailed] {
                    let facts = Facts {
                        origin,
                        now,
                        elsewhere,
                        unread,
                        newest,
                    };
                    let want = match lookup(facts) {
                        // "If the same case without the failure would not count,
                        // the list names the test with that reason."
                        Judgement::Stays(_) => match lookup(Facts {
                            newest: Newest::NotFailed,
                            ..facts
                        }) {
                            Judgement::Out(reason) => Judgement::Stays(Some(reason)),
                            _ => Judgement::Stays(None),
                        },
                        other => other,
                    };
                    assert_eq!(judge(facts), want, "{facts:?}");
                }
            }
        }
    }
}
