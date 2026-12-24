---
id: FR-302
title: "Replay a behaviour corpus against a new program"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-301"
    type: "depends_on"
---

# FR-302: Replay a behaviour corpus against a new program

## Description

When `quoin reconcile` is given a corpus of inputs and a new program, Quoin SHALL run
the program on each case and name every difference from the expected outputs, which
are those the corpus recorded from the old program, or those of the old program run on
the same inputs. The difference, explanation and verdict are those of FR-301.

## Inputs

`replay` of the request has `corpus` (a JSON Lines file), `new` and optionally `old`,
each `{"program": <name or path>, "args": [...]}`, optionally `timeout_seconds` (default
60, at most 3600), `json_stdout` (compare standard output as JSON values) and `masks`.

A mask declares one place where a program writes a generated value:
`{"in", "field"?, "shape", "prefix"?, "identity"?}`.

- `in` is `stdout`, `stderr` or `file:<path>`; a `*` in the path stands for any part of
  one path segment.
- `field` is a path of `/`-separated member names or array indexes, `*` for any one, into
  the JSON value of the text, or into each line of a JSON Lines text. Without `field` the
  mask covers every value of the shape in the text.
- `shape` is `uuid` (lower-case, hyphenated), `timestamp` (RFC 3339) or `sha256` (64
  lower-case hex digits).
- `prefix` is literal text written directly before the value, such as `evt_`.
- `identity` (default `true`) keeps which values are equal; `false` does not, for values
  such as clock readings whose equality is chance.

A case has `id` and optionally `args` (added after those of the program), `stdin`,
`files` (relative path to text, placed in the working directory) and `expect`:
`exit`, `stdout`, optionally `stderr`, `executable` (the executable files) and `files`, the whole working directory after
the run. Without `expect.files` the directory is expected to hold the case `files`
unchanged.

## Behavior

- Quoin SHALL run each program for each case in a new empty directory that holds only
  the case files, with the case input on standard input. A program path with a
  separator is relative to the directory of the request.
- Without `old`, each case SHALL have `expect`. With `old`, each case SHALL have none. Else
  the request is refused with exit 3.
- Quoin SHALL write the path of the case directory in standard output, standard error
  and written files as `{case-dir}` before it compares them, so a corpus states that
  token where the old program printed its directory.
- The report SHALL state each program with its arguments and the SHA-256 of its file,
  the time limit, whether `json_stdout` was set and the number of cases.
- Quoin SHALL compare each empty directory, named as its path with a final `/`, and
  whether a file is executable, named as `mode:<path>`. It SHALL NOT compare other
  permission bits, directory modes, owners or times, and the report SHALL say so.
- A difference in the exit status, standard output, standard error or a file SHALL be
  `changed` with the case id as key and `exit`, `stdout`, `stderr` or `file:<path>` as
  field. A file that only one side has is `changed` with the other value absent.
- A run of the `old` program that reaches the time limit SHALL refuse the run with exit
  2, because its outputs are not known.
- The exit status of a program that was stopped for its time limit SHALL be `timeout`,
  and of one ended by a signal `signal <n>`.
- A corpus without cases, a case id given twice (named), an unknown case member, a
  case path that leaves the directory, a program that cannot be started, output over
  8 MiB and a symbolic link in the directory after a run SHALL refuse the run with
  exit 2.
- When a recorded `expect` has no `stderr`, the report SHALL state the number of cases
  whose standard error was not compared.

## Masks

- Quoin SHALL replace, on both sides before it compares them, only a value of the declared
  shape in a declared place. With `field`, the place SHALL be a JSON string that is
  exactly the prefix and the value; the prefix stays in the text.
- A value of another shape, a missing value and an extra value in a masked place SHALL
  stay a difference, as SHALL a change anywhere else in the same text.
- A value that the case gives in `args`, `stdin` or `files` is not generated and SHALL be
  compared as written, as SHALL a UUID or digest of zeros only. It is the same value in
  another spelling: a UUID or digest in either case, a timestamp of the same instant in
  another offset or number of decimals (cut to the decimals written). A form that is not
  of a shape, such as a date and time without offset, a number of seconds or a UUID without
  hyphens, and a timestamp rounded up, are not recognised as given.
- With `identity`, Quoin SHALL write each distinct value as a placeholder numbered in the
  order of first appearance on its side: standard output, standard error, then files
  present on both sides, then the others, each in path order. Equal values SHALL get one
  number across all masks of the shape, and distinct values distinct numbers. Without
  `identity` the placeholder has no number.
- A timestamp placeholder SHALL keep the layout of the value and its offset as written, so
  that another precision or another offset stays a difference.
- The id of a difference SHALL cover the values as masked, so that it is the same in the
  next run.
- The report SHALL state each mask. An unknown shape or member, an `in` of another form,
  a `field` that does not start with `/` and an empty `prefix` SHALL refuse the request
  with exit 3.
- A mask does not check that a digest is the digest of anything.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-302-AC-1 | A recorded corpus replayed against a program that answers the same exits 0 and states the number of cases run. Against one with a changed output, exit status and written file it exits 1 and names each with its case. | Test |
| FR-302-AC-2 | With `old` and `new`, both get the same arguments, standard input and files, and a difference between them is named. An explanation with its id makes the run pass. | Test |
| FR-302-AC-3 | A duplicate case id, an empty corpus, a program that does not exist and a case with `expect` beside `old` are refused, naming the case where there is one. | Test |
| FR-302-AC-4 | A case that runs longer than the time limit is named with the exit `timeout`. | Test |
| FR-302-AC-5 | Old and new runs that print their directory pass, and a recorded `{case-dir}` matches it. | Test |
| FR-302-AC-6 | The report of a replay states the old and new program, arguments and file digests, the time limit and `json_stdout`. | Test |
| FR-302-AC-7 | An empty directory and an executable file that the recorded run did not leave are each named, and the report states what is not compared. | Test |
| FR-302-AC-8 | Two runs that differ only in masked UUIDs, timestamps and digests, in standard output, a JSON file and a JSON Lines file, pass with `old` and `new` and against a recorded `expect`. | Test |
| FR-302-AC-9 | With those masks, a change of another field, a value of another shape, another UTC offset, a missing and an extra value in a masked place are each named. | Test |
| FR-302-AC-10 | A value used twice on one side and two distinct values on the other is named, in both directions. With `identity` false it passes. | Test |
| FR-302-AC-11 | A value the case gives that one side replaces with another is named, and so is a digest of zeros that one side replaces. So is a given instant or UUID that one side writes in another spelling and the other side replaces. | Test |
| FR-302-AC-12 | The report states the masks. A malformed or unknown mask is refused with exit 3. | Test |

## Dependencies

- **Upstream**: [FR-301](./FR-301-reconcile-source-and-target-data.md).
