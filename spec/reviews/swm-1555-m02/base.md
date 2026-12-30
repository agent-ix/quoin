---
id: SR-15550
title: "M02 base checklist"
type: SpecReview
analysis: base
scope: "spec/machines/design-approval.md; spec/events/E015.md; spec/events/E016.md; spec/events/E017.md; spec/events/E018.md; spec/events/E019.md; spec/events/E020.md; spec/events/E322.md; spec/events/E331.md"
review_set: all
---
## Summary

FAIL: the scoped Quire check passes, but strict corpus validation cannot resolve four canonical ix-board event declarations from the available corpus. No local event stub was added.

## Findings

| ID | Severity | Summary | Refs |
|---|---|---|---|
| FND-001 | high | The machine references E191, E192, E194 and E196, but none is declared in the selected canonical ix-board corpus. Keep the indexed links and resolve this through the owning event corpus. | M02; ix-board E191, E192, E194, E196 |
