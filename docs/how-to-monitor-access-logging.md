---
type: how-to
title: Monitor a running system against an fsl rule
description: Run fsl monitor on numbered events, record what each session covered, and close a violation.
---

# Monitor a running system against an fsl rule

Run a rule on the events of a running system and record what the monitoring
covered. The example checks that every access to a health record is audited.
One audit entry answers for all earlier accesses in its window by the same person,
to the same item, with the same action. Three reads with one entry therefore pass.
To check where a system writes its data, read this page and then
[Monitor writes to data sinks against the model](how-to-monitor-writes-to-data-sinks.md).

## Before you start

You need `fsl` v0.4.1, built from `filament-spec-language` v0.4.1 at commit
`d126cf995886b3310038a9ad596d1513f123dae0`, and the default modules
(`quoin module ensure-defaults`). Quoin 0.53 and older do not know monitoring
sessions, so every pipeline that reads this repository's evidence needs a later
version too.

You also need:

- a requirement whose criterion the rule checks, here `FR-001-AC-1`;
- the rule and its request, here `monitors/access_logging.fsl` and
  `monitors/request.json` from the security module. The request has one clause, and
  a comment in the rule says which categories the clause checks:
  `// watches AccessIsAudited: categories health`. A rule of your own needs such a
  line too, or `any category` in its place. So does a copy of the published rule from
  0.30.0 or older that you adapted: add the line with your categories, and do not
  replace the file;
- a source that writes one `numbered-monitor-event/v1` object on each line, with
  a number that rises by one and regular window closes that state how many events
  the window had.

Follow these steps:

1. Run a session.
2. Read the result.
3. Keep the sessions together.
4. Change the rule.
5. Close a violation.
6. Take a source out that was switched off.

## Run a session

On a live stream, name the period. The session ends at the first window close
that reaches `--to`, or 300 seconds after it (`--grace`):

```sh
event-source | quoin evidence monitor \
  --suite SUITE-010 --source ward-records \
  --request monitors/request.json --discharges FR-001-AC-1 \
  --from 2026-12-22T08:00:00+01:00 --to 2026-12-22T09:00:00+01:00
```

If the stream was already running, add `--join`. The session then begins after
the next window close, so choose a `--from` that is later than that close.

On a file, the period is optional:

```sh
quoin evidence monitor --input events.jsonl \
  --suite SUITE-010 --source ward-records \
  --request monitors/request.json --discharges FR-001-AC-1
```

Give each source, rule and criterion its own suite. A suite with sessions takes no
other run.

Each violation is stored and then named in a line on stderr, as soon as its window
is judged. When the store does not take it, the line says `not stored`, and the
session tries again after the next window. The exit code is 0 for a recorded pass in
which the rule had something to check, and 1 for everything else.

A violation that says `not stored` is only in that line. When the disk is full and the
session is then killed, the violation is lost: later the store shows at most that
events are missing. So keep stderr in a log on another disk, and look for `not stored`
in it.

To stop a live session, interrupt it once. It judges the windows it has received
and records them. A second interrupt also stops the monitor. In a service manager,
allow time for this before the process is killed. A killed session keeps the
violations that it stored, and records nothing else.

A running session has at most one record in the store, and replaces it when it finds
another violation. If it cannot remove the earlier one, it names both timestamps: on
stdout, or with `--json` on stderr. If the store refuses the last record, stderr names both
and the command that records it. These two records are one session, and the later one
has everything. The audit shows a violation for each. To close them, list the files of
both in one inspection.

## Read the result

| Outcome | Meaning |
| --- | --- |
| `held in every window of this session` | Every event arrived and the rule held. Only this supports the criterion. |
| `complete, but the rule had nothing to check` | Every event arrived, and none was about a category that the rule checks. |
| `nothing observed that the rule is about` | The source confirmed that there was no access. |
| `incomplete` | Something is missing or was not decided. The reasons say what. |
| `violation` | The rule was broken in at least one window. |

`covered until` says how far the monitoring reaches. No age limit applies to it:
when the monitoring stops, the last result stays, and this time shows it.

