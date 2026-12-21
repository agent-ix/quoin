---
id: FR-264
title: "Suggest mappings from crosswalks for a person to confirm or reject; a suggestion never counts as evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-243"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-173"
    type: "references"
  - target: "ix://agent-ix/spec-objects-security/FR-014"
    type: "references"
---

# FR-264: Suggest mappings from crosswalks for a person to confirm or reject; a suggestion never counts as evidence

## Description

Tracked by Linear PLAT-2407. A team that has mapped a control to one
standard's clause should see which clauses of other installed sets the
crosswalks relate it to, and be able to add that mapping in one step. This
requirement builds the first part of FR-243, `quoin crosswalk list`, from the
crosswalks the installed clause sets carry inline (quire-rs 0.71 has no
separate crosswalk sets), and adds suggestions that a person confirms or
rejects.

A crosswalk is someone's mapping, not a fact about the evidence. A suggestion
is text. A confirmed suggestion becomes an ordinary row of the record's
`## Mappings` table, which then needs its own evidence and its own attested
discharge fact (FR-173) before any clause counts as discharged.

## Inputs

- `--module <dir>` (repeatable): the module roots, loaded together as an
  installed set; without it, the modules under `$IX_HOME/filament/modules`.
- `crosswalk list [--set <key>] [--json]`.
- `crosswalk suggest [--repo <dir>] [--scope <dir>] [--json]`.
- `crosswalk confirm --record <file> --set <key> --clause <id>`.
- `crosswalk reject [--repo <dir>] --record <id> --set <key> --clause <id>
  --by <name> --reason <text>`.

## Behavior

- `list` SHALL report every crosswalk entry of the loaded clause sets with its
  origin set, source and target clause, relation in its own vocabulary, and
  resolution: `available`, `unavailable` (target set not loaded) or
  `unknown-clause`. It exits 0 whatever the resolutions (FR-243).
- An entry from a set whose `rights.text` is `licensed` SHALL carry no
  rationale.
- `suggest` SHALL read every record under the scope whose `## Mappings` table
  has `Set` and `Clause` columns, and for each mapping and each `available`
  crosswalk whose source or target is that clause, suggest the clause at the
  other end, unless the record maps it already or a rejection names that
  record, set and clause.
- `confirm` SHALL append one row with the set and clause to the record's
  Mappings table, or add a `## Mappings` section with a Set and Clause header
  when the record has none, and SHALL refuse a mapping the record already
  holds (`crosswalk.already_mapped`) and a value holding `|`, a backtick or a
  line break.
- `reject` SHALL keep the rejection, with who and why, in
  `spec/evidence/crosswalk/rejected.json`, replacing an earlier rejection of
  the same record, set and clause, and SHALL refuse an empty name or reason.
- No command SHALL write a discharge fact, change a matrix or count a
  crosswalk toward any clause's state.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-264-AC-1 | Suggestions go in both directions of a crosswalk and skip clauses the record already maps and rejected ones; `list` gives `available`, `unknown-clause` and `unavailable`. | Test |
| FR-264-AC-2 | Confirming appends a row to an existing table or adds the section, leaves the rest of the record unchanged, is refused when repeated, and the confirmed clause is no longer suggested. | Test |
| FR-264-AC-3 | A rejection is written to the repository with who and why, read back, and stops its suggestion; an empty name is refused. | Test |

## Not yet built

FR-243's second part, the Related clauses section after each matrix of
`quoin discharge --rmm` and `--rmm --pack`, with each related clause's own
compliance value, is not built here.
