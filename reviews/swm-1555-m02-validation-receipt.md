# SWM-1555 M02 validation receipt

## Scoped Quire result

The scoped M02 run used Quire 0.62.1 at
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire`
and the business type module pinned at `e8dc67c2` from
`/mnt/build/swm-1546-types-e8dc67c2/spec_objects_business`. Other module roots
were `spec-artifacts-iso`, `spec-artifacts-process`, `spec-objects-enterprise`,
and `spec-objects-governance` under
`/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/`.

Exact command:

```sh
/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire validate \
  --scope /home/peter/dev/worktrees/swm-1555-m02-main \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-iso \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-process \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-enterprise \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-governance \
  --module /mnt/build/swm-1546-types-e8dc67c2/spec_objects_business \
  'spec/events/*.md' spec/machines/design-approval.md 'spec/reviews/swm-1555-m02/*.md' --summary
```

The scoped command validated six M02-owned events, canonical E018/E019 from
Quoin main, the M02 machine, and eight ticket-specific review documents.
The worktree is based on current Quoin `origin/main` at `30bedc4226e5728c620bc8f927037a6cb2841e33`, which includes canonical event commit `ba57e3541` and M70 duty/refusal updates. Result: exit 0; 22/22 documents grammar-clean,
zero grammar findings, and no document structural failures. Quire reports
module-registry warnings and unresolved external targets because this scoped run
has no bundle index.

## Strict corpus result

The strict corpus run used the same executable and module roots, with:

- `agent-ix/quoin=/home/peter/dev/worktrees/swm-1555-m02-main`
- `agent-ix/dev-team=/mnt/build/i53-board-reviewed-spec.KIrFf926/canonical-corpus/dev-team`
- `agent-ix/ix-board=/mnt/build/i53-board-reviewed-spec.KIrFf926/canonical-corpus/ix-board`

Result: exit 3, 277 corpus-wide OKF bundle validation errors. The selected
ix-board bundle resolves E085 and E329 but lacks canonical declarations for
E191, E192, E194, and E196. It also reports existing dangling references and
quality-characteristic findings elsewhere in the selected Quoin/dev-team/ix-board
bundles. M02 retains the canonical indexed event IDs and does not add stubs or
edit the shared catalogue. E044 remains an indexed identity only; its canonical
`change.blocked` event is emitted by M06, not M02.

Exact command:

```sh
/mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/.bin/quire validate \
  --okf --strict \
  --repo agent-ix/quoin=/home/peter/dev/worktrees/swm-1555-m02-main \
  --repo agent-ix/dev-team=/mnt/build/i53-board-reviewed-spec.KIrFf926/canonical-corpus/dev-team \
  --repo agent-ix/ix-board=/mnt/build/i53-board-reviewed-spec.KIrFf926/canonical-corpus/ix-board \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-iso \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-artifacts-process \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-enterprise \
  --module /mnt/build/swm1545-quire-fixtures.Uen2rhMK/validation-tools/node_modules/@agent-ix/spec-objects-governance \
  --module /mnt/build/swm-1546-types-e8dc67c2/spec_objects_business
```

## Tool-checked reachability

A Rust checker at `spec/validation/m02_reachability.rs` joins every operating
contract transition to its human transition row and explicit output-binding row.
It rejects duplicate typed transition ids, proves T10 has one `request_changes`
record and E019/E192 bindings, proves T12 publishes E018, requires exactly two
outputs for T10 (E019 and E192) and at most one output for every other row, checks
every output binding against the operating contract, requires
every legacy `Emits` cell to be empty, checks endpoints, traverses from Draft,
asserts the reached state set equals the declared state set, and checks exits
for every nonterminal state.
It was compiled and run with:

```sh
rustc --edition=2021 spec/validation/m02_reachability.rs -o /tmp/swm1555-m02-reachability
/tmp/swm1555-m02-reachability
```

Output: `M02 validation PASS: 8 states, 22 joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, trigger inventory/evidence order/resume scope and per-transition output cardinality checked`. Negative mutants changing T10's E019 trigger to E999, changing the persisted M45 sender equality, and removing T11's exact M45 review-scope bindings were rejected.

## Quoin review workflow

Fresh post-fix run `swm-1555-m02-review-r16` uses the requested skill at
`/home/peter/dev.before-xfs/quoin/skills/spec-review`, with base plus all seven
analysis lenses and the eight ticket-specific docs in
`spec/reviews/swm-1555-m02/`. Its human `validated -> accepted` gate remains
unacknowledged; the current phase is `validated`. E018 and E019 are canonical Quoin main artifacts; M02 consumes
them as trigger refs and publishes E019 on T10 and E018 on T12. M02 links to
them without authoring copies. Approval reads M70/M45/authorship/qualification
from authoritative sources and matches E018's exact revision and ordered
acceptance evidence. E019's ordered `required_changes` is derived from the
current exact M45 blocking findings and T11 resumes those same finding IDs for
that revision. Final independent M45 design review, accepted M70 evidence, and
plan-scoped M76 disposition remain runtime approval obligations. No ticket
completion is asserted.
