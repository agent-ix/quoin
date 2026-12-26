// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The decisions of an evaluation, its handoff, its cancellation and its closeout
//! (IT-007).

use super::first_value::{FirstValue, calendar_date, stated};
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

/// What the reviewer decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Decision {
    Accepted,
    Rejected,
    Blocked,
    Extended,
    Closed,
}

impl Decision {
    pub(super) const ALL: [Self; 5] = [
        Self::Accepted,
        Self::Rejected,
        Self::Blocked,
        Self::Extended,
        Self::Closed,
    ];
}

/// The planning target that a decision belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Checkpoint {
    #[serde(rename = "day_7")]
    Day7,
    #[serde(rename = "day_30")]
    Day30,
}

/// One decision as it is proposed. A blank text is a missing one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) checkpoint: Checkpoint,
    pub(super) decision: Decision,
    pub(super) date: String,
    pub(super) criterion: String,
    pub(super) reviewer: String,
    pub(super) support_owner: String,
    pub(super) reason: String,
    /// The next check of a blocked evaluation, or the new end of an extended one.
    pub(super) until: String,
}

/// Who cancels, when and why.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cancellation {
    pub(super) person: String,
    pub(super) date: String,
    pub(super) reason: String,
}

/// What happened to access or to retained data.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Settlement {
    Open,
    Resolved { date: String },
    NotApplicable { reason: String },
}

impl Settlement {
    fn is_settled(&self) -> bool {
        match self {
            Self::Open => false,
            Self::Resolved { date } => calendar_date(date).is_some(),
            Self::NotApplicable { reason } => stated(reason).is_some(),
        }
    }
}

/// One open point of the evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub(super) name: String,
    pub(super) is_resolved: bool,
}

/// What a closeout states.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Closeout {
    pub(super) access: Settlement,
    pub(super) retention: Settlement,
    pub(super) items: Vec<Item>,
}

/// Why a decision, a first value, a handoff or a cancellation is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Refusal {
    NotDated,
    CriterionNotNamed,
    OtherCriterion,
    ReviewerNotNamed,
    SupportOwnerNotNamed,
    ReasonMissing,
    FirstValuePending,
    FirstValueLater,
    NextCheckMissing,
    EndNotLater,
    NoAcceptedDecision,
    HandoffNotAccepted,
    NotTheSupportOwner,
    PersonNotNamed,
    EvaluationEnded,
}

/// What keeps an evaluation from being closed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::enum_variant_names,
    reason = "the variants are the retained report values, such as access_unresolved"
)]
pub(super) enum Unresolved {
    AccessUnresolved,
    RetentionUnresolved,
    /// The open item, by name.
    ItemUnresolved(String),
    /// Access is stated as settled, and the copy is still there.
    ResidualAccess,
    EvaluationNotEnded,
    AlreadyClosed,
}

/// Where an evaluation stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Running,
    HandedOver,
    Ended,
    Closed,
}

/// One evaluation, from kickoff to closeout. A refused step changes nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Evaluation {
    criterion: String,
    /// The planned end. An extension moves it.
    end: String,
    phase: Phase,
    first_value: Option<FirstValue>,
    decisions: Vec<Entry>,
    support_accepted: Option<String>,
    cancellation: Option<Cancellation>,
    closeout: Option<Closeout>,
}

impl Evaluation {
    pub(super) fn new(criterion: &str, end: &str) -> Self {
        Self {
            criterion: criterion.to_owned(),
            end: end.to_owned(),
            phase: Phase::Running,
            first_value: None,
            decisions: Vec::new(),
            support_accepted: None,
            cancellation: None,
            closeout: None,
        }
    }

    pub(super) const fn phase(&self) -> Phase {
        self.phase
    }

    pub(super) const fn first_value(&self) -> Option<&FirstValue> {
        self.first_value.as_ref()
    }

    fn check_running(&self) -> Result<(), Refusal> {
        if self.phase == Phase::Running {
            Ok(())
        } else {
            Err(Refusal::EvaluationEnded)
        }
    }

    #[implements("IT-007-SC-03", "IT-007-SC-06")]
    pub(super) fn record_first_value(&mut self, value: FirstValue) -> Result<(), Refusal> {
        self.check_running()?;
        self.first_value = Some(value);
        Ok(())
    }

