---
id: FR-036
title: "Architecture conformance as a declared verification method"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-034"
    type: "extends"
  - target: "ix://agent-ix/quoin/NFR-007"
    type: "references"
---

# FR-036: Architecture conformance as a declared verification method

## Description

Specs and ADRs declare boundaries — *"the engine does not depend on the CLI"*, *"no network deps in
core"*, *"quoin transcribes, the consumer's CI executes"* — and prose rots silently. Nothing fails
when the boundary is crossed, so the document keeps asserting something that stopped being true.

Architecture conformance is the method that makes such a statement mechanical. The catalog already
carries the entry (`spec-artifacts-process`, `verification_catalog.architecture-conformance`,
`evidence_kind: Static`). This makes it **reachable, recordable, and applied to quoin itself**.

Three parts, each fixing a different break in the same chain:

1. the advisor can **recommend** the method, because both characteristics its rule is keyed on now exist;
2. an audit run's output is **evidence**, via an adapter in the FR-033 family;
3. quoin's own boundaries are **checked**, so the method has a worked example in this repository.

### The advisor could not recommend it

The catalog keys `architecture-conformance` on `[layering, module-boundary]`. `characteristicsOf`
minted `layering` and nothing minted `module-boundary`, so half the rule was inert.

The two are not synonyms and are not merged. **`layering` is directional** — who may depend on whom.
**`module-boundary` is about the surface** — what is exported, what is internal, what may cross. The
phrase `module boundary` moved out of `layering`'s pattern rather than appearing in both: one phrase
matching two characteristics is how two names stop meaning different things.

This is one instance of a larger gap. A census of the shipped catalog found **41 of its 60 declared
characteristics are minted by nothing**, leaving **7 methods** — `integration-testing` and
`mutation-testing` among them — unreachable outright. That is `agent-ix/quoin#128`, deliberately
**not** fixed here: several of the 41 are not lexical facts at all and need a fact source rather than
a regex, and widening `characteristicsOf` to lower a count is precisely the move this project
forbids.

### The criterion is in the failure line, which no other adapter can assume

FR-034 justified finding-shaped evidence by the join between a scanner's rule id and an obligation.
For SARIF that join is a mapping someone maintains. For an audit script it is **stated by the tool**:

```
check_no_schemars: FAIL — 'schemars' present in Cargo.lock (FR-003-AC-4).
```

The criterion the violation bears on is in the text. Nothing has to be kept in agreement with
anything, which is why this format is worth reading rather than replacing.

### A clean run is a result, not an absence

Seven checks reporting `OK` is the healthiest possible outcome, and it must not be indistinguishable
from a scan that never happened. `rulesEvaluated` therefore counts lines of **either** kind. Were only
failures counted, a fully-passing suite would report zero rules and read as vacuous under FR-034 —
exactly backwards.

Audit-script output names no producer, so the adapter reports no tool identity and a scan is accepted under whichever claimed tool the suite declares; the tool-identity check still binds scanners that do name themselves.

### What a line of the output is

**A line in a stated form is a result or a failure. Every other line is kept as text.** A failure word alone decides
nothing: `Error count: 0` holds one and states no failure. The place of the word decides, and the count beside it. A
script can still write a failure in words that no form covers. So the reader does not say that an unknown line is
harmless. It keeps the line in the record, where a person can see it.

A note changes no verdict, so a line that states a failure is never only a note. In a doubtful case, such as
`hosts: failed ones are listed`, the line is a finding. A wrong finding is seen and can be corrected in the script. A
missing one is not seen.

A refusal of every output with an unknown line would be safer, but it would refuse correct runs. The scripts in
`quire-rs/scripts/audits/` print the reason of each allowed exception below a result, and `make` prints the command
it runs.

Colour codes, surrounding spaces and a leading list mark (`*`, `-` or `•`) are not part of a line. A carriage return
ends a line too. Then each line is one of these:

