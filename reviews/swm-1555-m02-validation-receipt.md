# SWM-1555 M02 fix-forward validation receipt

## Focused checks

The scoped run used Quire 0.62.1 at
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire`
and business type module `e8dc67c2` at
`/mnt/build/swm-1546-types-e8dc67c2/spec_objects_business`. The other pinned
modules were `spec-artifacts-iso`, `spec-artifacts-process`,
`spec-objects-enterprise`, and `spec-objects-governance` under
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/`.

Quire validated E015/E016/E017/E018/E019/E020/E322/E331, the three M02-local
command/receipt events, and M02. It exited 0 with 12/12 documents grammar-clean
and zero grammar findings. It reported existing module-registry warnings and
unresolved external `depends_on` links. No shared event catalogue files or
external event stubs were changed.

The Rust fixture was compiled and run with:

```sh
rustc --edition=2021 spec/validation/m02_reachability.rs -o /tmp/swm1555-m02-reachability
/tmp/swm1555-m02-reachability
```

Output: `M02 validation PASS: 8 states, 23 joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, M45/M46 source direction, distinct owner request triggers, exact E020-to-M04 branch routes, schema codecs, M70/M76 readback and E331/M14 ownership checked`.

T16a/T17a now write only the noncanonical machine-local
`M02-RetirementPrepared` receipt while the revision remains Approved. The
receipt binds the owner request UUID to a separate receipt UUID and a separate
issuer-qualified Quoin event identity. T16/T17 consume that receipt; the
terminal state change and canonical E020 publication occur together. Both
branches bind the M04 request's original cause to the prepared issuer-qualified
E020 identity and the exact current Ready case, case revision, and governing
plan revision. Each per-case M04 request takes `occurred_at` from the canonical
E020 emitted in that same terminal commit, not from the preparation receipt.
E020 is not equated with the owner request UUID.

Pre-approval E331 withdrawal now requires an authoritative complete M70 lookup.
The `no_matching_live_plan` path has no unconditional M70-plan record
dependency. A matched plan still requires its exact identity and first-candidate
M70 settlement. `git diff --check` passed.

## Source evidence and owner boundaries

Board PR #456 merged at `041c28f96b86c3e49c43445ff35160bb88818cd3`. Its M04
request contract accepts original E020 as `original_cause` and requires
`occurred_at`, `case`, `case_revision`, and `governing_plan_revision`. The M04
owner independently verifies the original durable retirement and current
Ready-case/design-loss conditions. M02 routes the original E020 identity via
that exact contract; M04 alone owns E329 publication.

FR-1546 rows 311–316, 391, 515–522, 678, and 687 remain the event roster and
ownership basis. M45 owns E191/E196, M46 owns E192/E194, and M14 owns E085.
M02 does not publish those foreign facts. Canonical E018/E019 payloads remain
unchanged.

External owner blockers:

- **Quoin/M70/M76:** Current M70 artifacts do not define the exact typed
  current-use and plan-scoped qualification readbacks required by M02. The
  approval guard remains unknown until M70 publishes the exact current plan,
  subject/revision, policy, pins, findings and complete evidence cut, with a
  required/not-required M76 disposition and matching latest run when required.
  M02 does not treat historical E283 or earlier M76 as sufficient.
- **Quoin/M70:** M70 has not defined a matching-live-plan E331 ingress and
  first-candidate settlement readback. M02 states the required binding and
  keeps the guard blocked pending that owner contract. A complete authoritative
  no-match lookup does not require a plan record.
- **Board/M14:** M14 remains the E085/review-duty owner. Its qualified M45
  admission/disposition handoff and duration remain external; no duration is
  invented in M02.

Strict full-corpus resolution still lacks canonical ix-board declarations for
E191, E192, E194 and E196. No broad CI, Quoin human acceptance acknowledgement,
or ticket completion claim is made here.