After the first session of a suite, inspect the suite for mocks once:

```sh
quoin evidence inspect-mocks --suite SUITE-010
```

A session has no test to read, but the audit still asks for this record. Without
it the criterion is not healthy, also when every session passed. A later session
does not outdate the record.

Commit the files under `spec/evidence/`, then read the state of the criterion:

```sh
quoin evidence audit --engineering-assurance "$(command -v engineering-assurance)" \
  --allowed-signers "$HOME/allowed_signers"
```

The record holds counts, times and event numbers. It holds no person, no item and
no other content of an event. The document also has the SHA-256 digest of the lines
that were judged, `lines.digest`, and their number. If you keep the events, you can
show with it that they are the ones that were judged. `span` has the first and the last
number, so you find the lines of a session that joined a running stream too.

Quoin notices when somebody changes the document, its digest in the run, or the
criterion in one of the two files. It does not notice when all of them are changed
together. The history of the repository shows that, so protect the branch and review
changes under `spec/evidence/`.

## Keep the sessions together

The audit answers two questions about a suite.

**Is it good now?** The newest session has to pass, and nothing may be missing
before it. Event numbers show this: when one session ends with event 9 and the next
begins with 10, nothing was lost. When it begins with 500, the criterion is not
healthy, and the finding names the events 10 to 499. It becomes healthy again

- when you record the missing events from a file, with `--input`; or
- after the next session that follows and passes. The loss then stays in the report.

So begin the next session where the last one ended, or a little earlier. Sessions
may overlap.

Name the period with `--from` and `--to` for a file too. When a session received lines
and no window close, only that period says which time they can be about. Without it, Quoin
reports for the first session of the suite that nothing says what came before it, and
names the timestamp of each session that can have received those events.

To clear such a loss, find the record with that timestamp. In its document, `reasons` has
`no_window`, and its period begins and ends at the same time.

1. Record the same file again, with `--from` and `--to`.
2. Remove both files of the first record, the run and the document, in a commit that
   somebody reviews.

Step 1 alone does not help, because the first record stays in the suite.

**What can you claim for a period?** A criterion that is healthy now can have lost
events last month. After the sessions, the audit lists for each suite what was lost,
when the source paused, and when the rule changed. `quoin matrix` names the losses
too. In a pause no event number is missing, so nothing was lost, but nobody can say
that the system was watched in that time.

Nobody can see that events before the first session are missing.

## Change the rule

Sessions name the rule file and the request by their digests. After a change of
either, go on in the same suite and say once that the new one replaces the old one:

```sh
event-source | quoin evidence monitor --replaces-rule <SHA-256 of the old file> …
```

Without the option the session is recorded, the command prints the option to give,
and the criterion is not healthy until a session has it. While a monitor under the
old rule still runs, keep the option on the sessions after it: each of its records
has to be covered by a later one. A rule that comes back needs its own statement.

A rule with another name, and another source, need another suite. Quoin does not compare
two suites. The audit, `quoin matrix` and `quoin evidence export-test-result` name the
clause and the digests of each, so look there whether a second suite has a weaker rule.

Keep the id of a criterion that has sessions. Each session names it in its document, and
the audit stops at an id that no requirement states.

## Close a violation

Wait until the monitor has ended: a running session replaces its record at each
violation, and a closing counts only for the files that it lists.

A later session that passes does not close a violation. A person does, with a
signed inspection that lists both files of the session and nothing else. Take the
two paths from the output of the session, from `spec/` on. Save the inspection as
a new file under `spec/evidence/inspections/`:

```json
{
  "protocol": "quoin.inspection-attestation/v1",
  "targets": [
    {
      "target": {
        "source": "acceptance-criterion",
        "document": "spec/functional/FR-001-access.md",
        "id": "FR-001-AC-1",
        "origin": "authored-row"
      },
      "material": [
        "spec/evidence/runs/SUITE-010/2026-12-22T08~3A00~3A07~2E120Z.json",
        "spec/evidence/analysis-reports/SUITE-010/2026-12-22T08~3A00~3A07~2E120Z.json"
      ],
      "questions": [
        {
          "id": "Q1",
          "text": "Why can this violation be closed?",
          "finding": "pass",
          "note": "The audit service was down for two minutes. The entries were added from its queue."
        }
      ]
    }
  ],
  "procedure": "incident review",
  "recording_tool": {"name": "hand-written", "version": "1"},
  "ci_not_applicable_reason": "requires-human-judgement"
}
```