    /// Take a decision of Day 7 or Day 30. Both days are planning targets, so the
    /// date of the decision can be another one.
    #[implements("IT-007-SC-04", "IT-007-SC-06")]
    pub(super) fn decide(&mut self, entry: &Entry) -> Result<(), Refusal> {
        self.check_running()?;
        let date = calendar_date(&entry.date).ok_or(Refusal::NotDated)?;
        let criterion = stated(&entry.criterion).ok_or(Refusal::CriterionNotNamed)?;
        if criterion != self.criterion {
            return Err(Refusal::OtherCriterion);
        }
        stated(&entry.reviewer).ok_or(Refusal::ReviewerNotNamed)?;
        stated(&entry.support_owner).ok_or(Refusal::SupportOwnerNotNamed)?;
        if entry.decision != Decision::Accepted {
            stated(&entry.reason).ok_or(Refusal::ReasonMissing)?;
        }
        let until = calendar_date(&entry.until).filter(|until| *until > date);
        match entry.decision {
            Decision::Accepted => {
                let value = self.first_value.as_ref();
                let value = value.ok_or(Refusal::FirstValuePending)?;
                if value.date() > date {
                    return Err(Refusal::FirstValueLater);
                }
            }
            Decision::Blocked => {
                until.ok_or(Refusal::NextCheckMissing)?;
            }
            Decision::Extended => {
                let end = until.filter(|until| *until > self.end.as_str());
                end.ok_or(Refusal::EndNotLater)?.clone_into(&mut self.end);
            }
            Decision::Rejected | Decision::Closed => self.phase = Phase::Ended,
        }
        self.decisions.push(entry.clone());
        Ok(())
    }

    /// Hand the workflow over to the support owner of the accepted decision, who
    /// accepts the responsibility in person.
    #[implements("IT-007-SC-05")]
    pub(super) fn hand_over(&mut self, accepted_by: &str) -> Result<(), Refusal> {
        self.check_running()?;
        let last = self.decisions.last();
        let last = last.filter(|entry| entry.decision == Decision::Accepted);
        let owner = last.ok_or(Refusal::NoAcceptedDecision)?;
        let person = stated(accepted_by).ok_or(Refusal::HandoffNotAccepted)?;
        if person != owner.support_owner {
            return Err(Refusal::NotTheSupportOwner);
        }
        self.support_accepted = Some(person.to_owned());
        self.phase = Phase::HandedOver;
        Ok(())
    }

    /// End the evaluation without a decision, at any time before the handoff.
    #[implements("IT-007-SC-06")]
    pub(super) fn cancel(&mut self, cancellation: &Cancellation) -> Result<(), Refusal> {
        self.check_running()?;
        calendar_date(&cancellation.date).ok_or(Refusal::NotDated)?;
        stated(&cancellation.person).ok_or(Refusal::PersonNotNamed)?;
        stated(&cancellation.reason).ok_or(Refusal::ReasonMissing)?;
        self.cancellation = Some(cancellation.clone());
        self.phase = Phase::Ended;
        Ok(())
    }

