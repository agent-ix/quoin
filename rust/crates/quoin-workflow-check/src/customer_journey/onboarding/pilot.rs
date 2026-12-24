// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! First value, the decisions of an evaluation and its closeout over the IT-005
//! account (IT-007). All people, dates and decisions are made up.

mod evaluation;
mod first_value;

use super::account::{Account, Kind};
use super::gate::{Denial, Gate};
use super::{ACCOUNT, MANIFEST, REQUIREMENT, Repository, SAMPLE_SRC, STAND_IN_SRC};
use super::{attempt, query, receipt, trace};
use crate::customer_journey::sample::Journey;
use crate::customer_journey::{Case, CaseResult, Failure, Outcome, Product, Tools, sha256};
use evaluation::{Cancellation, Closeout, Decision, Entry, Evaluation, Phase, Settlement};
use evaluation::{Refusal, Unresolved};
use first_value::{Basis, Files, FirstValue, Review};
use ix_trace_rs::implements;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;

const PILOT: &str = include_str!("../../../fixtures/customer-journey/pilot-v1/pilot.json");
pub(in crate::customer_journey) const FIXTURE: &[(&str, &str)] = &[
    ("account.json", ACCOUNT),
    ("pilot.json", PILOT),
    (
        "sample-results.json",
        include_str!("../../../fixtures/customer-journey/pilot-v1/sample-results.json"),
    ),
    (
        "stand-in-results.json",
        include_str!("../../../fixtures/customer-journey/pilot-v1/stand-in-results.json"),
    ),
    ("sample/manifest.yaml", MANIFEST),
    ("sample/spec/FR-001.md", REQUIREMENT),
    ("sample/src/check.rs", SAMPLE_SRC),
    ("stand-in/manifest.yaml", MANIFEST),
    ("stand-in/spec/FR-001.md", REQUIREMENT),
    ("stand-in/src/check.rs", STAND_IN_SRC),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_field_names,
    reason = "the fields are the members of pilot.json"
)]
struct Pilot {
    people_are_made_up: bool,
    criterion: String,
    planned_end: String,
    review: PlannedReview,
    decisions: Vec<Entry>,
    cancellation_before_first_value: Cancellation,
    cancellation_after_pilot: Cancellation,
    closeout: Closeout,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedReview {
    reviewer: String,
    date: String,
    accepts: bool,
}

const fn journey(repository: Repository) -> Journey {
    match repository {
        Repository::Sample => Journey {
            directory: "sample",
            suite: "SUITE-PILOT-SAMPLE",
            results: "sample-results.json",
            out: "sample-report",
            document: "sample-report/DOS-SRS.md",
            title: "Synthetic check",
        },
        Repository::StandIn => Journey {
            directory: "stand-in",
            suite: "SUITE-PILOT-STAND-IN",
            results: "stand-in-results.json",
            out: "stand-in-report",
            document: "stand-in-report/DOS-SRS.md",
            title: "Synthetic check",
        },
    }
}

fn failure(step: &'static str, reason: &'static str) -> Failure {
    Failure::new(Outcome::Failed, Product::Suite, step, reason)
}

impl Pilot {
    fn load(case: &mut Case<'_>) -> CaseResult<Self> {
        let invalid = || failure("pilot_fixture", "invalid_fixture");
        let bytes = fs::read(case.repo("pilot.json")).map_err(|_| invalid())?;
        let pilot: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        case.check(
            Product::Suite,
            "pilot_people",
            "every person of the fixture is made up",
            pilot.people_are_made_up,
        )?;
        Ok(pilot)
    }

    /// The made-up client review of these files.
    fn review(&self, files: &Files) -> Review {
        Review {
            reviewer: self.review.reviewer.clone(),
            date: self.review.date.clone(),
            criterion: self.criterion.clone(),
            files: files.clone(),
            accepts: self.review.accepts,
        }
    }

