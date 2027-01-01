---
id: FR-310
title: "Static analysis: named exceptions and the source that was read"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-034"
    type: extends
  - target: "ix://agent-ix/quoin/FR-296"
    type: requires
---
# FR-310: Static analysis: named exceptions and the source that was read

## Description

A static analysis reads source files and lists places that break a rule. Quoin reads its report as a finding-shaped
scan (FR-034). Three things were missing before such a scan could stand beside the tests of a criterion: a reader of
Clippy, which writes no SARIF, the person who accepts a finding, and the version of the code that the analysis read.

Quoin SHALL read the output of Clippy, SHALL close a finding that a named person accepts in one version of one file,
and SHALL say when the newest scan of a suite read other files than there are now. Quoin runs no analysis.

The rules below hold for the adapters `sarif` and `cargo-clippy`. A dependency scan is about packages and a
penetration test about a system; neither reads source files.

## Inputs

| Input | Meaning |
| --- | --- |
| `quoin evidence record --adapter cargo-clippy --results <file>` | The standard output of `cargo clippy --message-format=json`. |
| `spec/evidence/scan-exceptions.yaml` | The accepted findings. Optional. |
| `spec/evidence/footprints.yaml` | The files that the analysis of a suite reads (FR-296). Optional. |

The exception file is a closed mapping with `protocol: quoin.scan-exceptions/v1` and `exceptions`, a list of entries
with `suite`, `rule`, `path`, `line`, `object` (the Git object id of the file when the finding was accepted, as
`git hash-object <path>` prints it), `name` (who accepts it), `reason` and `date` (`YYYY-MM-DD`).

## Behavior

### Clippy

- Each diagnostic with a code or a place SHALL be one finding, with the code as its rule, or `unclassified`. Cargo
  repeats a diagnostic for each target of a crate; the same rule at the same place with the same text is one finding.
- A diagnostic without a code and a place, such as `2 warnings emitted`, SHALL be named in `unrepresented`.
- `ruleset` SHALL name the local packages that Cargo finished.
- A run whose `build-finished` says `success: false` SHALL be refused with its findings. A lint at level `deny` makes
  its crate fail, and Cargo does not check the crates that need it. `-- --cap-lints warn` runs such lints to the end.
- Output without exactly one trailing `build-finished`, without a finished local package, or with a line that is not
  JSON SHALL be refused.
- The record SHALL have a note that the output says neither which lints were on nor that Clippy wrote it, because
  `cargo check` writes the same lines.

### Exceptions

- An exception SHALL close the open findings of its suite with its rule, path and line, if the file is the object
  that it names and was not changed after the results were written. The finding then has `closed: excepted` and
  `accepted` with the name, the reason and the date.
- An exception that closes nothing SHALL be named in the notes with the reason.
- If the file is not of the form above, or one entry of it lacks a name, a reason or a valid date, then Quoin SHALL
  refuse the recording and write nothing.

### The source

- When the footprint file declares paths for the suite, the record SHALL state them in `source`, in the form and with
  the rules of FR-296. Without a declaration the record has no `source`.
- `quoin evidence audit` SHALL compare the objects of the newest scan with the files on disk. When one differs, or
  the scan could not state one, the check `scan-result` SHALL be in `unevaluated` for each criterion bound to the
  scan, with the changed paths or the reason. The criterion is then not healthy, whatever its tests say.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-310-AC-1 | Each diagnostic of a captured Clippy run is a finding with its rule, level, file and line, a repeated one is one finding, and the record names the packages that were checked. | Test |
| FR-310-AC-2 | A run that failed, output without its end, output without a local package and a line that is not JSON are refused and nothing is written. A clean run is recorded with a note about the lints. | Test |
| FR-310-AC-3 | An exception closes the finding that it names and leaves the others open. The record keeps the name, the reason and the date. | Test |
| FR-310-AC-4 | An exception without a name, a reason, a valid date or a path in the repository refuses the recording. | Test |
| FR-310-AC-5 | An exception for another line, for another version of the file, or for a file changed since does not apply, and a note says why. | Test |
| FR-310-AC-6 | A record states the objects of the declared paths, and has no `source` without a declaration. | Test |
| FR-310-AC-7 | After a change of a declared file the criterion is not healthy and the check names the path. With the old content back it no longer has that check. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-310-CON-1 | A recorded scan SHALL NOT be changed by a later exception. The scan is recorded again. | Design | Inspection |

## Dependencies

- **Upstream**: [FR-034](./FR-034-finding-shaped-evidence.md), [FR-296](./FR-296-state-the-source-of-a-recorded-run.md)
- **Downstream**: [FR-032](./FR-032-evidence-auditor.md)
