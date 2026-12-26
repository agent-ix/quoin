---
id: FR-283
title: "Refuse a strict audit that cannot see the project's requirements"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-005"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-037"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-004"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-212"
    type: "references"
---

# FR-283: Refuse a strict audit that cannot see the project's requirements

## Description

An audit compares evidence with the criteria that the loaded modules recognize in
the project's documents. When a module that defines criteria is missing, the audit
does not see those criteria, and "0 findings" says nothing about them.
`quoin evidence audit` looks at every criterion that the documents state and that
no loaded module recognizes. It says which ones they are, and with `--strict` it
fails when a missing default module can be the reason.

A project without criteria keeps its answer. So does a project whose criteria the
loaded modules recognize, without some of the default modules. A person with a
complete installation, who also writes rows of a type of their own, passes and sees
what was not audited.

## Inputs

- The modules that the engine loaded, and whether it found them by itself.
- The default modules of this build, and the install registry.
- The documents under `spec/`, and the criteria recognized in them.
- The evidence bindings of the store.

## Outputs

- One diagnostic on stderr for each condition of the Behavior section that holds.
- The same sentences in the text report. In the JSON report, the member
  `requirementsNotSeen` holds the sentences of the conditions that fail a strict
  audit.
- The JSON member `criteriaNotAudited`, with the `id` and the `document` of every
  criterion that no loaded module recognizes. For a row without an id, `id` is the
  section and the number of the row.
- Each member is absent when it has nothing to say.

## Behavior

### Which criteria the documents state

- `spec-artifacts-process` is the one default module that reads criteria. It reads these
  sections, and each row of their tables states a criterion:

  | Document type | Section | Columns | Id of the criterion |
  |---|---|---|---|
  | `FR`, `NFR`, `interface` | Acceptance Criteria | `ID`, `Criteria` | the cell `ID` |
  | `FR` | Constraints | `ID`, `Constraint` | the cell `ID` |
  | `NFR` | Measurement and Evaluation | `Metric` | `<document>-M-<row>` |
  | `FR` | Configuration Dimensions | `Dimension`, `Values` | `<document>-CFG-1`, one for the table |

  The id in the cell `ID` does not need to begin with the `id` of the document: a
  document `interface_001` has the criterion `interface-001-AC-1`.
- A table in one of these sections that lacks such a column states its criteria too. When
  another table of the section has all the columns, the table without them is a legend
  and states nothing.
- A row of these sections without an id is named by its section and its number, for
  example "Acceptance Criteria row 2".
- A table of configuration dimensions states a criterion when at least two of its rows
  have a dimension with two or more values, separated by commas. A table that does not,
  because a column is missing, a cell is empty or `Values` holds one value, for example
  `linux/wasm`, is named "Configuration Dimensions table". A table with one row only,
  whose dimension has two or more values, states nothing: one dimension has no
  combinations to cover.
- A document of the type `FR` whose `Acceptance Criteria` section, the table in it or
  the `ID` column of that table is missing is a document that was not read, whatever
  its other tables hold, and a strict audit fails for it
  ([FR-029](./FR-029-consume-the-quire-json-contract.md), AC-37). An `NFR` or an
  `interface` can omit the section, and an `FR` can omit `Constraints`; such a section,
  when it is there, needs a table with an `ID` column in the same way. A table that has
  the column does not make its document unread, also when its rows cannot be read.
- In any other section, and in a document of any other type, a table row states a
  criterion when its first cell or its cell `ID` starts with the `id` of the document,
  followed by `-AC-` or `-CON-` and a number.
- A cell can hold several ids, one after the other. Each is a criterion, and the
  character between two ids belongs to none of them. Of a range, the two ends count.
- A row in a fenced code block is an example and states nothing.
- A loaded module recognizes a criterion when the run derived an obligation for it. When
  a module gives the rows of a section ids of its own form, the section is recognized
  when the run derived as many obligations as it has rows.
