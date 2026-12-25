// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The product against the hand-worked cases and against the model.

use std::cell::RefCell;
use std::collections::BTreeMap;

use ix_trace_rs::trace;
use proptest::prelude::*;
use proptest::test_runner::{FileFailurePersistence, TestRunner};

use crate::cases::{A, B, C1, C2, C12, Case, S1, S2, T, TC, U, cases, criteria, file, ruled_cases};
use crate::histories::{histories, namesakes};
use crate::model::{
    Bytes, Cause, Entry, File, Model, Outcome, Reason, Recorded, Report, Run, Step, Verdict,
};
use crate::model_agrees_with_the_text::{differences, row_number};
use crate::product::{Product, request};

fn judge_product(cases: Vec<Case>) -> Vec<String> {
    let mut found = Vec::new();
    for case in cases {
        let mut product = Product::new(criteria());
        for step in &case.steps {
            product.step(step);
        }
        match product.report() {
            Ok(report) => found.extend(differences(&case, &report)),
            Err(error) => found.push(format!("{} ({})\n  {error}", case.name, case.clause)),
        }
    }
    found
}

#[trace(
    "FR-030-AC-4",
    "FR-030-AC-46",
    "FR-030-AC-50",
    "FR-032-AC-4",
    "FR-032-AC-17",
    "FR-032-AC-25",
    "FR-032-AC-33",
    "FR-032-AC-34"
)]
#[test]
fn the_product_gives_the_hand_worked_answers() {
    let found = judge_product(cases());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[trace(
    "FR-030-AC-57",
    "FR-030-AC-58",
    "FR-030-AC-62",
    "FR-030-AC-63",
    "FR-030-AC-64",
    "FR-030-AC-65",
    "FR-032-AC-4",
    "FR-032-AC-17"
)]
#[test]
fn the_product_tells_tests_of_equal_names_apart() {
    let found = judge_product(ruled_cases());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

proptest! {
    /// The model tells runs apart by their members, the product by what it is
    /// given. A difference that is not written would read as a wrong answer.
    #[test]
    fn different_runs_are_written_differently(steps in histories()) {
        let runs = steps.iter().filter_map(|step| match step {
            Step::Record(run) => Some(run),
            _ => None,
        });
        let runs: Vec<_> = runs.collect();
        for (number, run) in runs.iter().enumerate() {
            for other in runs.iter().skip(number + 1).filter(|other| *other != run) {
                let written = [run, other].map(|run| format!("{:?}", request(run)));
                let [run, other] = &written;
                prop_assert_ne!(run, other);
            }
        }
    }
}

/// How often the histories reached something.
type Tally = RefCell<BTreeMap<String, usize>>;

fn reached(tally: &Tally, what: impl Into<String>) {
    *tally.borrow_mut().entry(what.into()).or_default() += 1;
}

/// Play a history on both sides and compare after every step.
///
/// The history ends at an open question.
fn compare(steps: &[Step], tally: &Tally) -> Result<(), TestCaseError> {
    reached(tally, "histories");
    let mut model = Model::new(criteria());
    let mut product = Product::new(criteria());
    for (number, step) in steps.iter().enumerate() {
        let expected = model.step(step);
        let got = product.step(step);
        let answers = expected.and_then(|recorded| Ok((recorded, model.report()?)));
        let (recorded, report) = match answers {
            Ok(answers) => answers,
            Err(open) => {
                reached(tally, format!("open {open:?}"));
                return Ok(());
            }
        };
        let mut found = Vec::new();
        if got != recorded {
            found.push(format!("the step gives {got:?}, not {recorded:?}"));
        }
        let stored = product.stored();
        if stored != model.bindings {
            found.push(format!("stored is {stored:?}, not {:?}", model.bindings));
        }
        match product.report() {
            Ok(got) if got == report => {}
            Ok(got) => found.push(format!("the report is {got:?}, not {report:?}")),
            Err(error) => found.push(error),
        }
        if !found.is_empty() {
            let history = steps.iter().take(number + 1);
            let history: Vec<_> = history.map(|step| format!("  {step:?}")).collect();
            return Err(TestCaseError::fail(format!(
                "{}\nhistory:\n{}",
                found.join("\n"),
                history.join("\n")
            )));
        }
        count_what_was_reached(&model, step, recorded.as_ref(), &report.verdicts, tally);
    }
    reached(tally, "histories to the end");
    Ok(())
}

fn count_what_was_reached(
    model: &Model,
    step: &Step,
    recorded: Option<&Recorded>,
    verdicts: &BTreeMap<String, Verdict>,
    tally: &Tally,
) {
    reached(tally, "states");
    match step {
        Step::Record(_) if recorded == Some(&Recorded::Refused) => reached(tally, "refused"),
        Step::Record(run) if model.newest(&run.suite).is_some_and(|it| it.at > run.at) => {
            reached(tally, "older run");
        }
        _ => {}
    }
    for ((id, suite), tests) in &model.bindings {
        let criterion = model.criteria.iter().find(|it| it.id == *id);
        for (test, stored) in tests {
            reached(tally, format!("stored {:?}", stored.origin));
            let facts = criterion.map(|it| model.facts(it, suite, test, stored));
            if let Some(Ok(facts)) = facts {
                reached(tally, format!("row {:02}", row_number(facts)));
            }
        }
    }
    for verdict in verdicts.values() {
        reached(tally, format!("verdict {verdict:?}"));
    }
}

/// Run `cases` histories, or as many as `PROPTEST_CASES` says.
fn check(cases: u32, histories: &impl Strategy<Value = Vec<Step>>) -> BTreeMap<String, usize> {
    let mut config = ProptestConfig {
        source_file: Some(file!()),
        failure_persistence: Some(Box::new(FileFailurePersistence::WithSource("regressions"))),
        ..ProptestConfig::default()
    };
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = cases;
    }
    let tally = Tally::default();
    let result = TestRunner::new(config).run(histories, |steps| compare(&steps, &tally));
    if let Err(error) = result {
        panic!("{error}");
    }
    let tally = tally.into_inner();
    for (what, times) in &tally {
        println!("{times:>8} {what}");
    }
    tally
}

/// Fail when a state was reached less often than once in this many histories.
fn assert_reached(tally: &BTreeMap<String, usize>, once_in: &[(&str, usize)]) {
    let histories = tally.get("histories").copied().unwrap_or_default();
    let rare: Vec<_> = once_in
        .iter()
        .filter(|(what, once_in)| {
            tally.get(*what).copied().unwrap_or_default() * once_in < histories
        })
        .collect();
    assert!(rare.is_empty(), "reached too seldom: {rare:?} in {tally:?}");
}

#[trace(
    "FR-030-AC-3",
    "FR-030-AC-4",
    "FR-030-AC-12",
    "FR-030-AC-22",
    "FR-030-AC-31",
    "FR-030-AC-46",
    "FR-030-AC-47",
    "FR-030-AC-48",
    "FR-030-AC-49",
    "FR-030-AC-50",
    "FR-032-AC-25",
    "FR-032-AC-26",
    "FR-032-AC-33",
    "FR-032-AC-34"
)]
#[test]
fn any_history_gives_the_answer_of_the_model() {
    let tally = check(1_500, &histories());
    let mut wanted = vec![
        ("histories to the end", 2),
        ("refused", 20),
        ("older run", 20),
        ("verdict Healthy", 2),
        ("verdict Vacuous", 5),
        ("verdict NotEvaluated", 5),
        ("verdict Stale(MissingRun)", 10),
        ("verdict Stale(FailedRun)", 5),
        ("stored Some(Lost)", 50),
        ("stored Some(LostTagged)", 50),
        ("stored Some(Absent)", 10),
        ("stored None", 10),
    ];
    let rows: Vec<_> = (1..=19).map(|row| format!("row {row:02}")).collect();
    wanted.extend(rows.iter().map(|row| (row.as_str(), 100)));
    assert_reached(&tally, &wanted);
}

