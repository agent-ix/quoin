---
id: FR-100
title: "Provide evidence, measurement and change-assurance capability in Rust"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-096"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-099"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-098"
    type: "requires"
---

# FR-100: Provide evidence, measurement and change-assurance capability in Rust

## Description

Quoin SHALL implement its evidence store, change-assurance, audit, advisory,
assurance, graph-analysis and measurement behaviour in Rust crates reached
through the `quoin-core` boundary, keeping one evidence store and one
measurement model and consuming shared assurance capability from
`engineering-assurance`.

## Inputs

- The existing evidence, measurement, intervention, operational and
  change-assurance records under the evidence store root.
- Producer-supplied evidence documents and their declared adapters.
- The enumerated corpus and the completed module set.
- `engineering-assurance`'s published capability for advisory floors, package
  audit, bounded producer execution, evaluation and evidence reporting, and
  corpus accounting.

## Outputs

- Canonical evidence, measurement and change-assurance records written to the
  single Quoin evidence store.
- Audit, advisory, assurance-case, graph-analysis and portfolio reports as
  versioned boundary result documents.
- A recorded three-part retention answer for each capability kept local.

## Behavior

- Quoin SHALL break the `evidence`-to-`change-assurance` dependency cycle and the
  `auditor`-to-`advisor` dependency cycle before any crate implementing those
  capabilities exists.
- `quoin-store` SHALL own evidence-store display/storage serialization,
  UUID record-identity assignment and atomic record replacement. Quoin SHALL obtain RFC 8785 encoding from the
  `quire-canonical` dependency rather than implement another encoder.
- Every other crate SHALL obtain store identity and write operations from
  `quoin-store` rather than implement them. Native boundary JSON SHALL use
  the same RFC 8785 dependency. Canonical serialization SHALL NOT be taken from
  `engineering-assurance`, because Quoin owns the identity domain its evidence
  store depends on.
- `quoin-store` SHALL serialize a record to a temporary file and replace the
  target by atomic rename, SHALL detect and remove an orphaned temporary left by
  an interrupted write, and SHALL refuse a torn record rather than reading it.
- `quoin-evidence` SHALL preserve the on-disk store layout, the
  `STORE_SCHEMA_VERSION` value and the canonical record serialization, so that
  reading and re-serializing every store in the ecosystem returns byte-identical
  records.
- `quoin-change-assurance` SHALL preserve record integrity checking, proof
  attestation and verification verdicts, including each refusal for a stale,
  tampered or mismatched record.
- `quoin-auditor` SHALL carry both audit and advisory behaviour in one crate.
- `quoin-assurance` SHALL preserve approval checking, matrix construction and
  generic evidence verification. `quoin-compliance` SHALL preserve the
  assurance-case view, authored-argument operations, clause-discharge
  operations and verification that consumes a discharge report.
- `quoin-graph-analysis` SHALL preserve the read-only graph analysis.
- The measurement crates SHALL preserve the existing measurement-record
  capability: collection validation against an active MeasurementPlan, the
  retained record envelopes, comparison, reporting, portfolio rendering and the
  governed graph projection.
