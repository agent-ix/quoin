---
id: FR-278
title: "Record penetration-test and fuzzing evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-034"
    type: extends
  - target: "ix://agent-ix/quoin/FR-030"
    type: traces_to
---

# FR-278: Record penetration-test and fuzzing evidence

## Description

Finding-shaped evidence currently records scanner output without the context
needed to assess a penetration test or a fuzzing campaign. Quoin SHALL retain
typed security-test metadata with the finding-shaped scan and include it in the
record returned by `quoin evidence record`.

The record is a transcription. Quoin SHALL NOT run a tester or fuzzer, inspect
their files, infer an assurance verdict, or treat a crash as fixed merely
because a later run is clean.

## Behavior

- A penetration-test record SHALL name its scope, tester, independence status,
  and start and end instants. Each finding SHALL identify its linked
  vulnerability record and its retest state (`not_retested`, `open`, or
  `closed`).
- A fuzzing record SHALL name its target, harness, positive duration, corpus
  reference, and reported coverage metrics. Each reported crash SHALL identify
  its artifact and linked anomaly record. A clean run may have no crashes.
- `cargo-fuzz` and `libFuzzer` adapters SHALL read the native libFuzzer output
  lines; the `AFL++` adapter SHALL read the machine-readable `fuzzer_stats`
  key/value report. The caller SHALL supply campaign context and explicit
  crash-to-anomaly references in the adapter envelope. Quoin SHALL NOT infer
  those references from output text or filenames.
- `quoin evidence record --adapter pen-test --results <file>` SHALL accept only
  the `pen-test-evidence-v1` JSON object shown below. The `schemaVersion`,
  `scope`, `tester`, `independent`, `startedAt`, `endedAt`, and `findings`
  fields are required. `scope` is not empty and `tester` is not blank. An empty
  `findings` list states a test that found nothing: Quoin SHALL accept it and
  store the scan without a finding. Each finding requires `findingId`,
  `vulnerabilityRef`, and `retest`; `severity` and `message` are optional.
- `quoin evidence record` SHALL accept the `fuzzing-evidence-v1` JSON object
  shown below as `--results` for the `cargo-fuzz`, `libfuzzer`, and `afl++`
  adapters.
  `schemaVersion`, `target`, `harness`, positive `durationSeconds`, `corpus`,
  `anomalyRefs`, and `output` are required. Every `anomalyRefs` entry requires
  `artifact` and `anomalyRef`. `output` is the native tool text. cargo-fuzz and
  libFuzzer output SHALL contain a well-formed progress row with a native
  status token (`NEW`, `REDUCE`, `pulse`, `INITED`, `RELOAD`, or `DONE`) and at
  least one numeric `cov` or `ft` counter. An omitted counter is recorded as
  zero; later progress rows replace earlier coverage values. Both the
  standalone `Test unit written to <path>` form and LLVM's
  `artifact_prefix='<prefix>'; Test unit written to <path>` form are accepted;
  truncated announcements are refused. An LLVM `Slowest unit:` diagnostic and
  its `slow-unit-` artifact announcement are timing context, not crashes, and
  do not require or create an anomaly reference. When `corp: <count>/<size>` is
  reported, Quoin SHALL retain the count and the size string with its producer
  unit (such as `9b`, `10Kb`, `10KB`, or `1Mb`) in `corpus_count` and `corpus_size`.
  These optional fields are absent when the producer does not report `corp`.
  AFL++
  output SHALL contain numeric `saved_crashes`, `corpus_count`, `execs_done`,
  and `edges_found`; `saved_crashes` SHALL equal the number of `anomalyRefs`.
- A log SHALL prove how each run in it ended. A run starts at an `INFO: Seed:`
  line. A run that saved an input that is not a slow unit is a campaign with a
  crash. Any other run SHALL state its end: a `DONE` progress row, a
  `Done <n> runs in` line, or `run interrupted; exiting`. A log without that
  line was cut or its process was killed, and is refused.
- A run that saved no input SHALL show at least one execution, in the number of a
  progress row or in `Done <n> runs in`. A run without one tested nothing and is
  refused.
- A libFuzzer or sanitizer error in a run that saved no input SHALL refuse the
  log with the error line in the message. The crash cannot be linked to an
  artifact, and without one the record would read as clean. This covers crashes
  outside a fuzz unit, leaks at exit and errors after which the run went on.
- A run in which no input reached new code warns that the target may lack
  coverage instrumentation or may refuse every input. It is stored with this
  warning as a note.
- A run that was interrupted is stored, and the answer of `evidence record`
  names it in `unrepresented` (FR-034-AC-30).
- An AFL++ `saved_hangs` above zero SHALL be stored as a finding `afl-hangs`
  with the number in its message, and `saved_hangs` is retained as a metric. A
  report without `saved_hangs` is stored and the answer names the missing value.
  A line of `fuzzer_stats` without a `:` and an `execs_done` of zero are
  refused.
- Tool selection and result identity SHALL match a declared tool alias as a
  complete case-insensitive name followed by one valid version token such as
  `4.31c` or `1.0.0`; missing versions or extra name tokens are invalid.
- A vulnerability or anomaly reference SHALL match the qualified syntax
  `ix://<org>/<repo>/spec/<path>/<ID>`: `<org>` and `<repo>` are non-empty
  single segments; each path segment SHALL start with an ASCII letter or digit
  and contain only ASCII letters, digits, `.`, `_`, or `-`, and SHALL NOT be
  `.` or `..`; `<path>` is one or more such segments. `<ID>` SHALL be an
  uppercase document kind starting with a letter, followed by uppercase
  letters/digits, a hyphen, and one or more digits, such as `FR-278` or
  `ANOM-12`. Query strings, fragments and surrounding whitespace are invalid.
  A syntactically
  valid reference remains an authored link even when it points to a foreign or
  currently absent document. Quoin does not resolve links. Malformed references
  are refused both on adapter intake and when decoding stored scans.
