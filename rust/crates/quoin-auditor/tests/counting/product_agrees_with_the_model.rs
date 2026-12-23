// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The product against the hand-worked cases and against the model.

use std::cell::RefCell;
use std::collections::BTreeMap;

use ix_trace_rs::trace;
use proptest::prelude::*;
use proptest::test_runner::{FileFailurePersistence, TestRunner};

use crate::cases::{Case, cases, criteria, ruled_cases};
use crate::histories::{histories, namesakes};
use crate::model::{Model, Recorded, Step, Verdict};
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

#[trace("FR-032-AC-4", "FR-032-AC-17")]
#[ignore = "PLAT-2544: a test is its name and its file"]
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
/// `later` is whether a difference that rests on the design of PLAT-2544 is left
/// for that ticket. The history ends there, as it does at an open question.
fn compare(steps: &[Step], later: bool, tally: &Tally) -> Result<(), TestCaseError> {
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
            let rulings = model.rulings();
            if later && !rulings.is_empty() {
                reached(tally, "left for PLAT-2544");
                return Ok(());
            }
            let history = steps.iter().take(number + 1);
            let history: Vec<_> = history.map(|step| format!("  {step:?}")).collect();
            return Err(TestCaseError::fail(format!(
                "{}\nrests on {rulings:?}\nhistory:\n{}",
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
fn check(
    cases: u32,
    histories: &impl Strategy<Value = Vec<Step>>,
    later: bool,
) -> BTreeMap<String, usize> {
    let mut config = ProptestConfig {
        source_file: Some(file!()),
        failure_persistence: Some(Box::new(FileFailurePersistence::WithSource("regressions"))),
        ..ProptestConfig::default()
    };
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = cases;
    }
    let tally = Tally::default();
    let result = TestRunner::new(config).run(histories, |steps| compare(&steps, later, &tally));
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
    let tally = check(1_500, &histories(), true);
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

#[trace("FR-032-AC-4", "FR-032-AC-17")]
#[ignore = "PLAT-2544: a test is its name and its file"]
#[test]
fn any_history_of_two_tests_of_one_name_gives_the_answer_of_the_model() {
    let tally = check(1_500, &namesakes(), false);
    let wanted = [
        ("histories to the end", 3),
        ("verdict Healthy", 2),
        ("verdict Vacuous", 5),
        ("verdict NotEvaluated", 10),
        ("verdict Stale(FailedRun)", 5),
    ];
    assert_reached(&tally, &wanted);
}

#[ignore = "PLAT-2544: a test is its name and its file"]
#[test]
fn any_history_gives_the_answer_of_the_design_for_equal_names() {
    check(1_500, &histories(), false);
}
