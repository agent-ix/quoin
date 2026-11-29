---
title: Export an assurance case
type: how-to
description: Render a validated assurance case as GSN, SACM or a diagram for review.
---

# Export an assurance case

From the project root, export the assurance case already described by the authored records.

## Before you start

You need Quoin. Prepare the assurance records and their evidence references. Quoin renders those inputs and keeps unresolved parts visible.

Follow these steps:

1. Export the case as GSN JSON.
2. Export the case as SACM XMI.
3. Draw the GSN diagram.
4. Review the export and any mapping report.

## Export GSN

Create the output directory, then export the case.

```sh
mkdir -p build
quoin assurance --repo . --gsn > build/assurance-case.json
```

The file contains the validated GSN model. Quoin returns an error if the model cannot be exported.

## Export SACM

```sh
quoin assurance --repo . --sacm > build/assurance-case.xmi
```

The file contains the SACM XMI export. To retain a separate report of content that could not be mapped, add:

```sh
quoin assurance --repo . --sacm --sacm-report build/assurance-case-report.json > build/assurance-case.xmi
```

Review the exported file and any report before using them in a submission. The export preserves the authored case; it does not approve it.

## Draw the GSN diagram

```sh
quoin assurance --repo . --gsn-diagram > build/assurance-case.mmd
```

The file is a Mermaid flowchart of the same case. Paste it into a `mermaid` code
block in a Markdown file to view it. A criterion with no evidence looks like this:

```text
flowchart TB
  classDef open stroke:#b00
  classDef undeveloped stroke-dasharray: 5 5
  G1["StR-001: Warn the household"]
  class G1 open
  S1[/"StR-001/strategy: argued over `traces_to`: FR-001"/]
  class S1 open
  G2["FR-001: Raise an over-temperature alarm"]
  class G2 open
  G3["FR-001-AC-1: Given a reading above the limit, the alarm is raised. ◇"]
  class G3 open
  class G3 undeveloped
  G1 --> S1
  S1 --> G2
  G2 --> G3
```

Goals are boxes, strategies are parallelograms and solutions are circles. A red
outline marks an open node, and a dashed outline marks one that nothing develops.
Claims are `StR` documents unless you name another type with `--claim-type`. A
repository with no claim draws no nodes.

## Result

The GSN command writes JSON to standard output. The SACM command writes XMI to standard output, plus the optional mapping report at the requested path.
