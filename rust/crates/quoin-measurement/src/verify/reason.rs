// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The checker's verdict and reason-code vocabulary (quoin FR-108-AC-5).
//!
//! Split from [`super`] so the checker stays under this crate's module-size
//! ceiling. Codes are the API: add members, never rename or reuse one.

/// The checker's answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Verdict {
    /// The rule holds on data the checker could check, with nothing wrong.
    Accept,
    /// The data contradicts itself, the plan, the rule or the claim.
    Reject,
    /// Nothing wrong was found, but the data cannot support a verdict.
    Inconclusive,
}

impl Verdict {
    /// Every verdict, in declaration order.
    pub const ALL: [Self; 3] = [Self::Accept, Self::Reject, Self::Inconclusive];

    /// The stable wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Reject => "reject",
            Self::Inconclusive => "inconclusive",
        }
    }

    /// Recover a verdict from its wire spelling.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.as_str() == value)
    }
}

/// Why the checker did not accept. Each reason implies one verdict,
/// [`Reason::verdict`]; codes are the API and are never renamed or reused.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub enum Reason {
    /// The plan states no `statistical_design.decision_rule`.
    NoDecisionRule,
    /// The plan states no `statistical_design.estimator`.
    NoEstimator,
    /// The plan's estimator is `proportion` and it declares neither a
    /// `statistical_design.population_set` nor a `population_exempt` reason
    /// (PLAT-1401): its denominator is whatever a producer counted.
    PopulationSetUndeclared,
    /// No stored collection measured the plan under its definition.
    NoCollections,
    /// An observation carries no measured value.
    NoValue,
    /// No `population`, `examined` or `complete`; no `matched` under a
    /// `proportion` or `count` estimator; or no `repetitions` when the plan
    /// requires more than one.
    PopulationUnstated,
    /// The population states `complete: false`.
    PopulationIncomplete,
    /// The population examined nothing, under a plan with no
    /// `minimum_population` (under one, it is below the minimum).
    PopulationEmpty,
    /// The plan declares `paired_run` and fewer than two collections measured
    /// it (FR-132-AC-10).
    PairedRunUnpaired,
    /// The plan declares `paired_run` and its latest two collections cannot be
    /// compared (FR-132-AC-11).
    PairedRunIncomparable,
    /// The plan declares `paired_run` and its latest two collections hold
    /// fewer comparable slices than `minimum_pairs`, or a slice without a
    /// value (FR-132-AC-11).
    PairedRunInconclusive,
    /// A baseline rule has no earlier usable run to compare against.
    NoPrior,
    /// The candidate, or the prior a `prior-collection` rule compares
    /// against, is tied in intake order with another run.
    OrderUnattested,
    /// An earlier revision of the plan's document could not be read as a plan,
    /// so nobody can say whether the definition changed there without a
    /// `definition_version` bump (FR-108-AC-26).
    DefinitionHistoryUnreadable,
    /// A deleted or edited collection yields no plan id, so no plan can be ruled
    /// out (FR-108-AC-29).
    CollectionUnattributed,
    /// A `constant-predictor` baseline needs per-item answers by answer
    /// family, which no collection carries.
    ConstantPredictorRowsAbsent,
    /// A `constant-predictor` baseline's item observations (PLAT-1016) are
    /// unusable: one lacks a non-empty `item_id`, `family` or `expected`,
    /// states a `contested` that is not an array of strings, or repeats
    /// another's `item_id`. The baseline is not computed from the rest.
    ConstantPredictorRowsMalformed,
    /// A `constant-predictor` baseline's item observations (PLAT-1016) do not
    /// number the governed observation's own `population.examined`: they are
    /// not the population the rate was measured over.
    ConstantPredictorRowsMismatch,
    /// A `constant-predictor` baseline needs the plan's own
    /// `statistical_design.answer_families` (PLAT-1020) to hold the item rows'
    /// grouping against, and the plan states none.
    ConstantPredictorFamiliesUnstated,
    /// A `constant-predictor` baseline's item rows carry a `family` the plan's
    /// `answer_families` does not declare (PLAT-1020): the producer grouped
    /// differently than the plan, so the baseline is not computed.
    ConstantPredictorFamilyUnexpected,
    /// A family the plan's `answer_families` declares has no item row
    /// (PLAT-1020): the producer dropped it, or merged it into another family.
    ConstantPredictorFamilyMissing,
    /// The rule's baseline is `external-reference`: engineering-assurance
    /// defines it as a per-dimension value the calling checker resolves from
    /// a source outside the plan at evaluation time (PLAT-1032). Quoin has no
    /// such source wired in, so the baseline is never computed here.
    ExternalReferenceUnsupplied,
    /// Engineering-assurance could not evaluate the rule on these numbers.
    RuleNotEvaluable,
    /// A `proportion` observation's unit is not a fraction (`percent of …`,
    /// or anything else not spelled `fraction` or `fraction of …`).
    UnitUnsupported,
    /// A slice an earlier run measured under this definition is absent from
    /// the candidate.
    SliceMissing,
    /// A collection of the candidate's subject and scope that is not before
    /// it in intake order carries no observation of the plan.
    ObservationMissing,
    /// In a protected series, a run — the candidate or an earlier one —
    /// recorded no protected apparatus (PLAT-975).
    ApparatusUnrecorded,
    /// The plan's rule states an `interval_level` and the candidate's
    /// observation states no `interval` (EA-26, FR-108-AC-12).
    IntervalUnstated,
    /// The plan declares `paired_run` and its latest two collections violate
    /// the relation in at least one slice (FR-132-AC-8).
    PairedRunDiffers,
    /// The rule does not hold for the candidate's estimate.
    RuleNotMet,
    /// A stored `value` disagrees with the estimate recomputed from its
    /// `matched` and `examined`.
    ValueDisagreesWithRows,
    /// `examined` is below the plan's `minimum_population`.
    PopulationBelowMinimum,
    /// `repetitions` is below the plan's.
    RepetitionsShort,
    /// `examined`, `matched` or `repetitions` is not a whole number, or
    /// `matched` exceeds `examined`.
    PopulationMalformed,
    /// A listed `examined_ids` or `matched_ids` id is outside the plan's
    /// declared `population_set` (PLAT-110).
    PopulationOutsideSet,
    /// The observation did not examine every id of the plan's declared
    /// `population_set` (PLAT-110).
    PopulationPartial,
    /// Under a plan whose rule states an `interval_level`, a run — the
    /// candidate or an earlier one — states an `interval` that does not
    /// satisfy FR-044-AC-10 (EA-26, FR-108-AC-12).
    IntervalMalformed,
    /// The candidate's `interval` level is below the rule's `interval_level`
    /// (EA-26, FR-108-AC-12).
    IntervalLevelShort,
    /// A regressed run with the candidate's own apparatus preceded it.
    RerunUntilPass,
    /// An earlier run under this definition recorded a different protected
    /// apparatus than the candidate: the apparatus changed without the
    /// `definition_version` bump engineering-assurance FR-024 requires
    /// (PLAT-975). That run is not a usable baseline.
    ApparatusEdit,
    /// The claimed verdict is not the checker's.
    ClaimedVerdictDisagrees,
    /// A collection that measured this plan was added to the store and later
    /// removed, so it no longer appears among the runs counted — detected
    /// from the store's git history, not from anything a producer states
    /// (PLAT-985).
    CollectionDeleted,
    /// A collection's stored file was edited by a commit after the one that
    /// first added it — detected from the store's git history (PLAT-985).
    CollectionEdited,
    /// The plan's objective, estimator, decision rule or protected apparatus
    /// changed between two committed revisions that share a
    /// `definition_version` (engineering-assurance FR-021's
    /// `definition_change_without_version_bump`).
    DefinitionChangedWithoutVersionBump,
}

