---
id: FR-273
title: "Verify changes to configuration items outside the repository"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-063"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-064"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-065"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-068"
    type: "requires"
---

# FR-273: Verify changes to configuration items outside the repository

## Description

When an operator supplies a configuration baseline, Quoin SHALL identify its
external device exports, firmware images and patches by item identity and the
digest of their bytes, and the settings of outside systems as
[FR-294](./FR-294-system-settings-in-an-external-baseline.md) defines. When a change record declares an external configuration
delta, Quoin SHALL verify that delta using retained manifests, a decision on
the exact stored record and the selected observations.

## Inputs

- A baseline manifest with `schema_version` 1, `baseline_id`, positive
  `revision`, `coverage_scope_id` and `items`. Each item has an `item_id`,
  `kind` (`device_configuration`, `firmware`, `patch` or `system_setting`) and
  `digest`. The optional `source` and the further members of a
  `system_setting` are those of FR-294.
- The optional `external_configuration` member of the [change assurance
  record](./FR-063-change-assurance-record-integrity.md). The member contains
  `prior` and `candidate` manifest references and a nonempty `changes` list.
  A reference contains `baseline_id`, `revision` and `digest`. A delta row
  contains `item_id`, `kind`, `before_digest`, `after_digest` and `proof_id`,
  and may contain `authorization_id`, the Signet request identifier linked to
  the item's authorization. Exactly one distinct declared proof owns each
  changed item. A null digest means the item is absent on that side.
- Selected proof output retained through [proof
  attestation](./FR-064-proof-attestation.md). The closed observation has
  `schema_version` 1, `candidate` manifest reference, `record_digest`,
  `coverage_scope_id` and `item_id`. A `presence` of `present` carries
  `observed_digest`. A `presence` of `absent` carries `coverage`
  (`complete` or `partial`) and `observed_item_ids`.

## Behavior

- Quoin SHALL read closed objects and accept qualified identities in the form
  `authority:local-id`. The authority and local ID are nonempty ASCII segments
  that start with a letter or digit and contain only letters, digits, periods,
  underscores and hyphens. The full identity is at most 256 bytes. Digests are
  `sha256:` followed by 64 lowercase hexadecimal digits.
- Quoin SHALL reject duplicate item IDs. Quoin SHALL encode manifest items in
  ascending item ID order using the store's canonical JSON encoding. Quoin SHALL
  compare the reference digest with the exact canonical manifest bytes. The
  manifest retains metadata, and the value of a setting where the person exports
  it. Identical content may belong to distinct IDs.
- Quoin SHALL require the prior and candidate references to name the same
  baseline at increasing revisions. When it verifies the delta, Quoin SHALL
  check that both manifests match their references and share a coverage scope.
  Quoin SHALL require the ordered delta to list exactly the net item changes
  and refuse a kind change under an existing identity, a duplicate, a no-op or
  a reference to an undeclared proof.
- Where the delta is present, Quoin SHALL require the record's
  `signed_approval.required` policy. Quoin SHALL judge the decision and the
  exact stored-byte claim using [receipt
  verification](./FR-065-change-assurance-verification.md). A decision without
  a claim yields `approval_missing`. A claim over different stored record
  bytes yields `approval_record_mismatch`. Independent signer verification
  uses the [existing approval procedure](./FR-068-change-assurance-cli-surface.md).
  Quoin SHALL derive the parsed record and its digest from one retained byte
  buffer, so verification cannot pair a record body with another file's digest.
- For each changed item, Quoin SHALL compare the output of the selected proof
  with the record digest, candidate reference, manifest scope and item ID.
  For a present item Quoin SHALL compare the observed and candidate item
  digests. For a removal Quoin SHALL require explicit absence and a complete
  enumeration of unique item IDs for the matching scope that omits the removed
  item. A conflicting binding or malformed retained document is invalid.
  Missing evidence or partial matching coverage is incomplete.
  When a selected producer's passing observation matches its attestation
  bindings and content commitment, Quoin SHALL judge the record digest,
  candidate reference, item ID and observed item state even when the manifest
  scope or audit is unavailable. It SHALL compare the scope wherever a bound
  manifest establishes it. An invalid observation takes precedence over
  incomplete evidence.
