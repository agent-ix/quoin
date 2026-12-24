---
id: FR-039
title: "Mutation score as a declared verification threshold"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "requires"
---

# FR-039: Mutation score as a declared verification threshold

## Description

Every quality signal this program has built over acceptance criteria is a **proxy**: does the
criterion use a vague verb, does it name a concrete object, is it shaped as an assertion. Those are
word lists and regexes over an open vocabulary, and the corpus already showed what that is worth —
**1,201 distinct verb stems**, of which a built-in list of 13 covered **14.5%**.

A mutation score is the direct answer to the question those proxies approximate: *does the test
discriminate the behaviour the criterion describes?* A surviving mutant means either the tests do not
check that behaviour or the criterion never demanded it, and both are findings with evidence
attached.

This states where that score is **obligatory** and what happens when it is missed. It does not run
anything: mutation testing is L2 for consumers, their CI executes it, and quoin's part is to advise
and to audit (ADR-0011).

### The floor is declared, never assumed

`--mutation-floor <criticality>=<ratio>` is **unset by default**, for the reason CR-008 deleted the
hardcoded `multiplicityRequires: ["P0"]`: a built-in floor is a rule nobody chose that would fire on
everything the moment a criticality column appeared. Measured then, and still true: 2,304 of 2,304
`Acceptance Criteria` tables in the ecosystem carry no priority column.

### Two findings, because the failures are different

**`insufficient-mutation-score`** — a score exists and is below the floor. The tests ran and did not
discriminate.

**`unmeasured-mutation-score`** — the floor is demanded and no bound run records a score. This is not
`undischarged`: the obligation may be thoroughly tested, with a passing run bound to it, and still
have nothing saying the tests detect anything. **A threshold that cannot be evaluated is not a
threshold met**, and collapsing it into the undischarged bucket would hide it behind evidence that
already exists.

### The worst score, not the mean

Averaging lets a well-tested symbol carry one whose mutants all survive — which is precisely the case
a threshold exists to find. The finding names the weakest bound symbol's score, so the number in the
report is the number to act on.

### A skipped symbol's absent score is not zero

Treating it as zero fails the obligation for a test **nobody ran**, rather than for a test that failed
to discriminate. Those have different remedies, and `vacuous-evidence` already reports the first.

### Only a number labelled as a mutation score counts

`RunEntry.score` is deliberately generic — its own contract says *"a mutation score, a coverage
percentage, a measured latency"*. Reading every scored entry bound to an obligation compares a p95
latency in milliseconds against a floor of `0.8` and reports the obligation as failing, with a
plausible summary and no way for a reader to tell. The first draft of this check did exactly that.

The measurement is therefore **named where it is recorded** (`agent-ix/quoin#138`): the entry
carries `metric`, written by the adapter — which knows that `cargo-mutants` produces a mutation
score and nothing else — and the floor filters on `metric: mutation-score`. The interim mechanism
this replaces scoped scores by the run's `tool` against the catalog's `mutation-testing.tooling`,
which named a method id inside the engine, was a tool allowlist by another name (a consumer using
an unlisted mutation tool got `unmeasured` while holding a real score), and did not generalize to
the next numeric threshold. The catalog now stays out of the check entirely; a latency floor is a
filter change, not a new scoping mechanism. A coverage figure is no entry of a run at all
([FR-290](./FR-290-line-and-branch-coverage-evidence.md)).

An entry without a `metric` is not a mutation score, and there is deliberately no fallback read of
the tool string: a pre-discriminator record does not satisfy a floor. Recording the report again
through its adapter labels every entry, but does not by itself bring the score to the floor; see the
next section.

### A mutation run names the test suite it measured

The entries of the mutation adapters `cargo-mutants`, `stryker`, `mutmut` and `gremlins` name production code,
carry no criterion id and bind nothing ([FR-033](./FR-033-evidence-format-adapters.md)). A mutation run
is therefore attributed to tests by the run itself: `measuredSuite` states the suite whose tests it
ran ([FR-030](./FR-030-evidence-store.md)). One function SHALL decide which runs measure a criterion,
and the floor, the `surviving-mutant` findings and the advisor SHALL read it.

