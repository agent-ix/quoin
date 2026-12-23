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
fails when a missing module can be the reason.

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
  criterion that no loaded module recognizes.
- Each member is absent when it has nothing to say.

## Behavior

### Which criteria the documents state

- A table row states a criterion when its first cell starts with the `id` of the
  document, followed by `-AC-` or `-CON-` and a number: an acceptance criterion or a
  constraint. The type of the document does not matter.
- Each row that states a metric in the section "Measurement and Evaluation" of a
  document of the type `NFR` states a criterion, with the id `<document>-M-<row>`. The
  table in the section "Configuration Dimensions" of a document of the type `FR` states
  one, `<document>-CFG-1`. `spec-artifacts-process` gives them the same ids.
- A row in a fenced code block is an example and states nothing.
- A loaded module recognizes a criterion when the run derived an obligation for its
  id, or when the module reads that section of that document type. The second case
  covers a row or a document that the module leaves out by its own declaration.
- A document that a loaded module excludes from its whole model states nothing. An
  exclusion for one section or document type does not hide another one.

### What the audit says

| Situation | The audit | With `--strict` |
|---|---|---|
| Unrecognized criteria, and a default module is not loaded | names the number of criteria, the first ids with their documents, the default modules that are not loaded, and the repair | exits 1 |
| A binding to a criterion that no loaded module recognizes | names the criterion and the repair | exits 1 |
| Unrecognized criteria, every default module loaded, no binding to them | names the number, the first ids and documents: "read by no installed module, not audited" | does not fail for this reason |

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
| FR-283-AC-2 | With a criterion that no loaded module recognizes and a default module not loaded, `quoin evidence audit --strict` exits 1, and stderr names the number of criteria, their ids and documents, each default module that is not loaded and the repair command. This holds for a module that was removed or never installed, and also when another module recognizes other criteria of the project. | Test |
| FR-283-AC-3 | With a binding to a criterion that no loaded module recognizes, `quoin evidence audit --strict` exits 1 and stderr names the criterion, also when every default module is loaded and other criteria are recognized. | Test |
| FR-283-AC-4 | A repository with no document that states a criterion and no binding passes `quoin evidence audit --strict` without a diagnostic, whichever default modules are not installed. | Test |
| FR-283-AC-5 | A repository whose criteria are all recognized by a module of its own gets the same answer from `quoin evidence audit --strict` whether the default modules were removed or never installed, and with `--module` also when the folder of an installed module is gone. With healthy evidence that answer is exit status 0. | Test |
| FR-283-AC-6 | Without `--strict` the exit status is unchanged. The text report and the JSON member `requirementsNotSeen` carry the sentences of the diagnostics, and the member is absent when there is none. | Test |
| FR-283-AC-7 | `quoin matrix` prints the diagnostic of AC-1 and keeps its exit status. | Test |
| FR-283-AC-8 | With the folder of an installed module gone, `quoin completeness --strict` exits 1 and names the module, also when another module declares a vocabulary and every value is owned. | Test |
| FR-283-AC-9 | A document that a loaded module excludes from its model, or from the rows of that section, does not count as one that states a criterion. An exclusion for the rows of another section does not hide it. | Test |
| FR-283-AC-10 | With every default module loaded and a criterion that none of them reads and that has no binding, `quoin evidence audit --strict` exits 0. Stderr, the text report and the JSON member `criteriaNotAudited` name the criterion and its document, and the text report does not say "nothing to report". | Test |
| FR-283-AC-11 | An acceptance criterion, a constraint, a measurement row and a table of configuration dimensions each count as a criterion that a document states, and a table in a fenced code block does not. | Test |
| FR-283-AC-12 | With the default modules at their pinned releases, `quoin evidence audit --strict` does not exit 0, and stderr names the module, after each of these: `quoin module remove spec-objects-security`, `quoin module remove spec-objects-architecture`, and deleting the files of `spec-artifacts-process` with its record kept. `quoin matrix` names the module when it stops. | Test |
| FR-283-AC-13 | A module that is installed only below the root that `--config-root` or `IX_CONFIG_ROOT` selects is used by `quoin evidence audit`, `quoin completeness` and `quoin module doctor`. When it is missing there, the printed repair command names that root. | Test |
| FR-283-AC-14 | A recorded module whose `manifest.yaml` cannot be read fails `quoin evidence audit --strict` and `quoin module doctor`, and the diagnostic names `quoin module remove` as the first step of the repair. | Test |

## Dependencies

- **Upstream**: [FR-032](./FR-032-evidence-auditor.md) defines the audit;
  [FR-037](./FR-037-declared-vocabulary-completeness.md) defines completeness;
  [FR-212](./FR-212-module-lag-warning.md) defines a missing module and its repair;
  [FR-004](./FR-004-resolve-config-root.md) selects the config root;
  [FR-017](./FR-017-reconcile-default-modules.md) installs the default modules.
