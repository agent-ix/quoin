---
type: how-to
title: Find the anomalies that name a requirement or hazard
description: List every anomaly whose safety impact assessment names a requirement, criterion or hazard.
---

# Find the anomalies that name a requirement or hazard

List every anomaly whose safety impact assessment names one requirement,
acceptance criterion or hazard, for example before you change it.

## Before you start

You need Quoin and the default modules (`quoin module ensure-defaults`). Run the
commands from the root of a repository that holds `Anomaly` documents and the
requirements and hazards they name.

Follow these steps:

1. Pick the id you want to check.
2. Look it up.

An anomaly names an id in the `Target` column of its assessment:

```markdown
## Safety Impact Assessment

| Kind | Target | Impact | Rationale |
|------|--------|--------|-----------|
| Requirement | FR-001 | Affects | The alarm is delayed. |
| Requirement | FR-001-AC-1 | Affects | The limit is crossed without an alarm. |
| Hazard | HAZ-001 | Introduces | A delayed alarm can leave a room too warm. |
```

## Look up an id

```sh
quoin anomaly refs HAZ-001
```

Each line holds the anomaly, the row's kind and its impact:

```text
AN-001	Hazard	Introduces
```

Use `--json` for an array of `anomaly`, `kind` and `impact`:

```sh
quoin anomaly refs FR-001-AC-1 --json
```

`--scope <DIR>` names the repository to read; the default is the current
directory.

## Result

You have the anomalies to review for that id. No output, or `[]` with `--json`,
means that no anomaly names it. An id that no document in the repository defines
also lists nothing, so check the spelling.
