---
id: FR-292
title: "Run and record a monitoring session of readings"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-280"
    type: extends
  - target: "ix://agent-ix/quoin/FR-032"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-061"
    type: depends_on
  - target: "ix://agent-ix/spec-objects-security/FR-067"
    type: depends_on
---
# FR-292: Run and record a monitoring session of readings

## Description

When a person runs `quoin evidence monitor --record reading`, Quoin SHALL read `numbered-reading-event/v1` events and record one monitoring session. Everything in [FR-280](./FR-280-run-and-record-a-monitoring-session.md) applies: the store, the series, holes, violations and their closing, the audit and the matrix. This requirement states only what differs.

## Behavior

**The record**

- The subject event is a reading, kind 1. Its stated number is `window.readings`. The window close is kind 0. FR-067 states how a fault is treated.
- An event of another record is refused. So readings in an access or sink-write session, and accesses or writes in a reading session, give `incomplete` and never a `pass`.
- Quoin SHALL refuse, before the first event, a rule file whose `watches` line for the clause is about categories when the record is `reading`, and one about readings when it is not. When the line is missing or of the wrong kind, the message SHALL show the two forms for readings, or those of FR-280 for the other records.

**What is stored**

- The result document is `monitoring-session-result/v2` of FR-061. Its `record` is `numbered-reading-event/v1`, its `faults` holds the causes of the faults received, and `watched.unclassified` is 0.
- A reader SHALL refuse a document with an unknown cause, with a cause in an access or sink-write session, or with a cause beside the outcome `pass` or `nothing_observed`.
- A reader SHALL refuse a document of a reading session in which `events.seen` differs from `subjects.seen`, or `lines.count` is below `windows`, `events.seen` and the number of causes together.
- A version of Quoin without this requirement does not accept such a session, so its criterion is not `healthy` there.

**A cause never decides**

- The outcome SHALL follow from the events alone. A cause SHALL NOT make it better or worse. A stream that states `limit` and one that states `cancelled` at the same place have the same outcome and reasons.
- When the stated cause does not fit the readings, Quoin SHALL show the cause and its own reasons. Such a session is `incomplete`, or a `violation` when the rule did not hold in a window.

**A period and the faults after it**

- With a period asked for, a reading session SHALL also take the faults that directly follow the window close that ends it, as FR-067 states. It takes lines until the next event that is no fault, the end of the input, or the end of the grace on stdin that [FR-280](./FR-280-run-and-record-a-monitoring-session.md) states. That next event is no part of the session. When its number is not the one after the last number received, the session SHALL give `sequence_gap` for the numbers between.
- `covered_until` SHALL NOT be the `time` of a window close when the event with the next number is a fault, or is missing although a later event is known.

**A reading that the monitor refuses**

- A window in which the `refused` count of the monitor is not 0 SHALL give `monitor_failed`, and it is not covered. A violation that the monitor finds in that window stays one, and names the event as [FR-280](./FR-280-run-and-record-a-monitoring-session.md) states, also when an earlier reading of the window was refused.

**The words**

In the summary, in the section `Monitoring sessions` of the audit, and in its findings:

| Outcome | Wording |
| --- | --- |
| `pass`, a reading was watched | `held in every window of this session` |
| `pass`, none was watched | `complete, but the rule had nothing to check: 0 of <n> readings meet the condition that it watches` |
| `nothing_observed` | `nothing observed that the rule is about` |
| `incomplete` | `incomplete: <reasons>` |
| `violation` | `violation, open; reasons: <reasons>`, or `violation, closed by <signer> on <date>; reasons: <reasons>` |

- With a fault, `; the source states: <causes>` SHALL follow, with a comma and a space between the causes. Example: `incomplete: stream_cut; the source states: cancelled`.
- The summary SHALL say `readings received: <seen> of <stated> stated` and `readings that the rule had to check: <n>`.
- In `quoin evidence audit --json`, the member `events` of an item of `monitoringSessions` SHALL have `record` with the value `reading`, and `faults`, the list of the causes, when there is one.
- In the line of an item, `covered until <time>` or `no covered period` follows these words as before. For the record of a session that has not ended, `, the session did not end, or is still running` comes before `; reasons:`.
- Every output about an access or sink-write session SHALL stay as it is.

## What a person sees

