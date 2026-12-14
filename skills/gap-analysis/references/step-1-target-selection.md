# Target Selection

**Goal**: Resolve exactly what this run audits — one **repository**, its spec, its source
and test trees — and the `ix://` identity used in the output artifact.
Record whether the caller explicitly supplied a plan.

The target of gap-analysis is a repository, not a plan. A plan is an optional extra input.

## Process

### 1. Resolve the repository scope

1. **Repository root.** The repo under audit (`--scope <project_root>` for every `quire`
   invocation later). Default to the repository the session is working in unless the user
   names another.
2. **Spec root.** Single-repo: `spec/`. Multi-repo: `specs/<category>/<component>/spec/`.
3. **`org` / `component`.** Read from `spec/spec.md` frontmatter (`org`, `name`). These build
   the `ix://<org>/<component>/<id>` URIs used in the SpecReview `relationships:`. Read its `id` if present for the `references` edge; otherwise reference
   the repository URI itself. Never invent a missing spec-root id.
4. **Requirements.** Note the requirement files under `spec/functional/`,
   `spec/non-functional/`, `spec/usecase/`, `spec/stakeholder/` — the matrix and reverse-gap
   steps trace against their criterion ids. The Test Matrix is computed from them in the
   next step; there is no matrix file to locate.
5. **Source / test trees.** Identify where implementation and tests live (e.g. `src/` +
   `tests/`, or language-specific layout).

### 2. Determine the mode

**Planless is the default.** Do not glob `plan/`, do not present a plan menu, and do not ask
which plan to audit. The run is plan-assisted **only** when the caller explicitly names a
plan — `--plan Plan-001`, "gap-analyse Plan-002", or a plan established as the target earlier
in the session.

When a plan *is* supplied:

- Resolve its bundle path `plan/<Plan-id>-<slug>/` and confirm it exists. If the named plan
  does not exist, report it and stop — do not silently fall back to planless, and do not
  substitute a different bundle.
- Record the `<Plan-id>` for the SpecReview `reviews` edge and the plan-completeness step.
- **The bundle does not change anything resolved in section 1.** A plan never narrows the
  requirement set or the code surface; only the diff-or-full choice below does.

### 3. Diff or full audit

For a PR review, record the diff base and head (`git diff --name-status <base>...<head>`).
The run is a diff review: the criteria and the source surface the diff adds or changes are
the scope. With no diff, or when the caller asks for a full audit, the scope is the whole
repository.

### 4. Hand off

State explicitly, so later steps and the artifact agree:

- repository root, spec root, spec root id
- `ix://<org>/<component>` prefix
- where source and tests live
- **mode**: `planless` or `plan-assisted (<Plan-id>)`
- **scope**: `diff <base>...<head>` or `full audit`

## Notes

- If there is **no** plan bundle, that is the normal case. Proceed planless; the SpecReview
  will record `Plan completion: not assessed`. Never tell the user to run `spec-to-plan`
  first, and never author a retrospective plan to make the audit possible — that reverses
  the assurance order the skill exists to enforce.
- A hand-written `spec/matrix.md` or `spec/tests.md` is neither required nor read. Its
  absence is not a finding, and this skill never creates one.