#[trace("FR-030-AC-57", "FR-032-AC-4", "FR-032-AC-17")]
#[test]
fn any_history_of_two_tests_of_one_name_gives_the_answer_of_the_model() {
    let tally = check(1_500, &namesakes());
    let wanted = [
        ("histories to the end", 3),
        ("verdict Healthy", 2),
        ("verdict Vacuous", 6),
        ("verdict NotEvaluated", 60),
        ("verdict Stale(FailedRun)", 5),
    ];
    assert_reached(&tally, &wanted);
}

/// FR-030-AC-58: a result that names a readable file without the test leaves the
/// test not evaluated while its stored file is unread, also when another stored
/// file still holds the test.
#[trace("FR-030-AC-58")]
#[test]
fn a_result_of_a_file_without_the_test_waits_for_the_unread_stored_file() {
    let entry = |path: Option<&str>, traces: &[&str]| Entry {
        test: T.to_owned(),
        path: path.map(str::to_owned),
        traces: traces.iter().map(|&id| id.to_owned()).collect(),
        outcome: Outcome::Pass,
    };
    let tagged: &[(&str, &[&str])] = &[(T, &[C1])];
    let mut source = vec![file(A, tagged), file(B, &[]), file("tests/c.rs", tagged)];
    let mut product = Product::new(criteria());
    product.step(&Step::Source(source.clone()));
    product.step(&Step::Record(Run {
        suite: S1.to_owned(),
        at: 2,
        millis: false,
        entries: vec![entry(None, &[]), entry(Some(B), &[C1])],
    }));
    if let Some(unread) = source.last_mut() {
        unread.bytes = Bytes::Unread;
    }
    product.step(&Step::Source(source));
    let report = product.report().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report.verdicts.get(C1), Some(&Verdict::NotEvaluated));
    assert!(report.counted.is_empty(), "{:?}", report.counted);
}

