---
name: spec-review
description: Review requirements for quality, consistency, and completeness.
metadata:
  ix-flow-workflows: ./workflows
  ix-flow-invariant-provider:
    command: quoin
    args: [workflow-invariants]
    request-protocol: quoin.workflow-invariants/v1
    result-protocol: quoin.workflow-invariants-result/v1
    invariants:
      - review_selection_consistent
      - selected_analyses_covered
      - human_acceptance_required
---

# Review Requirements

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

Use this skill to validate requirements artefacts before implementation.

## Checklist

See **[references/checklist.md](references/checklist.md)** for the detailed quality gates.

## Choose the review set

Inspect applicable active `AssuranceProfile` documents using the installed catalog.
The current contract is `review_policy.mode` (`recommend` or `require`) and
`review_policy.operations` (`spec-review`, `code-review`, `gap-analysis`).
Record the actual profile paths and an applicability disposition, or explicitly
state why none applies. Resolve ambiguous applicability with the owner.

A required `spec-review` operation needs an accepted enforced review run.
The profile does not select individual analysis lenses. Requirements for
`code-review` or `gap-analysis` remain separate operations; a specification
review cannot mark those complete. Never author or interpret `review_selection`.

## Review scope and method selection

Review effort is proportional to the change. The agent measures the change,
selects the methods itself, and records the choice. It never stops to ask the
user which methods to run; ask only when the review would otherwise be
impossible (no diff or target can be determined, or profile applicability is
ambiguous). The user may still name methods up front; follow that instead.

### 1. Measure the change

Measure from the diff (`git diff --name-status <base>...HEAD` and the changed
hunks). Classify each touched file and requirement id by what changed:

- requirement text (statement, acceptance criteria rows, rule wording),
- frontmatter relationships only (links, `refines`, `depends`, and similar),
- test-case rows only,
- an ADR, shared type, shared format or other cross-cutting artifact.

Count the requirements touched and the cross-references the change adds or alters.

### 2. Scope

One count rule decides the scope:

| Scope | Condition |
| --- | --- |
| Small | At most 3 requirements touched, and no ADR, no shared type or format change, and no new rule spanning areas. Review the changed text, the requirements it links to by frontmatter relationships, the tests and code criteria it constrains, and the sibling requirement that must agree. |
| Large | 4 or more requirements touched, or any ADR or shared type or format change, or a new rule spanning areas (including a change of who owns a responsibility or boundary). Review every requirement touched and its linked neighbours. |

Small scope never reads the whole spec tree. Frontmatter-link-only, test-row-only
and typo edits are always small unless they touch 4 or more requirements.

### 3. Select methods

Base (the Checklist, scoped to the changed text and its neighbours) always runs.
Add methods by what the change needs:

| What changed | Scope | Methods added to base |
| --- | --- | --- |
| Frontmatter links only | Small | dependency (links check only) |
| Test-case rows only | Small | evidence on the touched criteria |
| Wording change in one requirement | Small | ears-conformance and integrity, on that requirement |
| New criterion or rule in 1 to 3 requirements | Small | ears-conformance, integrity, evidence on those requirements |
| New rule across routes or several requirements (4 or more, or spanning areas) | Large | integrity, dependency, object review (`spec-object-review`), failure-domain |
| Restructure, new shared type or format | Large | the row above plus scope-boundary |
| New component, responsibility or interface boundary | Large | scope-boundary, dependency, integrity |
| Volatile, novel or hard to estimate requirement | either | risk-complexity |
| ADR or security-relevant change (trust boundary, authz, secrets, input handling) | Large for an ADR, else as measured | the matching rows above plus `spec-security-analysis` |
| Criteria that may be unfalsifiable | either | `spec-criterion-strength-analysis` on those criteria |

A small change never gets the four-method set (integrity, dependency, object
review, failure-domain); that set is for large changes.

Rows combine: take the union. Run only the methods the union names. The seven
lenses are failure-domain, integrity, dependency, evidence, risk-complexity,
scope-boundary and ears-conformance (skills `spec-failure-domain-analysis`,
`spec-integrity-analysis`, `spec-dependency-analysis`, `spec-evidence-analysis`,
`spec-risk-complexity-analysis`, `spec-scope-boundary-analysis`,
`spec-ears-analysis`). Object review, security and criterion-strength are
additional direct methods, not enforced-run lenses.

