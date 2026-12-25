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
  The one exception is the host's own: `ix quoin --help` shows the module's help.
- The platforms are `linux/x86_64`, `linux/aarch64` and `macos/aarch64`. The lowest
  host is `ix` 0.1.0, the first version of the Rust host.
- The release job SHALL write the packages and their `ix-index.json` with the
  `ix-module-release` tool of quire-cli
  ([quire-cli FR-054](ix://agent-ix/quire-cli/FR-054)) at a fixed commit. The tool
  uses the packager of ix-cli, so that one package format and one digest exist.
- Each package holds the manifest at the release version, `bin/quoin`, and
  `ix-module-test.toml` with one case for the route. The native release archive
  holds only the binary, so no other released file goes beside it.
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
| FR-307-AC-2 | The release job packages every platform of the manifest with `ix-module-release` at a full commit, and `module/dependencies.json` names `agent-ix/quire` and `agent-ix/flow`, each with a lowest version. | Test |
| FR-307-AC-3 | The help of `quoin module` names `ix modules`. | Test |

## Dependencies

- **Upstream**: `quire-cli` FR-054 (the release tool), `ix-cli` FR-138 (the package and index), `ix-module` FR-001 (the manifest contract), [FR-022](./FR-022-self-update.md) (`update` refuses in an `ix` install)
- **Downstream**: `agent-plugins`, whose source list the release is proposed to
