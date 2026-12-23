---
id: FR-300
title: "Record results of a built image"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: extends
  - target: "ix://agent-ix/quoin/FR-032"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-115"
    type: "requires"
---
# FR-300: Record results of a built image

## Description

Some results are about a built image and not about a test function in the source: the
result of a test run on an image, or the verdict of a monitor over the events of a
running device. Quoin SHALL record such a result as a run entry that names the image,
count it for the criteria it states without asking for a mock inspection, and show in
the matrix which image each result was of.

A writer of these results uses the entry types that Quoin publishes, and Quoin reads no
format of the writer.

## Inputs

The `entries` payload of `quoin evidence record`, `{"entries": [...]}`. The types of the
payload, `EntriesDocument`, `RunEntry`, `Outcome` and `ImageDigest`, are declared once,
in the crate `quoin-evidence-types`, which a writer can depend on without the store.

An entry names an image with `config.image`, written `sha256:` and 64 lower-case
hexadecimal digits. Its `symbol` does not hold the digest, so that a later result of
another image replaces an earlier one (FR-030).

## Behavior

An entry that has `config.image` and no `path` is an image result. No source test
produced it, so there is no test that could stand in for the behaviour, and the
`mocked-confirmation` check of FR-032 does not ask for an inspection of it. A stand-in
that an inspection did find under its symbol still counts. Every other rule of FR-032
applies to it as to any result.

`quoin matrix` lists, for each criterion, the images of the results that state the
criterion in the newest run of each suite, passing or not. The list does not change the
evidence status.

## Outputs

In JSON, a criterion has `images`, a list of `{image, outcome, suite, timestamp}` in the
order of image, suite, timestamp and outcome. It is left out when it is empty. In text,
the detail of the criterion names each one.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-300-AC-1 | `quoin evidence record` stores an `entries` payload serialised from `EntriesDocument`, with the image of each entry unchanged. | Test |
| FR-300-AC-2 | An entry whose `config.image` is not `sha256:` and 64 lower-case hexadecimal digits is refused, and no run is stored. | Test |
| FR-300-AC-3 | A criterion whose bound results are all passing image results is healthy and `bound` in `quoin matrix`, with or without `quoin evidence inspect-mocks` for the suite. A passing result without an image in an uninspected suite leaves its criterion not healthy, and so does one that has a `path`. | Test |
| FR-300-AC-4 | `quoin matrix` names, as JSON and as text, the image, outcome, suite and time of each result of the newest run of each suite that states the criterion, also of a failing one that never passed. | Test |
| FR-300-AC-5 | After a failing image result the criterion is `stale`; after a later passing result of the same symbol with another image it is `bound` again, and the matrix names the new image. | Test |

## Dependencies

- [FR-030](./FR-030-evidence-store.md), [FR-032](./FR-032-evidence-auditor.md) and [FR-115](./FR-115-evidence-backed-test-matrix.md).
