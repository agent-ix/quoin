// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The one difference between two baselines, and what limits it.

use std::collections::BTreeMap;

use ix_trace_rs::implements;

use super::{BaselineManifest, BaselineSource, ConfigurationItem, Moment, SystemSetting};

/// One item that differs between an earlier and a later baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemDifference<'a> {
    /// The item is new.
    Added(&'a ConfigurationItem),
    /// The item is only in the later baseline, and the earlier one was partial.
    FirstSeen(&'a ConfigurationItem),
    /// The kind or the digest is another one.
    Changed {
        /// The item in the earlier baseline.
        before: &'a ConfigurationItem,
        /// The item in the later baseline.
        after: &'a ConfigurationItem,
    },
    /// The state is the same, and the outside system states that the setting was
    /// changed between the two captures.
    ChangedInBetween {
        /// The item in the earlier baseline.
        before: &'a ConfigurationItem,
        /// The item in the later baseline.
        after: &'a ConfigurationItem,
    },
    /// The item is gone.
    Removed(&'a ConfigurationItem),
    /// The item is only in the earlier baseline, and the later one cannot show
    /// that it is gone.
    NotSeen(&'a ConfigurationItem),
}

impl<'a> ItemDifference<'a> {
    /// The stable name of this kind of difference.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Added(_) => "added",
            Self::FirstSeen(_) => "first_seen",
            Self::Changed { .. } => "changed",
            Self::ChangedInBetween { .. } => "changed_in_between",
            Self::Removed(_) => "removed",
            Self::NotSeen(_) => "not_seen",
        }
    }

    /// The item in the earlier baseline.
    #[must_use]
    pub const fn before(&self) -> Option<&'a ConfigurationItem> {
        match self {
            Self::Added(_) | Self::FirstSeen(_) => None,
            Self::Changed { before, .. }
            | Self::ChangedInBetween { before, .. }
            | Self::Removed(before)
            | Self::NotSeen(before) => Some(before),
        }
    }

    /// The item in the later baseline.
    #[must_use]
    pub const fn after(&self) -> Option<&'a ConfigurationItem> {
        match self {
            Self::Added(after)
            | Self::FirstSeen(after)
            | Self::Changed { after, .. }
            | Self::ChangedInBetween { after, .. } => Some(after),
            Self::Removed(_) | Self::NotSeen(_) => None,
        }
    }

    /// The qualified identity of the item.
    #[must_use]
    pub fn item_id(&self) -> &'a str {
        match self {
            Self::Added(item)
            | Self::FirstSeen(item)
            | Self::Removed(item)
            | Self::NotSeen(item)
            | Self::Changed { after: item, .. }
            | Self::ChangedInBetween { after: item, .. } => item.id(),
        }
    }

    /// The digest in the earlier baseline, as a delta row gives it.
    #[must_use]
    pub fn before_digest(&self) -> Option<&'a str> {
        self.before().map(ConfigurationItem::digest)
    }

    /// The digest in the later baseline, as a delta row gives it.
    #[must_use]
    pub fn after_digest(&self) -> Option<&'a str> {
        self.after().map(ConfigurationItem::digest)
    }
}

/// Every item that differs, in ascending identity order. `absence_shown` says
/// whether an item that the candidate lacks is thereby gone.
#[implements("FR-294-AC-3", "FR-294-AC-4", "FR-294-AC-5")]
pub(super) fn item_differences<'a>(
    prior: &'a BaselineManifest,
    candidate: &'a BaselineManifest,
    absence_shown: bool,
) -> Vec<ItemDifference<'a>> {
    let mut sides: BTreeMap<&str, (Option<&ConfigurationItem>, Option<&ConfigurationItem>)> =
        BTreeMap::new();
    for before in prior.items() {
        sides.entry(before.id()).or_default().0 = Some(before);
    }
    for after in candidate.items() {
        sides.entry(after.id()).or_default().1 = Some(after);
    }
    let captured_at = prior.source().map(BaselineSource::captured_at);
    sides
        .into_values()
        .filter_map(|side| match side {
            (None, None) => None,
            (None, Some(after)) if prior.is_partial() => Some(ItemDifference::FirstSeen(after)),
            (None, Some(after)) => Some(ItemDifference::Added(after)),
            (Some(before), None) if absence_shown => Some(ItemDifference::Removed(before)),
            (Some(before), None) => Some(ItemDifference::NotSeen(before)),
            (Some(before), Some(after)) => {
                if before.kind() != after.kind() || before.digest() != after.digest() {
                    Some(ItemDifference::Changed { before, after })
                } else if before
                    .setting()
                    .zip(after.setting())
                    .is_some_and(|(before, after)| {
                        states_a_change_between(before, after, captured_at)
                    })
                {
                    Some(ItemDifference::ChangedInBetween { before, after })
                } else {
                    None
                }
            }
        })
        .collect()
}

