// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Sales handoff and prerequisite rehearsal over the synthetic IT-005 account.

mod account;
mod gate;

use super::{Case, CaseResult, Failure, Outcome, Product, Tool, Tools, sha256};
use account::{Account, Kind};
use gate::{Denial, Gate, Phase};
use ix_trace_rs::implements;
use serde_json::{Value, json};

pub(super) mod pilot;

pub(super) const CUSTOMER: &str = "SyntheticOnboarding-REDACT-001";
const ACCOUNT: &str = include_str!("../../fixtures/customer-journey/onboarding-v1/account.json");
const MANIFEST: &str = include_str!("../../fixtures/customer-journey/onboarding-v1/manifest.yaml");
const REQUIREMENT: &str = include_str!("../../fixtures/customer-journey/onboarding-v1/FR-001.md");
// Keep the source assets as text until Case::setup writes the isolated
// repositories. The synthetic criterion shares an ID with a product
// requirement, so source discovery at the product root must never see it.
const SAMPLE_SRC: &str =
    include_str!("../../fixtures/customer-journey/onboarding-v1/sample.rs.txt");
const STAND_IN_SRC: &str =
    include_str!("../../fixtures/customer-journey/onboarding-v1/stand_in.rs.txt");
pub(super) const FIXTURE: &[(&str, &str)] = &[
    ("account.json", ACCOUNT),
    ("sample/manifest.yaml", MANIFEST),
    ("sample/spec/FR-001.md", REQUIREMENT),
    ("sample/src/check.rs", SAMPLE_SRC),
    ("stand-in/manifest.yaml", MANIFEST),
    ("stand-in/spec/FR-001.md", REQUIREMENT),
    ("stand-in/src/check.rs", STAND_IN_SRC),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repository {
    Sample,
    StandIn,
}

impl Repository {
    const fn details(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Sample => ("sample", "sample_link", "sample_trace"),
            Self::StandIn => ("stand-in", "stand_in_link", "stand_in_trace"),
        }
    }
}

/// What one trace query returned and what it read, each as a SHA-256.
struct Traced {
    output_sha256: String,
    source_sha256: String,
}

/// Whether `verifies` is the one link of the fixture. A Quire that names the digest of
/// the file it read must name `source_sha256`; a Quire that names none is accepted.
fn is_fixture_claim(verifies: Option<&Value>, symbol: &str, source_sha256: &str) -> bool {
    let Some([claim]) = verifies.and_then(Value::as_array).map(Vec::as_slice) else {
        return false;
    };
    let mut claim = claim.clone();
    let digest = claim.as_object_mut().and_then(|it| it.remove("sha256"));
    digest.is_none_or(|it| it == source_sha256)
        && claim
            == json!({"trace_id":"FR-001-AC-1", "symbol":symbol, "path":"src/check.rs", "line":6, "form":"rust-trace-attribute", "language":"rust", "confidence":"structural"})
}

/// Query the trace link of one repository.
#[implements("IT-005-SC-02", "IT-005-SC-03", "IT-007-SC-01")]
fn trace(case: &mut Case<'_>, tool: &Tool, repo: Repository) -> CaseResult<Traced> {
    let (directory, symbol, step) = repo.details();
    let traced = query(case, tool, directory, symbol, step)?;
    case.note(Product::Quire, "trace_result", "synthetic trace link and result label", json!({
        "repository": directory, "criterion": "FR-001-AC-1", "symbol": symbol,
        "label": match repo { Repository::Sample => "sample", Repository::StandIn => "synthetic stand-in" },
        "first_value": "pending"
    }), true);
    Ok(traced)
}

fn query(
    case: &mut Case<'_>,
    tool: &Tool,
    directory: &str,
    symbol: &str,
    step: &'static str,
) -> CaseResult<Traced> {
    let source = std::fs::read(case.repo(&format!("{directory}/src/check.rs")))
        .map_err(|_| Failure::new(Outcome::Failed, Product::Suite, step, "fixture_io"))?;
    let source_sha256 = sha256(&source);
    let output = case.execute(
        tool,
        Product::Quire,
        step,
        &[
            "trace",
            "--scope",
            directory,
            "--module",
            directory,
            "--id",
            "FR-001-AC-1",
            "--json",
        ],
        0,
    )?;
    let report = Case::json_output(&output, Product::Quire, step)?;
    let matched = report.get("resolved") == Some(&json!(true))
        && is_fixture_claim(report.pointer("/claims/verifies"), symbol, &source_sha256)
        && report.pointer("/claims/implements") == Some(&json!([]));
    case.check(
        Product::Quire,
        "trace_link",
        "one exact structural test link in the selected fixture",
        matched,
    )?;
    Ok(Traced {
        output_sha256: sha256(&output.stdout),
        source_sha256,
    })
}