    /// Close the evaluation, or name every point that is unresolved.
    /// `has_residual_access` is what somebody found, whatever the closeout states.
    #[implements("IT-007-SC-07")]
    pub(super) fn close(
        &mut self,
        closeout: &Closeout,
        has_residual_access: bool,
    ) -> Result<(), Vec<Unresolved>> {
        match self.phase {
            Phase::Running => return Err(vec![Unresolved::EvaluationNotEnded]),
            Phase::Closed => return Err(vec![Unresolved::AlreadyClosed]),
            Phase::HandedOver | Phase::Ended => {}
        }
        let mut unresolved = Vec::new();
        if !closeout.access.is_settled() {
            unresolved.push(Unresolved::AccessUnresolved);
        } else if has_residual_access {
            unresolved.push(Unresolved::ResidualAccess);
        }
        if !closeout.retention.is_settled() {
            unresolved.push(Unresolved::RetentionUnresolved);
        }
        let open = closeout.items.iter().filter(|item| !item.is_resolved);
        unresolved.extend(open.map(|item| Unresolved::ItemUnresolved(item.name.clone())));
        if !unresolved.is_empty() {
            return Err(unresolved);
        }
        self.closeout = Some(closeout.clone());
        self.phase = Phase::Closed;
        Ok(())
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::super::first_value::tests::accepted;
    use super::*;
    use ix_trace_rs::trace;

    const CRITERION: &str = "FR-001-AC-1";
    const OWNER: &str = "Made-up Support Owner";

    fn entry(decision: Decision) -> Entry {
        Entry {
            checkpoint: Checkpoint::Day30,
            decision,
            date: "2026-12-30".to_owned(),
            criterion: CRITERION.to_owned(),
            reviewer: "Made-up Client Reviewer".to_owned(),
            support_owner: OWNER.to_owned(),
            reason: "a made-up reason".to_owned(),
            until: "2027-01-13".to_owned(),
        }
    }

    /// An evaluation with a recorded first value of 2026-12-07.
    fn evaluation() -> Evaluation {
        let mut evaluation = Evaluation::new(CRITERION, "2026-12-30");
        evaluation.record_first_value(accepted()).unwrap();
        evaluation
    }

    fn after(decision: Decision) -> Evaluation {
        let mut evaluation = evaluation();
        evaluation.decide(&entry(decision)).unwrap();
        evaluation
    }

    fn cancellation() -> Cancellation {
        Cancellation {
            person: "Made-up Stop Authority".to_owned(),
            date: "2027-01-04".to_owned(),
            reason: "a made-up reason".to_owned(),
        }
    }

    fn settled() -> Closeout {
        Closeout {
            access: Settlement::Resolved {
                date: "2027-01-05".to_owned(),
            },
            retention: Settlement::NotApplicable {
                reason: "no client data was used".to_owned(),
            },
            items: vec![Item {
                name: "setup deviation".to_owned(),
                is_resolved: true,
            }],
        }
    }

    #[trace("IT-007-SC-04")]
    #[test]
    fn every_complete_decision_is_recorded_and_two_of_them_end_the_evaluation() {
        for decision in Decision::ALL {
            let mut evaluation = after(decision);
            assert_eq!(evaluation.decisions, [entry(decision)]);
            let is_end = matches!(decision, Decision::Rejected | Decision::Closed);
            let next = evaluation.decide(&entry(Decision::Accepted));
            let expected = if is_end {
                Err(Refusal::EvaluationEnded)
            } else {
                Ok(())
            };
            assert_eq!(next, expected, "after {decision:?}");
        }
    }

    #[trace("IT-007-SC-04")]
    #[test]
    fn a_decision_that_lacks_one_thing_is_refused_and_changes_nothing() {
        type Change = fn(&mut Entry);
        let every: [(Change, Refusal); 7] = [
            (|it| it.date.clear(), Refusal::NotDated),
            (|it| it.date = "Day 30".to_owned(), Refusal::NotDated),
            (|it| it.criterion.clear(), Refusal::CriterionNotNamed),
            (
                |it| it.criterion = "FR-001-AC-2".to_owned(),
                Refusal::OtherCriterion,
            ),
            (|it| it.reviewer.clear(), Refusal::ReviewerNotNamed),
            (|it| it.support_owner.clear(), Refusal::SupportOwnerNotNamed),
            (
                |it| it.support_owner = "  ".to_owned(),
                Refusal::SupportOwnerNotNamed,
            ),
        ];
        let reason: (Change, Refusal) = (|it| it.reason.clear(), Refusal::ReasonMissing);
        for decision in Decision::ALL {
            let own: &[(Change, Refusal)] = match decision {
                Decision::Accepted => &[(
                    |it| it.date = "2026-12-06".to_owned(),
                    Refusal::FirstValueLater,
                )],
                Decision::Blocked => &[
                    reason,
                    (|it| it.until.clear(), Refusal::NextCheckMissing),
                    (
                        |it| it.until = "2026-12-30".to_owned(),
                        Refusal::NextCheckMissing,
                    ),
                ],
                Decision::Extended => &[
                    reason,
                    (|it| it.until.clear(), Refusal::EndNotLater),
                    // After the decision, and not after the planned end.
                    (
                        |it| {
                            it.date = "2026-12-20".to_owned();
                            it.until = "2026-12-30".to_owned();
                        },
                        Refusal::EndNotLater,
                    ),
                ],
                Decision::Rejected | Decision::Closed => &[reason],
            };
            for (change, expected) in every.iter().chain(own) {
                let mut evaluation = evaluation();
                let before = evaluation.clone();
                let mut entry = entry(decision);
                change(&mut entry);
                assert_eq!(evaluation.decide(&entry), Err(*expected), "{entry:?}");
                assert_eq!(evaluation, before, "{entry:?}");
            }
        }
    }

    #[trace("IT-007-SC-04")]
    #[test]
    fn nothing_is_accepted_without_a_first_value() {
        let mut evaluation = Evaluation::new(CRITERION, "2026-12-30");
        let result = evaluation.decide(&entry(Decision::Accepted));
        assert_eq!(result, Err(Refusal::FirstValuePending));
        for decision in [Decision::Blocked, Decision::Extended, Decision::Rejected] {
            assert_eq!(evaluation.decide(&entry(decision)), Ok(()), "{decision:?}");
        }
    }

    #[trace("IT-007-SC-04")]
    #[test]
    fn a_second_extension_has_to_go_beyond_the_first() {
        let mut evaluation = after(Decision::Extended);
        let mut next = entry(Decision::Extended);
        assert_eq!(evaluation.decide(&next), Err(Refusal::EndNotLater));
        next.until = "2027-01-20".to_owned();
        assert_eq!(evaluation.decide(&next), Ok(()));
    }

    #[trace("IT-007-SC-05")]
    #[test]
    fn only_the_named_support_owner_completes_the_handoff() {
        let mut pending = evaluation();
        assert_eq!(pending.hand_over(OWNER), Err(Refusal::NoAcceptedDecision));
        let mut evaluation = after(Decision::Accepted);
        for (person, expected) in [
            ("", Refusal::HandoffNotAccepted),
            ("Made-up Client Reviewer", Refusal::NotTheSupportOwner),
        ] {
            assert_eq!(evaluation.hand_over(person), Err(expected));
            assert_eq!(evaluation.phase(), Phase::Running);
        }
        assert_eq!(evaluation.hand_over(OWNER), Ok(()));
        assert_eq!(evaluation.phase(), Phase::HandedOver);

        for decision in [Decision::Blocked, Decision::Extended] {
            let mut later = after(Decision::Accepted);
            later.decide(&entry(decision)).unwrap();
            let result = later.hand_over(OWNER);
            assert_eq!(result, Err(Refusal::NoAcceptedDecision), "{decision:?}");
        }
        for decision in [Decision::Rejected, Decision::Closed] {
            let result = after(decision).hand_over(OWNER);
            assert_eq!(result, Err(Refusal::EvaluationEnded), "{decision:?}");
        }
    }

    #[trace("IT-007-SC-06")]
    #[test]
    fn a_cancelled_evaluation_keeps_its_first_value_and_takes_no_further_step() {
        type Change = fn(&mut Cancellation);
        let missing: [(Change, Refusal); 3] = [
            (|it| it.date.clear(), Refusal::NotDated),
            (|it| it.person.clear(), Refusal::PersonNotNamed),
            (|it| it.reason.clear(), Refusal::ReasonMissing),
        ];
        let before_first_value = Evaluation::new(CRITERION, "2026-12-30");
        for mut evaluation in [before_first_value, after(Decision::Accepted)] {
            let first_value = evaluation.first_value().cloned();
            for (change, expected) in missing {
                let mut cancellation = cancellation();
                change(&mut cancellation);
                assert_eq!(evaluation.cancel(&cancellation), Err(expected));
                assert_eq!(evaluation.phase(), Phase::Running);
            }
            assert_eq!(evaluation.cancel(&cancellation()), Ok(()));
            assert_eq!(evaluation.first_value(), first_value.as_ref());
            let ended = Err(Refusal::EvaluationEnded);
            assert_eq!(evaluation.record_first_value(accepted()), ended);
            assert_eq!(evaluation.decide(&entry(Decision::Accepted)), ended);
            assert_eq!(evaluation.hand_over(OWNER), ended);
            assert_eq!(evaluation.cancel(&cancellation()), ended);
        }
    }

    #[trace("IT-007-SC-07")]
    #[test]
    fn a_closeout_names_every_unresolved_point() {
        let undated = Settlement::Resolved {
            date: String::new(),
        };
        let unexplained = Settlement::NotApplicable {
            reason: " ".to_owned(),
        };
        for unsettled in [Settlement::Open, undated, unexplained] {
            let mut closeout = settled();
            closeout.access = unsettled.clone();
            closeout.retention = unsettled;
            closeout.items.push(Item {
                name: "open question".to_owned(),
                is_resolved: false,
            });
            let mut evaluation = after(Decision::Closed);
            let before = evaluation.clone();
            assert_eq!(
                evaluation.close(&closeout, false),
                Err(vec![
                    Unresolved::AccessUnresolved,
                    Unresolved::RetentionUnresolved,
                    Unresolved::ItemUnresolved("open question".to_owned()),
                ])
            );
            assert_eq!(evaluation, before);
        }
        let mut evaluation = after(Decision::Closed);
        let residual = evaluation.close(&settled(), true);
        assert_eq!(residual, Err(vec![Unresolved::ResidualAccess]));
        assert_eq!(evaluation.close(&settled(), false), Ok(()));
    }

    #[trace("IT-007-SC-07")]
    #[test]
    fn only_an_ended_or_handed_over_evaluation_closes_and_only_once() {
        let mut running = after(Decision::Accepted);
        let not_ended = Err(vec![Unresolved::EvaluationNotEnded]);
        assert_eq!(running.close(&settled(), false), not_ended);

        let mut handed_over = after(Decision::Accepted);
        handed_over.hand_over(OWNER).unwrap();
        let mut cancelled = evaluation();
        cancelled.cancel(&cancellation()).unwrap();
        for mut evaluation in [handed_over, cancelled, after(Decision::Rejected)] {
            assert_eq!(evaluation.close(&settled(), false), Ok(()));
            assert_eq!(evaluation.phase(), Phase::Closed);
            let again = evaluation.close(&settled(), false);
            assert_eq!(again, Err(vec![Unresolved::AlreadyClosed]));
            let ended = Err(Refusal::EvaluationEnded);
            assert_eq!(evaluation.decide(&entry(Decision::Accepted)), ended);
            assert_eq!(evaluation.cancel(&cancellation()), ended);
        }
    }
}
