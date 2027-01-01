---
type: how-to
title: Record the settings of an outside system
description: Turn the CSV or JSON export of an ERP, SaaS or other vendor system into a baseline that Quoin can compare and check.
---

# Record the settings of an outside system

Turn an export of an outside system into an external baseline. Two baselines show
which settings were added, changed and removed.

## Before you start

You need Quoin and an export of the settings, as a CSV file or a JSON file in
UTF-8. Quoin reads the file and never contacts the system.

A baseline shows every value as text. Leave passwords, keys and other secret
values out of the export, or export their SHA-256 digest instead and map that
column as `export_digest`.

## Map the columns

Save which export column holds which member as `mapping.json`:

```json
{
  "schema_version": 1,
  "format": "csv",
  "baseline_id": "example:finance",
  "coverage_scope_id": "example:finance-production",
  "system": "erp",
  "environment": "tenant 100, production",
  "columns": {
    "setting": ["Setting"],
    "value": "Value",
    "version": "Version",
    "changed_by": "Changed by",
    "approved_by": "Approved by",
    "changed_at": "Changed at"
  }
}
```

- `columns` needs `setting` and at least one of `value` and `export_digest`.
  Leave out the other columns that the export does not have.
- When one column does not identify a setting, list several, such as
  `["Table", "Key"]`.
- For a CSV file with other separators, set `delimiter` to `semicolon` or `tab`.
- For a JSON file whose list of settings is inside the document, set `rows` to
  the member names that lead to it, such as `["value"]`.

`quoin change-assurance schema --name external-baseline-mapping-v1.schema.json`
prints the whole format.

## Import the export

```sh
quoin change-assurance import-baseline --mapping mapping.json \
  --export settings.csv --revision 1 \
  --captured-at 2026-03-01T10:00:00Z --fresh-until 2026-04-01T00:00:00Z \
  --completeness complete --out baseline-1.json
```

State `--completeness complete` only when the export holds every setting in the
scope. Without it, or without `--fresh-until`, the baseline is `partial`: it
cannot show that a setting was removed or that nothing changed.

The command names the export columns that it did not read. A line that starts with
`check the export` names something that a cut or damaged export can cause, such as
a last row without a line end, an empty value or two settings that differ only in capitals. If a row is not a
setting, it names the row and writes nothing.

## Import the next export

Use the same mapping, the next revision and another output file. A setting keeps
its item ID, so the two baselines show what differs.

To check a change against its approval, name both baselines in the
`external_configuration` of a
[change record](how-to-write-a-change-record.md), with one entry for each setting
that changed. The verification fails when a setting changed without an entry.

`changed_by`, `approved_by` and `changed_at` are what the outside system states.
Quoin keeps them and does not verify them. An `approved_by` does not approve a
change record.