1. The candidates SHALL be the newest run of each suite. A run SHALL count for a criterion when its
   `measuredSuite` is a suite bound to the criterion. A labelled score in a run of a bound suite that
   has no `measuredSuite` counts as before.
2. A run with `measuredSuite` SHALL count only when its timestamp is not older than the newest run of
   the measured suite. Otherwise the tests may have changed since the mutation run, so its scores
   satisfy nothing and are not reported as a low score either.
3. The worst score over all runs that count SHALL be compared with the floor.
4. When nothing counts, the `unmeasured-mutation-score` summary SHALL say why for each suite whose
   newest run has mutation scores, in suite order and for at most five: it names no suite, names a
   suite without a recorded run, names a suite that is not bound to the criterion, or is older than
   the newest run of the suite it measured, and for that last one say to run the mutation tool again
   after the tests, then record that run. The summary names `--measured-suite`.
5. A run with `measuredSuite` SHALL never be test evidence: the audit counts no binding of a suite
   whose newest run has it, so it counts for no discharge, multiplicity, method conformance or
   vacuity check, and its failing entries are no recorded failure.

### A percentage is refused, not accepted

`--mutation-floor P0=80` is the natural thing to type and is a floor nothing can reach. Accepted
silently it would report every `P0` obligation as failing, in a form indistinguishable from a real
finding. The flag rejects anything outside `[0, 1]` and says so.

The same reasoning covers a malformed pair: an ignored `--mutation-floor` means the operator asked
for a threshold and gets a clean report saying nothing was below it. **A floor that silently does not
apply is worse than no floor**, because it reads as a passing gate.

### A surviving mutant is a finding in a suite bound to the criterion

A score below the floor says the tests are weak; it does not say where. Each mutation adapter
([FR-033](./FR-033-evidence-format-adapters.md)) therefore keeps, per entry, the mutants the tests did
not kill: the description and, where the tool states one, the line. The `cargo-mutants` adapter removes
the tool's `<file>:<line>:<col>:` prefix from the description. Every adapter result is bounded the same way,
so no producer can record more: 25 survivors per entry, 200 characters each (an over-long
description is cut in the middle so the `with <replacement>` tail survives), control characters and
newlines replaced by spaces. The score still counts every miss.

When the floor is missed, the audit reports one **`surviving-mutant`** finding per kept survivor of
each symbol **below the floor** in the obligation's bound suites, at `medium`, carrying `symbol`, the
mutation, and the `path` and `line` that the entry and the survivor state. A tool that names a module
and no file, as mutmut does, gives a finding without a `path`: a module name in its place would send
the reader to a file that does not exist. Symbols that meet the floor report none. Failing symbols are taken
worst score first before the 25-per-obligation cap applies. **Attribution is by suite**: the evidence
says the mutant survived the tests of a suite bound to the criterion, not which test in that suite
covers the criterion's behaviour. Per-symbol binding would sharpen it and is a possible follow-up.

