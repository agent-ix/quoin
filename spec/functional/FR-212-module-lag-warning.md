---
id: FR-212
title: "Warn when an installed default module is not at the CLI's pin"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-005"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-017"
    type: "references"
---

# FR-212: Warn when an installed default module is not at the CLI's pin

## Description

Lazy reconciliation ([FR-017](./FR-017-reconcile-default-modules.md)) skips a
module that is already installed, so a module installed by an older CLI keeps
its old release after the CLI is upgraded and its content can silently lack
fields the current CLI's pin has. `quoin module ensure-defaults` SHALL repair
installed default modules whose refs are older than or incomparable with the
releases that the running CLI pins. `quoin module doctor` and `quoin catalog validate` SHALL
warn for each default module that is installed at a release other than, and not
newer than, the release the running CLI pins.

A module that is not there at all is a different problem: Quoin then does not know
the requirements or rules that the module defines. `quoin module doctor` SHALL
report each default module that is missing, and each recorded module whose files
are gone, and fail.

## Inputs

- The committed default-module manifest and the install registry.

## Outputs

- One warning diagnostic per such module, naming the module, its installed ref
  and its pinned ref, and stating the command that installs the pinned release:
  `quoin module ensure-defaults`. For a module that this command leaves as it is, it
  states the command under Behavior.
- One error diagnostic per missing module, naming the module, whether it is not
  installed, its folder is gone or it cannot be read, and the repair command.
- Warnings never change an exit status. A missing module makes
  `quoin module doctor` exit 1.

## Behavior

- A pin is comparable when its ref parses as a semantic version, with an
  optional leading `v`. A module whose pin is neither comparable nor a commit id
  is not reported.
- When the pin is the full id of a commit
  ([FR-016](./FR-016-default-modules-schema.md)) and the installed ref is a release
  that is not newer than the `followsRelease` of the entry, the installed release is
  older than the commit. Quoin SHALL treat it as an installed release that is lower
  than a release pin.
- When the pin is the full id of a commit and the installed ref is a newer release,
  another ref or absent, Quoin cannot tell whether the installed module is older, or
  whether a person chose it: the install registry records the same for both.
  `quoin module ensure-defaults` SHALL then leave the module as it is.
- A default module always comes from the source that its entry names. A module of the
  same name that is recorded with another repository, another folder of the repository
  or another kind of source was installed by a person. While its `manifest.yaml` is
  there, neither `quoin module ensure-defaults` nor lazy reconciliation SHALL replace
  or remove it. When its ref would make a default module lag, the warning SHALL say
  that it comes from another source.
- An older release from the source of the entry is an earlier default for Quoin, also
  when a person installed it by hand, because the registry records the same for both.
- For a module that is left behind for one of these two reasons the warning SHALL name
  the installed ref, the pinned ref and the command that moves it:
  `quoin module install <pinned source>`, such as
  `github:<owner>/<repo>//<path>@<commit>`. It replaces the installed module in place, so
  a module that refers to a file of it does not stop the move
  ([FR-019](./FR-019-manage-plugin-registry.md)). When no install argument can express the
  pinned source, the command is
  `quoin module remove <name> && quoin module ensure-defaults`.
- `quoin module ensure-defaults` SHALL print the warning for each module that it left
  at another ref than its pin, and keep its exit status.
- When the installed ref also parses as a semantic version and is lower than
  the pin, the warning says the installed release is older than the pin.
- When the installed ref is absent or does not parse as a semantic version (a
  branch, for example) and differs from the pin, the warning says the module is
  not at the pinned release.
- A module that is not installed, or is installed at the pinned or a newer
  release, is not reported as lagging.
- `quoin module ensure-defaults` SHALL re-resolve each installed default module
  that comes from the source of its entry and whose ref is older than its pin or
  incomparable with a semantic-version pin, leaving modules at the pin or at a newer
  semantic version unchanged.
- `quoin module doctor` SHALL print the warnings.
- `quoin module doctor` SHALL print one summary line stating how many installed
  modules were warned about.
