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
destination as part of successful staging. A failed stage SHALL leave existing
payloads and package metadata unchanged. If rollback cannot restore an earlier
destination, the helper SHALL keep the transaction directory and report its
recovery path.

## Behavior

- The helper SHALL validate the package root, source root and all configured
  payload paths before modifying any destination.
- The helper SHALL reject source and destination overlap, overlapping
  destinations, and symbolic links anywhere in source or destination payload
  trees. A refusal SHALL leave every existing destination unchanged.
- A successful stage SHALL replace each configured destination with the
  corresponding source entry. When an individual optional source entry is
  absent, the helper SHALL remove that entry's stale destination. In clean
  mode, the helper SHALL remove only configured destinations.
- When `GITHUB_REF_NAME` matches a release tag, the helper SHALL fully parse
  `package.json` before staging and prepare a top-level string `version`
  replacement as part of the same transaction as payload changes.
- When `GITHUB_REF_NAME` matches a release tag, the helper SHALL reserve
  `package.json` from configured payload entries, including when its version
  already matches the tag.
- The helper SHALL require `package.json` to be a regular file inside the
  canonical package root.
- The helper SHALL refuse read-only metadata before changing payloads.
- For duplicate top-level `version` keys, the helper SHALL use the last key's
  value, matching npm's standard JSON parse behavior.
- When package JSON is malformed, the helper SHALL fail before changing any
  staged destination.
- The helper SHALL preserve JSON object key order, including nested conditional
  exports and imports, during version stamping.
- In clean mode, the helper SHALL skip release metadata validation.
- When clean mode is selected, the helper SHALL clean configured payloads even
  when `package.json` is absent.
- The published npm tarball SHALL include the launcher and runtime files but
  exclude Rust build output.

## Dependencies

- None.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-249-AC-1 | An installed launcher from the packed npm artifact discovers one prefixed module, stages its configured entries, removes stale destination content, stamps a matching release version, and clean mode removes only the configured payload. | Test |
| FR-249-AC-2 | Missing roots, any source/destination overlap, and symbolic links anywhere in payload trees are refused without changing existing destinations; an absent individual optional source entry removes stale destination content after a successful stage. | Test |
| FR-249-AC-3 | Malformed package JSON is refused before staging, and the npm tarball excludes a populated local `rust/target` tree. | Test |
| FR-249-AC-4 | Release stamping preserves authored JSON object order and includes the version update in the payload transaction. | Test |
| FR-249-AC-5 | Clean mode succeeds under a matching release tag when `package.json` is absent and removes only configured payload entries. | Test |
| FR-249-AC-6 | A matching release tag with read-only metadata is refused before the helper changes staged payloads. | Test |
| FR-249-AC-7 | When rollback cannot restore an earlier destination, the helper keeps the transaction directory and reports its recovery path. | Test |
| FR-249-AC-8 | A payload entry named `package.json` is refused for a matching release tag even when the existing version already matches. | Test |
