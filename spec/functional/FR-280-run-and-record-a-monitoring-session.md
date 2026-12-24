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
`monitoring-session-result/v2` document of spec-objects-security
[FR-061](ix://agent-ix/spec-objects-security/FR-061).

[FR-277](./FR-277-fsl-monitor-run-evidence.md) records one finished log that a
person supplies, and stays as it is. A session differs in two ways. Quoin runs
the monitor itself, and the record says what the session covered, so that
silence is not read as compliance.

FR-061 owns the event, the result document, and the rules for what is received,
which windows are run, what is covered and which outcome applies. Quoin follows
those rules as written. This requirement states only what FR-061 leaves to the
tool.

A session reads one of three records. An access session reads the events of FR-061
about access to records. A sink-write session reads the events of
[FR-063](ix://agent-ix/spec-objects-security/FR-063) about writes to data sinks,
under a rule that [FR-281](./FR-281-write-a-monitor-rule-from-a-flow-report.md)
writes. Everything here holds for both, except where The record of a session says
otherwise. A reading session reads the events of
[FR-067](ix://agent-ix/spec-objects-security/FR-067) and is stated in
[FR-292](./FR-292-record-a-session-of-readings.md).

## Inputs

`quoin evidence monitor` takes:

| Argument | Meaning |
| --- | --- |
| `--suite <suite>` | The suite that holds the sessions of one source, one rule and one criterion, and nothing else. |
| `--source <name>` | The source, from the configuration of the deployment. An event of another source is refused. |
| `--request <file>` | The `fsl monitor` request. It names the rule file. |
| `--discharges <id>` | The criterion the rule checks. Exactly one. |
| `--record <record>` | What the events state: `access` (default), `sink-write` or `reading`. |
| `--input <file>` | A file of numbered events. Without it, or with `-`, events come from stdin. |
| `--join` | The stream was already running: the session begins after the next window close received. Not allowed with a file. |
| `--from <time>`, `--to <time>` | The period asked for. Both or neither; stdin requires both. |
| `--grace <seconds>` | How long to wait for the window close that reaches `--to`. Default 300. Only for stdin. |
| `--replaces-rule <sha256>` | The digest of a rule file or of a request that the one of this session replaces. It can be given more than once. See Another version of the rule. |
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
  the counts of windows, events, subject events, gaps and violations, how many of
  the subject events the rule had to check, how many accesses have no category, the
  rule with its clause and both digests, and what the suite lost before this session.
  With `--json`, the two record paths, the document and the member `series` of the
  suite, as in What the audit and the matrix show.
- Beside the result, each kind of subject event of which a window close states
  another number than was received, although every event of the window was
  received: the kind, the first such window close with both numbers, and how many
  windows there are. The document has no member for it. With `--json` it is the
  member `differing_kinds` beside the document, absent when there is none.
- One line on stderr for each window with a violation: the number of the window
  close and of the event, and nothing else about the event. The session is in the
  store by then, or the line says that it is not (see The record of a session that
  has not ended).
- Exit code 0 for a recorded `pass` in which the rule had something to check, and 1
  for every other recorded session. The exit code speaks of this session alone. A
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
| `reading` | `numbered-reading-event/v1` | A reading, kind 1 | `window.readings` | Kind 0 |

- An access and a sink-write session SHALL differ in this table and in nothing else.
  [FR-292](./FR-292-record-a-session-of-readings.md) states what differs for readings.
  The rules for what is received, for windows, gaps, coverage, limits, storing,
  closing and the state of a suite are one implementation.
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

### What the rule had to check

A `pass` in which the rule had nothing to check looks like one in which it held. The
rule file says in `watches` lines
([FR-064](ix://agent-ix/spec-objects-security/FR-064)) which categories its clause is
about. The function of that requirement reads them; Quoin reads no FSL.

- A subject event is **watched** when it meets every `watches` line of the clause. An
  access has the one category that it states, and a write each of its categories.
- The session SHALL count the watched events among the events that `subjects.seen`
  counts, and SHALL keep the earliest and the latest `time` of one.
- An access with an empty category is **unclassified**. The session SHALL count these
  and the summary SHALL show the number, because nobody can tell whether the rule is
  about them. Such an access is watched only by a clause that watches any category.
- A session **supports** its criterion when it is a `pass`, with at least one watched
  event. A covered write that the rule permits was watched too, and supports.
- A `pass` without a watched event keeps that outcome in its document. Its entry is
  `skip`, it binds nothing, the command exits with 1, and every text says that the rule
  had nothing to check, with the number of subject events.

### Another version of the rule

- A suite is about one source, one rule `authority` and `identity`, and one criterion.
  The clause and the digests of the rule file and of the request are the **version** of
  the rule. It may change within a suite, also with a new clause name, and a person
  states the change.
- `--replaces-rule` puts the statement into the member `replaces_rule` of the document,
  as sorted `sha256:` digests. A statement
  **covers** an earlier session when each digest of that session is either the digest
  of the same file in the later session or one that the later session says it replaces.
- A statement speaks only for sessions before it. When an old version comes back, that
  needs a statement of its own. A statement that was forgotten can be made by any later
  session.
- Two monitors may overlap while the rule changes. While the one with the old rule can
  still record, the one with the new rule keeps the option.
- Quoin does not compare two suites. A rule that was weakened in a new suite is judged
  by itself, so every text shows the clause and the digests of each suite.

### Before the first event

- The command SHALL refuse, before it reads an event or starts the monitor:
  - a criterion that no requirement states;
  - a request that is not `native-monitor/1`, names a further source file or a
    model file, does not have exactly one clause, or has an `authority` or
    `identity` that the result schema does not accept;
  - a rule file or request that cannot be read;
  - with `--record sink-write`, a clause whose name does not state the kinds of
    the rule. The writes that the rule is about would be unknown;
  - a rule file without a `watches` line for the clause, or with a damaged one
    (see What the rule had to check). For a missing line the message shows the line to
    add. Only when the rule file is the unchanged one of spec-objects-security up to
    0.30.0, it asks for a later version of that module instead, because an update of an
    adapted copy would take the changes back. When the clause name states kinds, it
    also names `quoin evidence monitor-rule`, for a rule that nobody changed by hand. A
    damaged line is shown with its number;
  - a `--replaces-rule` that is no SHA-256 digest;
  - a store in which it cannot write (see The record of a session that has not
    ended);
  - an `fsl` that cannot be started, or whose version is not three numbers with
    points between them, as FR-061 requires. `0.4.0-rc.1` is refused;
  - a source name that the event schema does not accept;
  - no `--discharges` or more than one;
  - `--from` without `--to` or the reverse, neither of them on stdin, `--to`
    before `--from`, and `--join` with a file;
  - a suite with a run file that cannot be read, with a run or scan that is no
    monitoring session, or with a session of another source, rule `authority`,
    rule `identity` or criterion. Every run of the suite is checked, not only the
    newest. Another clause and another digest are no reason to refuse, because the
    monitoring has to go on (see Another version of the rule).
- A session whose document is missing or damaged does not stop new sessions of
  its suite, because the monitoring has to go on. It keeps the criterion
  unhealthy until it is repaired (see Storing and reading back).
- `quoin evidence record` SHALL refuse, before it writes anything, a run or scan
  that is no monitoring session for a suite that holds one. With the
  `fsl-monitor-session` adapter it SHALL refuse what the last item of the list
  above refuses.
- When a session of the suite had another version of the rule and no statement covers
  it, the command SHALL say so before it reads an event, with both versions and the
  exact `--replaces-rule` options to give, and SHALL go on.
- A `--replaces-rule` that no session of the suite had gives a note and no refusal,
  because the monitor with that rule may still be running.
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

### The record of a session that has not ended

A session can be killed. A violation that only stderr held would then be lost, and two
clean sessions later the criterion would look healthy.

- After every refusal and before the first event, the command SHALL create the two
  directories of the suite, sync each directory that is new with the one that holds it,
  and write and remove a file in each. The name of that file does not end in `.json`.
- When a window is violated, the command SHALL first store the session as it stands,
  and print the line about the window after that. The record is an ordinary pair with
  its own timestamp and the outcome `violation`, and `ended` is `false` in its
  document.
- The pair SHALL be the one of a session with the same `--from` that was asked to end
  at the last window close judged so far: `period.end` is the time of that close, or
  `--from` when that is later, there is no `stream_cut` for the end, and the digest and
  the number of the lines end with the line of that close.
- At a further violation, and at the end of the session, the command SHALL write the new
  pair first and then remove the one before it. It SHALL remove no other file. A removal
  that fails is tried again at the next window close and at the end.
- When an earlier pair of the session is still there at its end, the command SHALL name
  both timestamps: on stdout, and with `--json` in a warning on stderr. The earlier pair
  is no session of its own. The last one holds every violation of it, the audit shows a
  violation for each, and one attestation that lists the files of both closes both. The
  warning about a last pair that the store refused SHALL say the same.
- A removal SHALL take the document first and then the run, and SHALL sync the directory
  after each.
- When the store does not take the pair, the line SHALL end with `not stored` and the
  reason. The command tries again at every window close and at the end, and says when it
  succeeded: `stored: window close N`.
- Before the line, the command SHALL wait at most 2 seconds for another command that
  writes in the store, and at a later window close not at all. At the end it waits as
  every other command does.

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
| `violation` | The rule does not hold. The event is the one at the position the summary names, or the window close when it names none. `fsl` does not count a line that it refused in this position. |
| `pending`, `incomplete`, `inconclusive`, `indeterminate`, `undefined` | Undecided (`verdict_undecided`). |
| Any other category | The monitor failed (`monitor_failed`). |

- A run SHALL also be `monitor_failed` when it does not start, ends by a signal
  that no limit caused, prints no single valid summary, has a
  `refused` count other than 0 or a wrong `records` count, or has an exit status
  that differs from the one FR-285 gives its category.
- A `violation` that the monitor finds beside a refused line SHALL be kept, for
  every record. The window is `monitor_failed` as well and is not covered. The
  violation SHALL name the event at the position that the summary names, counted
  without the refused lines, and the window close when
  the output does not say which line that is.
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
| `pass` with a watched event | `fsl-monitor-session:<source>:<clause>` | `pass` |
| Any other `pass` | `fsl-monitor-session:<source>:<clause>` | `skip` |
| `nothing_observed`, `incomplete` | `fsl-monitor-session:<source>:<clause>` | `skip` |
| `violation` | `fsl-monitor-session:<source>:<clause>@<timestamp>` | `fail` |

- The entry SHALL carry the criterion id as its one trace id, and in `config` the
  members `session_outcome` and `session_digest`, the SHA-256 digest of the
  document's stored bytes.
- The run SHALL hold nothing else about the session. What a session followed, what its
  rule had to check and which criterion it was recorded for are in the document, so that
  one edit of one file cannot change them without a trace.
- The `schemaVersion` of the run SHALL be 2. Every other run keeps 1, and a
  reader SHALL refuse a session with 1 and any other run with 2. See Older
  versions of Quoin.
- Only a session that supports its criterion binds it. `nothing_observed` and
  `incomplete` never bind and are no failure.
- The binding of the criterion to the suite SHALL hold exactly the symbol of that
  session, so that a clause that was replaced leaves nothing behind.
- A violation has its own symbol in each session. No later run passes that
  symbol, so no later clean session supersedes the failure under
  FR-032-AC-25. Two sessions with a violation are two failures, also when both
  break the rule in the same way.

### What the document says of the events

The counts and times of a session can be the same for two streams that differ in other
members, such as an actor, a category or a provider. Version 2 of the document therefore
also says which lines were judged, where the session stands among the others of its
suite, and what the rule had to check. FR-061 defines each member; `record` is
`numbered-monitor-event/v1` or `numbered-sink-event/v1`, and `faults` is always empty.

- `lines` SHALL have the number of the lines that the session took, and the SHA-256
  digest of them in their order, each followed by one line feed.
- The session SHALL take every line that it receives until it ends, also a line that
  it refuses, a repeated event and the window close that ends it. A line after its
  end is not taken. With `--join`, the lines up to and including the window close
  after which the session begins are not taken.
- `span` SHALL have the first number of the session and the number of the last window
  close received, when the first window opened and when the last one closed. The first
  number is that of the range of the first window whose close was received, or that of
  the first event received when the close gives no range. An event received before that
  range is of a window whose close was lost. The session then does not follow one that
  ends before that event, so what lies between is a loss and no pause. So a reader
  that has the whole stream finds the lines of a session that joined a running stream:
  they begin after the window close whose number is one below the first one.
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
- Every member SHALL come from the session rules (FR-280-CON-1), so that whoever
  replays events through them gets the same document from the same code.

The digest is no secret and does not hide the events: whoever knows all of a stream
but one name can test a name against it.

**Version 1 of the document** names no criterion and none of these members. Quoin writes
version 2 only, and SHALL read a stored document of version 1:

- its `pass` supports nothing, because nothing says what it followed or watched;
- its violation counts in full;
- it says no numbers, so the first session of version 2 after it is behind a hole, and the
  next one that follows makes that good;
- which criterion it counts for is stated under The state of a suite.

**A session over readings.** [FR-292](./FR-292-record-a-session-of-readings.md) states it.
Its document has `numbered-reading-event/v1` as its `record`.

### Storing and reading back

- Run and document SHALL be written as one pair. The document SHALL be written
  first, so that a crash between the two leaves the case that stops the audit.
- When the store refuses the write, the command SHALL say that nothing was
  recorded and print the document and the command that records it, so that nothing is
  lost.
- `quoin evidence record --adapter fsl-monitor-session` with a session document, its
  suite, criterion and timestamp SHALL write the same pair. It keeps the bytes of a
  stored document and adds no member to one. It SHALL refuse another criterion in
  `--discharges` than the document names. It SHALL complete a pair of which only the
  document exists, when that has the same bytes. The refusal of a document without its
  run SHALL name this command and the timestamp to give.
- A reader SHALL accept a session only when run and document can be read, the
  document has no repeated member, is valid under its schema, keeps the rules
  that FR-061 says a schema does not enforce, has the digest in the entry, and
  gives exactly the stored entry when the entry is made again from it.
- A reader SHALL NOT accept a session whose run names another criterion than its
  document. The error names both ids, and the session holds back both criteria.
- A reader SHALL refuse a document that no session gives: more events seen than stated,
  more violations than windows, gaps that overlap or are not in order, and a
  `covered_until` after `period.start` without a window.
- A reader SHALL refuse a document of version 2 whose members contradict each other, and
  the store SHALL refuse to write one:
  - `span` is there exactly when `windows` is not 0, and its first number is not above its
    last;
  - for `pass` and `nothing_observed`, the numbers of `span` are as many as `events.seen`
    and `windows` together, and its times reach over the `period`. Other outcomes can
    break each of these;
  - neither number of `watched` is above `subjects.seen`;
  - the two times of `watched` are there exactly when its count is not 0, and the first is
    not after the last;
  - each listed violation lies in `span`;
  - `lines.count` is not below `events.seen` and `windows` together;
  - `replaces_rule` is in alphabetical order;
  - `ended` is `false` only with the outcome `violation`.
- A session recorded a **violation** when its document or its entry says so. Changing
  the document therefore hides nothing. Neither does changing the criterion in one of the
  two files: the session then counts for every criterion of its suite.
- A damaged session SHALL never look better than a sound one. When a run or a
  document is not accepted, the report SHALL name the suite, the timestamp and
  what is wrong, and:
  - the criterion of the suite is not `healthy`, where the entry or another
    session of the suite says which criterion that is;
  - `quoin evidence audit` stops, as `quoin matrix` does, where nothing says it.
- A session that names a criterion which no requirement states SHALL stop
  `quoin evidence audit` and `quoin matrix`. The message names the suite, the
  timestamp and the id. Otherwise a violation would vanish with a criterion that
  was renamed or removed, or with a changed id. An id in a document that is not valid
  stops nothing, and holds a criterion back when it names one.
- After a criterion was renamed, its old sessions name an id that nobody states. An edit of
  the run does not help, because the document names the old id too. A person keeps the
  id, or judges the saved events again with `--input` for the new one in a new suite, and
  removes the old sessions in a commit with their binding.
- A run that cannot be read counts as a session when its suite holds a session,
  or when a document lies beside it that is a session document or cannot be read.
  Any other unreadable run is treated as before (FR-030-AC-29).
- A session document without its run SHALL always stop `quoin evidence audit` and
  `quoin matrix`, because the missing run may have been a violation. A person
  repairs it with the command above, or takes both files back from the history of
  the repository.
- `quoin evidence gc` SHALL remove no file of a suite of sessions. Whether a session
  follows another one, and what was lost between two of them, can be read only from the
  sessions themselves.
- A merge of branches can put sessions about two criteria or two subjects into one suite.
  A person leaves that state by recording the documents that do not belong there in a suite
  of their own with `quoin evidence record`, and by removing the merged copies in a commit,
  with the binding of their criterion to the suite in `bindings.json`. A violation among
  them is open in its new suite and needs a new signature. While the binding stays, the
  criterion has the finding `stale-evidence` (see The state of a suite).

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

The state is asked for one criterion and one suite. A session names a criterion when its
run or its document does. These sessions of the suite count:

| Session | Counts for |
| --- | --- |
| Accepted, with a document of version 2 | The criterion that it names |
| Accepted, version 1, a `pass` | The criterion that its run names |
| Accepted, version 1, any other outcome | Every criterion of the suite |
| Not accepted, whatever is wrong with it | Every criterion of the suite |

In the last two rows nothing confirms the criterion of the run, so a changed id would
otherwise free the first criterion from a violation. A `pass` of version 1 hides nothing.

**What was lost between two sessions.** The source numbers its events without a break, so
a number that no session received shows a loss. For two sessions with a window close:

- S **follows** P when the number before the first event of S is one from the first to the
  last number of P, and the times agree. When that number is the last of P, the first
  window of S opened when the last one of P closed, or later. A later opening is a
  **pause**: the source did not record, and no event is missing. When it is an earlier
  number of P, the two overlap, and S opened while P was still running.
- S is a **beginning** when no other session comes before it: none has a lower first
  number, and none opened earlier. For a session that does not say its numbers,
  `period.start` takes the place of the opening. A session that received nothing comes
  before none, and one without a readable document comes before every one.
- A session that received lines and no window close does not say when they were sent.
  Whenever it was recorded, it comes before S unless its document shows that it cannot:
  its period has a length and begins at the last close of S or later. Without `--from` and
  `--to` the period is the instant at which the session ended, which shows nothing. So a
  doubt is a loss that is named, and never a claim that everything was judged. Version 1
  does not give the number of the lines. There `stream_cut` or `event_refused` says that a
  session without a window close received some.
- S is **behind a hole** when it is no beginning and follows no session. The hole reaches
  from the last close before S opened to that opening, and holds the numbers between them.
  Only the sessions that come before S count for this. When each of them that had opened by
  then was still running, the hole begins or ends at the first of their last closes. When no
  number is missing there, the source began to number again. When no session with a window
  that comes before S had opened by then, the hole is at the opening of S, and nothing says
  what came before. That hole SHALL name the timestamps of the sessions that come before S,
  because each of them can have received the events. The text names three at most, and the
  number of the others.

A beginning whose document states a missing number below its first number is behind a
hole too. The close of the window that had it was lost. The hole is at the opening of S and
holds the numbers from the first missing one to the one before its first number.

A source that nobody can tell counts as another source.

The first of these that applies to a session is its fault. The **version** and the
subject in force are those of the newest session by timestamp whose document can be read.

| | Fault | The session |
| --- | --- | --- |
| 1 | Open violation | recorded a violation that no person has closed |
| 2 | Not accepted | is not accepted, except a closed violation without a document |
| 3 | Not named | is the newest of a suite that is bound to the criterion and does not name it |
| 4 | Other subject | has another source, rule `authority` or `identity` than the one in force |
| 5 | Rule not stated | has another version of the rule than the one in force, and no later session covers it |
| 6 | No later pass | recorded a violation that is closed, and the newest session by covered period does not end later. For a violation whose document cannot be read, the timestamp of the record takes the place of `period.end` |
| 7 | No pass | is one of the two newest and does not support the criterion |
| 8 | Ahead | is one of the two newest, and its `period.end` lies more than 300 seconds after the timestamp of its record |
| 9 | Behind a hole | is one of the two newest, and is behind a hole |

The two newest are the newest session by covered period, which has the latest
`period.end`, among those the latest `period.start`, and among those the latest
timestamp, and the newest session by timestamp. The state of a suite is **good** when no
session has a fault.

A hole does not keep the state from being good for ever: the next session that supports
the criterion and follows the one behind the hole makes it good, as a gap inside a session
is made good by the next one. Two sessions that overlap do so at once. The hole stays
named, and no claim for a period that it touches is allowed (see What may be claimed for a
period). Recording the missing part from saved events with `--input` fills it.

When the hole names a session that received lines and no window close, recording its file
again with `--from` and `--to` is not enough, because the first record stays in the suite.
A person who has recorded it again can remove both files of the first record in a commit,
which the history of the repository keeps.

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

### What may be claimed for a period

Whether a criterion is healthy now, and what may be said about a period, are two
questions. A report with a period SHALL ask the second one, through the one function that
answers it. A reader that has no period asks about the whole series, from the first to the
last time that a session of the suite states.

- A period begins at its start and ends before its end, and the start is before the end.
  Any other period is refused.
- A session reaches from the earliest to the latest of the times that it states: its
  first opening, its last close, `period.start` and `period.end`.
- A session **covers** the time from its first opening to `covered_until`, when that is
  after `period.start`, it is accepted, it says its numbers and it is not ahead. A session
  with `event_refused`, `sequence_conflict` or `rule_changed` covers nothing.
- A hole of which only numbers are missing has no length. It touches a period that ends or
  begins at its time or contains it, because nobody knows on which side the events belong.

The first of these that applies is the claim:

| Claim | When |
| --- | --- |
| Violation | A session with a violation, open or closed, reaches into the period, or nobody can tell when it was |
| Not complete | A hole touches the period; a part of the period is covered by no session; a session is not accepted; the suite has two subjects; two versions of the rule reach into the period and the change is not stated; or there is no session |
| Covered only | Neither of these, and not held. Whether the rule had something to check in the period is not known |
| Held | Neither of the first two, at least one session supports the criterion with its first or its last watched event in the period, and so does one for each version of the rule that reaches into it |

- With several suites the claim for the criterion is the first in this order that any of
  them has.
- The text of a claim that is not complete SHALL name what is missing, with the times and
  the numbers. For a pause it SHALL say that no event number is missing and from when to
  when the source did not record, and that every recorded session held, when that is so.
- What is **lost** is a hole, and the part of an incomplete session that no other session
  covers. A pause is not a loss.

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
- No attestation SHALL close a violation while its run and its document name two
  criteria, because nothing says for which of them a person examined it. The changed file
  is restored from the history of the repository first.
- Closing is not evidence that the rule holds. It binds nothing and qualifies
  nothing. The criterion needs a later `pass`: the state of the suite is good
  again only when a session whose period ends after that of the violation passed.
  Until then the audit and the matrix SHALL say that the violation is closed and
  that no later period has passed.
- A waiver does not close a violation, because it names no session.
- While the monitor is running, the audit shows its unfinished record as an open
  violation. The command replaces that record, so a closing that lists it closes nothing
  afterwards. A person closes a violation after the monitor has ended.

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

- `quoin evidence audit --json` SHALL have the member `monitoringSeries` beside it, with
  an item for each criterion and suite: `obligation`, `suite`, `source`, the `authority`
  and `identity` of the rule, `rules` (each version with its clause, both digests and the
  timestamp of its first session), `first_event` and `since`, `holes` (each with
  its `kind`, `from`, `to`, the `missing` numbers and the `sessions` it names), `pauses`,
  `rule_changes` (each with the timestamp of the session that states it, when one does),
  `lost`, and `claim` with the claim for the whole series and what it lacks. The `series`
  of `quoin evidence monitor --json` has the same form.
- The text report SHALL show the same under each criterion and suite, also when the
  criterion is healthy.
- `quoin matrix` SHALL name the clause and both digests of each version of the rule in
  every suite of sessions, below its table and in the member `monitoring_rules`
  ([FR-115](./FR-115-evidence-backed-test-matrix.md)), and the in-toto export those of each
  suite that a passed obligation rests on
  ([FR-185](./FR-185-in-toto-test-result-export.md)). Two suites are not compared, so a
  reader sees here that a second suite has a weaker rule.
- The first line of the text report SHALL NOT say that there is nothing to report when the
  monitoring of a healthy criterion lost something or had a violation. It says of how many
  criteria that is so, and in a sentence of its own for how many the source only paused.
- `quoin matrix` SHALL name what was lost below its table and in the member
  `monitoring_lost` ([FR-115](./FR-115-evidence-backed-test-matrix.md)). The in-toto
  export SHALL warn of a criterion with something lost
  ([FR-185](./FR-185-in-toto-test-result-export.md)). A statement names no period, so the
  whole series counts.
- The text report SHALL have a section `Monitoring sessions` with one line for
  each item, and below it one for each reason in `error`. The line of an item has
  the criterion, the suite, the wording below, and `covered until <time>`, or
  `no covered period` when `covered_until` equals `period.start`.

| Outcome | Wording |
| --- | --- |
| `pass` with a watched event | `held in every window of this session` |
| `pass` without one | `complete, but the rule had nothing to check: 0 of <n> subject events have a category that it watches` |
| `pass` of version 1 | `complete, but a document of version 1 does not say what the session followed or watched` |
| `nothing_observed` | `nothing observed that the rule is about` |
| `incomplete` | `incomplete: <reasons>` |
| `violation` | `violation, open` or `violation, closed by <signer> on <date>`, and for one that had not ended `the session did not end, is still running, or was recorded again at its end` |

- The wording is the same for access and sink-write sessions. FR-292 has the words for readings. The line of a session of version 1 also says
  that its document names no criterion.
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
| Two subjects are in one suite | `stale-evidence`, `cause` `missing-run` | `stale` |
| A change of the rule is not stated, a newest session does not support the criterion, is ahead or is behind a hole, or a closed violation, with or without its document, has no later `pass` | `vacuous-evidence` | `suspect` |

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

### What the report says of healthy

The summary of a recorded session, from `quoin evidence monitor`, SHALL end with the text
that FR-032 gives under What healthy does not establish, and its `--json` SHALL carry it
as `healthy_limits`. A reader of `healthy` needs two controls of its own: a review of the
removals from the store, and a record, outside the store, of which project, revision and
writer the evidence came from.

### What stays undetected

- A change of the rule file that was undone before the next comparison.
- An `fsl` executable that was replaced during a session. The record names the
  version it had at the start.
- A session that was killed, or lost with the power, before it found a violation. Nothing
  in the store says that it was started. The events that it had received are the hole
  before the next session.
- A violation that the store could not take, as on a full disk, in a session that was then
  killed. The line on stderr says `not stored`, and only the hole is left.
- Events before the first session of a suite. The report shows its first number.
- An older session that a person deleted. When its events are in no other session, a hole
  takes its place.
- A rule under another `identity` or in another suite. Each suite is judged by itself.
- A session that was copied from the store of another project, and a session of another
  release of the monitored system. The same holds for a whole store, also when the
  criterion there has another text. No record names the project.
- A `pass` session that was copied to a later timestamp. It keeps the `covered until` of
  the original, so it adds no covered time.
- A failing run of an ordinary suite that a person edited to pass. Nothing signs a run.
- A scan that recorded an error, on a criterion that also has a passing test. The scan
  gives no verdict (FR-034-CON-3), so the audit calls the criterion `healthy`.
- A document that was changed by hand to other values that agree with each other, when
  its digest in the run, and where needed its criterion there, were changed with it. The
  history of the repository shows it. A replay of the events shows other lines, numbers
  or counts. This includes a violation rewritten to a pass.
- A `watches` line that does not say what the clause checks, and a valid category that is
  the wrong one for an item.
- A source that begins to number again and happens to go on where a session ended, and two
  systems that send under one source name with numbers of their own.
- A session of which both files were deleted, or were replaced by an ordinary
  run. The state of the suite is that of the sessions that stay. This is also how
  a person takes a session or a whole suite out (see The state of a suite), so
  such a commit deserves a review. The history of the repository shows it. When no
  session stays, it is noticed only while the criterion is bound to the suite by a
  session, so not when none ever passed or when the binding was removed too.
- The criterion of a session of version 1 whose run cannot be read, when no other
  session and no binding of the suite names it. The damage then counts only for the
  criteria that the other sessions name.
- A session whose run cannot be read and whose document is missing, in a suite
  without another session, when no session bound the criterion to the suite. The
  history of the repository shows it.
- A stop of the monitoring. The last `pass` stays, and `covered until` shows how
  far it reaches.
- A changed criterion id in the run of a session of version 1, when the suite has no other
  session and no binding that names the first criterion. Nothing in the store names it
  then. The history of the repository shows the change.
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
| FR-280-AC-5 | A violation in the first of three windows gives the outcome `violation`, a `fail` entry with the criterion's trace id and exit 1, although the later windows hold. The stderr line with its window and event number is there before the second window closes, and the session is in the store before the line. A gap beside it adds `sequence_gap` and does not change the outcome. | Test |
| FR-280-AC-6 | A session whose closes confirm zero accesses is `nothing_observed`, exits 1 and binds nothing. The text says `nothing observed that the rule is about` and nowhere `held in every window of this session`. | Test |
| FR-280-AC-7 | Changing the rule file, or the request, during a session gives `incomplete` with `rule_changed`. The verdict of the run after which the change is seen is not used, also when it was a violation, and no later run starts. A change after the last run is found too. | Test |
| FR-280-AC-8 | After sessions that include a refused line, a line over the limit, a failed monitor, a violation and a refused write, neither the actor and item ids of the events nor any other observation text is in a file of the store, in the printed document, in the rest of stdout or in stderr, and no other file was written. The error of the audit for a stored document with a changed text member does not hold that text. | Test |
| FR-280-AC-9 | A window close whose `time` is before its `opened` gives `window_mismatch` and a window that is not covered. The rule is still run on the window when the FR-061 run conditions hold, and a violation there is a `violation`. `period.end` is not before `period.start`. A session with such a close, and with a violation in it, is accepted by a reader. | Test |
| FR-280-AC-10 | Each limit, one over its value, gives `incomplete` with the reason in the table, and the summary names the limit. At the value itself, the line length and the number of events do not. While a line of 64 MiB without an end is read, the reader never holds more than 128 KiB of it. | Test |
| FR-280-AC-11 | With a period asked for, a session on stdin and one on a file each end at the first window close not before `--to`. A violation in a later window of the file is not in the result, and the summary says that the file goes on. When no such close arrives, a stdin session ends after the grace with `stream_cut`, also when the stream stays open and silent and when `--to` had already passed at the beginning. | Test |
| FR-280-AC-12 | An interrupt between windows records the closed windows. An interrupt inside a window is recorded as `stream_cut`. Windows received before the first signal, before the end of the grace and before the limit of lines, and still waiting for a slow monitor, are judged before the session is recorded. The first signal does not stop a monitor that is running; the second does, which is recorded as `monitor_failed`. | Test |
| FR-280-AC-13 | Each case under Before the first event is refused, starts no monitor run on a window, reads no event and leaves the store unchanged. The cases include an unreadable run that is not the newest of the suite, two criteria, `--to` alone, stdin without a period and an `fsl` of version `0.4.0-rc.1`. | Test |
| FR-280-AC-14 | Each summary category maps to the verdict in the table. A nonzero `refused`, a wrong `records` count, an exit status that does not fit the category, a second summary and a monitor that cannot start are each `monitor_failed`, and no text of the monitor is shown. A violation beside a nonzero `refused` stays a violation. | Test |
| FR-280-AC-15 | `--join` counts nothing before the first close received. Without it, the first event received begins the session. | Test |
| FR-280-AC-16 | Of a pass, an incomplete session and a violation, each of these makes the criterion unhealthy and is named with suite, timestamp and error, also when another suite passes and when a later session is a `pass`: a document that is missing, changed in any one member, invalid, or repeats a member, or that breaks one FR-061 reader rule; a run that cannot be read; and an entry of which the outcome, the symbol or the digest was changed. An entry of a violation that was changed to `pass` or `skip` is still an open violation. An unreadable run beside a session document stops the audit when no other session is in the suite. | Test |
| FR-280-AC-17 | When the store refuses the write, nothing is stored, the command exits nonzero and prints the document. The command that it prints writes the pair that it would have written, byte for byte. A document that breaks a reader rule, or a tool version other than its `fsl_version`, is refused. A crash after the first file leaves the document alone: the audit and the matrix stop, the refusal names the repair command and the timestamp, and that command completes the pair. | Test |
| FR-280-AC-18 | After a violation, a later `pass` of the same suite binds the criterion, and the violation is still open: the criterion is not `healthy`, the matrix shows `stale`, and the finding names the session with the violation. A later pass in another suite changes none of this. The mocks of each bound suite are inspected (`quoin evidence inspect-mocks`), so nothing else keeps the criterion from being healthy. | Test |
| FR-280-AC-19 | A signed closing attestation closes exactly the sessions whose files it lists. The audit then shows who closed it, when and why. With the mocks of each bound suite inspected (`quoin evidence inspect-mocks`), the criterion is `healthy` again only with a `pass` of that suite whose period ends after that of the violation. With no later session, with a `pass` of an earlier or the same period, and with a `pass` in another suite only, it is not: the finding says that no later period has passed, and the matrix shows `suspect`. | Test |
| FR-280-AC-20 | A violation stays open when the attestation is unsigned, has a signer who is not admitted, lists only the run although the document exists, lists any file that is no session file, has a failing finding, has no question or an empty note, names another criterion, when the run and the document name two criteria, whichever of them it is for, when a listed file changed after it, when no verifier is supplied, when the checkout is a shallow clone, and, for a reader that cannot notice the removal and stop on it, after the attestation itself was removed. The report gives the reason when the attestation is there, and for a shallow clone names `git fetch --unshallow` and `fetch-depth: 0`. When several attestations list the violation, it gives the reason of each, so an older one with a fault does not hide what keeps the correct one from closing. A waiver leaves it open. A violation without its document is closed by an attestation that lists the run alone when the document was already missing in the commit that introduced the attestation, and stays open when it was removed later. | Test |
| FR-280-AC-21 | Two sessions with the same violation are two open violations; closing the first leaves the second open. | Test |
| FR-280-AC-22 | `quoin evidence gc` removes no file of a suite of sessions: not from a series of passes, not with a violation, a damaged session or two criteria in it, and not when no attestation lists a file. The state, the holes and the claims before and after it are the same. It still collects the runs of other suites. | Test |
| FR-280-AC-23 | With an earlier `pass` and a newer `nothing_observed` or `incomplete` session, the binding is unchanged, the criterion is not `healthy`, and the finding names the newer session with its outcome and reasons. This holds for a criterion that no source test names, for one that another suite passes, and for a suite in which no session ever passed. A later `pass` makes it `healthy` again, with the mocks of each bound suite inspected (`quoin evidence inspect-mocks`). So does removing the files of all sessions of a suite that is not in a good state together with its binding, beside another suite in a good state; while the binding stays, the finding is `stale-evidence`. | Test |
| FR-280-AC-24 | `monitoringSessions` has the members of the table for each outcome and is absent from a store without a session. The text shows `covered until` with the time of the document, or `no covered period`. A session that ended years ago gives no finding for its age. | Test |
| FR-280-AC-25 | The test drives every sequence of up to four steps over two suites of sessions through the pure function that gives the state of a suite. The steps are a session of each outcome with a later, the same or an earlier period, recorded in or out of order and with a clock that was wrong; one behind a hole; one under another version of the rule, with and without a statement; one with nothing to check; a damaged run or document; and a closing. It gives both suites a good state if and only if every rule under The state of a suite holds, which the test states separately from the code. A small named selection of sequences, with at least one of each kind and with a run of a test suite, runs through a store on disk with signed commits, and the audit and the matrix agree with the function. Only the first part is exhaustive. | Test |
| FR-280-AC-26 | After an incomplete session, a session over an older period that is recorded later and passes leaves the criterion not `healthy`. So does a `pass` with a later timestamp but an earlier period, and a `pass` with the latest period but an earlier timestamp than an incomplete one. A `pass` whose period ends more than 300 seconds after its timestamp does not count, and the finding says why; at 300 seconds it does. After a `pass` to 2099 and an incomplete session to 31 January, a `pass` to 5 January that is recorded last leaves the criterion not `healthy`. So it does after a `pass` to 2099 and a closed violation to 31 January. | Test |
| FR-280-AC-27 | `quoin evidence record` refuses a run and a scan for a suite that holds a session, and a session for a suite that holds another run or scan, or a session of another source, rule `authority`, rule `identity` or criterion. A session of another clause, rule file or request is recorded. The store is unchanged. | Test |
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
| FR-280-AC-40 | With `fsl monitor`, a request whose clause names other kinds than the clause of its rule file, which has a `watches` line for the clause of the request, gives `incomplete` with `monitor_failed`, for a stream that breaks the rule and for one that does not. | Integration |
| FR-280-AC-41 | Two streams that give the same result apart from `lines`, and differ in an actor, a sink category, a provider or a time inside a window, give different digests. The same lines give the same digest and number from stdin and from a file, with and without a line feed after the last one, and for a file the digest is the SHA-256 of its lines up to the window close that ended the session, also when its lines end with CR LF. A line that has not ended when a signal stops the session is not taken. A refused line, an empty line and a repeated event change digest and number. A line after the end of the session, a line over the limit of lines and, with `--join`, a line before the session begins change neither. For a session that joined a stream inside its second of three windows, a reader with the whole stream gets the digest from the lines with the numbers of `span`. | Test |
| FR-280-AC-42 | A line over the length limit gives the same digest whether the reader skipped it or handed it over, and another one than the stream without it, with an empty line in its place and with a line at the limit in its place. | Test |
| FR-280-AC-43 | The command writes `monitoring-session-result/v2`, with every member of it. Its run has in `config` the outcome and the digest of the document and nothing else. Recording the document of a stored session again leaves both files as they are. A stored document of version 1 is recorded and read with its bytes. | Test |
| FR-280-AC-44 | A run with any further member in `config` is not accepted, and neither is a document with a digest or a number of lines of another form or with fewer lines than its window closes and seen events. The store does not write such a document. The error names the member and quotes no value. `lines.digest` changes neither the state nor the matrix nor the binding, and neither does `lines.count` of a session with a window close. Without one, only whether it is 0 matters: more says that the session received something (FR-280-AC-52). | Test |
| FR-280-AC-45 | With `fsl monitor`, two streams of sink writes with the same verdicts that differ in one provider are recorded with documents that differ in `lines.digest` alone. | Integration |
| FR-280-AC-46 | For every example stream, with an event repeated and with `--join` too, `span`, `watched` and `lines` of the document are those worked out from the lines. For each `pass` the numbers from the first event to the last close are as many as the events and window closes. | Test |
| FR-280-AC-47 | A document of version 2 that breaks one of the rules about its members under Storing and reading back is not accepted, the error names the member and quotes no value, and `quoin evidence record` stores nothing of it. Every document that a session can give is accepted, for streams with lost, refused, repeated and conflicting lines, closes that go back in time and a violation in any window. | Test |
| FR-280-AC-48 | An access is watched when its category is one that the `watches` line lists, and a write when it has at least one of the categories of every line. With `any category` each subject event is watched. An audit, a window close, a write of another kind and an event in no range count for nothing. An access with an empty category is unclassified. | Test |
| FR-280-AC-49 | A session whose events are complete and of which none is watched has a document with the outcome `pass`, an entry `skip`, no binding and exit 1. Its text says that the rule had nothing to check and nowhere that it held. The criterion is not `healthy` until a session with a watched event follows. A stream of accesses to health data, and a covered write with health data, each support the criterion. | Test |
| FR-280-AC-50 | A rule file without a `watches` line for the clause, with a damaged one, or with a line for another clause only is refused before the first event, and the store is unchanged. For the unchanged access rule of spec-objects-security 0.30.0 the message asks for a later version of the module. For a copy of it with another category it shows the line to add and does not name an update. For a generated rule it names `quoin evidence monitor-rule` and shows the line to add. A damaged line is shown with the request to correct it. | Test |
| FR-280-AC-51 | After a session over the events 1 to 9, one over 500 to 502 that holds leaves the criterion not `healthy`, and the finding names the events 10 to 499 and the time between them. A session over 10 to 12 in its place leaves it `healthy`. After the hole, the next session that follows makes it `healthy` again, and the hole stays in the report. Recording the missing part from a file fills it. | Test |
| FR-280-AC-52 | The function gives the fault worked by hand for named sequences: a pause, an overlap, a source that numbers again, two monitors that begin at the first event, a file judged twice, an older file recorded later, a session without a window close with and without lines, one with lines that ended after the next session opened, one with lines that was recorded after a session that another one follows, one with lines of a later period that was recorded first, a session of version 1, a closed violation before a hole, and a session of another subject. | Test |
| FR-280-AC-53 | A suite with sessions under two versions of the rule is not good until a later session states the older one, by the digest of the rule file, or of the request when only that changed. A version that comes back needs its own statement. A statement by a session before the last one under the old rule does not cover that one. | Test |
| FR-280-AC-54 | `--replaces-rule` takes a digest with or without `sha256:`, several times, and refuses any other text before the first event. For a rule that changed without it, the command prints both versions and the options to give, and records the session. A digest that no session of the suite had gives a note. When rule file and request both changed, it prints both options, a session with one of them is not enough, and a session with both is. | Test |
| FR-280-AC-55 | A violation that a monitor finds under a rule that another monitor has already replaced is stored, and the criterion is not `healthy`. | Test |
| FR-280-AC-56 | After a session with another clause that supports the criterion, the binding of the criterion to the suite has the symbol of that session alone. | Test |
| FR-280-AC-57 | The function gives the claim worked by hand for named stores and periods: before, after, over, inside and at the edge of a hole; a hole of numbers alone; a pause; a period before the first session; a gap inside a session; a session that covers nothing although windows were closed; one with a conflicting event; nothing to check; watched events outside the period; two versions of the rule, stated and not; a closed and an open violation; a session with lines and no window close that was recorded after another one, without a period that was asked for, with one that begins before the last close of the other one, and with one that begins at it; one with a period that begins at that close and that was recorded before the other one; and no session. An empty or reversed period is refused. | Test |
| FR-280-AC-58 | Over random stores, no period that touches a hole is held or covered, a claim for a period is never better than that for a period inside it, except that covered can become held, the answers do not depend on the order in which the sessions are listed, and a newest session that does not support the criterion leaves it not `healthy`. From every state without a damaged session and with one subject, closing the violations and two sessions that follow each other and state every version make the state good. | Test |
| FR-280-AC-59 | A session that is killed after its line about a violation leaves a pair that a reader accepts. After two further sessions that hold and follow each other the criterion is not `healthy`, and the audit names the violation and says that the session did not end or is still running. | Test |
| FR-280-AC-60 | The record of a session that has not ended is, apart from its timestamp and `ended`, the pair that a session over the same lines gives with the same `--from` and `--to` at the last judged close. | Test |
| FR-280-AC-61 | After a session with two violated windows only its last pair is in the store, and the files of other sessions are unchanged. For a store that fails after any number of operations, the store holds after each step a session with every violation whose line does not say `not stored`, and never a document without a run after a removal. A removal that failed is done at a later window close or at the end. When it still fails there, the text and, with `--json`, a warning name the timestamps of both records. When the store refuses the last pair instead, the warning about that names both too, and says that one attestation closes both. | Test |
| FR-280-AC-62 | When the store cannot be written while a window is violated, the line says `not stored` with the reason, and after a later window close that could be stored the command prints `stored: window close N`. While another command holds the store, the line comes after at most 2 seconds and a tolerance for the host. | Test |
| FR-280-AC-63 | A store in which no file can be written is refused before an event is read. After a refusal under Before the first event no directory was made. A file that such a trial left behind is read as no session. | Test |
| FR-280-AC-64 | The audit shows a healed hole, a pause and a stated change of the rule in text and in `monitoringSeries` of a healthy criterion. A hole of which nothing is known names the timestamp of each session that can have received what came before, and its text names three at most and the number of the others. The first line of the audit does not say that there is nothing to report when something was lost, and has another sentence for a pause. | Test |
| FR-280-AC-65 | The summary of a session behind a hole names the hole, and `--json` has it in `series`. | Test |
| FR-280-AC-66 | For a criterion with two suites under two rules, the audit shows the clause and both digests of each, and the summary of the monitor shows those of its rule. The matrix and the export do so too (FR-115-AC-34, FR-185-AC-19). | Test |
| FR-280-AC-67 | Each of the four documents that no session gives is refused in both versions, with the member and the rule. | Test |
| FR-280-AC-68 | An event in no range leaves the window that closes after it uncovered, when its time is not before that window's `opened`. An earlier one is of an earlier window and gives `window_mismatch` alone. An event that is repeated with another spelling of its time is a `sequence_conflict`. A window over the limit of events gives `verdict_undecided` beside every other reason. | Test |
| FR-280-AC-69 | A session whose run names another criterion than its document is not accepted. The error names both ids, and neither criterion is healthy. After a pass and a violation, a changed id of the violation in the run alone leaves the first criterion not healthy, also with two later passes. | Test |
| FR-280-AC-70 | A violation, an incomplete session and a session that observed nothing count for every criterion of the suite when their document is of version 1, and any session does when its document is missing or not valid, or when its run cannot be read. A `pass` of version 1 counts for the criterion of its run alone and does not support it. In a suite with sessions of version 2 about two criteria, an open violation of the one does not hold back the other. | Test |
| FR-280-AC-71 | `quoin evidence record` refuses a `--discharges` that differs from the criterion of the document, names both ids and leaves the store unchanged. | Test |
| FR-280-AC-72 | A session with the access rule of spec-objects-security at the ref that `default-modules.yaml` pins is accepted, and a complete stream that holds it gives `pass`. | Test |
| FR-280-AC-73 | After a session over the events 1 to 9, one that receives the events 10 and 11, loses the window close 12 and judges the window 13 to 15, and a later pass that follows it, the audit, the matrix and the in-toto export name the events 10 to 12 as lost between the close of 9 and the opening of the window 13 to 15, and no pause. When the second session is the first of its suite, the audit names the event 12 as lost, also when it loses the event 13 with the close 12, and still when the window of 13 to 15 is recorded again. | Test |
| FR-280-AC-74 | The text of a recorded `quoin evidence monitor` session ends with the text of FR-032 What healthy does not establish, and the JSON carries it as `healthy_limits`. | Test |

## Dependencies

- **Upstream**: spec-objects-security
  [FR-061](ix://agent-ix/spec-objects-security/FR-061) owns the event, the result
  and their rules, and [FR-055](ix://agent-ix/spec-objects-security/FR-055) the
  log of a window, [FR-063](ix://agent-ix/spec-objects-security/FR-063) the sink
  event and [FR-064](ix://agent-ix/spec-objects-security/FR-064) the kinds in a
  clause name and the `watches` lines; FSL [FR-644](ix://agent-ix/filament-spec-language/FR-644) and
  [FR-285](ix://agent-ix/filament-spec-language/FR-285) own the monitor request,
  summary and exit status; [FR-277](./FR-277-fsl-monitor-run-evidence.md) the
  summary checks; [FR-030](./FR-030-evidence-store.md) the store;
  [FR-032](./FR-032-evidence-auditor.md) the audit;
  [FR-036](./FR-036-architecture-conformance.md) the executables that Quoin
  starts;
  [FR-116](./FR-116-owner-qualified-quire-evidence.md) the signed attestation.
- **Related**: [FR-281](./FR-281-write-a-monitor-rule-from-a-flow-report.md) writes
  the rule of a sink-write session.