Do not name a person or a record in the note, because the repository keeps it.
An owner from the allowed-signers file commits the file with their signature:

```sh
git add spec/evidence/inspections
git commit -S -m "Close the access violation of 22 December"
```

The criterion is healthy again when a session over a later period has passed. No
trust decision is needed, because a closing qualifies nothing.

To check the signature, the audit needs the whole history. In a shallow clone it
shows the violation as open: run `git fetch --unshallow`, or set `fetch-depth: 0`
for the checkout in a workflow.

`quoin evidence export-test-result` reads no signatures. It keeps the criterion in
`failedTests` after the violation is closed.

## What healthy does not say

Every report of `quoin evidence audit` and `quoin evidence monitor` ends with this text:

> Healthy describes evidence present in this project's current store. Removed suites and their violations may be absent. Verify the expected suite list, source project, revision and collection history independently. Review deletions and check coverage end times before relying on this result.

Healthy describes the current store only, and a report does not show what was removed
from it. Healthy holds for evidence that a trusted writer collected in this project. No
record names the project. You supply two controls:

1. Review every commit that removes or changes a file under `spec/evidence`, also
   `bindings.json`.
2. Keep, outside the store, which project, revision and writer the evidence came from.

Nobody is told about these cases:

- A suite that violated was removed together with its binding. The criterion can be
  `healthy` again, with no closing record.
- Both files of a session were deleted.
- A stored failing run was edited to pass, or a violation was rewritten to a pass in
  the document, the run and the digest together.
- A `pass` session was copied to a later timestamp. It keeps its old `covered until`.
- A session or a whole store was copied from another project with the same local keys,
  also when the criterion there has another text.
- A scan that recorded an error is bound to a criterion that also has a passing test.

## Take a source out that was switched off

A source that was switched off keeps its suite. When the suite has an open
violation, or its last session is no pass, the criterion stays unhealthy, also when
another suite passes: nobody monitors that source any more.

When you have decided that the suite no longer speaks for the criterion, remove it
in one commit:

1. Delete the files of all its sessions, under `spec/evidence/runs/` and
   `spec/evidence/analysis-reports/`.
2. When a session of it ever passed, delete the entries with this suite from
   `spec/evidence/bindings.json`. Otherwise the audit says that the suite holds no
   session.

```sh
git rm -r spec/evidence/runs/SUITE-010 spec/evidence/analysis-reports/SUITE-010
```

Say why in the commit message, and have the commit reviewed. Quoin does not detect
it, and it removes the violations of the suite from the audit too. The history of
the repository keeps the files.

Leave the closing attestations of the suite in `spec/evidence/inspections/`:
`quoin matrix` stops when a commit without an admitted signature removes one. The
audit stops too, but only while the store still holds a session. When this suite
was the only one with sessions, the audit says nothing. Without another suite of
sessions, a unit test alone can then make the criterion healthy, although nobody
monitors it.

## Repair a damaged session

The audit names a session whose files are missing or changed. Take both files back
from the history of the repository. When only the run is missing, the audit prints
the `quoin evidence record` command that completes the pair.

A damaged session counts for every criterion of its suite, because nothing confirms which
one it is about. So does a violation in a document of version 1, which a build of Quoin
before 0.54.0 wrote: that version does not name the criterion. A pass of version 1 is
shown and supports nothing. Record it again from the events with `--input` if you keep
them.

A merge of two branches can put sessions about two criteria into one suite. Record the
documents of one of them in a suite of their own with `quoin evidence record`. Then remove
the copies in the first suite and the binding of that criterion to it in one commit. A
violation among them is open in its new suite.

When a session could not be stored at its end, it prints the document and a command
that records it.
