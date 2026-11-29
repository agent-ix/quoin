---
id: NFR-025
title: "Evidence and accepted-corpus bytes are immutable across the port"
type: NFR
quality_attribute: reliability
relationships:
  - target: "ix://agent-ix/quoin/FR-098"
    type: "constrains"
  - target: "ix://agent-ix/quoin/FR-100"
    type: "constrains"
---

# NFR-025: Evidence and accepted-corpus bytes are immutable across the port

## Statement

Quoin SHALL leave every existing stored evidence byte and every accepted-corpus
byte unchanged across the port, including cutovers, reverts and deletion changes.
Record identifiers are opaque and are not derived from content; existing
identifiers are preserved unchanged.

## Scope

- Applies to: every record under the Quoin evidence store root — evidence,
  measurement, intervention, operational and change-assurance records — and every
  accepted-corpus byte reachable from the governed corpus.
- Record identity: a record takes an opaque UUID (v4) `recordId` and a
  `<recordId>.json` name, not an identifier derived from content. Existing
  identifiers are read as opaque strings and no existing stored file is
  rewritten.
- Operational context: each cutover change, each revert of a cutover, each
  deletion change, and the corpus consolidation.
- Not applied to: the contents of the `corpus/` submodule, which belong to
  `agent-ix/qa-corpus` and are read rather than guaranteed by this repository;
  and generated build output, which carries its own provenance.

## Rationale

A record cites another record by its opaque identifier. Because no identifier
is derived from content, a serialization change cannot orphan a citation; what
the port must not do is rewrite a stored byte, and git, which addresses
content, shows any such rewrite as a diff.

The accepted corpus has the same property for a different reason: it is the
population that every measurement figure in this repository is quoted against.
Rewriting a corpus byte silently redefines every historical rate without
invalidating the report that carries it.

The guarantee must hold in both directions. A cutover that is reverted must
restore the retained invocation without having left a rewritten byte behind, or
a claimed reversibility is not reversibility.

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
|--------|--------|-----------|--------|
| Existing record identity changes across a cutover | 0 | 0 | Inspection |
| Stores whose read-and-re-serialize round trip is not byte-identical | 0 | 0 | Test |

## Verification

NFR-025-AC-3 and the round-trip metric are verified by reading and re-serializing
stored records, historical assurance records included, and comparing the bytes. No
test does this yet.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-025-AC-3 | Reading and re-serializing every store without regenerating identity fields returns byte-identical records, including historical assurance records. | Test |
| NFR-025-AC-6 | Withdrawn: there is no retained writer whose output new records could be compared with; new records are checked by behavior under FR-063 and FR-064 (id not reused). | Withdrawn |

## Dependencies

- **Upstream**: [FR-098](../functional/FR-098-semantic-and-identity-parity.md) and [FR-100](../functional/FR-100-rust-evidence-measurement-change-assurance.md), which implement the single canonicalization path.
- **Downstream**: [FR-100](../functional/FR-100-rust-evidence-measurement-change-assurance.md), whose FR-100-CON-3 read-only corpus boundary this NFR constrains.
