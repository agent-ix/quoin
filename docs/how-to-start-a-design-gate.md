---
title: Start a design gate
type: how-to
description: Start a review workflow for a rule that crosses a system boundary.
---

# Start a design gate

From the project root, start the design-gate workflow for a proposed boundary-crossing rule.

## Before you start

`quoin design-gate` runs the workflow with `ix-flow`, so `ix-flow` must be on `PATH`:

```sh
npm install -g @agent-ix/quoin@0.54.1 @agent-ix/ix-flow@0.4.1
```

On Windows, install `@agent-ix/ix-flow@0.3.5`: later versions have no Windows program.

Quoin also needs the design-gate skill directory. The npm package does not include it. Get it from the matching Quoin release tag:

```sh
git clone --depth 1 --branch v0.54.1 \
  https://github.com/agent-ix/quoin.git "$HOME/quoin-v0.54.1"
```

Prepare the file to review and choose a run id.

Follow these steps:

1. Start the workflow for a project file.
2. Check the run and drive it.

## Start the workflow

From the root of your project's Git repository:

```sh
quoin design-gate \
  --path "$HOME/quoin-v0.54.1/skills/design-gate" \
  --target docs/design.md \
  --id design-gate-001 \
  --json
```

The command creates the run, records the repository root and target as its context, and prints the run as JSON with `current_phase` set to `proposing`. Without `ix-flow` it stops with `could not resolve ix-flow executable on PATH`.

## Check the run

```sh
ix-flow status design-gate-001
```

```text
status: ok
run: design-gate-001
phase: proposing
next: ix-flow status design-gate-001
```

The run is stored under `$HOME/.ix/flows`. If you set `IX_HOME`, Quoin stores it under `$IX_HOME/flows`. `ix-flow` does not read `IX_HOME`, so run `ix-flow status design-gate-001 --config-root "$IX_HOME"`. To take it through proposal, checking and your decision, follow the skill's `SKILL.md` in the directory you passed to `--path`.

## Result

You have a design-gate run in the `proposing` phase. A design gate supports review of the proposed boundary; a person remains responsible for accepting the design.
