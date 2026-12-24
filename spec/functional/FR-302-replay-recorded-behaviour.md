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
60, at most 3600) and `json_stdout` (compare standard output as JSON values).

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

## Dependencies

- **Upstream**: [FR-301](./FR-301-reconcile-source-and-target-data.md).
