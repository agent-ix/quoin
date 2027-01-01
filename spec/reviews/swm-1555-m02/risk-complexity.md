---
id: SR-15555
title: "M02 risk and complexity analysis"
type: SpecReview
analysis: risk-complexity
scope: "spec/machines/design-approval.md; spec/events/E015.md; spec/events/E016.md; spec/events/E017.md; spec/events/E018.md; spec/events/E019.md; spec/events/E020.md; spec/events/E322.md; spec/events/E331.md"
review_set: all
---
## Summary

The revised model keeps one actor and event alternative per transition record, at most one canonical Quoin output and one indexed cross-repository output per row, and separate guards for mutually exclusive alternatives. T10 publishes canonical E019 plus indexed E192; T12 publishes canonical E018.

## Findings

| ID | Severity | Summary | Refs |
|---|---|---|---|
| FND-001 | low | No additional risk finding. | M02 operating_contract; Transitions |
