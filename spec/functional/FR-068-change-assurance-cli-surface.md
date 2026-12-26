---
id: FR-068
title: "Producer-facing change assurance CLI surface"
type: FR
verification_method: test
evidence:
  - kind: test_case
    ref: rust/crates/quoin-core/tests/tc_457_change_assurance_boundary.rs
  - kind: test_case
    ref: rust/crates/quoin-cli/tests/tc_1322_change_assurance_exit_grammar.rs
relationships:
  - target: "ix://agent-ix/quoin/StR-001"
    type: "satisfies"
  - target: "ix://agent-ix/quoin/US-017"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-063"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-064"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-065"
    type: "requires"
---
# FR-068: Producer-facing change assurance CLI surface

## Description

Quoin SHALL expose the implemented FR-063 record, FR-064 attestation, retained
output intake, and FR-065 receipt contracts through supported
`quoin change-assurance` commands. Every command SHALL consume explicit caller
inputs and retained bytes only, and SHALL NOT become a producer, runner, or
scheduler for the work an attestation describes.

## Inputs

- `write-record`: one JSON change-assurance record body, from a
  named file or `-` for standard input.
- `prepare-attestation`: one JSON proof-attestation body without
   `retained_output` and `content_commitment`, plus `--output`, the path of the retained result
  file the attestation describes, and `--media-type`, its declared media type.
- `intake`: `--attestation`, an exact attestation JSON file, and
  `--output`, the exact retained result file it names.
- `receipt`: `--record`, a stored record id, and `--revision`;
  `--candidate-revision`; repeated `--select <proof-id>=<attestation-id>`;
  `--decisions`, a retained ix-flow decision
  history file; and optional `--audits`, retained FR-032 audit reports.
- `receipt` and `verify-receipt` also accept `--prior-external-baseline` and
  `--candidate-external-baseline` naming the retained manifest files for an
  [external configuration change](./FR-273-external-configuration-change-evidence.md).
  Each argument names a regular file. An omitted manifest, an inaccessible or
  missing file, or a path that does not resolve to a regular file produces
  incomplete evidence when the record requires that manifest. A readable file
  with malformed or noncanonical bytes produces an invalid receipt. A readable
  manifest over 4 MiB, an empty path or the stdin marker `-` causes exit 2
  without a receipt.
- `verify-receipt`: one receipt JSON file; it re-derives the receipt from the
  retained inputs the receipt names and compares the two byte for byte.
- `schema`: an optional `--name` naming one of the four normative assets.
- `record-digest`: `--record`, a stored record id, and `--revision`.
- `recover`: no input beyond `--repo`.
- `import-baseline`: `--mapping` and `--export`, the mapping and the export file
  of an outside system, `--revision`, `--captured-at`, optional `--fresh-until`
  and `--completeness`, and `--out`, the manifest file to write. The rules are
  those of [FR-294](./FR-294-system-settings-in-an-external-baseline.md). It uses
  no evidence store and takes no `--repo`.

`--repo` names the repository root holding the evidence store and defaults to
the working directory.

## Outputs

- `write-record` writes the record into the store at
  `records/<record_id>/<revision>.json` and reports its id, revision, path and
  FR-063 record digest.
- `record-digest` reports the FR-063 record digest of a stored revision, so an
  approver can write it into the `Approved-Record-Digest` trailer of the approval
  tag (Engineering Assurance FR-041).
- `prepare-attestation` emits the attestation JSON on standard output; it
  writes nothing.
- `intake` reports the retained attestation directory.
- `receipt` emits the FR-065 verification receipt.
- `verify-receipt` reports the outcome and whether the re-derived receipt equals the given one.
- `schema` emits one normative schema, or the four asset names when `--name`
  is omitted.
- `recover` reports the number of removed staging directories.
- `import-baseline` writes one external baseline manifest and reports its
  identity, digest, item count and completeness.

Every command accepts `--json` and emits canonical JSON on that flag, except
`schema --name`, which emits the packaged asset verbatim because a
re-serialization would no longer be the file consumers validate against.

## Behavior

