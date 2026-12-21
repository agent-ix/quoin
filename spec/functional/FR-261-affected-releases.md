---
id: FR-261
title: "List the shipped releases that contain a vulnerable component, from each release commit's snapshot"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-166"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-167"
    type: "depends_on"
  - target: "ix://agent-ix/engineering-assurance/FR-047"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-051"
    type: "references"
---

# FR-261: List the shipped releases that contain a vulnerable component, from each release commit's snapshot

## Description

Tracked by Linear PLAT-2409. When an advisory names a vulnerable package, a
manufacturer must know at once which of its shipped releases contain it,
because reporting clocks such as the CRA's 24-hour early warning run from
awareness. Each release commit carries the release evidence snapshot
(FR-166, FR-167; engineering-assurance FR-051), whose SOUP rows name every
component and version the release shipped. `quoin release affected` SHALL
answer, for every release tag, whether the release contains a queried package
at an affected version, from that snapshot as committed, and SHALL write the
answer as a record a reporting clock or a VEX statement can cite.

Whether a tag is a signed release is Engineering Assurance's answer
(`release-verify`, engineering-assurance FR-047), supplied as data. Quoin runs
no signature check.

## Inputs

- `--repo <dir>` (default `.`) and `--tags <pattern>`, a `git tag --list`
  pattern (default `*`).
- The query, one of:
  - `--advisory <file>`: an OSV advisory. Its `id`, `aliases`, and each
    `affected` entry's package (its `purl`, or one built from a known
    `ecosystem` and `name`), `versions` and `ranges`.
  - `--purl <purl>` with one or more `--version <v>`.
- `--release-verify <file>`, repeatable: an engineering-assurance
  `release-verify` result or an array of them.
- `--as-of <instant>`, stated in the answer as supplied.
- `--repository <owner/name>`, `--out <path>` (must not exist), `--json`.

## Outputs

- Markdown by default, or with `--json` one canonical JSON object with
  `schema` `quoin.affected-releases/v1`, the query, `as_of`, one entry per tag
  in tag order and a summary. With `--out`, the JSON is also written to that
  file.
- Each release entry carries the tag, the commit it peels to, the snapshot
  path read, the release-verify status (`released`, `not_released` or
  `not_checked`), the approver of a `released` result, the state, and the
  matching SOUP rows with a verdict each.

## Behavior

- Quoin SHALL read each snapshot from git at the tag's commit, never from the
  work tree.
- For a tag with a `released` result, Quoin SHALL read the snapshot at the
  `release.snapshot_path` that result names. Otherwise Quoin SHALL read the
  first file, in path order, that the tag's commit adds over its first parent
  and that parses as a `quoin.release-snapshot/v1` snapshot. A commit with no
  parent is not searched.
- A SOUP row matches a queried package when the row's purl without version,
  qualifiers and subpath, with its type in lowercase, equals the package's.
- A row's version is affected when the query lists it exactly, or when a
  `SEMVER` or `ECOSYSTEM` range holds it: the events are ordered by version
  (`introduced: 0` first); `introduced` at or below the version starts the
  affected span, `fixed` at or below the version ends it, and a
  `last_affected` below the version ends it. Versions compare numerically
  segment by segment, a pre-release before its release, build metadata
  ignored. A row whose version is `not stated`, or a range of another type or
  with a `limit` event, is `unknown`.
- A release is `affected` when any matching row is affected; otherwise
  `unknown` when any matching row is unknown or no snapshot was found;
  otherwise `not_affected` when a row matched; otherwise `not_present`.
- A release with no `released` result SHALL still be answered and SHALL say
  `not_checked` or `not_released`; the summary counts affected releases and,
  separately, those whose result was `released`.
- The answer SHALL NOT decide exploitability, write a VEX statement or start a
  reporting clock.
- `--out` SHALL refuse an existing file. A query that names no package is
  refused with `affected.empty_query`.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-261-AC-1 | An OSV advisory with an introduced and fixed range becomes a query, and purls compare without version, qualifiers or subpath. | Test |
| FR-261-AC-2 | Range evaluation follows introduced, fixed and last_affected; a GIT range and a `not stated` version are unknown. | Test |
| FR-261-AC-3 | Over four release tags, the release shipping an affected version is `affected`, one shipping the fixed version is `not_affected`, one without the package is `not_present` and one with no snapshot is `unknown`, each from the snapshot in its own commit even after the work tree changed. | Test |
| FR-261-AC-4 | A `released` result's approver is carried and counted as verified; a tag with no result is `not_checked`, one with `not_released` says so. | Test |
| FR-261-AC-5 | Two runs give identical JSON, and the Markdown shows each release's state, components and signed-release status. | Test |
| FR-261-AC-6 | A query naming no package is refused with `affected.empty_query`. | Test |

## Constraints

Fixtures SHALL use `example.invalid` identities and made-up packages and
advisories.
