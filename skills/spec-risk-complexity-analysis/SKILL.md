---
name: spec-risk-complexity-analysis
description: Identify technical risks and volatility in requirements before tasking.
---

# Risk & Complexity Analysis

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

Surface the requirements that are most likely to fail, slip, or churn — so they can be sliced smaller, prototyped first, or hedged with extra verification.

## When to use

- When `spec-review` selects it for a volatile, novel or hard-to-estimate requirement.
- Before `spec-to-plan` decomposes tasks.
- After any major external change (new compliance regime, new SLA, new vendor).

## Risk dimensions

Each FR/StR/NFR is scored on two independent axes.

### Technical risk

Flag a requirement as **high risk** if it involves any of:

- **Novel technology** — first time this team or system uses it (new database engine, new protocol, new language runtime).
- **Concurrency / distributed coordination** — multi-writer state, consensus, leader election, exactly-once semantics.
- **Security or compliance constraint** — regulated data, cryptographic primitives, auth boundary changes.
- **Hard performance guarantee** — quantified latency/throughput/availability bounds (p99, RPO/RTO).

Otherwise medium (one of the above is tangentially involved) or low.

### Volatility

Flag a requirement as **high volatility** if it is likely to change due to:

- **Policy evolution** — regulatory or org policy not yet stable.
- **External contracts** — depends on a third-party API we don't control.
- **Product discovery** — UX or business rules expected to shift as users are observed.

Otherwise medium or low.

## Process

Cover the requirements in the scope the caller gives; the whole spec only for a full audit.

1. **Score** every FR/StR/NFR in scope on both axes.
2. **Mitigate high-risk, low-volatility** items by spiking/prototyping early and adding contract/property tests.
3. **Mitigate high-volatility** items by slicing into smaller iterative tasks and avoiding deep dependencies on them.
4. **Produce the risk register** below.

## Deliverable template

Include the risk analysis in the SpecReview described below.

```markdown
# Risk Register

| Req | Tech Risk | Volatility | Drivers | Mitigation |
|-----|-----------|------------|---------|------------|
| FR-018 | High | Low | Distributed lock, exactly-once payout | Spike + property tests + contract test against ledger |
| FR-022 | Medium | High | UX flow under product discovery | Slice into 3 iterative tasks; avoid downstream coupling |
| NFR-005 | High | Low | p99 < 50ms across 100rps | Load test as quality gate; budget allocated in FR-018 |
| FR-030 | Low | High | Tax rules change quarterly | Move rule table behind config; ship update path |

## Top hazards

1. FR-018 — distributed exactly-once payout (see mitigation above).
2. NFR-005 — perf budget owns FR-018's success; if perf fails, payout slips.
```

## Acceptance Criteria

- Every requirement in scope has both axes scored (no blanks).
- Every High on either axis has a named mitigation.
- The "Top hazards" section names up to 5 items in scope the team should review live before plan generation.

## Output contract

Emit one `SpecReview` with `analysis: risk-complexity`, following the
[SpecReview emit contract](../spec-review/references/emit.md).