- **A result:** `<name>: <verdict>`, optionally followed by a reason. The name is any text, spaces and `/` included,
  up to the first verdict. `OK` is a rule that passed. `FAIL`, `FAILED`, `FAILURE`, `ERROR` and `BROKEN` are a rule
  that failed, in lower case only where the word ends the line or punctuation follows it. So is `not ok` in any case.
  A `.` or `,` after a verdict ends it only before a space or the end of the line: in `scanning: error.rs` the word
  is a part of a name.
- **A passing result that says more:** a line that starts with a passing result and states a failure after `OK`, as a
  result or in one of the forms below, is counted as a rule and is a finding `unclassified`. The name states nothing:
  `error handling: OK` is a pass. A line in which text follows `OK` without a mark, or that holds a word for a
  failure, is a rule that passed, and a note keeps the line.
- **A failure without a name**, which is a finding `unclassified` with the line as its message. The forms are:
  - `not ok` at the start (TAP);
  - `error:` or `error[<code>]:` at the start, followed by anything but a 0;
  - a failing verdict at the start, followed by text that is no number;
  - `<text> <failing verdict>` at the end, and a failing verdict that is the whole line. In lower case only `failed`
    and `not ok` count here, because a line such as `stops on error` states no result. After a number, `no`, `not`,
    `never`, `none` or `nothing` it is no such line, and in `0 rules failed` the count decides. `no` or `none` also
    takes back a verdict further on in the same clause, with at most three words before the verdict, a number not
    counted. A comma, colon or semicolon ends a clause, and so do `and`, `but`, `so`, `because`, `then`, `while` and
    `yet`: `No rules failed` and `none of the 12 rules failed` state no failure, `no cycles, layering failed` and
    `found no baseline and layering failed` state one. A count above zero of what `failed`, is `failing`, `broken`,
    `violated` or `not ok` is taken back only by `none of`, `none of the`, `none out of` or `none out of the` directly
    before the number, never by `no`: `check no 3 failed` and `no fewer than 3 tests failed` state a failure;
  - `error <rule>: <text>` (dependency-cruiser);
  - `<name>: ` and directly after it `fail`, `fails`, `failed`, `failing`, `failure`, `error`, `broken`, `violated` or
    `violation` in any case, with any text behind it but a count of zero;
  - a count above zero of violations, failures or errors, or of what `failed`, is `failing`, `broken`, `violated` or
    `not ok`, such as `2 violations`, `5 checks, 1 FAILED` or `errors: 3`. Up to three words can stand between the
    number and this word, as in `3 new boundary violations`. In `0 of 12 failed` the count is 0. It is no such count
    when a word beside it says that they are accepted, as in `2 violations allowed`, or that there are none, as in
    `12 files without errors`. A number behind such a word is a limit: `3 violations (max 5)` are accepted and
    `3 violations (expected 0)` are not;
  - a cross mark at the start or the end;
  - `make: *** `, `fatal: `, `Traceback (most recent call last):` and `thread '<name>' panicked at`;
  - what a shell or the system says about a program that did not start or was stopped, such as
    `bash: audits/x.sh: No such file or directory` or `Segmentation fault`.
- **Any other line** with a letter or digit is a note of the record with its number and text. The notes show the first
  20 such lines and give the number of the others. A line with a word for a failure is always shown. A note shows the
  first 200 characters of a line, and 200 more from a word for a failure behind them.

Free text has no end of variants, so the forms above are the whole rule. A script that has to be read without doubt
prints `<name>: OK` or `<name>: FAIL` for each of its rules.

A last line that breaks off inside a verdict is refused: the output was cut. An output that was cut at a line break
does not show it, because these scripts print no end mark.

Output carrying no recognised line is rejected outright. No audit ran, and recording it would
manufacture conformance evidence from a file that proves nothing.

### quoin's own boundaries are tests, not audit scripts

