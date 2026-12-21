---
id: FR-116
title: "Record penetration-test and fuzzing evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-034"
    type: extends
  - target: "ix://agent-ix/quoin/FR-030"
    type: traces_to
---

# FR-116: Record penetration-test and fuzzing evidence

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
- Quoin SHALL refuse malformed, incomplete or unsupported input before writing
  any scan or binding. Adapters SHALL run no process and perform no network or
  filesystem access.
- Quoin SHALL retain security-test metadata and links in the stored scan and
  include them in the `evidence record` response and verification report.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-116-AC-1 | A complete penetration-test envelope writes a finding-shaped record containing scope, tester, independence, dates, vulnerability references and retest states; missing required fields and invalid date order are refused without a write. | Test |
| FR-116-AC-2 | `cargo-fuzz` and `libFuzzer` native log samples preserve campaign target, harness, duration, corpus and coverage, and map every reported crash to its explicitly supplied anomaly reference. | Test |
| FR-116-AC-3 | An AFL++ `fuzzer_stats` sample preserves its reported execution and coverage metrics and maps each reported unique crash to exactly one explicitly supplied anomaly reference; mismatched crash counts are refused. | Test |
| FR-116-AC-4 | The stored scan and `evidence record` response expose typed security-test metadata and links; the JSON verification report exposes them under `securityTests`, and the human report displays each test and its linked records. | Integration |
| FR-116-AC-5 | Unknown fields, malformed output, absent campaign metadata, invalid references, and empty or unsupported reports are refused before a scan or binding is written. | Test |
| FR-116-AC-6 | Each adapter accepts text and returns parsed records without invoking an operating-system process or accessing files or networks. | Inspection |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md),
  [FR-033](./FR-033-evidence-format-adapters.md),
  [FR-034](./FR-034-finding-shaped-evidence.md)
