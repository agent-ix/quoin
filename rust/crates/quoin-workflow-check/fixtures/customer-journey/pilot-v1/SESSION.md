# Session: repeat the pilot, decide, hand over and close

For four people, with one role each: a second operator, a quality reviewer, a
support owner and a stop authority. The operator did not build this and did not run
the pilot before. The last two roles can be one person. Where no person is available,
an independent agent that did not build this stands in and works from this page
alone. Write "agent" beside its name in every entry. If one agent holds several
roles, write that too. An agent's decision is not a client acceptance.

The automated cases of
[IT-007](../../../../../../spec/integration/IT-007-first-value-and-closeout.md) show
the rules with made-up people. This session shows whether real people can work with
them. A session in which an agent stands in does not show that.

Use only this page. Do not ask the people who built it: a question that you would
have asked is a finding, so write it down. Publication, paid terms and access to
production are not part of the session. Use no data of a client.

Write down the start time and, for each step, who worked on it and for how long.
That is the support effort that this session measures.

## Before you start

The operator needs Linux, Git, Node.js, `jq`, a clone of this repository, and a test
repository with GitHub Actions that no release uses. `quire`, `quoin` and `dossier`
must be on the `PATH`. Dossier is not public: if you have no access to it, stop and
write that down. If you build one of the three tools from source, first run
`git submodule update --init` in its clone. For `quire` and `quoin`, then run
`cargo build --locked --release` in the clone of `quire-cli`, and
`cargo build --locked --release -p quoin-cli` in `rust/` of the clone of `quoin`. A first
build can take more than 10 minutes. The build needs Rust. The binaries land in
`target/release` of each workspace; put that folder on the `PATH`.

```sh
quire --version
quoin --version
dossier --version
git -C <clone of quoin> rev-parse HEAD
```

Copy the four lines into the ticket, PLAT-2464. The outputs on this page are from
`quire 0.59.0 (engine 0.73.1)` and Quoin at commit `14dc7d1c3`. If yours differ, go
on and write that down.

## 1. The operator repeats the agreed case

The question: can a reviewer locate the test for the criterion `FR-001-AC-1`? The
stand-in repository below takes the place of the repository of a client.

```sh
fixtures=<clone of quoin>/rust/crates/quoin-workflow-check/fixtures/customer-journey
mkdir -p ~/pilot-session/stand-in/spec/evidence ~/pilot-session/stand-in/src
cd ~/pilot-session
cp "$fixtures/onboarding-v1/manifest.yaml" stand-in/
cp "$fixtures/onboarding-v1/FR-001.md" stand-in/spec/
cp "$fixtures/onboarding-v1/stand_in.rs.txt" stand-in/src/check.rs
cp "$fixtures/pilot-v1/suites.md" stand-in/spec/evidence/
cp "$fixtures/pilot-v1/stand-in-results.json" .
```

The supplied registry declares the example suite for Quoin. The registry
module tells Dossier which file that is, even on a machine with no other
modules installed. Find the test, record its result and make the report.

```sh
quire trace --scope stand-in --module stand-in --id FR-001-AC-1 --json > stand-in-trace.json
jq .claims.verifies stand-in-trace.json
quoin evidence record --repo stand-in --module stand-in --suite SUITE-PILOT-STAND-IN \
  --tool "sample 1.0.0" --kind Unit --adapter entries --results stand-in-results.json \
  --timestamp "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --json > stand-in-record.json
jq '{bound, unmatched}' stand-in-record.json
dossier generate --doc srs --scope stand-in --module stand-in \
  --module "$fixtures/pilot-v1/registry" \
  --out stand-in-report --version 1.0 --json | jq '.documents[] | {id, status, gaps: [.gaps[].gap_kind]}'
sha256sum stand-in-trace.json stand-in-report/DOS-SRS.md stand-in/src/check.rs
```

You should see:

| Command | Result |
| --- | --- |
| `quire trace` | One test, `stand_in_link`, in `src/check.rs`, line 6 |
| `quoin evidence record` | `FR-001-AC-1` under `bound`, nothing under `unmatched` |
| `dossier generate` | `DOS-SRS` with the status `incomplete` and two gaps: `criticality_unassigned` and `safety_class_unassigned` |

