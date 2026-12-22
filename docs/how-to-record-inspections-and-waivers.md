---
title: Record a manual inspection or a waiver
type: how-to
description: Sign an inspection result or a waiver and see it in the test matrix.
---

# Record a manual inspection or a waiver

Record what a person found when inspecting a requirement, or decide not to require an inspection, and see the result in the test matrix. A signed commit states who decided.

## Before you start

Manual inspections and waivers are in no Quoin release yet. Use Quoin built from main, or the next release.

You need Quoin, Quire CLI, Engineering Assurance, `jq`, Git with an SSH signing key, the default modules (`quoin module ensure-defaults`) and a committed requirement whose criterion has the verification method `Inspection`. Run the commands from the repository root.

The allowed-signers file lists the organization owners, one `<person> <public key>` line each. Only their signatures count. Keep it outside the repository, here `$HOME/allowed_signers`.

Turn on commit signing:

```sh
git config gpg.format ssh
git config user.signingkey "$HOME/.ssh/owner"
```

Follow these steps:

1. Find the target.
2. Decide what to rely on.
3. Record the inspection.
4. Record a waiver.
5. Read the result.

## Find the target

```sh
quire coverage --json | jq '.obligations[] | {source, document, id}'
```

A target is those three values plus `"origin": "authored-row"` for a criterion with an id written in its table row.

## Decide what to rely on

An inspection counts only when an owner has decided to rely on the way it is recorded. Save this as `trust.json`:

```json
{
  "schemaVersion": 1,
  "id": "ETD-1",
  "use": {
    "id": "qualify-inspection-act",
    "intendedFunction": "Record a person's inspection findings",
    "permittedDecisions": ["qualify-inspection-act"]
  },
  "decision": "relied-upon",
  "acceptedContext": {
    "name": "hand-written",
    "version": "1",
    "configuration": "none",
    "validationCorpus": "review checklist 1",
    "inputContract": "quoin.inspection-attestation/v1",
    "environment": "team workstation"
  },
  "observedContext": {
    "name": "hand-written",
    "version": "1",
    "configuration": "none",
    "validationCorpus": "review checklist 1",
    "inputContract": "quoin.inspection-attestation/v1",
    "environment": "team workstation"
  },
  "revalidateOn": ["producer-version", "configuration", "validation-corpus", "input-contract", "environment"],
  "validationEvidence": [{"id": "checklist-review-1", "reference": "docs/checklist.md"}],
  "limitations": [],
  "owner": "alice@example.test",
  "decidedAt": "2026-11-29T00:00:00Z"
}
```

`name` and `version` must match the `recording_tool` of the inspection. Leave `limitations` empty: a decision with a limitation does not count.

```sh
quoin evidence trust --repo . --decision trust.json
git add spec/evidence/trust
git commit -S -m "Rely on hand-written inspections"
```

## Record the inspection

Save this as `spec/evidence/inspections/label.json`:

```json
{
  "protocol": "quoin.inspection-attestation/v1",
  "targets": [
    {
      "target": {
        "source": "acceptance-criterion",
        "document": "spec/functional/FR-001-alarm.md",
        "id": "FR-001-AC-1",
        "origin": "authored-row"
      },
      "material": ["docs/label.txt"],
      "questions": [
        {"id": "Q1", "text": "Does the label state the limit?", "finding": "pass", "note": "States 60 C."}
      ]
    }
  ],
  "procedure": "label review",
  "recording_tool": {"name": "hand-written", "version": "1"},
  "ci_not_applicable_reason": "requires-human-judgement"
}
```

- `material` lists the committed files that were examined.
- `finding` is `pass` or `fail`.
- `ci_not_applicable_reason` is `requires-human-judgement`, `external-material` or `physical-environment`.

Only the commit that first added a file counts. To record a new inspection, add a new file; an edited record is not admitted. The person who inspected must be an owner listed in the allowed-signers file, and commits the file with their signature:

```sh
git add spec/evidence/inspections
git commit -S -m "Record label inspection"
```

## Record a waiver

A waiver says that a named owner does not require the act. It is never a pass. Save this as `spec/evidence/waivers/vent.json`:

```json
{
  "protocol": "quoin.waiver/v1",
  "obligation": "FR-001-AC-2",
  "target": {
    "source": "acceptance-criterion",
    "document": "spec/functional/FR-001-alarm.md",
    "id": "FR-001-AC-2",
    "origin": "authored-row"
  },
  "approval_ref": "CAB-12",
  "reason": "No enclosure exists for the first prototype."
}
```

```sh
git add spec/evidence/waivers
git commit -S -m "Waive the vent inspection"
```

## Read the result

Both paths must be absolute:

```sh
quoin matrix --repo . \
  --engineering-assurance "$(command -v engineering-assurance)" \
  --allowed-signers "$HOME/allowed_signers" \
  --json |
  jq '.requirements[].criteria[] | {id, status: [.analysis_evidence[] | .status]}'
```

```json
{"id": "FR-001-AC-1", "status": ["qualified-record"]}
{"id": "FR-001-AC-2", "status": ["waived"]}
```

## Result

An inspected criterion reads `qualified-record` and a waived one `waived`. The `evidence_status` column covers recorded test runs only. For both criteria it reads `no run evidence` when the evidence store holds no run, and `undischarged` once it holds one.

Any other status comes with a `cause` and a `detail`:

| `cause` | Typical reason |
| --- | --- |
| `unevaluated` | No verifier was given, the commit is not signed, or no trust decision applies. |
| `qualification-rejected` | The signer is not in the allowed-signers file, or the criterion does not have the method `Inspection`. |
| `wrong-revision` | A `material` file changed after the inspection was committed. |
| `failed` | A question has the finding `fail`. |

An inspection whose `material` lists only files of monitoring sessions qualifies nothing. It [closes a violation](how-to-monitor-access-logging.md#close-a-violation) that a session recorded.

Do not delete or rewrite a signed record in an unsigned commit: `quoin matrix` then stops until the record is restored or an owner signs the removal. A shallow clone admits no signer.
