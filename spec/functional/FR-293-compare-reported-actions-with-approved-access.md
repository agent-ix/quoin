---
id: FR-293
title: "Compare reported actions with approved access"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-268"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-269"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-267"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-270"
    type: "references"
---

# FR-293: Compare reported actions with approved access

## Description

When supplied with approved access declarations and exported activity logs of a
maintenance window, Quoin SHALL list which reported actions were allowed, which
were done without permission, which sent data to an unexpected place and which
were denied but done. Quoin SHALL name each period that the logs do not cover.

A log row is a statement of the source that exported it. Quoin did not observe
the action, and the comparison is no monitor of the system.

## Inputs

### The request

`quoin access-comparison --request <file> --module <root>` reads one JSON request.
Unknown fields and repeated keys are refused. Relative paths use the request
directory.

| Field | Meaning |
| --- | --- |
| `scope` | The tenant. |
| `window` | The period in question, an object with `start` and `end`. A period contains its start and excludes its end. |
| `limits` | `max_depth`, `max_paths` and `max_work` for each constituent FR-268 and FR-269 query. |
| `approved` | The approved access by time. Each entry has `in_force`, the period in which its records were in force, their `members` as in [FR-268](./FR-268-effective-access.md), each with its `observation`, and optional `conditions`: for the condition of a grant, whether it held in this period. Periods cannot overlap. |
| `names` | The operator's meaning of the words in the logs. `actors`, `items` and `destinations` map a word to a qualified address. `actions` maps a word to a permission `verb` and states with `sends_data` whether the action sends data to a place. |
| `flows` | The data that an action sends: the `asset`, the `verb` and the address of the data `field` where the declared flow starts. |
| `sources` | Every source that is expected to report. Each has a `name`, the `items` that it must cover, `clock_tolerance_seconds` and its `logs`. A source without a log stays in the list. With `numbers_every_row`, the caller states that the source numbers its rows without a hole. `sessions` names pairs of actions, each with a `start` and an `end`, that begin and end a session. |

The caller states the periods of `approved`, whether a condition held, the names and
the clock tolerance. Quoin SHALL say so in the report, because it cannot check them.
The tolerance says how far the clock of the source can be from the clock of the
approvals, 0 to 86,400 seconds.

A request has at most 64 approved periods and 1,024 logs. All logs together have at
most 10,000 lines and 64 MiB, and at most 100 rows have the same attempt.

### The activity log

A log has the format `quoin.activity-log/v1`: UTF-8 text with one JSON object on
each line. The [JSON Schema](../../rust/crates/quoin-core/schemas/activity-log-v1.schema.json)
describes one line, and `quoin access-comparison --schema` prints it.

| Line | Content |
| --- | --- |
| `log`, the first line | `schema`, `export_id`, `source`, `exported_at`, the `items` that the export covers, and `coverage` with the `complete` and the `partial` periods of the export. `coverage` is absent if the source states none. |
| `row` | `id`, `event` (`attempted`, `denied` or `executed`), and, as far as the source knows them, `time`, `actor`, `action`, `item`, `destination` and `attempt`. An `attempt` is an id that the source gives to all rows of one attempt. |
| `end`, the last line | `rows`, the number of `row` lines. |

A row holds the words of the source. It has no field for a payload or a measured
value.

## Behavior

### Entries

- Quoin SHALL write one entry for each executed row and one for each attempt
  without an execution. The rows of one source with the same `attempt` belong
  together, and an entry shows all of them. A row without an `attempt` stands
  alone.
- When no row of an entry can lie in the window, Quoin SHALL list its rows as
  outside the window and judge nothing. Otherwise it judges the entry at the time of
  its execution, or of its denial if nothing was done.
- The order of the rows and of the logs SHALL NOT change an entry.

### Permission at the time of the action

- The time of a row is the interval from its stated time minus the clock tolerance
  to its stated time plus the tolerance.
- A record counts only for a time that the `observation` of its member holds, as in
  FR-268. A member without an observation, or with one that ends before the time, gives
  `access_unknown`, also when its `in_force` period holds the time.
