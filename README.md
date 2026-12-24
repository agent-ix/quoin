<p align="center">
  <img src="logo.png" alt="Quoin" width="100%" />
</p>

# Quoin

Quoin is a command-line tool and agent plugin for authoring and verifying
software specifications. It uses Quire modules to define the Markdown
vocabulary for requirements, acceptance criteria, and their relationships.

Use Quoin to author specifications, validate them with Quire, and inspect
which criteria have verification evidence. The agent plugin adds workflows for
specification review, planning, and checking implementation against requirements.

## Install

Install the native Quoin and workflow CLIs:

```sh
npm install -g @agent-ix/quoin @agent-ix/ix-flow
```

For native release archives, supported platforms, and source builds, see the
[native release guide](docs/native-release.md). The
[setup guide](setup.md) covers agent plugin installation and configuration.

For OpenCode, run `gh skill install agent-ix/quoin --all --scope user --agent opencode`.
For GitHub Copilot, install `quoin@quoin` with `copilot plugin install`.

## First evidence

This takes one acceptance criterion from no evidence to healthy evidence. You
need Git and Node.js 22.18 or later, on Linux (glibc 2.35 or later) or macOS. Run
the commands in an empty folder, after the install command above.

Install the default modules. They say what a requirement, a criterion and a test
tag are. The first run downloads them from GitHub.

```sh
quoin module ensure-defaults
```

Write one requirement with one criterion:

```sh
mkdir -p spec/evidence tests

cat > spec/FR-001.md <<'DOC'
---
id: FR-001
type: FR
title: Stop the machine
---

## Description

The controller shall stop the machine on a stop request.

## Acceptance Criteria

| ID          | Criteria                               | Verification |
|-------------|----------------------------------------|--------------|
| FR-001-AC-1 | A stop request leaves the machine off. | Test         |
DOC
```

Declare the suite that will supply the evidence:

```sh
cat > spec/evidence/suites.md <<'DOC'
---
id: SR-001
type: SuiteRegistry
title: Suite registry
---

## Suites

| ID        | Name       | Command       | Tool | Evidence Kind |
|-----------|------------|---------------|------|---------------|
| SUITE-001 | Unit tests | `node --test` | node | Unit          |
DOC
```

Write a test and tag it with the criterion id. The `trace` call is the tag:

```sh
cat > tests/stop.test.ts <<'DOC'
import assert from "node:assert";
import { test } from "node:test";

function trace(..._ids: string[]): void {}

test("a stop request leaves the machine off", () => {
  trace("FR-001-AC-1");
  const machine = { on: true };
  machine.on = false;
  assert.equal(machine.on, false);
});
DOC
```

Run the test, record its result, and inspect its source for mocks:

```sh
node --test --test-reporter=junit --test-reporter-destination=results.xml tests/stop.test.ts

quoin evidence record --repo . --suite SUITE-001 \
  --tool "node $(node -p process.versions.node)" \
  --adapter junit --results results.xml

quoin evidence inspect-mocks --repo . --suite SUITE-001
```

Ask whether the evidence holds:

```sh
quoin matrix --repo .
quoin evidence audit --repo . --strict
```

The matrix shows `FR-001-AC-1` as `bound` by `SUITE-001`, and the audit prints
`1 obligation(s) with healthy evidence; nothing to report`. With `--strict` the
audit exits nonzero while a criterion lacks evidence.

## Usage

1. Use the `specify` skill to author requirements and acceptance criteria
   with the installed catalog. Use `spec-review` to check the specification
   and `spec-to-plan` to turn it into an implementation plan.
2. Tag tests with the acceptance criteria they exercise. Quoin reads tests
   written in Rust, Python, TypeScript, C, C++, C#, Java, Go and shell. Record their outcomes
   in the evidence store. The [suite registry](spec/evidence/suites.md)
   describes how Quoin records its own Rust suite.

   In Java the tags are the annotations `Trace` and `Implements`. The
   `io.github.agentix.trace` library defines them, with an annotation processor
   that fails the build on a mark with no id or a malformed id. That library is
   not published. A project can define the two
   annotations itself, each in its own file of its own package, without that
   build check:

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

   Then mark the code and the tests:

   ```java
   @Implements("FR-001-AC-1")
   public void stop() { }

   @Test
   @Trace("FR-001-AC-1")
   void stops() { }
   ```
3. Inspect the test matrix and audit its evidence in the repository you
   are verifying.

```sh
quoin catalog show FR
quoin matrix --repo .
quoin evidence audit --repo .
```

Use `spec-matrix` to locate criteria without trace-linked tests and
`gap-analysis` to compare the specification, test evidence, and implementation.
The `spec-security-analysis` skill authors typed control and scope-exclusion
records.

## Retain verification evidence

- [Record a release test result](docs/how-to-capture-release-evidence.md).
- [Inspect tests for mocks](docs/how-to-inspect-tests-for-mocks.md).
- [Retain advisory, license, and SBOM evidence](docs/how-to-record-dependency-scans.md).
- [Monitor a running system against an fsl rule](docs/how-to-monitor-access-logging.md).
- [Record mutation runs so they reach the mutation floor](docs/how-to-record-mutation-runs.md).
- [Record line and branch coverage](docs/how-to-record-coverage.md).
- [Monitor writes to data sinks against the model](docs/how-to-monitor-writes-to-data-sinks.md).
- [Retain experiment and operational evidence](docs/assurance-workflows.md).
- [Record signed Lean proof checks](docs/how-to-record-lean-proofs.md).
- [Run Quoin's offline self-tests](docs/how-to-run-quoin-self-tests.md).
- [Get a tool evidence kit](docs/how-to-get-a-tool-evidence-kit.md).

`quoin import reqif` imports bounded ReqIF requirements as source-owned
records for specification and matrix work. See the
[ReqIF import contract](spec/functional/FR-254-import-reqif-requirements.md).

Dossier v0.1.0 provides compliance and document generation commands previously
included in Quoin. See the [v0.47.0 migration note](docs/release-notes/v0.47.0.md)
for access, command mappings, and rollback.

## Development

```sh
make rust-build
make rust-test
make rust-lint
```

See the [Quoin specification](spec/spec.md) and
[semantic-module architecture](docs/semantic-module-architecture/index.md).

[Community help on Discord](https://discord.gg/k8DVhuYBR2)
