// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

import "@typespec/json-schema";
import "@agent-ix/semantic-core";

using TypeSpec.JsonSchema;

// Retained protocol identities have a separate grammar from the declaration
// identifiers and knowledge-base links in semantic-core.
@baseUri("https://agent-ix.github.io/quoin/schemas/")
namespace ChangeAssurance;

@pattern("^[A-Za-z0-9][A-Za-z0-9._:/-]{0,255}$")
scalar EvidenceId extends string;

@maxLength(256)
@pattern("^[A-Za-z0-9@._:/+-]+$")
scalar AuthorizationId extends string;

@minLength(1)
scalar NonEmptyText extends string;

@minValue(1)
scalar PositiveInteger extends integer;

@pattern("^sha256:[0-9a-f]{64}$")
scalar ContentDigest extends string;

@maxLength(256)
@pattern("^[A-Za-z0-9][A-Za-z0-9._-]*:[A-Za-z0-9][A-Za-z0-9._-]*$")
scalar QualifiedItemId extends string;

model BaselineReference {
  baseline_id: QualifiedItemId;
  revision: PositiveInteger;
  digest: ContentDigest;
  ...Record<never>;
}

enum ExternalItemKind {
  device_configuration,
  firmware,
  patch,
  system_setting,
}

model ExternalItemChange {
  item_id: QualifiedItemId;
  kind: ExternalItemKind;
  before_digest: ContentDigest | null;
  after_digest: ContentDigest | null;
  proof_id: EvidenceId;
  authorization_id?: AuthorizationId;
  ...Record<never>;
}

model ExternalConfiguration {
  prior: BaselineReference;
  candidate: BaselineReference;

  @minItems(1)
  changes: ExternalItemChange[];

  ...Record<never>;
}

enum UnknownDisposition {
  open,
  accepted,
  deferred,
  resolved,
}

enum SignatureKind {
  ssh,
  gitsign,
}

model ChangeSubject {
  repository: NonEmptyText;
  base_revision: NonEmptyText;

  @minItems(1)
  @uniqueItems
  scope: NonEmptyText[];

  ...Record<never>;
}

enum SourceKind {
  requirement,
  test,
  api,
  architecture,
  impact_evidence,
  recovery_evidence,
  other,
}

@pattern("^(?!\\.\\.?(?:/|$))[^/\\\\\\u0000]+(?:/(?!\\.\\.?(?:/|$))[^/\\\\\\u0000]+)*$")
scalar SourcePath extends string;

model SourceConnection {
  source_id: EvidenceId;
  kind: SourceKind;
  revision: NonEmptyText;
  path: SourcePath;
  ...Record<never>;
}

enum Completeness {
  complete,
  incomplete,
}

model ImpactSnapshot {
  identity: EvidenceId;
  revision: NonEmptyText;
  completeness: Completeness;
  truncated: boolean;
  gaps: NonEmptyText[];
  ...Record<never>;
}

model RequirementStatement {
  id: EvidenceId;
  statement: NonEmptyText;

  @minItems(1)
  @uniqueItems
  source_ids: EvidenceId[];

  ...Record<never>;
}

model Command {
  @minItems(1)
  argv: string[];

  working_directory: NonEmptyText;
  ...Record<never>;
}

model ProofObligation {
  proof_id: EvidenceId;
  statement: NonEmptyText;

  @minItems(1)
  @uniqueItems
  obligation_ids: EvidenceId[];

  evidence_kind: EvidenceId;
  command: Command;
  tool_identity: NonEmptyText;
  configuration_ref: NonEmptyText;
  ...Record<never>;
}

model Unknown {
  id: EvidenceId;
  statement: NonEmptyText;
  disposition: UnknownDisposition;
  owner: NonEmptyText;
  resolution?: NonEmptyText;
  ...Record<never>;
}

model ChangeDefinition {
  @minItems(1)
  requirements: RequirementStatement[];

  preservation_constraints: RequirementStatement[];

  @minItems(1)
  proof_obligations: ProofObligation[];

  unknowns: Unknown[];
  ...Record<never>;
}

@pattern("^[A-Z][A-Z0-9]{0,9}-[1-9][0-9]{0,8}$")
scalar TrackerIssue extends string;

model WorkspaceChangeRequest {
  tracker: "linear";

  @pattern("^[a-z0-9][a-z0-9-]{0,63}$")
  workspace: string;

  issue: TrackerIssue;
  ...Record<never>;
}

model SiteChangeRequest {
  tracker: "jira";

  @pattern("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$")
  site: string;

  issue: TrackerIssue;
  ...Record<never>;
}

