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

`config` is also the dimension map of FR-035. A `config.image` of any other value is an
ordinary dimension: it is stored and read as such, and it is neither an image result
nor listed in the matrix.

An entry whose `config.image` is such a digest and that has no `path` is an image result.
The `mocked-confirmation` check of FR-032 does not ask for an inspection of it when both
of these hold:

- the tool of its run is no test runner in the table of FR-032-AC-37;
- an inspection of its run, when there is one, gives it no reason other than
  `no-test-found`. An inspection of another run is none of this run.

Otherwise it is treated as any result. A stand-in that an inspection did find under its
symbol still counts. Every other rule of FR-032 applies to it as to any result.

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
| FR-300-AC-2 | An entry whose `config.image` is not `sha256:` and 64 lower-case hexadecimal digits, such as `ubuntu-22.04`, is stored and read as an ordinary dimension, also when a later run of the suite is recorded. It is no image result: it asks for an inspection as any result, and the matrix lists no image for it. | Test |
| FR-300-AC-3 | A criterion whose bound results are all passing image results of a tool that is no test runner of FR-032-AC-37 is healthy and `bound` in `quoin matrix`, with no inspection of the run, or with one that gives them no reason other than `no-test-found`. An image result of a test runner is never exempt, and neither is one for which an inspection of its run states another reason. A passing result without an image in an uninspected suite leaves its criterion not healthy, and so does one that has a `path`. | Test |
| FR-300-AC-4 | `quoin matrix` names, as JSON and as text, the image, outcome, suite and time of each result of the newest run of each suite that states the criterion, also of a failing one that never passed. | Test |
| FR-300-AC-5 | After a failing image result the criterion is `stale`; after a later passing result of the same symbol with another image it is `bound` again, and the matrix names the new image. | Test |
| FR-300-AC-6 | A library caller can ask whether a stored result counts as image evidence for a criterion using the matrix's current binding and inspection rules. The caller uses the same readable run snapshot as the auditor. A run or ownership ledger that could not be read does not prevent a decision for a readable run of another suite. A skipped result is not counted. | Test |

## Dependencies

- [FR-030](./FR-030-evidence-store.md), [FR-032](./FR-032-evidence-auditor.md) and [FR-115](./FR-115-evidence-backed-test-matrix.md).
