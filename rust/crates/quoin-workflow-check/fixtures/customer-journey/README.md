# Regulated customer journey acceptance suite

The [integration contract](../../../../../spec/integration/IT-004-customer-journey-acceptance.md)
defines the initial cases. `quoin-workflow-check customer-journey` runs the suite
on the four products that a stack file states: Quire, Quoin, Dossier and
Engineering Assurance. The suite pins no version of its own.

The run on current main of all four products is the one that counts. A run on their
latest releases is a second run beside it. The suite supports Linux, and Quoin from
release 0.47.0 on, because it calls Dossier as a program of its own.

## Stack file

```json
{
  "schema": "quoin.customer-journey-stack/v1",
  "basis": "current-main",
  "quire": {
    "executable": "/absolute/tools/bin/quire",
    "version": "quire <version> (engine <version>)",
    "commit": "<full commit id>"
  },
  "quoin": { "executable": "...", "version": "...", "commit": "..." },
  "dossier": { "executable": "...", "version": "...", "commit": "..." },
  "engineering_assurance": { "executable": "...", "version": "...", "commit": "..." }
}
```

- `basis` is `current-main` or `released`.
- `version` is the exact line that the program prints for `--version`. The suite
  probes it, and blocks the case when it differs.
- `commit` is the commit that the program was built from. When the version names a
  commit too, as in `0.53.0-26-g764546293`, both must agree.

Quire and Engineering Assurance print no commit. The suite also cannot know what is
current on main. Whoever writes the stack file is responsible for both, and the
report marks a version that does not name its commit with
`"version_names_commit": false`.

## Local replay and CI entry point

The caller must have a Node runtime on `PATH` when using the npm launchers. Supply a
new absolute output directory with an existing parent. From the Quoin checkout root
on a shared build host:

```sh
ix-build run --units 4 --memory 12GB -- make acceptance-suite \
  ACCEPTANCE_STACK=/absolute/stack.json \
  ACCEPTANCE_OUT=/absolute/evidence/replay
```

On CI, use the same `make acceptance-suite` target with the checked-out
checker, a stack file and a fresh output directory. The target
runs the suite twice, retains the two fresh results under `first/` and
`second/`, and compares every retained JSON report semantically. It returns
nonzero for unexpected failures, blocked cases, incomplete cleanup or unequal
reports. Both runs are attempted even if one is blocked. Publish the entire
output directory as the job evidence even on failure.

The reports carry the basis, version and commit of every product, the fixture
revision, input SHA-256 identities, expected results and observed facts. They never
carry the path of a program. For a prerequisite failure, point one executable of the
stack file at a missing path and use a fresh output directory. A version probe that does not complete within five
seconds is terminated and the case is blocked. The target retains blocked
cases and exits nonzero.

The checker also includes a focused test that performs both fresh runs and asserts
the retained positive and negative results, redaction and reproducibility. Set the
environment variable `ACCEPTANCE_STACK` to the stack file and select
`customer_journey::tests::customer_journeys_reproduce_on_two_fresh_runs`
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
fixture revision and the stated stack. Attach the retained redacted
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
adding the exercise.

## Onboarding handoff rehearsal

`REG11-ONBOARDING-01` adds IT-005 to both fresh runs. It checks the proposed
handoff and the seven-day synthetic approval timeline with the Quire trace query. Read its [client role card](onboarding-v1/REHEARSAL.md) to
conduct and record the independent rehearsal separately from the automated
regression. The actual client acceptance status remains unclaimed.

The synthetic Rust source is stored as `.rs.txt` assets and materialized as
`src/check.rs` in each isolated fixture. The test
`product_trace_discovery_excludes_synthetic_source_assets` runs the stated
Quoin matrix and Quire coverage over the product repository, using the
installed product trace modules. It asserts that the authentic CLI test
binder for FR-001-AC-1 is present and that neither synthetic source asset is
a product binder. Select it with the same `ACCEPTANCE_STACK` and
`--include-ignored`.

## First value and closeout

Two cases add [IT-007](../../../../../spec/integration/IT-007-first-value-and-closeout.md).
Their fixture `pilot-v1` uses the account and the repositories of the onboarding
rehearsal. Every person, date and decision in it is made up.

`REG11-FIRST-VALUE-01` tries to record first value. It is refused for:

| Attempt | Reason |
| --- | --- |
| The products are installed | `installation_only` |
| A report on our own sample | `own_sample` |
| A report that no client reviewed | `no_client_review` |
| A review that lacks a name, a date or the criterion, or is about another criterion, trace output, report or source file, or rejects them | One reason each, see IT-007 |
| The review of the earlier content, after the body of the test changed | `other_report` |

It is recorded only from a review with a name, a date and the criterion, of exactly
the trace output and the report that Quire and Dossier wrote in this case. The review
names the SHA-256 of both and of the traced source file: the report names no test, so
the report on our own sample can be the same file, and a Quire release need not put
the content of a test into its trace output.

`REG11-CLOSEOUT-01` makes the decisions of Day 7 and Day 30 (accepted, rejected,
blocked, extended, closed), hands over to the support owner, and cancels before first
value and after an accepted pilot. It refuses to close an evaluation while access,
retention or an open item is unresolved, or while the stand-in copy still exists.

## Sessions with people

The automated cases show the rules. They do not show that a person can work with
them. Each sheet holds everything that its session needs:

| Session | Who | Results go to |
| --- | --- | --- |
| [Decide as the client, from the handoff alone](onboarding-v1/SESSION.md) | One person who did not build it | PLAT-2856 |
| [Repeat the pilot, decide, hand over and close](pilot-v1/SESSION.md) | A second operator, a quality reviewer, a support owner and a stop authority | PLAT-2464 |

Where no person is available, an independent agent that did not build the suite
stands in, works from the sheet alone, and the record says that it was an agent. An
agent's decision is not a client acceptance.