#[implements("IT-005-SC-02", "IT-005-SC-03")]
fn receipt<'a>(
    case: &mut Case<'_>,
    gate: &mut Gate<'a>,
    record: &'a account::Prerequisite,
    day: u8,
    expected: bool,
) -> CaseResult<()> {
    // Entire receipt evidence is validated at fixture load; this observation
    // records whether its route and revision authorized a transition today.
    let accepted = gate.receive(record, day);
    case.note(Product::Suite, "receipt_decision", "receipt accepted only for current supported scope on or after its receipt date", json!({
        "day": day, "prerequisite": record.kind, "revision": record.revision, "accepted": accepted
    }), accepted == expected);
    case.check(
        Product::Suite,
        "receipt_assertion",
        "expected receipt decision",
        accepted == expected,
    )
}

#[implements("IT-005-SC-02", "IT-005-SC-03", "IT-005-SC-04")]
fn attempt(
    case: &mut Case<'_>,
    gate: &mut Gate<'_>,
    tools: &Tools,
    day: u8,
    expected: Option<Denial>,
) -> CaseResult<()> {
    let before = gate.admitted_queries;
    // The stand-in command is inside the gate callback. An unexpected permit
    // executes a synthetic query and fails the assertion below.
    let result = gate.attempt(day, |phase| {
        case.check(
            Product::Suite,
            "ready_before_query",
            "current approvals verified before query",
            phase == Phase::Ready,
        )?;
        trace(case, &tools.quire, Repository::StandIn)
    });
    let denial = match result {
        Ok(query) => {
            query?;
            None
        }
        Err(reason) => Some(reason),
    };
    let expected_phase = match expected {
        None => Phase::Ready,
        Some(Denial::Withdrawn) => Phase::Closed,
        Some(_) => Phase::Blocked,
    };
    let matched = denial == expected
        && gate.phase == expected_phase
        && gate.admitted_queries == before + usize::from(expected.is_none());
    case.note(
        Product::Suite,
        "access_decision",
        "query admitted only through Ready after all current approvals",
        json!({
            "day":day, "scope_revision":gate.revision, "phase":gate.phase, "denial":denial,
            "stand_in_queries":gate.admitted_queries
        }),
        matched,
    );
    case.check(
        Product::Suite,
        "access_assertion",
        "expected admission and query count",
        matched,
    )
}

#[implements("IT-005-SC-01", "IT-005-SC-02")]
fn initial_intake<'a>(
    case: &mut Case<'_>,
    tools: &Tools,
    account: &'a Account,
    gate: &mut Gate<'a>,
) -> CaseResult<()> {
    attempt(case, gate, tools, 1, Some(Denial::UnconfirmedScope))?;
    receipt(case, gate, account.prerequisite(Kind::Scope, 1)?, 2, true)?;
    case.note(
        Product::Suite,
        "environment",
        "trace workflow supported for Rust; proposed C++ source unsupported",
        json!({"day":2,"language":"C++", "supported":false}),
        true,
    );
    receipt(
        case,
        gate,
        account.prerequisite(Kind::Environment, 1)?,
        2,
        false,
    )?;
    attempt(case, gate, tools, 2, Some(Denial::UnsupportedEnvironment))?;
    gate.support_environment();
    case.note(
        Product::Suite,
        "environment",
        "corrected environment with probes of the stated versions",
        json!({"day":3,"language":"Rust", "platform":"Linux", "supported":true}),
        true,
    );
    receipt(
        case,
        gate,
        account.prerequisite(Kind::Environment, 1)?,
        3,
        true,
    )?;
    receipt(case, gate, account.prerequisite(Kind::Access, 1)?, 3, false)?;
    attempt(case, gate, tools, 3, Some(Denial::DelayedAccessApproval))?;
    attempt(case, gate, tools, 4, Some(Denial::DelayedAccessApproval))?;
    trace(case, &tools.quire, Repository::Sample)?;
    case.check(
        Product::Suite,
        "sample_guardrail",
        "sample while blocked, no stand-in query and first value pending",
        gate.admitted_queries == 0 && gate.phase == Phase::Blocked,
    )
}