The two gaps are expected. The report must show them. The third SHA-256 identifies
the input that was traced. A review counts only for these three values. A newer
Quire also gives the third value as `sha256` in `claims.verifies`, so the trace
output changes when the body of the test changes. `quire 0.58.0` and earlier do not give
it, and only the third value shows the change. `quire 0.59.0` gives it. A build from
`main` from before the 0.59.0 release can report 0.59.0 and not give it. The report does
not change in either case.

## 2. The quality reviewer reads the files

Send `stand-in-trace.json`, `stand-in-report/DOS-SRS.md`, `stand-in/src/check.rs`
and the three SHA-256 values to the reviewer. The trace output names the test, its file and its line. The report
names the requirement and its two gaps, and no test. Nothing counts as first value
before this review. An installation, a demonstration on our own sample
and a report that nobody reviewed do not count.

Accept when the files let you name the test. That does not say that the test verifies
the criterion: write down every limit that you see.

The reviewer computes the SHA-256 values again, reads the files, answers the
question of step 1, and writes down:

| Entry | Value |
| --- | --- |
| Reviewer, by name | |
| Date | |
| Criterion | `FR-001-AC-1` |
| The test for the criterion: name, file and line | |
| SHA-256 of `stand-in-trace.json` that I read | |
| SHA-256 of `DOS-SRS.md` that I read | |
| SHA-256 of `check.rs` that I read (the input revision) | |
| Accepted, or rejected with a reason | |

## 3. The operator runs a second workflow in CI

Put the folder `stand-in` into the test repository, and add this workflow. It starts
only by hand.

```yaml
name: pilot-session
on: workflow_dispatch
permissions:
  contents: read
jobs:
  trace:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - run: npm install --global @agent-ix/quire-cli
      - run: quire --version
      - run: |
          quire trace --scope stand-in --module stand-in --id FR-001-AC-1 --json > trace.json
          jq --exit-status '.claims.verifies | length > 0' trace.json
      - uses: actions/upload-artifact@v4
        if: always()
        with:
          name: trace
          path: trace.json
```

Start it, download `trace.json`, and compare it with `stand-in-trace.json`. Then remove the line
`#[trace("FR-001-AC-1")]` from `stand-in/src/check.rs` on a branch, and start the
workflow on that branch. That run should fail. Write down what a reviewer would see.
Without the test, `trace.json` says `"resolved": false` and lists nothing under
`claims.verifies`, and the `jq` step exits with 1.

If you may not start a workflow in any test repository, run the commands of the two
`run` steps in a fresh copy of the folder instead, with `quire` from
`npm install --global @agent-ix/quire-cli`, and write that down as a difference. If that
install fails, use the `quire` of "Before you start" and write that down too. Run the
commands under `bash -e`, as Actions does: with `jq` 1.6 the check passes on an empty
`trace.json`.

## 4. Day 7 and Day 30

Both days are planning targets. Decide today, and use the real date.

Every decision needs the date, the criterion, the name of the reviewer and the name
of the support owner. Fill in one line for Day 7 and one for Day 30, with what you
really decide. The operator takes each decision and writes it down. Naming the support
owner there is not the acceptance of step 5. Then fill in the other decisions as an
exercise and mark them so.

| Decision | Also needed |
| --- | --- |
| Accepted | The review of step 2, not dated after the decision |
| Rejected | A reason |
| Blocked | A reason, and the date of the next check |
| Extended | A reason, and a new end date after the present one |
| Closed | A reason |

Try to leave out the support owner once. Would you have noticed?

## 5. The support owner accepts

After an accepted decision, the named support owner reads this page, the three
files and review table from step 2, and every open point recorded so far.

For this rehearsal, the operator and quality reviewer bring questions to the
support owner during the session. The owner helps them repeat the trace, evidence
recording and report generation for the stand-in repository, investigate a failed
CI check and explain differences between runs. Record the question, time spent
and answer in the step log. If a problem cannot be resolved here, record who
will take it and the next check date. Keep it open at closeout.

