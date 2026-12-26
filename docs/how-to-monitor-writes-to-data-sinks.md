---
type: how-to
title: Monitor writes to data sinks against the model
description: Write a monitor rule from a data-flow rule of the model, run it on the writes of a running system, and keep it up to date.
---

# Monitor writes to data sinks against the model

A data-flow rule of the model says where regulated data may go. This page checks
such a rule on what a running system writes. The example is the rule
`health-in-llm-prompt-or-tool-call`: health data goes to a model prompt or tool
call only when the model states an agreement or a privacy safeguard.

## Before you start

Read [Monitor a running system against an fsl rule](how-to-monitor-access-logging.md)
first. Sessions, results, inspections and closings are the same here.

You also need:

- a model with its data sinks, their processors and agreements, and the module that
  declares the rule;
- `quire`, to make the flow report of the model;
- a source that writes one `numbered-sink-event/v1` object on each line, one for
  each write to a sink. At regular times it writes a window close that states how
  many writes of each kind the window had.

Follow these steps:

1. Write the monitor rule.
2. Try the rule once.
3. Prepare the source.
4. Run a session.
5. Keep the rule up to date.

## Write the monitor rule

Make the flow report in the repository of the model, then write the rule:

```sh
quire relations --flow --json > flow.json
quoin evidence monitor-rule --flow-report flow.json \
  --rule health-in-llm-prompt-or-tool-call \
  --out monitors/health-in-llm-prompt-or-tool-call
```

This writes `rule.fsl` and `request.json`. A rule that an older version wrote has no
line `// watches …`, and a session refuses it: write it again. The files hold the sinks, processors and
controls of your model, so commit them and do not edit them.

A control counts only when it is in force on the evaluation date: a rejected, expired or
not-yet-valid one gives no safeguard. The date is the current day in UTC, or the one of
`--evaluation-date <YYYY-MM-DD>`. The flow report has to come from a Quire that states
what a control has to pass (quire-rs FR-105).

A rule that cannot be checked on writes is refused with the cause. An example is a
rule about connections: a write does not say which connection the data used.

## Try the rule once

`fsl` refuses a rule file above a certain size. 100 sinks with 8 processors were
accepted, and 200 with 8 were not. Run the rule once on a log with only a window
close, after the first writing and each time the model has grown:

```sh
cat > trial.jsonl <<'LOG'
{"observation":{"sample":{"kind":{"integer":"0"},"sink":{"kind":"string","text":""},"categories":{"set":[]},"actor_role":{"kind":"string","text":""},"purpose":{"kind":"string","text":""},"provider":{"kind":"string","text":""},"region":{"kind":"string","text":""}}},"stamp":"0"}
{"end":true}
LOG
fsl monitor monitors/health-in-llm-prompt-or-tool-call/request.json --input trial.jsonl
```

Exit code 0 means that the rule can run. Exit code 20 is a refusal. In a session it
would show as `incomplete` with `monitor_failed`, and never as a pass.

## Prepare the source

| What the source knows | What it writes |
| --- | --- |
| The data goes to no processor | `none` as the provider |
| The provider is not known | An empty provider |
| The data holds no regulated category | An empty set of categories |
| The categories are not known | No `categories` member. The event is refused, and the session is `incomplete` |

`none` and an empty provider are not the same. Under a rule about agreements an
empty provider is a violation, also at a sink that sends its data nowhere. So a
write to a screen or log of your own says `none`.

Write the sink and the provider exactly as the model spells them. Another spelling
is an unknown value and can only add a violation.

Name a role and never a person. The stream shows who gets which category of data,
so protect it like an audit log.

Close a window after a few hundred writes at most. A window with 850 writes takes
about 20 seconds to judge, and one with more than 1,000 is not judged: the session
is then `incomplete`.

## Run a session

Add `--record sink-write` to the command that you know:

```sh
event-source | quoin evidence monitor --record sink-write \
  --suite SUITE-020 --source ward-app \
  --request monitors/health-in-llm-prompt-or-tool-call/request.json \
  --discharges FR-002-AC-1 \
  --from 2026-12-22T08:00:00+01:00 --to 2026-12-22T09:00:00+01:00
```

Give each source, rule and criterion its own suite. `--discharges` names the
criterion that the rule checks. Quoin refuses one that no requirement states, but
it cannot tell whether the criterion fits the rule.

The session counts the writes of each kind that the rule is about, here prompts
and tool calls. When a window close states another number for one of them, the
window is not judged. The output then names the kind:

```text
  outcome: incomplete
  reasons: window_mismatch
  llm_prompt events: window close 13 states 0, received 1 (1 such windows in all)
```

When there was no write of these kinds, the outcome is
`nothing observed that the rule is about`. When there were some, and none had a
category that the rule is about, the rule had nothing to check. Neither supports the
criterion.

Without `--record sink-write`, every event is refused and the session is
`incomplete`.

## Keep the rule up to date

A session cannot tell that the model has changed since the rule was written. Add
this to the CI of the repository that holds the model:

```sh
quire relations --flow --json > flow.json
quoin evidence monitor-rule --check --flow-report flow.json \
  --rule health-in-llm-prompt-or-tool-call \
  --out monitors/health-in-llm-prompt-or-tool-call
```

It writes nothing. Exit code 1 means that a file is missing or differs, also when a control
has ended since the rule was written. Write the
rule again, try it once, commit it, and take it to where the sessions run. Go on in
the same suite, also when the kinds of sink changed and with them the name of the
clause, and
[state the change](how-to-monitor-access-logging.md#change-the-rule) with
`--replaces-rule`.

## What a pass does not say

For what `healthy` does not establish, see
[What healthy does not say](./how-to-monitor-access-logging.md#what-healthy-does-not-say).

- **That a control did its work.** The rule knows that the model states a control.
  It does not know whether the data was in fact pseudonymized or validated.
- **That an agreement exists today.** The rule knows the model as it was when the
  rule was written.
- **That the role was allowed.** A rule about a purpose checks the purpose that the
  source states, and not who asked for it.
- **That every kind was seen.** The rule about prompts and tool calls can pass when
  there were only prompts.
- **That the source told the truth.** Nobody notices a write that the source did
  not number, or one with a wrong category, purpose or provider.
