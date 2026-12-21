---
id: FR-260
title: "List the clauses and the stale or missing evidence a change between two revisions reaches"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-247"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-133"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-135"
    type: "references"
  - target: "ix://agent-ix/spec-objects-security/FR-014"
    type: "references"
---

# FR-260: List the clauses and the stale or missing evidence a change between two revisions reaches

## Description

Tracked by Linear PLAT-2408. Change impact from trace links shows which
requirements and tests a change touches, and record change events (FR-247)
show which records changed. Neither says which clauses of an installed clause
set the change reaches, or which stored evidence for those clauses now
predates the change. `quoin impact` SHALL answer both for any two revisions,
for changes to code and to records such as a governance policy, a control or
a procedure.

The report lists what a person has to look at again. It decides no
compliance, changes no stored fact, and reads no crosswalk.

## Inputs

- `--repo <dir>`, the checkout (default `.`). Its evidence store is read from
  the work tree (`spec/evidence`, FR-133).
- `--base <rev>` and `--head <rev>` (default `HEAD`).
- `--scope <dir>`, the directory that holds the records (default `spec`).
- `--repository <owner/name>`, written into the report when given.
- `--json`, to emit the report as canonical JSON instead of Markdown.

## Outputs

- Markdown by default: the records reached, each with why, and one row per
  clause reached with its evidence state, attestation time, the evidence to
  run again and the records that map it.
- With `--json`, one canonical JSON object with `schema` set to
  `quoin.change-impact/v1`, the repository, the full base and head commit
  ids, `changed_at` (the head commit's committer time in UTC), `records` in id
  order and `clauses` in set and clause order.

## Behavior

- Quoin SHALL resolve both revisions to full commit ids and refuse a revision
  that does not resolve, with `impact.unknown_revision` and no report.
- A file is a record when its frontmatter has a string `id` and a string
  `type` (FR-247's rule). Content is read from the two commits, never from the
  work tree, except the evidence store.
- **Seeds.** A record under the scope whose file differs between the two
  revisions is reached as `created`, `changed` or `removed`, whether its
  frontmatter or only its body changed.
- **Changed files outside the scope.** A changed file outside the scope
  reaches every record whose id it names, at either revision, as a whole token
  (ASCII letters, digits, `_`, `-` and `.`), or as a token of the form
  `<id>-AC-<digits>`, which is how trace tags name acceptance criteria. Such a
  record is reached as `named_in_changed_file` with the files that name it.
  Files over 1 MiB or not UTF-8 are skipped.
- **Citing records.** A record whose `relationships` list has a `target`
  naming a reached record (the part after the last `/`) is reached as `cites`,
  with the record it cites, and the walk repeats from it until no new record
  is reached. Only the head revision's relationships are walked.
- **Clauses.** The clauses a reached record maps are the rows of its
  `## Mappings` table, read by the column headings `Set` and `Clause`
  (spec-objects-security FR-014). For a seed, the rows at both revisions are
  used, so a mapping the change removed is still listed.
- **Evidence state.** For each clause, Quoin SHALL read the stored discharge
  facts of its set (FR-133) and give the clause one state:
  - `missing`: no fact is stored for the clause.
  - `stale`: the fact's `attestedAt` is earlier than `changed_at`, or either
    time cannot be compared. Its evidence references are listed as the
    evidence to run and attest again.
  - `attested_after_change`: the fact was attested at or after `changed_at`.
  - `unreadable`: the set key is not `authority/id@version`, or the store
    refused the set's facts; the reason is shown.
- The report SHALL NOT state that a clause is compliant or not compliant,
  carry a score, or read or show any crosswalk.
- Every value in the Markdown report SHALL go through one inline escape, so a
  record id, path or reference cannot split a row or start a link.
- The command SHALL write nothing to the repository, and two runs over the
  same revisions and store SHALL produce identical output.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-260-AC-1 | A change to a governance policy's body reaches the policy as `changed`, a control that cites it as `cites` with the policy as `via`, and the clause that control maps; an unrelated control and its clause are not reached. | Test |
| FR-260-AC-2 | A change to a code file holding the trace tag `FR-001-AC-1` reaches `FR-001` as `named_in_changed_file` with that file, and the control that cites `FR-001`, with both their clauses. | Test |
| FR-260-AC-3 | A `## Mappings` table is read by its `Set` and `Clause` headings in any column order; a control whose mapping row is removed by the change still lists that clause. | Test |
| FR-260-AC-4 | With a stored fact attested before the head commit, one attested after it and none for a third clause, the clauses are `stale` with the fact's evidence references, `attested_after_change` and `missing`. | Test |
| FR-260-AC-5 | Two runs give identical Markdown and JSON, the work tree is unchanged, and the Markdown carries no compliance verdict. | Test |
| FR-260-AC-6 | An unresolvable revision is refused with `impact.unknown_revision`. | Test |

## Constraints

Fixtures SHALL use `example.invalid` authorities and original synthetic
content.

## Dependencies

- **Upstream**: [FR-247](./FR-247-report-record-change-events.md) (the record
  rule), [FR-133](./FR-133-discharge-facts-in-the-evidence-store.md) (stored
  facts).
- **Downstream**: a pull request check (PLAT-2372), the merge gate (EA-286)
  and the evidence checker (PLAT-2410) can read the JSON report.
