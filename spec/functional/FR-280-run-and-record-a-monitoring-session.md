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
  - target: "ix://agent-ix/quoin/FR-036"
    type: depends_on
  - target: "ix://agent-ix/quoin/FR-116"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-061"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-055"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-063"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-064"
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

A session reads one of two records. An access session reads the events of FR-061
about access to records. A sink-write session reads the events of
[FR-063](ix://agent-ix/spec-objects-security/FR-063) about writes to data sinks,
under a rule that [FR-281](./FR-281-write-a-monitor-rule-from-a-flow-report.md)
writes. Everything here holds for both, except where The record of a session says
otherwise.

## Inputs

`quoin evidence monitor` takes:

| Argument | Meaning |
| --- | --- |
| `--suite <suite>` | The suite that holds the sessions of one source, one rule and one criterion, and nothing else. |
| `--source <name>` | The source, from the configuration of the deployment. An event of another source is refused. |
| `--request <file>` | The `fsl monitor` request. It names the rule file. |
| `--discharges <id>` | The criterion the rule checks. Exactly one. |
| `--record <record>` | What the events state: `access` (default) or `sink-write`. |
| `--input <file>` | A file of numbered events. Without it, or with `-`, events come from stdin. |
| `--join` | The stream was already running: the session begins after the next window close received. Not allowed with a file. |
| `--from <time>`, `--to <time>` | The period asked for. Both or neither; stdin requires both. |
| `--grace <seconds>` | How long to wait for the window close that reaches `--to`. Default 300. Only for stdin. |
| `--fsl <path>` | The `fsl` executable. Without it, `fsl` is looked up on `PATH`. |

`--repo`, `--module` and `--json` mean what they mean for
`quoin evidence record`. The timestamp of the record is the time at which the
session ended, by Quoin's own clock. It cannot be given.

With `--join`, `--from` has to be late enough that a window close arrives before
it. Otherwise the first window opens after `--from`, which is a `stream_cut`.

## Outputs

- `spec/evidence/runs/<suite>/<timestamp>.json` with exactly one entry, and
  `spec/evidence/analysis-reports/<suite>/<timestamp>.json` with the result
  document in canonical JSON, both under the same key
  ([FR-030](./FR-030-evidence-store.md)).
- A summary on stdout: the outcome, its reasons, the period, `covered until`,
  and the counts of windows, events, subject events, gaps and violations. With
  `--json`, the two record paths and the document.
- Beside the result, each kind of subject event of which a window close states
  another number than was received, although every event of the window was
  received: the kind, the first such window close with both numbers, and how many
  windows there are. The document has no member for it. With `--json` it is the
  member `differing_kinds` beside the document, absent when there is none.
- One line on stderr for each window with a violation, as soon as the monitor
  reports it: the number of the window close and of the event, and nothing else.
  A violation is then known also when the session is never recorded.
- Exit code 0 for a recorded `pass` and 1 for every other recorded outcome. A
  refusal has the exit code that `quoin evidence record` gives it, and records
  nothing.

## Behavior

### The record of a session

The record says which event schema a session reads, which events the rule is about,
and where a window close states their number. It is fixed before the first event.

| `--record` | Event | Subject event | Stated number | Window close |
| --- | --- | --- | --- | --- |
| `access` | `numbered-monitor-event/v1` | An access, kind 0 | `window.accesses` | Kind 2 |
| `sink-write` | `numbered-sink-event/v1` | A write of a kind that the clause name of the rule states | The count in `window.writes` for each of these kinds | Kind 0 |

- The two records SHALL differ in this table and in nothing else. The rules for
  what is received, for windows, gaps, coverage, limits, storing, closing and the
  state of a suite are one implementation.
- For `sink-write` the kinds SHALL come from the clause name in the request,
  through the function of
  [FR-064](ix://agent-ix/spec-objects-security/FR-064) that reads them. Quoin
  reads no FSL.
- For `sink-write` the number of received writes SHALL be compared with the stated
  number for each kind of the rule by itself. One prompt less and one tool call
  more than stated is a `window_mismatch`, and the window is not run, although the
  totals in the document are equal. The counts for the other kinds are not
  compared.
- An event of the other record breaks the event schema of the session and is
  `event_refused`. So a session with the wrong `--record` is `incomplete` and
  never a `pass` or `nothing_observed`.
- When the clause of a request names other kinds than the rule file, `fsl` finds
  no clause of that name. Each window that is run is then a `monitor_failed`.

### Before the first event

- The command SHALL refuse, before it reads an event or starts the monitor:
  - a criterion that no requirement states;
  - a request that is not `native-monitor/1`, names a further source file or a
    model file, does not have exactly one clause, or has an `authority` or
    `identity` that the result schema does not accept;
  - a rule file or request that cannot be read;
  - with `--record sink-write`, a clause whose name does not state the kinds of
    the rule. The writes that the rule is about would be unknown;
  - an `fsl` that cannot be started, or whose version is not three numbers with
    points between them, as FR-061 requires. `0.4.0-rc.1` is refused;
  - a source name that the event schema does not accept;
  - no `--discharges` or more than one;
  - `--from` without `--to` or the reverse, neither of them on stdin, `--to`
    before `--from`, and `--join` with a file;
  - a suite with a run file that cannot be read, with a run or scan that is no
    monitoring session, or with a session of another source, rule `authority`,
    `identity`, clause or criterion. Every run of the suite is checked, not only
    the newest.
- A session whose document is missing or damaged does not stop new sessions of
  its suite, because the monitoring has to go on. It keeps the criterion
  unhealthy until it is repaired (see Storing and reading back).
- `quoin evidence record` SHALL refuse, before it writes anything, a run or scan
  that is no monitoring session for a suite that holds one. With the
  `fsl-monitor-session` adapter it SHALL refuse what the last item of the list
  above refuses.
- A request with several clauses is refused with a message that asks for one
  request for each clause. FR-061 gives one result for each clause, and one
  store key holds one document.
- The tool identity of the run SHALL be `fsl monitor <version>` with the exact
  version the executable printed. `fsl_version` of the document is the same.

### Reading events

- The command SHALL judge a window when its close arrives, without waiting for
  the end of the stream.
- A session with a period asked for SHALL end at the first window close received
  whose `time` is not before `--to`, from a file as from stdin. What follows is
  not judged and not counted. When a file goes on after that close, the summary
  SHALL say so.
- A session on a file without a period SHALL end at the end of the file.
- A session SHALL also end at the end of input; at an interrupt, terminate or
  hang-up signal; at the limit of lines below; and on stdin at the end of the
  grace on Quoin's own clock. The grace counts from `--to`, or from the
  beginning of the session when `--to` had already passed then. So a source that
  stops sending, but keeps the stream open, always ends the session.
- Every line that Quoin received before that end SHALL be judged before the
  session is recorded, whichever of these ended it. Only `rule_changed` and a
  second signal keep a window that may be run from being run.
- The first signal SHALL stop the reading. A second signal SHALL stop the monitor
  that is running and start no other, which is a `monitor_failed`. The record can
  take as long as the windows received before the first signal need, so a service
  manager needs a stop time that allows for it.
- Quoin holds only a few lines that wait for the monitor. When the monitor is
  slower than the source, Quoin reads no further and the source waits on the
  pipe.
- A line that is not exactly one JSON object in valid UTF-8 is a damaged line
  (`event_refused`): an empty line, a last line without a line break that is not
  a whole event, an object that repeats a member, and an unpaired surrogate such
  as `\ud800` in any member. So is a line with a `time` that names no real
  instant or has second 60, or with an integer written with a fraction or an
  exponent, such as `41.0`, or as `-0`. The line break after the last line does
  not make an empty line.
- A refused window close is a lost one. It cuts the stream (`stream_cut`) only
  when events of its window were received and no close after them. As the only
  line it gives `no_window` without `stream_cut`, and as the first line it makes
  no gap.
- For the same events received and the same period asked for, the result SHALL be
  the same from stdin and from a file. Quoin's clock enters the result only where
  FR-061 says so: when no window close was received and no period was asked for.

### Running the monitor

- Only `fsl monitor` SHALL decide whether a rule holds in a window. No other
  part of Quoin, its tests included, evaluates a rule.
- This command SHALL be the only part of Quoin that starts `fsl`, which
  [FR-036](./FR-036-architecture-conformance.md) lists for it. It finds `fsl` on
  `PATH`, or where `--fsl` says.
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
  that no limit caused, prints no single valid summary, has a
  `refused` count other than 0 or a wrong `records` count, or has an exit status
  that differs from the one FR-285 gives its category.
- After each run, and once more when the session ends, the command SHALL compare
  the rule file and the request with the digests read at the start. After a
  difference it SHALL give the reason `rule_changed`, SHALL NOT use the verdict
  of that run, and SHALL NOT start another run. A live session ends there. A
  session on a file still reads on to where it would have ended, for its counts.

### Limits

Hostile or endless input SHALL NOT make the command use unbounded memory, and a
session on stdin SHALL NOT wait for input without an end. The time that a session
can take after its last line is at most the time limit of one run for each window
that still waits. A limit never leads to a `pass` or a `nothing_observed`.

| Limit | Value | When it is reached |
| --- | --- | --- |
| Length of one line | 64 KiB | The rest of the line is skipped without being kept: `event_refused`. |
| Events in one window | 1,000 | The window is not run: `verdict_undecided`. |
| Time of one monitor run | 60 seconds | The run is stopped: `verdict_undecided`. |
| Output of one monitor run | 4 MiB | The run is stopped: `verdict_undecided`. |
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
  quote the value. An error about a stored document names its path, the member
  and the rule it breaks, and SHALL NOT quote a value either.

### The run entry

| Outcome | Symbol | Entry outcome |
| --- | --- | --- |
| `pass` | `fsl-monitor-session:<source>:<clause>` | `pass` |
| `nothing_observed`, `incomplete` | `fsl-monitor-session:<source>:<clause>` | `skip` |
| `violation` | `fsl-monitor-session:<source>:<clause>@<timestamp>` | `fail` |

- The entry SHALL carry the criterion id as its one trace id, and in `config` the
  members `session_outcome` and `session_digest`, the SHA-256 digest of the
  document's stored bytes.
- When Quoin read the events itself, `config` SHALL also have
  `session_events_digest` and `session_events_lines`. See Which events a session
  judged.
- The `schemaVersion` of the run SHALL be 2. Every other run keeps 1, and a
  reader SHALL refuse a session with 1 and any other run with 2. See Older
  versions of Quoin.
- Only `pass` binds a criterion. `nothing_observed` and `incomplete` never bind
  and are no failure.
- A violation has its own symbol in each session. No later run passes that
  symbol, so no later clean session supersedes the failure under
  FR-032-AC-25. Two sessions with a violation are two failures, also when both
  break the rule in the same way.

### Which events a session judged

The result document holds counts, times and event numbers. Two streams that differ
only in other members, such as an actor, a category or a provider, can give the same
document. The run therefore says which lines were judged:

- `session_events_digest` is the SHA-256 digest of the lines that the session took,
  in their order, each followed by one line feed, as 64 lower-case hexadecimal
  digits. `session_events_lines` is the number of those lines as a decimal number.
- The session SHALL take every line that it receives until it ends, also a line that
  it refuses, a repeated event and the window close that ends it. A line after its
  end is not taken. With `--join`, the lines up to and including the window close
  after which the session begins are not taken. Such a run does not yet say where it
  begins, so a reader that has an earlier part of the stream may be unable to match it.
- Only a line feed ends a line. A carriage return before it belongs to the line and is
  in the digest.
- A last line without a line feed counts as if it had one when the input ends there.
  So for a file that the session read to its end, the digest is that of the file, with
  a line feed added when the last line has none. When the command stops reading before
  the end of the input, as after a signal or at the end of the grace, the beginning of
  a line that has not ended is not taken.
- A line over the limit of its length is not kept, so its content cannot be in the
  digest. In its place the digest SHALL take one byte more than that limit, each with
  the value 0, and the line feed. No line that was read is that long, so the digest
  is not that of a stream without such a line. Two streams that differ only in the
  content of such lines have the same digest. Such a session always has the reason
  `event_refused`.
- An input that broke off with a read error counts as an empty line there.
- The digest and the number SHALL come from the session rules (FR-280-CON-1), so
  that whoever replays events through them gets both from the same code.
- `quoin evidence record` of a session document has no events. The run that it
  writes SHALL have neither member, and nothing else in it SHALL differ. Recording
  the document of a stored session again changes nothing, also when the stored run
  has both members.
- A record of another adapter that states the two values SHALL be refused.
- A reader SHALL give both values with the session and SHALL accept a run without
  them. It SHALL NOT accept a run with only one of them, or with one that does not
  have the form above. Each window close and each event of a window that was seen is a
  line of its own. A reader SHALL therefore NOT accept a number of lines below the sum
  of `windows` and `events.seen` in the document, and the store SHALL refuse to write
  one. The two members change no outcome, no state of a suite and no
  finding of a session that is accepted.

The digest is no secret and does not hide the events: whoever knows all of a stream
but one name can test a name against it.

### Storing and reading back

- Run and document SHALL be written as one pair. The document SHALL be written
  first, so that a crash between the two leaves the case that stops the audit.
- When the store refuses the write, the command SHALL say that nothing was
  recorded and print the document, so that it is not lost.
- `quoin evidence record --adapter fsl-monitor-session` with a session document,
  its suite, criterion and timestamp SHALL write the same pair, except for the two
  members about the events, which the document does not hold, and SHALL
  complete a pair of which only the document exists, when that has the same
  bytes. The refusal of a document without its run SHALL name this command and
  the timestamp to give.
- A reader SHALL accept a session only when run and document can be read, the
  document has no repeated member, is valid under its schema, keeps the rules
  that FR-061 says a schema does not enforce, has the digest in the entry, and
  gives exactly the stored entry when the entry is made again from it and from
  the two members about the events, where the entry has them.
- A session recorded a **violation** when its document or its entry says so.
  Changing one of the two files hides nothing.
- A damaged session SHALL never look better than a sound one. When a run or a
  document is not accepted, the report SHALL name the suite, the timestamp and
  what is wrong, and:
  - the criterion of the suite is not `healthy`, where the entry or another
    session of the suite says which criterion that is;
  - `quoin evidence audit` stops, as `quoin matrix` does, where nothing says it.
- A session that names a criterion which no requirement states SHALL stop
  `quoin evidence audit` and `quoin matrix`. The message names the suite, the
  timestamp and the id. Otherwise a violation would vanish with a criterion that
  was renamed or removed, or with a changed id in the run.
- A run that cannot be read counts as a session when its suite holds a session,
  or when a document lies beside it that is a session document or cannot be read.
  Any other unreadable run is treated as before (FR-030-AC-29).
- A session document without its run SHALL always stop `quoin evidence audit` and
  `quoin matrix`, because the missing run may have been a violation. A person
  repairs it with the command above, or takes both files back from the history of
  the repository.
- `quoin evidence gc` SHALL keep, with both files, every session that recorded a
  violation, closed or not, the newest session of a suite by covered period and
  the newest by timestamp. It SHALL delete nothing of a suite that holds a
  session which is not accepted, and no session with a file that an Inspection
  attestation in the store lists. `gc` checks no signature, so this holds for
  every attestation in the store. When one cannot be read, `gc` SHALL delete no
  session.
- `quoin evidence gc` SHALL delete nothing of a suite whose sessions name more
  than one criterion, which only a merge of branches can make. Such a suite takes
  no further session. A person leaves that state by removing the session files
  about one of the criteria in a commit, together with the binding of that
  criterion to the suite in `bindings.json`, and by recording its further
  sessions in a suite of its own. While that binding stays, the criterion has the
  finding `stale-evidence` (see The state of a suite).

### The state of a suite

A criterion has a suite of sessions when a session in it names the criterion. A
binding to a suite of sessions SHALL count for a criterion only when a session in
that suite names the criterion, whatever else is in the suite. A criterion with a
binding that does not count SHALL NOT be `healthy`, because those sessions say
nothing about it.

The same holds for a binding that a session made, when its suite holds no session
any more, also when an ordinary run took the place of the sessions. A session made
the binding when a symbol in it begins with `fsl-monitor-session:`. Only a person
takes such a binding out of `bindings.json`.

The state of a suite is **good** when all of these hold:

- every session in it is accepted, except a violation without a document that a
  person has closed (see Closing a violation);
- no violation in it is open;
- its newest session by covered period is a `pass`. That is the session with the
  latest `period.end`, among those the latest `period.start`, and among those the
  latest timestamp;
- its newest session by timestamp is a `pass`;
- the `period.end` of its newest session by covered period is after that of every
  session that recorded a violation. For a violation whose document cannot be
  read, the timestamp of the record takes the place of `period.end`.

In this state, a `pass` whose `period.end` lies more than 300 seconds after the
timestamp of its record does not count as a pass: it states something about a
time that had not come yet. It is still the newest session when it is, and the
finding says why it does not count.

A criterion with suites of sessions SHALL be `healthy` only when each of them is
in a good state. This holds whatever any other suite says and whether or not a
session ever bound the criterion. The two orders cover an older period that is
recorded later and a clock that was wrong when a session was recorded. The newest
session is always the newest session, never the newest run, should another run be
in the suite.

A session that lies far in the future, through a wrong clock or a mistaken `--to`,
stays the newest until a session reaches further. So does a session on a file
without any window close, whose period is the time of its recording: for an
archive, a correct second session ends earlier than that. The rule errs on this
side on purpose. A person who has established the mistake can remove both files
of the session in a commit, which the history of the repository keeps.

A source that was switched off leaves its criterion not `healthy` when its suite
is not in a good state, also when another suite is, because nobody monitors that
source any more. Quoin has no record that says that a suite no longer speaks for
the criterion. A person who has decided so removes the files of all its sessions
in a commit, as for a session with a wrong clock, together with the bindings to
the suite in `bindings.json`. While such a binding stays, the criterion has the
finding `stale-evidence`, because the suite holds no session. Without the
binding Quoin does not detect such a removal, and it takes violations out of the
state too, so the commit deserves a review.

Every reader that can call a criterion passed or qualified SHALL use this one
state: the audit, the matrix, the in-toto export
([FR-185](./FR-185-in-toto-test-result-export.md)) and the qualification of acts
([FR-116](./FR-116-owner-qualified-quire-evidence.md)).

A criterion that no session names, and that has no binding to a suite of sessions
and none that a session made, is judged as before.

### Closing a violation

A recorded violation stays open until a person closes it. A later pass does not
close it, and neither does time.

- A person closes a violation with a signed Inspection attestation
  (`quoin.inspection-attestation/v1`,
  [FR-116](./FR-116-owner-qualified-quire-evidence.md)) for the criterion. It is a
  **closing attestation** when the material of its target lists files of
  monitoring sessions and nothing else. Any other inspection is judged as an
  ordinary inspection and closes nothing, also when it lists such files.
- The material SHALL list both files of each session it closes. When the
  document of a session is missing, the run file alone closes it, because the
  events are gone and the pair cannot be completed. This holds only when the
  document was already missing in the commit that introduced the attestation:
  nobody examined a document that was removed after it. When the document is
  found again, the violation is open until an attestation lists both. A damaged
  document that the history of the repository does not hold is removed first.
- The target has at least one question, each finding is `pass`, and each has a
  note that says why the violation can be closed. The signer of the commit that
  introduced the file is who closed it, and the time of that commit is when.
- The attestation SHALL close the violation only when that commit is admitted
  under the trusted signers file and the files it lists are still the ones that
  were examined. When no attestation closes a violation, the report SHALL say of
  each one that lists a file of the session why it does not. A correct attestation
  beside a faulty older one needs that, when only the checkout keeps it from
  closing.
- A reader that cannot check this SHALL show the violation as open: without a
  signature verifier, in a checkout without the whole history of the repository,
  and when the attestation is not in the store any more. For a checkout without
  the whole history, as a shallow clone, the report SHALL name the remedy,
  `git fetch --unshallow` or `fetch-depth: 0` in a workflow. With a verifier and
  the whole history, removing a signed attestation in a commit that no admitted
  signer made stops the matrix (FR-116-AC-21). It stops the audit only while the
  store still holds a session: without one the audit reads no attestation, and
  says nothing.
- One attestation closes the sessions it lists and no other. A violation in
  another suite or a later session needs its own. The files of one target are
  compared together: a change to one listed session opens every session of that
  target again.
- Closing is not evidence that the rule holds. It binds nothing and qualifies
  nothing. The criterion needs a later `pass`: the state of the suite is good
  again only when a session whose period ends after that of the violation passed.
  Until then the audit and the matrix SHALL say that the violation is closed and
  that no later period has passed.
- A waiver does not close a violation, because it names no session.

### What the audit and the matrix show

- `quoin evidence audit --json` SHALL have the member `monitoringSessions` when
  the store holds a session: for each suite its newest session by covered period
  and by timestamp, every session that recorded a violation and every session that
  is not accepted, each once, in suite and timestamp order. Each item has:

| Member | Value |
| --- | --- |
| `obligation` | The criterion. |
| `suite`, `timestamp` | The key of the record. |
| `session` | The result document, unchanged. Absent when it is not accepted. |
| `violation` | Only for a session that recorded one: `state` (`open` or `closed`), and for a closed one `closed_by`, `closed_at`, `record` and `notes`. |
| `error` | Why the session is not accepted, and why each attestation that lists it does not close it, one line for each. Absent otherwise. |

- The text report SHALL have a section `Monitoring sessions` with one line for
  each item, and below it one for each reason in `error`. The line of an item has
  the criterion, the suite, the wording below, and `covered until <time>`, or
  `no covered period` when `covered_until` equals `period.start`.

| Outcome | Wording |
| --- | --- |
| `pass` | `held in every window` |
| `nothing_observed` | `nothing observed that the rule is about` |
| `incomplete` | `incomplete: <reasons>` |
| `violation` | `violation, open` or `violation, closed by <signer> on <date>` |

- The wording is the same for both records. The document does not name its record,
  so the audit cannot choose words by it.
- When a suite of sessions keeps the criterion from being healthy and the
  criterion is bound by any suite, the first of these that applies over all its
  suites of sessions and all its bindings to one SHALL decide its finding, before
  the audit looks at anything else that is bound
  ([FR-032](./FR-032-evidence-auditor.md)):

| State | Finding | In the matrix |
| --- | --- | --- |
| A violation is open | `stale-evidence`, `cause` `failed-run` | `stale` |
| A session is not accepted, and is no closed violation without a document | `stale-evidence`, `cause` `missing-run` | `stale` |
| A binding to a suite of sessions, or one that a session made, does not count, because no session in the suite names the criterion | `stale-evidence`, `cause` `missing-run` | `stale` |
| A newest session is not a `pass` or does not count as one, or a closed violation, with or without its document, has no later `pass` | `vacuous-evidence` | `suspect` |

- The finding SHALL name each session that keeps a suite from a good state, with
  its suite, timestamp, outcome and reasons. For a binding that does not count it
  SHALL name the suite, the timestamp of its newest session and the criteria that
  its sessions name, or say that the suite holds no session.
- A session is no result of a test function, so an inspection for mocks
  ([FR-032](./FR-032-evidence-auditor.md)) has no test of it to read. The audit SHALL
  ask for one inspection record of a suite of sessions, and a later session SHALL
  NOT outdate it. Without a record the check `mocked-confirmation` is not
  evaluated, and the criterion is not `healthy`. A session SHALL NOT answer for a test that was not
  inspected in another suite of the criterion.
- A criterion without a binding keeps its `undischarged` finding, which SHALL
  name the same sessions. A session that is not a `pass` never binds, in the
  matrix neither.
- `covered until` is information. No age limit applies to it.

### What stays undetected

- A change of the rule file that was undone before the next comparison.
- An `fsl` executable that was replaced during a session. The record names the
  version it had at the start.
- A session that was killed so that it could run no more code, or lost with the
  power. No record is written, and nothing in the store says that it was started.
  What it had found by then is only on stderr.
- A session of which both files were deleted, or were replaced by an ordinary
  run. The state of the suite is that of the sessions that stay. This is also how
  a person takes a session or a whole suite out (see The state of a suite), so
  such a commit deserves a review. The history of the repository shows it. When no
  session stays, it is noticed only while the criterion is bound to the suite by a
  session, so not when none ever passed or when the binding was removed too.
- A run that cannot be read, in a suite about two criteria, when nothing else in
  the store names its criterion: no other session and no binding. The damage then
  counts only for the criteria that the other sessions name.
- A session whose run cannot be read and whose document is missing, in a suite
  without another session, when no session bound the criterion to the suite. The
  history of the repository shows it.
- A stop of the monitoring. The last `pass` stays, and `covered until` shows how
  far it reaches.
- A changed criterion id in the run of a session, when the new id is one that
  another requirement states and the first criterion has no binding to the suite,
  or another session in the suite still names it. The document does not name the
  criterion. The history of the repository shows the change.
- A `session_events_digest` that was changed to another value of the same form, a
  `session_events_lines` that was changed to another number that the document does not
  rule out, or both members removed. The store does not hold the events. A
  replay of the events shows the first two, and the history of the repository shows
  all three.
- The losses that FR-061 lists, and for writes to data sinks those that FR-063
  lists.
- A criterion that is not the one the rule checks. Quoin refuses a criterion that
  no requirement states. It cannot tell whether the named one fits the rule: that
  is the statement of the person who starts the session.
- A rule file that is older than the model it was written from. The person finds
  it with `quoin evidence monitor-rule --check` (FR-281).
- A rule about several kinds of sink of which only one was seen. The session can
  pass.

### Older versions of Quoin

Quoin 0.53 and older do not know monitoring sessions. The `schemaVersion` 2 of
their runs makes them stop instead of misreading them: `quoin matrix` and a
`quoin evidence record` into the suite refuse, `quoin evidence gc` keeps every
file of the suite, and `quoin evidence audit` gives a criterion that is bound to
the suite the finding `stale-evidence`. Two things remain, so a repository with
sessions needs a later version in every pipeline, and the release notes SHALL say
so:

- `quoin evidence audit` says nothing about a suite whose sessions never bound
  the criterion;
- a closing attestation can qualify a criterion with the declared method
  Inspection.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-280-CON-1 | The session rules are pure: they take lines, verdicts and the time of the end as inputs, and start no process, read no clock and touch no file. | Architecture | Inspection |
| FR-280-CON-2 | Quoin holds no copy of the FR-061 and FR-063 schemas, example streams or sink kinds in its own repository. | Architecture | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-280-AC-1 | The same received events and period give a byte-identical result document from stdin and from a file, for a stream with a window close, with and without events after the close that reaches `--to`. On stdin, the monitor runs on a window after its close arrives and while the stream is still open. | Test |
| FR-280-AC-2 | For every example stream of FR-061, with the recorded verdict of each window as input, the outcome, reasons, gaps, violations, counts, `covered_until` and the windows run are the expected ones. A window run without a recorded verdict, and a recorded verdict that was not asked for, each fail the test. | Test |
| FR-280-AC-3 | For every window in those streams that is run, `fsl monitor` gives the recorded verdict at the recorded event. | Integration |
| FR-280-AC-4 | A session without events, one with a sequence gap, one whose stream is cut, one with an undecided window and one whose monitor is killed are each recorded as `incomplete` with the FR-061 reason, exit 1, and bind nothing. For a session without an event that reason is `no_window` alone, also when a period was asked for. An event with second 60 or with the integer `-0` gives `event_refused`. | Test |
| FR-280-AC-5 | A violation in the first of three windows gives the outcome `violation`, a `fail` entry with the criterion's trace id and exit 1, although the later windows hold. The stderr line with its window and event number is there before the second window closes. A gap beside it adds `sequence_gap` and does not change the outcome. | Test |
| FR-280-AC-6 | A session whose closes confirm zero accesses is `nothing_observed`, exits 1 and binds nothing. The text says `nothing observed that the rule is about` and nowhere `held in every window`. | Test |
| FR-280-AC-7 | Changing the rule file, or the request, during a session gives `incomplete` with `rule_changed`. The verdict of the run after which the change is seen is not used, also when it was a violation, and no later run starts. A change after the last run is found too. | Test |
| FR-280-AC-8 | After sessions that include a refused line, a line over the limit, a failed monitor, a violation and a refused write, neither the actor and item ids of the events nor any other observation text is in a file of the store, in the printed document, in the rest of stdout or in stderr, and no other file was written. The error of the audit for a stored document with a changed text member does not hold that text. | Test |
| FR-280-AC-9 | A window close whose `time` is before its `opened` gives `window_mismatch` and a window that is not covered. The rule is still run on the window when the FR-061 run conditions hold, and a violation there is a `violation`. `period.end` is not before `period.start`. | Test |
| FR-280-AC-10 | Each limit, one over its value, gives `incomplete` with the reason in the table, and the summary names the limit. At the value itself, the line length and the number of events do not. While a line of 64 MiB without an end is read, the reader never holds more than 128 KiB of it. | Test |
| FR-280-AC-11 | With a period asked for, a session on stdin and one on a file each end at the first window close not before `--to`. A violation in a later window of the file is not in the result, and the summary says that the file goes on. When no such close arrives, a stdin session ends after the grace with `stream_cut`, also when the stream stays open and silent and when `--to` had already passed at the beginning. | Test |
| FR-280-AC-12 | An interrupt between windows records the closed windows. An interrupt inside a window is recorded as `stream_cut`. Windows received before the first signal, before the end of the grace and before the limit of lines, and still waiting for a slow monitor, are judged before the session is recorded. The first signal does not stop a monitor that is running; the second does, which is recorded as `monitor_failed`. | Test |
| FR-280-AC-13 | Each case under Before the first event is refused, starts no monitor run on a window, reads no event and leaves the store unchanged. The cases include an unreadable run that is not the newest of the suite, two criteria, `--to` alone, stdin without a period and an `fsl` of version `0.4.0-rc.1`. | Test |
| FR-280-AC-14 | Each summary category maps to the verdict in the table. A nonzero `refused`, a wrong `records` count, an exit status that does not fit the category, a second summary and a monitor that cannot start are each `monitor_failed`, and no text of the monitor is shown. | Test |
| FR-280-AC-15 | `--join` counts nothing before the first close received. Without it, the first event received begins the session. | Test |
| FR-280-AC-16 | Of a pass, an incomplete session and a violation, each of these makes the criterion unhealthy and is named with suite, timestamp and error, also when another suite passes and when a later session is a `pass`: a document that is missing, changed in any one member, invalid, or repeats a member, or that breaks one FR-061 reader rule; a run that cannot be read; and an entry of which the outcome, the symbol or the digest was changed. An entry of a violation that was changed to `pass` or `skip` is still an open violation. An unreadable run beside a session document stops the audit when no other session is in the suite. | Test |
| FR-280-AC-17 | When the store refuses the write, nothing is stored, the command exits nonzero and prints the document. Recording that document with the `fsl-monitor-session` adapter writes the pair that the command would have written, except for the two members about the events (FR-280-AC-43). A document that breaks a reader rule, or a tool version other than its `fsl_version`, is refused. A crash after the first file leaves the document alone: the audit and the matrix stop, the refusal names the repair command and the timestamp, and that command completes the pair. | Test |
| FR-280-AC-18 | After a violation, a later `pass` of the same suite binds the criterion, and the violation is still open: the criterion is not `healthy`, the matrix shows `stale`, and the finding names the session with the violation. A later pass in another suite changes none of this. The mocks of each bound suite are inspected (`quoin evidence inspect-mocks`), so nothing else keeps the criterion from being healthy. | Test |
| FR-280-AC-19 | A signed closing attestation closes exactly the sessions whose files it lists. The audit then shows who closed it, when and why. With the mocks of each bound suite inspected (`quoin evidence inspect-mocks`), the criterion is `healthy` again only with a `pass` of that suite whose period ends after that of the violation. With no later session, with a `pass` of an earlier or the same period, and with a `pass` in another suite only, it is not: the finding says that no later period has passed, and the matrix shows `suspect`. | Test |
| FR-280-AC-20 | A violation stays open when the attestation is unsigned, has a signer who is not admitted, lists only the run although the document exists, lists any file that is no session file, has a failing finding, has no question or an empty note, names another criterion, when a listed file changed after it, when no verifier is supplied, when the checkout is a shallow clone, and, for a reader that cannot notice the removal and stop on it, after the attestation itself was removed. The report gives the reason when the attestation is there, and for a shallow clone names `git fetch --unshallow` and `fetch-depth: 0`. When several attestations list the violation, it gives the reason of each, so an older one with a fault does not hide what keeps the correct one from closing. A waiver leaves it open. A violation without its document is closed by an attestation that lists the run alone when the document was already missing in the commit that introduced the attestation, and stays open when it was removed later. | Test |
| FR-280-AC-21 | Two sessions with the same violation are two open violations; closing the first leaves the second open. | Test |
| FR-280-AC-22 | `quoin evidence gc` keeps both files of every session with a violation, of the newest session by covered period and of the newest by timestamp, and removes the other sessions. The findings before and after it are the same. A session counts as a violation here when only its document or only its entry says so. From a suite with a session that is not accepted, and from one whose sessions name two criteria, it removes nothing. It removes no session that an attestation lists, and none at all when an attestation cannot be read. | Test |
| FR-280-AC-23 | With an earlier `pass` and a newer `nothing_observed` or `incomplete` session, the binding is unchanged, the criterion is not `healthy`, and the finding names the newer session with its outcome and reasons. This holds for a criterion that no source test names, for one that another suite passes, and for a suite in which no session ever passed. A later `pass` makes it `healthy` again, with the mocks of each bound suite inspected (`quoin evidence inspect-mocks`). So does removing the files of all sessions of a suite that is not in a good state together with its binding, beside another suite in a good state; while the binding stays, the finding is `stale-evidence`. | Test |
| FR-280-AC-24 | `monitoringSessions` has the members of the table for each outcome and is absent from a store without a session. The text shows `covered until` with the time of the document, or `no covered period`. A session that ended years ago gives no finding for its age. | Test |
| FR-280-AC-25 | The test drives every sequence of up to four steps over two suites of sessions through the pure function that gives the state of a suite. The steps are a session of each outcome with a later, the same or an earlier period, recorded in or out of order and with a clock that was wrong; a damaged run or document; a closing; and the removal that `gc` makes. It gives both suites a good state if and only if every rule under The state of a suite holds, which the test states separately from the code. A small named selection of sequences, with at least one of each kind and with a run of a test suite, runs through a store on disk with signed commits, and the audit and the matrix agree with the function. Only the first part is exhaustive. | Test |
| FR-280-AC-26 | After an incomplete session, a session over an older period that is recorded later and passes leaves the criterion not `healthy`. So does a `pass` with a later timestamp but an earlier period, and a `pass` with the latest period but an earlier timestamp than an incomplete one. A `pass` whose period ends more than 300 seconds after its timestamp does not count, and the finding says why; at 300 seconds it does. After a `pass` to 2099 and an incomplete session to 31 January, a `pass` to 5 January that is recorded last leaves the criterion not `healthy`. So it does after a `pass` to 2099 and a closed violation to 31 January. | Test |
| FR-280-AC-27 | `quoin evidence record` refuses a run and a scan for a suite that holds a session, and a session for a suite that holds another run or scan, or a session of another source, rule or criterion. The store is unchanged. | Test |
| FR-280-AC-28 | The run of a session has `schemaVersion` 2, and that of an ordinary run stays 1. A session with 1 and an ordinary run with 2 are refused by every reader. The run reader of Quoin 0.53, whose check accepts only 1, refuses it. | Test |
| FR-280-AC-29 | A criterion that is bound to a suite whose sessions name only another criterion is not `healthy`, although every session of the suite passed. The audit gives `stale-evidence` with `cause` `missing-run`, and the finding names the suite, its newest session and the criterion that the sessions name. The matrix shows `stale`, and the in-toto export has the criterion in `failedTests`. This holds beside another suite that passes for the criterion, and after a person removed the session files about one of two criteria of a suite and left its binding. Without that binding, and for the criterion that the sessions name, nothing changes. A binding that a session made gives the same finding after the removal of all session files of its suite, also beside a later ordinary run of that suite that passes for the criterion; recording that run leaves the binding in place. | Test |
| FR-280-AC-30 | A session that names a criterion which no requirement states stops the audit and the matrix, also when it is a `pass`, and the message names the suite, the timestamp and the id. | Test |
| FR-280-AC-31 | A criterion that only a suite of sessions with a `pass` is bound to has the check `mocked-confirmation` under `unevaluated`, and is not `healthy`, until `quoin evidence inspect-mocks` has a record of the suite. The record names no test, also when a source file uses a stand-in. A later `pass` of the suite leaves the criterion `healthy` without a new inspection. With a test of another suite of the criterion that was not inspected, the check is unevaluated for that suite alone, and the criterion is not `healthy`. | Test |
| FR-280-AC-32 | With `--record sink-write`, for every example stream of sink events, with the recorded verdict of each window as input, the outcome, reasons, gaps, violations, counts, `covered_until`, the windows run, the exit code, the entry and the binding are the expected ones. A stream with writes only of kinds that the rule is not about gives `nothing_observed`, exit 1 and no binding. | Test |
| FR-280-AC-33 | For every window in those streams that is run, `fsl monitor` gives the recorded verdict at the recorded event, and the command with that `fsl` comes to the expected outcome. | Integration |
| FR-280-AC-34 | A window close that states a prompt as a tool call, with equal totals, gives `incomplete` with `window_mismatch`; the window is not run, `subjects` has `expected` equal to `seen`, and the output names both kinds with the window close and their numbers, as text and with `--json`. One write too many or too few of one kind of the rule names that kind. A wrong count of a kind that the rule is not about gives the result of the correct stream and names nothing. | Test |
| FR-280-AC-35 | A stream of accesses with `--record sink-write`, and a stream of sink writes with `--record access` or without the argument, give `incomplete` with every event refused, run no window and bind nothing. | Test |
| FR-280-AC-36 | With `--record sink-write`, a clause name without `_kinds_`, with nothing after it, or with `0`, `9`, `65`, `55` or `56x` after it is refused before the first event, and the store is unchanged. | Test |
| FR-280-AC-37 | For the same sink events and period, the document from stdin and from a file is the same, for a `pass` and for a `violation`. A `--discharges` id that no requirement states is refused before a sink event is read. | Test |
| FR-280-AC-38 | After a sink-write session with a violation, `quoin evidence audit --json` lists it as open under the criterion of `--discharges`, with the name of the declared rule in `rule.identity`, and the matrix does not show the criterion as passed. | Test |
| FR-280-AC-39 | `--record access` gives the same document as a command without `--record`, for a complete stream and for a violation. | Test |
| FR-280-AC-40 | With `fsl monitor`, a request whose clause names other kinds than its rule file gives `incomplete` with `monitor_failed`, for a stream that breaks the rule and for one that does not. | Integration |
| FR-280-AC-41 | Two streams that give a byte-identical result document, and differ in an actor, a sink category, a provider or a time inside a window, give different digests. The same lines give the same digest and number from stdin and from a file, with and without a line feed after the last one, and for a file the digest is the SHA-256 of its lines up to the window close that ended the session, also when its lines end with CR LF. A line that has not ended when a signal stops the session is not taken. A refused line, an empty line and a repeated event change digest and number. A line after the end of the session, a line over the limit of lines and, with `--join`, a line before the session begins change neither. | Test |
| FR-280-AC-42 | A line over the length limit gives the same digest whether the reader skipped it or handed it over, and another one than the stream without it, with an empty line in its place and with a line at the limit in its place. | Test |
| FR-280-AC-43 | The run that `quoin evidence monitor` writes has both members, and a reader gives them as a digest and a number. A run that `quoin evidence record` writes has neither and is accepted. Recording the document of a stored session again leaves its run as it is. A record of another adapter that states the two values is refused, and nothing is stored. | Test |
| FR-280-AC-44 | A run with only one of the two members, with a digest of another length, in upper case or with another character, or with a number that is empty, signed, has a leading zero, a fraction or another character, or is over 2^53 - 1, is not accepted. Neither is one with fewer lines than the window closes and seen events of the document, and the store does not write it. The error names the member and quotes no value. For a run that is accepted, the audit, the matrix and the binding are those of the run without the two members. | Test |
| FR-280-AC-45 | With `fsl monitor`, two streams of sink writes with the same verdicts that differ in one provider are recorded with byte-identical documents and different digests. | Integration |

## Dependencies

- **Upstream**: spec-objects-security
  [FR-061](ix://agent-ix/spec-objects-security/FR-061) owns the event, the result
  and their rules, and [FR-055](ix://agent-ix/spec-objects-security/FR-055) the
  log of a window, [FR-063](ix://agent-ix/spec-objects-security/FR-063) the sink
  event and [FR-064](ix://agent-ix/spec-objects-security/FR-064) the kinds in a
  clause name; FSL [FR-644](ix://agent-ix/filament-spec-language/FR-644) and
  [FR-285](ix://agent-ix/filament-spec-language/FR-285) own the monitor request,
  summary and exit status; [FR-277](./FR-277-fsl-monitor-run-evidence.md) the
  summary checks; [FR-030](./FR-030-evidence-store.md) the store;
  [FR-032](./FR-032-evidence-auditor.md) the audit;
  [FR-036](./FR-036-architecture-conformance.md) the executables that Quoin
  starts;
  [FR-116](./FR-116-owner-qualified-quire-evidence.md) the signed attestation.
- **Related**: [FR-281](./FR-281-write-a-monitor-rule-from-a-flow-report.md) writes
  the rule of a sink-write session.