impl Reason {
    crate::all_variants::all_variants! {
        /// Every reason, in declaration order, generated with an exhaustive
        /// `match` so a variant missing from the list is a compile error.
        ///
        /// The enum's *declaration* order carries meaning: [`Reason`] derives
        /// [`Ord`], and `verify` sorts a verdict's `reasons` by it, so declaration
        /// order is the wire order. Place a new reason beside the ones it belongs
        /// with rather than at the end.
        Reason:
        NoDecisionRule,
        NoEstimator,
        PopulationSetUndeclared,
        NoCollections,
        NoValue,
        PopulationUnstated,
        PopulationIncomplete,
        PopulationEmpty,
        PairedRunUnpaired,
        PairedRunIncomparable,
        PairedRunInconclusive,
        NoPrior,
        OrderUnattested,
        DefinitionHistoryUnreadable,
        CollectionUnattributed,
        ConstantPredictorRowsAbsent,
        ConstantPredictorRowsMalformed,
        ConstantPredictorRowsMismatch,
        ConstantPredictorFamiliesUnstated,
        ConstantPredictorFamilyUnexpected,
        ConstantPredictorFamilyMissing,
        ExternalReferenceUnsupplied,
        RuleNotEvaluable,
        UnitUnsupported,
        SliceMissing,
        ObservationMissing,
        ApparatusUnrecorded,
        IntervalUnstated,
        PairedRunDiffers,
        RuleNotMet,
        ValueDisagreesWithRows,
        PopulationBelowMinimum,
        RepetitionsShort,
        PopulationMalformed,
        PopulationOutsideSet,
        PopulationPartial,
        IntervalMalformed,
        IntervalLevelShort,
        RerunUntilPass,
        ApparatusEdit,
        ClaimedVerdictDisagrees,
        CollectionDeleted,
        CollectionEdited,
        DefinitionChangedWithoutVersionBump,
    }

