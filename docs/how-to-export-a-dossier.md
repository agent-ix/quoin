---
type: how-to
title: Export a dossier as PDF or DOCX
description: Turn committed dossier documents into one file, stamped with a release tag and approvals.
---

# Export a dossier as PDF or DOCX

Turn committed dossier documents into one file for review, with an optional
release tag and approval block.

## Before you start

- [Generate the documents](how-to-generate-a-dossier.md) and commit them.
- Keep the `modules` array from that page in your shell.
- Put `quire`, `engineering-assurance` and [Pandoc](https://pandoc.org) on
  `PATH`. PDF output also needs [Typst](https://github.com/typst/typst).
- With the default modules, export refuses `software-description`,
  `documentation-level-decision`, `software-design-specification` and
  `device-description` with `DOSSIER_QUIRE_FAILED`: the default process module
  does not accept these kinds yet.

Follow these steps:

1. Export the documents.
2. Name the release.
3. Show approvals.

Export takes the same selection and inputs as `generate`. This page uses:

```sh
selection=(--scope . "${modules[@]}" --doc trace-matrix --doc anomalies
  --version 1.0.0 --as-of 2026-11-25T00:00:00Z)
```

## Export

```sh
mkdir -p build
quoin dossier export "${selection[@]}" --to pdf --output build/dossier.pdf
```

Use `--to docx` for a Word file. `--template` takes your organization's Typst
template for PDF, or a Word reference document for DOCX.

The command first checks each committed file against a fresh render. A file that
differs stops the export:

```text
DOS-ANOM dossier/DOS-ANOM.md (incomplete, 1 gap(s)) differs
```

The report code is then `DOSSIER_EXPORT_STALE`. Generate again, commit and
export. A document with gaps still exports, and the command exits 1.

## Name the release

Tag the commit, then pass the tag:

```sh
git tag v1.0.0
quoin dossier export "${selection[@]}" --release v1.0.0 \
  --to pdf --output build/dossier.pdf
```

The title page shows the release tag and the source commit. The tag may sit on an
earlier commit when every later commit changes only files in the dossier
directory.

## Show approvals

`--approval` takes the saved output of `engineering-assurance approval-verify`.
[Sign a change approval](https://github.com/agent-ix/engineering-assurance/blob/main/docs/how-to-sign-a-change-approval.md)
produces one as `build/approval.json`. Repeat the flag for more approvals:

```sh
quoin dossier export "${selection[@]}" --release v1.0.0 \
  --approval build/approval.json \
  --to pdf --output build/dossier.pdf
```

The file ends with an `Approval` table: person, signing time, meaning, verdict
and the record the approval covers. The export shows the verdict as an unverified
claim, because it does not run the verification again. The approval covers the
named record, not the exported file.

## Result

One PDF or DOCX holds the selected documents, their source commit and any
approvals you passed.
