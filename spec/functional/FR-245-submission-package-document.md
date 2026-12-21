---
id: FR-245
title: "The package document shows each section of a submission profile, what applies and what is missing"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-024"
    type: "satisfies"
  - target: "ix://agent-ix/quoin/FR-244"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-181"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-191"
    type: "extends"
  - target: "ix://agent-ix/quoin/StR-010"
    type: "traces_to"
---

# FR-245: The package document shows each section of a submission profile, what applies and what is missing

## Description

With `--submission`, `quoin dossier generate` and `check` compute every document the profile's sections name, in
profile order, and then the package document `DOS-PKG` (kind `submission-package`) from those in-memory results. The
package document is the reviewer's table of contents and the author's to-do list: one row per section, with the
section's applicability under the repository's context, each answering document and its status, and the client-provided
items still to supply.

Applicability comes from the source-profile evaluation of [FR-181](./FR-181-source-profile-evaluation.md), supplied as a
file with `--applicability <PATH>` (the JSON `quoin profile evaluate` prints, `source-profile-evaluation-v1`). Quoin
does not evaluate applicability again here, decide a documentation level, or judge whether a document is sufficient.

## Inputs

- The profile of [FR-244](./FR-244-submission-profile.md).
- The other selectors of [FR-191](./FR-191-dossier-command.md), passed to every selected generator unchanged.
- Optional `--applicability <PATH>`: a `source-profile-evaluation-v1` document.
- Optional `contextDecisions` mappings from the selected submission profile, comparing exact authored fields with exact
  values in the evaluation's `context` object.

## Outputs

- `<DIR>/DOS-PKG.md` with the profile `title` as its heading, a `Sections` table, a `Clauses not in this package`
  section, and the final `Gaps` section. With `--json`, a `DOS-PKG` entry in the report like every other document.

## Behavior

### Selection

- The run SHALL select every document kind named by any section, once, in order of first appearance in the profile.
- The run SHALL place `DOS-PKG` before the selected documents in its report and in `check` output.
- `DOS-PKG` SHALL be computed after every other selected document, from their in-memory results, and SHALL NOT read their files.

### Applicability

- A clause's outcome SHALL be read from the evaluation's set entry with the exact key, and from that entry's report row with the exact clause id.
- A section SHALL be `applies` when any of its clauses is `binding`, `does not apply` when all of its clauses are `not_binding`, and `undecided` otherwise.
- A section with no clauses SHALL be `applies`.
- Without `--applicability`, every section with clauses SHALL be `undecided` and the document SHALL carry one `no_applicability_input` gap.
- A clause whose set is `unavailable`, or whose id is absent from the set's report, SHALL count as unresolved and SHALL be reported as a `profile_clause_unresolved` gap naming the section and the clause.
- An `undecided` section SHALL carry a `section_applicability_undecided` gap naming the section, unless the document already carries `no_applicability_input`.
- An unreadable or invalid `--applicability` file SHALL be a source failure named `applicability` (exit 3).

### Section rows

- Each section row SHALL show the section id, title, applicability, the clause ids it answers (as `<authority>/<id>@<version> <clause>`), each answering document id with `complete` or `incomplete (<n> gaps)`, and each client-provided item id and status.
- A client-provided item SHALL be `supplied` only when its confirmation path is a regular file at the confirmed revision, one captured current `HEAD`, and the checkout; the revision is an ancestor of that captured `HEAD`; no later commit changes the path; and the index and checkout bytes and file mode match the captured commit. The package SHALL show the repository path and full commit revision. The check SHALL refuse a run if `HEAD` changes during it. This status records provenance only: it SHALL NOT imply that Quoin substantively verified the content or accepted an exception.
- For a section that `applies` or is `undecided`, each answering document that is incomplete SHALL add one `section_document_incomplete` gap naming the section and the document id; each client-provided item without a valid confirmation SHALL add one `client_item_unconfirmed` gap naming the section and the item id. A missing revision or path, a moved path, a symlink, a different file or mode, a staged or unstaged change, an unavailable Git check, or any later commit that changes the path SHALL leave the item unconfirmed. Restoring old bytes does not renew confirmation; the profile must be updated to a commit after the restoration has been reviewed.
- An `approval-trail` document SHALL be incomplete when a record named by an applicable or undecided section's
  `approvalRecords` is missing a trail; the section's document status and `DOS-PKG` gap SHALL expose that missing
  record as incomplete. A `does not apply` section contributes no expected approval records and SHALL NOT be made
  incomplete by their absence.
