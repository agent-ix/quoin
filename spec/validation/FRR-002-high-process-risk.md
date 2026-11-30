---
id: FRR-002
title: "Proposed Quoin features that can make false assurance claims"
type: FeatureRiskRating
scope: supplier
rating: high_process_risk
status: accepted
rated_by: Peter Krenesky
relationships:
  - target: ix://agent-ix/quoin/IU-001
    type: uses_intended_use
  - target: ix://agent-ix/quoin/FR-012
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-029
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-030
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-032
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-033
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-034
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-035
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-036
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-037
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-039
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-040
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-042
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-046
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-060
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-064
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-065
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-069
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-087
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-088
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-093
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-094
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-107
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-108
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-110
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-111
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-115
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-116
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-120
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-133
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-135
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-152
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-153
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-164
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-174
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-175
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-185
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-186
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-188
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-190
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-194
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-196
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-208
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-211
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-214
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-217
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-218
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-225
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-235
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-236
    type: rates_feature
  - target: ix://agent-ix/quoin/FR-237
    type: rates_feature
---
# Proposed Quoin features that can make false assurance claims

## Rationale

These are proposed supplier-side ratings for IU-001, unsigned and unaccepted pending a human decision. Each retained high feature can itself falsely state that verification, traceability, discharge, or approval occurred.

## Assurance activities

| Activity | Acceptance criterion |
|---|---|
| Exercise command parsing and module resolution with valid, missing, and conflicting inputs; inspect the selected command, contract, and output. | FR-012-AC-1 |
| Run evidence-store and change-assurance checks with repeated, changed, and invalid inputs; compare retained bytes and refusal status. | FR-030-AC-1; FR-030-AC-2; FR-064-AC-1; FR-065-AC-1 |
| Exercise traceability, audit, and measurement calculations against small enumerated fixtures and independently compare the resulting statuses and rates. | FR-032-AC-1; FR-035-AC-1; FR-037-AC-1; FR-107-AC-1; FR-115-AC-1; FR-153-AC-1 |
| Verify discharge and approval outcomes with complete and incomplete evidence and with accepted and rejected signer inputs. | FR-046-AC-1; FR-093-AC-1; FR-188-AC-1; FR-208-AC-1; FR-211-AC-1; FR-225-AC-1 |
| Compare generated dossier and assurance exports with their source records, including missing-source and malformed-model cases. | FR-040-AC-1; FR-194-AC-1; FR-196-AC-1 |
| Exercise the self-test runner and report with passing, failing, timed-out, and missing-case inputs; inspect every retained run field. | FR-217-AC-1; FR-218-AC-1; FR-235-AC-1; FR-236-AC-1 |
| Deferred until FR-237 is built: exercise independent kit verification with complete and incomplete runs, identity conflicts, and seeded mismatches; inspect the overall outcome and findings. | FR-237-AC-1; FR-237-AC-2; FR-237-AC-3; FR-237-AC-4; FR-237-AC-5; FR-237-AC-6 |
