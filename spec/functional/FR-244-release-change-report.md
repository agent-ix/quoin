---
id: FR-244
title: "quoin release compare: report what changed between two release snapshots, running no git"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-166"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-167"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-168"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-245"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-246"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-102"
    type: "references"
---

# FR-244: quoin release compare: report what changed between two release snapshots, running no git

## Description

A release snapshot ([FR-166](./FR-166-release-snapshot-command.md), format
[FR-167](./FR-167-release-snapshot-format.md)) states the whole evidence state of one release. A reviewer who
already accepted the previous release wants only the difference: which requirements and criteria changed, what
happened to their evidence, which third-party components, vulnerabilities, anomalies and open findings appeared or
went away, and which change-assurance records landed in between.

`quoin release compare` writes that difference as the release change report, protocol `quoin.change-report/v1`. It
reads two snapshots, the previous release's and the candidate's, and optionally the carry-forward result of
[FR-245](./FR-245-carry-forward-of-unchanged-evidence.md). It runs no git: the snapshots are files the caller
supplies, and the change-assurance records are the ones the candidate snapshot already carries
([FR-168](./FR-168-release-snapshot-change-records.md)).

The report is a working report for the team's own reviewer. It is not signed and makes no statement that it is
complete enough for anyone else. The standalone document for a reviewer outside the team is
[FR-246](./FR-246-dossier-change-report.md), and its signature is Engineering Assurance's
(`ix://agent-ix/engineering-assurance/FR-103`).

Like the snapshot, the report states facts and decides nothing. A criterion that lost its evidence is listed as
such; whether the release may go out is a person's decision.

## Inputs

- `--previous <file>`: the `quoin.release-snapshot/v1` file of the previous release, read with the same parser and
  closed model as the dossier ([FR-201](./FR-201-dossier-release-record-content.md)).
- `--current <file>`: the `quoin.release-snapshot/v1` file of the candidate release.
- `--carry-forward <file>`: optional; one `quoin.carry-forward/v1` result of FR-245 for the same pair.
- `--format json|markdown`: `json` by default.

## Outputs

One canonical JSON document (`protocol::canonical_json`) with protocol `quoin.change-report/v1`, or its Markdown
rendering. The JSON schema is closed.

| Member | Content |
|--------|---------|
| `protocol` | the string `quoin.change-report/v1` |
| `tool_identity` | `{ name, version }` as FR-167 defines it |
| `kind` | the string `working`, stating that the report is unsigned and for internal review |
| `pairing` | `verified` when a carry-forward result named both baselines and they matched, otherwise `not_verified` |
| `previous` | `{ baseline_commit, as_of }` of the previous snapshot |
| `current` | `{ baseline_commit, as_of, previous_release }` of the candidate snapshot |
| `change_records` | the candidate snapshot's `change_records`, as written there |
| `requirements` | `added`, `removed`: requirement ids present in one snapshot's `coverage` only |
| `criteria` | per criterion present in both snapshots whose `static_status` or `evidence_status` differs: `id`, `requirement`, `previous` and `current`, each `{ static_status, evidence_status }`; plus `added` and `removed` criterion ids |
| `evidence_freshness` | `previous` and `current`, the two snapshots' counts as written |
| `carry_forward` | the FR-245 per-criterion classification when `--carry-forward` is given, otherwise `null` |
| `soup` | `added` and `removed` by `purl`; `changed`: per `purl` in both, the `version`, `support_status` or `end_of_support` values that differ, previous and current |
| `vulnerabilities` | `opened` (ids only in the candidate), `no_longer_open` (ids only in the previous), `changed` (ids in both whose `status`, `severity` or `disposition` differ, previous and current) |
| `anomalies` | `new`, `no_longer_listed`, and `changed` (ids in both whose `status`, `resolution`, `severity` or `safety_impact` differ, previous and current) |
| `open_findings` | `new` and `no_longer_open`: findings in one snapshot only, compared as whole items of the FR-167 closed shape; `still_open`: the count of items in both |

