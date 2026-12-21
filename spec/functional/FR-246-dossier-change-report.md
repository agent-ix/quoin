---
id: FR-246
title: "The dossier change report renders a release change report as a standalone document a reviewer outside the team can read"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-191"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-244"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-245"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-201"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-103"
    type: "references"
---

# FR-246: The dossier change report renders a release change report as a standalone document a reviewer outside the team can read

## Description

The working change report of [FR-244](./FR-244-release-change-report.md) is for the team's own reviewer, who can
open the snapshots and records it points to. A reviewer outside the team, such as an auditor, needs one document
that stands alone: it names both releases by commit, states every difference in full, says how each criterion's
evidence was obtained, and says which parts the tools did not check.

When `quoin dossier generate` selects `change-report` (document id `DOS-CHG`), the dossier renders that standalone
document from a change report. Its bytes are deterministic, so that the release owner can sign it: Engineering
Assurance places it in the release commit, where the signed release tag binds it
(`ix://agent-ix/engineering-assurance/FR-103`). Quoin does not sign it and does not claim it was signed.

## Inputs

- `--change-report <file>`: one `quoin.change-report/v1` JSON document of FR-244. The generator reads it through the
  same closed model FR-244 writes; it does not read the snapshots, the evidence store or git.
- `--version <V>`: the document version, as for the other dossier kinds ([FR-191](./FR-191-dossier-command.md)).

## Outputs

- `dossier/DOS-CHG.md`, with `# Release change report`, then `## Releases`, `## Scope of this report`,
  `## Change records`, `## Requirements and criteria`, `## Evidence and carry-forward`,
  `## Third-party components`, `## Vulnerabilities`, `## Anomalies`, `## Open findings`, then `## Gaps`.
- `## Releases` shows the previous and current baseline commits in full, the `as_of` instants, and the current
  snapshot's `previous_release` tag and commit.
- `## Scope of this report` states verbatim: `This report lists differences between two release snapshots. It states
  facts the tools recorded and makes no decision about the release. Whether the evidence is sufficient is decided by
  the named release owner.` It then states the `pairing` value of the source report.
- `## Evidence and carry-forward` lists each criterion with its FR-245 `class` and `reasons`, grouped by class in
  the order `needs_reverification`, `not_bound`, `carried_forward`, `reverified`.
- Every other section renders its FR-244 member in full, with no truncation and no "and N more".

## Behavior

- The document SHALL render the supplied change report without recomputing any member.
- If the report's `pairing` is `not_verified`, then the document SHALL produce the gap `pairing_not_verified` and be
  `incomplete`.
- If the report's `carry_forward` is `null`, then the document SHALL produce the gap `no_carry_forward` and be
  `incomplete`.
- Without `--change-report`, the document SHALL produce the gap `no_change_report` and be `incomplete`, not a usage
  error.
- A present but malformed change report SHALL be a source error, as for the other dossier kinds.
- The document SHALL name every list item in full, in the source order.
- The document SHALL NOT contain the sentence `This is a working report for internal review. It is not signed.`
- The document SHALL NOT state that it is signed, approved, accepted or ready.
- `export` SHALL accept `DOS-CHG` alone, and in a bundle SHALL place it after every other selected id, as FR-191
  orders later exportable kinds.
- Generating the document twice from the same inputs SHALL yield byte-identical files.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-246-AC-1 | From a fictional change report with `pairing` `verified` and a carry-forward classification, `generate --doc change-report` writes `dossier/DOS-CHG.md` with the headings in the stated order, both full baseline commits, the verbatim scope statement, and every item of every section, and reports it complete. | Test |
| FR-246-AC-2 | A change report with `pairing` `not_verified` yields `pairing_not_verified`; one with `carry_forward` `null` yields `no_carry_forward`; no `--change-report` yields `no_change_report`; each document is `incomplete` and is still written. | Test |
| FR-246-AC-3 | The evidence section groups criteria in the order `needs_reverification`, `not_bound`, `carried_forward`, `reverified`, with each criterion's reasons. | Test |
| FR-246-AC-4 | A change report with 300 changed criteria renders all 300 with no truncation marker. | Test |
| FR-246-AC-5 | The document does not contain the working-report sentence, nor the words signed, approved, accepted or ready outside copied record values. | Test |
| FR-246-AC-6 | Two generations from the same inputs are byte-identical; a bundle export places `DOS-CHG` after every other selected id. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md), [FR-244](./FR-244-release-change-report.md),
  [FR-245](./FR-245-carry-forward-of-unchanged-evidence.md).
- **Downstream**: `ix://agent-ix/engineering-assurance/FR-103` places the document in the release commit.