- Quoin SHALL evaluate FR-268 for the actor, the item and the verb with the records
  of the approved period that holds the time. Group membership therefore comes from
  the snapshot of that period, and start, end and revocation come from its grants
  and assignments.
- When an approved period begins or ends, a grant or an assignment begins, ends or is
  revoked, or the `observation` of a member begins or ends, inside the interval, Quoin
  SHALL evaluate each side of the change. When the answers differ, the entry is
  undecided with `near_a_change`. The place of a destination follows the same rule.
- When every grant behind an allowance has an FR-268 approval finding, the executed
  entry is undecided with `access_not_approved`.
- Quoin SHALL evaluate FR-268 with the `conditions` of the approved period that holds
  the time and with no other ones. The report SHALL show each condition with the answer
  of the caller, and SHALL mark each grant behind a decision that rests on such an
  answer.

### Place

- When an executed action sends data, Quoin SHALL compare its destination with the
  destinations that the FR-269 trace from the field of its flow reaches at that
  time.
- A destination that a complete trace does not reach is an unexpected place. A
  destination that the request does not name, or that has no record, is one as
  well, because no declared flow can lead there. When the trace is incomplete, such
  an entry is undecided with `flow_unknown`.
- When an action that sends no data has a destination, the destination is an
  unexpected place. This includes a destination that only an attempted or a denied row
  of the attempt states.
- An executed action that sends data needs its destination in the executed row. The
  destination in another row of the attempt says what was asked for, not where the data
  went. Quoin SHALL show it with its row.

### Lists

| List | An entry is in it when |
| --- | --- |
| `allowed_and_done` | It is executed, the access was allowed, its destination is declared or it sends no data, and it is in no other list. |
| `done_without_permission` | It is executed and the access was denied. |
| `sent_to_unexpected_place` | It is executed and its destination is an unexpected place. |
| `denied_but_done` | It is executed and the source reports a denial of the same attempt. |
| `denied_not_reported_done` | The source reports a denial, no execution, and nothing makes the entry undecided. |
| `undecided` | At least one reason below holds. |

An entry can be in several lists. `no_access_in_force`, `access_unknown`,
`access_not_approved` and `near_a_change` do not apply when nothing was done.

| Reason | Meaning |
| --- | --- |
| `unknown_actor`, `unknown_action`, `unknown_item` | No row of the entry states one, the request does not name it, or the records in force have no record of a fitting type for it. Where no approved period is known to hold the time, the records of all of them count. These reasons apply beside each reason for the time or the permission. |
| `time_not_stated`, `time_without_zone`, `time_unreadable`, `time_after_export` | The time cannot be compared. A time later than the export contradicts the clock of the source. |
| `no_access_in_force` | No approved period holds the time. |
| `access_unknown` | FR-268 gives `unknown`. |
| `access_not_approved`, `near_a_change` | As stated above. |
| `destination_not_stated`, `flow_not_named`, `flow_unknown` | The action sends data, and the row has no destination, the request has no flow for it, or the trace is incomplete. When the access was denied, these reasons do not apply. |
| `no_outcome_reported` | An attempt has neither a denial nor an execution. |
| `denial_not_linked` | A denial can belong to an execution that is reported at the same time or later for the same actor, action and item, because one of them has no attempt id or they come from two sources. Each denial of an attempt counts, not only the last one. |
| `rows_disagree` | The rows of one attempt name different actors, actions or items, the row of an entry and an attempted or denied row of its attempt name different destinations, or two rows of one source have the same id and different content. |

### Covered time

- For each source and each item that it must cover, Quoin SHALL divide the window
  into periods with one of these states.

| State | Meaning |
| --- | --- |
| `covered` | An undamaged log of this source states complete coverage of the item, and no log of it states an incomplete export here. |
| `clock_uncertain` | The period is covered, but nearer to the edge of the coverage than the clock tolerance. |
| `partial` | An undamaged log states that its export is incomplete here, also when the same log or another one states complete coverage. |
| `damaged` | A damaged log is the only one that states coverage here, or the only one that states an incomplete export here. |
| `not_covered` | No log states coverage here. |

- The clock tolerance applies at each edge of the complete coverage, also at the edge
  to a period with an incomplete export.
