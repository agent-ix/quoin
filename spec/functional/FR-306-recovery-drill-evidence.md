---
id: FR-306
title: "Accept a signed recovery drill as evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-305"
    type: "references"
  - target: "ix://agent-ix/quire-rs/FR-106"
    type: "references"
---

# FR-306: Accept a signed recovery drill as evidence

## Description

`quoin recovery-evidence <system>` SHALL say which recovery drill, if any, is
evidence for a system, why every other drill is not, and which clauses ask for
a drill and for which parts of its record. It SHALL NOT say that a clause is
met.

## Inputs

- The system, `--repo`, `--module` and `--as-of`, as [FR-305](./FR-305-recovery-query.md)
  reads them. The modules name the record types and the clause sets.
- `--signers <file>`: the trusted keys, as an OpenSSH `allowed_signers` file.
  It comes from the person who asks and never from the repositories.

## Behavior

### Signature

- A drill record is signed with an SSH signature (`ssh-keygen -Y sign`) over
  all bytes before its `## Signature` heading, without the blank lines that set
  the heading apart, in the namespace `quoin-recovery-drill:<system address>`.
- The section holds one code block with the signature and nothing after it.
- A record without the section is unsigned. A second section, text after the
  block, or a block that is not one signature from its `BEGIN SSH SIGNATURE`
  line to its `END SSH SIGNATURE` line, is refused.
- A signature of another namespace, by a key that is not trusted for that
  namespace, or that does not match the record, is refused.
- The signers file holds one key on each line: a name, an optional
  `namespaces="..."` list, `ssh-ed25519` and the key. Any other option or key
  type, a line that cannot be read, and a file without a key are refused with
  an error and no answer.

### Which drill counts

- Only a drill that names the system with `drills` can count for it.
- Only the latest drill of the system that has run can count. An earlier pass
  never counts after a later drill, whatever that drill shows.
- It counts when its signature holds and FR-305 finds it in effect with no gap:
  it passed, every step passed, it met its target, its validity covers the time
  of the question, and its runbook, backup and target are the system's.
- Nothing counts when a later drill can be hidden: a file that was not read, an
  id that two records have, a drill that names no one system, a drill with a
  repeated key or unread text, a drill of the system without a readable end, or
  a record that is not read as a drill and either has a type or object written
  like `recovery_drill` or names the system with `drills`.
- A drill of record source `imported`, a client's own signed restore result, is
  judged the same way.

### Clauses

- The answer lists every clause of the loaded clause sets that asks for the
  evidence kind `recovery-drill`, with the facts it needs, and `decision`
  `for_a_person`.
- The counted drill shows a fact when its type places it (quire-rs FR-106) and
  the linked records bear it out: `backup_check` needs a passed check of the
  backup that it restored from, dated no later than the day the drill started
  and no more than the backup's `retention_days` before it; `plan` needs a runbook whose restore order keeps
  the system's dependencies, and `lessons` needs at least one corrective action.
- A clause lists the needed facts that no counted drill shows as `missing`.

### What the signature covers

- The signature covers the drill record only. The system, what it needs, and the
  records that the drill links to are read unsigned, and a change to them is not
  detected. The counted drill lists them as `unsigned_records`.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-306-AC-1 | A passed, signed drill in effect is counted, with its signer and the parts it shows, under each clause that asks for it. | Test |
| FR-306-AC-2 | An unsigned, changed or wrongly signed record, or one with an unreadable or repeated signature block or text after it, is not counted, and the report says why. | Test |
| FR-306-AC-3 | A key that is not trusted, or not for that system, is refused; a signers file that cannot be used as written stops the command. | Test |
| FR-306-AC-4 | A drill signed for another system, and a drill of another system, does not count for this one. | Test |
| FR-306-AC-5 | A failed, partial, expired, future-dated, over-target or superseded drill is not counted, the report says why, and nothing counts while a later drill can be hidden. | Test |
| FR-306-AC-6 | Each clause lists the parts it needs and those that are missing; a part that the linked records do not bear out is missing. | Test |
| FR-306-AC-7 | An imported drill signed by the client's key counts in the same way. | Test |
| FR-306-AC-8 | No answer says that a clause is met. | Test |

## Dependencies

The record types are those of the governance and operational modules, and the
operational module declares the kind `recovery-drill`. The clause packs name it.
The sample test reads that module from its own checkout. The ref that the
workflows check it out at moves to the commit that declares the kind once that
commit is merged.
