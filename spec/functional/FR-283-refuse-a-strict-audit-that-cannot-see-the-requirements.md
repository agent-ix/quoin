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
  - target: "ix://agent-ix/quoin/FR-212"
    type: "references"
---

# FR-283: Refuse a strict audit that cannot see the project's requirements

## Description

An audit compares evidence with the criteria that the loaded modules recognize in
the project's documents. When the module that defines the criteria is missing,
there is nothing to compare, and "0 findings" says nothing about the project.
`quoin evidence audit` SHALL say so, and with `--strict` it SHALL fail.

A project without requirements keeps its answer. So does a person who runs Quoin
with modules of their own, or without some of the default modules, when those
modules recognize the project's criteria.

## Inputs

- The modules that the engine loaded, when no `--module` was given and the
  repository is not itself a module.
- The install registry.
- The documents under `spec/`, and the criteria recognized in them.
- The evidence bindings of the store.

## Outputs

- One diagnostic on stderr for each of the conditions below that holds.
- The same sentences in the text report, and in the member `requirementsNotSeen`
  of the JSON report. The member is absent when no condition holds.

## Behavior

- **A module's files are gone.** The install registry records a module, the folder
  it records holds no `manifest.yaml`, and the engine loaded no module of that
  name. The diagnostic SHALL name the module, the folder and the repair commands of
  [FR-212](./FR-212-module-lag-warning.md). `quoin module remove` drops the record
  too, so a module that a person removed is not reported.
- This condition applies only to modules that the engine finds by itself. With
  `--module`, or in a repository that is itself a module, the installed modules are
  not used.
- **No criterion is recognized, and documents state some.** A document states a
  criterion when a table row starts with the document's own `id`, followed by
  `-AC-` and a number. The diagnostic SHALL name the documents, the default modules
  that are not loaded, and the repair: `quoin module ensure-defaults`, or
  `--module` for a project with modules of its own. A document that a loaded module
  excludes does not count.
- **No criterion is recognized, and the store binds evidence.** The diagnostic
  SHALL name the criteria that the evidence is bound to.
- With `--strict`, `quoin evidence audit` SHALL exit 1 when a condition holds.
  Without it, the exit status stays as it is.
- `quoin matrix` reads the same audit and SHALL print the same diagnostics. It has no
  strict mode, and its exit status stays as it is.
- `quoin completeness` reads the vocabularies that the installed modules declare.
  Without `--module`, it SHALL report a module whose files are gone, and with
  `--strict` it SHALL exit 1.
- When the install registry cannot be read, the audit SHALL say that it could not
  check the installed modules, and keep the exit status it has without the check.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-283-AC-1 | With the folder of the installed module that defines the criteria gone and other modules still loaded, `quoin evidence audit --strict` exits 1, and stderr names the module, its folder and `quoin module ensure-defaults`. | Test |
| FR-283-AC-2 | With no criterion recognized and a document that states one, `quoin evidence audit --strict` exits 1, and stderr names the document, each default module that is not loaded and the repair command. This holds for a module that was removed or never installed. | Test |
| FR-283-AC-3 | With no criterion recognized and a binding in the store, `quoin evidence audit --strict` exits 1 and stderr names the bound criterion. | Test |
| FR-283-AC-4 | A repository with no document that states a criterion and no binding passes `quoin evidence audit --strict` without a diagnostic, whichever default modules are not installed. | Test |
| FR-283-AC-5 | A repository whose criteria are recognized by a module of its own gets the same answer from `quoin evidence audit --strict` whether the default modules were removed or never installed, and with `--module` also when the folder of an installed module is gone. | Test |
| FR-283-AC-6 | Without `--strict` the exit status is unchanged. The text report and the JSON member `requirementsNotSeen` carry the sentences of the diagnostics, and the member is absent when there is none. | Test |
| FR-283-AC-7 | `quoin matrix` prints the diagnostic of AC-1 and keeps its exit status. | Test |
| FR-283-AC-8 | With the folder of an installed module gone, `quoin completeness --strict` exits 1 and names the module, also when another module declares a vocabulary and every value is owned. | Test |
| FR-283-AC-9 | A document that a loaded module excludes does not count as one that states a criterion. | Test |

## Dependencies

- **Upstream**: [FR-032](./FR-032-evidence-auditor.md) defines the audit;
  [FR-037](./FR-037-declared-vocabulary-completeness.md) defines completeness;
  [FR-212](./FR-212-module-lag-warning.md) defines a missing module and its repair;
  [FR-017](./FR-017-reconcile-default-modules.md) installs the default modules.
