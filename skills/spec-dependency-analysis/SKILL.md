---
name: spec-dependency-analysis
description: Analyze dependencies and separate enablement from feature work.
---

# Dependency & Ordering Analysis

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

Identify prerequisite relationships between requirements so work can be sequenced. The deliverable is a directed acyclic graph (DAG) of FRs/StRs/NFRs in **logical order**, not a schedule.

## When to use

- Before `spec-to-plan` — `spec-to-plan` consumes the DAG.
- After all FRs have been written and reviewed.
- Whenever new FRs are added that may unblock or block existing work.

## Process

1. **Identify prerequisite edges.** For each FR/StR/NFR in scope, list every other requirement that MUST be satisfied before this one can be implemented. Express each as `A → B` (A is prerequisite to B).

2. **Classify each requirement.**
   - **Enablement** — frameworks, abstractions, scaffolding, schema/migration, shared libs. Has no business-visible behavior on its own.
   - **Feature** — business or user-visible behavior.

   **Rule**: Enablement requirements MUST be tasked before any feature that depends on them.

3. **Verify acyclicity.** If any cycle is found, the spec is malformed — break the cycle by introducing a separation FR or merging the cyclic requirements.

4. **Produce the deliverable.** Use the template below.

## Deliverable template

Include the dependency analysis in the SpecReview described below.

```markdown
# Dependency Analysis

## Classification

| Requirement | Class | Rationale |
|-------------|-------|-----------|
| FR-001 | Enablement | Defines the auth middleware all feature FRs use |
| FR-002 | Enablement | Database schema for user records |
| FR-003 | Feature | Login flow — depends on FR-001, FR-002 |
| FR-004 | Feature | Password reset — depends on FR-001, FR-002 |

## Dependency Graph

​```mermaid
graph TD
  FR-001[FR-001: Auth middleware]
  FR-002[FR-002: User schema]
  FR-003[FR-003: Login flow]
  FR-004[FR-004: Password reset]
  FR-001 --> FR-003
  FR-002 --> FR-003
  FR-001 --> FR-004
  FR-002 --> FR-004
​```

## Topological Order (suggested implementation sequence)

1. FR-001, FR-002 (enablement, parallelizable)
2. FR-003, FR-004 (features, parallelizable after enablement)

## Cycles

None detected.
```

## Scope

Cover the requirements in the scope the caller gives, plus the requirements they
link to by frontmatter relationships; the whole spec only for a full audit. For a
frontmatter-links-only change, `spec-review` asks for the links check alone: confirm
each added or changed link names a real prerequisite and introduces no cycle.

## Acceptance Criteria

- Every requirement in scope appears in the classification table exactly once.
- Every edge in the graph corresponds to an explicit prerequisite — no "soft" dependencies.
- No cycles.
- Topological order respects: all enablement before any feature that depends on it.

## Output contract

Emit one `SpecReview` with `analysis: dependency`, following the
[SpecReview emit contract](../spec-review/references/emit.md).
