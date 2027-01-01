---
id: SR-15553
title: "M02 dependency analysis"
type: SpecReview
analysis: dependency
scope: "spec/machines/design-approval.md; spec/events/E015.md; spec/events/E016.md; spec/events/E017.md; spec/events/E018.md; spec/events/E019.md; spec/events/E020.md; spec/events/E322.md; spec/events/E331.md"
review_set: all
---
## Summary

FAIL: local M02-owned event files validate, while the selected cross-repository corpus lacks declarations for four external ix-board IDs retained as indexed references.

## Findings

| ID | Severity | Summary | Refs |
|---|---|---|---|
| FND-001 | high | No stubs were authored. The canonical corpus used for the strict run contains E044, E085 and E329 but not E191, E192, E194 or E196. | M02 event relationships; ix-board corpus |