- Coverage SHALL NOT reach beyond the time of the export.
- The report SHALL say that a missing row does not mean that nothing happened. It
  SHALL NOT state that no action took place.

### Log problems

Quoin SHALL name these problems with the log and, where there is one, the line. It
names an unreadable line by its number and never repeats its content.

| Problem | Meaning | Damaged |
| --- | --- | --- |
| `no_header` | The first line is no readable `log` line. The log states no coverage. | yes |
| `unreadable_line` | A line is no line of the format, or a second `log` line. | yes |
| `no_end` | The log is cut off: it has no `end` line. | yes |
| `row_count_differs` | The `end` line states another number of rows. | yes |
| `lines_after_end` | The log continues after its `end` line. | yes |
| `coverage_after_export` | The stated coverage reaches beyond the export. | no |
| `no_coverage_stated` | The log says nothing about its coverage. | no |
| `no_rows` | The log is empty. | no |
| `rows_out_of_order` | A row has an earlier time than the row before it. | no |
| `repeated_row` | The same row was read before. It is judged once. | no |
| `rows_missing` | The source numbers every row, and no log of it has the numbers from `first` to `last`. The line is that of the next row. | yes |
| `row_without_number` | The source numbers every row, and the id of this row does not end with a number, or has another text before it than most rows. | no |
| `number_of_two_rows` | The source numbers every row, and this row has the number of another row that says something else, as when the numbers begin again at 1. Only the first such row of a log is named. | yes |
| `session_without_end` | An executed row begins a session of `sessions`, and no executed end of the same actor and item follows before the next start. A row whose time cannot be compared is left out. | no |
| `session_without_start` | An executed row ends a session of `sessions`, and no executed start of the same actor and item precedes it since the end before. The start can lie before the log. | no |

The numbers of all logs of a source count together. Without `numbers_every_row`, a hole
can be a row of another item that the export leaves out. When all rows of a source
have a number and there is a hole, the report SHALL then say that this is open, and its
status stays as it is.

A log of another source than the one under which the request lists it is refused.

## Outputs

The command writes Markdown tables for a person. With `--json` it writes the typed
`quoin.access-comparison/v1` report of the reusable Rust interface. Both have the
entries, the rows outside the window, the covered time, the log problems, the
approved snapshots with the stated conditions and the gaps that the queries met, and
what the comparison does not establish. The status is `partial` when an entry is undecided, a period is not
covered or a log has a problem.

