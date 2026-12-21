---
id: FR-246
title: "A submission export bundles the package document first and the documents in profile order"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-024"
    type: "satisfies"
  - target: "ix://agent-ix/quoin/FR-244"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-245"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-191"
    type: "extends"
  - target: "ix://agent-ix/quoin/StR-010"
    type: "traces_to"
---

# FR-246: A submission export bundles the package document first and the documents in profile order

## Description

`quoin dossier export --submission <NAME>` exports the same documents as `generate --submission <NAME>`, as one bundle
whose title and id come from the profile, with `DOS-PKG` first and every other document in profile order. Everything
else about export stays as [FR-191](./FR-191-dossier-command.md) states: commit then export, currency checks, the
release chain and approvals.

## Behavior

- `DOS-PKG` has `document_kind` `submission-package`, which the `DossierDocument` frontmatter contract (spec-artifacts-process FR-018) must accept before `quire export` takes it.

- With `--submission`, `export` SHALL run `quire export` once with `DOS-PKG` first and then the selected documents in order of first appearance in the profile, not in the fixed dossier order.
- With `--submission`, `export` SHALL pass `--bundle-title` with the profile `title` and `--bundle-id` with the profile `bundleId`.
- With `--submission`, the FR-191 currency checks SHALL apply to `DOS-PKG` as to every other document: a missing, stale or uncommitted `DOS-PKG` fails before `quire export` starts.
- `export` SHALL NOT refuse a submission because `DOS-PKG` or another document is `incomplete`.
- A supplied `--approval <PATH>` SHALL be passed unchanged to Quire as FR-191 requires. Quire owns approval processing;
  a successful Quire export SHALL NOT change Quoin's generated document status or remove a DOS-PKG gap.
- Without `--submission`, `export` SHALL behave exactly as FR-191 states.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-246-AC-1 | With a profile naming `stub-b` before `stub-a`, `export --submission` invokes `quire export` once with `DOS-PKG`, `DOS-STUB-B`, `DOS-STUB-A` in that order. | Test |
| FR-246-AC-2 | The invocation carries `--bundle-title` equal to the profile `title` and `--bundle-id` equal to its `bundleId`. | Test |
| FR-246-AC-3 | A stale `DOS-PKG` makes `export` exit 1 without starting `quire export`. | Test |
| FR-246-AC-4 | With a context-decision mismatch and a supplied `--approval` input, Quoin forwards the path unchanged, a successful Quire export produces its output, and DOS-PKG remains incomplete. | Test |

## Dependencies

- **Upstream**: [FR-244](./FR-244-submission-profile.md), [FR-245](./FR-245-submission-package-document.md), [FR-191](./FR-191-dossier-command.md).
