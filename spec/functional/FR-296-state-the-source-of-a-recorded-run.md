---
id: FR-296
title: "State the source of a recorded run"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: extends
---
# FR-296: State the source of a recorded run

## Description

When `quoin evidence record` stores a run, Quoin SHALL state in the record the Git
object ids of the files that the run covered, or that the source is not known.

Without them a run can be ordered against a change only by time. A rebase that
brings in an older commit of somebody else, a squash merge that puts a later fix and
the run into one commit, or a run with uncommitted edits then reads as a run of code
that it never saw. A commit id does not help: after a rebase or a squash merge the
commit is gone, and it says nothing about uncommitted edits. An object id depends only
on the content, so a reader can compare it with any later commit.

Quoin runs no suite (FR-030-CON-1). It reads the files when the result is recorded,
and it states nothing that it did not read.

## Inputs

| Input | Meaning |
| --- | --- |
| `--results <file>` | The result file. The time at which it was last written is the end of the run. |
| `--imported` | The caller says that the results come from another checkout. Quoin cannot see that by itself. |
| `spec/evidence/footprints.yaml` | What a person declares that each suite covers. It is optional. |
| the working tree of `--repo` | The covered files, as they are on disk. |

The footprint file is a closed mapping with `protocol: quoin.evidence-footprint/v1`
and `suites`, a mapping from a suite id to a list of files or folders, relative to
`--repo`.

## Outputs

The run record has `schemaVersion` 3 and the member `source`, in one of two forms. The
first form has the member `unstatedTests` when a test of the run is in it:

```json
{ "state": "read",
  "objects": { "src/core": { "mode": "040000", "id": "<object id>" },
               "tests/core.rs": { "mode": "100644", "id": "<object id>" } },
  "unstated": { "src/misspelled": "no-file" },
  "unstatedTests": { "works[1]": "name-not-in-source" } }
```

```json
{ "state": "not-known", "reason": "imported-result" }
```

`mode` and `id` are what `git ls-tree <commit> <path>` shows for a commit that holds
the same content. A path is relative to `--repo` and has no `/` at its end.

| `reason` for the whole run | Meaning |
| --- | --- |
| `not-a-git-repository` | `--repo` is in no Git repository. |
| `git-failed` | `--repo` is in a repository, and Git is missing or could not read it. |
| `imported-result` | The caller gave `--imported`. |
| `results-time-not-known` | The results came from standard input, or the caller gave no time for them. |

| Reason for one path in `unstated` | Meaning |
| --- | --- |
| `no-file` | No file is at the path or below it, or only files that the repository ignores. |
| `changed-after-results` | A file or a folder there was changed after the results were written. |
| `evidence-store` | The path is in `spec/evidence` or contains it, and each recording changes that folder. |
| `submodule` | A submodule or another repository is at the path or below it. |
| `converted-by-git` | An attribute (`filter`, `ident`, `working-tree-encoding`) makes Git store other content than the file has, for example with LFS. |
| `name-not-utf8` | A file name there, or the target of the link, is not UTF-8. |
| `outside-repository` | The link leads out of `--repo`. |
| `link-loop` | The link leads back to itself. |
| `unreadable` | The file, the link or a folder could not be read. |
| `ignored-by-user-config` | An ignore rule of the user's own Git configuration names a file there. The file is in `unstated` under its own path too. |

`unstatedTests` maps the name of each test that the run connects to a criterion, and
that the source scan does not hold, to `name-not-in-source`. Its file is not known.

## Behavior

### What a run covers

- The covered paths SHALL be these, and Quoin SHALL add none by inference:
  1. the entries that the footprint file declares for the suite;
  2. the files of each test that the run connects to a criterion with a pass: the file
     that its result names if the source scan finds the test there, otherwise each file
     in which the scan finds a test of that name;
  3. the requirement document of each of these criteria.
- When the footprint file has no entry for the suite, the record SHALL state the tests
  and the documents only. A reader sees from this that no footprint was declared.
- If the footprint file is not a valid one, or an entry of the suite is empty, absolute,
  has a `.` or `..` part, a backslash or a drive letter, contains one of `*?[]{}` or
  starts with `!`, then Quoin SHALL refuse the recording, name the entry and write
  nothing.

### How the ids come about

- The id of a folder SHALL be the id of the tree of its files on disk: the tracked ones
  and the untracked ones that no ignore rule of the repository names. A file that is
  committed later without a change therefore gives the same id.
- If an untracked file that only the user's own Git configuration ignores is at a
  covered path or below it, then Quoin SHALL NOT state that path, because no commit of
  this user holds the file.
- A tracked file that is not on disk SHALL NOT be in the tree.
- Quoin SHALL hash the content on disk and SHALL NOT take an id from the index. It SHALL
  convert line endings as Git does when it adds the file, which keeps CRLF under
  `text=auto` or `core.autocrlf` when the index holds the file with CRLF.
- Quoin SHALL NOT change the repository, its index or its object store, and SHALL NOT
  start a filter, a hook or another program that the repository configures.
- If one file below a folder cannot be stated, then the folder SHALL be in `unstated`
  with that reason.

### Links

- A symbolic link counts as the link itself, with mode `120000`. In addition Quoin SHALL
  follow each link that is a covered path, that a covered path passes through, or that
  is below a covered folder, also over several links, and SHALL treat the place where it
  ends as covered.
