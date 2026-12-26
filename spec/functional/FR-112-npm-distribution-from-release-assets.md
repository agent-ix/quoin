---
id: FR-112
title: "Distribute the native quoin binary through npm from GitHub Release assets"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-006"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-102"
    type: "extends"
---

# FR-112: Distribute the native quoin binary through npm from GitHub Release assets

## Description

In addition to the GitHub Release assets FR-102 already publishes, quoin
SHALL publish the native `quoin` binary to public npmjs as a launcher
package, `@agent-ix/quoin`, plus one platform package per supported
target — `@agent-ix/quoin-linux-x64`, `@agent-ix/quoin-linux-arm64`,
`@agent-ix/quoin-darwin-arm64` and `@agent-ix/quoin-win32-x64` — the way
`quire-cli` already publishes itself. The npm packages SHALL be built only
from the GitHub Release assets of an existing tag, taking each asset the
release's `quoin-update-manifest.json` names; the workflow computes and
compares no hash, and trusts the GitHub Release transport for the bytes.
quoin SHALL NOT rebuild the binary to publish it to npm. Packaging is
performed by the shared `agent-ix/nodejs-actions/publish-native-npm` action,
called from `.github/workflows/release.yml`; quoin's own workspace carries
no packaging logic and no JavaScript source of its own. Under an npm
install, `quoin update` SHALL decline to modify the installation and SHALL
name the npm command that manages it instead, since npm — not the native
updater — owns the files it placed under `node_modules`.

## Rationale

Owner ruling, 2026-09-23: quoin's npm distribution was withdrawn during the
Rust burn-down as a deliberate, dated exemption while the port ran, and the owner has now reinstated it in the
shape `quire-cli` already ships — a thin launcher plus per-platform
optional dependencies, repackaged from artifacts that are already built and
already smoked rather than rebuilt for a second channel. Rebuilding for npm
would let the two distribution channels drift from what GitHub Release
delivery actually shipped and smoked; reading the same manifest FR-102's
release already carries removes that risk instead of adding a second build
and a second version to track.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-112-AC-1 | `npm install -g @agent-ix/quoin@<v>` installs the native `<v>` binary for `linux-x64`, `linux-arm64`, `darwin-arm64` and `win32-x64`, and the installed `quoin --version` reports `<v>` on each. | Test |
| FR-112-AC-2 | The npm packages published for tag `v<v>` are built from that tag's GitHub Release assets from the assets `quoin-update-manifest.json` names; a manifest naming no asset, or an asset file absent from the release, fails the workflow before anything is published, and no artifact is rebuilt from source for npm. | Test |
| FR-112-AC-3 | Under an npm install, `quoin update` given as the first argument makes no change to the installation, exits non-zero, and its stderr names the npm command that manages it (`npm install -g @agent-ix/quoin@latest`) and states that quoin was installed with npm. | Test |
| FR-112-AC-4 | Every Linux platform package (`@agent-ix/quoin-linux-x64`, `@agent-ix/quoin-linux-arm64`) declares `libc: ["glibc"]` in `package.json`, matching the glibc floor the archived binary was built against. | Test |
| FR-112-AC-5 | A YAML-parsing test confirms that `release.yml` and `native-release.yml` remain triggered only by `workflow_dispatch`; `release.yml` retains its main-branch guard, default-false `publish` input, npm publish input and post-publish smoke gate; and the independent `tag-attestation.yml` runs on `v*` tag pushes, uses only dependencies defined in its own workflow, and calls the shared Engineering Assurance release-attestation workflow. | Test (TC-013) |
| FR-112-AC-6 | For a Linux native asset, `native-release.yml` runs the just-built `quoin selftest --run` before upload; a non-zero result fails that asset's release job. For macOS and Windows assets, the workflow explicitly skips self-test execution and records it as not run; neither skip is reported as a pass. | Test |
| FR-112-AC-7 | Only a `workflow_dispatch` of `native-release.yml` from `refs/heads/main` may build or publish. The workflow requires an existing `vX.Y.Z` tag, calls `native-release-build.yml` for that named tag with `include_evidence: false`, and validates that the build produced exactly four platform archives, two Linux self-test runner archives, the tool evidence kit and run record of each Linux target ([FR-297](./FR-297-tool-evidence-kit.md)), and `quoin-update-manifest.json`. The files of the `ix quoin` module are added when its job succeeded ([FR-307](./FR-307-ix-module.md)). The manifest version and four platform asset names SHALL match the requested tag. The workflow creates a draft with generated release notes that state no signed evidence package is included, restores and byte-compares every release asset and the manifest, and publishes only after the comparison succeeds. | Test |
| FR-112-AC-8 | The tag evidence artifact retains the exact computed criterion matrix produced by the release tag's source checkout alongside its run records and bindings, including when the test suite records a failed attempt. | Test |
| FR-112-AC-9 | Before publishing, the manual workflow creates a draft release with the four platform archives, two Linux self-test runner archives, the tool evidence kit and run record of each Linux target ([FR-297](./FR-297-tool-evidence-kit.md)), and update manifest, and the module files of [FR-307](./FR-307-ix-module.md) when their job succeeded, restores them into a clean directory, and byte-compares them with the staged build assets. Only after restoration matches may it publish the release; missing or changed assets fail before publication. | Test |
| FR-112-AC-10 | The manual native release SHALL NOT require or retain release-attestation verification output; its release notes state that no signed evidence package is included. | Inspection |
| FR-112-AC-11 | For each supported native target, the tag run retains a platform evidence record bound to the tag, commit, run and attempt, the packaged archive digest, and the exact executable digest. It records the smoke result and digest of its raw log, plus the Linux self-test result and digest of its raw result; unsupported-platform self-tests are explicitly `not_run`. Failed platform checks retain their available outputs and remain failed. | Test |
| FR-112-AC-12 | The install command and the "First evidence" commands of the README, run as written in an empty HOME with only the programs that the README names and those of a POSIX shell, end with one acceptance criterion healthy, bound to the recorded pass of the test that the README writes. When that test fails, the same record and audit commands leave it unhealthy. | Test |

## Constraints

- **FR-112-CON-1**: No packaging, archive-extraction or npm-publish logic
  lives in this repository; `release.yml` extracts the release
  assets and calls `agent-ix/nodejs-actions/publish-native-npm@main`, which
  owns the package layout and the `npm publish` calls.
- **FR-112-CON-2**: The published npm version always equals the dispatched
  tag with its leading `v` removed; there is no independent npm version
  counter.
- **FR-112-CON-3**: Publishing to npm never publishes a Rust crate to
  crates.io; FR-102-AC-7's prohibition is unaffected.
- **FR-112-CON-4**: The npm launcher intercepts `update` only when it is the
  first argument; an invocation such as `quoin --no-project-config update`
  is not recognised by the launcher and reaches the native updater, which
  does not itself detect an npm install and would overwrite the binary
  `node_modules` placed on disk. Closing that gap requires npm-install
  detection inside the native updater itself, tracked as PLAT-1013.

## Dependencies

- **Upstream**: [StR-006](../stakeholder/StR-006-current-via-self-update.md),
  the operator need this satisfies for an npm install; and
  [FR-102](./FR-102-command-surface-and-oclif-retirement.md), which defines
  the GitHub Release asset contract this requirement repackages.
- **Downstream**: none. `agent-ix/nodejs-actions`'s `publish-native-npm`
  action owns the packaging and publish implementation, and is verified by
  its own test suite in that repository.
