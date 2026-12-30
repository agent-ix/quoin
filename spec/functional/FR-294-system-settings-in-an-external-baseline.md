---
id: FR-294
title: "Hold, import and compare the settings of outside systems in an external baseline"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-273"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-068"
    type: "requires"
---

# FR-294: Hold, import and compare the settings of outside systems in an external baseline

## Description

When a person gives Quoin the CSV or JSON export of an ERP, SaaS or other vendor
system, Quoin SHALL form an
[external baseline](./FR-273-external-configuration-change-evidence.md) that holds
each controlled setting as a `system_setting` item. When Quoin compares two
baselines, Quoin SHALL name what was added, changed and removed. Quoin SHALL never
call a system unchanged when its export is missing, partial or old.

## Inputs

- A baseline manifest of FR-273 with two additions. The optional `source` member
  states where the content came from: `system`, `environment`, `captured_at`,
  optional `fresh_until`, `completeness` (`complete` or `partial`) and
  `export_digest`, the digest of the exact export file. A `system_setting` item
  has `setting`, `state` and the optional `changed_by`, `approved_by` and
  `changed_at` beside `item_id`, `kind` and `digest`.
- The `state` of a setting has exactly one of `value` and `export_digest`, and
  may have `version`, the version that the vendor gives. A `value` is text. When
  the export gave a JSON value that is not a string, `value` is its JSON text and
  `value_format` is `json`.
- For an import: a mapping file, an export file, the manifest revision, the time
  of the capture, the time until which the export counts as fresh, and whether
  the export is complete. The
  [mapping schema](../../rust/crates/quoin-change-assurance/schemas/external-baseline-mapping-v1.schema.json)
  defines the mapping. It names the format, the baseline ID, the coverage scope,
  the system, the environment and the export column of each member.

Instants are ISO 8601 with a time, seconds and an offset, such as
`2026-03-01T10:00:00Z` or `2026-03-01T11:00:00+01:00`.

## Behavior

### Items and source

- A manifest that lists a `system_setting` SHALL have a `source`. All its settings
  are settings of that one system and environment.
- The `item_id` of a setting SHALL be `<system>:` and the first 32 hexadecimal
  digits of the SHA-256 of the canonical JSON object with `environment` and
  `setting`. One setting so has one identity in every baseline of its system.
- The `digest` of a setting SHALL be the SHA-256 of the canonical JSON of its
  `state`. A new vendor version with the same value is a change.
- Quoin SHALL refuse a manifest whose item ID or digest is another one, whose
  `fresh_until` is not after `captured_at`, whose source is `complete` without
  `fresh_until`, or that has a `changed_at` after `captured_at`.
- Quoin SHALL refuse the members of a setting on an item of another kind.
- A manifest without these members SHALL keep its bytes and its digest.
- `changed_by`, `approved_by` and `changed_at` are statements of the outside
  system. Quoin retains them and does not verify them. An `approved_by` is not an
  approval of a change record.

### Import

- `quoin change-assurance import-baseline` SHALL form a manifest from the rows of
  one export and write its canonical bytes to a new file. It SHALL refuse to
  replace a file that has other bytes.
- The command SHALL report the baseline ID, revision, digest, number of items and
  completeness, and the columns of the export that the mapping does not name.
- When `--completeness` or `--fresh-until` is not given, the command SHALL write
  the source as `partial` and say which argument is missing.
- A CSV export is UTF-8 text with one header row, in the quoting of RFC 4180, with
  a comma, semicolon or tab between fields. A JSON export is a list of objects,
  either the document itself or the member that the mapping's `rows` path names.
  A UTF-8 byte order mark at the start is accepted.
- When the mapping names more than one `setting` column, their texts joined by
  ` / ` are the setting. The command SHALL refuse a row when splitting that setting
  at each ` / ` from the left does not give these texts back, because two different
  rows could then give one setting. A text that contains ` / `, and a text that ends
  in ` /` before another one, are such texts.
- The command SHALL refuse the whole export, write nothing and name the row when a
  row cannot be read, has another number of fields than the header, has no
  setting, repeats a setting, has no value, has both a value and an export
  digest, or has a digest or a time that is not one. A quote that is not closed,
  or text beside a closed quote, is such a row.
- The command SHALL refuse an export without rows, and a mapped column that the
  export does not have or has twice.
- The command SHALL say what it read and may not be what the outside system holds:
  a last CSV row without a line end, which a cut file has, a row without text in
  one of several `setting` columns, an empty value, and two settings that differ only
  in capitals, spaces, signs that nobody sees or how a letter is coded. It names the first row of each kind and how many more there are. It
  forms the baseline, because an export can be so on purpose.
- An empty optional cell is an absent member. An empty value is a value, unless
  the mapping also names an export digest column and that cell is empty too.

### Difference

- Quoin SHALL give one difference between two manifests, and the delta check of
  FR-273 SHALL use the same one. The kind and the digest of an item decide.