- `quoin module doctor` SHALL exit zero when the only findings are warnings.
- A module is missing for `quoin module doctor` when no `manifest.yaml` is in the
  folder that the install registry records for it, when the engine cannot read the
  module there, or, for an enabled default module, when the registry does not record
  it. A module of that name that the engine loads from its search path is not missing.
- For a module whose files are gone or that is not recorded, the repair command is
  `quoin module ensure-defaults` for a default module and `quoin module install` for
  another one. For a recorded module whose files are gone, the diagnostic SHALL also
  name `quoin module remove <name>`, for a person who does not want the module.
- For a module that cannot be read, the repair command is one `quoin module install`
  with a source for each recorded module whose files are gone or cannot be read: the
  pinned source for a default module and the recorded source for another one. An install
  judges its modules against each recorded module that it does not replace, so one of
  them left out can stop it. The command replaces the damaged files, so no removal comes
  first: a removal is refused when another module refers to a file of the module
  ([FR-019](./FR-019-manage-plugin-registry.md)). The diagnostics of these modules SHALL
  come before those of the other missing modules.
- An install judges its modules against each recorded module that it does not
  replace. When two or more recorded modules have no files, and one of them is not
  an enabled default one, neither `quoin module ensure-defaults` nor an install of one
  source can replace them all. The diagnostic of each SHALL then name the one
  `quoin module install` above, with a source for each.
- A damaged module can import a module that is not recorded, and the damaged files
  cannot be read to say which. The diagnostic SHALL say to add the source of each
  such module to the same command, and SHALL give the pinned source of each
  enabled default module that is not recorded.
- A recorded path source that is relative SHALL be printed as the folder that it named
  at the install, so the command works from any folder. When no install argument can
  express the source of a module, or its source folder is gone, the diagnostic SHALL
  name the module as one whose source the person adds to the command.
- A default module that a person removed on purpose is still reported, because the
  command compares the install with the whole default set. For a default module that is
  not recorded, the diagnostic SHALL say that exit status 1 is then expected, and that
  other modules can depend on the removed one. What an audit does without it is in
  [FR-283](./FR-283-refuse-a-strict-audit-that-cannot-see-the-requirements.md).
- The command SHALL look at the config root of
  [FR-004](./FR-004-resolve-config-root.md), as the engine does. A repair command SHALL
  name that root when `--config-root`, `IX_CONFIG_ROOT` or `IX_HOME` selected it.
- `quoin catalog validate` SHALL print the warnings and keep the exit status it
  has without them.
- When a command stops because declarations of the modules that the engine found by
  itself do not load together, its error SHALL also give these warnings, each with
  its command: an older module beside newer ones can be the cause. A newer
  module can be the cause too. The error SHALL therefore also name each default module at
  a newer release than a release pin, and each one from another source than its entry at
  the pinned ref or a newer release, with the `quoin module install` of the pinned source.
  It SHALL replace none of them, and no other command warns about a newer release from the
  source of the entry.
- When the lag check fails after the catalog loads,
  `quoin catalog validate` SHALL report that as a warning and keep the exit
  status it has without the check.

## Acceptance Criteria