- `prepare-attestation` SHALL derive `retained_output.size_bytes` and `content_commitment` from the bytes of the named
  output file and take `media_type` from the caller. It SHALL NOT derive any other field.
- `intake` SHALL retain the exact canonical attestation bytes and the exact
  output bytes as one atomic pair, and SHALL refuse an attestation whose
  recorded output size does not match the supplied bytes.
- Re-running `intake` with byte-identical inputs SHALL succeed and retain
  nothing new. An `attestation_id` collision with differing bytes SHALL be refused.
- `receipt` SHALL assemble its FR-065 verification input from the named stored
  record revision and its predecessors, the explicitly selected attestations and their
  retained outputs, the supplied decision history, and the supplied audit
  reports. A stored attestation that is not selected SHALL have no effect.
- When the record's external configuration delta names a proof and its selected
  attestation is absent from the store, Quoin SHALL preserve the selection and
  emit a receipt carrying `attestation_missing`. Reverification SHALL derive
  the same result given the same retained inputs. A different derived receipt
  causes exit 2.
- `receipt` SHALL preserve `unavailable` and `not_computed` results and missing
  evidence as their own outcomes and reasons, and SHALL NOT convert any of them
  into a pass or a failure.
- Command exit status SHALL be `0` for a `valid` receipt, `1` for an `invalid`
  or `incomplete` receipt, and `2` for a usage, parse, or integrity error. The
  emitted receipt remains the machine-readable result in every case.
- `recover` SHALL remove only staging directories left by an interrupted
  intake, and SHALL report the count it removed.
- `record-digest` SHALL hash the stored file bytes unchanged.
- `record-digest` SHALL write nothing.
- The `receipt` output and help text SHALL label `claimed_approval` as the event
  writer's claim that has not been verified by Quoin.
- A party relying on a `claimed_approval` approver SHALL re-run Engineering
  Assurance's `approval-verify` with `tag`, `record_id` and `record_digest` from the
  claim and a `repository` the relying party supplies.
- The relying party SHALL supply the trust for that re-run: its own allowed-signers
  file and gitsign identity, issuer and principal, or an allowed-signers file read at
  a ref the relying party protects, such as the head of its target branch. It SHALL
  NOT take trust from the claim's `trust`, and SHALL NOT take it from the record or
  from any revision the record names, because the record's author can write both
  (FR-063).
- The relying party SHALL compare the re-run with the claim, and the claim is relied
  on only when the re-run yields `approved` with the same approver, meaning,
  signature kind and signing time, and only when the record's `signed_approval.required` is true and
  the approver satisfies its `signature_kinds` and `approvers`.
- The same signing time means the same form: an equal `signed_at` and an equal
  `signed_at_source`, or `signed_at_missing` with the same reason on both. Any other
  difference, including a time against a missing time, means the claim is not
  relied on.
- The `receipt` output SHALL show a non-null `claimed_approval` as the approver,
  the time labelled as claimed by the signer with its source, and the meaning
  together. A claim whose time is missing SHALL show `time missing` and its reason,
  and no output SHALL substitute the verification time or any other instant.
- A party SHALL NOT rely on a `claimed_approval` approver when the record's
  `signed_approval.required` is false, because no approval was demanded for it.
- The re-run is a step of Engineering Assurance, not of Quoin.

## Error Conditions

