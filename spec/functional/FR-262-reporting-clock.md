---
id: FR-262
title: "List the reports a CRA, NIS2 or CIP-008 case asks for, when each is due and what each must contain"
type: FR
relationships:
  - target: "ix://agent-ix/spec-objects-operational/FR-007"
    type: "references"
---

# FR-262: List the reports a CRA, NIS2 or CIP-008 case asks for, when each is due and what each must contain

## Description

Tracked by Linear PLAT-2375. Incident and vulnerability rules set short,
staged deadlines that run from the moment of awareness. `quoin clock` SHALL
take a case a person states, list every report its rule asks for with the due
instant, the recipient and the content the rule names, and compare that with
the notices the incident record says were sent (the `## Notices` table of
spec-objects-operational FR-007).

The deadlines and contents come from the rules' own text, read on 2026-12-21:

- Regulation (EU) 2024/2847 (CRA) Article 14(1)-(4), (7), (8) and Article 16:
  read on EUR-Lex.
- Directive (EU) 2022/2555 (NIS2) Article 23(1)-(4): read on EUR-Lex.
- NERC CIP-008-6 Requirement R4 and Table R4: read on nerc.com.
- The date CRA Article 14 reporting applies from, 2026-09-11, is taken from
  the Commission's and ENISA's pages; Article 71 itself could not be read.

The clock decides nothing a person must decide: not whether a rule applies,
whether an incident is severe or significant, or whether a report's content
is adequate. It files nothing.

## Inputs

- `quoin clock <incident-id>` reads `spec/incidents/<incident-id>.md` relative
  to the current directory. `--incident <file>` may override that path.
- The incident record's `## Reporting clock` table has `Field | Value`
  columns and rows for `Regime`, `Applicability decided by`, `Aware at`,
  `Notification sent at`, `Fix available at`, `Handled at`, `Trust service`
  and `New information at`. Regime values are the explicit rule keys listed
  below: `cra-exploited-vulnerability`, `cra-severe-incident`,
  `nis2-significant-incident`, `cip008-reportable` or `cip008-attempt`;
  instants use UTC. The regime choice and its named decision maker are
  person-authored and reviewed as ordinary incident record edits.
- Missing or unsupported `reporting_clock_schema`, unrecognized `Regime`,
  missing `Applicability decided by`, or missing `Aware at` SHALL produce an
  `unresolved` result naming the missing facts. The clock SHALL neither infer
  applicability nor refuse the whole record.
- `--as-of <instant>` overrides the read instant; absent it, current UTC is
  used.
- `--pack-module <dir>` explicitly names the installed module root containing
  `spec-objects-security/clauses/eu-cra-2024-2847.json`. Without it, the
  module root is discovered from `IX_FILAMENT_MODULES_PATH`, then `IX_HOME` or
  the user home default from quoin-modules. A missing or older installed module
  is not silently replaced by compiled CRA rules.
- `--pack-data <file>` explicitly names the external reporting rule JSON;
  by default Quoin reads `spec/packs/reporting-rules-v1.json` relative to the
  current project directory, beside `spec/incidents`.
- `--json` selects canonical JSON output.

Instants are `YYYY-MM-DDTHH:MM[:SS[.fff]]Z`, the form incident records use.

## Outputs

- Markdown by default: a table of the reports with pack reference, exact clause
  key, basis, due,
  status and sent time; per report the recipient and contents; and, for reports
  due or overdue, the Notices rows to add to the incident record.
- With `--json`, one canonical JSON `RecordClock` with `schema`
  `quoin.reporting-clock/v1`, the incident id, recorded decision maker,
  `as_of`, and `status`. A resolved result includes a nested `clock`; an
  unresolved result includes named `unresolved` fields and omits `clock`.

## Behavior

Deadlines, each from the stated instant:

| Regime | Report | Due |
|---|---|---|
| CRA exploited vulnerability | early warning (Art 14(2)(a)) | 24 hours after `aware_at` |
| | notification (Art 14(2)(b)) | 72 hours after `aware_at` |
| | final report (Art 14(2)(c)) | 14 days after `fix_available_at`; waits until it is stated |
| | requested interim update (Art 14(6)) | on request; no fixed deadline |
| | user notice (Art 14(8)) | no deadline in the rule |
| CRA severe incident | early warning (Art 14(4)(a)) | 24 hours after `aware_at` |
| | notification (Art 14(4)(b)) | 72 hours after `aware_at` |
| | final report (Art 14(4)(c)) | one month after `notification_sent_at`; waits until it is stated |
| | requested interim update (Art 14(6)) | on request; no fixed deadline |
| | user notice (Art 14(8)) | no deadline in the rule |
| NIS2 significant incident | early warning (Art 23(4)(a)) | 24 hours after `aware_at` |
| | notification (Art 23(4)(b)) | 72 hours after `aware_at`, or 24 hours when `trust_service` is true |
| | intermediate report (Art 23(4)(c)) | on request; no deadline |
| | final report (Art 23(4)(d)) | one month after `notification_sent_at`; waits until it is stated |
| | final report after handling (Art 23(4)(e)) | one month after `handled_at`, listed only when it is stated |
| CIP-008 reportable incident | initial notification (R4 Part 4.2) | 1 hour after `aware_at` (the determination) |
| CIP-008 attempt to compromise | initial notification (R4 Part 4.2) | the end of the next calendar day after `aware_at`, computed in UTC |
| CIP-008 either | update (R4 Part 4.3) | 7 days after each `new_information_at` |

