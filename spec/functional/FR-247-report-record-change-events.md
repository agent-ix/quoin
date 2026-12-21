---
id: FR-247
title: "Report record change events between two revisions"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-248"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-029"
    type: "references"
---

# FR-247: Report record change events between two revisions

## Description

Tracked by Linear PLAT-2368. A workflow engine such as n8n needs to learn when
a record in the repository was created, changed or removed, so it can start a
flow, remind a person or update the client's tracker. `quoin events` SHALL
compare the records of two git revisions and report one event per record
created, changed or removed, in the payload FR-248 publishes.

The records and their fields are whatever the installed modules define. Quoin
does not decide which change needs a person: it reports the facts, and the
engine routes on the record type and the changed fields. No event approves,
signs or closes a record.

## Inputs

- `--repo <dir>`, the checkout (default `.`).
- `--base <rev>` and `--head <rev>`, two revisions of that checkout. `--head`
  defaults to `HEAD`.
- `--scope <dir>`, the directory inside the checkout that holds the records
  (default `spec`).
- `--repository <owner/name>`, the repository identity written into each
  event. Without it the identity is omitted.

## Outputs

- One canonical JSON object on stdout: the record events envelope of FR-248,
  with the schema version, the repository, the full base and head commit
  ids, and the events in path order.
- Each event carries an id, a kind (`created`, `changed` or `removed`), the
  record's id, type, title and path, and for `changed` the list of changed
  frontmatter fields with their values before and after.

## Behavior

- Quoin SHALL resolve both revisions to full commit ids and refuse a revision
  that does not resolve.
- Quoin SHALL read the Markdown files under the scope that differ between the
  two revisions, without rename detection, and read each file's content at
  each revision from git, not from the work tree.
- A file is a record when its frontmatter has a string `id` and a string
  `type`. A file that is a record at neither revision produces no event.
- A record present only at head is `created`; only at base is `removed`. A
  record at both revisions whose frontmatter differs is `changed`; a record
  whose frontmatter is unchanged produces no event, even when its body
  changed.
- A changed field is a top-level frontmatter key whose value differs. Scalar
  values are reported as strings; a list or map value is reported as its
  canonical JSON text. A key absent on one side is reported with an empty
  value on that side and `present` false.
- The event id SHALL be the SHA-256 of the head commit, the path and the kind,
  so a repeated run over the same revisions yields the same ids and an engine
  can drop duplicates.
- The command SHALL write nothing to the repository.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-247-AC-1 | Between two commits that add one record, change the status of a second and delete a third, the command reports exactly one created, one changed and one removed event, in path order, with the record id, type, title and path. | Test |
| FR-247-AC-2 | A changed event lists exactly the top-level frontmatter keys whose values differ, with before and after values as strings, and a key added on one side reported with `present` false on the other. | Test |
| FR-247-AC-3 | A file whose body changed but whose frontmatter did not, and a Markdown file without `id` and `type`, produce no event. | Test |
| FR-247-AC-4 | Running the command twice over the same revisions yields byte-identical output, and each event id is the SHA-256 of head commit, path and kind. | Test |
| FR-247-AC-5 | An unresolvable base or head revision is refused with a named diagnostic and no payload. | Test |
| FR-247-AC-6 | The output validates against the record events schema of FR-248. | Test |
