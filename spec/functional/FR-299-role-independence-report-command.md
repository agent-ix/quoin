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
- `--evidence FILE`: write a typed `role_independence_report` record for a
  `met` result, with references and SHA-256 digests of the validated
  `release_roles` and `independence_policy` source files. The record includes
  the extracted semantic source inputs and approval trails used for the report
  so a consumer can recompute its result. The command SHALL refuse to write
  this record for a `missing` or `not_met` result.

## Outputs

- Standard output: the report as text, or with `--json` the report of the crate as JSON.
- `--evidence FILE`: a Quire `role_independence_report` record containing the
  report, semantic source inputs, approval trails, and source paths and
  digests. It is written only when the report outcome is `met`; the command
  SHALL not overwrite an existing file.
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
- The command SHALL account for each line of the two documents: a line that looks like record data
  is a row that extraction delivered to the report, or the document is refused with the number of
  the line. This holds in every place, also in a code block, a comment and a quote. A line looks
  like record data when it is
  - in a section of the record: the line directly below its table, unless it is blank, a heading, a
    quote or a comment; a line that starts or ends with a pipe; a further table; or a line with as
    many cells as the table has columns, or with more when it does not end like a sentence.
    Extraction refuses the first as a row outside every table (quire-rs FR-010), also when it ends
    like a sentence;
  - in any other section: a table in which two headers name columns of one record table, in any
    order and with any other header, or whose only header is the only column of one; a line outside
    a table with a pipe at both ends and as many cells as a record table has columns; or a line
    without them that has a value of the record in its column;
  - in any section: a line of an HTML table.
- A row of a table that extraction did not deliver can give a role in other columns. The command
  SHALL compare the parts of each of its cells, divided at a comma, a semicolon, a slash, an
  ampersand, `<br>` and the word `and`. A value of the record is divided in the same way. A cell
  has the value when parts of the cell that are next to each other hold, together and in order, the
  words of the value, whether or not the cell and the value are divided at the same places. When
  one cell has a person or an identity of `## People`
  and another cell has a role of `## Roles`, `## Roles` has to have a delivered row with that
  person and that role, and with the item when the row names an item of `## Items`; else the
  command SHALL refuse its inputs with the number of the line, the person and the role. A row that
  agrees with `## Roles`, and a table without a person or without a role, are accepted.
- A pipe in a sentence is no row: the command SHALL accept a text with a pipe in a code span. It
  SHALL accept a text with another pipe, which is at neither end, when the text has fewer cells
  than the table of its section, when it has more and ends like a sentence, and when it ends like a
  sentence in a section that is not of the record.
- The command SHALL refuse its inputs when another `release_roles` document below `spec/` has the
  same product and release, and name both documents. Case, spacing, hyphens, a `v` or a word such
  as `release` before the number and a last `.0` make no other release.
- The command SHALL refuse its inputs, and name the file, when a file below `spec/` that does not
  load can be such a document: it cannot be read, or it has a damaged frontmatter or none and names
  the type or has the sections of the record. A document whose type or object is another spelling of
  `release_roles` is refused too.
- The command SHALL print each finding under the code the crate gives it.
- For each approval that a role names, the command SHALL give no report unless all of this holds:
  the record is stored below `spec/evidence/change-assurance/records/<id>/` of the scope
  (`record_not_stored`); the `record_digest` of a supplied trail of the record is the digest of its
  newest stored revision (`record_digest_mismatch`, with both digests); a release history is
  supplied (`release_history_missing`); it lists no higher revision of the record than the newest
  stored one (`stored_record_outdated`, with both revisions); and it lists the record at that
  newest revision (`approval_not_in_release`).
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
| FR-299-AC-10 | Record data that extraction does not deliver gives exit status 2, no report and the number of its line, in either document: a row after a blank line, a comment, a `#12` line or a commented heading, above the header, without outer pipes, a sentence with as many cells as the table, in a code block, and a table with the columns of a record table elsewhere, also with more, fewer, reordered or bold headers and after a code block that holds another fence. A table with other headers that gives a person a role which `## Roles` does not state gives the same, with the line, the person and the role. | Test |
| FR-299-AC-11 | A second `release_roles` document for the same product and release gives exit status 2, no report and both document names, also when it writes `v2.4.0` for `2.4.0`; one for another release does not. | Test |
| FR-299-AC-12 | A sentence with a pipe above or below a table of the record, in a code span, with fewer cells than the table, or with more and the end of a sentence, and a table with other columns in another section that gives nobody a role which `## Roles` does not state leave the report as it is. | Test |
| FR-299-AC-13 | A second `release_roles` document that is not UTF-8, has a damaged or unclosed frontmatter or a misspelt type gives exit status 2, no report and its name; a README without frontmatter does not. | Test |
| FR-299-AC-14 | A release history that lists a higher revision of an approval record than the newest stored one gives exit status 2, no report and both revisions. | Test |
| FR-299-AC-15 | With `--evidence FILE`, a `met` report writes a valid typed `role_independence_report` that cites the validated release_roles and independence_policy paths and SHA-256 digests, and includes the extracted source inputs and approval trails used to calculate the report. A consumer can recompute the exact report from those inputs. A `missing` or `not_met` report writes no evidence file and returns its full report; an existing output is never overwritten. | Test |

## Dependencies

- **Upstream**: `agent-ix/spec-objects-safety` [FR-501](ix://agent-ix/spec-objects-safety/FR-501) to [FR-503](ix://agent-ix/spec-objects-safety/FR-503) define the records and the report;
  `agent-ix/engineering-assurance` [FR-043](ix://agent-ix/engineering-assurance/FR-043) produces the approval trails and [FR-052](ix://agent-ix/engineering-assurance/FR-052) the release
  history;
  [FR-004](./FR-004-resolve-config-root.md) selects the config root.
