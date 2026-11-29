---
title: Evaluate a selected source profile
type: how-to
description: Evaluate the clause sets selected for a project before using their results.
---

# Evaluate a selected source profile

From a project root, evaluate the clause sets selected by the project's source profile and review each result before using it.

## Before you start

Use Quoin 0.38.4 and install the default modules with `quoin module ensure-defaults`.

Follow these steps:

1. Select the profile and context for the project.
2. Evaluate its clause sets.
3. Review each result.

## Select a profile

Write `.ix/source-profile.yaml` in the project root:

```yaml
profile: web-app-baseline
context:
  baseline: moderate
  level: "2"
```

`profile` names a profile that an installed module ships. `context` states facts about your product as strings. The optional `add` list appends clause sets, each with `authority`, `id` and `version`. Any other key is refused.

The default modules ship these profiles:

- `web-app-baseline`: NIST SP 800-53 5.2.0 and OWASP ASVS 5.0.0.
- `eu-device-gdpr-ai-act`: EU MDR, MDCG 2019-16, GDPR and AI Act sources.
- `us-device-cybersecurity-hipaa`: FD&C Act 524B, FDA premarket cybersecurity and HIPAA Security Rule sources.

The default modules include the clause sets of `web-app-baseline` only. The other two profiles report each set as `unavailable` until a module that declares it is installed.

## Run the evaluation

```sh
mkdir -p build/profile-evaluation
quoin profile evaluate --out-dir build/profile-evaluation > build/profile-evaluation.json
jq .summary build/profile-evaluation.json
```

With the selection above:

```json
{
  "clauses": {
    "binding": 540,
    "not_binding": 819,
    "unresolved": 0
  },
  "setsEvaluated": 2,
  "setsUnavailable": 0
}
```

## Review the results

`build/profile-evaluation.json` lists each set with its `status`. The output directory holds one engine report per evaluated set, here `01-sp800-53.json` and `02-asvs.json`. Check the binding, not-binding and unresolved clauses in each report.

An `unresolved` clause names the missing fact in its `reasons`. Without `level` in the context above, the ASVS clauses stay unresolved with `context does not declare level`. An unresolved clause is not treated as binding.

A profile name that no installed module ships exits 2 with `profile.not_found`. With no selection file, Quoin prints `no source profile is selected; no clause set was evaluated`.

## Result

You have a summary document and one report for each evaluated clause set. Quoin does not change your selection file.
