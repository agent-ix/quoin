---
id: FR-299
title: "Report the role independence of a release from a project's records"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-007"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-004"
    type: "references"
---

# FR-299: Report the role independence of a release from a project's records

## Description

`quoin role-independence <DOCUMENT>` SHALL read one `release_roles` document of a project, the
`independence_policy` that the document references and the approval trails that the user names,
and SHALL print the report of the crate `agent-ix-role-independence` (FR-503 of
`agent-ix/spec-objects-safety`). The rules, the roles, the levels and the findings are those of
the policy and the crate. Quoin adds none of its own.

## Inputs

- `DOCUMENT`: the `release_roles` document, below the folder `spec/` of the scope.
- `--scope DIR`: the repository that holds the records. The default is the current directory.
- `--trail FILE`, repeatable: one `engineering-assurance.approval-trail-result/v1` document.
- `--release-history FILE`: one `engineering-assurance.release-history/v1` document, the change
  records merged since the previous release.
- `--module DIR`, repeatable: the exact module roots. Without it Quoin finds the modules as for
  [FR-004](./FR-004-resolve-config-root.md).
- `--json`: print JSON. `--strict`: fail when the outcome is not `met`.

## Outputs

- Standard output: the report as text, or with `--json` the report of the crate as JSON.
- The text names the two documents, the outcome, each item with its holders, approvals, rules and
  findings, and the sources of the rules. It says that the report does not state that a person is
  independent.
- Exit status 0 with a report. With `--strict`, exit status 1 when the outcome is not `met`; the
  report is printed first. Exit status 2 and no report when the inputs are refused.

## Behavior

- The policy SHALL be the target of the one relationship of the type `references` in the
  frontmatter of the document. The target is the `id` of the policy, or an `ix://` address of this
  repository that ends in that `id`. Exactly one `independence_policy` document below `spec/` SHALL
  have it.
- Both records SHALL be what `quire extract --semantic` gives for the two documents.
- The command SHALL refuse its inputs, and print no report, when a document fails validation or
  extraction, is not of the expected type, is not below `spec/`, or when the policy reference does
  not name exactly one policy. A row that cannot be read is never left out of a report.
- When the crate refuses the inputs because they contradict each other, the command SHALL print
  the error code of the crate, in the form `repeated_trail`, and its message.
- The command SHALL refuse a document of the two that has a table row in a section of the record
  outside the one table of that section, or a table with the columns of a record key in a section
  that its type does not declare.
- The command SHALL refuse its inputs when another `release_roles` document below `spec/` has the
  same product and release, without regard to case and spacing, and name both documents.
- The command SHALL print each finding under the code the crate gives it.
- For each approval that a role names, the command SHALL give no report unless all of this holds:
  the record is stored below `spec/evidence/change-assurance/records/<id>/` of the scope
  (`record_not_stored`); the `record_digest` of a supplied trail of the record is the digest of its
  newest stored revision (`record_digest_mismatch`, with both digests); a release history is
  supplied (`release_history_missing`); and it lists the record at that newest revision
  (`approval_not_in_release`).
- The command reads files only. It runs no program, verifies no signature and writes nothing.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-299-AC-1 | For a project with a release record, the rail policy that the module ships and complete trails, `quoin role-independence` exits 0 and prints the outcome `met` as text, and with `--json` the report of the crate, also with `--strict`. | Test |
| FR-299-AC-2 | A release in which the author verified their own work is `not_met` with the finding `same_person`; `--strict` exits 1 after the report, and without it the exit status is 0. | Test |
| FR-299-AC-3 | A role without a holder, an unknown person, an absent trail and an incomplete trail each give their finding and the outcome `missing`, never `met`, and `--strict` exits 1. | Test |
| FR-299-AC-4 | The findings `approval_not_standing`, `person_contradicted`, `role_without_rules` and `spelling_unclear` are printed as text and as JSON. | Test |
| FR-299-AC-5 | Two trails for one record give exit status 2, no report and the code `repeated_trail`. | Test |
| FR-299-AC-6 | A document with a row that fails validation, a document that references no policy or two, and a reference that names no policy give exit status 2 and no report. | Test |
| FR-299-AC-7 | A default installation declares `release_roles` and `independence_policy`: the pin of `spec-objects-safety` in `default-modules.yaml` is a release or commit that holds them. | Test |
| FR-299-AC-8 | A trail over an older revision of a record or over a made-up digest, and an approval of a record that is not stored, give exit status 2 and no report; the message for a digest names both digests. | Test |
| FR-299-AC-9 | An approval without a release history, or whose record and newest revision the history does not list, gives exit status 2 and no report, as does a history of another protocol. | Test |
| FR-299-AC-10 | A table row after a blank line in a record section of either document, and a table with the columns of a record key in an undeclared section, give exit status 2 and no report. | Test |
| FR-299-AC-11 | A second `release_roles` document for the same product and release gives exit status 2, no report and both document names; one for another release does not. | Test |

## Dependencies

- **Upstream**: `agent-ix/spec-objects-safety` FR-501 to FR-503 define the records and the report;
  `agent-ix/engineering-assurance` FR-043 produces the approval trails and FR-052 the release
  history;
  [FR-004](./FR-004-resolve-config-root.md) selects the config root.
