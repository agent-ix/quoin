---
id: FR-019
title: "Install, list, and remove plugins through the registry"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-002"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/US-003"
    type: "implements"
---

# FR-019: Install, list, and remove plugins through the registry

## Description

The CLI SHALL maintain user and community plugin records in
`~/.ix/filament/registry.json` and materialize modules by copy under
`~/.ix/filament/modules` through `ts-plugin-kit`, reading each module's name from
its `manifest.yaml` at the module root or a single nested directory; `plugin
install` SHALL record and report the installed plugin, `plugin list` SHALL print
the registry's plugins, and `plugin remove <name>` SHALL delete the module
directory and drop its registry entry.

## Inputs

- A `plugin install <source>`, `plugin list`, or `plugin remove <name>`
  invocation.

## Outputs

- The installed plugin record, the registry listing, or a removal confirmation.

## Behavior

- `plugin install` SHALL materialize the module by copy into the shared store,
  record it in the registry, and report the installed plugin.
- `plugin install` SHALL copy the module beside the installed ones, and judge that
  copy, before it changes the installed module or the registry.
- When the module is refused, or its copy cannot be completed, `plugin install` SHALL
  leave the registry file and the modules directory as they were, for every source kind,
  for a first install and for a replacement.
- `plugin install` SHALL NOT read the source of the installed version again. That source
  can have changed or be gone.
- A refusal SHALL say whether an installed version stays in place or nothing was
  installed.
- When the module cannot be put in place or the registry cannot be written,
  `plugin install` SHALL move the previous version back.
- When the previous version cannot be moved back, the error SHALL state what the module
  directory holds now and, if the previous version still exists, where it is kept.
- The CLI SHALL read a module's name from `manifest.yaml` at the root or the
  single nested directory, raising an error when no usable name is found.
- `plugin list` SHALL print the registry's plugins.
- `plugin remove <name>` SHALL delete the module directory and remove its registry
  entry, and SHALL raise an error when no name is given.

## Acceptance Criteria

| ID          | Criteria                                                                                                         | Verification                                       |
| ----------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| FR-019-AC-1 | `plugin install <path-source>` materializes the module, records it, and reports it                               | Test (quoin-modules/tests/install_reconcile.rs) |
| FR-019-AC-2 | A module name is read from a root or single-nested `manifest.yaml`; a missing or empty name raises an error      | Test (install_reconcile.rs)          |
| FR-019-AC-3 | `plugin list` prints the registry's plugins                                                                      | Test |
| FR-019-AC-4 | `plugin remove <name>` deletes the module directory and drops its registry entry; a missing name raises an error | Test (quoin-modules/tests/install_reconcile.rs) |
| FR-019-AC-5 | A refused install over an installed module leaves the registry file and the modules directory byte-identical, for a path, a git and an npm source, also when the previous source has been edited or no longer exists; the message says that the installed copy was left untouched | Test |
| FR-019-AC-6 | A refused first install leaves no registry file, module directory or modules directory that was not there before; the message says that nothing was installed | Test |
| FR-019-AC-7 | When the registry cannot be written, the previous version is in place again after the failed install. When moving it back fails too, the error states what the module directory holds and names the place of the previous version only if it still exists | Test |

## Dependencies

- **Upstream**: [StR-002](../stakeholder/StR-002-extensible-vocabulary.md);
  [US-003](../usecase/US-003-install-community-module.md); typed sources from
  [FR-018](./FR-018-map-plugin-sources.md). Registry and install primitives are
  provided by `@agent-ix/ts-plugin-kit`.
- **Downstream**: installed modules join the catalog assembled by
  [FR-007](./FR-007-assemble-module-roots.md).
