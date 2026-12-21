// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Approval state and the sole query admission boundary for IT-005.

use super::account::{Kind, Prerequisite};
use ix_trace_rs::implements;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Intake,
    Blocked,
    Ready,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Denial {
    UnconfirmedScope,
    UnsupportedEnvironment,
    DelayedAccessApproval,
    ChangedScope,
    Withdrawn,
}

pub(super) struct Gate<'a> {
    pub(super) revision: u8,
    pub(super) phase: Phase,
    supported_environment: bool,
    approvals: Vec<&'a Prerequisite>,
    pub(super) blocked_days: BTreeMap<u8, Denial>,
    pub(super) admitted_queries: usize,
}

impl<'a> Gate<'a> {
    pub(super) fn new() -> Self {
        Self {
            revision: 1,
            phase: Phase::Intake,
            supported_environment: false,
            approvals: Vec::new(),
            blocked_days: BTreeMap::new(),
            admitted_queries: 0,
        }
    }

    #[implements("IT-005-SC-02")]
    pub(super) fn support_environment(&mut self) {
        self.supported_environment = true;
    }

    #[implements("IT-005-SC-02", "IT-005-SC-03")]
    pub(super) fn receive(&mut self, prerequisite: &'a Prerequisite, day: u8) -> bool {
        if self.phase == Phase::Closed
            || !prerequisite.received(self.revision, day)
            || (prerequisite.kind == Kind::Environment && !self.supported_environment)
        {
            return false;
        }
        self.approvals
            .retain(|approval| approval.kind != prerequisite.kind);
        self.approvals.push(prerequisite);
        true
    }

    #[implements("IT-005-SC-02", "IT-005-SC-03")]
    fn has(&self, kind: Kind, day: u8) -> bool {
        self.approvals
            .iter()
            .any(|item| item.kind == kind && item.received(self.revision, day))
    }

    #[implements("IT-005-SC-02", "IT-005-SC-03", "IT-005-SC-04")]
    fn denial(&self, day: u8) -> Option<Denial> {
        if self.phase == Phase::Closed {
            Some(Denial::Withdrawn)
        } else if self.revision > 1 && Kind::ALL.iter().any(|kind| !self.has(*kind, day)) {
            Some(Denial::ChangedScope)
        } else if !self.has(Kind::Scope, day) {
            Some(Denial::UnconfirmedScope)
        } else if !self.supported_environment || !self.has(Kind::Environment, day) {
            Some(Denial::UnsupportedEnvironment)
        } else if !self.has(Kind::Access, day) {
            Some(Denial::DelayedAccessApproval)
        } else {
            None
        }
    }

    /// Enter Ready before invoking the sole client stand-in query callback.
    /// No callback is invoked for a denied attempt.
    #[implements("IT-005-SC-02", "IT-005-SC-03", "IT-005-SC-04")]
    pub(super) fn attempt<T>(
        &mut self,
        day: u8,
        query: impl FnOnce(Phase) -> T,
    ) -> Result<T, Denial> {
        if let Some(denial) = self.denial(day) {
            if self.phase != Phase::Closed {
                self.phase = Phase::Blocked;
                self.blocked_days.entry(day).or_insert(denial);
            }
            return Err(denial);
        }
        self.phase = Phase::Ready;
        self.admitted_queries += 1;
        Ok(query(self.phase))
    }

    #[implements("IT-005-SC-03")]
    pub(super) fn change_scope(&mut self) {
        self.revision = 2;
        self.approvals.clear();
        self.phase = Phase::Intake;
    }

    #[implements("IT-005-SC-04")]
    pub(super) fn withdraw(&mut self) {
        self.approvals.clear();
        self.phase = Phase::Closed;
    }

    #[implements("IT-005-SC-04")]
    pub(super) fn tally(&self) -> BTreeMap<Denial, usize> {
        let mut counts = BTreeMap::new();
        for reason in self.blocked_days.values() {
            *counts.entry(*reason).or_insert(0) += 1;
        }
        counts
    }
}