- For a covered path that passes through a link, the record SHALL state the link and the
  place where the path ends, and not the path itself.
- If a link leads out of `--repo`, to no file or back to itself, then the link SHALL be in
  `unstated` with its reason, and a folder that contains the link keeps its id.

### After the run

- If a covered file, or a folder below a covered folder that the repository does not
  ignore, was changed on disk after the results were written, then the path SHALL be in
  `unstated` as `changed-after-results`. Quoin SHALL read the times after it hashed the
  content.
- If a folder above a covered path was moved or replaced after the results were written,
  then the path SHALL be in `unstated` as `changed-after-results`.
- If a link on the way to the end of a path was changed after the results were written,
  and no other way leads there, then the end SHALL be in `unstated` as
  `changed-after-results`.
- When the store already holds the same run and only the source differs, then recording
  it again SHALL keep the stored source and SHALL change no byte of the record.

### Readers

- `source` SHALL be present when `schemaVersion` is 3, and it can be present when it is 4, the
  version of a run with `measuredSuite` (FR-030-AC-72). No other version has it. A reader can so refuse a
  version that it does not know before it looks at another member.
- A record with `schemaVersion` 1 has no `source`. Its source is not known. It stays
  readable, byte for byte.
- A path that is in neither list was not covered as far as the record knows. A reader
  SHALL NOT take it as unchanged.
- The run of a monitoring session has no `source`: it is about a running system. A scan
  record has none either. Both SHALL refuse `--imported`.

## Limits

- An edit that was made while the suite still ran is not seen, because Quoin does not
  run the suite.
- A result file that was copied from another checkout looks like one of this checkout.
  The caller has to say `--imported`.
- A moved folder that then also got a new entry has the times of a folder that only got
  an entry, because a file system keeps no record of the move.
- The end of the run is the time of the file that is recorded. When a step converts the
  results of the tool, an edit between the run and that step is not seen.
- An ignored file can influence a test and is not in any id.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-296-AC-1 | In a Git repository, a new run has `schemaVersion` 3 and a `source` whose `objects` holds each footprint entry of the suite, the file of each test that the run connects to a criterion, and the document of that criterion. Each `mode` and `id` equals what `git ls-tree` shows after exactly these files are committed. | Test |
| FR-296-AC-2 | After a run is recorded, a fix of a covered file and a squash of the run and the fix into one commit, the recorded id differs from that of the commit. | Test |
| FR-296-AC-3 | After a rebase that brings an older commit of another person under the run, the recorded id differs from that of the new head when the commit changed a covered file, and is equal when it did not. | Test |
| FR-296-AC-4 | A run with an uncommitted edit has the id of the edited file. It differs from the head and equals the commit that later holds the edit. The same holds for a new file that is not tracked yet and for a deleted one. | Test |
| FR-296-AC-5 | A run on a branch that lacks a change of the main branch differs from the merge of the two. | Test |
| FR-296-AC-6 | A path without a file, in or around the evidence store, with a submodule below it, or with a `filter` attribute, with a file that cannot be read, or with a file that only the user's Git configuration ignores is in `unstated` with its reason and not in `objects`; the other paths of the run are still stated. | Test |
| FR-296-AC-7 | A covered file that was edited, added or deleted after the results file was written gives `changed-after-results` for each covered path that contains it, also an untracked file that leaves an empty folder. So does a file that changes between the listing and the hash, a folder above a covered path that was replaced, and a link that was switched, whose new end is not stated. A change in an ignored folder changes nothing. | Test |
| FR-296-AC-8 | Outside a Git repository, with `--imported`, with results from standard input, and in a repository that Git cannot read the source is `not-known` with the reason of each. A scan with `--imported` is refused. | Test |
| FR-296-AC-9 | A link below a covered folder that leads over a second link to a file outside that folder adds the object of the second link and of the file. A covered path that passes through a link adds the link and the end. A link out of the repository gives `outside-repository`, links in a circle give `link-loop`, and a link to nothing gives `no-file`; each names the link, and the folder keeps its id. | Test |
| FR-296-AC-10 | An invalid footprint file, and an entry of the suite with a pattern or a `..` part, are refused naming the entry, and no file of the store changes. A suite without an entry gets its tests and documents. | Test |
| FR-296-AC-11 | A record with `schemaVersion` 1 reads and is written back byte for byte. A record with `source` and another version, with version 3 and no `source`, with a path in both lists, or with a malformed mode or id is refused. | Test |
| FR-296-AC-12 | Recording a stored run again after a covered file changed leaves its bytes as they are, also when an earlier version stored it without a source. A run with other results at that key is still refused. | Test |
| FR-296-AC-13 | The recording leaves the index and the object store of the repository as they were, starts no filter that the repository configures, and gives the id that Git gives to a file with converted line endings, also to one that the index holds with CRLF. | Test |
| FR-296-AC-14 | When a suite is renamed after a failed run, the failure of the old suite still counts against its criterion beside the pass of the new one, and both records state the same ids for the same files. | Test |
| FR-296-AC-15 | `quoin evidence record` prints one line that names the reason when the source is not known, one line for each unstated path with its reason, and one line for each test of `unstatedTests`. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) (the store, the bindings and the
  origin of a test).
- **Downstream**: a reader that decides whether a recorded run still speaks for a
  release.
