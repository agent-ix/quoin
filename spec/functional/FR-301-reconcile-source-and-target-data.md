---
id: FR-301
title: "Reconcile source and target data of a stage"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
---

# FR-301: Reconcile source and target data of a stage

## Description

When `quoin reconcile` is given the source and target records of a migration stage,
Quoin SHALL name each lost, added, changed, unmapped and duplicated record and each
unmapped field, state counts, digests and mapping coverage, and fail the stage if a
difference has no recorded explanation.

The difference, the recorded explanation and the verdict of this requirement also
apply to FR-302 and FR-303.

## Inputs

`quoin reconcile --request <file> [--json]`. The request is a JSON object with the
`stage` name, optionally `explanations` (a list of JSON Lines files) and exactly one
of `data`, `replay` (FR-302) or `matrix` (FR-303). Paths are relative to the
directory of the request file.

`data` has `sources`, a list, and `target`. A source has a `name`, `files` (JSON
Lines, one object per line), `key` (the fields that identify a record), optionally
`fields` (source field name to target field name; without it each field keeps its
name), `drop` (field name to the reason why the target does not have it) and
`crosswalk` (a JSON Lines file of `{"from": <key>, "to": <key>}`). The target has
`files`, `key` and optionally `drop` (field name to the reason why no source has it).

A key is the value of the one key field, a string as its own text and any other
value as its JSON text, or the JSON array of the values of several key fields.

An explanation is one line with `reason` and `recorded_by`, both not empty, and
either `difference` (the id of one difference) or `kind` and `count`, optionally
with `source`, `key`, `field` and `covers` (a digest of the ids of the covered
differences).

## Outputs

A report with the stage, the mode, the verdict `pass` or `fail`, the SHA-256 and
size of each input file, the request included, the counts and the mapping coverage,
the dropped fields of each source and of the target with their reasons, each difference with
its id, kind, source, key, field, values and explanation, and the explanations that
covered nothing. Markdown is the default; `--json` writes the report as JSON.

## Behavior

### Difference, explanation and verdict

- The id of a difference SHALL be a digest of the stage, the kind, the source, the
  key, the field and both full values, so that a later other value is another
  difference.
- An explanation with `difference` SHALL cover the difference with that id. An
  explanation with `kind` SHALL cover the differences of that kind that match each of
  `source`, `key` and `field` it states, but only if their number is `count` and
  `covers` is the digest of their ids. Otherwise it SHALL cover none, and the report
  SHALL name it with the number and the digest found, so that a later other value,
  another record or another stage is not covered.
- The stage SHALL pass only if each difference is covered. The command SHALL exit 0
  for `pass` and 1 for `fail`.
- The report SHALL name each explanation that covers no difference.

### Reading

- Quoin SHALL read each input in full or refuse the run with exit 2, naming the file
  and the line: a missing or unreadable file, a line that is not one JSON object,
  an object member given twice, a record without a value for a key field, a source or
  target without a record, and inputs over the size limit of 256 MiB.
- A crosswalk that gives one `from` key twice SHALL be refused, naming the key.
- A request with an unknown member, without exactly one mode, or with an empty list of
  sources SHALL be refused with exit 3.
- A target `drop` without a reason, or of a field that a source maps a value to, SHALL
  be refused with exit 3.

### Comparison

- Quoin SHALL compare values by their JSON text, with object members in name order,
  and SHALL NOT round a number.
- A source record whose key has no crosswalk line, when the source has a crosswalk,
  SHALL be `unmapped`.
- A source record whose target key is in no target record SHALL be `lost`. A target
  record that no source record maps to SHALL be `added`.
- For each matched pair, each target field whose value differs from that of the
  mapped source field, also one that only one side has, SHALL be a `changed`
  difference. Dropped fields are not compared.
- Without a crosswalk, the record key carries a source key field that is mapped to the
  target key field at the same position, and one that is not mapped elsewhere. With a
  crosswalk, the record key carries none. Quoin SHALL map and compare every other
  source field, key fields included: a target key field that a source maps a value to
  is compared for each record of that source, also when the value is null or absent.
  Without `fields`, a source maps the fields that any of its records has.
- Without a crosswalk, a source key field that is mapped, or named, at another position
  of the target key SHALL be refused with exit 3.
- Quoin SHALL compare a field with the value `null` as an absent field.
- A field of a source record that is not in `fields`, `drop` or `key`, when the source
  states `fields`, and a field of the target that no source maps to and that is not in
  its `drop` or `key`, SHALL be an `unmapped` difference that names the field. Its id
  SHALL depend on the keys and values of the field.
- Source records without a crosswalk line that share a key SHALL also be a `duplicate`
  difference of that source, and the id of each of these differences SHALL depend on
  the number and content of the records.
- Two or more source records with one target key, also from two sources, and two or
  more target records with one key, SHALL be a `duplicate` difference that names the
  key. Each of these records is still compared.

### Counts, digests and coverage

- The report SHALL state, for each source, the records read, matched, lost and
  unmapped and the fields mapped, dropped and unmapped, and for the target the records
  read and added.
- The report SHALL state a digest of the mapped source records and a digest of the
  compared target records, each independent of record order and without the target key
  fields that no source value is compared with. They are equal when no record was lost, added or changed.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-301-AC-1 | A merger of three sources into one target, with a lost row, a changed value, an id held by two sources and a row in the target that no source has, exits 1 and names each with its source and key. | Test |
| FR-301-AC-2 | The same run with an explanation for each difference exits 0. A value that then changes again, or a further difference of an explained kind, makes it exit 1 and is named, and so is a selector whose count no longer matches. | Test |
| FR-301-AC-3 | Equal data through a field mapping, a dropped field and a crosswalk exits 0, with equal digests, also in another record order, and the counts and coverage of each source. | Test |
| FR-301-AC-4 | A source record without a crosswalk line, a source field outside the mapping and a target field that no source maps to are each named `unmapped`. | Test |
| FR-301-AC-5 | A missing file, a broken line, a member given twice, a record without its key and a repeated crosswalk key are each refused with exit 2, naming the file and line or the key. A request with two modes or an unknown member exits 3. | Test |
| FR-301-AC-6 | Two numbers that differ only beyond the precision of a double, and `1.5` against `1.50`, are `changed`. | Test |
| FR-301-AC-7 | A target drop without a reason, and one of a field that a source maps to, are refused with exit 3, also when the values differ. | Test |
| FR-301-AC-8 | A source key field that a mapping sends to a target column, under a crosswalk, is compared: an equal value passes, a lost and a changed one are named. | Test |
| FR-301-AC-9 | A source or target without a record is refused with exit 2. | Test |
| FR-301-AC-10 | The report states the request digest and the dropped fields of each side with their reasons. | Test |
| FR-301-AC-11 | Under a crosswalk, a target key column is compared with the field mapped to it: a null, an absent and another value are each `changed` and the digests differ. | Test |
| FR-301-AC-12 | Source and target keys listed in another order, without a crosswalk, are refused with exit 3. | Test |

## Dependencies

- **Upstream**: [US-016](../usecase/US-016-assess-operational-controls.md).
- **Downstream**: [FR-302](./FR-302-replay-recorded-behaviour.md) and [FR-303](./FR-303-report-lost-traces-between-matrices.md).
