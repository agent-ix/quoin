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
the registry's plugins, and `plugin remove <name>...` SHALL delete each module
directory and drop its registry entry.

## Inputs

- A `plugin install <source>...`, `plugin list`, or `plugin remove <name>...`
  invocation.

## Outputs

- The installed plugin records, the registry listing, or a removal confirmation.

## Behavior

- `plugin install` SHALL materialize the module by copy into the shared store,
  record it in the registry, and report the installed plugin.
- `plugin install` SHALL copy the module to a staging folder, under the module's own
  folder name, and judge that copy, before it changes the installed module or the
  registry. The clause sets and the semantic contract are judged on the copy.
- A symbolic link in the source is not copied. When a file that the manifest names, or
  the manifest itself, is a symbolic link or is below one, `plugin install` SHALL refuse
  the module and name the link, whatever the key that names the file. A link that the
  manifest does not name is left out, and the module is installed.
- A git source carries no symbolic links. `plugin install` SHALL also refuse a module
  when a clause-set or crosswalk-set file, a `frontmatter_schema_ref`, or the `schema` of a `data_schema`
  or a `record_validation` is not a regular file, and name that file.
- Only a `frontmatter_schema_ref` can name a file of another module. `plugin install`
  SHALL refuse a module when a clause-set or crosswalk-set path, or the `schema` of a `data_schema` or a
  `record_validation`, has a `..` part, whatever it leads to, give the path as the
  manifest writes it and say that the file must be in the module.
- `plugin install` SHALL judge a `frontmatter_schema_ref` that leaves the module, such as
  `../<module>/schemas/shared.json`, from the place where the module will stand, and not
  from the source or the staging folder. It is accepted when it ends in a regular file of
  another module that the registry lists.
- `plugin install` SHALL load the copy together with each module that such a reference
  leads into, and with no other module. That is the installed module, or its new version
  when the same command installs it, with all its files, because a schema can have a
  `$ref` to another file of its module. Only a fault of the copied module itself refuses
  the install: another declaration of the other module that does not load does not.
- `plugin install` SHALL refuse a module with clause sets or crosswalk sets when a `$ref` of one of its
  frontmatter schemas leads nowhere.
- When no installed module has that file, `plugin install` SHALL refuse the module, give
  the reference as the manifest writes it and name the module to install first.
- `plugin install` SHALL refuse a reference that leaves the modules directory, also when
  it returns to it, and one that passes through a symbolic link of an installed module.
- `plugin install` with several sources SHALL judge them together. A reference into another
  module of the same command is judged against the copy of that module that the command
  installs, so two modules that refer to each other install. Either every module of the
  command is installed, or none of them is. Two sources with one module name are refused.
  The semantic contract of each module is judged against the new versions of the other
  modules of the command and the installed modules that the command does not replace, so
  two of them cannot declare one `semantic.package`
  ([FR-070](./FR-070-semantic-module-manifest-extension.md)) and one can import another
  ([FR-075](./FR-075-semantic-package-exports-and-locks.md)).
- Before it changes anything, `plugin install` SHALL read the references of these keys that
  the other installed modules have into the modules it replaces. When a referenced file
  is there now and the new version does not have it, `plugin install` SHALL refuse and name
  each referring module, its reference and the module that lacks the file.
- Before it removes anything, `plugin remove` SHALL read the references of these keys that
  the other installed modules have into the modules it removes. When one has such a
  reference, `plugin remove` SHALL refuse with `QM037_MODULE_REFERENCED`, name each
  referring module and its reference, and remove nothing. A referring module that the same
  command removes does not count.
- `plugin remove` SHALL remove every named module or none. When a module folder cannot be
  moved out of its place, or the registry cannot be written, every named module SHALL keep
  its folder and its registry record. A folder that is moved out and cannot be deleted
  stays in the staging folder.
- `plugin list` and `catalog list` SHALL give a warning with the code
  `QM038_MODULE_REFERENCE_MISSING` for each such reference of an installed module into
  another folder of the modules directory that ends in no regular file, and name the
  module, the reference and the file.
- The staging folder SHALL be `.quoin-install/<random>/<state>/<module>` in the modules
  directory, where the state is `new`, `previous` or `refused`. A reader of installed
  modules opens a folder of the modules directory and the folders directly below it, so
  no reader finds a module there, also not one of an earlier release.
- Releases before v0.54.0 staged in `module-install-<random>/<state>` in the modules
  directory, with the module directly in the state folder.
- A reader of installed modules SHALL NOT take such a folder for a module. A folder with such a name that holds anything
  other than the three states and hidden files is a module.
- When the module is refused, or its copy cannot be completed, `plugin install` SHALL
  leave the registry file and the modules directory as they were, for every source kind,
  for a first install and for a replacement.
- `plugin install` SHALL NOT read the source of the installed version again. That source
  can have changed or be gone.
- A refusal SHALL say whether an installed version stays in place or nothing was
  installed. It SHALL say that the installed copy was left untouched only when the
  folder of the module exists.
- A message SHALL NOT name a path in the staging folder unless that path still exists.
- When the module cannot be put in place or the registry cannot be written,
  `plugin install` SHALL move the previous version back.
- When the previous version cannot be moved back, the error SHALL state what the module
  directory holds now and, if the previous version still exists, where it is kept.
- A failed install SHALL move away only a module that it put in place itself.
- `plugin install` and `plugin remove` SHALL hold one exclusive lock of the operating
  system on `~/.ix/.quoin-modules.lock` from the read of the registry to its write.
  Without the lock they SHALL wait for 10 seconds at most, and then stop with an error
  that says that another process changes the modules. The operating system releases the
  lock when its process ends, so a killed process blocks nobody. The empty lock file
  stays.
