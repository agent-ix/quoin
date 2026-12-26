---
id: FR-304
title: "Refuse evidence older than the maximum age of its suite"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-115"
    type: "requires"
---

# FR-304: Refuse evidence older than the maximum age of its suite

## Description

A suite MAY declare a maximum evidence age. When the newest run of such a suite
is older than that age, `quoin evidence audit` and `quoin matrix` SHALL show the
evidence as too old, and SHALL NOT count the criterion as healthy. A store whose
suites declare no maximum age is audited as if this requirement did not exist.

## Inputs

An optional section of `spec/evidence/suites.md`, beside the `## Suites` table:

```markdown
## Evidence Age

| Suite | Maximum Age |
|-------|-------------|
| SUITE-001 | 30 days |
```

A maximum age is a positive whole number followed by `day` or `days`. A day is
86400 seconds.

## Behavior

- The age of a run or a scan SHALL be the time from its recorded timestamp to the
  time at which the command runs. Neither command takes another reference time.
- A run or a scan SHALL be too old when its age is greater than the maximum. One
  whose age equals the maximum, or whose timestamp is later than the reference
  time, is within it. One whose timestamp cannot be read SHALL be too old,
  because it cannot be shown to be within the maximum.
- The age SHALL be that of the suite's newest recorded run and newest recorded
  scan, those that the auditor judges (FR-032). A scan of a bound suite is judged
  also when a run of another bound suite is within its maximum. For a criterion
  with a mutation floor, the newest run of a suite that measured a bound suite is
  judged by its own maximum age too.
- When a run or a scan that a bound criterion rests on is too old, the auditor
  SHALL emit one finding of kind `expired-evidence` and high severity for the
  criterion, for the first such suite in bytewise order. The finding SHALL name
  the suite, whether a run or a scan is too old, its timestamp and the maximum
  age. The criterion SHALL NOT be healthy.
- The auditor SHALL report a failed or missing run as `stale-evidence` (FR-032),
  and not as `expired-evidence`.
- `quoin matrix` SHALL give the criterion the evidence status `stale`, unless a
  finding that outranks `stale-evidence` applies (FR-115).
- A change assurance receipt SHALL give an `expired-evidence` finding the reason
  of a `stale-evidence` finding.
- A run is recorded and bound as before, whatever its age.
- A section that cannot be read SHALL stop the audit with an error that names the
  fault: no table, other columns, a value of another form, a suite named twice,
  or a suite that the `## Suites` table does not list. A limit is never dropped
  without a word.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-304-AC-1 | For a suite with a maximum age, a passing run whose age is at most the maximum leaves the criterion healthy in `quoin evidence audit` and `bound` in `quoin matrix`. | Test |
| FR-304-AC-2 | A passing run older than the maximum yields one `expired-evidence` finding that names the suite, the run timestamp and the maximum, the criterion is not healthy, and `quoin matrix` gives it the status `stale`. | Test |
| FR-304-AC-3 | With no `## Evidence Age` section, or for a suite that the section does not list, a run of any age is judged as before. | Test |
| FR-304-AC-4 | A section with no table, other columns, a value that is not a positive number of days, a suite named twice or a suite that `## Suites` does not list stops the audit with an error that names the fault. | Test |
| FR-304-AC-5 | For a criterion with a mutation floor, a mutation run older than the maximum age of its suite yields `expired-evidence`. | Test |
| FR-304-AC-6 | For a criterion with a fresh passing run and a clean scan older than the maximum age of the scan's suite, the audit yields `expired-evidence` that names the scan, and the criterion is not healthy. | Test |

## Dependencies

- [FR-030](./FR-030-evidence-store.md): the store holds the suite registry and the run records.
- [FR-032](./FR-032-evidence-auditor.md): the auditor judges the runs and reports the finding.
- [FR-115](./FR-115-evidence-backed-test-matrix.md): the matrix shows the evidence status.