| Exit | Meaning |
| --- | --- |
| 0 | The status is `complete`, and each entry is allowed and done, or denied and not reported done. |
| 1 | The report is written. The diagnostic is `CORE_REJECTED` when an action was done without permission, sent to an unexpected place, or denied but done. Otherwise it is `CORE_INCONCLUSIVE`. |
| 2 | A log, a snapshot, a module or a query is refused, or the logs exceed a bound. No report. |
| 3 | The request is invalid, or lists more approved periods or logs than it can have. No report. |

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-293-AC-1 | One run over an approved window and its log puts a permitted read, a read of an item without permission, a read sent to an undeclared destination and a denied but executed action each in its list, with row ids, time and the grant. An action can be in two lists. | Test |
| FR-293-AC-2 | The same action is allowed at the start of a grant and done without permission at its end, after its revocation, and in the approved period whose snapshot no longer has the actor in the group. A time in no approved period is `no_access_in_force`. | Test |
| FR-293-AC-3 | With a clock tolerance, a row nearer to the end of a grant or of an approved period than the tolerance is `near_a_change`. The same row is decided when the tolerance is 0. A time with a fraction of a second is decided at the exact boundary. | Test |
| FR-293-AC-4 | An actor, an action or an item without a name or a record, and one that the row does not state, each make the entry undecided with their reason. This holds for an executed and for a denied row, also at a time in no approved period, near a change and with a time that cannot be compared. | Test |
| FR-293-AC-5 | A missing time, one without a zone, an unreadable one and one after the export each make the entry undecided with their reason, and the row stays in the report. | Test |
| FR-293-AC-6 | A place without a name in the request is unexpected when the trace is complete, and `flow_unknown` when a mapping record is cut off. A missing destination and a missing flow have their reasons. A destination of an action that sends no data is unexpected, also when only the attempted row states it. A destination that only the attempted row of a data action states is in the report and does not replace the missing one. | Test |
| FR-293-AC-7 | An approved snapshot with a record that cannot be read gives `access_unknown`, and the report names the gap. An allowance that rests only on a grant without an approver is `access_not_approved`. A member without an observation, or with one that does not hold the time of the row, gives `access_unknown`, also when another row of the same log lies inside the observation, and no destination at that time is unexpected. A row nearer to the start or the end of an observation than the clock tolerance is `near_a_change`. | Test |
| FR-293-AC-8 | An attempt without an outcome, a denial without an attempt id before an execution of the same action, a denial and a later execution from two sources, also with the same attempt id, an earlier one of two denials of an attempt before an execution, and rows of one attempt or one id that disagree, also only in the destination, each make their entries undecided. | Test |
| FR-293-AC-9 | Periods without a log, with a partial export and within the clock tolerance of an edge have their state. A source without a log and a log without stated coverage leave the whole window `not_covered`. A period that one log states as complete, and the same or another log as partial, is not `covered`. None of these runs ends with exit 0 or says that no action took place. | Test |
| FR-293-AC-10 | A log that is cut off, inside a line or between two lines, one with an unreadable line, one without its header, one with a wrong row count and one with lines after its end each have their problem, and their coverage is `damaged` or absent. The readable rows are still judged. The content of the unreadable line is in no output. | Test |
| FR-293-AC-11 | An empty log, a repeated row and rows out of order each have their problem. The entries of a log do not change when its rows are in another order or repeated. | Test |
| FR-293-AC-12 | The command exits 0 only for a complete comparison without a finding, 1 with a report and the stated diagnostic, 2 for a log of another source and for more than 10,000 lines, and 3 without a report for an unknown field, a repeated key, overlapping approved periods or an empty window. | Test |
| FR-293-AC-13 | The published schema accepts each line of the wind example logs and refuses a row with an additional field, as the reader does. | Test |
| FR-293-AC-14 | The table in the published wind farm example is the output of the command over the committed request, and its two audit logs have the rows and the coverage of the wind reference fixture. | Test |
| FR-293-AC-15 | A read through a grant with a condition is allowed in the approved period whose `conditions` say that it held, done without permission in the one whose `conditions` say that it did not, and `access_unknown` in the one that says nothing. The report shows each condition with its period and answer, and marks the grant of the allowed read. | Test |
| FR-293-AC-16 | (PLAT-3571) With `numbers_every_row`, each hole in the numbers is a `rows_missing` problem with its first and last number, also between two logs, the coverage is `damaged` and the exit is 1. Numbers in another order, a row that two logs repeat and a second log that has the numbers make no hole. A row without a number is named. Without the member, the report says that holes are open and stays `complete`, and says nothing when there is no hole or an id is no number. | Test |
| FR-293-AC-17 | (PLAT-3571) With a session of `login` and `logout`, a login that no logout of the same actor and item follows before the next login is a `session_without_end` problem at its line, the last one too, and the status is `partial`. A session with one action, or with an action that `names.actions` leaves out, refuses the request. | Test |
| FR-293-AC-18 | (PLAT-3571) With `numbers_every_row`, a row that has the number of another, different row is a `number_of_two_rows` problem, once for each log, and the coverage is `damaged`. The report states the first and the last number of the source in `row_numbers`, and the page says that rows before and after them can be missing. Ids such as `E-009` and `E-012`, which have the same text before the number in most rows, count as numbers, also for the sentence about a hole without `numbers_every_row`. A logout that no login of the same actor and item precedes is a `session_without_start` problem. | Test |

## Dependencies

- [FR-268](./FR-268-effective-access.md) decides the access at an instant and says
  when a source was not read in full.
- [FR-269](./FR-269-field-lineage.md) finds the declared destinations.
- [FR-267](./FR-267-wind-reference-replay.md) owns the wind reference cases whose
  rows the example uses.
- [FR-270](./FR-270-entitlement-snapshots.md) compares approved with configured
  access. This requirement compares approved access with reported actions.
