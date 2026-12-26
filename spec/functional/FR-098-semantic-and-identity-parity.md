---
id: FR-098
title: "Preserve semantic and identity parity across every port"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-096"
    type: "requires"
---

# FR-098: Preserve semantic and identity parity across every port

## Description

Quoin SHALL preserve the observable semantics of every ported capability,
including each refusal and non-success path, and SHALL produce canonical
serializations whose bytes are determined by the parsed value alone. No digest is computed or compared anywhere in the port, with two exceptions: the FR-063 record digest that binds a signed approval to the exact record bytes, and the digest of a raw-evidence file that the FR-060 report compares with the record before it makes an operational claim.

## Inputs

- The retained TypeScript entry point for the capability under port.
- The `quoin-core` operation replacing it.
- Golden corpora: `tests/fixtures`, this repository's own `spec/`, `plan/` and
  `reviews/` trees, and one external spec corpus named by repository in the
  checked-in differential manifest.
- Every canonical record in each reachable store, where the
  reachable set is the evidence store root under the caller-selected
  configuration root together with each store root named in the checked-in store
  inventory, and an absent inventory refuses the replay rather than narrowing
  it.

## Outputs

- A native fixture replay report per candidate revision comparing canonical
  stdout, exit status and normalized diagnostic shape.
- A record replay report naming the population replayed and the count of
  records whose bytes differ.
- A parity refusal naming the first differing input.

## Behavior

- The native fixture suite SHALL replay every retained request against the
  `quoin-core` operation and compare its canonical-JSON result, exit status
  and normalized diagnostic shape with the committed expected fixture captured
  from the retained implementation before cutover.
- Quoin SHALL treat a validation verdict as contractual and SHALL treat
  diagnostic message text as non-contractual.
- Quoin SHALL preserve every refusal and non-success path a ported capability
  had, including refusals for malformed input, stale records, tampered records
  and unavailable hosts.
- Quoin SHALL obtain RFC 8785 encoding from `quire-canonical` and implement
  store identity and atomic-write operations only in `quoin-store`.
- That path SHALL produce the same JCS bytes for the same parsed value,
  whatever the member order of the source document. Record identifiers
  are opaque random UUIDs (v4) assigned once when a record is written, stored,
  and compared as exact strings, and a record is stored as `<recordId>.json`;
  an identifier is never derived from content.
- Quoin SHALL keep the strict JSON parser's refusal boundary — its refusal of a
  UTF-8 byte-order mark, of non-fatal UTF-8 and of trailing content — ahead of
  canonicalization, because those refusals guard it rather than follow it.
- Before a store-backed capability cuts over, Quoin SHALL read every record in
  every reachable store through Rust, write it back, and SHALL refuse the
  cutover if the written bytes differ from the stored bytes.
- Quoin SHALL canonicalize `-0` and `0` to one JCS form, keep a `__proto__`
  member as data, and order integer-like member names as strings in JCS and
  numerically in the pretty canonical form.
- The former retained TypeScript `fast-check` population under `tests/props`
  was absent at native cutover. Its one-to-one port obligation is withdrawn
  with FR-098-AC-6; future native regression properties are scoped by their
  own criteria.
- If Rust disagrees with a retained expected fixture on any golden input, then
  Quoin SHALL refuse the cutover and SHALL name the differing input, the
  operation and both results.
- Quoin SHALL resolve the JSON Schema validator version used across the
  workspace to one version, in `rust/Cargo.toml`.
- Quoin SHALL assert no `format` keyword during validation, matching the
  retained validator, which declares no format package; enabling format
  assertion is a deliberate semantic change requiring its own requirement.
- Quoin SHALL exclude the retained validator's schema-authoring strict-mode
  diagnostics from the compared diagnostic set, because they analyse the schema
  rather than the instance and have no counterpart in the Rust validator.
- After a capability cuts over, the native fixture suite SHALL execute no
  retained implementation and SHALL compare against committed expected
  fixtures only.

## Error Conditions

A differing canonical result, a differing exit status, a differing normalized
diagnostic shape, any byte difference during replay, an unreadable store and a
differential run whose compared population is empty each block cutover.

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-098-CON-1 | Cutover SHALL NOT change an existing identity domain. | Data Integrity | Test |
| FR-098-CON-2 | Quoin SHALL delegate RFC 8785 encoding to quire-canonical and retain store identity and atomic-write logic only in quoin-store. | Architecture | Test |
| FR-098-CON-3 | Withdrawn: the differential replay over captured records is gone with the retained implementation it compared against; no parity evidence is recorded, so there is nothing for an empty population to be recorded as (id not reused). | Reporting | Withdrawn |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-098-AC-1 | Native Rust tests replay retained expected fixtures over the golden corpora and report the compared population count with each run. | Test |
| FR-098-AC-2 | Withdrawn: verdict replay over the golden corpus (`rust/goldens/quoin-quire/assurance-bases.json`) is covered by FR-098-AC-1, and the retained validator's diagnostics were never captured, so there is nothing to compare them with (id not reused). | Withdrawn |
| FR-098-AC-3 | Withdrawn: the replay of captured records through the retained implementation is gone; records are checked by behavior under FR-063 and FR-064 (id not reused). | Withdrawn |
| FR-098-AC-4 | JCS output over adversarial input is determined by the parsed value: source member order does not change the bytes, `-0` and `0` share one form, a `__proto__` member is kept as data, and integer-like member names order as strings in JCS and numerically in the pretty canonical form. | Test |
| FR-098-AC-5 | Withdrawn: there is no retained implementation to compare refusal classifications with (id not reused). | Withdrawn |
| FR-098-AC-6 | Withdrawn: the retained TypeScript tests/props population was absent at native cutover, leaving no enumerable property set to port or compare; this identifier is not reused. | Withdrawn |
| FR-098-AC-7 | Withdrawn: there is no differential run whose population could be zero, and no cutover gate it could satisfy (id not reused). | Withdrawn |
| FR-098-AC-8 | Validation asserts no `format` keyword in either implementation, and the compared diagnostic set excludes schema-authoring strict-mode diagnostics. | Test |
| FR-098-AC-9 | A document the retained strict JSON parser refuses — byte-order mark, non-fatal UTF-8, trailing content — is refused by the Rust implementation with the same classification, before canonicalization runs. | Test |
| FR-098-AC-10 | Withdrawn: the identifier format is stated once in the Behavior clause, and no legacy identifier form remains (id not reused). | Withdrawn |
| FR-098-AC-11 | After a capability cuts over, the native fixture suite spawns no retained implementation for that capability and compares against committed fixtures. | Test |

## Dependencies

- **Upstream**: [FR-096](./FR-096-versioned-rust-engine-boundary.md).
- **Downstream**: [FR-099](./FR-099-rust-catalog-and-validation-capability.md), and [FR-100](./FR-100-rust-evidence-measurement-change-assurance.md) consume this parity evidence; [NFR-025](../non-functional/NFR-025-immutable-evidence-and-corpus-bytes.md) constrains it.
