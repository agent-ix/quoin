//! The verdicts of monitoring sessions, compared with a model that was written
//! from the requirement text alone.

mod cases;
mod model;

use std::collections::BTreeSet;

use ix_trace_rs::trace;

#[test]
#[trace("FR-280-AC-2")]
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

#[test]
#[trace("FR-280-AC-25")]
fn the_model_gives_the_state_worked_by_hand() {
    for case in cases::states() {
        assert_eq!(
            model::criterion(0, &case.suites, &case.bindings),
            case.fault,
            "{} ({})",
            case.name,
            case.clause
        );
        let bound = !case.bindings.is_empty();
        assert_eq!(
            model::healthy(0, &case.suites, &case.bindings),
            bound && case.fault.is_none(),
            "{}",
            case.name
        );
    }
}
