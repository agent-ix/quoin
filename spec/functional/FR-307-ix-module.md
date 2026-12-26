---
id: FR-307
title: "Ship quoin as the ix quoin module"
type: FR
relationships:
  - target: "ix://agent-ix/quire-cli/FR-054"
    type: "depends_on"
  - target: "ix://agent-ix/ix-cli/FR-138"
    type: "depends_on"
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-022"
    type: "references"
---

# FR-307: Ship quoin as the ix quoin module

## Description

When a release is built, the release job SHALL write one `ix` module package per
platform that `ix` supports, from the same binary as the other release channels,
so that `ix quoin <arguments>` runs that binary.

## Behavior

- `module/ix-module.toml` SHALL claim the `quoin` root with one passthrough
  route, so that `ix` passes every argument, stream and the exit code through.
  Two commands differ. `ix quoin --help` shows the module's help, which is the rule of
  the host, and `ix quoin update` names `ix update`.
- `ix` starts the module with a fixed list of environment variables, which includes
  the ones that quoin reads
  ([ix-cli FR-201](ix://agent-ix/ix-cli/FR-201)). `ix quoin observe exec`
  therefore runs its command with the filtered environment of the host, not with the
  whole environment of the caller.
- `ix` is a process between the caller and `quoin`. A caller that kills only the `ix`
  process with `SIGKILL` does not stop `quoin`, which goes on until its input ends.
- The platforms are `linux/x86_64`, `linux/aarch64` and `macos/aarch64`. The lowest
  host is `ix` 0.1.0, the first version of the Rust host.
- The release job SHALL write the packages and their `ix-index.json` with the
  `ix-module-release` tool of quire-cli
  ([quire-cli FR-054](ix://agent-ix/quire-cli/FR-054)) at a fixed commit. The tool
  uses the packager of ix-cli, so that one package format and one digest exist.
- When an operator stages a native package, the operator SHALL refuse foreign
  and malformed executables before invoking them, then compare the exact
  version printed by the extracted `quoin --version` with the intended version.
  Only a match permits the release writer to run. The operator SHALL reject a
  package whose archive name, module identity, version, command dispatch or
  executable differs from the checked input. Each runner checks only its own platform.
- Each package holds the manifest at the release version, `bin/quoin`, and
  `ix-module-test.toml` with one case for the route. The native release archive
  holds only the binary, so no other released file goes beside it.
- The release SHALL add the packages and the index to its draft and restore and
  compare them with the other assets, as
  [FR-112](./FR-112-npm-distribution-from-release-assets.md) describes.
- When the module job fails, the release workflow SHALL publish the native release
  without the module and warn about it in the run. The tag attestation builds no
  module.
- `module/dependencies.json` SHALL name the `agent-ix/quire` and `agent-ix/flow`
  module versions that `ix` installs with quoin, and the index of the release
  carries them. The lowest Quire is 0.59.0, the first that shows a change in the
  body of a test, which Quoin's customer journey reads. `agent-ix/flow` is the
  adapter that runs the `ix-flow` on `PATH`, and its lowest version is its first,
  0.1.0. Quoin itself checks that this `ix-flow` is 0.3.1 or later.
- The release owner proposes the release to `agent-plugins` with the `propose`
  command of the same tool.
- `quoin module` manages record types and `ix modules` manages command modules.
  The help of `quoin module` SHALL point to `ix modules`.
- The release SHALL keep the `quoin` name, npm package, settings, installed record
  modules and release channel as they are.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-307-AC-1 | The checked-in manifest claims `quoin` with one passthrough route to `bin/quoin` at the root, and the test cases cover that route. | Test |
| FR-307-AC-2 | The release job packages every platform of the manifest with `ix-module-release` at a full commit, and `module/dependencies.json` names `agent-ix/quire` and `agent-ix/flow`, each with a lowest version. Each platform gets the binary of its own release archive. | Test |
| FR-307-AC-3 | The help of `quoin module` names `ix modules`. | Test |
| FR-307-AC-4 | After a successful module job, the draft release holds one package per platform of the manifest and `ix-index.json`, and the comparison before publication covers them. A missing package stops the release. | Test |
| FR-307-AC-5 | When the module job fails, the native release is still compared and published, without any module file and with a warning. The tag attestation does not depend on the module job. | Test |
| FR-307-AC-6 | On the command test cases of Quoin, `ix quoin <arguments>` and `quoin <arguments>` give the same output, streams and exit code, except for a help flag before any subcommand, which shows the module's help, `update` ([FR-022](./FR-022-self-update.md)), a variable that the host does not pass on, and a `SIGKILL` sent only to `ix`. | Demonstration |
| FR-307-AC-7 | The native packaging command refuses a foreign or malformed program before launch. A version mismatch stops before the writer runs. An exact match, including a prerelease suffix, yields the named archive with matching module ID, manifest version, command route and program bytes. A failed writer or invalid archive leaves no output directory. | Test |

## Dependencies

- **Upstream**: `quire-cli` FR-054 (the release tool), `ix-cli` FR-138 (the package and index), `ix-module` FR-001 (the manifest contract), [FR-022](./FR-022-self-update.md) (`update` refuses in an `ix` install)
- **Downstream**: `agent-plugins`, whose source list the release is proposed to
