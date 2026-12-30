# SWM-1555 M02 fix-forward validation receipt

## Scoped checks

The validation uses the Quire 0.62.1 executable at
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire`
and the Quoin business module pinned at `e8dc67c2` from
`/mnt/build/swm-1546-types-e8dc67c2/spec_objects_business`. The other pinned
modules are `spec-artifacts-iso`, `spec-artifacts-process`,
`spec-objects-enterprise`, and `spec-objects-governance` under
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/`.

The focused Quire command was:

```sh
/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire validate --scope /home/peter/dev/worktrees/swm-1555-m02-fix-forward --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-iso --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-process --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-enterprise --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-governance --module /mnt/build/swm-1546-types-e8dc67c2/spec_objects_business spec/events/E015.md spec/events/E016.md spec/events/E017.md spec/events/E018.md spec/events/E019.md spec/events/E020.md spec/events/E322.md spec/events/E331.md spec/machines/design-approval.md --summary
```

Result: exit 0, 9/9 documents grammar-clean and zero grammar findings. Quire
reported module-registry warnings and unresolved external `depends_on` links
for Board/M45/M46/M70/M14 and E189. Those external targets remain indexed
references and were not stubbed or edited.

The Rust fixture was compiled and run with:

```sh
rustc --edition=2021 spec/validation/m02_reachability.rs -o /tmp/swm1555-m02-reachability
/tmp/swm1555-m02-reachability
```

Output: `M02 validation PASS: 8 states, 21 joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, exact event direction and cardinality, blocked E020 cause/case scope, schema codecs, current M70/M76 cut and E331/M14 ownership checked`.

The fixture joins every operating-contract row to one human transition and one
output binding, rejects duplicates, and requires empty legacy `Emits` cells.
It checks T10's one E019 output from qualified original M45/M46 findings, T12's
one E018 output with protected publish and replay no-op semantics, and the exact
T16/T17 E020 trigger and receipt. Each retirement operation must preserve the
original E020 identity, affected case, `case_revision`, and
`governing_plan_revision` while recording that M04 ingress is undeclared and
M02 issues no reassessment request or E329. It also checks the revised event
schemas, current M70/M76 adverse-evidence cut, E331 pre-approval settlement
readback, M14 clock ownership, reachability, and nonterminal exits.

## Owner-boundary blockers

- **Board/M04:** the current Board contract does not declare E020 as a
  readiness-loss ingress. M02 preserves the exact E020 cause and affected case,
  case revision, and governing plan revision as a Board-owned dependency; it
  does not claim an authorized request or emit E329. M04 must define and own
  that ingress and qualification.
- **Board/M45/M46:** the strict selected ix-board corpus previously lacked
  canonical indexed declarations for E191, E192, E194, and E196. M02 retains
  those references as owner receipts and does not author stubs or catalogue
  entries. M45 owns E191/E196; M46 owns E192/E194.
- **Quoin/M70 and M76:** M02 requires an authoritative complete current plan
  use cut, including later applicable adverse E282, and a current plan/model/
  source-pinned M76 result when required. M70/M76 must supply those authoritative
  readbacks and the plan-scoped `not_required` disposition. Historical E283 or
  an earlier M76 pass alone does not authorize approval.
- **Board/M14:** M14 owns E085 and the review obligation. M02 has no E085
  transition or clock; its duration remains unset until M14 supplies the owning
  contract. Qualified M45 admission/disposition is the only stated start and
  settlement source.

The review receipt from earlier M02 work is not reused as validation for this
expanded diff. No strict-corpus run, broad CI, Quoin acceptance acknowledgement,
or ticket completion claim is made here.