/// FR-030: a pass of a file that no longer holds the test is ambiguous when two
/// files can have taken the test.
#[trace("FR-030-AC-57")]
#[test]
fn a_pass_of_an_old_file_of_two_tests_is_not_evaluated() {
    let pass = |path: Option<&str>, id: &str, at: u32| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries: vec![Entry {
                test: U.to_owned(),
                path: path.map(str::to_owned),
                traces: [id.to_owned()].into_iter().collect(),
                outcome: Outcome::Pass,
            }],
        })
    };
    let untagged: &[(&str, &[&str])] = &[(U, &[])];
    let mut product = Product::new(criteria());
    product.step(&Step::Source(vec![file(B, untagged)]));
    product.step(&pass(None, TC, 2));
    product.step(&pass(Some(B), C1, 4));
    product.step(&Step::Source(vec![
        file(A, untagged),
        file(B, &[]),
        file("tests/c.rs", untagged),
    ]));
    let report = product.report().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report.verdicts.get(C2), Some(&Verdict::NotEvaluated));
    assert_eq!(report.verdicts.get(C12), Some(&Verdict::NotEvaluated));
}

/// FR-030-AC-57: an unread file can be the old file of each of two tests of the name,
/// whether or not those have results of their own.
#[trace("FR-030-AC-57")]
#[test]
fn a_pass_of_an_unread_old_file_of_two_tests_is_not_evaluated() {
    let untagged: &[(&str, &[&str])] = &[(U, &[])];
    let mut unread = file(A, &[]);
    unread.bytes = Bytes::Unread;
    for with_their_own in [false, true] {
        let mut product = Product::new(criteria());
        let run = |at, entries| {
            Step::Record(Run {
                suite: S1.to_owned(),
                at,
                millis: false,
                entries,
            })
        };
        product.step(&Step::Source(vec![
            unread.clone(),
            file(B, &[]),
            file("tests/c.rs", &[]),
        ]));
        product.step(&run(2, vec![passed(U, None, &[C1])]));
        let mut entries = vec![passed(U, Some(A), &[TC])];
        if with_their_own {
            entries.extend([B, "tests/c.rs"].map(|path| passed(U, Some(path), &[])));
        }
        product.step(&run(4, entries));
        product.step(&Step::Source(vec![
            unread.clone(),
            file(B, untagged),
            file("tests/c.rs", untagged),
        ]));
        let report = product.report().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            report.verdicts.get(C1),
            Some(&Verdict::NotEvaluated),
            "{with_their_own}"
        );
    }
}

/// FR-030-AC-57: two files that results name both fit, also for a name that no file
/// holds.
#[trace("FR-030-AC-57")]
#[test]
fn a_pass_of_two_files_of_a_name_that_no_file_holds_is_not_evaluated() {
    let run = |at, entries| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries,
        })
    };
    let mut product = Product::new(criteria());
    product.step(&Step::Source(vec![file(A, &[]), file(B, &[])]));
    product.step(&run(2, vec![passed(U, None, &[C1])]));
    product.step(&run(
        4,
        vec![passed(U, Some(A), &[]), passed(U, Some(B), &[])],
    ));
    let report = product.report().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report.verdicts.get(C1), Some(&Verdict::NotEvaluated));
}

