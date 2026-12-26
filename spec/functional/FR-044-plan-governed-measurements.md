---
id: FR-044
title: "Plan-governed measurement store"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-043"
    type: "extends"
---

# FR-044: Plan-governed measurement store

## Description

Quoin SHALL persist one complete measurement producer invocation as one atomic
collection in the existing evidence store. Every observation SHALL resolve to
an active authored `MeasurementPlan` with the same definition version; an
unplanned measurement is refused rather than stored as an untyped number.

Quoin SHALL compare collections for compatibility before exposing a delta.
[Dossier FR-044](ix://agent-ix/dossier/FR-044) governs presentation of plans,
current state, gaps, provenance, comparisons, and series.

## Rationale

The Tier-1 benchmark previously appended a benchmark-specific JSONL envelope.
It preserved history but could not answer which plans governed the values,
could not serve other producers, and could not render current QA state. A bare
delta across changed definitions is confident misinformation.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-044-AC-1 | A collection carries schema and collection identity, subject, scope, tool identity/version, timestamp, environment, observations with definition version and units, and attached raw evidence. Every observation resolves to an active plan or the write is refused naming the metric. | Test |
| FR-044-AC-2 | A producer invocation lands by one same-directory atomic rename after validation. A partial or invalid invocation leaves no collection, and writing identical bytes for the same id is idempotent. | Test |
| FR-044-AC-3 | Comparison refuses changed definitions and incomplete populations with actionable reasons; surfaces tool and population movement; reports a missing metric as `not_computed`; and emits no quality verdict or severity. | Test |
| FR-044-AC-4 | The shared measurement report projection is deterministic across repeated reads of the same store. It preserves active plans, unmeasured plans as `not_computed`, dimensional observations, corpus gaps, producer provenance, and factual attention items. The attention items include the operational records that [FR-060](./FR-060-operational-evidence-intake-report.md) names, so an empty list is no all-clear for evidence that the report withholds. | Test |
| FR-044-AC-5 | Withdrawn: the Tier-1 update runner and pre-plan JSONL path were removed at the native cutover; this identifier is not reused. | Withdrawn |
| FR-044-AC-6 | Withdrawn: required a per-entry check on `verificationStack.artifacts`. Nothing of that kind remains; the artifact list is checked under FR-044-AC-13 (id not reused). | Withdrawn |
| FR-044-AC-7 | A `MeasurementPlan`'s `ground_truth_kind`, `statistical_design.minimum_population` and `statistical_design.repetitions` are read when present; a kind other than `human-labelled`, `agent-labelled` or `mechanical`, a count that is not a whole number from 1 to 4,294,967,295, or a `statistical_design` that is not an object refuses the plan load as `QM-PLAN-INVALID`, naming the member. When the governing plan declares `minimum_population`, intake of a new collection refuses each `measured` observation whose `population.examined` is below it as `QM-POPULATION-BELOW-MINIMUM`, and each `measured` observation stating no `population.examined` as `QM-POPULATION-UNSTATED`; a population equal to the minimum is admitted. Under such a plan, a stated `population.examined` must be a whole number of at least 0 and a stated `population` must be an object; any other stated value is refused as `QM-POPULATION-MALFORMED`, naming the member and the value, and a negative count is malformed rather than below the minimum. Each finding names the metric with its dimensions, the plan, and the minimum. Population findings accumulate with every other intake finding: the refusal carries the population code when every finding shares it, and `QM-COLLECTION-INVALID` otherwise, with each population finding leading with its own code. A plan stating none of these members loads and admits exactly as before. | Test |
| FR-044-AC-8 | The shared measurement report and portfolio projections preserve the plan's authored `ground_truth_kind` when it is present. A plan without that value leaves the field absent. | Test |
| FR-044-AC-9 | An observation's `population` may state `repetitions`, the number of repeated runs that produced it. A stated `population.repetitions` must be a whole number of at least 1, whatever the governing plan declares; any other stated value — a quoted number, a fraction, a negative, an object — is refused as `QM-POPULATION-MALFORMED`, naming the member and the value. When the governing plan declares `statistical_design.repetitions`, intake of a new collection refuses each `measured` observation whose stated `population.repetitions` is below it as `QM-REPETITIONS-SHORT`, naming the metric with its dimensions, the plan, the runs performed and the runs required; a count equal to the requirement is admitted. When the plan requires more than one repetition, a `measured` observation stating no `population.repetitions` is refused as `QM-POPULATION-UNSTATED`, naming that member; when it requires one, or declares no `statistical_design`, an unstated count is admitted. These findings accumulate as FR-044-AC-7 states. Stored `repetitions` stays in the observation's `population` exactly as retained. Dossier FR-044 specifies presentation of that member. | Test |
| FR-044-AC-10 | An observation may state an `interval` (engineering-assurance FR-021-AC-13). Intake of a new collection refuses, whatever the governing plan declares, a stated `interval` that does not deserialize as engineering-assurance's `Interval`, that has a `value` outside `[lower, upper]`, or that is on a `not_computed` observation, as `QM-INTERVAL-MALFORMED`, naming the metric with its dimensions, the member and the value. Quoin states no second copy of `Interval`'s own rules. There is no standard-error member: a producer states an interval. No `schemaVersion` changes: the member is optional, a reader that does not know it ignores it, and stored bytes are preserved. Findings accumulate as FR-044-AC-7 states. | Test |
| FR-044-AC-11 | When the governing plan's `statistical_design.decision_rule` declares `interval_level`, intake of a new collection refuses each `measured` observation of the plan's own metric stating no `interval` as `QM-INTERVAL-UNSTATED`, and each stating an `interval` whose `level` is below the plan's `interval_level` as `QM-INTERVAL-LEVEL-SHORT`, each naming the metric with its dimensions, the plan, and the level stated and required; a `level` equal to or above the plan's is admitted. A stated `interval` that is malformed raises `QM-INTERVAL-MALFORMED` only, never the other two. A `not_computed` observation, and a `constant-predictor` item row (FR-108-AC-10, admitted under its governed metric's plan as one graded item, not a population), is not held to either. Under a plan declaring no `interval_level` an `interval` is admitted and no interval finding is raised for its absence. Quoin computes no interval for any estimator: for `proportion` and `count` too, a missing interval is refused and never derived from `population`. Findings accumulate as FR-044-AC-7 states. | Test |
| FR-044-AC-12 | Every measurement report projection that carries an observation, including current rows and series, preserves the stored `interval` verbatim when present. The fixed graph partition projects state, value, unit, shape, and reason. The Dossier CLI consumes those projections. | Test |
| FR-044-AC-13 | `verificationStack.artifacts` is a non-empty list of unique artifact names with no digest, and a collection states no `configDigest`, `lockDigest` or `executableDigest`. When a collection is written, each name is resolved as a repository-relative path: a name that is not a safe relative path refuses the write as `QM-ARTIFACT-NAME-UNSAFE`; a symlink at any component of the path, or an entry that is neither a regular file nor absent, refuses it as `QM-ARTIFACT-UNREADABLE`, naming the artifact and the component. A name with no filesystem entry anywhere along its path is an artifact label and stays admitted, but is recorded, sorted, as the collection's `verificationStack.unverifiedArtifacts`; a collection with nothing unverified states no such member. Dossier FR-044 specifies presentation of each unverified artifact beside the collection's provenance. A refused write leaves no collection. Nothing is hashed: whether an artifact changed between two collections is asked of git (FR-110). | Test |
| FR-044-AC-14 | A new collection states `verificationStack.buildProfile` as one of `debug`, `release` or `undeclared`, and intake records the stated profile exactly, never rewriting it to `release`; an absent or unknown profile refuses the write. `undeclared` is the producer saying it did not declare its build (the campaign runner launches arbitrary processes and states it). A profile label makes no claim about optimisation, qualification or release suitability. Retained records that state `release`, `debug` or no profile decode unchanged. | Test |
| FR-044-AC-15 | Comparing two collections whose `verificationStack.buildProfile` differs (an unstated profile differs from any stated one) is `incomparable` with a blocking `profile_changed` reason and no delta, unless the governing plan states `cross_profile_comparison: true`; then the comparison stands and carries a non-blocking `profile_stratified` reason naming both profiles. A plan that does not state the member, or states a non-boolean, is respectively treated as not permitting it, or is refused as `QM-PLAN-INVALID`. The portfolio comparison applies the same rule. The quoin-measurement-graph attestation accepts every profile intake accepts (FR-044-AC-14). | Test |

## Constraints

- Comparability and policy are separate; this layer emits no merge verdict.
- A population change remains visible beside any numeric delta.
- Raw producer output stays attached and is never transcribed into authored Markdown.
- No second evidence store, QA artifact type, or finding vocabulary is introduced.

## Dependencies

- FR-030 defines the evidence-store integrity and atomic-write behavior reused here.
- FR-043 defines the finding-shaped analysis consumed by the report.
- The separately installed private engineering-assurance module defines
  `AssuranceProfile` and `MeasurementPlan`; Quoin's public default installer
  does not fetch it.