@oneOf
union ChangeRequest {
  WorkspaceChangeRequest,
  SiteChangeRequest,
}

@extension(
  "allOf",
  #[
    #{
      `if`: #{ properties: #{ required: #{ `const`: true } } },
      then: #{ properties: #{ signature_kinds: #{ minItems: 1 } } },
      `else`: #{
        properties: #{
          signature_kinds: #{ maxItems: 0 },
          approvers: #{ maxItems: 0 },
        },
      },
    }
  ]
)
model SignedApprovalPolicy {
  required: boolean;

  @uniqueItems
  signature_kinds: SignatureKind[];

  @uniqueItems
  approvers: NonEmptyText[];

  ...Record<never>;
}

model ReviewWorkflow {
  run_id: EvidenceId;
  decision_event_kind: "change_assurance.review_decided";
  signed_approval: SignedApprovalPolicy;
  ...Record<never>;
}

@jsonSchema
@extension("title", "ChangeAssuranceRecordV2")
@extension(
  "$comment",
  "Generated from typespec/main.tsp. Regenerate with make change-assurance-schemas."
)
@extension(
  "allOf",
  #[
    #{
      `if`: #{ required: #["external_configuration"] },
      then: #{
        properties: #{
          review_workflow: #{
            properties: #{
              signed_approval: #{
                properties: #{ required: #{ `const`: true } },
              },
            },
          },
        },
      },
    }
  ]
)
model `change-assurance-record-v2.schema` {
  schema_version: 2;
  record_type: "change_assurance";
  record_id: EvidenceId;
  revision: PositiveInteger;
  subject: ChangeSubject;

  @minItems(1)
  source_connections: SourceConnection[];

  impact_snapshot: ImpactSnapshot;
  definition: ChangeDefinition;

  @minItems(1)
  change_requests?: ChangeRequest[];

  review_workflow: ReviewWorkflow;
  external_configuration?: ExternalConfiguration;
  ...Record<never>;
}

enum Outcome {
  valid,
  invalid,
  incomplete,
}

enum Reason {
  schema_invalid,
  record_revision_mismatch,
  parent_missing,
  parent_invalid,
  parent_mismatch,
  revision_gap,
  impact_incomplete,
  impact_truncated,
  unresolved_unknown,
  decision_missing,
  event_chain_missing,
  event_chain_invalid,
  decision_mismatch,
  approval_record_mismatch,
  policy_weakened,
  approval_signer_untrusted,
  approval_signature_bad,
  approval_unverified,
  approval_meaning_missing,
  approval_missing,
  external_baseline_invalid,
  external_baseline_mismatch,
  external_baseline_missing,
  external_coverage_incomplete,
  external_delta_mismatch,
  external_observation_invalid,
  external_observation_mismatch,
  external_scope_mismatch,
  review_rejected,
  review_revision_requested,
  attestation_missing,
  attestation_schema_invalid,
  attestation_id_mismatch,
  output_missing,
  output_size_mismatch,
  output_integrity_mismatch,
  proof_integrity_statement_missing,
  proof_integrity_mismatch,
  proof_integrity_checkpoint_untrusted,
  proof_integrity_checkpoint_bad,
  proof_integrity_unavailable,
  record_binding_mismatch,
  candidate_revision_mismatch,
  proof_id_mismatch,
  command_mismatch,
  tool_identity_mismatch,
  configuration_mismatch,
  result_failed,
  result_unavailable,
  result_not_computed,
  evidence_stale,
  evidence_vacuous,
  evidence_unrelated,
  audit_finding,
  audit_not_evaluated,
  apparatus_touched,
  negative_control_uncaught,
  diff_missing,
}

model Check {
  outcome: Outcome;
  reasons: Reason[];
  ...Record<never>;
}

model ExternalVerification {
  record_digest: ContentDigest;
  prior: BaselineReference;
  candidate: BaselineReference;
  check: Check;
  ...Record<never>;
}

model Checks {
  record: Check;
  lineage: Check;
  review: Check;
  impact: Check;
  ...Record<never>;
}

enum Decision {
  approved,
  rejected,
  revise,
}

model CertificateTrust {
  certificate_identity: NonEmptyText;
  certificate_oidc_issuer: NonEmptyText;
  principal: NonEmptyText;
  ...Record<never>;
}

model ClaimedTrust {
  allowed_signers: NonEmptyText;
  gitsign?: CertificateTrust;
  ...Record<never>;
}

@pattern("^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]Z$")
scalar UtcSeconds extends string;