/// FR-030-AC-58: the readable stored file holds the test without the tag that it once
/// carried, so the test is withdrawn, whatever a tagged test in a third file says.
#[trace("FR-030-AC-58")]
#[test]
fn a_test_without_its_tag_is_withdrawn_beside_an_unread_stored_file() {
    const THIRD: &str = "tests/c.rs";
    let tagged: &[(&str, &[&str])] = &[(T, &[C1])];
    let mut unread = file(THIRD, tagged);
    unread.bytes = Bytes::Unread;
    for path in [None, Some("tests/d.rs")] {
        let mut product = Product::new(criteria());
        let before = vec![
            file(A, tagged),
            file(THIRD, tagged),
            file("tests/d.rs", &[]),
        ];
        product.step(&Step::Source(before));
        product.step(&Step::Record(Run {
            suite: S1.to_owned(),
            at: 2,
            millis: false,
            entries: vec![passed(T, None, &[]), passed(T, path, &[C1])],
        }));
        product.step(&Step::Source(vec![
            file(A, &[(T, &[])]),
            file(B, tagged),
            unread.clone(),
            file("tests/d.rs", &[]),
        ]));
        let report = product.report().unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            report.verdicts.get(C1),
            Some(&Verdict::Undischarged),
            "{path:?}"
        );
        let reasons: Vec<_> = report.unbacked.iter().map(|it| it.reason).collect();
        assert_eq!(reasons, [Reason::TagRemoved], "{path:?}");
    }
}

/// FR-030-AC-54: the run of an ended failure stays for another failure, so a run that
/// names a second file lists the ended one again, with `gc` and without.
#[trace("FR-030-AC-54", "FR-032-AC-25")]
#[test]
fn an_ended_failure_of_a_kept_run_is_judged_as_without_gc() {
    let run = |at, entries| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries,
        })
    };
    let failed = |test, id| Entry {
        outcome: Outcome::Fail,
        ..passed(test, None, &[id])
    };
    let listed = |is_collected: bool| {
        let mut product = Product::new(criteria());
        product.step(&Step::Source(vec![file(A, &[]), file(B, &[])]));
        product.step(&run(2, vec![failed(T, C1), failed(U, C2)]));
        product.step(&run(4, vec![passed(T, Some(B), &[C1])]));
        if is_collected {
            product.step(&Step::Gc);
        }
        let failures = |product: &Product| -> Vec<_> {
            let report = product.report().unwrap_or_else(|error| panic!("{error}"));
            report.failures.into_iter().map(|it| it.test).collect()
        };
        let ended = failures(&product);
        product.step(&run(6, vec![passed(T, Some(A), &[C1])]));
        (ended, failures(&product))
    };
    let expected = (vec![U.to_owned()], vec![T.to_owned(), U.to_owned()]);
    assert_eq!(listed(false), expected);
    assert_eq!(listed(true), expected);
}

/// The report on `steps`, of which the product and the model give the same.
fn agreed(steps: &[Step]) -> Report {
    let mut model = Model::new(criteria());
    let mut product = Product::new(criteria());
    for step in steps {
        let recorded = model.step(step);
        let recorded = recorded.unwrap_or_else(|open| panic!("{open:?}"));
        assert_eq!(product.step(step), recorded, "{step:?}");
    }
    let report = product.report().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(model.report().as_ref(), Ok(&report), "{steps:?}");
    assert_eq!(product.stored(), model.bindings, "{steps:?}");
    report
}

/// The reports on the runs with a `gc` before the last one, and without.
fn with_gc_and_without(source: Vec<File>, runs: Vec<(u32, Vec<Entry>)>) -> [Report; 2] {
    let runs = runs.into_iter().map(|(at, entries)| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries,
        })
    });
    let mut steps = vec![Step::Source(source)];
    steps.extend(runs);
    let without = agreed(&steps);
    steps.insert(steps.len() - 1, Step::Gc);
    [agreed(&steps), without]
}