| Item | Result |
| --- | --- |
| Only in the later manifest | `added`, or `first_seen` when the earlier source is partial |
| In both, with another kind or digest | `changed` |
| In both, equal, with another stated `changed_at` or `changed_by`, with a `changed_at` after the earlier capture, or with a `changed_by` that only the later manifest states, unless its `changed_at` is at or before the earlier capture | `changed_in_between`: the same value, changed in between |
| Only in the earlier manifest | `removed`, or `not_seen` when the later source cannot show that the item is gone |

- Quoin SHALL refuse to compare manifests of another baseline ID, coverage scope,
  system or environment, and SHALL name which one differs.
- For a comparison at a given instant, Quoin SHALL name each limit: a partial
  source on either side, no `source` on either side, a later source that is past
  `fresh_until` or was captured after that instant, and a later manifest that is
  not later than the earlier one by revision and by capture time. Freshness ends
  at `fresh_until` itself.
- With a limit on the later source, an item that is only in the earlier manifest
  is `not_seen`. Two manifests without a `source` are prepared inventories of
  their scope (FR-273), so an item that the later one lacks is `removed`.
- Quoin SHALL call two baselines unchanged only when there is no limit and no
  difference.
- Each row of the difference has the item ID and both digests in the form of a
  change record's delta row. A consumer joins approved delta rows to the
  difference per item, from `before_digest` to `after_digest`. The digest of a
  manifest is no link in that chain, because every new export has another one.
- In the delta check, `changed_in_between` needs no delta row. When a source is
  partial, the check is incomplete with `external_coverage_incomplete`, unless a
  delta row contradicts the manifests, which is invalid.
- In the delta check, manifests that have a `source` of another system or
  environment are not compared: the check is invalid with
  `external_scope_mismatch`. When the earlier manifest has a `source` and the later
  one has none, or was not captured after it, the later one cannot show what the
  system holds now. The check is then incomplete with
  `external_coverage_incomplete`, unless a delta row contradicts the manifests.

## Error Conditions

A refused import exits 2, writes no file and names the cause and, where there is
one, the row. An export over 14 MiB or a manifest over the 4 MiB that a receipt
accepts is refused by size; one baseline per coverage scope keeps both small.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-294-AC-1 | A manifest with a source and settings keeps every member through a canonical write and read. A wrong item ID or digest, a repeated setting, a setting without a source, both or neither of value and export digest, a setting member on another kind, and a contradictory time or completeness are refused. | Test |
| FR-294-AC-2 | A manifest of device configuration, firmware and patches without the new members keeps the exact bytes and digest that it had. | Test |
| FR-294-AC-3 | A CSV and a JSON export become baselines through the command, and two of them give what was added, changed and removed. | Test |
| FR-294-AC-4 | A new version with the same value is a change. A later stated change time or person with the same state is `changed_in_between`, needs no delta row, and is never unchanged. | Test |
| FR-294-AC-5 | A partial, old, not later, future or undated source is named as a limit, and the baselines are not unchanged. Additions and changes are still listed. An absent item is `not_seen` and not `removed`. | Test |
| FR-294-AC-6 | Manifests of another baseline, scope, system or environment are not compared, and the refusal names which one differs. | Test |
| FR-294-AC-7 | An unreadable row, a repeated setting, an open quote, an empty export, a missing column, a bad digest or time, and an existing output with other bytes are refused with exit 2. The message names the row where there is one, and no output is written. | Test |
| FR-294-AC-8 | An import without `--completeness` or `--fresh-until` is partial, and the output says which argument is missing. It names the columns that were not read. | Test |
| FR-294-AC-9 | JSON numbers keep every digit of the export, and a string is another value than a number, a boolean or null with the same text. | Test |
| FR-294-AC-10 | After an approved delta from one value to another, a later export without a change gives the same before and after digests as the delta row, although the manifest digest is another one. | Test |
| FR-294-AC-11 | The delta check over a partial source is incomplete, and invalid when a delta row contradicts the manifests. It is also incomplete when the later manifest is undated or not captured after the earlier one, and it is invalid with `external_scope_mismatch` for another system or environment. | Test |
| FR-294-AC-12 | The mapping schema and the mapping reader accept and refuse the same mappings. | Test |
| FR-294-AC-13 | (PLAT-3552) A CSV export whose last row has no line end, a row that lacks one of two setting texts, and two settings that differ only in capitals or spaces are each named in the member `doubts` and in the text output, with the row and the count of further ones. The baseline is written as without them. An export without such a row has no doubt. | Test |
| FR-294-AC-14 | (PLAT-3552) An empty value without a digest in its place, and two settings that differ only by a sign that nobody sees, by full-width letters or by an accent in another coding, are named in the same way. | Test |

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-294-CON-1 | Quoin SHALL read exports as local files, contact no outside system and hold no credential for one. | Architecture | Inspection |
| FR-294-CON-2 | A manifest keeps values as readable text, so the guide SHALL tell the person to leave secret values out of an export, or to export their digest. | Security | Inspection |

## Dependencies

- [External configuration change evidence](./FR-273-external-configuration-change-evidence.md)
- [Producer CLI](./FR-068-change-assurance-cli-surface.md)
