---
id: NFR-046
title: "A verifier call is bounded in time and output"
type: NFR
quality_attribute: reliability
relationships:
  - target: "ix://agent-ix/quoin/FR-188"
    type: "constrains"
---

# NFR-046: A verifier call is bounded in time and output

## Statement

The Quoin runtime SHALL bound every `engineering-assurance` call by a time
limit and by a separate byte limit on each of stdout and stderr. A call that
exceeds a limit SHALL return a refusal that names the limit and the stream, and
SHALL return none of the output. On Unix, when SIGINT, SIGTERM or SIGHUP ends
Quoin, the runtime SHALL end the process group of every running verifier first.

## Scope

- Applies to every verifier call: the request-carrying calls, online and
  offline, and the `--version` call.
- The defaults are 120 seconds and 16 MiB per stream. A caller of the offline
  or version call can supply its own limits.
- A signal Quoin was started to ignore stays ignored. This is detected on Linux.
- The call is complete only when the request is written, both streams have
  reached end of file and the process has exited. A process the verifier
  started that keeps a stream open therefore falls under the time limit.
- On Unix a refusal ends the verifier's process group.

## Rationale

A verifier that hangs or floods would otherwise hang its caller or exhaust its
memory, and a truncated result could be read as a verdict.

## Measurement and Evaluation

| Metric | Target | Threshold | Method |
| --- | --- | --- | --- |
| Verifier calls that return output past a limit | 0 | 0 | Test |

## Verification

Run the runtime against stand-in verifiers with short injected limits, one for
each acceptance criterion.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| NFR-046-AC-1 | Given a verifier that does not finish within the time limit, including one that never reads its request, the call returns a refusal naming the time limit | Test |
| NFR-046-AC-2 | Given a verifier that writes more than the byte limit to stdout or to stderr, the call returns a refusal naming that stream and the output limit | Test |
| NFR-046-AC-3 | Given a verifier that exits while a process it started keeps a stream open, the call still returns, with a refusal naming the time limit; on Unix a process left in the verifier's group is ended | Test |
| NFR-046-AC-4 | Given output of exactly the byte limit on each stream, the call returns all of it with the exit status, zero or not; one byte more is refused | Test |
| NFR-046-AC-5 | Given a missing executable, the call returns a refusal that says the verifier is unavailable | Test |
| NFR-046-AC-6 | Given a verifier whose `--version` call hangs or floods a stream, the call returns the same refusal as a request-carrying call | Test |
| NFR-046-AC-7 | On Unix, given SIGINT, SIGTERM or SIGHUP while calls are running, every verifier group is ended and Quoin dies of that signal; after the calls, the signal still ends Quoin | Test |