- A document that a loaded module excludes, from its whole model or from the rows of that
  section, is the decision of that module, and those rows are not reported. An exclusion
  for one section or document type does not hide another one. A row that a module reads
  and gives no obligation, because a column has another name or a cell is empty, is
  reported. The dropped row of a table of configuration dimensions that still states its
  criterion is not reported by itself.

### What the audit says

| Situation | The audit | With `--strict` |
|---|---|---|
| Unrecognized criteria in documents of the types `FR`, `NFR` and `interface`, and `spec-artifacts-process` is not loaded | names the number of criteria, the first ids with their documents, the default modules that are not loaded, and the repair | exits 1 |
| A binding to a criterion that no loaded module recognizes | names the criterion and the repair | exits 1 |
| Any other unrecognized criteria, no binding to them | names the number, the first ids and documents: "read by no installed module, not audited", or "read by no loaded module" when `--module` or the repository selects the modules. It says to check the headings, columns and cells of the tables, or to load a module that defines the criteria | does not fail for this reason |

- No default module reads the criteria of another document type, so loading one is no
  repair for them, and they do not fail the audit.
- A default module is not loaded when it was removed or never installed, when its
  files are gone, when it cannot be read, or when `--module` or a repository that is
  itself a module leaves it out. In the last case the repair is to name the module
  with `--module` too.
- The binding rule compares each binding of the store with the obligations of the
  run. When the criterion was withdrawn on purpose, the repair is to remove its
  entry from `spec/evidence/bindings.json`.
- While criteria are named as not audited, the text report SHALL NOT say that there
  is nothing to report.
- **A recorded module is not there.** The install registry records a module, and the
  engine loaded no module of that name, because the recorded folder holds no
  `manifest.yaml` or because it cannot be read. The diagnostic SHALL name the module,
  the folder and the repair of [FR-212](./FR-212-module-lag-warning.md), and
  `--strict` fails, whatever the documents state. `quoin module remove` drops the
  record too, so a module that a person removed is not reported by this rule. With
  `--module`, or in a repository that is itself a module, it does not apply.
- Without `--strict` the exit status stays as it is.
- `quoin matrix` reads the same audit and SHALL print the same diagnostics. It has no
  strict mode, and its exit status stays as it is.
- When a command stops because a declaration of a loaded module was dropped
  (`QQ-1022`) or because no loaded module declares a traceability model (`QQ-1020`),
  the message SHALL also name the default modules that are not installed, and the
  repair. One module can need another one: the relations of `spec-objects-architecture`
  use members that only `spec-objects-security` declares.
- `quoin completeness` reads the vocabularies that the installed modules declare.
  Without `--module`, it SHALL report a recorded module that is not there, and with
  `--strict` it SHALL exit 1.
- When the install registry cannot be read, the audit SHALL say that it could not
  check the installed modules, and keep the exit status it has without the check.
- Every command SHALL look for installed modules in the config root of
  [FR-004](./FR-004-resolve-config-root.md), and a repair command that it prints SHALL
  name that root when `--config-root`, `IX_CONFIG_ROOT` or `IX_HOME` selected it.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-283-AC-1 | With the folder of the installed module that defines the criteria gone and other modules still loaded, `quoin evidence audit --strict` exits 1, and stderr names the module, its folder and `quoin module ensure-defaults`. | Test |