The Markdown rendering has the headings `# Release change report`, `## Releases`, `## Change records`,
`## Requirements and criteria`, `## Evidence`, `## Third-party components`, `## Vulnerabilities`, `## Anomalies`,
`## Open findings`, in that order. Its first line under the title is the sentence `This is a working report for
internal review. It is not signed.`

## Behavior

- The command SHALL read both snapshots through the FR-167 reader and refuse a snapshot that reader refuses, with
  `change_report_snapshot_invalid` naming the file.
- The command SHALL NOT run git, read the working tree, or read the evidence store.
- The command SHALL compute every member from the two snapshots and the optional carry-forward file only.
- If `--carry-forward` is given, then the command SHALL refuse with `change_report_pairing_mismatch` when the
  result's `previous_baseline_commit` differs from the previous snapshot's `baseline_commit`, or its
  `baseline_commit` differs from the candidate snapshot's `baseline_commit`, naming both values.
- If `--carry-forward` is given and both baselines match, then the command SHALL write `pairing` `verified`.
- If `--carry-forward` is not given, then the command SHALL write `pairing` `not_verified` and `carry_forward` `null`.
- The command SHALL write `kind` `working` in every report.
- The command SHALL copy `change_records` from the candidate snapshot without reading a record file.
- The command SHALL compare requirement and criterion ids, purls, vulnerability ids and anomaly ids as strings,
  bytewise.
- The command SHALL list a criterion under `criteria` changes only when it is present in both snapshots and its
  `static_status` or `evidence_status` differs.
- The command SHALL treat two open findings as the same finding only when every member of the FR-167 shape is equal.
- The command SHALL order every list by its id, then by the remaining members as FR-167 orders the source section.
- The command SHALL write an empty list for a section with no difference, never omit it.
- The command SHALL NOT include a score, percentage, rank, verdict, or the word accepted, ready or releasable, with
  the same exception for copied finding tokens and record values that FR-167 states.
- The command SHALL NOT include a digest of either snapshot; the baseline commits identify them.
- Running the command twice over the same inputs SHALL yield byte-identical output.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-244-AC-1 | Two fictional snapshots differing by one added requirement, one removed criterion, one criterion moved from `bound` to `stale`, one SOUP version bump, one opened vulnerability, one closed anomaly and one new open finding yield a report listing exactly those differences, each in its section, and empty lists elsewhere. | Test |
| FR-244-AC-2 | Two identical snapshots yield a report whose difference lists are all empty and whose `still_open` equals the number of open findings. | Test |
| FR-244-AC-3 | `change_records` in the report equal the candidate snapshot's, byte for byte, with the record files absent and `git` absent from `PATH`. | Test |
| FR-244-AC-4 | Without `--carry-forward` the report has `pairing` `not_verified` and `carry_forward` `null`; with a matching carry-forward result it has `pairing` `verified` and the result's classification; with a result whose `previous_baseline_commit` differs it is refused with `change_report_pairing_mismatch` naming both values and no report is written. | Test |
| FR-244-AC-5 | A malformed snapshot is refused with `change_report_snapshot_invalid` naming the file. | Test |
| FR-244-AC-6 | Every report has `kind` `working`, and its Markdown rendering has the headings in the stated order and the working-report sentence under the title. | Test |
| FR-244-AC-7 | Running the command twice over the same inputs yields byte-identical JSON and Markdown. | Test |
| FR-244-AC-8 | A scan of the report for the words score, percentage, rank, verdict, accepted, ready and releasable finds them only inside copied finding tokens or record values. | Test |

## Dependencies

- **Upstream**: [FR-166](./FR-166-release-snapshot-command.md), [FR-167](./FR-167-release-snapshot-format.md),
  [FR-168](./FR-168-release-snapshot-change-records.md); [FR-245](./FR-245-carry-forward-of-unchanged-evidence.md)
  when `--carry-forward` is given.
- **Downstream**: [FR-246](./FR-246-dossier-change-report.md), the standalone change report.
