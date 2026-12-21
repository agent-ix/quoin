---
id: FR-265
title: "List a submission's missing, unconfirmed and stale items and plan their tracker issues"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-260"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-248"
    type: "references"
---

# FR-265: List a submission's missing, unconfirmed and stale items and plan their tracker issues

## Description

Tracked by Linear PLAT-2410. A workflow engine (FR-248) runs a check of each
submission on a schedule or on a record change event (FR-247) and keeps one
tracker issue open for each item a person still has to supply, confirm or
refresh. `quoin dossier evidence-check` SHALL read the submission's
`quoin dossier check --submission ... --json` report and, optionally, a
`quoin impact --json` report (FR-260), turn each gap into an item with a stable
key, and compare the items with the open issues the engine passes in.

Quoin makes no network call. The engine performs the planned actions in the
tracker (Linear first). The n8n flow that does so is not part of this
requirement.

Nothing here supplies or confirms an item: an item leaves the list only when
the report stops listing it.

## Inputs

- `--submission NAME`: the submission profile name.
- `--report FILE`: the check report; each document's `gaps` list with
  `gap_kind`, `subject` and `detail`.
- `--impact FILE` (optional): the impact report; its clauses whose `evidence`
  is `stale` or `missing` become items.
- `--open FILE` (optional): a JSON list of `{key, id}`, one per tracker issue
  the engine found open, keyed by the issue's key line.

## Outputs

A `quoin.evidence-check/v1` JSON result with:

- `items`: kind (`missing`, `unconfirmed` for `client_item_unconfirmed`,
  `stale` for a gap kind containing `stale`), document, gap kind, subject,
  detail, title and key (SHA-256 of source, document, gap kind, subject and
  detail).
- `actions`: `open` with title and body for each item with no open issue; the
  body ends with the line `quoin-evidence-key: <key>`. `close` with the issue
  id for each open issue whose key no item has.

## Acceptance Criteria

1. Each report gap becomes one item of the matching kind, and each impact
   clause whose evidence is stale or missing becomes one item.
2. The same inputs give the same keys, and each open action's body carries the
   submission name and its key line.
3. An item with an open issue gets no action; an open issue whose key no item
   has gets a close action with its id.
4. A report without a documents list, an impact report without a clauses list,
   or an open-issues list with unknown fields is refused with
   `evidence_check.bad_input`.