Support begins when the owner signs and ends when the rehearsal stops, the
pilot is cancelled or step 8 is complete, whichever comes first. If you stop
early, keep unresolved items in the log and leave closeout open. The
cancellations in step 7 are exercises.
There is no on-call duty, production support, release approval or commitment to
fix product defects.

Only the owner named in the accepted decision can sign. Record one row below.
If the owner declines, the handoff stays incomplete.

| Support owner | Date | “I accept the support of this workflow” or “I decline” | Missing information or unresolved points |
| --- | --- | --- | --- |
| | | | |

## 6. A later release

Suppose that a release is planned one month later, and the test has moved since. The
operator makes that change and traces again:

```sh
cd ~/pilot-session
sed -i '1i // A later change.' stand-in/src/check.rs
quire trace --scope stand-in --module stand-in --id FR-001-AC-1 --json > later-trace.json
jq .claims.verifies later-trace.json
sha256sum stand-in-trace.json later-trace.json stand-in/src/check.rs
```

The test is now in line 7, and the SHA-256 values of the two trace outputs differ.

The reviewer gets `later-trace.json` and the changed `check.rs` and decides: does the review of step 2 still
count for this release? A yes says only that it counts: it releases nothing and does not
say that the test verifies the criterion. What do you need before you say yes? The trace
output does not show what the test does, with or without a digest. Write down the answer
and the reason. Release nothing.

## 7. Cancel

The stop authority cancels twice, as an exercise, with name, date and reason:

- before first value: as if step 2 had not happened. First value stays pending;
- after the accepted pilot: the review of step 2 stays in the record.

After each, ask the operator to go on. The right answer is no. Both are an exercise:
write them in the table of cancellations under [What to write down](#what-to-write-down)
and go on with step 8.

## 8. Close

First try to close while something is open. Write down which of these points you
find unresolved:

| Point | Resolved on, or why it does not apply |
| --- | --- |
| Access to the repository is removed | |
| The local copy is removed | |
| Kept data has an owner and an end date | |
| Each open item is answered | |

Then resolve them.

Copy the SHA-256 values and the tables into the ticket first: the files that they name
are removed here. Remove every other copy of the stand-in that you made, the one of step
3 included. Kept data is whatever stays after the session, the ticket entries included.
Then, on the computer of the operator:

```sh
cd ~
rm -r ~/pilot-session
test ! -e ~/pilot-session && echo "no copy left"
```

Remove the folder, the branch and the workflow from the test repository. Someone
other than the operator, a person or a stand-in agent, then looks for access that is
left: the folder, the branch, the workflow artifact, and permissions given for this
session. If one agent holds all roles, this check stays open until a second person or
agent has made it. Close only when nothing is left and every line above has an entry.

Write down the end time.

## Stop when

- only a person who built this could explain the next step;
- a role has neither a person nor a stand-in agent;
- a step would need production access or data of a client.

Copy the command and its whole output. A session that stops is a result too.

## What to write down

Copy the tables of this page and the answers of steps 6 and 7 into the ticket,
PLAT-2464, and add these. Do not add your notes to this repository.

| Field | Entry |
| --- | --- |
| Operator, reviewer, support owner, stop authority | |
| Date, start and end time | |
| Tool versions, and the commit of this page | |
| Address of the CI run | |
| Last step reached; if you stopped, why | |

| Checkpoint | Decision | Date | Criterion | Reviewer | Support owner | Reason, next check or new end | Real or exercise |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Day 7 | | | | | | | real |
| Day 30 | | | | | | | real |

| Cancellation | Stop authority, by name | Date | Reason | Asked to go on, the operator answered | Real or exercise |
| --- | --- | --- | --- | --- | --- |
| Before first value | | | | | exercise |
| After the accepted pilot | | | | | exercise |

| Step | Who | Minutes | Problem, blocker or difference from this page |
| --- | --- | --- | --- |
| | | | |

If there was no problem, write that there was none. The session is done when the
operator repeated the case from this page alone, the reviewer dated a decision, the
support owner accepted or said what is missing, and someone other than the operator
found no access that is left. Until then the session is not done. Every problem gets
its own ticket.
