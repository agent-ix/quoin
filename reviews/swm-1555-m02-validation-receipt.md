# SWM-1555 M02 fix-forward validation receipt

## Focused checks

The scoped run used Quire 0.62.1 at
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire`
and business type module `e8dc67c2` at
`/mnt/build/swm-1546-types-e8dc67c2/spec_objects_business`. The other pinned
modules were `spec-artifacts-iso`, `spec-artifacts-process`,
`spec-objects-enterprise`, and `spec-objects-governance` under
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/`.

Quire validated E015/E016/E017/E018/E019/E020/E322/E331, the two M02-local
owner request commands, and M02. It exited 0 with 11/11 documents grammar-clean
and zero grammar findings. It reported existing module-registry warnings and
unresolved external `depends_on` link warnings. No shared event catalogue files
or external event stubs were changed.

The Rust fixture was compiled and run with:

```sh
rustc --edition=2021 spec/validation/m02_reachability.rs -o /tmp/swm1555-m02-reachability
/tmp/swm1555-m02-reachability
```

Output: `M02 validation PASS: 8 states, 23 joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, M45/M46 source direction, distinct owner request triggers, exact E020-to-M04 branch routes, schema codecs, M70/M76 readback and E331/M14 ownership checked`.

The checker validates the M45 E191 → Quoin E017 projection separately from
M46 E192 → Quoin E019 and M46 E194 → answered-finding readback. It checks T12
and T13 against a distinct immutable owner-approval request. T16a/T17a each
emit one E020 from a distinct owner-retirement request choice. T16/T17 consume
that durable E020 before committing retirement and each emit the Board #456
M04 request type with the original cause, occurrence, currently Ready case,
case revision, and governing-plan revision. The check
also validates the event schemas, empty legacy Emits cells, exact output
bindings, reachability, and state exits. `git diff --check` passed.

## Source evidence and owner boundaries

Board PR #456 merged at `041c28f96b86c3e49c43445ff35160bb88818cd3`. Its M04
request contract accepts original E020 as `original_cause` and requires
`occurred_at`, `case`, `case_revision`, and `governing_plan_revision`. The
M04 owner independently verifies the original durable Quoin retirement and
current Ready-case/design-loss conditions. M02 now routes the original E020
identity via that exact contract; M04 alone owns E329 publication.

FR-1546 rows 311–316, 391, 515–522, 678, and 687 remain the event roster and
ownership basis. M45 owns E191/E196, M46 owns E192/E194, and M14 owns E085.
M02 does not publish those foreign facts. The canonical E018/E019 payloads
remain unchanged.

Remaining owner contracts:

- **Board/M45/M46:** E191, E192, and E194 remain unresolved in the selected
  Board event corpus; the machine binds these exact original receipts to their
  M45/M46 owners.
- **Quoin/M70/M76:** M02 requires an authoritative complete current-use
  readback that qualifies later applicable adverse evidence, plus the exact
  plan-scoped M76 required/not-required disposition and matching current run.
  M70/M76 still need to expose and define that readback contract.
- **Quoin/M70:** a matching live-plan E331 pre-approval withdrawal ingress is
  an explicit M70-owned requirement. M02 requires a readback bound to the exact
  E331, spec revision, plan id/revision, `settlement_owner=M70`, and
  `settlement_boundary=first_candidate`. The current M70 contract does not
  define that readback; M02 does not claim it exists.
- **Board/M14:** M14 remains the E085/review-duty owner. Its qualified M45
  admission/disposition handoff and duration remain external; no duration is
  invented in M02.

No strict full-corpus run, broad CI, Quoin human acceptance acknowledgement,
or ticket completion claim is made here.
