---
id: MP-251
title: Commands that fail on a bad argument never fail silently
type: MeasurementPlan
status: active
owner: quoin-maintainers
stage: gate
metric: nfr003.silent_failure_rate
definition_version: nfr003.silent-failure-v1
ground_truth_kind: mechanical
statistical_design:
  population: the same command x error-class pairs as MP-250
  sampling: complete census of the pairs, each class enumerated from the binary's own help text
  repetitions: 1
  estimator: proportion
  population_exempt: the denominator is the command and error-class pairs the built binary's help describes, enumerated at run time rather than listed in this plan
  error_model: none; each pair is probed once against the real binary and the outcome is read directly from its exit status and streams
  uncertainty: none; a complete census of the enumerated pairs, not a sample
  decision_rule:
    comparator: le
    threshold: 0.0
negative_controls:
  - kind: suppressed-observation
    description: the pairs are enumerated from the binary's help at run time, so whoever runs the probes cannot choose a convenient subset
relationships:
  - target: ix://agent-ix/quoin/NFR-003
    type: measures
  - target: ix://agent-ix/quoin/FR-131
    type: references
---

# Commands that fail on a bad argument never fail silently

Measures NFR-003-M-2: silent or partial-output failures.

## Decision Use

Decide whether any command answers an invalid invocation with success, with no
message, or with output on stdout that a caller could mistake for a result.

## Population

The same pairs as MP-250.

## Measure Definition

Each pair is probed as in MP-250. It matches (is a defect) when the process
exits zero, writes nothing to stderr, or writes anything to stdout. The value is
defective pairs over pairs examined, definition `nfr003.silent-failure-v1`; the
target is none.

## Collection Procedure

As MP-250: the same probe outcome, read for the opposite property.

## Interpretation

0% means no probed failure is treated as success, left without a message, or
accompanied by output on stdout. A value above 0% lists the ids that do: the
per-class tests (TC-3700 to TC-3706) name them. Partial output after a later
failure inside a command is not probed here.
