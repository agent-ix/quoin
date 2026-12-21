---
id: FR-249
title: "Publish a shared semantic-module npm staging helper"
type: FR
---

# FR-249: Publish a shared semantic-module npm staging helper

## Description

Tracked by Linear PLAT-2483. Quoin SHALL publish a reusable npm package with
one launcher that stages configured module payload entries into a package,
stamps release versions, and cleans staged entries. Consumers retain control
of their source discovery and payload names. The helper SHALL refuse invalid
roots or unsafe payload paths before changing staged files. When an individual
optional source payload entry is absent, the helper SHALL remove its stale
destination as part of successful staging.

## Behavior

- The helper SHALL validate the package root, source root and all configured
  payload paths before modifying any destination.
- The helper SHALL reject source and destination overlap, overlapping
  destinations, and symbolic links in payload roots or trees. A refusal SHALL
  leave every existing destination unchanged.
- A successful stage SHALL replace each configured destination with the
  corresponding source entry. When an individual optional source entry is
  absent, the helper SHALL remove that entry's stale destination. In clean
  mode, the helper SHALL remove only configured destinations.
- When `GITHUB_REF_NAME` matches a release tag, the helper SHALL fully parse
  `package.json` before staging and stamp its top-level string `version`.
  For duplicate top-level `version` keys, the helper SHALL use the last key's
  value, matching npm's standard JSON parse behavior.
  When package JSON is malformed, the helper SHALL fail before changing any
  staged destination.
- The published npm tarball SHALL include the launcher and runtime files but
  exclude Rust build output.

## Dependencies

- None.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-249-AC-1 | An installed launcher from the packed npm artifact discovers one prefixed module, stages its configured entries, removes stale destination content, stamps a matching release version, and clean mode removes only the configured payload. | Test |
| FR-249-AC-2 | Missing roots, overlapping roots or destinations, and symbolic links are refused without changing existing destinations; an absent individual optional source entry removes stale destination content after a successful stage. | Test |
| FR-249-AC-3 | Malformed package JSON is refused before staging, and the npm tarball excludes a populated local `rust/target` tree. | Test |
