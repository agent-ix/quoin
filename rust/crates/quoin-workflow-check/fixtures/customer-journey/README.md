# Regulated customer journey acceptance suite

The [integration contract](../../../../../spec/integration/IT-004-customer-journey-acceptance.md)
defines the initial cases. `quoin-workflow-check customer-journey` executes the
suite against installed release executables. The release pair for fixture
revision 1 is:

| Tool | Release source | Exact version probe |
| --- | --- | --- |
| Quire | npmjs `@agent-ix/quire-cli@0.57.0` | `quire 0.57.0 (engine 0.69.0)` |
| Quoin | npmjs `@agent-ix/quoin@0.43.0` | `0.43.0` |
| Dossier | `quoin dossier` from the same Quoin distribution | `0.43.0` |
| Engineering Assurance | `agent-ix/engineering-assurance` release `v0.17.2`, asset `engineering-assurance` | `engineering-assurance 0.17.2` |

This reference stack supports Linux. Install the exact releases into an
isolated tool directory using the published packages or release asset. Dossier
is bundled with this Quoin release. Future Dossier releases may need a separate
executable and pin in the suite. No source build of any tested product is
needed. The checker itself is built from this repository.

## Local replay and CI entry point

Supply absolute paths for the three executables. The caller must have a Node
runtime on `PATH` when using the npm launchers. Supply a new absolute output
directory with an existing parent. From the Quoin checkout root on a shared
build host:

```sh
ix-build run --units 4 --memory 12GB -- make acceptance-suite \
  ACCEPTANCE_QUIRE=/absolute/tools/bin/quire \
  ACCEPTANCE_QUOIN=/absolute/tools/bin/quoin \
  ACCEPTANCE_EA=/absolute/tools/bin/engineering-assurance \
  ACCEPTANCE_OUT=/absolute/evidence/replay
```

On CI, use the same `make acceptance-suite` target with the checked-out
checker, pinned release executables and a fresh output directory. The target
runs the suite twice, retains the two fresh results under `first/` and
`second/`, and compares every retained JSON report semantically. It returns
nonzero for unexpected failures, blocked cases, incomplete cleanup or unequal
reports. Both runs are attempted even if one is blocked. Publish the entire
output directory as the job evidence even on failure.

The reports carry the pinned release and fixture revision, input SHA-256
identities, expected results and observed facts. For a prerequisite failure,
point one of the three executable arguments at a missing path and use a
fresh output directory. A version probe that does not complete within five
seconds is terminated and the case is blocked. The target retains blocked
cases and exits nonzero.

The checker also includes a focused test of the published pair that performs
both fresh runs and asserts the retained positive and negative results,
redaction and reproducibility. Set the same three executable environment
variables and select `customer_journey::tests::published_reference_journey_reproduces_on_two_fresh_runs`
with `cargo test -p quoin-workflow-check -- --ignored`. Use ix-build on a shared
host.

## Retained evidence

`report.json` at the replay root is the overall result, including both run
pointers and the semantic comparison outcome. Each run has its own
`report.json`, and each case identifies a sibling JSON file with its
observations. Command observations retain safe arguments and exit codes.
Assertions retain allowlisted semantic facts, with explicit gaps and failure
reasons; raw tool stdout, stderr, generated documents, private identifier
strings and temporary paths are not published. The synthetic fixture deliberately
contains an identifier that reaches Quire and Dossier output before the
projection excludes it. The independent Engineering Assurance subject digest
is compared against the exact generated dossier bytes before cleanup.

Each case uses a new temporary directory for its repository, home and
configuration, and reports whether cleanup succeeded. Output directories are
never reused. The sample run's fixed observation instant describes the fixture,
not the date when the tools were executed. This suite result is automated
regression evidence. Independent rehearsal requires a separate reviewer and
separate record. Actual client acceptance requires a real client decision
and must not be inferred from either synthetic activity.

When reporting an unexpected failure in Linear, use the case's failure
`source_project` and `source_repository`, case ID, step, safe command arguments,
fixture revision and pinned release identities. Attach the retained redacted
case evidence. The replay command and committed synthetic fixtures are the
reproducer. The suite's negative control deliberately removes an otherwise
recorded file and exercises the same retained-record assertion. Its failed
assertion is expected; all other failures are unexpected. Every matching
outcome must also disclose its exact declared gap set. A blocked case is
never a passing check.

## Add a journey

Add versioned synthetic fixtures in a dedicated directory, add the case's
stable ID and success or negative-control expectation to the `CaseSpec`
registry in `src/customer_journey.rs`, and implement its exercise in a module
beside `sample.rs`. Declare its tool prerequisites, expected gaps and private
fixture markers. Use the existing case context for tool invocations and
allowlisted evidence observations. Write the integration contract before
adding the exercise. Update the pinned stack only when an explicitly selected
new release pair is under test.

## Onboarding handoff rehearsal

`REG11-ONBOARDING-01` adds IT-005 to both fresh runs. It checks the proposed
handoff and the seven-day synthetic approval timeline with the pinned Quire
trace query. Read its [client role card](onboarding-v1/REHEARSAL.md) to
conduct and record the independent rehearsal separately from the automated
regression. The actual client acceptance status remains unclaimed.

The synthetic Rust source is stored as `.rs.txt` assets and materialized as
`src/check.rs` in each isolated fixture. The test
`product_trace_discovery_excludes_synthetic_source_assets` runs the pinned
Quoin matrix and Quire coverage over the product repository, using the
installed product trace modules. It asserts that the authentic CLI test
binder for FR-001-AC-1 is present and that neither synthetic source asset is
a product binder. Select it with the same pinned executable environment
variables and `--include-ignored`.