| What happened | Outcome | Reasons | Criterion in the audit |
| --- | --- | --- | --- |
| All readings came, the rule held, one was watched | `pass` | none | `healthy` after the inspection for mocks |
| The rule did not hold for one reading | `violation` | `rule_violated` | not `healthy` until a person closes it and a later session holds |
| A reading was lost | `incomplete` | `sequence_gap`, and `window_mismatch` when its window close was lost too | not `healthy` |
| The source stated `late`, `repeated`, `out_of_order` or `refused` between two windows | `incomplete` | `window_mismatch` | not `healthy` |
| The source stated `cancelled`, `limit`, `killed`, `monitor_stopped`, `no_end` or `unclear` at the end | `incomplete` | `stream_cut` | not `healthy` |
| The source sent a window close without events and then a fault | `incomplete` | `stream_cut` | not `healthy` |
| The source sent only a fault | `incomplete` | `stream_cut`, `no_window` | not `healthy` |
| The source sent only window closes without events | `nothing_observed` | `no_subject_event` | not `healthy` |
| All readings came, none was watched | `pass`, entry `skip` | none | not `healthy` |

`quoin matrix` shows `bound` for the first row. For the others it shows `stale` for an open violation and `suspect` for the rest when an earlier session was bound, and `undischarged` when none was, or `no run evidence` when the store has no binding at all.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-292-AC-1 | For every example stream of readings, `--record reading` gives the expected session with the expected verdict of `fsl`, the same from a file and from stdin. | Test |
| FR-292-AC-2 | A stream of accesses and one of sink writes with `--record reading`, and a stream of readings with `access` or `sink-write`, give `incomplete` with `event_refused` for every line and bind nothing. | Test |
| FR-292-AC-3 | Each row of What a person sees gives the outcome, the reasons, the exit code of FR-280, and the state in the audit and in the matrix, with and without an earlier session that held. | Test |
| FR-292-AC-4 | Over generated clean streams: leaving out any one event other than a first or last one, or adding a fault with any cause at any place never gives a `pass` or `nothing_observed`. | Test |
| FR-292-AC-5 | A violation stays the outcome `violation` in a stream that also has a lost reading, a fault directly before it, a fault directly after it, or a fault at its end with any cause. | Test |
| FR-292-AC-6 | Two streams that differ only in the cause of a fault give the same outcome, reasons and counts, and different `faults`. | Test |
| FR-292-AC-7 | The document has `record` and `faults` as stated. Changing, adding or removing one in a stored document makes the session not accepted. A document that What is stored calls on a reader to refuse is refused, and the store does not write it. | Test |
| FR-292-AC-8 | The texts of The words appear in the summary, in the audit and in the finding, and the audit's JSON has `events.record` and `events.faults`. | Test |
| FR-292-AC-9 | A rule without a `watches` line, with one about categories, or with a damaged one is refused before the first event, and the store is unchanged. | Test |
| FR-292-AC-10 | A reading session follows another one, stands behind a hole and is closed by an attestation as FR-280 states for the other records. | Test |
| FR-292-AC-11 | The run, the document and the outputs for every access and sink-write example are byte for byte those from before this requirement, apart from times. | Test |
| FR-292-AC-12 | After sessions over readings with a marked name and a marked value, neither is in a file of the store or in an output. | Test |
| FR-292-AC-13 | With a period that ends at a window close, a fault that directly follows the close is part of the session, from a file as from stdin, and `covered_until` does not reach that close. When that fault is lost and the next event is known, the session gives `sequence_gap`. Without a fault and with the next number, `covered_until` reaches the close and the next event is not counted. | Test |
| FR-292-AC-14 | A window with a reading that the monitor refuses gives `monitor_failed` and is not covered, and a violation that the monitor finds in it is still a `violation` that names the reading that broke the rule, with the refused reading before or after it. | Test |

## Dependencies

- **Upstream**: [FR-280](./FR-280-run-and-record-a-monitoring-session.md) owns the
  session; [FR-061](ix://agent-ix/spec-objects-security/FR-061) and
  [FR-067](ix://agent-ix/spec-objects-security/FR-067) of spec-objects-security own
  the result document and the numbered reading event.
- **Downstream**: [FR-032](./FR-032-evidence-auditor.md) reports the sessions.