- "One month after" SHALL be the same day and time in the next month, or the
  last day of that month when it is shorter.
- Each report SHALL carry its recipient in the rule's terms: for the CRA the
  coordinator CSIRT and ENISA at the same time through ENISA's single
  reporting platform; for NIS2 the national CSIRT or competent authority; for
  CIP-008 E-ISAC and, under US jurisdiction, CISA.
- Each report SHALL carry the contents its paragraph names, in our own words.
- `spec/packs/reporting-rules-v1.json` carries reporting
  pack records keyed by regime and clause reference: stage key, recipients,
  required contents, and deadline rules for NIS2 and CIP-008. The clock parses
  these records; it does not hold these rule facts in its calculation code.
- CRA reporting data is loaded at runtime from the external
  `reporting-rules-v1.json` file. Its records contain each clause key,
  deadline, recipient, contents and Stage. For CRA, the exact installed
  `eu/cra-2024-2847@2024-11-20` clause set (`spec-objects-security`, FR-040)
  is checked for identity and the presence of each referenced clause. The
  upstream `clause-set-v1` schema supplies clause IDs and titles only; it does
  not supply recipient, contents, Stage or deadline fields. A missing,
  stale or unsupported clause set or reporting data file is refused with
  `clock.pack_unavailable`; there is no compiled fallback.
- A notice row counts for a report when its `Stage` cell exactly matches the
  pack's stage key and its `Sent` cell is an instant; the earliest such row
  counts. Recipient wording is not used for matching. A CIP-008 update counts
  only a row sent at or after its information was determined.
- External hour amounts SHALL be from 1 through 87,600 and day amounts from 1
  through 3,650. Out-of-range deadline records are refused as
  `clock.pack_unavailable` before calculation.
- Status at `--as-of`: `sent_on_time`, `sent_late`, `overdue`, `due` (with
  minutes left), `waiting` (with what it waits on) or `no_deadline`.
- JSON results carry `status: resolved` and a nested `clock` when the incident
  has the required person-authored inputs. Otherwise they carry
  `status: unresolved`, an `unresolved` list, and no `clock`.
- A CRA case whose `aware_at` is before 2026-09-11 SHALL carry a note saying
  so. A CIP-008 attempt SHALL carry a note that the next day is computed in
  UTC.
- A malformed instant is refused with `clock.bad_instant`; an unreadable or
  invalid case with `clock.bad_input`. A missing installed CRA pack is refused
  with `clock.pack_unavailable`.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-262-AC-1 | For an exploited vulnerability the early warning, notification and final report fall 24 hours, 72 hours and 14 days after the fix, the final report waits without a fix, and the user notice has no deadline. | Test |
| FR-262-AC-2 | A CRA severe incident and a NIS2 incident give a final report one month after the notification (end of month clamped), a NIS2 trust service a 24-hour notification, and a handled date adds the later final report. | Test |
| FR-262-AC-3 | CIP-008 gives 1 hour for a reportable incident, the end of the next UTC day for an attempt, and 7 days for an update. | Test |
| FR-262-AC-4 | Notice rows read from an incident record's Notices table use exact Stage keys to mark reports sent on time or late, including two rows with the same recipient and different stages. | Test |
| FR-262-AC-5 | Instants with and without seconds parse, malformed ones are refused with `clock.bad_instant`, and the Markdown is deterministic with the rows to add. | Test |
| FR-262-AC-6 | A CRA case from before 2026-09-11 carries a note. | Test |
| FR-262-AC-7 | `quoin clock INC-7` reads the conventional record path and current UTC; missing/unsupported schema, applicability, decision maker or awareness returns unresolved with named missing facts. | Test |
| FR-262-AC-8 | The CRA clock validates the exact installed clause-set version and every referenced clause key, and reads reporting rules from the external pack at runtime; missing, unsupported or out-of-range inputs are refused without an embedded fallback. | Test |

## Incident record integration proposal

The merged spec-objects-operational FR-007 Notices table has five columns and
does not yet define a reporting-clock section. This feature proposes a
`Stage` column and a `reporting_clock_schema: quoin.reporting-clock/v1`
frontmatter extension, with regime, decision maker, awareness and subsequent
timestamps in `## Reporting clock`. The fixture in
`rust/crates/quoin-clock/tests/fixtures/incident-v1.md` demonstrates this
proposal; it is not claimed to be the current FR-007 contract. PLAT-2497 is
an open contract alignment issue for the producer-owned change. No acceptance
by the current FR-007 producer is claimed.

## Dependencies

- **Upstream**: spec-objects-security FR-040 / CRA clause set
  `eu/cra-2024-2847@2024-11-20`; its current `clause-set-v1` schema supplies
  clause IDs and titles only, so recipient/content field support remains an
  upstream schema gap recorded on PLAT-2498. spec-objects-operational FR-007
  has the merged five-column Notices table; Stage/reporting metadata proposal
  and integration gap are recorded on PLAT-2497.
- **Downstream**: PLAT-2425 (move the reporting clock into Dossier).

FR-261 is related context only; it is not a prerequisite for FR-262.

## Constraints

Fixtures SHALL be synthetic. The contents lists SHALL be written in our own
words, not copied from the rules.
