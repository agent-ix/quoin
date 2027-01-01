// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 original evidence, method coverage and current index selection.
use super::model::{Basis, Cut, Latest, Outcome, Plan, Proof, Run};
use crate::ops::design_approval::model::{
    Coordinate, Object, coordinate, event_identity, reference,
};
use ix_trace_rs::implements;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Fit {
    Accepted,
    Insufficient,
    Adverse,
}
use Fit::{Accepted, Adverse, Insufficient};

#[implements("FR-312-AC-2")]
pub(super) fn classify_run(
    plan: &Plan,
    method: &Coordinate,
    version: u8,
    run: &Run,
) -> Option<Fit> {
    if run.plan != plan.key
        || run.method != *method
        || run.scope != plan.scope
        || !coordinate(&run.id)
        || run.outbox != run.recorded
        || !event_identity(&run.recorded)
        || !reference(&run.custody)
        || run.model == run.implementation
        || !plan.scope.pins.contains(&run.model)
        || !plan.scope.pins.contains(&run.implementation)
        || !plan
            .methods
            .iter()
            .any(|m| m.qualification && m.method == *method)
    {
        return None;
    }
    match (&run.basis, version) {
        (Basis::Legacy, 1) => Some(match run.outcome {
            Outcome::Passed => Accepted,
            Outcome::Failed => Adverse,
            Outcome::Inconclusive => Insufficient,
        }),
        (Basis::Interrupted(original, id, winner, no_seal), 2)
            if run.outcome == Outcome::Inconclusive
                && id == &run.id
                && event_identity(original)
                && original != &run.recorded
                && coordinate(winner)
                && coordinate(no_seal)
                && winner.revision == no_seal.revision
                && winner.subject != no_seal.subject =>
        {
            Some(Insufficient)
        }
        (
            Basis::Sealed {
                comparison,
                manifest,
                run: id,
                fit,
                complete,
                mismatches,
            },
            2,
        ) if id == &run.id
            && coordinate(manifest)
            && event_identity(comparison)
            && comparison != &run.recorded =>
        {
            match run.outcome {
                Outcome::Inconclusive => Some(Insufficient),
                Outcome::Passed if mismatches.is_empty() => {
                    fit.map(|ok| if ok { Accepted } else { Insufficient })
                }
                Outcome::Failed => {
                    let mut outside = *complete && !mismatches.is_empty();
                    for (row, case, member) in mismatches {
                        if coordinate(row) && coordinate(case) {
                            if *member == Some(true) {
                                return Some(Adverse);
                            }
                            outside &= *member == Some(false);
                        } else {
                            outside = false;
                        }
                    }
                    outside.then_some(Insufficient)
                }
                Outcome::Passed => None,
            }
        }
        _ => None,
    }
}

#[implements("FR-312-AC-2")]
pub(super) fn classify(plan: &Plan, proof: &Proof) -> Option<Fit> {
    if proof.plan != plan.key
        || proof.scope != plan.scope
        || !matches!(proof.version, 1 | 2)
        || !event_identity(&proof.original)
        || !reference(&proof.receipt)
        || proof.references.is_empty()
        || proof.references.iter().any(Object::is_empty)
    {
        return None;
    }
    let method = plan.methods.iter().find(|m| m.method == proof.method)?;
    match (
        method.qualification,
        &proof.qualification,
        proof.ordinary_fit,
    ) {
        (true, Some(run), None) => classify_run(plan, &proof.method, proof.version, run),
        (false, None, Some(true)) => Some(Accepted),
        (false, None, Some(false)) => Some(Insufficient),
        _ => None,
    }
}

fn current_run(plan: &Plan, index: &Latest) -> Option<Fit> {
    let run = index.run.as_ref()?;
    if !coordinate(&index.index) || index.selected.as_ref() != Some(&run.id) {
        return None;
    }
    let version = if matches!(run.basis, Basis::Legacy) {
        1
    } else {
        2
    };
    classify_run(plan, &index.method, version, run)
}

#[implements("FR-312-AC-4")]
pub(crate) fn adverse<'a>(plan: &Plan, cut: &'a Cut) -> Option<&'a Run> {
    cut.current.latest.as_ref()?.iter().find_map(|index| {
        (current_run(plan, index) == Some(Adverse))
            .then_some(index.run.as_ref())
            .flatten()
    })
}

