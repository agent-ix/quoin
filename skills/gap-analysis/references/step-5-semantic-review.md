# Semantic Review (conditional)

**Goal**: Go beyond presence and traceability to *meaning* — for each requirement↔test↔code
triple, judge whether they actually agree. This is the expensive, judgment-heavy pass.

## When it runs

The reviewer often runs unattended, with no user to ask, so the request and the diff decide:

- Run it when the caller asks for it, or when the diff changes behaviour behind a tagged
  criterion. Limit it to those criteria, or to the ones the caller names.
- Otherwise skip it and record `Semantic review: skipped` in the SpecReview `## Coverage`.

The rule is the same in both modes: a planless run can have a semantic review, and a
plan-assisted run does not get one for free.

## What to judge (per requirement)

For each requirement (FR/US/StR) whose criteria triggered this step, with its tagged test(s) (from
[matrix verification](step-3-matrix-verification.md)) and the code it governs (from the
[reverse-gap step](step-4-underspecified-code.md)), assess three axes:

1. **(a) Test validates intent** — does the test actually check the *behavior the
   requirement describes*, including its acceptance criteria, or only an incidental/trivial
   aspect? A test tagged `FR-007-AC-1` that asserts something unrelated to AC-1 fails here.
2. **(b) Test exercises the code** — does the test run the real implementation, or is it
   hollow? Reuse the reverse-gap step's **test-stub / coverage-inflation** heuristics:
   no assertions, weak-only assertions (`is not None`, `isinstance`), mock-everything
   (no real code path), import-only, circular-mock-of-a-stub.
3. **(c) Code matches intent** — does the implementation actually do what the requirement
   says (semantics, edge cases, error behavior), or has it drifted?

Each failing axis → a finding:
- `high` — test does not validate intent **or** does not exercise code (false confidence),
  or code contradicts the requirement.
- `medium` — partial validation, meaningful edge cases unchecked, minor drift.

`Refs` = `FR-xxx` + test path + `path::symbol`.

## How to run it (thoroughness)

Fan out for breadth and independence — **one subagent per FR (or per cohesive area)**, each
returning a structured verdict per axis. Then aggregate the findings. This keeps each
judgment focused and lets many run concurrently. For a small scope, a single pass is fine.

## Output of this step

Per-requirement semantic findings (axis a/b/c failures) with `Refs`, plus a note for
`## Coverage` that semantic review ran and over how many requirements.

## Notes

- Keep verdicts evidence-based: quote the requirement clause, the assertion, and the code
  line that justify the finding. Avoid speculative "looks wrong" calls.
