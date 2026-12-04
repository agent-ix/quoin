---
id: FR-238
title: "Skills write every review to one location under one file-name pattern"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-028"
    type: "depends_on"
---

# FR-238: Skills write every review to one location under one file-name pattern

## Description

Each quoin skill that emits a `SpecReview` shall write it to the `reviews/`
directory at the repository root, under the single file name
`YYYY-MM-DD-<slug>-<analysis>.md`, so that an author, a validator and a reader
find every review in one place regardless of which skill produced it.

## Inputs

- The skill's `SKILL.md` and its reference files
- The repository's README

## Outputs

- A `SpecReview` at `reviews/YYYY-MM-DD-<slug>-<analysis>.md`, where the date
  has a four-digit year and `<analysis>` is the skill's `analysis` value

## Behavior

- Every skill shall name `reviews/YYYY-MM-DD-<slug>-<analysis>.md` as the path
  it writes and validates.
- No skill shall name `spec/reviews/`, `spec/analysis/` or a two-digit-year
  review file name as a place to write a review.
- The README shall name only skills that exist under `skills/` and only
  `quoin` commands that are not deprecated.

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-238-CON-1 | A skill SHALL NOT write a review outside `reviews/`. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-238-AC-1 | Every review path a skill names matches `reviews/YYYY-MM-DD-<slug>-<analysis>.md`; no skill names `spec/reviews/`, `spec/analysis/` or `reviews/YY-MM-DD-` as a review location. | Test |
| FR-238-AC-2 | Every slash command the README names is a skill under `skills/`. | Test |
| FR-238-AC-3 | The README names no deprecated `quoin plugin` command. | Test |

## Dependencies

- **Upstream**: [FR-028](./FR-028-generate-property-tests-from-criteria.md) writes a `SpecReview` under the same location.