- Each section's approval document cell SHALL be computed from gaps for the records in that section's own
  `approvalRecords` scope. A missing record in one applicable section SHALL NOT make another applicable section's
  approval document cell incomplete when that section's declared record has a complete trail.
- For a section that `does not apply`, no gap SHALL be reported, and the row SHALL still be shown.

### Coverage

- For each clause set the profile names and the evaluation evaluated, every `binding` clause that no section names SHALL be listed under `Clauses not in this package` and reported as a `clause_not_in_package` gap naming the clause. A profile can thus be checked against the sets it claims to cover.

### Shared rules

- The package SHALL write clause ids only, never clause titles or text, whatever the evaluation carries.
- The package SHALL be deterministic: two runs over the same inputs give byte-identical files.
- The FR-245 gap kinds SHALL follow `design_relation_dropped` in the FR-191 order: `no_applicability_input`, `profile_clause_unresolved`, `section_applicability_undecided`, `section_document_incomplete`, `client_item_unconfirmed`, `clause_not_in_package`. The context-decision gap kinds SHALL follow the entire existing FR-191 order.
- `DOS-PKG` SHALL use the run's `--version`.
- For every declared `contextDecisions` mapping, Quoin SHALL compare each mapped authored source-record field with the
  exact evaluation context value for its dimension. Missing values on either side SHALL add `context_decision_missing`;
  unequal present values SHALL add `context_decision_mismatch`. Each gap SHALL name both the document/source-record field
  and the source-profile context dimension, preserving their exact values when present. Quoin SHALL NOT infer or
  normalize a value. Any such gap makes `DOS-PKG` incomplete, including during export.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-245-AC-1 | With a profile naming `stub-b` then `stub-a`, `generate --submission` writes `DOS-PKG`, `DOS-STUB-B` and `DOS-STUB-A`, and the JSON report lists them in that order. | Test |
| FR-245-AC-2 | A section whose clauses are all `not_binding` in the evaluation is shown as `does not apply` and adds no gap even when its document is incomplete. | Test |
| FR-245-AC-3 | A section with one `binding` clause and an incomplete document adds exactly one `section_document_incomplete` gap naming the section and the document id. | Test |
| FR-245-AC-4 | Without `--applicability`, the document carries one `no_applicability_input` gap and every section with clauses reads `undecided`. | Test |
| FR-245-AC-5 | A clause id the evaluation does not hold adds `profile_clause_unresolved` naming the section and clause. | Test |
| FR-245-AC-6 | A `binding` clause of a named set that no section lists is shown under `Clauses not in this package` and adds `clause_not_in_package`. | Test |
| FR-245-AC-7 | An evaluation file that is not `source-profile-evaluation-v1` exits 3 naming the source `applicability`, and writes nothing. | Test |
| FR-245-AC-8 | Two runs give byte-identical `DOS-PKG`, and `check` reports `matches` on the second. | Test |
| FR-245-AC-9 | With two applicable approval sections expecting separate records and only the first trail supplied, the first section's approval cell is complete and the second is incomplete; DOS-APPR and DOS-PKG are incomplete. | Test |
| FR-245-AC-10 | A missing record from a non-applicable approval section does not make DOS-APPR, DOS-PKG, or another section incomplete. | Test |
| FR-245-AC-11 | A mapped context decision matches only on exact authored and evaluation values; either missing side and both unequal-value directions each produce a DOS-PKG gap naming both sources, and a successful signed export leaves DOS-PKG incomplete. | Test |
| FR-245-AC-12 | A client item is shown as supplied with its path and commit version only when the confirmed revision and one unchanged current repository snapshot contain the same regular file and no later commit changes the path; missing, moved, symlinked, staged, changed, restored, or uncheckable attachments retain `client_item_unconfirmed`, and unrelated index flags do not affect the check. Supplied provenance is separate from accepted exceptions and substantive verification. | Test |

## Dependencies

- **Upstream**: [FR-244](./FR-244-submission-profile.md), [FR-181](./FR-181-source-profile-evaluation.md), [FR-191](./FR-191-dossier-command.md).
- **Downstream**: [FR-246](./FR-246-submission-package-export.md).