- When the delta is present, Quoin SHALL include the stored record digest, both
  manifest references and the technical check in the optional
  `external_configuration` receipt member. Quoin SHALL include external
  verification reasons in the overall receipt verdict. The receipt's existing
  review and claim fields continue to distinguish the approval judgment from
  technical verification. Reverification derives the same receipt from the
  same inputs. When the delta is absent, Quoin SHALL omit the external
  configuration member from the record and receipt.
- When a delta row carries `authorization_id`, it SHALL identify the Signet
  request whose signed subject binds the full canonical change record, that
  item and its proof. The versioned subject input is a canonical JSON object
  with protocol `quoin.external-authorization-subject/v1`, the complete
  canonical record with every `authorization_id` member omitted, the selected
  `item_id`, and the selected `proof_id`. Removing all authorization
  references avoids a cycle while retaining all other record values,
  including identity, revision, baseline references and governed scope. The
  selected technical observation remains the output of its declared proof;
  authorization data is separate. Quoin exposes the subject digest but does
  not verify Signet signatures or claim that a receiver consumed a single-use
  nonce.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-273-AC-1 | A baseline lists device configuration, firmware and patch items by distinct qualified IDs and by digest. Reordering the same items before encoding yields the same bytes and reference. A repeated ID, unqualified identity, malformed digest or extra field is rejected, the members of a `system_setting` on another kind included. | Test |
| FR-273-AC-2 | A recorded add, update and removal with matching references and distinct declared proofs passes the delta check. An omitted delta row, wrong manifest bytes under the same ID and revision, kind change, repeated item or proof, and mismatched scope cannot pass. A record without the optional member keeps its canonical bytes. | Test |
| FR-273-AC-3 | A selected, committed observation with the correct item, candidate and stored record digest verifies the item. Substituting an item, content digest, candidate reference or record digest is invalid, including when a baseline or audit is unavailable. A missing selected observation or inaccessible manifest produces incomplete evidence when the available inputs do not conflict. | Test |
| FR-273-AC-4 | An explicit removal with matching complete coverage and the item absent passes. Partial coverage yields an incomplete check. Wrong scope or enumeration that still includes the item is invalid. | Test |
| FR-273-AC-5 | A workflow approval without a claim yields `approval_missing`. An exact matching claim appears as `claimed_approval`; the relying party can reverify it using separately supplied trust. Verification derives the record body and digest from the same retained bytes. Substituting record bytes under the same ID and revision cannot reuse the original claim. | Test |
| FR-273-AC-6 | Receipt and reverification use the same explicit retained manifest inputs and emit the record digest, bound manifest references and technical outcome. Changed retained inputs cannot verify the original receipt. | Test |
| FR-273-AC-7 | A delta row may retain a nonempty Signet request identifier as `authorization_id`; the generated schema and record reader accept valid identifiers and reject empty, malformed or over-256-byte values. The optional field survives canonical write/read round-trip and does not replace the selected technical proof output. | Test |
| FR-273-AC-8 | For any item/proof pair present in the external delta, the versioned subject can be derived before an authorization reference is written. Its exact canonical v1 envelope contains the entire record with all authorization references omitted, plus the selected item and proof. Two selections in one record have distinct digests; changing any non-authorization record field, item or proof changes the digest. A nonmatching item/proof pair has no subject. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-273-CON-1 | Quoin SHALL evaluate supplied and retained data without running an external producer, contacting equipment or resolving external artifact locations. | Architecture | Inspection |

## Dependencies

- [Change assurance record](./FR-063-change-assurance-record-integrity.md)
- [Proof attestation](./FR-064-proof-attestation.md)
- [Verification receipt](./FR-065-change-assurance-verification.md)
- [Producer CLI](./FR-068-change-assurance-cli-surface.md)