    fn decision(&self, decision: Decision) -> CaseResult<&Entry> {
        let mut decisions = self.decisions.iter();
        let entry = decisions.find(|entry| entry.decision == decision);
        entry.ok_or_else(|| failure("pilot_fixture", "missing_fixture_record"))
    }
}

/// Trace the criterion, record a run and make the report in one repository. Returns
/// what a client reviews.
#[implements("IT-007-SC-01")]
fn produce(case: &mut Case<'_>, tools: &Tools, repository: Repository) -> CaseResult<Files> {
    let traced = trace(case, &tools.quire, repository)?;
    let journey = journey(repository);
    case.record_run(&tools.quoin, journey)?;
    case.generate_dossier(&tools.dossier, journey)?;
    let report = fs::read(case.repo(journey.document));
    let report = report.map_err(|_| failure("pilot_report", "document_unreadable"))?;
    let files = Files {
        trace_sha256: traced.output_sha256,
        report_sha256: sha256(&report),
        source_sha256: traced.source_sha256,
    };
    case.note(
        Product::Suite,
        "review_files",
        "the trace output, the report and the traced source that a client reviews",
        json!({"repository": journey.directory, "files": files}),
        true,
    );
    Ok(files)
}

/// Try to record first value and check the answer.
#[implements("IT-007-SC-01", "IT-007-SC-02", "IT-007-SC-03")]
fn try_first_value(
    case: &mut Case<'_>,
    criterion: &str,
    basis: Basis<'_>,
    review: Option<&Review>,
    expected: Option<first_value::Refusal>,
) -> CaseResult<Option<FirstValue>> {
    let result = first_value::record(criterion, basis, review);
    let matched = result.as_ref().err() == expected.as_ref();
    case.note(
        Product::Suite,
        "first_value_decision",
        "first value only from a named and dated client review of the produced files",
        json!({
            "basis": basis.label(),
            "review": review.map(|_| "made up for this test"),
            "refusal": result.as_ref().err(),
            "recorded": result.as_ref().ok(),
            "first_value": if result.is_ok() { "recorded" } else { "pending" },
        }),
        matched,
    );
    case.check(
        Product::Suite,
        "first_value_assertion",
        "expected decision on first value",
        matched,
    )?;
    Ok(result.ok())
}

/// Make the report of the stand-in repository, after the approvals of IT-005.
#[implements("IT-007-SC-01")]
fn produce_after_approvals(case: &mut Case<'_>, tools: &Tools) -> CaseResult<Files> {
    let account = Account::load(case, tools)?;
    let mut gate = Gate::new();
    attempt(case, &mut gate, tools, 1, Some(Denial::UnconfirmedScope))?;
    gate.support_environment();
    for (kind, day) in [(Kind::Scope, 2), (Kind::Environment, 3), (Kind::Access, 5)] {
        receipt(case, &mut gate, account.prerequisite(kind, 1)?, day, true)?;
    }
    gate.attempt(5, |_| produce(case, tools, Repository::StandIn))
        .map_err(|_| failure("access_decision", "approval_missing"))?
}

/// Change the body of the stand-in test in a later copy and trace that copy. The
/// report is the one already made, so only what was traced differs. The copy is
/// removed again; the stand-in itself is not queried a second time.
#[implements("IT-007-SC-02")]
fn produce_later(case: &mut Case<'_>, tools: &Tools, made: &Files) -> CaseResult<Files> {
    const STEP: &str = "later_trace";
    let io = |_| failure(STEP, "fixture_io");
    let body = STAND_IN_SRC.replace(
        "fn stand_in_link() {}",
        "fn stand_in_link() { assert_eq!(1, 2); }",
    );
    case.check(
        Product::Suite,
        "later_body",
        "the body of the test changed",
        body != STAND_IN_SRC,
    )?;
    for (path, content) in [
        ("later/manifest.yaml", MANIFEST),
        ("later/spec/FR-001.md", REQUIREMENT),
        ("later/src/check.rs", body.as_str()),
    ] {
        quoin_test_support::write_file(&case.repo(path), content.as_bytes()).map_err(io)?;
    }
    let traced = query(case, &tools.quire, "later", "stand_in_link", STEP)?;
    fs::remove_dir_all(case.repo("later")).map_err(io)?;
    Ok(Files {
        trace_sha256: traced.output_sha256,
        report_sha256: made.report_sha256.clone(),
        source_sha256: traced.source_sha256,
    })
}

/// Refuse every attempt that is no first value, then record the reviewed one.
#[implements("IT-007-SC-01", "IT-007-SC-02", "IT-007-SC-03")]
fn establish(case: &mut Case<'_>, tools: &Tools, pilot: &Pilot) -> CaseResult<FirstValue> {
    use first_value::Refusal;
    type Change = fn(&mut Review);
    let criterion = pilot.criterion.as_str();

    let basis = Basis::Installation;
    let unrelated = Files {
        trace_sha256: sha256(b"another trace"),
        report_sha256: sha256(b"another report"),
        source_sha256: sha256(b"another source"),
    };
    let review = pilot.review(&unrelated);
    let refusal = Some(Refusal::InstallationOnly);
    try_first_value(case, criterion, basis, None, refusal)?;
    try_first_value(case, criterion, basis, Some(&review), refusal)?;

    let sample = produce(case, tools, Repository::Sample)?;
    let sample_review = pilot.review(&sample);
    let basis = Basis::Report {
        repository: Repository::Sample,
        files: &sample,
    };
    let refusal = Some(Refusal::OwnSample);
    try_first_value(case, criterion, basis, None, refusal)?;
    try_first_value(case, criterion, basis, Some(&sample_review), refusal)?;

    let made = produce_after_approvals(case, tools)?;
    let basis = Basis::Report {
        repository: Repository::StandIn,
        files: &made,
    };
    try_first_value(case, criterion, basis, None, Some(Refusal::NoClientReview))?;
    case.check(
        Product::Suite,
        "sample_differs",
        "the trace output of our sample is another file than that of the stand-in",
        sample.trace_sha256 != made.trace_sha256,
    )?;
    let refusal = Some(Refusal::OtherReport);
    try_first_value(case, criterion, basis, Some(&sample_review), refusal)?;
    let incomplete: [(Change, Refusal); 7] = [
        (|it| it.reviewer.clear(), Refusal::ReviewerNotNamed),
        (|it| it.date.clear(), Refusal::ReviewNotDated),
        (
            |it| "Day 7".clone_into(&mut it.date),
            Refusal::ReviewNotDated,
        ),
        (|it| it.criterion.clear(), Refusal::CriterionNotNamed),
        (|it| it.criterion.push('2'), Refusal::OtherCriterion),
        (
            |it| it.files.report_sha256 = sha256(b"another report"),
            Refusal::OtherReport,
        ),
        (|it| it.accepts = false, Refusal::RejectedByReviewer),
    ];
    for (change, refusal) in incomplete {
        let mut review = pilot.review(&made);
        change(&mut review);
        try_first_value(case, criterion, basis, Some(&review), Some(refusal))?;
    }
    let later = produce_later(case, tools, &made)?;
    let later = Basis::Report {
        repository: Repository::StandIn,
        files: &later,
    };
    let earlier = pilot.review(&made);
    let refusal = Some(Refusal::OtherReport);
    try_first_value(case, criterion, later, Some(&earlier), refusal)?;
    try_first_value(case, criterion, basis, Some(&earlier), None)?
        .ok_or_else(|| failure("first_value_decision", "assertion_failed"))
}

/// The case `REG11-FIRST-VALUE-01`.
#[implements("IT-007-SC-01", "IT-007-SC-02", "IT-007-SC-03")]
pub(in crate::customer_journey) fn first_value(
    case: &mut Case<'_>,
    tools: &Tools,
) -> CaseResult<()> {
    let pilot = Pilot::load(case)?;
    establish(case, tools, &pilot).map(drop)
}

/// Take one step of an evaluation and check the answer. A refused step must leave the
/// evaluation as it was.
#[implements("IT-007-SC-04", "IT-007-SC-05", "IT-007-SC-06")]
fn step(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    (name, input): (&'static str, Value),
    take: impl FnOnce(&mut Evaluation) -> Result<(), Refusal>,
    expected: Option<Refusal>,
) -> CaseResult<()> {
    let before = evaluation.clone();
    let refusal = take(evaluation).err();
    let matched = refusal == expected && (refusal.is_none() || *evaluation == before);
    case.note(
        Product::Suite,
        name,
        "a complete step is recorded, and a refused one changes nothing",
        json!({
            "input": input,
            "refusal": refusal,
            "phase": evaluation.phase(),
            "first_value": if evaluation.first_value().is_some() { "recorded" } else { "pending" },
        }),
        matched,
    );
    case.check(
        Product::Suite,
        "evaluation_assertion",
        "expected answer to the step",
        matched,
    )
}

fn decide(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    entry: &Entry,
    expected: Option<Refusal>,
) -> CaseResult<()> {
    let input = ("evaluation_decision", json!(entry));
    step(case, evaluation, input, |it| it.decide(entry), expected)
}

fn cancel(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    cancellation: &Cancellation,
    expected: Option<Refusal>,
) -> CaseResult<()> {
    let input = ("evaluation_cancellation", json!(cancellation));
    let take = |it: &mut Evaluation| it.cancel(cancellation);
    step(case, evaluation, input, take, expected)
}

fn hand_over(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    person: &str,
    expected: Option<Refusal>,
) -> CaseResult<()> {
    let input = ("evaluation_handoff", json!({"accepted_by": person}));
    step(case, evaluation, input, |it| it.hand_over(person), expected)
}

fn record(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    value: &FirstValue,
    expected: Option<Refusal>,
) -> CaseResult<()> {
    let input = ("evaluation_first_value", json!(value));
    let take = |it: &mut Evaluation| it.record_first_value(value.clone());
    step(case, evaluation, input, take, expected)
}

/// An evaluation that has first value.
fn started(case: &mut Case<'_>, pilot: &Pilot, value: &FirstValue) -> CaseResult<Evaluation> {
    let mut evaluation = Evaluation::new(&pilot.criterion, &pilot.planned_end);
    record(case, &mut evaluation, value, None)?;
    Ok(evaluation)
}

/// Make every decision, each time after the entries that lack one thing.
#[implements("IT-007-SC-04")]
fn decisions(case: &mut Case<'_>, pilot: &Pilot, value: &FirstValue) -> CaseResult<()> {
    type Change = fn(&mut Entry);
    let every: [(Change, Refusal); 4] = [
        (|it| it.date.clear(), Refusal::NotDated),
        (|it| it.criterion.clear(), Refusal::CriterionNotNamed),
        (|it| it.reviewer.clear(), Refusal::ReviewerNotNamed),
        (|it| it.support_owner.clear(), Refusal::SupportOwnerNotNamed),
    ];
    let reason: (Change, Refusal) = (|it| it.reason.clear(), Refusal::ReasonMissing);
    let until: Change = |it| it.until.clear();
    let accepted = pilot.decision(Decision::Accepted)?;
    for decision in Decision::ALL {
        let entry = pilot.decision(decision)?;
        let mut evaluation = started(case, pilot, value)?;
        let mut incomplete = every.to_vec();
        if decision != Decision::Accepted {
            incomplete.push(reason);
        }
        match decision {
            Decision::Blocked => incomplete.push((until, Refusal::NextCheckMissing)),
            Decision::Extended => incomplete.push((until, Refusal::EndNotLater)),
            Decision::Accepted | Decision::Rejected | Decision::Closed => {}
        }
        for (change, refusal) in incomplete {
            let mut lacking = entry.clone();
            change(&mut lacking);
            decide(case, &mut evaluation, &lacking, Some(refusal))?;
        }
        decide(case, &mut evaluation, entry, None)?;
        let is_end = matches!(decision, Decision::Rejected | Decision::Closed);
        let next = is_end.then_some(Refusal::EvaluationEnded);
        decide(case, &mut evaluation, accepted, next)?;
    }
    let mut pending = Evaluation::new(&pilot.criterion, &pilot.planned_end);
    let refusal = Some(Refusal::FirstValuePending);
    decide(case, &mut pending, accepted, refusal)
}

/// Hand over an accepted evaluation to its support owner.
#[implements("IT-007-SC-05")]
fn handoff(case: &mut Case<'_>, pilot: &Pilot, value: &FirstValue) -> CaseResult<Evaluation> {
    let accepted = pilot.decision(Decision::Accepted)?;
    let owner = accepted.support_owner.as_str();
    let mut evaluation = started(case, pilot, value)?;
    let refusal = Some(Refusal::NoAcceptedDecision);
    hand_over(case, &mut evaluation, owner, refusal)?;
    decide(case, &mut evaluation, accepted, None)?;
    let refusal = Some(Refusal::HandoffNotAccepted);
    hand_over(case, &mut evaluation, "", refusal)?;
    let refusal = Some(Refusal::NotTheSupportOwner);
    hand_over(case, &mut evaluation, &accepted.reviewer, refusal)?;
    hand_over(case, &mut evaluation, owner, None)?;
    Ok(evaluation)
}

/// Cancel one evaluation before first value and one after an accepted pilot.
#[implements("IT-007-SC-06")]
fn cancellations(
    case: &mut Case<'_>,
    pilot: &Pilot,
    value: &FirstValue,
) -> CaseResult<[Evaluation; 2]> {
    type Change = fn(&mut Cancellation);
    let missing: [(Change, Refusal); 3] = [
        (|it| it.date.clear(), Refusal::NotDated),
        (|it| it.person.clear(), Refusal::PersonNotNamed),
        (|it| it.reason.clear(), Refusal::ReasonMissing),
    ];
    let accepted = pilot.decision(Decision::Accepted)?;
    let mut early = Evaluation::new(&pilot.criterion, &pilot.planned_end);
    let mut late = started(case, pilot, value)?;
    decide(case, &mut late, accepted, None)?;
    for (evaluation, cancellation) in [
        (&mut early, &pilot.cancellation_before_first_value),
        (&mut late, &pilot.cancellation_after_pilot),
    ] {
        for (change, refusal) in missing {
            let mut lacking = cancellation.clone();
            change(&mut lacking);
            cancel(case, evaluation, &lacking, Some(refusal))?;
        }
        cancel(case, evaluation, cancellation, None)?;
        let ended = Some(Refusal::EvaluationEnded);
        record(case, evaluation, value, ended)?;
        decide(case, evaluation, accepted, ended)?;
        hand_over(case, evaluation, &accepted.support_owner, ended)?;
    }
    case.check(
        Product::Suite,
        "cancelled_first_value",
        "first value stays pending before the pilot and recorded after it",
        early.first_value().is_none() && late.first_value() == Some(value),
    )?;
    Ok([early, late])
}

/// Try to close an evaluation and check the answer. Whether the stand-in copy still
/// exists is looked up, not taken from the closeout.
#[implements("IT-007-SC-07")]
fn try_close(
    case: &mut Case<'_>,
    evaluation: &mut Evaluation,
    closeout: &Closeout,
    expected: &[Unresolved],
) -> CaseResult<()> {
    let before = evaluation.clone();
    let has_copy = case.repo(journey(Repository::StandIn).directory).exists();
    let unresolved = evaluation.close(closeout, has_copy).err();
    let unresolved = unresolved.unwrap_or_default();
    let matched = unresolved == expected && (unresolved.is_empty() || *evaluation == before);
    case.note(
        Product::Suite,
        "evaluation_closeout",
        "closed only when access, retention and every open item are resolved",
        json!({
            "closeout": closeout,
            "stand_in_copy_exists": has_copy,
            "unresolved": unresolved,
            "phase": evaluation.phase(),
        }),
        matched,
    );
    case.check(
        Product::Suite,
        "closeout_assertion",
        "expected answer to the closeout",
        matched,
    )
}

/// Refuse to close while something is unresolved, then resolve it and close.
#[implements("IT-007-SC-07")]
fn closeouts(
    case: &mut Case<'_>,
    pilot: &Pilot,
    value: &FirstValue,
    ended: impl IntoIterator<Item = Evaluation>,
) -> CaseResult<()> {
    let settled = &pilot.closeout;
    let mut running = started(case, pilot, value)?;
    let not_ended = [Unresolved::EvaluationNotEnded];
    try_close(case, &mut running, settled, &not_ended)?;

    let mut ended: Vec<_> = ended.into_iter().collect();
    for evaluation in &mut ended {
        let mut all = settled.clone();
        all.access = Settlement::Open;
        all.retention = Settlement::Open;
        let mut names = vec![
            Unresolved::AccessUnresolved,
            Unresolved::RetentionUnresolved,
        ];
        for item in &mut all.items {
            item.is_resolved = false;
            names.push(Unresolved::ItemUnresolved(item.name.clone()));
        }
        try_close(case, evaluation, &all, &names)?;

        let mut unexplained = settled.clone();
        unexplained.retention = Settlement::NotApplicable {
            reason: String::new(),
        };
        let names = [Unresolved::ResidualAccess, Unresolved::RetentionUnresolved];
        try_close(case, evaluation, &unexplained, &names)?;
        try_close(case, evaluation, settled, &[Unresolved::ResidualAccess])?;
    }

    fs::remove_dir_all(case.repo(journey(Repository::StandIn).directory))
        .map_err(|_| failure("remove_stand_in", "fixture_io"))?;
    for evaluation in &mut ended {
        try_close(case, evaluation, settled, &[])?;
        try_close(case, evaluation, settled, &[Unresolved::AlreadyClosed])?;
        let accepted = pilot.decision(Decision::Accepted)?;
        let refusal = Some(Refusal::EvaluationEnded);
        decide(case, evaluation, accepted, refusal)?;
        case.check(
            Product::Suite,
            "evaluation_closed",
            "nothing changes after closeout",
            evaluation.phase() == Phase::Closed,
        )?;
        case.note(
            Product::Suite,
            "evaluation_record",
            "the closed evaluation, with made-up people",
            json!(evaluation),
            true,
        );
    }
    Ok(())
}

/// The case `REG11-CLOSEOUT-01`.
#[implements("IT-007-SC-04", "IT-007-SC-05", "IT-007-SC-06", "IT-007-SC-07")]
pub(in crate::customer_journey) fn close_out(case: &mut Case<'_>, tools: &Tools) -> CaseResult<()> {
    let pilot = Pilot::load(case)?;
    let value = establish(case, tools, &pilot)?;
    decisions(case, &pilot, &value)?;
    let handed_over = handoff(case, &pilot, &value)?;
    let cancelled = cancellations(case, &pilot, &value)?;
    let ended = std::iter::once(handed_over).chain(cancelled);
    closeouts(case, &pilot, &value, ended)
}

#[cfg(test)]
pub(in crate::customer_journey) mod tests;