| FR-283-AC-2 | With a criterion in a document of the type `FR`, `NFR` or `interface` that no loaded module recognizes and `spec-artifacts-process` not loaded, `quoin evidence audit --strict` exits 1, and stderr names the number of criteria, their ids and documents, each default module that is not loaded and the repair command. This holds for a module that was removed or never installed, and also when another module recognizes other criteria of the project. | Test |
| FR-283-AC-3 | With a binding to a criterion that no loaded module recognizes, `quoin evidence audit --strict` exits 1 and stderr names the criterion, also when every default module is loaded and other criteria are recognized. | Test |
| FR-283-AC-4 | A repository with no document that states a criterion and no binding passes `quoin evidence audit --strict` without a diagnostic, whichever default modules are not installed. | Test |
| FR-283-AC-5 | A repository whose criteria are all recognized by a module of its own gets the same answer from `quoin evidence audit --strict` whether the default modules were removed or never installed, and with `--module` also when the folder of an installed module is gone. With healthy evidence that answer is exit status 0. | Test |
| FR-283-AC-6 | Without `--strict` the exit status is unchanged. The text report and the JSON member `requirementsNotSeen` carry the sentences of the diagnostics, and the member is absent when there is none. | Test |
| FR-283-AC-7 | `quoin matrix` prints the diagnostic of AC-1 and keeps its exit status. | Test |
| FR-283-AC-8 | With the folder of an installed module gone, `quoin completeness --strict` exits 1 and names the module, also when another module declares a vocabulary and every value is owned. | Test |
| FR-283-AC-9 | A document that a loaded module excludes from its model, or from the rows of that section, does not count as one that states a criterion. An exclusion for the rows of another section does not hide it. | Test |
| FR-283-AC-10 | With every default module loaded and a criterion that none of them recognizes and that has no binding, `quoin evidence audit --strict` exits 0. Stderr, the text report and the JSON member `criteriaNotAudited` name the criterion and its document, and the text report does not say "nothing to report". | Test |
| FR-283-AC-11 | An acceptance criterion, a constraint, a measurement row and a table of configuration dimensions each count as a criterion that a document states, and a table in a fenced code block does not. | Test |
| FR-283-AC-12 | With the default modules at their pinned releases, `quoin evidence audit --strict` does not exit 0, and stderr names the module, after each of these: `quoin module remove spec-objects-security`, `quoin module remove spec-objects-architecture`, and deleting the files of `spec-artifacts-process` with its record kept. `quoin matrix` names the module when it stops. | Test |
| FR-283-AC-13 | A module that is installed only below the root that `--config-root` or `IX_CONFIG_ROOT` selects is used by `quoin evidence audit`, `quoin completeness` and `quoin module doctor`. When it is missing there, the printed repair command names that root. | Test |
| FR-283-AC-14 | A recorded module whose `manifest.yaml` cannot be read fails `quoin evidence audit --strict` and `quoin module doctor`, and the diagnostic names `quoin module install` with the module's source as the repair, and no removal. | Test |
| FR-283-AC-15 | With every default module loaded, each of these is named as not audited: a table of acceptance criteria whose column `Criteria` has another name, a measurement table without the column `Metric`, a table of configuration dimensions without the column `Values`, and a row without an id. A legend beside a complete table is not named. | Test |
| FR-283-AC-16 | With `spec-artifacts-process` not loaded, `quoin evidence audit --strict` exits 1 and names the criterion when its id is spelled differently from the `id` of its document, and when the column `ID` is not the first one. | Test |
| FR-283-AC-17 | From a cell with several ids, each id is read without the character that follows it. With such a cell and every criterion recognized, the audit prints no diagnostic about criteria. | Test |
| FR-283-AC-18 | With `--module` for a module that reads none of them, and in a repository that is itself a module, criteria in a document of a type of the project's own do not fail `quoin evidence audit --strict`, and are named as not audited. A criterion in a document of the type `FR` still fails it. | Test |
| FR-283-AC-19 | With every default module loaded, a table of configuration dimensions with both columns is named as not audited when `Values` holds `linux/wasm` or an empty cell and fewer than two usable dimensions are left. A table with one row, whose dimension has two values, is not named. | Test |
| FR-283-AC-20 | The document types, sections and columns of the table in the Behavior section are those of the obligation sources that `spec-artifacts-process` declares at its pinned release, and no other default module declares one for another section. | Test |

## Dependencies

- **Upstream**: [FR-032](./FR-032-evidence-auditor.md) defines the audit;
  [FR-037](./FR-037-declared-vocabulary-completeness.md) defines completeness;
  [FR-212](./FR-212-module-lag-warning.md) defines a missing module and its repair;
  [FR-004](./FR-004-resolve-config-root.md) selects the config root;
  [FR-017](./FR-017-reconcile-default-modules.md) installs the default modules.