- Quoin SHALL refuse malformed, incomplete or unsupported input before writing
  any scan or binding. Adapters SHALL run no process and perform no network or
  filesystem access.
- Quoin SHALL retain security-test metadata and links in the stored scan and
  include them in the `evidence record` response and verification report.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-278-AC-1 | A complete penetration-test envelope writes a finding-shaped record containing scope, tester, independence, dates, vulnerability references and retest states; missing required fields and invalid date order are refused without a write. | Test |
| FR-278-AC-2 | `cargo-fuzz` and `libFuzzer` native log samples preserve campaign target, harness, duration, corpus identifier, coverage and reported corpus count/size, and map each crash artifact to its explicitly supplied anomaly reference; native status and both complete crash-announcement forms are accepted, slow-unit announcements remain non-crashes, and malformed forms are refused. | Test |
| FR-278-AC-3 | An AFL++ `fuzzer_stats` sample preserves its reported execution and coverage metrics and maps each reported unique crash to exactly one explicitly supplied anomaly reference; mismatched crash counts are refused. | Test |
| FR-278-AC-4 | The stored scan and `evidence record` response expose typed security-test metadata and links; the JSON verification report exposes them under `securityTests`, and the human report displays each test and its linked records. | Integration |
| FR-278-AC-5 | Unknown fields, malformed output, absent campaign metadata, invalid references, undeclared tool names or extra identity words, and a report file with no content or in an unsupported form, are refused before a scan or binding is written. An empty `findings` list in a complete penetration-test envelope is not such a report (FR-278-AC-13). | Test |
| FR-278-AC-6 | Each adapter accepts text and returns parsed records without invoking an operating-system process or accessing files or networks. | Inspection |
| FR-278-AC-7 | `quoin evidence record --help` states the versioned envelope names and required fields; this requirement provides complete example envelopes for both input types. | Test |
| FR-278-AC-8 | Real libFuzzer logs of a crash, a timeout, an out-of-memory error and a leak are refused without the matching anomaly reference and stored as a finding with it. Each of these logs without its `Test unit written` line, a crash outside a fuzz unit, a leak at exit, and a sanitizer error before a regular end are refused with the error line, and nothing is written. | Test |
| FR-278-AC-9 | A real clean libFuzzer log is stored. The same log cut before its end, and one of two runs in a log without an end, are refused. An interrupted run is stored and named in `unrepresented`. | Test |
| FR-278-AC-10 | An AFL++ report with `saved_hangs` above zero is stored with a finding `afl-hangs` and the metric; one without `saved_hangs` names that in `unrepresented`; a line without `:` and an `execs_done` of zero are refused. | Test |
| FR-278-AC-11 | A libFuzzer log with an end whose rows and `Done` line all state 0 executions is refused, also as one of two runs; the same log with 1 execution is stored. | Test |
| FR-278-AC-12 | A libFuzzer log with the line `WARNING: no interesting inputs were found so far` is stored with a note of the record that quotes the line and its run. A log without the line has no such note. | Test |
| FR-278-AC-13 | A penetration-test envelope with a scope, a tester and an empty `findings` list is stored as a finding-shaped record with no finding, binds the criteria it discharges, and is reported by the audit as a scan with no open finding; with an empty scope or a blank tester it is refused without a write. | Test |

## Input examples

### Pen-test report

```json
{
  "schemaVersion": "pen-test-evidence-v1",
  "scope": ["api://payments"],
  "tester": "independent-assessor",
  "independent": true,
  "startedAt": "2026-12-20T10:00:00Z",
  "endedAt": "2026-12-20T11:00:00Z",
  "findings": [
    {
      "findingId": "PT-001",
      "vulnerabilityRef": "ix://agent-ix/quoin/spec/security/VULN-001",
      "retest": "open",
      "severity": "high",
      "message": "Input validation bypass"
    }
  ]
}
```

### Fuzzing report (libFuzzer; cargo-fuzz uses the same envelope)

```json
{
  "schemaVersion": "fuzzing-evidence-v1",
  "target": "parser::fuzz_target",
  "harness": "libfuzzer",
  "durationSeconds": 600,
  "corpus": "ix://agent-ix/quoin/spec/evidence/corpus/CORPUS-1",
  "anomalyRefs": [
    {
      "artifact": "artifacts/crash-1",
      "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-1"
    }
  ],
  "output": "#144 NEW cov: 3 ft: 7 corp: 2/9b exec/s: 10 rss: 31MB\nartifact_prefix='/tmp/corpus/'; Test unit written to artifacts/crash-1"
}
```

### Fuzzing report (AFL++)

```json
{
  "schemaVersion": "fuzzing-evidence-v1",
  "target": "parser::afl_target",
  "harness": "afl++",
  "durationSeconds": 900,
  "corpus": "ix://agent-ix/quoin/spec/evidence/corpus/CORPUS-2",
  "anomalyRefs": [
    {
      "artifact": "queue/crash-2",
      "anomalyRef": "ix://agent-ix/quoin/spec/anomalies/ANOM-2"
    }
  ],
  "output": "saved_crashes : 1\ncorpus_count : 22\nexecs_done : 900\nedges_found : 90\nsaved_hangs : 0"
}
```

All five native AFL++ values are retained; `saved_crashes` must equal the
number of linked crash artifacts.

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md),
  [FR-033](./FR-033-evidence-format-adapters.md),
  [FR-034](./FR-034-finding-shaped-evidence.md)