The method's prior art is `quire-rs/scripts/audits/` — bash, because a Rust repo has no import-graph
linter and its checks must survive a broken build. **Neither condition holds here**, and the
distinction matters more than the precedent.

Written as shell, the executor check reported five violations on its first run. Every one was
`LINE.exec(line)`: `RegExp.exec` read as `child_process.exec` by a regex that cannot tell them apart.
Bad rule, not bad corpus. Tests over the workspace's resolved dependency graph and over its Rust sources (lexed so comments
and strings are not read as code, failing on any executor it cannot resolve) avoid that confusion, so they are used, and the checks run in `make test` where every other assertion about this repository lives.

The adapter is unaffected by that choice — it reads `quire-rs`'s seven existing scripts, which remain
the right shape for that repository. Whether those seven should instead be `cargo deny` bans and
clippy lints is `agent-ix/quire-rs#178`.

### The two boundaries quoin declares

**The CLI is a leaf.** The engine crates are what every consumer links; `quoin-cli` is a delivery
surface on top. A dependency in the other direction makes the engine unusable without the CLI.

**Quoin's production process boundary is declared and checked.** Its fixed process dependencies are
`git`, `gh`, `ix-flow`, `node`, `engineering-assurance`, `quoin`,
`quoin-selftest-runner`, and `/bin/sh` used by the Linux self-test sandbox.
Quoin uses linked Quire APIs. It may start the operator's
`$EDITOR` for `config edit` and tool paths explicitly supplied through configured
runtime/capability inputs, and the programs the operator names in a `quoin reconcile` replay
([FR-302](./FR-302-replay-recorded-behaviour.md)). This is ADR-0011 invariant 1 made mechanical: quoin does not run
conformance suites on the consumer's behalf. `git` is the repository inspection the corpus
enumeration uses.

`fsl` is a fixed dependency of one command only, `quoin evidence monitor`
([FR-280](./FR-280-run-and-record-a-monitoring-session.md)). A person starts the session and names
the rule file. Quoin then runs the monitor that decides this rule over the events of a running
system. That is no conformance suite of the consumer. No other part of quoin starts `fsl`, and the
check accepts it only from the source file of that command.

A replay of `quoin reconcile` ([FR-302](./FR-302-replay-recorded-behaviour.md)) is
the second exception to ADR-0011 invariant 1, beside `quoin evidence monitor`. A
person writes the request that names the programs and the recorded cases, and Quoin
runs them to compare the behaviour of an old and a new system. It judges no conformance
rule over the consumer's repository, discharges no obligation and records no evidence
of a suite run, so it is no conformance suite of the consumer.

The set is asserted **whole and sorted**, not as membership. A new binary fails by default rather than
passing until someone remembers to extend a list — the failure mode of every denylist, and the one
`quire-rs`'s `# extend as needed` comment demonstrates.

