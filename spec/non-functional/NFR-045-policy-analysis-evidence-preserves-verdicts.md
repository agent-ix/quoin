---
id: NFR-045
title: "Policy-analysis evidence never claims more than the analyzer reported"
type: NFR
quality_attribute: reliability
relationships:
  - target: "ix://agent-ix/quoin/FR-276"
    type: constrains
---

# NFR-045: Policy-analysis evidence never claims more than the analyzer reported

## Statement

Quoin SHALL preserve the distinction between a proved property, a
counterexample, an analysis failure, an unavailable run, a timeout, and output
that the classifier does not recognize.

## Scope

- Applies to the `cedar-analysis` adapter and its mapping to existing run
  evidence, including the immutable result companion at the FR-030 analysis
  report path.
- It does not claim human acceptance of a policy change or proof outside the
  exact question and environment the producer ran.

## Rationale

A symbolic result is evidence only for its exact question and environment.
Treating an error or unrecognized output as a pass would overstate the source.

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Non-`holds` verdicts mapped to `Pass` | 0 | 0 | Test |
| Unknown verdicts rounded to pass or fail | 0 | 0 | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-045-AC-1 | Only `holds` maps to `Pass`; `does_not_hold` maps to `Fail`; `analysis_failed`, `unavailable`, and `timed_out` map to `Error`; `unrecognized_output` creates no RunEntry. The retained source result preserves all six exact verdicts after the store is closed and reopened. | Test |
| NFR-045-AC-2 | No entry claims a requirement pass when its source question has no trace ids. | Test |
| NFR-045-AC-3 | No result or evidence entry claims that a person accepted a policy change. | Inspection |

## Verification

Run the adapter against generated valid results for every verdict, then against
unknown verdicts and malformed documents. Record one result with all six
verdicts, close and reopen the evidence store, then inspect the paired result
document and RunRecord. Confirm the source document retains each exact verdict,
only `holds` produces `Pass`, and `unrecognized_output` produces no entry.

## Dependencies

- **Upstream**: [FR-276](../functional/FR-276-record-policy-analysis-results-as-evidence.md).
