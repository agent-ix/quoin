---
id: FR-243
title: "Related clauses beside the requirements mapping matrix, from crosswalks, never counted as discharge"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-101"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-135"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-140"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-181"
    type: "references"
---

# FR-243: Related clauses beside the requirements mapping matrix, from crosswalks, never counted as discharge

## Description

Installed modules carry crosswalks, inline in clause sets and as crosswalk sets
([quire-rs FR-101](ix://agent-ix/quire-rs/FR-101)). Quoin SHALL show them in two
places, and in neither does a crosswalk change any clause's state.

1. `quoin crosswalk list [--set <key>] [--json]` lists every crosswalk entry of the
   installed modules from the engine's `crosswalk_index`, each with its from and
   to clause, its relation in its own vocabulary, its origin, and its resolution
   (`available`, `unavailable`, `unknown-clause`) from `resolve_crosswalk_set`.
2. `quoin discharge --rmm` and `--rmm --pack` gain a **Related clauses** section
   after each matrix. For each clause of that matrix that has crosswalk entries
   into another set evaluated in the same run, it lists the related clause, the
   relation, the origin, and the related clause's own Compliance value from its
   own matrix. Entries into sets not evaluated in the run are listed as
   `not evaluated`.

The section heading states that related clauses are shown for reading and never
count toward the clause's state.

## Rationale

A team answering several sources at once records evidence once and needs to see
where it may also bear on another source. Showing the related clause's own state
lets a reviewer follow the link without the tool deciding that one clause's
evidence closes another. A crosswalk is someone's mapping, not a fact about the
evidence.

## Behavior

- The matrix rows, Compliance values, Evidence and Tailoring cells SHALL be
  unchanged by the presence or absence of any crosswalk.
- A Related clauses entry SHALL carry the relation exactly as the crosswalk states
  it, with no translation between vocabularies.
- When no clause of a matrix has an entry, the section SHALL read `No related
  clauses`.
- The JSON form of the matrix SHALL carry the section as a separate
  `relatedClauses` member, so `requirements-mapping-v1` consumers that ignore it
  read the matrix unchanged.
- `crosswalk list` SHALL exit 0 when entries are `unavailable` or
  `unknown-clause`, and report them.
- Neither output SHALL contain clause text, clause titles or crosswalk rationales
  from a crosswalk set whose `rights.text` is `licensed`; such entries show their
  clause ids and relation only.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-243-AC-1 | With two synthetic `example.invalid` sets and a crosswalk set between them installed in a temp `IX_HOME`, `crosswalk list --json` returns every row with relation, origin and `available` on both sides. | Test |
| FR-243-AC-2 | A row naming a clause id absent from its target set is listed with `unknown-clause`; with the target set removed, its rows are listed `unavailable`; both runs exit 0. | Test |
| FR-243-AC-3 | `discharge --rmm --pack` over both sets shows a Related clauses section after each matrix, listing the related clause with its own Compliance value. | Test |
| FR-243-AC-4 | The matrix table and the `requirements-mapping-v1` matrix members are byte-identical with and without the crosswalk set installed. | Test |
| FR-243-AC-5 | With a `subset_of` row whose source clause is undischarged and whose target clause is `Compliant`, the source clause stays `Not compliant - undischarged`. | Test |
| FR-243-AC-6 | With the crosswalk set marked `rights.text: licensed`, neither output contains the fixture's rationale sentinel. | Test |

## Constraints

Fixtures SHALL be original synthetic content with `example.invalid` authorities. No
real publication name, clause identifier or mapping appears in the repository.

## Dependencies

- **Upstream**: quire-rs FR-101 (`crosswalk_index`, `resolve_crosswalk_set`); [FR-135](./FR-135-requirements-mapping-matrix-view.md); [FR-140](./FR-140-pack-requirements-mapping-report.md).
- **Downstream**: [FR-195](./FR-195-dossier-rmm-content.md) may render the same section in `DOS-RMM`; not required here.
