---
id: FR-250
title: "The dossier approval trail document renders Engineering Assurance approval trails per record"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-191"
    type: extends
  - target: "ix://agent-ix/engineering-assurance/FR-043"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-244"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-245"
    type: depends_on
  - target: "ix://agent-ix/spec-artifacts-process/FR-018"
    type: depends_on
---
# FR-250: The dossier approval trail document renders Engineering Assurance approval trails per record

## Description

Electronic-records rules (21 CFR Part 11, EU GMP Annex 11), SOX change management and SOC 2 ask who approved a record,
with what meaning, when, and whether the signature verifies. Engineering Assurance answers that per change-assurance
record with `approval-trail` (engineering-assurance FR-043), whose result lists every annotated tag that names the record,
whatever its verdict. Until now a dossier showed only the release approval in the release record.

When `quoin dossier generate` selects `approval-trail` (document id `DOS-APPR`), it SHALL render each supplied approval
trail result as Engineering Assurance reported it. Quoin SHALL NOT re-verify a signature, decide which approval stands,
attach meaning to a `Signed-off-meaning` value, or decide whether a record is currently approved.

Engineering Assurance owns verification and the producer-reported status of each tag. The submission profile owns the
expected set of record ids, while Quoin reports whether the supplied trail results cover that declared set and whether
the package is complete. Quoin never constructs the expected set from observed repository data.

## Inputs

- `--approval-trail <PATH>`, repeatable: an `engineering-assurance.approval-trail-result/v1` JSON document per record.
- In a submission run, `approvalRecords` on the section that names `approval-trail` is the authoritative expected record
  scope. Quoin SHALL NOT infer expected records from supplied files, repository contents or other documents. A
  non-submission run has no expected-record list and reports only supplied trails.
- `DossierDocument` with `document_kind: approval-trail` (spec-artifacts-process FR-018).

## Outputs

- `dossier/DOS-APPR.md`, with `type: DossierDocument`, `document_kind: approval-trail` and `generated_by: quoin dossier`.
- A deterministic JSON gap report with the same gap rows and order as the Markdown.

## Behavior

### Document layout

- One `## <record_id>` section per supplied trail, ordered by dossier id order of `record_id`. Two trails for the same
  `record_id` SHALL be a source failure naming both paths.
- Each section SHALL state the record digest, the allowed-signers digest from `trust.allowed_signers_sha256`, the
  producer `ea_version`, `generated_at`, and whether the trail is `complete`.
- Each section SHALL hold one table row per entry, in the trail's order, with the columns `Claimed at`, `Status`,
  `Reason`, `Approver`, `Meaning`, `Signature kind`, `Signature verdict`, `Signer source`, `Signer mapping`,
  `Signer principal`, `Tag`, `Tag receipt`; multiple meanings are joined by `; `; an absent value is written `not stated`.
- Signature verdict and signer source, mapping and principal SHALL be read from the producer's nested `signature` and
  `signature.signer` objects; Quoin SHALL preserve those values without interpreting them.
- In submission mode, expected ids are the `approvalRecords` ids in sections that apply or whose applicability is
  undecided. Ids in sections evaluated as `does not apply` are out of scope for `DOS-APPR`. An expected id without a
  trail SHALL have an `approval_trail_missing` gap naming that record. A supplied trail outside the applicable and
  undecided profile ids SHALL be a source failure. This keeps a non-applicable record from making an applicable section
  incomplete while keeping a package with a missing applicable record incomplete in `DOS-APPR` and `DOS-PKG`.
- `unreadable` items SHALL be listed by tag and reason under the table.
- The document SHALL state, once, that the claimed time is the signer's own claim and that Quoin reports the trail and
  does not decide which approval stands.

### Gaps

- No `--approval-trail` in a direct run, or in a submission whose applicable and undecided sections expect at least
  one record: one `no_approval_trail_input` gap naming `DOS-APPR`. A submission with no applicable expected records
  SHALL have no missing-input gap because the profile declares no trail in scope.
- A trail whose `complete` is not `true`: `approval_trail_incomplete` naming the record.
- A trail with no entry of status `approved`: `record_not_approved` naming the record.
- An entry whose producer-reported status is not `approved` or `accepted` (including FR-097 grades such as
  `below_policy` and `second_signature_missing`): `approval_entry_not_verified` naming the record and the tag (or the
  receipt commit when there is no tag). `approved` and `accepted` entries add no entry gap. A trail with one approved
  entry and any graded or otherwise non-approval entry still has the entry gap.
- `approval_trail_missing` names an expected record with no supplied trail.
- The FR-250 gap kinds SHALL follow the entire FR-249 sequence in the FR-191 order, after `clause_without_control`:
  `no_approval_trail_input`, `approval_trail_incomplete`, `record_not_approved`, `approval_entry_not_verified`,
  `approval_trail_missing`.

### Shared rules

- An unreadable file, invalid JSON, a `protocol` other than `engineering-assurance.approval-trail-result/v1`, or a trail
  without correctly typed required producer members (`record_id`, `record_digest`, `ea_version`, `generated_at`,
  `trust`, `entries`, boolean `complete`) SHALL be a source failure naming the path (exit 3). Every entry SHALL be an
  object with a non-empty string `status`; malformed entries are source failures naming the path. Additional producer
  members are allowed by the versioned protocol and SHALL be ignored unless listed above.
- The document carries the run's `--version`. The output SHALL be deterministic.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-250-AC-1 | A complete trail with one `approved` entry renders its approver, meanings joined by `; `, signature kind, tag and claimed time, and adds no gap. | Test |
| FR-250-AC-2 | With no `--approval-trail`, the document has exactly one `no_approval_trail_input` gap. | Test |
| FR-250-AC-3 | A trail with `complete` false and only an `untrusted_signer` entry yields `approval_trail_incomplete`, `record_not_approved` and one `approval_entry_not_verified` naming the tag. | Test |
| FR-250-AC-4 | A `missing_tag` entry is listed with its reason and adds `approval_entry_not_verified`; an `accepted` entry adds none. | Test |
| FR-250-AC-5 | A file with another `protocol`, and two trails for one record, are source failures. | Test |
| FR-250-AC-6 | Trails render in dossier id order of `record_id`, and two runs give byte-identical bodies. | Test |
| FR-250-AC-7 | The shipped registry holds `approval-trail` as `DOS-APPR`. | Test |
| FR-250-AC-8 | A trail with `approved` and `below_policy` entries remains incomplete and reports the graded entry. | Test |
| FR-250-AC-9 | A null or status-less entry is a source failure naming its input path; additive producer fields remain accepted. | Test |
| FR-250-AC-10 | A submission profile's two applicable `approvalRecords` with one supplied trail reports the missing record and leaves both DOS-APPR and DOS-PKG incomplete. | Test |
| FR-250-AC-11 | Producer signer mapping and nested signature verdict fields are rendered, with absent fields written `not stated`. | Test |

## Dependencies

- **Upstream**: [FR-191](./FR-191-dossier-command.md), [FR-244](./FR-244-submission-profile.md),
  [FR-245](./FR-245-submission-package-document.md); engineering-assurance FR-043 and FR-041.
- **Related**: [FR-201](./FR-201-dossier-release-record-content.md) (release approval), [FR-249](./FR-249-dossier-security-controls.md).