#[implements("IT-005-SC-03")]
fn resume_and_change<'a>(
    case: &mut Case<'_>,
    tools: &Tools,
    account: &'a Account,
    gate: &mut Gate<'a>,
) -> CaseResult<()> {
    receipt(case, gate, account.prerequisite(Kind::Access, 1)?, 5, true)?;
    attempt(case, gate, tools, 5, None)?;
    gate.change_scope();
    case.note(Product::Suite, "scope_change", "new input revision requires new approval", json!({"day":6,"old_scope_revision":1,"scope_revision":gate.revision,"old_input_revision":"fixture-r1","input_revision":"fixture-r2","phase":gate.phase}), gate.phase == Phase::Intake);
    case.check(
        Product::Suite,
        "return_to_intake",
        "changed scope enters Intake",
        gate.phase == Phase::Intake,
    )?;
    for kind in Kind::ALL {
        receipt(case, gate, account.prerequisite(kind, 1)?, 6, false)?;
    }
    attempt(case, gate, tools, 6, Some(Denial::ChangedScope))?;
    receipt(case, gate, account.prerequisite(Kind::Scope, 2)?, 6, true)?;
    receipt(
        case,
        gate,
        account.prerequisite(Kind::Environment, 2)?,
        6,
        true,
    )?;
    receipt(case, gate, account.prerequisite(Kind::Access, 2)?, 6, false)?;
    attempt(case, gate, tools, 6, Some(Denial::ChangedScope))
}

#[implements("IT-005-SC-04")]
fn close<'a>(
    case: &mut Case<'_>,
    gate: &mut Gate<'a>,
    tools: &Tools,
    account: &'a Account,
) -> CaseResult<()> {
    gate.withdraw();
    // The current scope's approved receipt is refused after withdrawal.
    receipt(case, gate, account.prerequisite(Kind::Scope, 2)?, 7, false)?;
    attempt(case, gate, tools, 7, Some(Denial::Withdrawn))?;
    case.check(
        Product::Suite,
        "withdrawal_guardrail",
        "closed case has exactly one prior approved query",
        gate.admitted_queries == 1 && gate.phase == Phase::Closed,
    )?;
    let tally = json!(gate.tally());
    let expected = json!({"unconfirmed_scope":1,"unsupported_environment":1,"delayed_access_approval":2,"changed_scope":1});
    case.check(
        Product::Suite,
        "blocked_days",
        "five blocked days by reason",
        tally == expected,
    )?;
    for (reason, label) in [
        (Denial::UnconfirmedScope, "unconfirmed_scope"),
        (Denial::UnsupportedEnvironment, "unsupported_environment"),
        (Denial::DelayedAccessApproval, "delayed_access_approval"),
        (Denial::ChangedScope, "changed_scope"),
    ] {
        if gate
            .blocked_days
            .values()
            .any(|observed| *observed == reason)
        {
            case.observed_gaps.push(label);
        }
    }
    case.note(Product::Suite, "day_7_decision", "close withdrawn evaluation, no client value or handoff", json!({
        "kickoff":"2026-12-01", "day_7":"2026-12-07", "decision":"close_withdrawn", "phase":gate.phase,
        "blocked_days":tally, "blocked_day_reasons":gate.blocked_days,
        "next_owner":"Delivery", "next_date":"2026-12-07", "first_value":"pending", "handoff":"not_completed",
        "access":"withdrawn", "retention":"synthetic case artifacts removed at case cleanup", "client_data":"none"
    }), true);
    Ok(())
}

#[cfg(test)]
pub(super) mod tests;

#[implements(
    "IT-005-SC-01",
    "IT-005-SC-02",
    "IT-005-SC-03",
    "IT-005-SC-04",
    "IT-005-SC-05"
)]
pub(super) fn rehearse(case: &mut Case<'_>, tools: &Tools) -> CaseResult<()> {
    let account = Account::load(case, tools)?;
    let mut gate = Gate::new();
    initial_intake(case, tools, &account, &mut gate)?;
    resume_and_change(case, tools, &account, &mut gate)?;
    close(case, &mut gate, tools, &account)
}