A missing, unreadable, or non-JSON input, an input carrying a `digest` member (the schemas have none), an unknown schema name, a `--select` mapping naming an
unstored attestation, a record id and revision naming no stored record, and an output
whose bytes contradict the attestation's size or content commitment each fail with exit status `2` and a
message naming the offending input. No partial record, attestation, output, or
receipt is retained on any of these paths.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-068-CON-1 | No command SHALL execute the attested command, invoke Git, or perform a network request. The only process any command SHALL start is the `quoin-core` engine that decides the FR-063..FR-065 contracts, reached through the single FR-096 boundary module. (Amended at [quoin#457](https://github.com/agent-ix/quoin/issues/457), which moved those contracts out of TypeScript; before the cutover the surface decided them in process and spawned nothing at all.) | Architecture | Inspection |
| FR-068-CON-2 | No command SHALL infer a candidate revision, proof id, command binding, tool or configuration identity, result, environment, or decision. Sizes computed from named bytes are not inferences. | Integrity | Test |
| FR-068-CON-3 | No command output or help text SHALL make an identity, authorization, non-repudiation, or certification claim of its own; the receipt's `claimed_approval` reports the event writer's claim, labelled as a claim (FR-065). | Responsibility | Inspection |
| FR-068-CON-4 | The library contracts, stored layout, and schema assets SHALL be unchanged by this surface, and records of the current record schema version SHALL remain readable. | Compatibility | Test |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-068-AC-1 | `write-record` writes an explicit record body, retains it at its `(record_id, revision)` path, and reports id, revision and path; a body carrying an undeclared field is refused with exit 2 and nothing is retained. | Test |
| FR-068-AC-2 | `prepare-attestation` derives only the retained output's media type and size and the content commitment from the named file and the caller's flag, and refuses a body that supplies `retained_output` or `content_commitment`. | Test |
| FR-068-AC-3 | `intake` retains exact attestation and output bytes atomically; a contradicting size or content commitment is refused, an identical re-intake is idempotent, and an `attestation_id` collision with differing bytes is refused. | Test |
| FR-068-AC-4 | `receipt` builds its verification input only from the named record, parents, explicit selections, decision history, and audits; an unselected stored attestation changes no receipt field. | Test |
| FR-068-AC-5 | `unavailable`, `not_computed`, and missing evidence appear as their own receipt outcomes and reasons and are never converted to a pass or a failure. | Property |
| FR-068-AC-6 | Exit status is 0 for `valid`, 1 for `invalid` and `incomplete`, and 2 for usage, parse, and integrity errors, with the receipt still emitted for the first two. | Test |
| FR-068-AC-7 | `verify-receipt` accepts a receipt that equals, byte for byte, the receipt re-derived from its named retained inputs, and refuses one whose semantic field was altered. | Test |
| FR-068-AC-8 | `schema` lists the four normative asset names and emits each by name byte-identically to the packaged asset; an unknown name is refused with exit 2. | Test |
| FR-068-AC-9 | `recover` removes only interrupted-intake staging directories, reports the count, and leaves retained records, attestations, and outputs untouched. | Test |
| FR-068-AC-10 | Golden fixtures for a record, an attestation, and a valid receipt reproduce byte-identical canonical JSON through the CLI (CON-4). | Integration |
| FR-068-AC-12 | `write-record` and `record-digest` report the same digest for a stored revision, equal to `sha256:` plus the SHA-256 hex of the file's bytes, and `record-digest` of an unstored revision fails with exit 2 and writes nothing. | Test |
| FR-068-AC-13 | The `receipt` output and help text name a non-null `claimed_approval` as a claim not verified by Quoin and name `approval-verify` as its re-verification, with trust supplied by the relying party and not taken from the claim, the record or a revision the record names; a claim under a record whose `signed_approval.required` is false is documented as not relied on. | Inspection |
| FR-068-AC-11 | Static boundaries prove no command executes an attested command or performs Git or network work, that the one process boundary any command reaches is the FR-096 engine module, and that no output or help text makes an identity, authorization, non-repudiation, or certification claim (CON-1, CON-3). | Inspection |
| FR-068-AC-14 | The `receipt` output for a non-null `claimed_approval` shows the approver, the time labelled as claimed by the signer with its `signed_at_source`, and every meaning value together; a claim with `signed_at_missing` shows `time missing` with its reason and no other time; and the help names the time as the signer's own claim, never replaced by another time, and defines the same signing time as the same form. | Test |

## Dependencies

- **Upstream**: [FR-063](./FR-063-change-assurance-record-integrity.md),
  [FR-064](./FR-064-proof-attestation.md), and
  [FR-065](./FR-065-change-assurance-verification.md).
- **Downstream**: `agent-ix/engineering-assurance#9` consumes these commands for
  PGM-01 compatibility fixtures; `agent-ix/quoin#323` inventories native-result
  adapters against this surface.