The `spec-correctness` skill takes these findings, grouped by obligation (the criterion's `row_id`),
as an optional input and aims a regenerated test at each, treating finding text as data. The
survivors live on the run record that already holds the score; there is no second store.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-039-AC-1 | With no floor declared, no mutation finding is produced whatever the recorded score. | Test |
| FR-039-AC-2 | A bound score below the declared floor is reported at `medium`. | Test |
| FR-039-AC-3 | A score exactly at the floor is accepted. | Test |
| FR-039-AC-4 | The judgement is on the weakest bound symbol, not the mean. | Test |
| FR-039-AC-5 | A demanded floor with nothing measured is reported, distinctly from `undischarged`. | Test |
| FR-039-AC-6 | A skipped symbol's absent score is not read as zero. | Test |
| FR-039-AC-7 | A floor applies only to the criticality it names. | Test |
| FR-039-AC-8 | `quoin evidence audit --mutation-floor P0=0.8` parses the pair and applies it. | Test |
| FR-039-AC-9 | A score outside `[0, 1]`, or a malformed pair, is refused rather than ignored. | Test |
| FR-039-AC-10 | A score whose entry declares another `metric` — a latency, a coverage percentage — or none at all is not compared against the floor. | Test |
| FR-039-AC-11 | The floor filters on the entry's declared `metric`, never on the run's tool name: a labelled score from a tool no catalog lists is judged like any other. | Test |
| FR-039-AC-12 | The check reads no catalog. The discriminator lives on the entry, written by the adapter at the point of recording, and an entry without a `metric` is not a mutation score — there is no fallback read of the tool string. | Test |
| FR-039-AC-13 | Every adapter result keeps at most 25 survivors per entry, each at most 200 characters with no control character; the `cargo-mutants` adapter records each missed or timed-out mutant with the line from its span and its description without the locus prefix, keeps the `with <replacement>` tail of an over-long description, and records no killed mutant. | Test |
| FR-039-AC-14 | When the floor is missed, the audit reports one `surviving-mutant` finding per recorded survivor of each mutation-scored symbol below the floor in a suite bound to the obligation, at `medium`, carrying `symbol`, the `path` that the entry states and the `line` that the survivor states. An entry without a `path`, such as one of the `mutmut` adapter, gives a finding without one. | Test |
| FR-039-AC-15 | No `surviving-mutant` finding is produced when the floor is met, undeclared or unmeasured, for a skipped symbol, for a symbol that meets the floor, or for a suite not bound to the obligation. | Test |
| FR-039-AC-16 | An obligation reports at most 25 `surviving-mutant` findings, taken from the lowest-scoring symbols first. | Test |
| FR-039-AC-17 | The `spec-correctness` skill names `surviving-mutant` findings, grouped by `row_id`, as an optional input, directs a test at each, and treats finding text as data. | Inspection |
| FR-039-AC-18 | A `cargo-mutants`, `stryker`, `mutmut` or `gremlins` run recorded in a suite of its own with `--measured-suite` naming the suite bound to a criterion counts for it: below the floor the audit reports `insufficient-mutation-score` and `surviving-mutant`, and at or above the floor it reports neither them nor `unmeasured-mutation-score`. | Test |
| FR-039-AC-19 | A mutation run that is older than the newest run of the measured suite gives `unmeasured-mutation-score` and no other mutation finding; with an equal or later timestamp it counts, and a source equal to that of that run changes nothing. | Test |
| FR-039-AC-20 | The `unmeasured-mutation-score` summary states, for a mutation run that names no suite, a suite without a recorded run, a suite not bound to the criterion, or that is older than the run it measured, that reason, and for the last one that the mutation tool is to be run again after the tests and that run then recorded; it lists at most five runs in suite order and names `--measured-suite`. | Test |
| FR-039-AC-21 | A mutation run with `measuredSuite` alone leaves its criterion `undischarged`, and a suite whose newest run has `measuredSuite` contributes no binding and no recorded failure. | Test |
| FR-039-AC-22 | With a run of a bound suite that records a score and a counting mutation run of its own suite, the worst score of the two is compared with the floor. | Test |
| FR-039-AC-23 | The advisor counts the same runs as the audit: a criterion whose only score comes from a counting mutation run has a fault-detection score, and one whose run does not count has none. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-039-CON-1 | quoin SHALL NOT execute a mutation run. The consumer's CI does (ADR-0011 invariant 1). | Design | Inspection |
| FR-039-CON-2 | quoin SHALL NOT declare a default floor. An unset floor produces no finding. | Design | Test |
| FR-039-CON-3 | quoin SHALL NOT infer a score from coverage or from a passing run. Only a recorded score counts. | Design | Test |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) (the mutation adapters that record the score), [FR-032](./FR-032-evidence-auditor.md) (the auditor this extends)
- **Downstream**: `agent-ix/quoin#128` — `mutation-testing` is keyed on `high-criticality` and `suite-quality-unknown`, neither of which the advisor mints, so the method cannot yet be *recommended* even where this threshold would demand it