An executor whose binary is not a string literal must be resolved by an exact source-path and
argument entry in the test's declared-tool table; otherwise the check fails rather than skipping it.
This keeps configured capability paths explicit while ensuring an unrecognized launch cannot hide
behind a dynamic expression.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-036-AC-1 | A real all-passing audit run reads as rules that ran and found nothing, not as an absent scan. | Test |
| FR-036-AC-2 | A `FAIL` line becomes a finding carrying the acceptance criterion the script names. | Test |
| FR-036-AC-3 | `OK` lines count toward rules evaluated, so a clean run is not vacuous. | Test |
| FR-036-AC-4 | Output containing no recognised audit line is rejected. | Test |
| FR-036-AC-5 | The adapter is selected by `--adapter`, and by `--tool` for the tools emitting this shape (`audit-script`, `audit-static`, `import-linter`, `dependency-cruiser`, `make ci`). | Test |
| FR-036-AC-6 | An architectural statement is advised `architecture-conformance`, with both halves of the catalog's rule matching. | Test |
| FR-036-AC-7 | No workspace crate depends on `quoin-cli`: the CLI is a leaf and the engine crates load without it. | Test |
| FR-036-AC-8 | The executables quoin's production code starts are limited to its fixed dependencies (`git`, `gh`, `ix-flow`, `node`, `engineering-assurance`, `quoin`, `quoin-selftest-runner`, and `/bin/sh`), `fsl` for `quoin evidence monitor` only, the operator's own `$EDITOR` (`config edit`), the command the operator gives `quoin observe`, the old and new programs the operator names in a `quoin reconcile` replay (FR-302), and tool paths explicitly supplied through configured runtime/capability inputs; build scripts and the developer tools `quoin-suite-trace` and `quoin-workflow-check` are not part of the engine. A start of `fsl` in any other source file fails the check. | Test |
| FR-036-AC-9 | A scan recorded under any tool the adapter claims, with or without `--adapter audit-script`, is accepted and written as a scan. | Test |
| FR-036-AC-10 | A failing line whose name holds a space or `/`, one with a leading list mark, one with colour codes and one that says `FAILED` or `not ok` each become the same finding as the plain `FAIL` line. A line in one of the stated forms of a failure without a name, such as `layering: 2 violations`, `3 new boundary violations`, `2 rules violated`, `layering: 3 violations (expected 0)`, `layering failed`, `layering: failed because core imports cli`, `5 checks, 1 FAILED` or `bash: audits/x.sh: No such file or directory`, becomes a finding `unclassified` with the line as its message, and so does a line that starts with a passing result and states a failure after it. | Test |
| FR-036-AC-11 | Output whose last line breaks off inside a verdict, at any letter of `OK`, `FAIL`, `FAILED`, `FAILURE`, `ERROR` or `BROKEN`, or after `NOT`, is refused with the number of that line. | Test |
| FR-036-AC-12 | Every other line with a letter or digit, such as `Error count: 0`, `0 of 12 failed`, `2 violations allowed`, `3 violations (max 5)`, `scanning: error.rs` or `make[1]: Entering directory '/work'`, is a note of the record with its number and text, and so is a passing line that says more than that, such as `deps: OK (2 violations allowed)`. A rule whose name holds a word for a failure, such as `error handling: OK`, passes. So is a line that denies the failure in the same clause, such as `none of the 12 rules failed`. The first 20 and each line with a word for a failure are shown, the others are counted with the number of the first of them. The captured output of a correct run, with details below its results, is recorded without a finding. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-036-CON-1 | quoin SHALL NOT execute a conformance tool. The adapter reads captured output; the consumer's CI runs the check (ADR-0011 invariant 1). The `fsl monitor` runs of `quoin evidence monitor` (FR-280) judge the events of a running system, not the consumer's repository, and are no conformance tool. A replay of `quoin reconcile` (FR-302) compares the behaviour of the programs its request names and is no conformance tool. | Design | Test |
| FR-036-CON-2 | quoin SHALL NOT ship a conformance engine. The method rides per-language tooling and the audit-script pattern. | Design | Inspection |
| FR-036-CON-3 | `module-boundary` and `layering` SHALL NOT match the same phrase. Two characteristics sharing a trigger are one characteristic with two names. | Design | Test |
| FR-036-CON-4 | The author of a conformance check SHALL observe it fail against an injected violation before relying on it. A check never seen to fail is not a check. | Process | Inspection |

## Dependencies

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) (adapter contract and registry), [FR-034](./FR-034-finding-shaped-evidence.md) (finding-shaped records and vacuity), [NFR-007](../non-functional/NFR-007-external-tool-invocation.md) (the external-tool allowlist this enforces), [FR-280](./FR-280-run-and-record-a-monitoring-session.md) (the one command that starts `fsl`)
- **Downstream**: `agent-ix/quoin#128` (the 41 unmintable characteristics), `agent-ix/quire-rs#178` (migrating five of the seven audit scripts to `cargo deny` and clippy)
