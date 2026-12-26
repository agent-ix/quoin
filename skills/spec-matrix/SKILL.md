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
| `tagged` | At least one test that is neither ignored nor gated carries the id. | None. |
| `gated` | Only tests that run under some condition carry the id (ignored ones aside). Each such binder has `gated: true`. The criterion is backed. | None. |
| `untagged` | No test carries the id. | Find or write the test (step 2). |
| `tagged-by-ignored-test` | Every test carrying the id is ignored or skipped. | Un-ignore it, or write a test that runs. |
| `method-without-symbol` | The criterion's method is one the module declares mints no source symbol (`Inspection`, `Analysis`, `Manual`, `Eval`). | None — no tag is expected. |
| `inspection-record` | No test carries the id. A `Pass` row of an `Inspections` document names it and no `Fail` row does. | None for the inspection; it is not test coverage. |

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
IX_TRACE("FR-012-AC-3");
void test_rejects_an_unpinned_import(void) { … }
```

In C and C++ the tag is a macro mark directly above the test, with its semicolon. Each id is its own
quoted string. The module reads the marks and does not define the macros: your project's C or C++ trace header does. A comment is no tag. The form binds only when the installed `spec-artifacts-process` declares it, which v0.45.0 does not.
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
C++ it is the macro mark `IX_IMPLEMENTS`:

```c
IX_IMPLEMENTS("FR-012-AC-3");
int pump_stop(void) { … }
```

```cpp
class Pump {
 public:
  IX_IMPLEMENTS("FR-012-AC-3");
  void stop() { … }
  void start();
};

IX_IMPLEMENTS("FR-012-AC-4", "FR-012-AC-5");
void Pump::start() { … }
```

In C# the marks are attributes. A test method takes `Trace`, other code takes `Implements`:

```csharp
[Implements("FR-012-AC-3")]
public void Stop() { }

[Fact, Trace("FR-012-AC-3")]
public void Stops() { }
```

In Java the marks are annotations of the `io.github.agentix.trace` library. A test method takes
`Trace`, a type, constructor or method takes `Implements`. Several ids are an array:

```java
@Implements("FR-012-AC-3")
public void stop() { }

@Test
@Trace({"FR-012-AC-3", "FR-012-AC-4"})
void stops() { }
```

The library has an annotation processor that fails the build on a mark with no id or a malformed
id. The library is not published. A project can define the two
annotations itself, each in its own file of its own package, without that build check:

```java
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

@Retention(RetentionPolicy.SOURCE)
public @interface Trace {
    String[] value();
}
```

```java
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

@Retention(RetentionPolicy.SOURCE)
public @interface Implements {
    String[] value();
}
```

Without the check, the build accepts a mark whose id is empty or malformed, and such a mark counts
for nothing.

In Go a test calls `ixtrace.Verifies`, and other code takes a directive comment:

```go
//ix:implements FR-012-AC-3
func Stop() {}

func TestStops(t *testing.T) {
	ixtrace.Verifies(t, "FR-012-AC-3")
}
```

- Write each id of `ixtrace.Verifies` as a string literal. A constant or a variable binds nothing,
  and `quoin matrix` shows only `untagged`. The `marker-id-not-literal` warning comes from
  `quire coverage --scope .`, of a Quire that reads Go. An import under another name is not read.
- The `//ix:implements` line has no space after `//` and sits directly above the function or type.
- The default `spec-artifacts-process` declares the C, C++, C#, Java and Go forms; its v0.45.0
  does not.
- Put the mark directly above the definition. In C and C++, a mark above a declaration without a
  body, such as `void start();` or a prototype in a header, names no code.
- The mark takes plain string literals. In C and C++ it ends in a semicolon. A comment that
  mentions the id does not count.
- After marking, run `quoin matrix --repo .` and check that the file is listed. A comment that
  holds a mark gives no warning.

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
