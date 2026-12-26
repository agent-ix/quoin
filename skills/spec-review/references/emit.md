# SpecReview emit contract

Every analysis in the spec-review family writes its result as one `SpecReview`
document per analysis, so that each lens can run in parallel and each document can
be validated and registered on its own. This page is the one statement of that
contract; the lens skills point here instead of repeating it.

The order matters: fetch the contract, author against it, then validate what you wrote.

## 1. Fetch the contract

From the repository under review, run once per review:

```bash
quoin write <repo> --types SpecReview --json
```

It returns an authoring pack, not rendered Markdown. Read the returned
`templatePath` and `schemaPath` and author against them; the installed schema, not
this page, decides which `analysis` values are allowed. The pack's `validation`
block names the default `spec/**/*.md` glob; do not use that glob to validate a
review (see step 3).

## 2. Author the document

- **Path:** `reviews/YYYY-MM-DD-<slug>-<analysis>.md` at the repository root, never
  `spec/reviews/`. A repository that sets a different review root wins.
- **Frontmatter:** `type: SpecReview`, an `id` matching `^[A-Z]{2,4}-[0-9]+$`
  (for example `SR-001`), a `title`, `analysis` set to the lens's value below,
  `scope` naming the requirement ids or paths actually covered, and `review_set`.
- **`## Summary`:** what was examined and what was found. Under `spec-review`, the
  `### Review selection` block goes directly under this heading.
- **`## Findings`:** a table with the headers `| ID | Severity | Summary | Refs |`
  in that order (an optional final `Escape Cause` column follows the schema's enum),
  ids `FND-NNN`, Severity one of `low`, `medium`, `high`, and at least one row. An
  analysis that found nothing records `FND-001 | low | No issues found | -`.

| Skill | `analysis` value |
| --- | --- |
| `spec-review` (base checklist) | `base` |
| `spec-failure-domain-analysis` | `failure-domain` |
| `spec-integrity-analysis` | `integrity` |
| `spec-dependency-analysis` | `dependency` |
| `spec-evidence-analysis` | `evidence` |
| `spec-risk-complexity-analysis` | `risk-complexity` |
| `spec-scope-boundary-analysis` | `scope-boundary` |
| `spec-ears-analysis` | `ears-conformance` |
| `spec-criterion-strength-analysis` | `criterion-strength` |
| `gap-analysis` | `gap-analysis` |
| `spec-security-analysis` (its gap review) | `base` |

`spec-object-review` does not emit through this contract; it writes its own
review report.

If the value a lens names above is missing from the installed schema, that lens is
unavailable: report it and do not emit a document that would fail validation.

## 3. Validate the file you wrote

```bash
quire validate --scope <repo> "reviews/<this-review>.md"
```

Validate the review file itself; a `spec/**/*.md` glob never reaches `reviews/` and
passes without checking it. Fix every error (frontmatter pattern, `analysis` value,
findings headers, ids or severity) before reporting the path.

Pass `--scope` explicitly as the repository root. A relative glob resolves under
`--scope` only in scoped mode (no `--module`); with `--module` it resolves against
the process working directory, and an omitted `--scope` defaults to `.`, so a run
started from a parent directory validates the wrong tree and exits 0 for whatever it
matched.