fn states_a_change_between(
    before: &SystemSetting,
    after: &SystemSetting,
    captured_at: Option<&Moment>,
) -> bool {
    // A person whom only the later export states changed the setting in between,
    // unless its change time is at or before the earlier capture.
    let placed_before_the_capture = after
        .changed_at()
        .zip(captured_at)
        .is_some_and(|(changed_at, captured_at)| !changed_at.is_after(captured_at));
    let another_person = after.changed_by().is_some_and(|person| {
        before
            .changed_by()
            .map_or(!placed_before_the_capture, |earlier| earlier != person)
    });
    let another_time = before
        .changed_at()
        .zip(after.changed_at())
        .is_some_and(|(before, after)| before.is_after(after) || after.is_after(before));
    let after_the_capture = after
        .changed_at()
        .zip(captured_at)
        .is_some_and(|(changed_at, captured_at)| changed_at.is_after(captured_at));
    another_person || another_time || after_the_capture
}

/// Why two baselines cannot be compared at all.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NotComparable {
    /// The manifests are of two baselines.
    #[error("the manifests have different baseline IDs")]
    OtherBaseline,
    /// The manifests cover two scopes.
    #[error("the manifests have different coverage scopes")]
    OtherScope,
    /// The manifests come from two systems.
    #[error("the manifests come from different systems")]
    OtherSystem,
    /// The manifests come from two environments of a system.
    #[error("the manifests come from different environments")]
    OtherEnvironment,
}

/// Why a comparison cannot show that nothing else changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonLimit {
    /// The earlier manifest does not state when and how it was captured.
    PriorWithoutSource,
    /// The earlier export was partial.
    PriorPartial,
    /// The later manifest does not state when and how it was captured.
    CandidateWithoutSource,
    /// The later export is partial.
    CandidatePartial,
    /// The later export is past its `fresh_until`.
    CandidateOld,
    /// The later export was captured after the instant of the comparison.
    CandidateFromTheFuture,
    /// The later manifest is not later, by revision or by capture time.
    CandidateNotLater,
}

impl ComparisonLimit {
    /// The stable name of this limit.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PriorWithoutSource => "prior_without_source",
            Self::PriorPartial => "prior_partial",
            Self::CandidateWithoutSource => "candidate_without_source",
            Self::CandidatePartial => "candidate_partial",
            Self::CandidateOld => "candidate_old",
            Self::CandidateFromTheFuture => "candidate_from_the_future",
            Self::CandidateNotLater => "candidate_not_later",
        }
    }
}

/// What differs between two baselines at one instant, and what limits the answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaselineComparison<'a> {
    differences: Vec<ItemDifference<'a>>,
    limits: Vec<ComparisonLimit>,
}

impl<'a> BaselineComparison<'a> {
    /// Compare `candidate` with the earlier `prior`, as they stand at `as_of`.
    ///
    /// # Errors
    ///
    /// Refuses manifests of two baselines, scopes, systems or environments.
    #[implements("FR-294-AC-5", "FR-294-AC-6")]
    pub fn new(
        prior: &'a BaselineManifest,
        candidate: &'a BaselineManifest,
        as_of: &Moment,
    ) -> Result<Self, NotComparable> {
        if prior.baseline_id() != candidate.baseline_id() {
            return Err(NotComparable::OtherBaseline);
        }
        if prior.coverage_scope_id() != candidate.coverage_scope_id() {
            return Err(NotComparable::OtherScope);
        }
        let sources = prior.source().zip(candidate.source());
        if let Some((before, after)) = sources {
            if before.system() != after.system() {
                return Err(NotComparable::OtherSystem);
            }
            if before.environment() != after.environment() {
                return Err(NotComparable::OtherEnvironment);
            }
        }

        let mut limits = Vec::new();
        if prior.source().is_none() {
            limits.push(ComparisonLimit::PriorWithoutSource);
        }
        if prior.is_partial() {
            limits.push(ComparisonLimit::PriorPartial);
        }
        let first_of_candidate = limits.len();
        if candidate.is_partial() {
            limits.push(ComparisonLimit::CandidatePartial);
        }
        if let Some(source) = candidate.source() {
            if source.fresh_until().is_some_and(|end| !end.is_after(as_of)) {
                limits.push(ComparisonLimit::CandidateOld);
            }
            if source.captured_at().is_after(as_of) {
                limits.push(ComparisonLimit::CandidateFromTheFuture);
            }
        }
        let captured_later = sources
            .is_none_or(|(before, after)| after.captured_at().is_after(before.captured_at()));
        if candidate.revision() <= prior.revision() || !captured_later {
            limits.push(ComparisonLimit::CandidateNotLater);
        }
        // Without a source on either side both are prepared inventories of the
        // scope, and an item that the later one lacks is gone.
        let lost_its_source = prior.source().is_some() && candidate.source().is_none();
        let absence_shown = limits.len() == first_of_candidate && !lost_its_source;
        if candidate.source().is_none() {
            limits.push(ComparisonLimit::CandidateWithoutSource);
        }
        Ok(Self {
            differences: item_differences(prior, candidate, absence_shown),
            limits,
        })
    }

    /// The items that differ, in ascending identity order.
    #[must_use]
    pub fn differences(&self) -> &[ItemDifference<'a>] {
        &self.differences
    }

    /// What the comparison cannot show.
    #[must_use]
    pub fn limits(&self) -> &[ComparisonLimit] {
        &self.limits
    }

    /// Whether the comparison shows that nothing changed.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        self.differences.is_empty() && self.limits.is_empty()
    }
}
