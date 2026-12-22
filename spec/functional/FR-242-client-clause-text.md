---
id: FR-242
title: "A person adds clause text from their own licensed copy, kept under the user config root and shown only to them"
type: FR
relationships:
  - target: "ix://agent-ix/quire-rs/FR-102"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-004"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-137"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-139"
    type: "references"
---

# FR-242: A person adds clause text from their own licensed copy, kept under the user config root and shown only to them

## Description

A clause set that carries no text (`rights.text: none`) gives the clause ids,
applicability and expected outputs of a source whose text cannot ship. A person
who holds a licensed copy of that source can add each clause's title and text
from it as a quire-rs clause text overlay ([quire-rs FR-102](ix://agent-ix/quire-rs/FR-102)).
Quoin starts the overlay file, keeps it under the user config root
([FR-004](./FR-004-resolve-config-root.md)) and shows it to that person. No
report, document or record Quoin writes ever reads an overlay.

Commands:

- `quoin clauses text init --set <authority/id@version>` writes an overlay for an
  installed set with `rights.text: none`, listing every clause id in set order
  with empty `title` and `text`, at
  `<IX_HOME>/clause-text/<authority>/<id>@<version>.yaml`.
- `quoin clauses text show --set <key> [--clause <id>]` prints each clause id
  with the overlay's title and text, marking clauses that have none.
- `quoin clauses text check --set <key>` reports overlay entries for unknown
  clause ids and clauses that still have no text, without printing any text.

## Rationale

Teams record evidence against a clause they need to read. The licensed copy
belongs to the person or organization that bought it, so the text stays on their
machine. Keeping it out of every report means a teammate or CI job without the
overlay gets the same results, and no export, dossier or commit can carry it.

## Behavior

- `init` SHALL refuse a set that is not installed, naming the key.
- `init` SHALL refuse a set whose `rights.text` is not `none`, naming the key.
- `init` SHALL refuse when the resolved overlay path, or any ancestor of it,
  contains a `.git` entry, using the FR-137 work-tree walk.
- `init` SHALL refuse to overwrite an existing overlay file.
- `show` and `check` SHALL read the overlay only from the user config root path
  above.
- `check` SHALL NOT print any title or text.
- Every failure message SHALL name clause ids and set keys only, never overlay
  title or text.
- `dossier discharge`, `dossier discharge --rmm`, `dossier profile evaluate`,
  `dossier generate`, dossier export and every evidence or record writer
  SHALL NOT read an overlay.
- Quoin SHALL NOT write an overlay anywhere other than the user config root path
  above.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-242-AC-1 | With a synthetic `example.invalid` text-free set installed in a temp `IX_HOME`, `init` writes the overlay at the stated path listing every clause id in set order with empty fields, and exits 0. | Test |
| FR-242-AC-2 | `init` exits non-zero for a set that is not installed, a set with `rights.text: original`, an `IX_HOME` inside a git work tree, and an existing overlay; each leaves the file system unchanged. | Test |
| FR-242-AC-3 | After text is added to two clauses, `show` prints both with their text and marks every other clause as having none; `show --clause` prints one clause. | Test |
| FR-242-AC-4 | `check` reports an entry for an unknown clause id and the count of clauses without text, and its output contains none of the fixture's text sentinel. | Test |
| FR-242-AC-5 | For the same repository, `discharge --rmm` and `profile evaluate` produce byte-identical output with and without the overlay present, and neither output contains the text sentinel. | Test |
| FR-242-AC-6 | A generated and exported dossier contains none of the text sentinel. | Test |

## Constraints

Fixtures SHALL be original synthetic content with `example.invalid` authorities. No
real publication name, clause identifier or text appears in the repository.

## Dependencies

- **Upstream**: quire-rs FR-102 (`load_text_overlay`, `apply_text_overlay`); [FR-004](./FR-004-resolve-config-root.md); [FR-137](./FR-137-detect-and-place-licensed-packs.md) for the work-tree walk.