    /// The stable wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoDecisionRule => "no_decision_rule",
            Self::NoEstimator => "no_estimator",
            Self::PopulationSetUndeclared => "population_set_undeclared",
            Self::NoCollections => "no_collections",
            Self::NoValue => "no_value",
            Self::PopulationUnstated => "population_unstated",
            Self::PopulationIncomplete => "population_incomplete",
            Self::PopulationEmpty => "population_empty",
            Self::PairedRunUnpaired => "paired_run_unpaired",
            Self::PairedRunIncomparable => "paired_run_incomparable",
            Self::PairedRunInconclusive => "paired_run_inconclusive",
            Self::PairedRunDiffers => "paired_run_differs",
            Self::NoPrior => "no_prior",
            Self::OrderUnattested => "order_unattested",
            Self::DefinitionHistoryUnreadable => "definition_history_unreadable",
            Self::CollectionUnattributed => "collection_unattributed",
            Self::ConstantPredictorRowsAbsent => "constant_predictor_rows_absent",
            Self::RuleNotEvaluable => "rule_not_evaluable",
            Self::UnitUnsupported => "unit_unsupported",
            Self::SliceMissing => "slice_missing",
            Self::ObservationMissing => "observation_missing",
            Self::ApparatusUnrecorded => "apparatus_unrecorded",
            Self::IntervalUnstated => "interval_unstated",
            Self::RuleNotMet => "rule_not_met",
            Self::ValueDisagreesWithRows => "value_disagrees_with_rows",
            Self::PopulationBelowMinimum => "population_below_minimum",
            Self::RepetitionsShort => "repetitions_short",
            Self::PopulationMalformed => "population_malformed",
            Self::PopulationOutsideSet => "population_outside_set",
            Self::PopulationPartial => "population_partial",
            Self::IntervalMalformed => "interval_malformed",
            Self::IntervalLevelShort => "interval_level_short",
            Self::RerunUntilPass => "rerun_until_pass",
            Self::ApparatusEdit => "apparatus_edit",
            Self::ClaimedVerdictDisagrees => "claimed_verdict_disagrees",
            Self::CollectionDeleted => "collection_deleted",
            Self::CollectionEdited => "collection_edited",
            Self::DefinitionChangedWithoutVersionBump => "definition_changed_without_version_bump",
            Self::ConstantPredictorRowsMalformed => "constant_predictor_rows_malformed",
            Self::ConstantPredictorRowsMismatch => "constant_predictor_rows_mismatch",
            Self::ConstantPredictorFamiliesUnstated => "constant_predictor_families_unstated",
            Self::ConstantPredictorFamilyUnexpected => "constant_predictor_family_unexpected",
            Self::ConstantPredictorFamilyMissing => "constant_predictor_family_missing",
            Self::ExternalReferenceUnsupplied => "external_reference_unsupplied",
        }
    }

    /// Recover a reason from its wire spelling.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|known| known.as_str() == value)
    }

    /// Whether a run before the candidate carrying this reason still counts
    /// against the candidate: only evidence of tampering does. An earlier
    /// run that fell short of the plan is excluded from baselines and
    /// otherwise left in the past.
    #[must_use]
    pub const fn carries_from_history(self) -> bool {
        matches!(
            self,
            Self::ValueDisagreesWithRows | Self::PopulationMalformed | Self::IntervalMalformed
        )
    }

    /// The verdict this reason forces: a contradiction rejects, missing
    /// evidence leaves the question open.
    #[must_use]
    pub const fn verdict(self) -> Verdict {
        match self {
            Self::NoDecisionRule
            | Self::NoEstimator
            | Self::PopulationSetUndeclared
            | Self::NoCollections
            | Self::NoValue
            | Self::PopulationUnstated
            | Self::PopulationIncomplete
            | Self::PopulationEmpty
            | Self::PairedRunUnpaired
            | Self::PairedRunIncomparable
            | Self::PairedRunInconclusive
            | Self::NoPrior
            | Self::OrderUnattested
            | Self::DefinitionHistoryUnreadable
            | Self::CollectionUnattributed
            | Self::ConstantPredictorRowsAbsent
            | Self::ConstantPredictorRowsMalformed
            | Self::ConstantPredictorRowsMismatch
            | Self::ConstantPredictorFamiliesUnstated
            | Self::ConstantPredictorFamilyUnexpected
            | Self::ConstantPredictorFamilyMissing
            | Self::ExternalReferenceUnsupplied
            | Self::RuleNotEvaluable
            | Self::UnitUnsupported
            | Self::SliceMissing
            | Self::ObservationMissing
            | Self::ApparatusUnrecorded
            | Self::IntervalUnstated => Verdict::Inconclusive,
            Self::PairedRunDiffers
            | Self::RuleNotMet
            | Self::ValueDisagreesWithRows
            | Self::PopulationBelowMinimum
            | Self::RepetitionsShort
            | Self::PopulationMalformed
            | Self::PopulationOutsideSet
            | Self::PopulationPartial
            | Self::IntervalMalformed
            | Self::IntervalLevelShort
            | Self::RerunUntilPass
            | Self::ApparatusEdit
            | Self::ClaimedVerdictDisagrees
            | Self::CollectionDeleted
            | Self::CollectionEdited
            | Self::DefinitionChangedWithoutVersionBump => Verdict::Reject,
        }
    }
}
