---
id: AUTH-POLICY-clinic
title: Clinic access policy
type: authorization_policy
object: authorization_policy
policy_language: cedar
policy_file: policies/clinic.cedar
schema_file: policies/clinic.cedarschema
cedar_entities:
  principal_type: ClinicApp::User
  roles:
    ROLE-billing: ClinicApp::Role::"billing"
    ROLE-clinician: ClinicApp::Role::"clinician"
  resources:
    ASSET-patient-record: ClinicApp::Document
  actions:
    view: ClinicApp::Action::"view"
question_trace_bindings:
  - role_id: ROLE-billing
    asset_id: ASSET-patient-record
    verb: view
    trace_ids: [FR-001-AC-2, FR-001-AC-1]
relationships:
  - {type: governs, target: ix://example-org/clinic/ROLE-clinician}
---

# Clinic access policy

## Purpose

Only clinicians view patient records.
