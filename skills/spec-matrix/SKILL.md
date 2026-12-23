---
name: spec-matrix
description: Read the computed Test Matrix (`quire matrix` / `quoin matrix`) and close its gaps by adding criterion-id trace tags to the tests that assert each untagged criterion. Never hand-writes a matrix.
---

# Close Test Matrix Gaps

If this plugin is not initialized or an Agent IX command fails, read [the quoin setup guide](https://github.com/agent-ix/quoin/blob/main/setup.md) for its prerequisites and local diagnosis.

The Test Matrix is **computed**, never written. `quire matrix` derives it on every run from
the spec's acceptance criteria and the trace tags in the source tree; `quoin matrix` adds
whether a passing run backs each criterion. This skill reads that matrix and makes the one
change that moves it: a trace tag on a test.

Do not create or edit `spec/matrix.md`, `spec/tests.md` or `spec/test-cases/`, and do not
mint `TC-` ids. A test binds to a criterion by that criterion's own id.

## 1. Read the matrix

```bash
quire matrix --scope . --format json
```

`--scope` is the repository root: spec documents are read from `<scope>/spec` and trace tags
from the rest of the tree.

For run evidence as well, use `quoin matrix --repo . --json`. If `quoin matrix --repo . --json` fails, use
`quire matrix --scope . --format json` above and read the static status alone.

Each criterion carries one static status:

| Status | Meaning | Action |
| --- | --- | --- |
| `tagged` | At least one test that is not ignored carries the id. | None. |
| `untagged` | No test carries the id. | Find or write the test (step 2). |
| `tagged-by-ignored-test` | Every test carrying the id is ignored or skipped. | Un-ignore it, or write a test that runs. |
| `method-without-symbol` | The criterion's method is one the module declares mints no source symbol (`Inspection`, `Analysis`, `Manual`, `Eval`). | None — no tag is expected. |

## 2. Tag the test that asserts the criterion

For each `untagged` criterion, read its statement and find the test that actually asserts it.
Tag that test with the criterion id. The canonical markers are the ones the module
manifest declares:

```rust
use ix_trace_rs::trace; // the attribute is a macro; the crate must be a dev-dependency

#[trace("FR-012-AC-3")]
#[test]
fn rejects_an_unpinned_import() { … }
```

```python
@pytest.mark.trace("FR-012-AC-3")
def test_rejects_an_unpinned_import(): ...
```

The pytest marker is registered by the `ix_trace_py` plugin (or a `markers = trace(*ids)` pytest config
entry); the TypeScript form is `trace("FR-012-AC-3")` from `@agent-ix/ix-trace-ts/vitest`, called
inside the `it(...)` callback (vitest only).

```c
// trace: FR-012-AC-3
void test_rejects_an_unpinned_import(void) { … }
```

In C and C++ the tag is a whole comment directly above the test. Ids in one comment are separated by
commas, without quotes. The form binds only when the installed `spec-artifacts-process` declares it, which v0.45.0 does not.
Quoin reads these as tests: a function that `RUN_TEST` registers in `main` of the same file (Unity), and the
`TEST` macros of GoogleTest and CppUTest in a file that itself includes the framework's header, outside
any `#if`. Anything else that looks like such a macro test gives an `uncounted-test` warning on stderr.

- A `Trace: FR-012-AC-3` comment line (`/// Trace:` in Rust) no longer binds (quire engine
  0.55): ids bind only from the marker attribute, and `quire coverage` reports a comment id as
  `trace-id-outside-marker` naming the replacement form. A production item that implements a
  requirement carries `#[implements("FR-012")]`; a test, bench or fuzz target carries `#[trace(...)]`.
- Tag the **criterion** (`FR-012-AC-3`), not the requirement. A criterion tag alone binds the test
  (`#[trace("FR-012-AC-3")]`). Only a repository that still keeps a `TestMatrix` document (a
  hand-kept table of `TC-` rows) constrains every criterion to its rows: the tag is then reported
  `criterion-tagged-outside-row` until the test also carries the row's TC id. Do not add such a
  document; delete it and tag by criterion id.
- Several ids on one marker are separate quoted arguments: `#[trace("FR-012-AC-3", "FR-012-AC-4")]`.
- Only tag a test that would fail if the criterion were broken. A tag on a test that does not
  assert the criterion is coverage inflation, and `gap-analysis` reports it as such.
- If no test asserts the criterion, write one. If the criterion cannot fail, fix the
  criterion (`spec-criterion-strength-analysis`) rather than tagging something.

### Mark the code of a requirement

A mark on production code names the criterion that the code implements. It is no evidence and
changes no status. `quoin matrix` lists the marked code under the requirement, as `Code:` in the
text and as `implements` in the JSON. In Rust the mark is `#[implements("FR-012-AC-3")]`. In C and
C++ it is the test comment with the word `implements`:

```c
// implements: FR-012-AC-3
int pump_stop(void) { … }
```

```cpp
class Pump {
 public:
  // implements: FR-012-AC-3
  void stop() { … }
  void start();
};

// implements: FR-012-AC-4, FR-012-AC-5
void Pump::start() { … }
```

- The default `spec-artifacts-process` declares the C and C++ form; its v0.45.0 does not.
- Put the mark directly above the definition. A mark above a declaration without a body, such as
  `void start();` or a prototype in a header, names no code.
- The comment holds the mark and nothing else, and the word is lowercase. An ordinary comment that
  mentions the id does not count.
- After marking, run `quoin matrix --repo .` and check that the file is listed. A comment that is
  not in this form gives no warning.
- A definition without a name, such as `typedef struct { int on; } pump_t;`, cannot be marked.
  Give the struct, union or enum a name: `typedef struct pump { int on; } pump_t;`.
- A `//` line that holds a mark and nothing else counts even between `//` lines of prose, so do
  not start a line of prose with `implements:`.

## 3. Re-run and confirm

```bash
quire matrix --scope . --format tsv
```

The criteria you tagged read `tagged`. A tag that names an id no criterion declares binds to
nothing; `quire coverage --scope . --json` lists it under `untracked_symbols`. Fix the id.

## Criteria worth tagging

A criterion is only mappable when it states one obligation. Before tagging, run the EARS
grammar check and fix `non-singular` or `unclassifiable` statements first — a test cannot
cleanly assert two `shall` clauses at once:

```bash
quire validate --scope . "spec/**/*.md" --summary
```