#[implements("FR-312-AC-4")]
pub(crate) fn qualified(plan: &Plan, cut: &Cut) -> bool {
    let Some(indexes) = &cut.current.latest else {
        return false;
    };
    let mut indexes = indexes.iter();
    for method in plan.methods.iter().filter(|m| m.qualification) {
        let Some(index) = indexes.next() else {
            return false;
        };
        if index.method != method.method
            || current_run(plan, index) != Some(Accepted)
            || !cut
                .current
                .receipts
                .as_deref()
                .unwrap_or_default()
                .iter()
                .any(|proof| proof.method == method.method && proof.qualification == index.run)
        {
            return false;
        }
    }
    indexes.next().is_none()
}

#[implements("FR-312-AC-1", "FR-312-AC-2")]
pub(crate) fn missing(plan: &Plan, cut: &Cut, incoming: Option<&Proof>) -> Option<Vec<Coordinate>> {
    let (agreement, methods) = cut.current.agreement.as_ref()?;
    if plan.agreement.as_ref().map(|a| &a.1) != Some(agreement) || methods != &plan.methods {
        return None;
    }
    let receipts = cut.current.receipts.as_ref()?;
    // A complete owner read can withdraw eligibility. Its surviving receipts
    // must be an ordered subsequence of the exact committed originals.
    let mut stored = plan.evidence.iter();
    if !receipts.iter().all(|current| {
        stored.any(|item| item == current) && classify(plan, current) == Some(Accepted)
    }) {
        return None;
    }
    Some(
        plan.methods
            .iter()
            .filter(|method| {
                !receipts
                    .iter()
                    .chain(incoming)
                    .any(|p| p.method == method.method)
            })
            .map(|method| method.method.clone())
            .collect(),
    )
}

#[implements("FR-312-AC-4")]
pub(crate) fn eligible(plan: &Plan, cut: &Cut) -> Result<(), &'static str> {
    if adverse(plan, cut).is_some() {
        return Err("M76/applicable-adverse");
    }
    let Some(policy) = &cut.policy else {
        return Err("M70/policy");
    };
    if policy.revision != plan.policy
        || !policy.mandatory.iter().all(|m| plan.methods.contains(m))
        || !matches!(&policy.risk,Ok(risk) if coordinate(risk)&&Some(risk)==plan.risk.as_ref())
    {
        return Err("M70/current-methods");
    }
    if !matches!(&cut.current.status,Some((status,true)) if coordinate(status)) {
        return Err("subject/current");
    }
    if !matches!(&cut.current.findings,Some((record,open)) if coordinate(record)&&open.is_empty()) {
        return Err("M46/closure");
    }
    if !matches!(&cut.current.fences,Some((proof,index)) if coordinate(proof)&&coordinate(index)) {
        return Err("M70/current-evidence-fences");
    }
    if !missing(plan, cut, None).is_some_and(|items| items.is_empty()) {
        return Err("M70/stored-coverage");
    }
    if !qualified(plan, cut) {
        return Err("M76/current-index");
    }
    Ok(())
}

pub(super) fn indexes_known(plan: &Plan, cut: &Cut) -> bool {
    let Some(latest) = cut.current.latest.as_ref() else {
        return false;
    };
    let mut indexes = latest.iter();
    plan.methods
        .iter()
        .filter(|m| m.qualification)
        .all(|method| {
            indexes.next().is_some_and(|entry| {
                entry.method == method.method
                    && coordinate(&entry.index)
                    && ((entry.selected.is_none() && entry.run.is_none())
                        || current_run(plan, entry).is_some())
            })
        })
        && indexes.next().is_none()
}

/// Only a positive owner fact can end current use durably. A missing read
/// blocks this comparison but does not prove a change to historical eligibility.
#[implements("FR-312-AC-4", "FR-312-AC-6")]
pub(crate) fn loss(plan: &Plan, cut: &Cut, source: &str) -> bool {
    match source {
        "subject" => matches!(&cut.current.status,Some((id,false)) if coordinate(id)),
        "policy" => cut.policy.as_ref().is_some_and(|p| {
            coordinate(&p.revision)
                && (p.revision != plan.policy
                    || p.risk
                        .as_ref()
                        .is_ok_and(|r| coordinate(r) && Some(r) != plan.risk.as_ref()))
        }),
        "method" => cut.current.agreement.as_ref().is_some_and(|(id, methods)| {
            coordinate(id)
                && (plan.agreement.as_ref().map(|a| &a.1) != Some(id) || methods != &plan.methods)
        }),
        "finding" => {
            matches!(&cut.current.findings,Some((id,open)) if coordinate(id)&&open.iter().any(reference))
        }
        "qualification" => {
            adverse(plan, cut).is_some()
                || indexes_known(plan, cut)
                    && cut.current.receipts.is_some()
                    && !qualified(plan, cut)
        }
        "evidence" => missing(plan, cut, None).is_some_and(|missing| !missing.is_empty()),
        _ => false,
    }
}
