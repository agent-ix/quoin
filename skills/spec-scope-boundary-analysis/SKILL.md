---
name: spec-scope-boundary-analysis
description: Define system boundaries and allocate responsibilities for ISO-style specifications.
---

# Scope & Boundary Analysis

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

Define what the system owns, what it consumes from outside, and which component owns each requirement.

## When to use

- Once the StR/FR set is stable but before tasking.
- When a new external dependency or component is introduced.
- During `spec-app-review` for application-type specs that span multiple components.

## Process

Cover the requirements in the scope the caller gives and the boundary they change;
the whole spec only for a full audit.

1. **System Boundary Definition.**
   - Enumerate in-scope responsibilities (what this system guarantees).
   - Enumerate external dependencies (what it consumes and trusts).
   - For each dependency, mark whether its behavior is **assumed** (we don't verify it) or **guaranteed** (we verify via contract test).

2. **Responsibility Allocation.** For each FR/StR/NFR in scope, assign:
   - An **owning component or subsystem**.
   - A **responsibility class**:
     - `core` — domain logic specific to this system.
     - `infrastructure` — persistence, transport, scheduling, storage.
     - `cross-cutting` — auth, logging, metrics, error handling, audit.

   This step defines *where* work belongs, not *how* it is done.

3. **Produce the deliverable** using the template below.

## Deliverable template

Include the scope and boundary analysis in the SpecReview described below.

```markdown
# Scope & Boundary Analysis

## System Context

​```mermaid
flowchart LR
  user([User])
  ext1[(External: Identity Provider)]
  ext2[(External: Audit Log Sink)]
  subgraph SUT [System Under Spec]
    api[API Gateway]
    core[Core Service]
    db[(Postgres)]
  end
  user --> api --> core --> db
  core -->|assumed| ext1
  core -->|guaranteed via contract test| ext2
​```

## In-Scope Responsibilities

- Authenticate and authorize all inbound API requests.
- Persist domain entities X, Y, Z with the schema defined in FR-010..FR-012.
- Emit audit events on every state transition.

## External Dependencies

| Dependency | Type | Assumed or Guaranteed | Contract |
|------------|------|------------------------|----------|
| Identity Provider | OIDC | Assumed | Provider's published spec |
| Audit Log Sink | HTTP | Guaranteed | IT-005 contract test |

## Responsibility Allocation

| Requirement | Owning Component | Class |
|-------------|------------------|-------|
| FR-001 (auth middleware) | API Gateway | cross-cutting |
| FR-010 (user entity) | Core Service | core |
| FR-020 (postgres migration) | Core Service | infrastructure |
| NFR-003 (request log) | API Gateway | cross-cutting |
```

## Acceptance Criteria

- Every requirement in scope is assigned exactly one owning component and one responsibility class.
- Every external dependency the scope touches is marked `assumed` or `guaranteed` with a named contract.
- The system context diagram shows every external actor the scope names.
- No "TBD" entries in the allocation table.

## Output contract

Emit one `SpecReview` with `analysis: scope-boundary`, following the
[SpecReview emit contract](../spec-review/references/emit.md).
