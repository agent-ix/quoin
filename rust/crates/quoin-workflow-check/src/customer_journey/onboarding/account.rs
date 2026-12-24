// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Versioned synthetic account and approval receipts for IT-005.

use super::super::{Case, CaseResult, Failure, Outcome, Product, Tools};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;

use super::CUSTOMER;

/// What an environment receipt approves: the products of the stack file. The report
/// puts their versions in its place.
pub(super) const STATED_STACK: &str = "the stated acceptance stack";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Account {
    customer_identifier: String,
    unconfirmed_promise: String,
    kickoff: String,
    day_7: String,
    day_30: String,
    plan: Value,
    pub(super) prerequisites: Vec<Prerequisite>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Scope,
    Environment,
    Access,
}

impl Kind {
    pub(super) const ALL: [Self; 3] = [Self::Scope, Self::Environment, Self::Access];

    const fn index(self) -> usize {
        match self {
            Self::Scope => 0,
            Self::Environment => 1,
            Self::Access => 2,
        }
    }

    fn details(self, revision: u8) -> (&'static str, String, &'static str, &'static str, String) {
        match self {
            Self::Scope => (
                "approved kickoff plan",
                format!("scope-v{revision}"),
                "Delivery",
                "scope approver",
                format!("SCOPE-R{revision}"),
            ),
            Self::Environment => (
                "Linux Rust local trace",
                STATED_STACK.to_owned(),
                "Engineering",
                "Engineering and client role",
                format!("ENV-R{revision}"),
            ),
            Self::Access => (
                "read-only synthetic local copy",
                format!("scope-v{revision}"),
                "client role",
                "client role and Delivery",
                format!("ACCESS-R{revision}"),
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Prerequisite {
    pub(super) kind: Kind,
    pub(super) revision: u8,
    route: String,
    version: String,
    owner: String,
    due_day: u8,
    receipt: Option<Receipt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: String,
    day: u8,
    approver: String,
}

fn date(day: u8) -> String {
    format!("2026-12-{day:02}")
}

impl Prerequisite {
    #[implements("IT-005-SC-03")]
    fn valid_record(&self) -> bool {
        let (route, version, owner, approver, id) = self.kind.details(self.revision);
        self.route == route
            && self.version == version
            && self.owner == owner
            && (1..=7).contains(&self.due_day)
            && self.receipt.as_ref().is_none_or(|receipt| {
                receipt.id == id && receipt.approver == approver && (1..=7).contains(&receipt.day)
            })
    }

    #[implements("IT-005-SC-02", "IT-005-SC-03")]
    pub(super) fn received(&self, revision: u8, day: u8) -> bool {
        self.revision == revision
            && self.valid_record()
            && self
                .receipt
                .as_ref()
                .is_some_and(|receipt| receipt.day <= day)
    }

    #[implements("IT-005-SC-03")]
    fn evidence(&self, stack: &str) -> Value {
        let version = match self.kind {
            Kind::Environment => stack,
            Kind::Scope | Kind::Access => &self.version,
        };
        json!({
            "prerequisite": self.kind,
            "scope_revision": self.revision,
            "approved_route": self.route,
            "version": version,
            "owner": self.owner,
            "due_date": date(self.due_day),
            "receipt": self.receipt.as_ref().map(|receipt| json!({"id": receipt.id, "date": date(receipt.day), "approver": receipt.approver})),
        })
    }
}

fn expected_plan() -> Value {
    json!({
        "profile": "agentic software engineering",
        "decision": "can the reviewer locate the test link for the agreed change?",
        "repository": "synthetic non-production repository",
        "input_revision": "fixture-r1",
        "check": "quire trace",
        "criterion": "FR-001-AC-1",
        "baseline": "reviewer has no trace report",
        "exclusions": ["production rollout", "write or admin access", "certification", "CI installation"],
        "stop_authority": "client role",
        "access_approver": "client role",
        "acceptance_reviewer": "client role"
    })
}

impl Account {
    #[implements("IT-005-SC-01", "IT-005-SC-03")]
    pub(super) fn load(case: &mut Case<'_>, tools: &Tools) -> CaseResult<Self> {
        let invalid = || {
            Failure::new(
                Outcome::Failed,
                Product::Suite,
                "account_fixture",
                "invalid_fixture",
            )
        };
        let bytes = fs::read(case.repo("account.json")).map_err(|_| invalid())?;
        let account: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        case.check(
            Product::Suite,
            "handoff_scope",
            "complete synthetic handoff, unresolved promise and dates",
            account.customer_identifier == CUSTOMER
                && account.plan == expected_plan()
                && account.unconfirmed_promise == "production rollout on an unsupported stack"
                && account.kickoff == date(1)
                && account.day_7 == date(7)
                && account.day_30 == date(30),
        )?;
        case.note(Product::Suite, "handoff_record", "narrow scope and unconfirmed promise excluded", json!({
            "delivery_owner": "Delivery", "technical_lead": "Engineering", "scope_approver": "scope approver",
            "plan": account.plan, "promise": account.unconfirmed_promise, "promise_status": "question_excluded",
            "kickoff": account.kickoff, "day_7": account.day_7, "day_30": account.day_30
        }), true);
        case.check(
            Product::Suite,
            "prerequisite_records",
            "one validated record for each prerequisite and revision",
            account.prerequisites.len() == 6
                && account
                    .prerequisites
                    .iter()
                    .enumerate()
                    .all(|(index, item)| {
                        item.valid_record()
                            && ((usize::from(item.revision) == 1 && index == item.kind.index())
                                || (item.revision == 2 && index == item.kind.index() + 3))
                    }),
        )?;
        let stack = format!("{}; quoin {}", tools.quire.version, tools.quoin.version);
        case.note(
            Product::Suite,
            "prerequisite_plan",
            "validated routes, versions, owners, dates and receipts",
            json!(
                account
                    .prerequisites
                    .iter()
                    .map(|record| record.evidence(&stack))
                    .collect::<Vec<_>>()
            ),
            true,
        );
        Ok(account)
    }

    pub(super) fn prerequisite(&self, kind: Kind, revision: u8) -> CaseResult<&Prerequisite> {
        self.prerequisites
            .iter()
            .find(|item| item.kind == kind && item.revision == revision)
            .ok_or_else(|| {
                Failure::new(
                    Outcome::Failed,
                    Product::Suite,
                    "prerequisite_records",
                    "missing_fixture_record",
                )
            })
    }
}
