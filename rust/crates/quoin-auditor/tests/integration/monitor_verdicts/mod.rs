// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The verdicts of monitoring sessions (FR-280, FR-032), compared with a model
//! of the requirement text.
//!
//! The first commit holds the model and the hand cases as they were before the
//! code was read. These parts came after it, also from the text, but by a person
//! who then knew the code, so agreement on them says less: `model::stops`,
//! `model::counting`, unreadable and missing runs, `Input::join` and `Input::limit`;
//! and, by the author of the code, version 2 of the document with
//! `documents::is_consistent`, `Record::follows`, `Record::is_before`, `Record::covers`,
//! `Record::supports`, `Record::names`, `Record::is_confirmed`, `model::is_behind_hole`,
//! `model::holes`, `Files::OtherCriterion` and `Fault::OtherSubject`.
//!
//! The model uses only what the lines or the stored files show. A test that wants
//! two answers for the same files can never pass.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
#![allow(
    clippy::too_many_lines,
    reason = "a table of cases, and one comparison of everything a report states"
)]

mod cases;
mod documents;
mod drive;
mod model;
mod sessions;
mod suites;

use std::collections::BTreeSet;

/// Checks the model, not the product, so it is evidence for no criterion.
#[test]
fn the_model_gives_the_session_worked_by_hand() {
    for case in cases::sessions() {
        let got = model::session(&case.input);
        let expected: BTreeSet<_> = case.reasons.iter().copied().collect();
        assert_eq!(
            (got.outcome, &got.reasons, got.covered_until),
            (case.outcome, &expected, case.covered_until),
            "{} ({}): {got:?}",
            case.name,
            case.clause
        );
    }
}

/// Checks the model, not the product, so it is evidence for no criterion.
#[test]
fn the_model_gives_the_state_worked_by_hand() {
    for case in cases::states() {
        let (name, clause) = (case.name, case.clause);
        let fault = model::criterion(0, &case.suites, &case.bindings);
        assert_eq!(fault, case.fault, "{name} ({clause})");
        let bound = !case.bindings.is_empty();
        let healthy = model::healthy(0, &case.suites, &case.bindings);
        assert_eq!(healthy, bound && case.fault.is_none(), "{name}");
    }
}
