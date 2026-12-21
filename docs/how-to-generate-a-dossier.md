---
type: how-to
title: Generate dossier documents
description: Render submission documents from the records in a repository and read their gaps.
---

# Generate dossier documents

Render submission documents from the records in your repository, then read what
each document is still missing.

## Before you start

You need Quoin, a Git repository with authored records under `spec/`, and the
default modules:

```sh
quoin module ensure-defaults
```

Follow these steps:

1. Choose the documents.
2. Generate them.
3. Close the gaps.
4. Check the committed documents.

Run the commands in `bash` from the repository root. Name every installed module
once per shell:

```sh
modules=()
for module in "${IX_HOME:-$HOME/.ix}"/filament/modules/*; do
  modules+=(--module "$module")
done
```

## Choose the documents

Select each document with `--doc`. These documents read the repository's records:

| `--doc` | Document |
| --- | --- |
| `srs` | Software requirements specification |
| `architecture` | Architecture |
| `trace-matrix` | Trace matrix |
| `verification-report` | Verification report |
| `risk-management` | Risk management document |
| `risk-management-plan` | Risk management plan |
| `anomalies` | Unresolved anomalies |
| `vulnerability-management-plan` | Vulnerability management plan |
| `security-controls` | Security controls, access and data flows |
| `incidents` | Incidents, notices and recovery |

These documents also read a further input:

| `--doc` | Document | Also reads |
| --- | --- | --- |
| `rmm` | Requirements mapping matrix | `--clause-binding` or `--pack` |
| `soup` | SOUP list | `--soup-binding` |
| `release-record` | Release record | `--snapshot` and `--release-verify` |
| `approval-trail` | Approval and signature trail | `--approval-trail`, once per record |
| `software-description` | Software description | [source records](how-to-author-dossier-source-records.md) |
| `documentation-level-decision` | Documentation level decision | source records |
| `software-design-specification` | Software design specification | source records |
| `device-description` | Device description | source records |

## Generate

```sh
quoin dossier generate --scope . "${modules[@]}" \
  --doc srs --doc trace-matrix --doc anomalies \
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z
```

Each document is written to `dossier/` unless `--out` names another directory:

```text
wrote DOS-SRS dossier/DOS-SRS.md (incomplete, 2 gap(s))
wrote DOS-TRACE dossier/DOS-TRACE.md (incomplete, 5 gap(s))
wrote DOS-ANOM dossier/DOS-ANOM.md (incomplete, 1 gap(s))
```

The command exits 1 when any document has gaps, and 0 when all are complete.

## Supply the other inputs

A requirements mapping matrix and a SOUP list read a clause-binding report, here
`binding.json`. The SOUP list also needs inventory records under `spec/soup/`;
[create them from your SBOM](how-to-build-a-soup-inventory.md) first.

```sh
quoin dossier generate --scope . "${modules[@]}" \
  --doc rmm --clause-binding binding.json \
  --doc soup --soup-binding binding.json \
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z
```

A release record reads a [release snapshot](how-to-capture-release-evidence.md)
and the output of
[`engineering-assurance release-verify`](https://github.com/agent-ix/engineering-assurance/blob/main/docs/how-to-release.md).
The snapshot must be the file `quoin release snapshot` wrote, here
`build/release-snapshot.json`; any other JSON is refused. Save the `release-verify`
output to a file:

```sh
quoin dossier generate --scope . "${modules[@]}" \
  --doc release-record \
  --snapshot build/release-snapshot.json \
  --release-verify build/release-verify.json \
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z
```

An approval trail reads the output of `engineering-assurance approval-trail`,
one file per record. It shows each approval tag that names the record, who
signed it, what the signature means, and whether Engineering Assurance verified
it. Run `approval-trail` for each record you want in the document, save each
result, and pass each one:

```sh
quoin dossier generate --scope . \
  --doc approval-trail \
  --approval-trail build/approval-trail-SRS.json \
  --approval-trail build/approval-trail-ARCH.json \
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z
```

## Close the gaps

Each document ends with a `## Gaps` list that names the record and what it lacks:

```text
- `criticality_unassigned` FR-001: has no criticality
- `safety_class_unassigned` FR-001: records no software safety class
```

Add the missing facts to the records, then generate again. Do not edit the files
in `dossier/` by hand.

## Check the documents

Commit the documents, then compare them with what the records produce now. Pass
the same selection and inputs you generated with:

```sh
quoin dossier check --scope . "${modules[@]}" \
  --doc srs --doc trace-matrix --doc anomalies \
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z
```

Each line ends in `matches` or `differs`.

## Result

You have one Markdown file per selected document, each listing its own gaps.
[Export the documents](how-to-export-a-dossier.md) as PDF or DOCX.
