---
title: Record a manual inspection or a waiver
type: how-to
description: Sign an inspection result or a waiver and see it in the test matrix.
---

# Record a manual inspection or a waiver

Record what a person found when inspecting a requirement, or decide not to require an inspection, and see the result in the test matrix. A signed commit, or for an inspection a signed response from Signet, states who decided.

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
3. Record the inspection, with a signed commit or with a signed response.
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

The two ways to record an inspection use two protocols. A decision that names one of them, as this one names `quoin.inspection-attestation/v1` in `inputContract`, does not cover the other. For inspections with a signed response, record a second decision that names `quoin.inspection-attestation/v2`. A decision that names neither protocol covers both.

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

## Record the inspection with a signed response

Use this way when the person signs with Signet instead of signing the commit. Anybody, an agent included, can prepare and commit the files. Only the response of a trusted signer admits them.

An owner first adds two files to the protected default branch:

- the signer's line in `.engineering-assurance/allowed_signers`. With `namespaces="signet.manual-attestation.v2"` before the key, the key can sign inspections and no commits.
- the output of `signet trust export` as a `.json` file in `.engineering-assurance/signet/`

When a person changes to a new key, keep the old line, and give it no `valid-before` date. Without the line, the inspections signed with the old key no longer count.

1. Merge the material that you inspect to the protected branch.
2. Write `spec/evidence/inspections/label.json` as above, with these differences, and commit it:
   - `protocol` is `quoin.inspection-attestation/v2`.
   - `performed_revision` is the full id of the merged commit.
   - `targets` has exactly one entry.
3. Write the request. The command shows what the signature will cover and signs nothing:

   ```sh
   quoin evidence request-signature \
     --attestation spec/evidence/inspections/label.json \
     --github-repository owner/name \
     --signer "$HOME/signer.json" \
     --output "$HOME/label.request.json"
   ```

   `signer.json` is the output of `signet trust export`. The command needs `gh`, to ask GitHub for the protected branch.
4. The person who inspected signs it:

   ```sh
   signet sign --request "$HOME/label.request.json" \
     --output spec/evidence/inspections/label.json.signet
   ```

   Read the obligation and the result in the text that you sign.
5. Commit the response.

A changed record needs a new response, and a copied response admits no other record. To correct an inspection, add a new record. If a pass that you withdrew comes back, record a new inspection that fails.

The response names the repository. After you rename the repository, its earlier responses no longer count.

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

For inspections with a signed response, add `--github-repository owner/name` and, for each signer, `--signet-signer "$HOME/signer.json"`. With `--allowed-signers-from-base-branch` in place of `--allowed-signers`, both kinds of trust come from the protected branch and `--signet-signer` is not needed. The check uses the `ssh-keygen` on `PATH`, which must know the type of the key.

## Result

An inspected criterion reads `qualified-record` and a waived one `waived`. The `evidence_status` column covers recorded test runs only. For both criteria it reads `no run evidence` when the evidence store holds no run, and `undischarged` once it holds one.

Any other status comes with a `cause` and a `detail`:

| `cause` | Typical reason |
| --- | --- |
| `unevaluated` | No verifier was given, the commit is not signed, no signed response is committed, or no trust decision applies. |
| `qualification-rejected` | The signer is not in the allowed-signers file, the response does not match the record, or the criterion does not have the method `Inspection`. |
| `wrong-revision` | A `material` file changed after the inspection was committed, or after `performed_revision`. |
| `failed` | A question has the finding `fail`. |

A failed inspection with a signed response that cannot be checked here still keeps its criterion from passing, even when an older inspection passed. The detail names the record and what is missing, for example `--signet-signer`.

An inspection whose `material` lists only files of monitoring sessions qualifies nothing. It [closes a violation](how-to-monitor-access-logging.md#close-a-violation) that a session recorded. Only an inspection with a signed commit does this.

Do not delete or rewrite a signed record, or its `.signet` file, in an unsigned commit: `quoin matrix` then stops until the record is restored or an owner signs the removal. A shallow clone admits no signer.
