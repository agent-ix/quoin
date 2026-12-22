---
id: FR-065
title: "Read-only change assurance verification receipt"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/US-017"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-063"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-064"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-210"
    type: "requires"
  - target: "ix://agent-ix/ix-flow/FR-013"
    type: "requires"
  - target: "ix://agent-ix/ix-flow/FR-018"
    type: "requires"
---

# FR-065: Read-only change assurance verification receipt

## Description

When change assurance is verified, Quoin SHALL join one
`ChangeAssuranceRecord` revision, its retained predecessor revisions, ix-flow decision history,
one explicitly selected `ProofAttestation` per proof, the retained output bytes,
the purpose-bound signed `proof-integrity-statement/v1` and exact tag object for
each proof, and the FR-032 audit report into one reproducible
`VerificationReceipt`.

The verifier SHALL run no producer or proof command. Its three outcomes mean:

- `valid`: every required input is present, exactly bound,
  approved, complete, and healthy;
- `invalid`: at least one retained input proves a contradiction, mismatch,
  failed proof, unhealthy evidence, or rejected decision; and
- `incomplete`: no invalid fact is present, but a required input, evaluation,
  approval, complete impact premise, resolved unknown, or available result is
  absent.

`invalid` SHALL dominate `incomplete`.

When no invalid check exists, any incomplete check SHALL dominate `valid`.

When a proof integrity source (a retention store and FR-080 verifier) is
configured, Quoin SHALL verify each selected proof's purpose-bound signed
statement and exact retained content under
[FR-210](./FR-210-retained-proof-integrity-statement.md). A local attestation
commitment alone does not detect joint replacement of attestation metadata and
output bytes. Missing or unavailable retention/checkpoint evidence is then
incomplete; contradictory statement or checkpoint evidence is invalid. With no
source configured, proof integrity is not part of the verdict, and each proof
receipt reports it as `not_configured`.

## Properties

| Field               | Type       | Multiplicity | Constraints                            |
| ------------------- | ---------- | ------------ | -------------------------------------- |
| schema_version      | Integer    | 1..1         |                                        |
| record_type         | String     | 1..1         | enumValues: verification_receipt       |
| record_id           | String     | 1..1         | minLength: 1, maxLength: 256           |
| record_revision     | Integer    | 1..1         | min: 1                                 |
| candidate_revision  | String     | 1..1         | minLength: 1                           |
| decision_event      | JsonObject | 1..1         |                                        |
| checks              | JsonObject | 1..1         |                                        |
| proofs              | JsonObject | 0..*         |                                        |
| unknowns            | JsonObject | 0..*         |                                        |
| outcome             | String     | 1..1         | enumValues: valid\|invalid\|incomplete |
| reasons             | JsonObject | 0..*         |                                        |
| governing_plan_id   | JsonObject | 1..1         |                                        |
| diff_paths_supplied | Boolean    | 1..1         |                                        |
| external_configuration | JsonObject | 0..1    |                                        |

The table declares the record's top-level fields and their cardinality. Which keys are required, which values may be null, and the cross-field rules are stated only by the schema below, which is the full contract.

## Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://agent-ix.github.io/quoin/schemas/verification-receipt-v2.schema.json",
  "title": "VerificationReceiptV2",
  "$comment": "governing_plan_id and diff_paths_supplied (PLAT-1015, FR-111) and claimed_approval are required on every receipt. A non-null claimed_approval carries exactly one of signed_at with signed_at_source, or signed_at_missing (PLAT-1592). Version 1 receipts are not read.",
  "type": "object",
  "required": [
    "schema_version",
    "record_type",
    "record_id",
    "record_revision",
    "candidate_revision",
    "decision_event",
    "checks",
    "proofs",
    "unknowns",
    "outcome",
    "reasons",
    "governing_plan_id",
    "diff_paths_supplied"
  ],
  "properties": {
    "external_configuration": { "$ref": "#/$defs/external_configuration" },
    "schema_version": { "const": 2 },
    "record_type": { "const": "verification_receipt" },
    "record_id": { "$ref": "#/$defs/identity" },
    "record_revision": { "type": "integer", "minimum": 1 },
    "candidate_revision": { "type": "string", "minLength": 1 },
    "decision_event": {
      "anyOf": [{ "$ref": "#/$defs/decision_event" }, { "type": "null" }]
    },
    "checks": {
      "type": "object",
      "required": ["record", "lineage", "review", "impact"],
      "properties": {
        "record": { "$ref": "#/$defs/check" },
        "lineage": { "$ref": "#/$defs/check" },
        "review": { "$ref": "#/$defs/check" },
        "impact": { "$ref": "#/$defs/check" }
      },
      "additionalProperties": false
    },
    "proofs": {
      "type": "array",
      "items": { "$ref": "#/$defs/proof_receipt" }
    },
    "unknowns": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["id", "disposition"],
        "properties": {
          "id": { "$ref": "#/$defs/identity" },
          "disposition": {
            "type": "string",
            "enum": ["open", "accepted", "deferred", "resolved"]
          }
        },
        "additionalProperties": false
      }
    },
    "outcome": { "$ref": "#/$defs/outcome" },
    "reasons": {
      "type": "array",
      "items": { "$ref": "#/$defs/reason" }
    },
    "governing_plan_id": {
      "anyOf": [{ "type": "string", "minLength": 1 }, { "type": "null" }]
    },
    "diff_paths_supplied": { "type": "boolean" }
  },
  "$defs": {
    "qualified_external_id": {
      "type": "string",
      "maxLength": 256,
      "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]*:[A-Za-z0-9][A-Za-z0-9._-]*$"
    },
    "external_digest": {
      "type": "string",
      "pattern": "^sha256:[0-9a-f]{64}$"
    },
    "external_baseline_reference": {
      "type": "object",
      "required": ["baseline_id", "revision", "digest"],
      "properties": {
        "baseline_id": { "$ref": "#/$defs/qualified_external_id" },
        "revision": { "type": "integer", "minimum": 1 },
        "digest": { "$ref": "#/$defs/external_digest" }
      },
      "additionalProperties": false
    },
    "external_configuration": {
      "type": "object",
      "required": ["record_digest", "prior", "candidate", "check"],
      "properties": {
        "record_digest": { "$ref": "#/$defs/external_digest" },
        "prior": { "$ref": "#/$defs/external_baseline_reference" },
        "candidate": { "$ref": "#/$defs/external_baseline_reference" },
        "check": { "$ref": "#/$defs/check" }
      },
      "additionalProperties": false
    },
    "identity": {
      "type": "string",
      "pattern": "^[A-Za-z0-9][A-Za-z0-9._:/-]{0,255}$"
    },
    "sha256_digest": {
      "type": "string",
      "pattern": "^sha256:[a-f0-9]{64}$"
    },
    "outcome": {
      "type": "string",
      "enum": ["valid", "invalid", "incomplete"]
    },
    "reason": {
      "type": "string",
      "enum": [
        "schema_invalid",
        "record_revision_mismatch",
        "parent_missing",
        "parent_invalid",
        "parent_mismatch",
        "revision_gap",
        "impact_incomplete",
        "impact_truncated",
        "unresolved_unknown",
        "decision_missing",
        "event_chain_missing",
        "event_chain_invalid",
        "decision_mismatch",
        "approval_record_mismatch",
        "policy_weakened",
        "approval_signer_untrusted",
        "approval_signature_bad",
        "approval_unverified",
        "approval_meaning_missing",
        "approval_missing",
        "external_baseline_invalid",
        "external_baseline_mismatch",
        "external_baseline_missing",
        "external_coverage_incomplete",
        "external_delta_mismatch",
        "external_observation_invalid",
        "external_observation_mismatch",
        "external_scope_mismatch",
        "review_rejected",
        "review_revision_requested",
        "attestation_missing",
        "attestation_schema_invalid",
        "attestation_id_mismatch",
        "output_missing",
        "output_size_mismatch",
        "output_integrity_mismatch",
        "proof_integrity_statement_missing",
        "proof_integrity_mismatch",
        "proof_integrity_checkpoint_untrusted",
        "proof_integrity_checkpoint_bad",
        "proof_integrity_unavailable",
        "record_binding_mismatch",
        "candidate_revision_mismatch",
        "proof_id_mismatch",
        "command_mismatch",
        "tool_identity_mismatch",
        "configuration_mismatch",
        "result_failed",
        "result_unavailable",
        "result_not_computed",
        "evidence_stale",
        "evidence_vacuous",
        "evidence_unrelated",
        "audit_finding",
        "audit_not_evaluated",
        "apparatus_touched",
        "negative_control_uncaught",
        "diff_missing"
      ]
    },
    "check": {
      "type": "object",
      "required": ["outcome", "reasons"],
      "properties": {
        "outcome": { "$ref": "#/$defs/outcome" },
        "reasons": {
          "type": "array",
          "items": { "$ref": "#/$defs/reason" }
        }
      },
      "additionalProperties": false
    },
    "decision_event": {
      "type": "object",
      "required": [
        "run_id",
        "event_id",
        "sequence",
        "recorded_actor",
        "decision",
        "claimed_approval"
      ],
      "properties": {
        "run_id": { "$ref": "#/$defs/identity" },
        "event_id": { "$ref": "#/$defs/identity" },
        "sequence": { "type": "integer", "minimum": 1 },
        "recorded_actor": { "type": "string", "minLength": 1 },
        "decision": {
          "type": "string",
          "enum": ["approved", "rejected", "revise"]
        },
        "claimed_approval": {
          "anyOf": [{ "$ref": "#/$defs/claimed_approval" }, { "type": "null" }]
        }
      },
      "additionalProperties": false
    },
    "claimed_approval": {
      "type": "object",
      "required": [
        "protocol",
        "tag",
        "record_digest",
        "trust",
        "approver",
        "meaning",
        "signature_kind"
      ],
      "properties": {
        "protocol": {
          "const": "engineering-assurance.approval-verify-result/v1"
        },
        "tag": { "type": "string", "minLength": 1 },
        "trust": {
          "type": "object",
          "required": ["allowed_signers"],
          "properties": {
            "allowed_signers": { "type": "string", "minLength": 1 },
            "gitsign": {
              "type": "object",
              "required": [
                "certificate_identity",
                "certificate_oidc_issuer",
                "principal"
              ],
              "properties": {
                "certificate_identity": { "type": "string", "minLength": 1 },
                "certificate_oidc_issuer": { "type": "string", "minLength": 1 },
                "principal": { "type": "string", "minLength": 1 }
              },
              "additionalProperties": false
            }
          },
          "additionalProperties": false
        },
        "record_digest": { "type": "string", "minLength": 1, "maxLength": 256 },
        "approver": { "type": "string", "minLength": 1 },
        "meaning": {
          "type": "array",
          "minItems": 1,
          "items": { "type": "string" }
        },
        "signature_kind": { "type": "string", "enum": ["ssh", "gitsign"] },
        "signed_at": {
          "type": "string",
          "pattern": "^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]Z$"
        },
        "signed_at_source": {
          "type": "string",
          "enum": ["tagger_date"]
        },
        "signed_at_missing": {
          "type": "string",
          "enum": ["tagger_date_unreadable"]
        }
      },
      "oneOf": [
        {
          "required": ["signed_at", "signed_at_source"],
          "not": { "required": ["signed_at_missing"] }
        },
        {
          "required": ["signed_at_missing"],
          "not": {
            "anyOf": [
              { "required": ["signed_at"] },
              { "required": ["signed_at_source"] }
            ]
          }
        }
      ],
      "additionalProperties": false
    },
    "audit_finding": {
      "type": "object",
      "required": ["obligation_id", "kind"],
      "properties": {
        "obligation_id": { "$ref": "#/$defs/identity" },
        "kind": { "type": "string", "minLength": 1 }
      },
      "additionalProperties": false
    },
    "proof_receipt": {
      "type": "object",
      "required": [
        "proof_id",
        "obligation_ids",
        "attestation_id",
        "content_digest",
        "integrity_statement_digest",
        "integrity_tag_object_id",
        "integrity_checkpoint_status",
        "audit_findings",
        "outcome",
        "reasons"
      ],
      "properties": {
        "proof_id": { "$ref": "#/$defs/identity" },
        "obligation_ids": {
          "type": "array",
          "minItems": 1,
          "items": { "$ref": "#/$defs/identity" }
        },
        "attestation_id": {
          "anyOf": [{ "$ref": "#/$defs/identity" }, { "type": "null" }]
        },
        "content_digest": {
          "anyOf": [
            { "$ref": "#/$defs/sha256_digest" },
            { "type": "null" }
          ]
        },
        "integrity_statement_digest": {
          "anyOf": [
            { "$ref": "#/$defs/sha256_digest" },
            { "type": "null" }
          ]
        },
        "integrity_tag_object_id": {
          "anyOf": [
            { "type": "string", "pattern": "^[a-f0-9]{40}([a-f0-9]{24})?$" },
            { "type": "null" }
          ]
        },
        "integrity_checkpoint_status": {
          "anyOf": [
            {
              "type": "string",
              "enum": [
                "not_configured",
                "verified",
                "wrong_checkpoint",
                "untrusted_signer",
                "signed_bad",
                "unsigned",
                "unverifiable"
              ]
            },
            { "type": "null" }
          ]
        },
        "audit_findings": {
          "type": "array",
          "items": { "$ref": "#/$defs/audit_finding" }
        },
        "outcome": { "$ref": "#/$defs/outcome" },
        "reasons": {
          "type": "array",
          "items": { "$ref": "#/$defs/reason" }
        }
      },
      "additionalProperties": false
    }
  },
  "additionalProperties": false
}
```

## Selection and checks

The verifier input SHALL carry an explicit array of selection entries, each
containing exactly `proof_id` and `attestation_id`; no selection is inferred
from the store. Quoin SHALL group that raw list before constructing a map so a
repeated proof id remains observable. It SHALL emit exactly one proof receipt
for every proof in the reviewed record, ordered by proof id. A missing selection
is `incomplete`; more than one selection for a proof is `invalid` with
`attestation_schema_invalid`; and a selected attestation bound to another
record, candidate, or proof is `invalid`. A selection for a proof absent from
the record is invalid with `proof_id_mismatch`. Unselected stored attestations
have no effect.

For each selected attestation Quoin SHALL:

1. read the attestation and its retained output and check the output's byte length equals `retained_output.size_bytes`; for schema v2, recompute and compare FR-064's content commitment over canonical metadata and exact output bytes. A commitment mismatch is invalid with `output_integrity_mismatch`, and a matching one is cited in the proof receipt as `content_digest`;
2. require equal record id and revision, candidate revision, proof id, command argv/cwd,
   tool identity, and configuration reference;
3. require producer result `passed`; and
4. join the proof's declared obligation ids to the retained FR-032 audit report.

When a proof integrity source is configured, Quoin SHALL also read exactly one
matching `proof-integrity-statement/v1` and its signed tag object from the selected
retention service. It SHALL compare the statement's record id/revision,
candidate revision, proof id, attestation id, attestation digest, output digest,
output size, and output media type with the exact selected record and retained
bytes. It SHALL ask Engineering Assurance FR-080 to verify the statement
digest and purpose against the same exact signed tag object. The proof receipt
SHALL retain the statement digest, tag object id, and exact FR-080 status.

With no source configured, the proof receipt SHALL carry
`integrity_checkpoint_status` `not_configured` and no integrity digest or tag
object id, and no `proof_integrity_*` reason applies. With a source configured,
an absent or unavailable provider, statement, tag object, or verifier SHALL
make the proof incomplete with `proof_integrity_statement_missing` or
`proof_integrity_unavailable`. A statement/content mismatch, wrong checkpoint,
untrusted signer, or bad signature SHALL make the proof invalid with its
corresponding `proof_integrity_*` reason. `unsigned` and `unverifiable` SHALL
remain incomplete and never support a valid proof.

Each FR-032 stale or vacuous finding SHALL map to its named invalid
reason. A failed result and every other FR-032 defect finding SHALL be invalid.
An unavailable or not-computed result, missing evidence, or FR-032
`not-evaluated` state SHALL be incomplete. The receipt SHALL retain every exact
FR-032 finding kind and obligation id rather than collapse it into the mapped
reason.

The `apparatus_touched` (invalid), `diff_missing` (incomplete) and
`negative_control_uncaught` (incomplete) reasons are defined by FR-111, which
judges a retained diff against a linked measurement plan's protected apparatus.

The review check SHALL read the run's ix-flow decision events in `sequence` order
and require exactly one matching decision event. Sequences must be 1..n with no
gap or repeat; no event hash is read. `approved` permits a
valid review check; `rejected` and `revise` are invalid. Zero matching events or
missing history is incomplete; more than one matching event is invalid with
`decision_mismatch`; and a gap or repeat in the sequence, or a mismatched event, is invalid.

### Signed approval

The reviewed record's `review_workflow.signed_approval` (FR-063) governs this
section. `verified_approval` is the event writer's claim (FR-063): Quoin compares
it with the record and the policy and never verifies the signature. The receipt
reports it as `claimed_approval`, to be re-verified (FR-068) before anyone relies
on the approver.

Before judging the approved event, Quoin SHALL compare the `signed_approval`
policy of each adjacent pair of retained revisions from revision 1 through the
reviewed revision. The compared revisions SHALL have the same `record_id` and
form the verified, contiguous predecessor chain required by FR-063; the lineage
check's existing missing, unreadable, mismatched, or discontinuous outcomes
remain authoritative when that chain is unavailable or invalid. For a pair in
which both policies have `required: true`, the later policy SHALL keep
`required` true, its `signature_kinds` SHALL be a subset of the preceding set,
and its `approvers` SHALL remain non-empty and a subset when the preceding
`approvers` set is non-empty. An empty preceding `approvers` set means any
principal and may be narrowed to a non-empty set. A transition from
`required: false` to `true` strengthens the policy and is permitted; FR-063
requires both lists to be empty when `required` is false. Any other movement
from required to optional, or any widening of the accepted signing kinds or
principals while approval is required, SHALL make the review check `invalid`
with the stable reason `policy_weakened`, and `claimed_approval` SHALL be null.
This refusal applies even when the later policy makes approval optional and the
approved event carries no claim. Policy strengthening and narrowing remain
permitted. This comparison neither verifies signatures nor establishes signer
trust.

When `signed_approval.required` is false and the matching `approved` event carries
no `verified_approval`, the review check is judged as above and `claimed_approval`
is `null`. When `required` is true and the event carries none, the review check is
`incomplete` with `approval_missing`. When the event carries one, the review check
SHALL additionally apply the first rule below that holds. The order follows
Engineering Assurance FR-041: signature status, then trust, then record binding,
then meaning.

1. status `signed_bad` is `invalid` with `approval_signature_bad`; status
   `untrusted_signer` is `invalid` with `approval_signer_untrusted`; status
   `unsigned` or `unverifiable` is `incomplete` with `approval_unverified`;
2. when `signed_approval.required` is true and status is `approved`: a
   `signature_kind` not in `signature_kinds`, or, when `approvers` is non-empty, an
   `approver` not in `approvers`, is `invalid` with `approval_signer_untrusted`. The
   policy only narrows (FR-063); Quoin compares no trust input, and the claim's
   `trust` is informational;
3. status `wrong_record`, or a `record_id` other than the record's, or a
   `record_digest` other than the digest of the reviewed revision's stored bytes
   (FR-063), is `invalid` with `approval_record_mismatch`;
4. status `meaning_missing` is `incomplete` with `approval_meaning_missing`;
5. status `approved` with all of the above satisfied leaves the review check as
   above and fills `claimed_approval` with `protocol`, `tag`, `record_digest`,
   `trust`, `approver`, `meaning`, `signature_kind` and the time (`signed_at` with
   `signed_at_source`, or `signed_at_missing`) from the claim.

`claimed_approval` is `null` in every case except rule 5.

**The time.** The claim's time is the one Engineering Assurance FR-041 reports on
an `approved` result: a UTC instant `signed_at` of the form `YYYY-MM-DDTHH:MM:SSZ`
with its `signed_at_source` (`tagger_date`, the only source Engineering Assurance
reports; a `transparency_log` source is refused until an Engineering Assurance
amendment produces it and this requirement is amended with it),
or `signed_at_missing` (`tagger_date_unreadable`) when no time was obtainable. The
reader checks that `signed_at` names a real second beyond what the schema pattern can
express: the day exists in its month, leap years counted, and a leap second
(`23:59:60Z`) is refused because Engineering Assurance never emits one. The
receipt copies it as the claim states it. It is the signer's own claim and Quoin
attests nothing about it: Quoin does not check it against a clock, the event's timestamp
or a log, does not judge it plausible, and never defaults a missing time to the
verification time or any other instant. Rendered beside the approver and the
meaning, a reported time is labelled as claimed by the signer with its source,
and a missing time is rendered `time missing`.

Duplicate decisions stay `invalid` with `decision_mismatch` under the exactly-one
rule: when two matching events carry approvals, none is selected. Quoin recomputes the
digest from the stored record and compares strings; it starts no Git, network or
identity-provider operation and does not verify any signature.

An incomplete or truncated impact snapshot or any unknown whose disposition is
not `resolved` SHALL make the receipt incomplete. It SHALL remain visible so an
advisory workflow may proceed without misreporting complete verification.

## Determinism

Where the record carries an [external configuration
delta](./FR-273-external-configuration-change-evidence.md), Quoin SHALL retain
the technical judgment and its exact record and manifest references in
`external_configuration`. Quoin SHALL combine its reasons using the
existing receipt precedence.

The receipt SHALL order proofs by proof id, findings by obligation id then kind,
unknowns by id, and reasons lexicographically by code. The receipt carries no
digest or id of its own.

Identical retained inputs and selections SHALL produce byte-identical receipt
JSON.

The receipt's `recorded_actor` is copied from the ix-flow event. It does not establish identity, authorization,
authenticity, signature, or non-repudiation. The receipt's `claimed_approval` member,
when non-null, is the event writer's claim, retained with the tag, record id and digest
that re-verification needs and the writer's own trust input as information only;
it is evidence that the named approver signed only after Engineering Assurance's
`approval-verify` is re-run with trust the relying party supplies and gives the same result.

The receipt schema is version 2 and includes the `claimed_approval` member,
the six `approval_*` reasons, and the per-proof integrity-statement fields;
version 1 receipts are not read (prerelease, no compatibility reader). The time members (PLAT-1592) amend the closed
`claimed_approval` of that same version 2, which is current and prerelease: the
version does not change and no reader for a `claimed_approval` without a time is
kept.

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-065-CON-1 | Quoin SHALL execute no proof command, suite, or producer tool during verification. | Architecture | Inspection |
| FR-065-CON-2 | Verification SHALL consume FR-032 findings without replacing or suppressing their auditor verdict. | Responsibility | Test |
| FR-065-CON-3 | A receipt SHALL make no identity, authorization, authenticity, signature, or non-repudiation claim of its own; `claimed_approval` reports the event writer's claim, labelled as a claim. | Responsibility | Inspection |
| FR-065-CON-4 | Existing Quoin evidence-audit reports SHALL remain readable and unchanged when change assurance is not selected. [Dossier FR-065](ix://agent-ix/dossier/FR-065) owns the equivalent assurance report obligation. | Compatibility | Test |
| FR-065-CON-5 | When a selected proof requires integrity verification, Quoin SHALL invoke only Engineering Assurance FR-080 as the delegated signed-tag verifier. | Architecture | Inspection |
| FR-065-CON-6 | Quoin SHALL perform no direct Git/network operation, ix-flow command, or evidence write during receipt verification; the one write is FR-210 retention of a selected proof's four objects through the retention provider. | Architecture | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-065-AC-1 | Receipt schema v1 records the exact record/candidate, decision event and its sequence, predecessor revisions, record/lineage/review/impact checks, every proof and auditor finding, unknowns, overall outcome, and reasons; undeclared fields are refused. | Test |
| FR-065-AC-2 | Valid, invalid, and incomplete remain distinct; any invalid check dominates incomplete, any incomplete check dominates valid, and an empty reason set is permitted only for valid. | Property |
| FR-065-AC-3 | Exactly one proof receipt is emitted per reviewed proof in id order; missing selection is incomplete, duplicate or unknown-proof selection is invalid, and unselected stored attestations do not affect the result. | Property |
| FR-065-AC-4 | Changing record id or revision, candidate revision, proof id, argv/cwd, tool identity, or configuration independently makes the selected attestation invalid and names the mismatched premise. | Property |
| FR-065-AC-5 | Passed evidence can discharge only when its retained output has the declared size and all owning obligations are healthy; failed, stale, vacuous, unrelated, output-mismatched, or other defect evidence is invalid. | Property |
| FR-065-AC-6 | A missing attestation or output, unavailable or not-computed result, or audit not-evaluated state is incomplete and never valid or numeric zero. | Test |
| FR-065-AC-7 | Exactly one intact matching human `approved` event permits review validity; missing history/event is incomplete; duplicate matching decisions, a sequence gap or repeat, mismatched event, rejection, or revise request are invalid. | Integration |
| FR-065-AC-8 | Incomplete/truncated impact evidence and every non-resolved unknown remain named and force incomplete verification while preserving an advisory workflow's ability to continue. | Test |
| FR-065-AC-9 | The receipt retains each FR-032 finding kind and obligation id byte-for-byte beside its mapped reason without changing the source auditor result (CON-2). | Integration |
| FR-065-AC-10 | Input and selection permutations emit byte-identical canonical receipts, compared byte for byte. | Property |
| FR-065-AC-11 | Existing audit/assurance goldens stay byte-identical without change-assurance selection; when selected, the only delegated verifier is EA FR-080, and Quoin performs no direct Git/network operation or evidence write (CON-4 through CON-6). | Integration |
| FR-065-AC-12 | Golden terminology describes actor labels only as recorded attribution, never identity, authority, authenticity, signature, or non-repudiation, and `claimed_approval` only as a claim to be re-verified (CON-3). | Analysis |
| FR-065-AC-13 | A matching `approved` event whose `verified_approval` is `approved` and carries the record's id and the digest of the stored revision, and, under a `required` policy, a `signature_kind` in `signature_kinds` and an `approver` in `approvers` (or `approvers` empty), keeps the review check valid, and the receipt's `claimed_approval` carries the protocol, tag, digest, trust, approver, every meaning value in order, the signature kind and the claim's time exactly as the claim states it. | Integration |
| FR-065-AC-14 | A `verified_approval` with status `wrong_record`, or `approved` with a digest that is not the digest of the stored revision (the record changed after the tag), makes the receipt `invalid` with `approval_record_mismatch` and `claimed_approval` null. | Integration |
| FR-065-AC-15 | A `verified_approval` with status `untrusted_signer` (an unmapped signer) makes the receipt `invalid` with `approval_signer_untrusted`; `signed_bad` makes it `invalid` with `approval_signature_bad`; under a `required` policy a `signature_kind` outside `signature_kinds`, or an `approver` outside a non-empty `approvers`, also makes it `invalid` with `approval_signer_untrusted`, while a different `trust` member alone changes nothing. | Integration |
| FR-065-AC-16 | A `verified_approval` with status `meaning_missing` makes the receipt `incomplete` with `approval_meaning_missing`; `unsigned` or `unverifiable` makes it `incomplete` with `approval_unverified`; none of them is `valid`, and `invalid` still dominates when another check is invalid. | Integration |
| FR-065-AC-17 | Two matching `approved` events that each carry a `verified_approval` make the receipt `invalid` with `decision_mismatch`, and `claimed_approval` is null. | Integration |
| FR-065-AC-18 | An approved event with no `verified_approval` under a record whose `signed_approval.required` is false yields `claimed_approval` null and the same review check as before; a version 1 payload or receipt is not accepted; static boundaries prove the human-approval check starts no process and performs no Git, network or identity-provider operation. | Test |
| FR-065-AC-19 | An approved event with no `verified_approval` under a record whose `signed_approval.required` is true makes the receipt `incomplete` with `approval_missing`, and the same record with `required` false is not affected. | Integration |
| FR-065-AC-20 | When a `signed_bad` claim also carries a digest that differs from the stored record, the receipt reports `approval_signature_bad` and not `approval_record_mismatch`, following the status order of Engineering Assurance FR-041. | Test |
| FR-065-AC-21 | The receipt schema and reader require a non-null `claimed_approval` to carry exactly one of `signed_at` with `signed_at_source`, or `signed_at_missing`; a claim with both, neither, one half of the first form, an instant not of the form `YYYY-MM-DDTHH:MM:SSZ` or not a real calendar second, a `transparency_log` or other unknown source or reason, or an undeclared time member is refused, and the receipt reports a claim's time, source or missing reason unchanged. | Test |
| FR-065-AC-22 | The plain receipt output shows, for a non-null `claimed_approval`, the approver, the time labelled as claimed by the signer with its source, and the meaning together; a missing time shows `time missing` with its reason and no other instant, the receipt's own verification not being a time source. | Test |
| FR-065-AC-23 | A v2 proof attestation whose output bytes or any committed metadata are substituted, even at equal output length, is invalid with `output_integrity_mismatch`; the proof receipt carries `content_digest` only when the commitment matched. | Integration |
| FR-065-AC-24 | With no proof integrity source configured, the verdict does not depend on proof integrity, and each proof receipt reports the status `not_configured` with no statement digest or tag object id. With a source configured, a selected proof is valid only when its exact `proof-integrity-statement/v1`, attestation, output, and signed tag object are retained and match byte-for-byte; FR-080 parses and verifies the same fetched immutable tag object, returns its full object id, and the proof receipt reports that id, statement digest, and status. A second tag signed by the same trusted signer over the same purpose/digest/scope may verify as a distinct checkpoint with a distinct object id; without a separate trusted anchor, no prior-object-id pinning is claimed. Missing/unavailable objects or verifier evidence is incomplete; changed content, wrong scope/purpose, untrusted signer, or bad signature is invalid. | Integration |
| FR-065-AC-25 | Given a verified same-record predecessor chain, each adjacent `required: true` to `false` transition, or each widening of `signature_kinds` or of a non-empty `approvers` set to empty or a wider set while both policies require approval, makes review invalid with `policy_weakened` and null `claimed_approval`, including when the latest approved event carries no claim; an empty `approvers` set followed by an empty set is unchanged. Moving from optional to required is permitted strengthening, but with no `verified_approval` the result remains incomplete with `approval_missing`. A three-revision chain of required, optional, required remains invalid with `policy_weakened` and null `claimed_approval` even though the latest policy restores the original, proving every adjacent pair is checked. The test fails when the predecessor-policy comparison is deliberately removed. | Test |

## Dependencies

- **Upstream**: [FR-032](./FR-032-evidence-auditor.md),
  [FR-063](./FR-063-change-assurance-record-integrity.md),
  [FR-064](./FR-064-proof-attestation.md),
  [FR-210](./FR-210-retained-proof-integrity-statement.md), and ix-flow FR-013/018.
- **Downstream**: advisory pilots and explicitly promoted assurance profiles may
  consume the outcome; this requirement defines no merge gate or promotion
  policy.
