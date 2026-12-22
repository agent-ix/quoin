---
id: POLICY-turbine
title: Turbine access policy
type: authorization_policy
object: authorization_policy
policy_language: cedar
policy_file: policies/turbine.cedar
schema_file: policies/turbine.cedarschema
cedar_entities:
  principal_type: Wind::User
  roles:
    ROLE-operator: Wind::Role::"operator"
    ROLE-supplier: Wind::Role::"supplier"
  resources:
    T7: Wind::Turbine
  actions:
    dispatch: Wind::Action::"dispatch"
    read_vibration: Wind::Action::"read_vibration"
relationships:
  - {type: governs, target: 'ix://example/wind-facility/ROLE-operator'}
  - {type: governs, target: 'ix://example/wind-facility/ROLE-supplier'}
---

# Turbine access policy

## Purpose

The supplier reads the vibration of T7. Only operators send commands.