/// FR-030-AC-53: one run names the only file of a test whose failure names none. A
/// later pass in a second file does not end that failure, after `gc` either.
#[trace("FR-030-AC-53", "FR-032-AC-24", "FR-032-AC-25")]
#[test]
fn a_failure_without_a_file_stands_after_gc_and_a_pass_in_a_second_file() {
    let tagged: &[(&str, &[&str])] = &[(T, &[C1])];
    let untagged: &[(&str, &[&str])] = &[(T, &[])];
    for tests in [tagged, untagged, &[]] {
        let failed = Entry {
            outcome: Outcome::Fail,
            ..passed(T, None, &[C1])
        };
        let runs = vec![
            (2, vec![passed(T, Some(A), &[])]),
            (4, vec![failed]),
            (6, vec![passed(T, Some(B), &[C1])]),
        ];
        let source = vec![file(A, tests), file(B, tests)];
        for report in with_gc_and_without(source, runs) {
            let cause = Verdict::Stale(Cause::FailedRun);
            assert_eq!(report.verdicts.get(C1), Some(&cause), "{tests:?}");
            let failures: Vec<_> = report.failures.iter().map(|it| it.at).collect();
            assert_eq!(failures, [4], "{tests:?}");
        }
    }
}

/// FR-030-AC-54: the run of an ended failure stays for another failure, and an older
/// run is the only one that names the first file of the ended one.
#[trace("FR-030-AC-54", "FR-032-AC-25")]
#[test]
fn an_ended_failure_of_a_kept_run_is_listed_again_when_an_older_run_named_its_file() {
    let failed = |test, id| Entry {
        outcome: Outcome::Fail,
        ..passed(test, None, &[id])
    };
    let untagged: &[(&str, &[&str])] = &[(T, &[])];
    let runs = vec![
        (2, vec![passed(T, Some(A), &[])]),
        (4, vec![failed(T, C1), failed(U, C2)]),
        (5, vec![passed(T, None, &[C1])]),
        (6, vec![passed(T, Some(B), &[C1])]),
    ];
    let source = vec![file(A, untagged), file(B, untagged)];
    for report in with_gc_and_without(source, runs) {
        let cause = Verdict::Stale(Cause::FailedRun);
        assert_eq!(report.verdicts.get(C1), Some(&cause));
        let failures: Vec<_> = report.failures.iter().map(|it| it.test.as_str()).collect();
        assert_eq!(failures, [T, U]);
    }
}

/// FR-030-AC-54: `gc` deleted the pass of a test, so it ends no failure of it that is
/// recorded later with an earlier instant.
#[trace("FR-030-AC-54", "FR-032-AC-25")]
#[test]
fn a_pass_that_gc_deleted_ends_no_failure_recorded_later() {
    let run = |at, entry| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries: vec![entry],
        })
    };
    let failed = Entry {
        outcome: Outcome::Fail,
        ..passed(U, None, &[C1])
    };
    let report = agreed(&[
        Step::Source(vec![file(A, &[]), file(B, &[])]),
        run(2, passed(T, None, &[])),
        run(4, passed(U, None, &[])),
        run(6, passed("test_v", None, &[C1])),
        Step::Gc,
        run(3, failed),
    ]);
    let cause = Verdict::Stale(Cause::FailedRun);
    assert_eq!(report.verdicts.get(C1), Some(&cause));
}

/// FR-030-AC-79: `gc` deleted the only run that named the first file of a test that had
/// not failed. A later pass in a second file ends no failure without a path, as without
/// `gc`, whether the source tags the test or not.
#[trace("FR-030-AC-79", "FR-032-AC-25")]
#[test]
fn a_failure_without_a_file_stands_after_gc_deleted_the_run_of_the_first_file() {
    let tagged: &[(&str, &[&str])] = &[(T, &[C1])];
    let untagged: &[(&str, &[&str])] = &[(T, &[])];
    let run = |at, entry| {
        Step::Record(Run {
            suite: S1.to_owned(),
            at,
            millis: false,
            entries: vec![entry],
        })
    };
    for tests in [tagged, untagged, &[]] {
        let failed = Entry {
            outcome: Outcome::Fail,
            ..passed(T, None, &[C1])
        };
        let mut steps = vec![
            Step::Source(vec![file(A, tests), file(B, tests)]),
            run(2, passed(T, Some(A), &[C1])),
            run(4, passed(T, None, &[C1])),
            Step::Gc,
            run(6, failed),
            run(8, passed(T, Some(B), &[C1])),
        ];
        let collected = agreed(&steps);
        steps.retain(|step| !matches!(step, Step::Gc));
        for report in [collected, agreed(&steps)] {
            let cause = Verdict::Stale(Cause::FailedRun);
            assert_eq!(report.verdicts.get(C1), Some(&cause), "{tests:?}");
            let failures: Vec<_> = report.failures.iter().map(|it| it.at).collect();
            assert_eq!(failures, [6], "{tests:?}");
        }
    }
}

