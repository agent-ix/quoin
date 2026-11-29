---
title: Verify approvals during clause discharge
type: how-to
description: Sign an approval for a discharge fact and have Quoin verify it.
---

# Verify approvals during clause discharge

Use this procedure when a clause names the roles that must approve it before a recorded fact can discharge it.

## Before you start

Install Quoin, Engineering Assurance, Git with SSH signing, and Python 3 with `rfc8785`.

You need a binding report (`binding.json`) whose clause set declares `approvalRoles` on at least one clause. The clause sets in the default modules declare none, so you need a module with your own approval roles. A small module is two files in one directory. `manifest.yaml`:

```yaml
name: controls
version: 0.1.0
clause_sets:
  - rules.yaml
```

`rules.yaml`:

```yaml
schemaVersion: clause-set-v1
authority: example
id: controls
title: Example controls
version: "1.0.0"
rights:
  structure: original
  text: none
clauses:
  - id: CTRL-1
    force: mandatory
    approvalRoles: [security-reviewer]
```

Install the module, so Quoin can read its approval roles, and write the binding report with Quire. Give both commands the module's absolute path:

```sh
quoin module install path:/path/to/controls
quire clauses evaluate --module /path/to/controls \
  --authority example --set controls --version 1.0.0 \
  --format json > binding.json
```

Without the install, `record-discharge` refuses each fact with `no-clause-policy`.

A `direct` fact discharges only a clause that lists no expected outputs. For a clause with outputs, each evidence reference must be of a kind that an output names as its producer. Quoin reads no producer kinds from clause sets, so such a fact is refused with `no-producer`. When every output of a clause is a customer procedure, the refusal is `customer-owned`.

A `disposition` fact is not subject to the producer rule. For a customer-procedure clause, only a `delegated` disposition with a rationale and an approval reference discharges it.

## Write the facts

1. Prepare `discharge-facts.json` with one fact for each clause. Evidence references name retained records in the store.

```json
[
  {
    "kind": "disposition",
    "clauseId": "CTRL-1",
    "decision": "delegated",
    "owner": "platform-team",
    "rationale": "handled by the platform",
    "approvalRef": "approval-ctrl-1",
    "attestation": {
      "attestedBy": "reviewer@example.test",
      "authority": "security-review",
      "attestedAt": "2026-11-25T00:00:00Z",
      "expiresAt": "2027-11-25T00:00:00Z"
    }
  }
]
```

A `direct` fact has `kind`, `clauseId`, `evidenceRefs`, `attestation` and `approvalRef`, with a reference such as `evidence://runs/SUITE-001/<run file name without .json>`. For a `direct` fact, `attestedBy` must equal the verified approver.

## Sign each approval

2. Compute the digest of one fact without its `approvalRef`:

```sh
digest=$(python3 - discharge-facts.json CTRL-1 <<'PY'
import hashlib, json, sys, rfc8785
fact = next(f for f in json.load(open(sys.argv[1])) if f["clauseId"] == sys.argv[2])
fact.pop("approvalRef", None)
print("sha256:" + hashlib.sha256(rfc8785.dumps(fact)).hexdigest())
PY
)
```

3. Create the signed annotated tag named by `approvalRef`. The record id is `<authority>/<set id>/<version>/<clauseId>` from the binding report. The three trailer lines go in one `-m` argument. `Signed-off-meaning` is exactly one of the clause's approval roles.

```sh
git -c gpg.format=ssh -c user.signingkey="$HOME/.ssh/approval" \
  tag -s approval-ctrl-1 -m 'Approve CTRL-1' \
  -m "Approved-Record-Id: example/controls/1.0.0/CTRL-1
Approved-Record-Digest: $digest
Signed-off-meaning: security-reviewer"
```

4. List the signer in an allowed-signers file as `<approver> <public key>`:

```sh
printf '%s %s\n' 'reviewer@example.test' "$(cat "$HOME/.ssh/approval.pub")" > allowed_signers
```

## Record the facts

5. Store the facts with the binding report and the verifier:

```sh
quoin evidence record-discharge \
  --repo . \
  --binding binding.json \
  --facts discharge-facts.json \
  --engineering-assurance /absolute/path/to/engineering-assurance \
  --allowed-signers "$PWD/allowed_signers" \
  --json
```

The command writes one file per fact under `spec/evidence/discharge/` and prints their paths. If any approval fails, it writes no fact and names each reason.

## Build the discharge report

6. Evaluate the binding report at an explicit instant with the same verifier and trust file:

```sh
quoin discharge \
  --repo . \
  --binding binding.json \
  --as-of 2026-11-26T00:00:00Z \
  --engineering-assurance /absolute/path/to/engineering-assurance \
  --allowed-signers "$PWD/allowed_signers" \
  --json
```

## Expected output

A verified fact appears under `binding.direct` or `binding.dispositions` with `verifiedApprover`:

```json
{
  "clauseId": "CTRL-1",
  "state": "disposition",
  "verifiedApprover": "reviewer@example.test",
  "fact": {"approvalRef": "approval-ctrl-1"}
}
```

Without the verifier flags, an approval-class clause stays in `binding.open` with `approval-verifier-unavailable`.

## Verify the result

Read `binding.direct`, `binding.dispositions` and `binding.open`. Check that each approved entry names the expected approver, and that open clauses state why the fact did not discharge them.
