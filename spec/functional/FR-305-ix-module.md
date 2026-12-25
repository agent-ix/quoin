---
id: FR-305
title: "Ship quoin as the ix quoin module"
type: FR
relationships:
  - target: "ix://agent-ix/ix-cli-kit/FR-023"
    type: "depends_on"
  - target: "ix://agent-ix/ix-module/FR-001"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-022"
    type: "references"
---

# FR-305: Ship quoin as the ix quoin module

## Description

When a release is built, the release tooling SHALL write one `ix` module archive
per platform that `ix` supports, from the same binary as the other release
channels, so that `ix quoin <arguments>` runs that binary.

## Behavior

- `module/ix-module.toml` SHALL claim the `quoin` root with one passthrough
  route, so that `ix` passes every argument, stream and the exit code through.
- Each archive SHALL hold that manifest, at the release version, and
  `bin/quoin`. The native release archive holds only the binary, so no other
  file goes beside it.
- The platforms are `linux/x86_64`, `linux/aarch64` and `macos/aarch64`.
- `module/dependencies.json` SHALL name the `agent-ix/quire` and `agent-ix/flow`
  module versions that `ix` installs with quoin, and the catalog entry of the
  release SHALL carry them.
- `quoin module` manages record types and `ix modules` manages command modules.
  The help of `quoin module` SHALL point to `ix modules`.
- The `quoin` name, npm package, settings, installed record modules and release
  channel SHALL stay as they are.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-305-AC-1 | The checked-in manifest parses as a module manifest and claims `quoin` with one passthrough route to `bin/quoin` at the root. | Test |
| FR-305-AC-2 | The catalog entry of a release carries the requirements of `module/dependencies.json` and the digest of each archive. | Test |
| FR-305-AC-3 | The help of `quoin module` names `ix modules`. | Inspection |