/// FR-030-AC-47: the newest run of the other suite holds only a namesake of its stored
/// test, so the origin of that test does not apply to the namesake.
#[trace("FR-030-AC-47")]
#[test]
fn a_result_of_a_namesake_does_not_say_where_the_test_of_another_suite_is() {
    let mut product = Product::new(criteria());
    product.step(&Step::Source(vec![
        file(A, &[(T, &[C2])]),
        file(B, &[(T, &[C1])]),
    ]));
    let runs = [
        (S1, 2, passed(T, Some(B), &[])),
        (S1, 4, passed(T, Some(A), &[])),
        (S2, 6, passed(T, Some(A), &[C1])),
    ];
    for (suite, at, entry) in runs {
        product.step(&Step::Record(Run {
            suite: suite.to_owned(),
            at,
            millis: false,
            entries: vec![entry],
        }));
    }
    let report = product.report().unwrap_or_else(|error| panic!("{error}"));
    assert!(report.unbacked.is_empty(), "{:?}", report.unbacked);
    assert_eq!(report.verdicts.get(C1), Some(&Verdict::Healthy));
}

/// FR-030-AC-48: a run that is recorded again takes the files from its own results,
/// and one of them names no file, so the test gets no origin.
#[trace("FR-030-AC-48")]
#[test]
fn a_run_recorded_again_judges_the_test_by_all_its_results() {
    const THIRD: &str = "tests/c.rs";
    let tagged: &[(&str, &[&str])] = &[(T, &[C1])];
    let mut unread = file(THIRD, tagged);
    unread.bytes = Bytes::Unread;
    let mut unread_without_id = file(THIRD, &[]);
    unread_without_id.bytes = Bytes::Unread;
    let run = Step::Record(Run {
        suite: S1.to_owned(),
        at: 2,
        millis: false,
        entries: vec![passed(T, None, &[C1]), passed(T, Some(THIRD), &[C1])],
    });
    agreed(&[
        Step::Source(vec![file(A, &[]), file(B, &[]), unread]),
        run.clone(),
        Step::Source(vec![file(A, tagged), file(B, &[]), unread_without_id]),
        run,
    ]);
}

/// FR-030-AC-47: one own result of the test being recorded names no file, so its file
/// is not known and the origin and the unread file of the other suite apply to it.
#[trace("FR-030-AC-47")]
#[test]
fn a_test_with_an_own_result_without_a_file_is_one_test_with_that_of_another_suite() {
    const THIRD: &str = "tests/c.rs";
    let tagged: &[(&str, &[&str])] = &[(U, &[C1])];
    let mut unread = file(THIRD, tagged);
    unread.bytes = Bytes::Unread;
    let run = |suite: &str, at, entries| {
        Step::Record(Run {
            suite: suite.to_owned(),
            at,
            millis: false,
            entries,
        })
    };
    let report = agreed(&[
        Step::Source(vec![file(A, tagged), file(B, &[]), file(THIRD, tagged)]),
        run(S1, 4, vec![passed(U, Some(THIRD), &[])]),
        Step::Source(vec![file(A, tagged), file(B, &[]), unread]),
        run(S2, 6, vec![passed(U, Some(A), &[]), passed(U, None, &[C1])]),
    ]);
    assert_eq!(report.verdicts.get(C1), Some(&Verdict::NotEvaluated));
}

fn passed(test: &str, path: Option<&str>, traces: &[&str]) -> Entry {
    Entry {
        test: test.to_owned(),
        path: path.map(str::to_owned),
        traces: traces.iter().map(|&id| id.to_owned()).collect(),
        outcome: Outcome::Pass,
    }
}