@extension(
  "oneOf",
  #[
    #{
      required: #["signed_at", "signed_at_source"],
      not: #{ required: #["signed_at_missing"] },
    },
    #{
      required: #["signed_at_missing"],
      not: #{
        anyOf: #[
          #{ required: #["signed_at"] },
          #{ required: #["signed_at_source"] }
        ],
      },
    }
  ]
)
model ClaimedApproval {
  protocol: "engineering-assurance.approval-verify-result/v1";
  tag: NonEmptyText;
  trust: ClaimedTrust;

  @maxLength(256)
  record_digest: NonEmptyText;

  approver: NonEmptyText;

  @minItems(1)
  meaning: string[];

  signature_kind: SignatureKind;
  signed_at?: UtcSeconds;
  signed_at_source?: "tagger_date";
  signed_at_missing?: "tagger_date_unreadable";
  ...Record<never>;
}

model DecisionEvent {
  run_id: EvidenceId;
  event_id: EvidenceId;
  sequence: PositiveInteger;
  recorded_actor: NonEmptyText;
  decision: Decision;
  claimed_approval: ClaimedApproval | null;
  ...Record<never>;
}

model AuditFinding {
  obligation_id: EvidenceId;
  kind: NonEmptyText;
  ...Record<never>;
}

@pattern("^[a-f0-9]{40}([a-f0-9]{24})?$")
scalar ObjectId extends string;

enum CheckpointStatus {
  not_configured,
  verified,
  wrong_checkpoint,
  untrusted_signer,
  signed_bad,
  unsigned,
  unverifiable,
}

model ProofReceipt {
  proof_id: EvidenceId;

  @minItems(1)
  obligation_ids: EvidenceId[];

  attestation_id: EvidenceId | null;
  content_digest: ContentDigest | null;
  integrity_statement_digest: ContentDigest | null;
  integrity_tag_object_id: ObjectId | null;
  integrity_checkpoint_status: CheckpointStatus | null;
  audit_findings: AuditFinding[];
  outcome: Outcome;
  reasons: Reason[];
  ...Record<never>;
}

model ReceiptUnknown {
  id: EvidenceId;
  disposition: UnknownDisposition;
  ...Record<never>;
}

@jsonSchema
@extension("title", "VerificationReceiptV2")
@extension(
  "$comment",
  "Generated from typespec/main.tsp. Regenerate with make change-assurance-schemas."
)
model `verification-receipt-v2.schema` {
  schema_version: 2;
  record_type: "verification_receipt";
  record_id: EvidenceId;
  record_revision: PositiveInteger;
  candidate_revision: NonEmptyText;
  decision_event: DecisionEvent | null;
  checks: Checks;
  proofs: ProofReceipt[];
  unknowns: ReceiptUnknown[];
  outcome: Outcome;
  reasons: Reason[];
  governing_plan_id: NonEmptyText | null;
  diff_paths_supplied: boolean;
  external_configuration?: ExternalVerification;
  ...Record<never>;
}

enum ExportFormat {
  csv,
  json,
}

enum FieldDelimiter {
  comma,
  semicolon,
  tab,
}

// A system name leaves room for the colon and the 32 digits of an item ID.
@pattern("^[A-Za-z0-9][A-Za-z0-9._-]{0,222}$")
scalar SystemName extends string;

@extension(
  "anyOf",
  #[#{ required: #["value"] }, #{ required: #["export_digest"] }]
)
model MappedColumns {
  @minItems(1)
  @uniqueItems
  setting: NonEmptyText[];

  value?: NonEmptyText;
  export_digest?: NonEmptyText;
  version?: NonEmptyText;
  changed_by?: NonEmptyText;
  approved_by?: NonEmptyText;
  changed_at?: NonEmptyText;
  ...Record<never>;
}

@jsonSchema
@extension("title", "ExternalBaselineMappingV1")
@extension(
  "$comment",
  "Generated from typespec/main.tsp. Regenerate with make change-assurance-schemas."
)
@extension(
  "allOf",
  #[
    #{
      `if`: #{ properties: #{ format: #{ `const`: "csv" } } },
      then: #{ not: #{ required: #["rows"] } },
      `else`: #{ not: #{ required: #["delimiter"] } },
    }
  ]
)
model `external-baseline-mapping-v1.schema` {
  schema_version: 1;
  format: ExportFormat;
  delimiter?: FieldDelimiter;

  @minItems(1)
  rows?: NonEmptyText[];

  baseline_id: QualifiedItemId;
  coverage_scope_id: QualifiedItemId;
  system: SystemName;
  environment: NonEmptyText;
  columns: MappedColumns;
  ...Record<never>;
}