### 4. Record the choice

Put this block in every review document, directly under `## Summary`, with the
exact heading and keys below so it can be found with `grep -A5 "^### Review selection"`:

```
### Review selection

- Scope: small | large (measured: <requirements touched>, <what changed>)
- Methods: <comma-separated list, starting with base>
- Reason: <why these methods>
- Skipped: <method: reason; or "none">
```

The agent fills it in; it is never a question to the user.

In an enforced run, record `review_set: base` when only base runs, `all` only
when the table selects all seven lenses, otherwise `subset` with the chosen
lenses in `selected_analyses`. Direct-only methods go in the Summary and their
own documents, not in `selected_analyses`.

### 5. Re-review after fixes

After a fix round, check the fix diff only, plus any requirement the fix newly
touches (apply sections 1 to 4 to that diff). Do not repeat the full review
unless a rule changed; if a rule changed, review that rule and what links to it.

## Process

The review is done when every selected method has written a validated document
covering the scope recorded in the Review selection block.

1.  Measure, scope and select (see above).
2.  Base review, always, over the scope only: the changed requirements, their
    frontmatter neighbours and the counterparts the Alignment section finds.
    Check ID formats, duplicates and link integrity, then work through the
    [Checklist](references/checklist.md), all seven of its sections. Its Hash /
    Digest / Pin Antipattern section applies to every review set.
3.  Run each selected method, in parallel where possible. Each lens covers the
    scope it is given, not the whole spec tree, unless the review is a full audit.
4.  Write one `SpecReview` per method (plus one with `analysis: base` for the
    base checklist) and validate each file you wrote, as
    [references/emit.md](references/emit.md) describes.

Do not proceed to implementation until the review is done.

## Enforced runs (workflow mode)

In an M02-enrolled repository, start the run with its signed launch locator
using `--m02-launch-commit`, `--m02-launch-path`, and the prebound `--id`.
For lifecycle review evidence, pass the original Board E191 identity to
`quoin design-approval apply` with the exact subject and expected lifecycle
version. Read the resulting receipt before treating a review as recorded in
M02. The workflow's own checks govern its analysis artifacts and human gate.

This installed skill contains `workflows/review/def.yaml`. Start from the subject
repository, using the absolute directory containing this SKILL.md:

```bash
ix-flow run review --path <this-skill-directory> --id <run-id> --target <repo-relative-path> --json
```

Before advancing, use `ix-flow add-item <run-id> quoin_context --item '<json>'`
to record exactly one item with `id: quoin-launch-context`, absolute `repo_root`,
absolute `config_root` (normally ~/.ix), and absolute contained `targets`.
Alternatively `quoin review --path <this-skill-directory> --target <repo-relative-path>
--id <run-id> --json` starts the same definition and initializes that context.
Both commands require the installed ix-flow CLI >=0.3.1 and Quoin CLI >=0.29.1
on PATH. The plugin supplies the definitions; no archived provider is used.
Use the same --config-root and --state-dir for every ix-flow command.
See [workflow instructions](references/workflow.md). Record the `request` interview with `review_set`,
`selected_analyses`, `assurance_profiles`, and `profile_disposition`. Register
one `review_doc` item per analysis, including `base`, with its `id`, `analysis`,
and repository-relative `path`. The Rust provider opens and validates every
required document before validation and again before acceptance. Names or old
validation claims alone cannot pass. `all` always includes the seven lenses above; the agent chooses the set (see Review scope and method selection).

The final transition requires explicit human acknowledgement; never automatically
acknowledge it. A failed enforced run cannot be claimed complete from direct
analyses. Direct review remains available when no applicable policy requires an
enforced spec-review operation. The gate verifies artifact validity, not reasoning
quality. Existing documents can be registered in a new owned run and revalidated;
old external-provider runs are not silently migrated or retrospectively accepted.

## Common Issues

-   Vague Criteria: "Fast", "User-friendly". -> Make measurable.
-   Missing Errors: Only happy path. -> Add error modes.
-   No Coverage: AC without TC. -> Add tests.
-   Inconsistent IDs: `US-1` instead of `US-001`. -> Fix formatting.

## Output contract

The base checklist's `SpecReview` carries `analysis: base`; each lens writes its
own document under its own value. Path, fetch, findings table and validation
follow [references/emit.md](references/emit.md).