- When a process ended during an install, its staging folder stays. `plugin list` SHALL
  then give a warning with the code `QM034_INSTALL_LEFTOVER` that names the folder and
  says how to remove it. No command removes it. The folder of an install that is still
  running is not a leftover. An earlier release takes no lock, so the warning SHALL also
  say to check that no other install is running.
- `plugin list` SHALL also give this warning for a `module-install-<random>` folder of an
  earlier release. When the folders cannot be read, it SHALL give a warning with the
  reason and still list the modules.
- The CLI SHALL read a module's name from `manifest.yaml` at the root or the
  single nested directory, raising an error when no usable name is found.
- `plugin list` SHALL print the registry's plugins.
- `plugin remove <name>...` SHALL delete each module directory and remove its registry
  entry, and SHALL raise an error when no name is given. When one name is not installed, it
  SHALL remove nothing.

## Acceptance Criteria

| ID          | Criteria                                                                                                         | Verification                                       |
| ----------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| FR-019-AC-1 | `plugin install <path-source>` materializes the module, records it, and reports it                               | Test (quoin-modules/tests/install_reconcile.rs) |
| FR-019-AC-2 | A module name is read from a root or single-nested `manifest.yaml`; a missing or empty name raises an error      | Test (install_reconcile.rs)          |
| FR-019-AC-3 | `plugin list` prints the registry's plugins                                                                      | Test |
| FR-019-AC-4 | `plugin remove <name>` deletes the module directory and drops its registry entry; a missing name raises an error | Test (quoin-modules/tests/install_reconcile.rs) |
| FR-019-AC-5 | A refused install over an installed module leaves the registry file and the modules directory byte-identical, for a path, a git and an npm source, also when the previous source has been edited or no longer exists; the message says that the installed copy was left untouched | Test |
| FR-019-AC-6 | A refused first install leaves no registry file, module directory or modules directory that was not there before; the message says that nothing was installed | Test |
| FR-019-AC-7 | When the registry cannot be written, the previous version is in place again after the failed install. When moving it back fails too, the error states what the module directory holds and names the place of the previous version only if it still exists. A module that another program put in place meanwhile stays | Test |
| FR-019-AC-8 | A staging folder, of this release or of an earlier one, that holds a module in the state `new`, `previous` or `refused` changes the result of no reader: `catalog list`, `catalog methods`, `completeness` and the clause-set reader answer as without it. `plugin list` exits zero and names the folder and how to remove it, and the folder is still there afterwards | Test |
| FR-019-AC-9 | Two processes that install two modules at the same time leave both modules and both records. While one process holds the lock, a second one stops after the limit with `QM033_MODULE_STORE_BUSY` and changes nothing. After a process is killed during an install, the next install succeeds without waiting | Test |
| FR-019-AC-10 | A module is refused when its manifest, or any file or folder of a file that the manifest names, is a symbolic link, with and without clause sets, for a first install and over an installed version. A link that the manifest does not name does not refuse it. The message names the file in the source and says that links are not copied, and the installed version stays in place | Test |
| FR-019-AC-11 | A module whose `frontmatter_schema_ref` names a file of another module installs when that module is installed and has the file, with and without clause sets of its own. When the file is missing, the install is refused, and the message holds the reference as written and the name of the module to install first. A reference that leaves the modules directory, or that passes through a link in the other module, is refused. No message names a path in the staging folder | Test |
| FR-019-AC-12 | `plugin remove` of a module whose file another installed module refers to exits non-zero with `QM037_MODULE_REFERENCED`, names the referring module and its reference, and leaves the registry file and the modules directory as they were. Removing both modules in one command succeeds | Test |
| FR-019-AC-13 | An install of a new version that no longer has a file that another installed module refers to is refused, names the referring module and its reference, and leaves the installed version in place. A version that keeps the file installs | Test |
| FR-019-AC-14 | Two modules that refer to each other install for the first time in one `plugin install` command. When one of the two is refused, neither is installed | Test |
| FR-019-AC-15 | When a file that an installed module refers to in another module is gone, `plugin list` and `catalog list` give `QM038_MODULE_REFERENCE_MISSING` with the module and the reference | Test |
| FR-019-AC-16 | When `plugin remove` of several modules cannot remove one of them, it exits non-zero and leaves the registry file and every module folder as they were | Test |
| FR-019-AC-17 | A module whose `frontmatter_schema_ref` names a schema of another installed module installs when that schema has a `$ref` to a second file of its module, and when another declaration of that module does not load, with and without clause sets of its own. A module with clause sets or crosswalk sets is refused when a `$ref` of that schema leads nowhere | Test |
| FR-019-AC-18 | A module is refused when a clause-set path, a crosswalk-set path, the `schema` of a `data_schema` or the `schema` of a `record_validation` has a `..` part, whether it leads to a file of another installed module or back into the module. The message holds the path as written and says that the file must be in the module | Test |

## Dependencies

- **Upstream**: [StR-002](../stakeholder/StR-002-extensible-vocabulary.md);
  [US-003](../usecase/US-003-install-community-module.md); typed sources from
  [FR-018](./FR-018-map-plugin-sources.md). Registry and install primitives are
  provided by `@agent-ix/ts-plugin-kit`.
- **Downstream**: installed modules join the catalog assembled by
  [FR-007](./FR-007-assemble-module-roots.md).
