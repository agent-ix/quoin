---
type: how-to
title: Check software safety class obligations
description: Report which activities each requirement's stated safety class still lacks.
---

# Check software safety class obligations

Report which activities each requirement still lacks for the software safety
class a person gave it.

## Before you start

You need Quoin, the default modules (`quoin module ensure-defaults`) and a Git
repository with requirements under `spec/`. Run the commands from its root.

Follow these steps:

1. State the class on a requirement.
2. Write the class policy.
3. Run the report.
4. Close an unmet row.

## State the class on a requirement

Add three frontmatter fields to the requirement. The class is `class-1`,
`class-2` or `class-3`, and the other two name who chose it and why.

```yaml
id: FR-001
title: Raise an over-temperature alarm
type: FR
software_safety_class: class-2
software_safety_class_assigned_by: Alice Example
software_safety_class_rationale: A missed alarm can cause minor injury.
```

## Write the class policy

The policy lists the activities your process demands of each class. Save it as
`class-policy.yaml`:

```yaml
class_field: software_safety_class
gate: true
classes:
  class-2:
    rationale: Our software development plan, section 5
    obligations:
      - id: unit-verification
        kind: evidence
        method: unit-testing
      - id: design
        kind: design-trace
```

Each activity has one of these kinds:

| Kind | Met when |
| --- | --- |
| `evidence` | Every criterion has passing evidence for `method`. |
| `design-trace` | A design element realizes the requirement. |
| `detailed-design` | A linked element has a type in `element_archetypes`. |
| `soup-requirements` | The design relation named in `relation` is covered. |
| `segregation` | The design relation named in `relation` is covered. |

## Run the report

```sh
quoin class obligations . --class-policy class-policy.yaml
```

```text
| Requirement | Class | Activity | Kind | Method | Status | Reason | Missing obligations |
|---|---|---|---|---|---|---|---|
| spec/functional/FR-001-alarm.md | class-2 | unit-verification | evidence | unit-testing | unmet |  | FR-001-AC-1 |
| spec/functional/FR-001-alarm.md | class-2 | design | design-trace |  | unmet |  | fr-has-design-element |
```

A status is `met`, `unmet` or `not-available`. With `gate: true` the command
exits 1 while any activity is `unmet`. Add `--format json` for a machine-readable
report, which also lists requirements with no class under `unassigned`.

## Close an unmet row

For `design-trace`, link a design element to the requirement. Save this as
`spec/design/alarm_unit.md`:

```markdown
---
id: alarm_unit
title: "AlarmUnit"
type: part
object: part
relationships:
  - target: "ix://example/sensor/FR-001"
    type: realizes_requirement
---
# [alarm_unit] AlarmUnit

## Part

| Owner | Declared Type | Multiplicity |
|---|---|---|
| sensor | alarm_logic | 1..1 |
```

For `evidence`, declare a suite in `spec/evidence/suites.md`:

```markdown
---
id: SR-001
type: SuiteRegistry
title: "Sensor suites"
---

# SR-001: Sensor suites

## Suites

| ID | Name | Command | Tool | Evidence Kind |
|----|------|---------|------|---------------|
| SUITE-001 | Alarm unit tests | `make test` | sample-runner | Unit |
```

Save your test run's results as `build/results.json`:

```json
{"entries": [{"symbol": "alarm::raises_above_limit", "outcome": "pass", "traceIds": ["FR-001-AC-1"]}]}
```

Record the run with its evidence kind, and record the check for test doubles:

```sh
quoin evidence record --suite SUITE-001 --tool "sample-runner 1.0.0" \
  --kind Unit --results build/results.json
quoin evidence inspect-mocks --suite SUITE-001
quoin class obligations . --class-policy class-policy.yaml
```

Both rows now show `met`, and the command exits 0.

## Result

You have one row per requirement and activity. A `met` report records what the
evidence and design links show. It does not approve the class or the software.