| ID          | Criteria                                                                                                                                                     | Verification |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------ |
| FR-212-AC-1 | A module installed from the source of its entry at a semantic-version ref lower than its pin yields a warning naming the module and both refs, and names `quoin module ensure-defaults` as the repair command. | Test |
| FR-212-AC-2 | A module installed at its pinned or a newer release yields no warning                                                                                        | Test         |
| FR-212-AC-3 | A module installed from the source of its entry with a non-version ref or no ref, differing from a version pin, yields a warning naming the module, installed ref and pinned ref, saying it is not at the pinned release | Test         |
| FR-212-AC-4 | A module that is not installed, or whose pin is neither a semantic version nor a commit id, yields no warning                                                                    | Test         |
| FR-212-AC-5 | `quoin module doctor` prints the warnings and a one-line summary count, and exits zero                                                                       | Test         |
| FR-212-AC-6 | `quoin catalog validate` prints the warnings and exits zero when the catalog is valid                                                                        | Test         |
| FR-212-AC-7 | When the lag check fails after the catalog loads, the check yields a warning diagnostic in place of the lag warnings and does not change the exit status of `quoin catalog validate` | Test         |
| FR-212-AC-8 | `quoin module ensure-defaults` updates an installed default module that comes from the source of its entry and whose ref is older than or incomparable with its pin, leaves an at-pin or newer semantic release untouched, and a second call performs no further resolution. | Test |
| FR-212-AC-9 | When the folder of a recorded default module is gone, `quoin module doctor` exits 1, and its diagnostic names the module, the folder, `quoin module ensure-defaults` and `quoin module remove`. | Test |
| FR-212-AC-10 | When an enabled default module is not recorded, `quoin module doctor` exits 1 and its diagnostic says that the module is not installed and names `quoin module ensure-defaults`. It also says that exit code 1 is expected when the module was removed on purpose, and that other modules can depend on it. It makes no promise about other commands. | Test |
| FR-212-AC-11 | A recorded module that is not a default one and whose folder is gone is reported in the same way, with `quoin module install` as the repair. | Test |
| FR-212-AC-12 | A default module that the engine finds in `IX_FILAMENT_MODULES_PATH` is not missing. | Test |
| FR-212-AC-13 | A recorded module whose `manifest.yaml` cannot be read makes `quoin module doctor` exit 1. Its diagnostic names the module, the folder and one `quoin module install` with the source of each recorded module whose files are gone or cannot be read, which is the pinned one for a default module. It names no removal, and that command, run from any folder, repairs those modules. A module whose source no install argument can express is named as one to add to the command. The diagnostic also says to add to the command the source of each module that is not installed and that a damaged one imports, and gives the pinned source of each enabled default module that is not recorded. | Test         |
| FR-212-AC-14 | With `--config-root`, `quoin module doctor` checks the modules of that root, and the repair commands of the missing-module and the lag diagnostics name it. | Test |
| FR-212-AC-15 | When the pin is a commit id and the installed module has a release newer than `followsRelease`, another commit, a branch or no ref, `quoin module ensure-defaults` resolves nothing for it, leaves it installed, exits zero and prints one warning. The warning names the module, the installed ref, the pinned commit and `quoin module install` with the pinned source, which needs no removal first. `quoin module doctor` prints the same warning. After that command the module is at the pinned commit and there is no warning. | Test |
| FR-212-AC-16 | With the folders of one default module, of two default modules, of one default module beside stale ones, or of a default module and another one gone, the repair commands that `quoin module doctor` prints, run in the printed order, exit zero and leave every recorded module with its files. | Test |
| FR-212-AC-17 | When the pin is a commit id and the installed release from the same source is not newer than `followsRelease`, `quoin module doctor` warns that it is older and names `quoin module ensure-defaults`, and that command puts the module at the pinned commit. | Test |
| FR-212-AC-18 | A module that has the name of a default one and was installed from another repository, another folder or a local path keeps its record and its files after lazy reconciliation and after `quoin module ensure-defaults`, for a release pin and for a commit pin. The command exits zero. When the ref of that module is neither the pin nor a newer release, it prints one warning that says that the module comes from another source and names `quoin module install` with the pinned source. | Test |
| FR-212-AC-19 | With the default modules that Quoin 0.46.0 installed, `quoin module ensure-defaults` exits zero and leaves each default module at its pin, no module of the old set and no warning, and a module that a person installed beside them unchanged. `quoin evidence record` and `quoin evidence audit` then run without `QQ-1022`. | Test |
| FR-212-AC-20 | When `quoin evidence record` or `quoin evidence audit` stops with `QQ-1022` and an installed default module is not at its pin, the error names that module and the command that moves it. This includes a module at a newer release than a release pin, and a module from another source than its entry at any ref. The command that stops replaces no module. | Test |

## Dependencies

- **Upstream**: [FR-017](./FR-017-reconcile-default-modules.md).
