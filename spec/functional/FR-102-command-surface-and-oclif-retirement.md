---
id: FR-102
title: "Preserve the command surface and retire the oclif shell last"
type: FR
relationships: []
---

# FR-102: Preserve the command surface and retire the oclif shell last

## Description

Quoin SHALL deliver the Rust `quoin` binary after every command capability is
native, preserve the retained command grammar through native fixtures, and
remove the Node/oclif shell without an escape hatch.

## Inputs

- The retained command-help and shell-case fixtures replayed by `quoin-cli`.
- The reviewed Rust crates behind every command.
- The dated disposition for the oclif plugin and hook.

## Outputs

- A `quoin` binary produced from `quoin-cli`.
- A native command-surface fixture replay report per candidate revision.
- GitHub Release archives and an update manifest for supported targets.

## Behavior

- Quoin SHALL treat a retained command-fixture difference as a regression.
- `quoin-cli` SHALL parse the retained command names, subcommands, arguments,
  flags, and exit-status meanings.
- The owner disposition SHALL withdraw the oclif plugin and `command_not_found`
  hook with the shell.
- An unrecognised command SHALL exit non-zero and name that command.
- The `--help` output of each visible command SHALL name every visible option
  and subcommand of that command, and SHALL NOT list a command or option the
  grammar does not have.
- The `--help` output of `quoin evidence record` SHALL name every adapter the
  adapter registry takes.
- The cutover SHALL delete the Node entrypoint, oclif configuration, command
  shell, IPC shim, generated TypeScript boundary surface, and their tests.
- Quoin SHALL publish the executable as a GitHub Release asset under the
  native release-manifest contract, and as npm packages repackaged from those
  same release assets (FR-112), and SHALL NOT publish `quoin-cli` to
  crates.io.

## Error Conditions

A captured help route or option the grammar lacks, an unrecognised command that
is accepted, a missing plugin disposition, or a remaining Node/oclif shell path
blocks the cutover.

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-102-CON-1 | Withdrawn: the pre-cutover ordering gate completed when the Node/oclif shell was retired; current native surface and shell absence are covered by FR-102-AC-6; this identifier is not reused. | Lifecycle | Withdrawn |
| FR-102-CON-2 | The extension withdrawal SHALL have a dated owner disposition. | Compatibility | Inspection |
| FR-102-CON-3 | The command surface SHALL NOT change as a side effect of a port stage. | Compatibility | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-102-AC-1 | Native fixture tests replay the retained command surface before shell replacement. | Test |
| FR-102-AC-2 | Withdrawn: the exit statuses to preserve were those of the retired implementation, which no longer exists to compare against; the current grammar is covered by FR-102-AC-8 and FR-102-AC-5; this identifier is not reused. | Withdrawn |
| FR-102-AC-5 | An unrecognised command exits non-zero and names the command. | Test |
| FR-102-AC-6 | The repository contains no Node/oclif shell or generated TypeScript boundary surface, and the binary is named `quoin`. | Test |
| FR-102-AC-7 | No first-party crate declares a crates.io publication target. The executable is delivered as GitHub Release assets, and, per FR-112, as npm packages repackaged from those same assets; neither channel rebuilds it. | Test |
| FR-102-AC-8 | For every visible command, `--help` names every visible option and subcommand of the command grammar; `assurance` lists the case-approval flags, `discharge` and `evidence record-discharge` list the verifier flags, and `soup` lists `vex`; every captured route exists, every flag its usage and flag lists offer belongs to that command, and any other `--flag` it names exists in the grammar; and `evidence record` lists every registered adapter name. | Test |

## Dependencies

- **Upstream**: none.
- **Downstream**: [FR-112](./FR-112-npm-distribution-from-release-assets.md),
  which repackages this requirement's GitHub Release assets into npm
  packages.
