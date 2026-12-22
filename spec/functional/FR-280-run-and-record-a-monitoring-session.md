---
id: FR-280
title: "Run and record a monitoring session"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-277"
    type: extends
  - target: "ix://agent-ix/quoin/FR-030"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-032"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-116"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-061"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-055"
    type: depends_on
  - target: "ix://agent-ix/filament-spec-language/FR-644"
    type: depends_on
  - target: "ix://agent-ix/filament-spec-language/FR-285"
    type: depends_on
---
# FR-280: Run and record a monitoring session

## Description

When a person runs `quoin evidence monitor`, Quoin SHALL read numbered events
from a live stream or a file, run `fsl monitor` once on each window that may be
run, and record one monitoring session: a run entry, and beside it the
`monitoring-session-result/v1` document of spec-objects-security
[FR-061](ix://agent-ix/spec-objects-security/FR-061).

[FR-277](./FR-277-fsl-monitor-run-evidence.md) records one finished log that a
person supplies, and stays as it is. A session differs in two ways. Quoin runs
the monitor itself, and the record says what the session covered, so that
silence is not read as compliance.

FR-061 owns the event, the result document, and the rules for what is received,
which windows are run, what is covered and which outcome applies. Quoin follows
those rules as written. This requirement states only what FR-061 leaves to the
tool.

## Inputs

`quoin evidence monitor` takes:

| Argument | Meaning |
| --- | --- |
| `--suite <suite>` | The suite that holds the sessions of one source and one rule. |
| `--source <name>` | The source, from the configuration of the deployment. An event of another source is refused. |
| `--request <file>` | The `fsl monitor` request. It names the rule file. |
| `--discharges <id>` | The criterion the rule checks. Repeatable; at least one. |
| `--input <file>` | A file of numbered events. Without it, or with `-`, events come from stdin. |
| `--join` | The stream was already running: the session begins after the next window close received. Not allowed with a file. |
| `--from <time>`, `--to <time>` | The period asked for. Each is optional. |
| `--grace <seconds>` | How long after `--to` to wait for the window close that reaches it. Default 300. Only for stdin. |
| `--fsl <path>` | The `fsl` executable. Without it, `fsl` is looked up on `PATH`. |
| `--timestamp <time>` | The timestamp of the record. Without it, the time at which the session ended. |

`--repo`, `--module` and `--json` mean what they mean for
`quoin evidence record`.

## Outputs

- `spec/evidence/runs/<suite>/<timestamp>.json` with exactly one entry, and
  `spec/evidence/analysis-reports/<suite>/<timestamp>.json` with the result
  document in canonical JSON, both under the same key
  ([FR-030](./FR-030-evidence-store.md)).
- A summary on stdout: the outcome, its reasons, the period, `covered until`,
  and the counts of windows, events, subject events, gaps and violations. With
  `--json`, the two record paths and the document.
- Exit code 0 for a recorded `pass` and 1 for every other recorded outcome. A
  refusal has the exit code that `quoin evidence record` gives it, and records
  nothing.

## Behavior

### Before the first event

- The command SHALL refuse, before it reads an event or starts the monitor:
  - a criterion that no requirement states;
  - a request that is not `native-monitor/1`, names a further source file or a
    model file, does not have exactly one clause, or has an `authority` or
    `identity` that the result schema does not accept;
  - a rule file or request that cannot be read;
  - an `fsl` that cannot be started or does not print an exact semantic version;
  - a source name that the event schema does not accept;
  - `--to` before `--from`, and `--join` with a file;
  - a suite whose newest run is not a session of the same source, rule
    `authority`, `identity` and clause;
  - a given `--timestamp` whose key is occupied.
- A request with several clauses is refused with a message that asks for one
  request for each clause. FR-061 gives one result for each clause, and one
  store key holds one document.
- The tool identity of the run SHALL be `fsl monitor <version>` with the exact
  version the executable printed. `fsl_version` of the document is the same.

### Reading events

- The command SHALL judge a window when its close arrives, without waiting for
  the end of the stream.
- A file SHALL be read to its end, also when `--to` is given.
- A session on stdin SHALL end at the first of these: the end of input; a window
  close whose `time` is not before `--to`; `--to` plus the grace on Quoin's own
  clock, unless `--to` had already passed when the session began; an interrupt,
  terminate or hang-up signal; or a limit below.
- The first signal SHALL stop the reading. The windows that closed before it are
  judged and the session is recorded with the outcome the events call for. A
  second signal SHALL stop the monitor that is running, which is a
  `monitor_failed`.
- A session killed so that it cannot run any code leaves no record. Nothing in
  the store then says that it was started.
- An empty line, a last line without a line break that is not a whole event,
  text that is not UTF-8, an object that repeats a member, and a `time` that
  names no real instant are each a damaged line (`event_refused`).
- For the same events and the same period asked for, the result SHALL be the
  same from stdin and from a file. Quoin's clock enters the result only where
  FR-061 says so: when no window close was received and no period was asked for.

### Running the monitor

- Only `fsl monitor` SHALL decide whether a rule holds in a window. No other
  part of Quoin, its tests included, evaluates a rule.
- The command SHALL give each window's FR-055 log to its own `fsl monitor` run
  through stdin.
- The final summary of a run SHALL map to one verdict for the window:

| Summary category | Verdict |
| --- | --- |
| `success` | The rule holds. |
| `violation` | The rule does not hold. The event is the one at the position the summary names, or the window close when it names none. |
| `pending`, `incomplete`, `inconclusive`, `indeterminate`, `undefined` | Undecided (`verdict_undecided`). |
| Any other category | The monitor failed (`monitor_failed`). |

- A run SHALL also be `monitor_failed` when it does not start, ends by a signal
  that the time limit did not cause, prints no single valid summary, has a
  `refused` count other than 0 or a wrong `records` count, or has an exit status
  that differs from the one FR-285 gives its category.
- After each run, and once more when the session ends, the command SHALL compare
  the rule file and the request with the digests read at the start. After a
  difference it SHALL give the reason `rule_changed`, SHALL NOT use the verdict
  of that run, and SHALL NOT start another run. A live session ends there. A
  file is still read to its end, for its counts.

### Limits

Hostile or endless input SHALL NOT make the command use unbounded memory or
time. A limit never leads to a `pass` or a `nothing_observed`.

| Limit | Value | When it is reached |
| --- | --- | --- |
| Length of one line | 64 KiB | The rest of the line is skipped without being kept: `event_refused`. |
| Events in one window | 1,000 | The window is not run: `verdict_undecided`. |
| Time of one monitor run | 60 seconds | The run is stopped: `verdict_undecided`. |
| Output of one monitor run | 4 MiB | The run is stopped: `monitor_failed`. |
| Lines in one session | 1,000,000 | The session ends: `verdict_undecided`. |

- The summary SHALL name the limit that was reached and the number of the
  window close, and SHALL advise shorter windows when a window was too large or
  too slow. A window that `fsl` itself leaves `incomplete` at one of its own
  limits gets the same advice.

### Event content

- The content of an event SHALL NOT reach the evidence store, stdout, stderr, a
  log or a temporary file. This holds for refused lines and for the output of
  `fsl`. A message about an event names its line number and a reason from a
  closed list, never the text or a schema message, because such a message can
  quote the value.

### The run entry

| Outcome | Symbol | Entry outcome |
| --- | --- | --- |
| `pass` | `fsl-monitor-session:<source>:<clause>` | `pass` |
| `nothing_observed`, `incomplete` | `fsl-monitor-session:<source>:<clause>` | `skip` |
| `violation` | `fsl-monitor-session:<source>:<clause>@<timestamp>` | `fail` |

- The entry SHALL carry the criterion ids as trace ids, and in `config` the
  members `session_outcome`, `covered_until` and `session_digest`, the SHA-256
  digest of the document's stored bytes.
- Only `pass` binds a criterion. `nothing_observed` and `incomplete` never bind
  and are no failure.
- A violation has its own symbol in each session. No later run passes that
  symbol, so no later clean session supersedes the failure under
  FR-032-AC-25. Two sessions with a violation are two failures, also when both
  break the rule in the same way.

### Storing and reading back

- Run and document SHALL be written as one pair, as FR-030 states for an
  analysis companion. When the store refuses the write, the command SHALL say
  that nothing was recorded and print the document, so that it is not lost.
  `quoin evidence record --adapter fsl-monitor-session` with that document SHALL
  write the same pair.
- A reader SHALL accept a session only when the document has no repeated member,
  is valid under its schema, keeps the rules that FR-061 says a schema does not
  enforce, has the digest in the entry, and gives exactly the stored entry when
  the entry is made from it again.
- A damaged session SHALL never look better than a sound one. A `pass` entry
  whose session is not accepted does not count as evidence. A `fail` entry still
  counts as a violation. The report names the suite, the timestamp and what is
  wrong.
- A session document without its run SHALL stop `quoin evidence audit` and
  `quoin matrix`, because the missing run may have been a violation.
- `quoin evidence gc` SHALL keep every session that recorded a violation, closed
  or not, with both files.

### Closing a violation

A recorded violation stays open until a person closes it. A later pass does not
close it, and neither does time.

- A person closes a violation with a signed Inspection attestation
  (`quoin.inspection-attestation/v1`,
  [FR-116](./FR-116-owner-qualified-quire-evidence.md)) for the criterion. Its
  material lists both files of the session. It has at least one question, each
  finding is `pass`, and each has a note that says why the violation can be
  closed. The signer of the commit that introduced the file is who closed it,
  and the time of that commit is when.
- The attestation SHALL close the violation only when that commit is admitted
  under the trusted signers file and both session files are still the ones that
  were examined. Without a signature verifier no violation is closed, and the
  report says that the closing record was not checked.
- One attestation closes the sessions it lists and no other. A violation in
  another suite or a later session needs its own.
- Closing is not evidence that the rule holds. It binds nothing and qualifies
  nothing. The criterion needs a later `pass`.
- A waiver does not close a violation, because it names no session.

### What the audit and the matrix show

- `quoin evidence audit --json` SHALL have the member `monitoringSessions` when
  the store holds a session: for each suite its newest session, and every
  session that recorded a violation, in suite and time order. Each item has:

| Member | Value |
| --- | --- |
| `obligations` | The criterion ids of the entry. |
| `suite`, `timestamp` | The key of the record. |
| `session` | The result document, unchanged. Absent when it is not accepted. |
| `violation` | Only for a session that recorded one: `state` (`open` or `closed`), and for a closed one `closed_by`, `closed_at`, `record` and `notes`. |
| `error` | Why the session or its closing record is not accepted. Absent otherwise. |

- The text report SHALL have a section `Monitoring sessions` with one line for
  each item: the criterion, the suite, the wording below, and
  `covered until <time>`, or `no covered period` when `covered_until` equals
  `period.start`.

| Outcome | Wording |
| --- | --- |
| `pass` | `held in every window` |
| `nothing_observed` | `no access observed` |
| `incomplete` | `incomplete: <reasons>` |
| `violation` | `violation, open` or `violation, closed by <signer> on <date>` |

- An access is the only subject event that `numbered-monitor-event/v1` can
  carry, so the wording says "access" for every rule.
- An open violation SHALL take its criterion out of `healthy`
  ([FR-032](./FR-032-evidence-auditor.md)), also when another suite passes. The
  matrix shows a bound criterion with an open violation as `stale`.
- When a criterion is bound and the newest session of its suite is not a `pass`,
  the earlier binding stays, the criterion is not `healthy`, and the finding
  names the newest session, its outcome and its reasons.
- When a criterion has no binding, the `undischarged` finding SHALL name the
  newest session, its outcome and its reasons.
- `covered until` is information. No age limit applies to it.

### What stays undetected

- A change of the rule file that was undone before the next comparison.
- A session that was started and killed, and a session file that was deleted
  together with its run. The history of the repository shows the second.
- The losses that FR-061 lists.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-280-CON-1 | The session rules are pure: they take lines, verdicts and the time of the end as inputs, and start no process, read no clock and touch no file. | Architecture | Inspection |
| FR-280-CON-2 | Quoin holds no copy of the FR-061 schemas or example streams in its own repository. | Architecture | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-280-AC-1 | The same events give a byte-identical result document from stdin and from a file. On stdin, the monitor runs on a window after its close arrives and while the stream is still open. | Test |
| FR-280-AC-2 | For every example stream of FR-061, with the recorded verdict of each window as input, the outcome, reasons, gaps, violations, counts, `covered_until` and the windows run are the expected ones. A window run without a recorded verdict, and a recorded verdict that was not asked for, each fail the test. | Test |
| FR-280-AC-3 | For every window in those streams that is run, `fsl monitor` gives the recorded verdict at the recorded event. | Integration |
| FR-280-AC-4 | A session without events, one with a sequence gap, one whose stream is cut, one with an undecided window and one whose monitor is killed are each recorded as `incomplete` with the FR-061 reason, exit 1, and bind nothing. | Test |
| FR-280-AC-5 | A violation in the first of three windows gives the outcome `violation`, a `fail` entry with the criterion's trace id and exit 1, although the later windows hold. A gap beside it adds `sequence_gap` and does not change the outcome. | Test |
| FR-280-AC-6 | A session whose closes confirm zero accesses is `nothing_observed`, exits 1 and binds nothing. The text says `no access observed` and nowhere `held in every window`. | Test |
| FR-280-AC-7 | Changing the rule file, or the request, during a session gives `incomplete` with `rule_changed`. The verdict of the run after which the change is seen is not used, also when it was a violation, and no later run starts. A change after the last run is found too. | Test |
| FR-280-AC-8 | After sessions that include a refused line, a line over the limit, a failed monitor and a violation, neither the actor and item ids of the events nor any other observation text is in a file of the store, in stdout or in stderr, and no other file was written. | Test |
| FR-280-AC-9 | A window close whose `time` is before its `opened` gives `window_mismatch` and a window that is not covered. The rule is still run on the window when the FR-061 run conditions hold, and a violation there is a `violation`. `period.end` is not before `period.start`. | Test |
| FR-280-AC-10 | Each limit, one over its value, gives `incomplete` with the reason in the table, and the summary names the limit. At the value itself, the line length and the number of events do not. A line without an end does not raise the memory used beyond the limit. | Test |
| FR-280-AC-11 | A stdin session ends at `--to` when the close that reaches it arrives, and after the grace when none does; the second is `stream_cut`. A file with events after `--to` is read to its end. | Test |
| FR-280-AC-12 | An interrupt between windows records the closed windows. An interrupt inside a window is recorded as `stream_cut`. The first signal does not stop a monitor that is running; the second does, which is recorded as `monitor_failed`. | Test |
| FR-280-AC-13 | Each case under Before the first event is refused, starts no monitor run on a window, reads no event and leaves the store unchanged. | Test |
| FR-280-AC-14 | Each summary category maps to the verdict in the table. A nonzero `refused`, a wrong `records` count, an exit status that does not fit the category, a second summary and a monitor that cannot start are each `monitor_failed`, and no text of the monitor is shown. | Test |
| FR-280-AC-15 | `--join` counts nothing before the first close received. Without it, the first event received begins the session. | Test |
| FR-280-AC-16 | A pair whose document is missing, changed in any one member, invalid, or repeats a member is not accepted, and so is each document that breaks one FR-061 reader rule. A `pass` entry of such a pair leaves the criterion unhealthy, a `fail` entry stays an open violation, and the audit names the suite, the timestamp and the error. A document without its run stops the audit and the matrix. | Test |
| FR-280-AC-17 | When the store refuses the write, nothing is stored, the command exits nonzero and prints the document. Recording that document with the `fsl-monitor-session` adapter writes the pair that the command would have written. A document that breaks a reader rule, or a tool version other than its `fsl_version`, is refused. | Test |
| FR-280-AC-18 | After a violation, a later `pass` of the same suite binds the criterion, and the violation is still open: the criterion is not `healthy`, the matrix shows `stale`, and the finding names the session with the violation. A later pass in another suite changes none of this. | Test |
| FR-280-AC-19 | A signed attestation as described closes exactly the sessions whose files it lists. The audit then shows who closed it, when and why, and a criterion with a later `pass` is `healthy` again. Without a later `pass` it is not. | Test |
| FR-280-AC-20 | A violation stays open when the attestation is unsigned, has a signer who is not admitted, lists only one of the two files, has a failing finding, has an empty note, names another criterion, or when a session file changed after it, and when no verifier is supplied. A waiver leaves it open. | Test |
| FR-280-AC-21 | Two sessions with the same violation are two open violations; closing the first leaves the second open. | Test |
| FR-280-AC-22 | `quoin evidence gc` keeps both files of every session with a violation and removes older sessions without one. | Test |
| FR-280-AC-23 | With an earlier `pass` and a newer `nothing_observed` or `incomplete` session, the binding is unchanged, the criterion is not `healthy`, and the finding names the newer session's outcome and reasons. A later `pass` makes it `healthy` again. | Test |
| FR-280-AC-24 | `monitoringSessions` has the members of the table for each outcome and is absent from a store without a session. The text shows `covered until` with the document's time, or `no covered period`. A session that ended years ago gives no finding for its age. | Test |
| FR-280-AC-25 | The example streams and result documents of the current spec-objects-security `main` are accepted and refused by the schemas Quoin was built with as that module states. | Integration |

## Dependencies

- **Upstream**: spec-objects-security
  [FR-061](ix://agent-ix/spec-objects-security/FR-061) owns the event, the result
  and their rules, and [FR-055](ix://agent-ix/spec-objects-security/FR-055) the
  log of a window; FSL [FR-644](ix://agent-ix/filament-spec-language/FR-644) and
  [FR-285](ix://agent-ix/filament-spec-language/FR-285) own the monitor request,
  summary and exit status; [FR-277](./FR-277-fsl-monitor-run-evidence.md) the
  summary checks; [FR-030](./FR-030-evidence-store.md) the store;
  [FR-032](./FR-032-evidence-auditor.md) the audit;
  [FR-116](./FR-116-owner-qualified-quire-evidence.md) the signed attestation.
