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

The Quoin runtime SHALL bound every `engineering-assurance` call that carries a
request, online or offline, by a time limit and by a separate byte limit on
each of stdout and stderr. A call that exceeds a limit SHALL return a refusal
that names the limit and the stream, and SHALL return none of the output.

## Scope

- Applies to the runtime's two request-carrying verifier calls,
  `engineering_assurance_call` and `engineering_assurance_call_offline`.
- The defaults are 120 seconds and 16 MiB per stream. A caller of the offline
  call can supply its own limits.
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