- They SHALL NOT restate the corpus-measurement capability — measurement states,
  failure partitions and published rates. That subsystem was disposed of under
  [#388](https://github.com/agent-ix/quoin/issues/388) rather than ported, its
  requirements FR-084..FR-092 are withdrawn, and its results are retained at
  `analysis/corpus-measurement/`. Re-implementing it in Rust would be reviving a
  closed gate's one-shot harness; the capability class is corpus accounting,
  which the implementation-language policy places in `engineering-assurance`.
- Quoin SHALL remain advisory and read-only over the governed corpus and SHALL
  write no corpus byte.
- Before implementing a capability for advisory floors, package audit, bounded
  producer execution, evaluation or evidence reporting, or corpus accounting,
  Quoin SHALL consume `engineering-assurance`'s implementation; if `engineering-assurance` does not
  supply it, then Quoin SHALL file a gap ticket in `engineering-assurance`
  rather than growing a local substitute.
- For each capability retained locally, Quoin SHALL record a three-part answer —
  whether it has to be local, whether it is Rust, and whether it belongs in
  shared tooling —
  and SHALL record the reason when the third answer is no.
- The evidence store SHALL remain Quoin's, and Quoin SHALL NOT take a dependency
  on `engineering-assurance` for evidence retention.

## Error Conditions

An unreadable store, a record that does not parse, a store schema version
the implementation does not support, a producer document that does not validate
against its declared adapter, and an absent `engineering-assurance` capability
each produce a distinguishable refusal and are never reported as an empty but
successful report.

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-100-CON-1 | Quoin SHALL NOT create a second evidence store, evidence model or measurement model. | Architecture | Test |
| FR-100-CON-2 | Quoin SHALL NOT reimplement a capability `engineering-assurance` publishes. | Responsibility | Inspection |
| FR-100-CON-3 | The Rust implementation SHALL NOT write a governed-corpus byte. | Data Integrity | Test |
| FR-100-CON-4 | RFC 8785 encoding SHALL NOT be reimplemented in Quoin; it SHALL use `quire-canonical`. Store identity and atomic-write behaviour SHALL NOT be reimplemented outside `quoin-store`. | Architecture | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-100-AC-1 | `cargo tree --manifest-path rust/Cargo.toml` shows no dependency cycle among the workspace crates. | Test |
| FR-100-AC-2 | Reading and re-serializing every store reachable in the ecosystem through `quoin-store` returns byte-identical records, and `STORE_SCHEMA_VERSION` is unchanged. | Test |
| FR-100-AC-3 | Withdrawn: the retained implementation is gone, so there is no second classification to agree with; each refusal's classification is asserted by FR-065-AC-2 through AC-7 (id not reused). | Withdrawn |
| FR-100-AC-4 | Each measurement collection and report produced by the Rust crates carries the same record envelope, plan binding, comparison verdict and rendered figures as the retained TypeScript produces for the same inputs. The comparison is against a report the retained implementation can still generate; it is not stated over the corpus-measurement report, whose generator #388 disposed of. | Test |
| FR-100-AC-5 | Withdrawn: Quoin corpus measurement was disposed under #388; FR-100-CON-3 governs the surviving read-only boundary; this identifier is not reused. | Withdrawn |
| FR-100-AC-6 | Every locally retained assurance capability carries a recorded three-part retention answer, and a capability with no recorded answer fails the gate. | Test |
| FR-100-AC-8 | A static check over a named non-empty population of crate sources finds store identity and atomic-write operations implemented only in `quoin-store`, RFC 8785 encoding delegated to `quire-canonical`, and fails when a second implementation is planted. | Test |
| FR-100-AC-9 | An interrupted record write leaves no torn record readable and no orphaned temporary file after the next run, and concurrent writes to one store root produce a readable store with every completed record intact. | Test |
| FR-100-AC-10 | The store JCS adapter and native boundary encoder emit the literal RFC 8785 bytes for supplementary-plane versus BMP member names, integer-shaped names, negative zero, integral floats, and exponent thresholds; their output is unchanged by `serde_json/preserve_order`. | Test |
| FR-100-AC-11 | Existing RFC 8785 serialization vectors remain byte-identical after encoder adoption. Assurance-record identifiers are opaque UUIDs, with all affected stored identifiers, paths and citations listed before landing. The pretty form remains display/storage only. | Test |
| FR-100-AC-12 | Every Rust workspace crate has exactly one role in the workspace role map, and a check fails when any spec or evidence crate reaches a compliance crate through the all-features dependency graph; `quoin-cli` is the named exception until Split 2. | Test |
| FR-100-AC-13 | The core runtime exposes a typed caller-supplied operation extension, and both `quoin-cli` and `quoin-soup` compose compliance operations through the same extension while preserving each operation's existing payloads, diagnostics and exit status. | Test |

## Dependencies

- **Upstream**: [FR-096](./FR-096-versioned-rust-engine-boundary.md), [FR-098](./FR-098-semantic-and-identity-parity.md) and [FR-099](./FR-099-rust-catalog-and-validation-capability.md); [FR-030](./FR-030-evidence-store.md) and [FR-063](./FR-063-change-assurance-record-integrity.md), whose behaviour it preserves; [NFR-023](../non-functional/NFR-023-figures-carry-their-provenance.md), which constrains every figure the surviving measurement renderers print. NFR-021 and NFR-022 are withdrawn with the corpus-measurement harness they constrained and are deliberately not cited here.
- **Downstream**: [NFR-025](../non-functional/NFR-025-immutable-evidence-and-corpus-bytes.md) constrains it.

> **PLAT-989 change note (2026-10-05):** RFC 8785 encoding moves to the shared
> dependency. Quoin retains its identity-domain rules and storage format. Boundary JSON now
> follows RFC 8785 UTF-16 order and number spelling instead of code-point ordering.
