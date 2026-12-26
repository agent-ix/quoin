---
id: FR-185
title: "Export retained verification evidence as an in-toto Test Result statement"
type: FR
relationships:
  - target: "ix://agent-ix/engineering-assurance/FR-069"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-068"
    type: "references"
---
# FR-185: Export retained verification evidence as an in-toto Test Result statement

## Description

Quoin SHALL export its retained evidence as an in-toto Statement v1 with the
Test Result v0.1 predicate, so consumers can attest the statement using the
subject supplied by the caller. The consumer contract is
[Engineering Assurance FR-069](ix://agent-ix/engineering-assurance/FR-069),
which this requirement adopts unchanged. The predicate fields conform to the
[in-toto Test Result predicate](https://github.com/in-toto/attestation/blob/main/spec/predicates/test-result.md).

## Inputs

- `--subject <subject.json>`: a non-empty JSON array of in-toto resource
  descriptors supplied by the caller. Each descriptor SHALL include a
  `digest.sha256` value containing exactly 64 lowercase hexadecimal characters.
  Each descriptor SHALL also include a non-empty `annotations.revision` string.
  All descriptors in one export SHALL carry the same revision. Those
  caller-supplied digests bind the statement to artifact content; the revision
  annotation identifies the immutable candidate revision whose evidence is
  being exported. Quoin computes no digest and does not resolve the revision.
- `--execution-provenance <provenance.json>`: the JSON Sigstore bundle produced
  by the signed source release workflow and authenticated by the Engineering
  Assurance release-evidence verifier under its existing trust policy. Its
  DSSE envelope contains an in-toto Statement v1 whose predicate type is
  `application/vnd.agent-ix.execution-provenance.v2+json`. The closed predicate
  contains `version`, `sourceRevision`, `suiteDeclarationsSha256`, the complete
  computed Quire Test Matrix for that revision, and `runs`: a list of suite id,
  record path, and SHA-256 or `null` when the expected run record is absent. A
  caller-selected obligation list is not an accepted population source.
- `--output <statement.json>`: the destination path for the statement.
- `--evidence-dir <DIR>`: the retained evidence store to read; it defaults to
  `spec/evidence`.

## Outputs

- One RFC 8785 canonical JSON in-toto Statement v1 at `--output`, containing the
  supplied `subject` and the Test Result v0.1 predicate derived from the
  evidence store.
- On failure, no output file is created or replaced.

## Behavior

- When a user runs `quoin evidence export-test-result`, Quoin SHALL read only
  the retained run records and the documents of monitoring sessions beside them,
  `bindings.json`, the maintained suite declarations at
  `spec/evidence/suites.md`, and the execution-provenance file. Quoin SHALL
  NOT read Git state, access the network, or spawn a process.
- The statement SHALL contain exactly `_type`, `subject`, `predicateType` and
  `predicate`, with `_type` equal to
  `https://in-toto.io/Statement/v1` and `predicateType` equal to
  `https://in-toto.io/attestation/test-result/v0.1`.
- The predicate SHALL contain exactly `result`, `configuration`,
  `passedTests`, `warnedTests` and `failedTests`. Its closed deserialization
  type SHALL reject unknown members.
- Quoin SHALL select each suite's run only by the provenance's `recordPath`
  for that suite; a newer record in the store is not selected.
- For each suite used in the export, `configuration` SHALL contain one entry
  with `name` equal to the suite id and annotations `tool` and `timestamp` from
  the selected run for that suite. Entries SHALL be sorted by suite id.
- Quoin SHALL derive the required Test Result population from every active
  criterion whose `method` is `Test` in the computed Test Matrix for the
  immutable source revision identified by the execution provenance and the
  maintained suite declarations for that revision. Active criteria verified
  by other methods, including `Inspection`, are not Test Result obligations.
  Their evidence remains under their declared verification method. Quoin SHALL
  verify the exact suite-declaration bytes against `suiteDeclarationsSha256`
  in the signed payload before deriving this population. Quoin SHALL NOT accept
  a caller-selected subset or infer the population from `bindings.json`.
- The signed source release workflow SHALL produce the version-2 signed
  execution-provenance Sigstore bundle defined by FR-186. The in-toto
  statement's predicate SHALL contain
  the source revision, suite-declaration digest, complete Test Matrix, and
  expected suite/run paths and digests. An absent expected run SHALL be
  represented by a `null` run-record digest. The source revision SHALL be the
  revision used to compute the matrix and execute the declared suites.
- The Engineering Assurance verifier SHALL authenticate the bundle's source
  workflow identity and validate its revision and artifact provenance under
  the FR-069 trust policy before passing the original bundle bytes to Quoin.
  Quoin SHALL
  verify each run-record digest locally before using its population or run
  records. The signature SHALL cover the complete in-toto statement predicate,
  including `testMatrix`. Quoin does not itself verify the DSSE signature:
  authentication is the Engineering Assurance verifier's, performed before
  the bundle reaches Quoin, so Quoin's population is authenticated only to the
  extent the caller ran that verifier. Quoin checks the bundle's DSSE envelope,
  in-toto statement type, predicate type, subject, and closed predicate fields
  and refuses a malformed one.
- The `testMatrix` SHALL be the complete `requirements` array that
  `quoin matrix --json` writes (FR-115): rows
  `{id, criteria: [{id, static_status, method, ...}], ...}`, where
  `static_status` is Quire's coverage status carried verbatim. The required
  population SHALL be the `id` of every criterion whose `static_status` is not
  `retired` and whose `method` is exactly `Test`. A row or criterion of another
  shape, or a criterion without a string `method`, SHALL refuse the export. A
  matrix with no active Test criterion SHALL refuse the export; an empty
  population SHALL NOT yield `PASSED`. Criteria with other methods remain in
  the signed complete matrix but do not receive Test Result verdicts.
- Quoin SHALL require `sourceRevision` and every subject revision to be a full
  lowercase hexadecimal commit id (40 or 64 digits).
- `bindings.json` is not covered by the provenance. Quoin SHALL place an
  obligation in `failedTests` when any retained entry in a provenance-bound
  run has that obligation in its `traceIds` and outcome `fail` or `error`,
  whatever the bindings say.
- Quoin SHALL refuse a run record whose `suite` differs from the suite the
  provenance lists it under.
- Quoin SHALL take a suite's run only from the record the provenance names for
  that suite by `recordPath`, after its bytes match the signed digest. A suite
  the provenance does not list has no run. `recordPath` SHALL be a relative
  path with no root or parent components.
- For every required obligation, Quoin SHALL include exactly one verdict in
  the Test Result lists. An obligation absent from `bindings.json`, or whose
  binding has no symbols, SHALL appear in `failedTests`. An obligation SHALL
  NOT disappear because its run, binding, or symbols are missing. Bindings
  outside the required population SHALL NOT add obligations to result lists.
- Quoin SHALL decide which bound tests count by the shared rule of
  [FR-030](./FR-030-evidence-store.md)-AC-46, with the signed `testMatrix` as the
  source: a test carries a criterion when that criterion's `binders` or
  `test_case_binders` (FR-115-AC-32) name it. The
  statement is about the signed revision, so Quoin SHALL NOT read the source of the
  day, and a later rename does not change the export. The signed matrix does not
  list untagged tests, so it cannot say whether a test without the tag was still in
  the source:
  - A stored origin `tagged` without a binder is withdrawn. When the criterion has no
    `test_case_binders` member, as in a matrix signed by an earlier Quoin, the matrix
    does not name every carrier, so the test is not evaluated.
  - A stored origin `untagged` without a binder is not evaluated.
  - Every other origin follows the table in FR-030.
- An obligation with no test that counts SHALL appear in `warnedTests` when one of
  its tests is not evaluated, and otherwise in `failedTests` as an obligation
  without a binding. It SHALL NOT appear in `passedTests`. An obligation with a
  test that counts is judged by the tests that count.
- A bound test whose entry failed or errored stays failed, whatever its origin.
- For each declared obligation, Quoin SHALL inspect the latest run of every
  bound suite and the symbols named by that binding.
- Each subject descriptor SHALL carry a non-empty `annotations.revision` equal
  to the source revision in the verified execution provenance. Quoin SHALL
  preserve caller subject descriptors and SHALL NOT resolve or replace their
  revision.
- Quoin SHALL consume a new versioned execution-provenance contract. The
  contract SHALL bind the subject revision, complete computed matrix, and
  exact run records without changing the RunRecord schema. FR-030 SHALL
  continue to prohibit commit, revision, content digest, CI association,
  signer, or report fields in RunRecord.
- Readers SHALL continue to read version-1 RunRecord values. Quoin SHALL permit
  a version-1 record to support a verdict only when valid execution provenance
  binds its exact bytes.
- Quoin SHALL refuse the export without creating or replacing output when the
  provenance envelope is absent, malformed, or names a revision that differs from any subject
  descriptor. Quoin SHALL also refuse when a run entry has a non-null digest
  but its referenced run record is absent or its exact bytes do not match that
  digest, or when the signed matrix payload is altered.
- Quoin SHALL refuse the export when `spec/evidence/suites.md` is absent or its
  bytes do not match the suite-declaration digest in valid provenance.
- When provenance is valid and an expected run entry has a signed null digest,
  Quoin SHALL include each obligation requiring that run in `failedTests`.
- When provenance is valid but a required obligation has no binding or has an
  empty symbol set, Quoin SHALL include that obligation in `failedTests`.
- Quoin SHALL NOT refuse the export solely because an expected run entry has a
  signed null digest or an obligation has no binding or symbols.
- Quoin SHALL refuse when subject identity or artifact integrity cannot be
  established. Signature validity and source-identity trust are established by
  the Engineering Assurance verifier before Quoin runs and are not re-checked
  here.
- For each bound symbol that has one or more entries in its selected run,
  Quoin SHALL require at least one entry with that symbol whose `traceIds`
  contains the binding's obligation id before the symbol's outcomes can
  support that obligation. An entry for the symbol with absent, empty, or
  non-matching `traceIds` SHALL NOT by itself satisfy the binding. If the
  symbol is present but no entry relates it to the obligation, Quoin SHALL
  classify the obligation as stale and put it in `failedTests`, not
  `passedTests` or `warnedTests`. This failure is represented in the Test
  Result and does not make an otherwise readable run record an invalid
  evidence store. Run records without `traceIds` remain readable, but an
  existing bound symbol in such a record cannot satisfy this relation. This
  rule does not change the existing missing-run, failed-symbol, skipped-symbol,
  or duplicate-outcome rules.
- When a bound symbol has no entry in the selected run, Quoin SHALL classify
  the obligation in `warnedTests` under the existing rule.
- Quoin SHALL reuse the stale-evidence conditions of
  `quoin-auditor::audit::stale::FindingKind::STALE_EVIDENCE`. A bound suite
  without a recorded run, or a latest bound-symbol outcome of `fail` or
  `error`, makes the obligation stale. If a run contains more than one entry
  for a bound symbol, any `fail` or `error` entry makes the obligation stale;
  a passing duplicate SHALL NOT mask it. This export is run-specific: a scan
  record for the suite does not satisfy the run requirement, so a missing run
  makes the obligation stale even when a scan exists.
- If an obligation is stale under the
  `quoin-auditor::audit::stale::FindingKind::STALE_EVIDENCE` conditions, then
  Quoin SHALL put it in `failedTests`.
- When an obligation is not stale and any bound symbol has outcome `skip` or
  is absent from its run, Quoin SHALL put it in `warnedTests`. If a run contains
  more than one entry for a bound symbol, any `skip` entry warns the obligation
  unless a `fail` or `error` entry makes it stale.
- When an obligation is not stale and every bound symbol has outcome `pass`,
  Quoin SHALL put it in `passedTests`, unless a suite of monitoring sessions
  forbids it as the next items state.
- For each required obligation Quoin SHALL evaluate the state of its suites of
  monitoring sessions with the function that `quoin evidence audit` uses
  ([FR-280](./FR-280-run-and-record-a-monitoring-session.md)), over every session in the store, whether or not the
  provenance names the suite and whether or not a session ever bound the
  obligation. When a suite is not in a good state, Quoin SHALL NOT put the
  obligation in `passedTests`. It goes to `failedTests` where the audit gives
  `stale-evidence`, which is an open violation, a session that is not accepted or
  a binding to a suite of sessions of which none names the obligation, or a
  binding that a session made to a suite that holds none any more.
  Where the audit gives `vacuous-evidence` it goes to `warnedTests`, unless
  another rule puts it in `failedTests`.
- When every suite is in a good state and the monitoring of one of them lost events
  (FR-280, What may be claimed for a period), Quoin SHALL put the obligation in
  `warnedTests` instead of `passedTests`. The statement names no period, so it speaks
  for the whole series. A pause is no loss and does not warn.
- The provenance does not cover those sessions. Quoin SHALL let them take a pass
  away and SHALL NOT let them give one. A session suite that the provenance does not name is still
  a suite without a run for an obligation bound to it.
- The export verifies no signature and reads no Git state (FR-185-CON-1), so it
  cannot tell that a person closed a violation. Quoin SHALL treat every recorded
  violation as open.
- The predicate has no member for a reason. Quoin SHALL write one diagnostic to
  stderr for each obligation that a monitoring session keeps out of
  `passedTests`, with the obligation, suite, timestamp and outcome of the session, or
  with what was lost. It SHALL also write one for each suite of sessions that a passed
  obligation rests on, with the clause and both digests of each version of the rule.
  For a binding to a suite of sessions about another criterion it names what the
  finding of the audit names (FR-280).
- When a session stops the audit because no criterion is known for it, or
  because its document has no run (FR-280), Quoin SHALL refuse the export with
  `evidence_store_invalid`. The known criteria are all criterion ids of the signed
  `testMatrix`, whatever their status and method. It SHALL refuse in the same way
  when the store holds a session and an Inspection attestation that cannot be
  read.
- This export SHALL NOT define a second staleness rule.
- Quoin SHALL sort and deduplicate the three test lists.
- Quoin SHALL place each obligation in exactly one list.
- `result` SHALL be `FAILED` when `failedTests` is non-empty, `WARNED` when
  `failedTests` is empty and `warnedTests` is non-empty, and `PASSED` otherwise.
- Quoin SHALL copy the caller's subject array without computing or adding any
  digest. Quoin SHALL validate that the array is non-empty. Quoin SHALL require
  every descriptor to have a `digest.sha256` of exactly 64 lowercase
  hexadecimal characters and the same non-empty `annotations.revision` string.
- Quoin SHALL refuse to emit `PASSED` unless the execution
  provenance matches the subject revision and proves the complete computed
  Test Matrix population. Missing or malformed provenance SHALL be an export
  error and SHALL leave no output file.
- Quoin SHALL write the canonical statement atomically by writing a temporary
  file and renaming it to the destination only after successful export.
- The command SHALL exit 2 for usage errors or an invalid subject, exit 3 for
  an unreadable or invalid evidence store with diagnostic code
  `evidence_store_invalid` and the relevant path, exit 2 with diagnostic code `evidence_provenance_invalid` for unusable provenance or a subject/provenance revision mismatch, and exit 4 when the output
  cannot be written. It SHALL leave no output file on every error.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-185-CON-1 | The export SHALL not sign the statement, compute the subject, read Git state, access the network, or spawn a process. | Security | Inspection |
| FR-185-CON-2 | Quoin SHALL NOT vendor the in-toto schema or protobuf files. | Maintainability | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-185-AC-1 | A fixture with correctly traced passing evidence, a correctly traced failing symbol, and an obligation bound to a suite without a run exports `result: FAILED`; only the passing obligation is in `passedTests`, and the other two are in `failedTests`. | Test |
| FR-185-AC-2 | A fixture whose only non-pass outcome is a correctly traced `skip` exports `WARNED` with that obligation in `warnedTests`, including when a correctly traced passing duplicate entry precedes the skip; correctly traced all-pass evidence exports `PASSED` with empty `warnedTests` and `failedTests`. | Test |
| FR-185-AC-3 | The output subject equals the supplied array after canonicalization; a non-hex digest, missing `sha256`, missing or inconsistent revision annotation, empty array or non-array subject exits 2 and writes no output file. | Test |
| FR-185-AC-4 | Repeating an export over the same store and subject yields byte-identical output, and reordering the stored runs or bindings does not change the bytes. | Test |
| FR-185-AC-5 | The predicate has exactly the five specified members, deserializes through its closed type, and rejects a predicate with an additional member. | Test |
| FR-185-AC-6 | An unparsable run record, unreadable runs directory, or missing `bindings.json` exits 3 with `evidence_store_invalid` and the relevant path, and leaves no output file; missing or malformed execution provenance leaves no output file. | Test |
| FR-185-AC-7 | A static boundary check establishes that the export path calls no Git, network or process-spawning API. | Inspection |
| FR-185-AC-8 | The consumer-side negative check from Engineering Assurance FR-069-AC-2 is reproducible from Quoin: an export cannot produce `result: PASSED` with a non-empty `failedTests`, including when a correctly traced passing duplicate entry precedes a failing entry for the same bound symbol. | Test |
| FR-185-AC-9 | When a bound symbol has a passing run entry but that entry omits `traceIds` or lists only another obligation, the exporter places the bound obligation in `failedTests`, never `passedTests` or `warnedTests`, and sets `result: FAILED`; the same result applies to a legacy run record with no `traceIds`. A matching `traceIds` entry permits the existing outcome rules to classify the obligation. | Test |
| FR-185-AC-10 | For the complete computed Test Matrix, only active criteria whose method is `Test` enter the Test Result population; active criteria with another verification method are excluded. Among Test criteria in verified provenance, an obligation omitted from `bindings.json` is listed in `failedTests`; adding or removing unrelated bindings does not shrink or expand the population. | Test |
| FR-185-AC-11 | Quoin verifies the maintained suite-declaration file against the signed `suiteDeclarationsSha256`; a missing or changed file refuses export. | Test |
| FR-185-AC-12 | A valid source-workflow provenance signature, authenticated by the Engineering Assurance verifier, with matching suite-declaration digest, complete matrix, matching present run-record digests, and matching subject revision permits verdict evaluation. A signed null run digest lists affected obligations in `failedTests`; a non-null digest whose run record is missing or changed refuses export without output. Missing, malformed, or subject-mismatched provenance, a run record for the wrong suite, and a non-hex or empty matrix also refuse export. Signature and trust failures are the Engineering Assurance verifier's refusals (FR-069). Version-1 RunRecord values remain readable without acquiring revision fields. | Test |
| FR-185-AC-13 | A provenance whose `testMatrix` is the `requirements` array `quoin matrix --json` wrote for a repository exports, and its result lists cover exactly the criterion ids of that array. | Test |
| FR-185-AC-14 | A passing bound test whose stored origin is `tagged` and which the signed `testMatrix` names neither in `binders` nor in the `test_case_binders` that the criterion has, puts its obligation in `failedTests` when nothing else counts; the same test without a stored origin, or with the origin `untagged`, puts it in `warnedTests`; with a binder in the signed matrix it is in `passedTests`. A failing entry stays in `failedTests` in every case. | Test |
| FR-185-AC-15 | Renaming or deleting the test in the working tree after the signed revision leaves the exported bytes unchanged. | Test |
| FR-185-AC-16 | When a criterion of the signed `testMatrix` has no `test_case_binders` member, a passing bound test whose stored origin is `tagged` and which `binders` does not name puts its obligation in `warnedTests`, never in `passedTests` or `failedTests`; when the member names the test, the obligation is in `passedTests`. | Test |
| FR-185-AC-17 | An obligation whose provenance-bound test passes is in `failedTests` when a monitoring session recorded a violation for it or is not accepted, and in `warnedTests` when the newest session is `incomplete` or `nothing_observed`, had nothing that the rule had to check, or is behind a hole. It is in `warnedTests` too when the sessions are in a good state again and events were lost before, and stderr names their numbers and times. A pause between two sessions changes nothing. It is never in `passedTests`. This holds when the provenance does not name the session suite and when no session ever bound the obligation, and stderr names the suite and timestamp. With only sessions in a good state, in a suite that never bound it, the obligation is in `passedTests`. A violation that a signed attestation closed still gives `failedTests`. | Test |
| FR-185-AC-18 | The export exits 3 with `evidence_store_invalid`, names the suite and leaves no output file in each of these cases: a session names a criterion id that the signed `testMatrix` does not have, also when it recorded a violation; and a session document has no run. A session about a criterion of the matrix that is retired or has another method than `Test` does not refuse the export. With a session in the store, an Inspection attestation that cannot be read refuses it with the path of the attestation; without a session it does not. | Test |
| FR-185-AC-19 | For each passed obligation, stderr names every suite of monitoring sessions that it rests on with the clause and both digests of each version of the rule, also a suite that the provenance does not name. It names none for an obligation that is not in `passedTests`, and nothing without a session. | Test |

> **CR note (PLAT-1555, 2026-12-22):** AC-17 and AC-18 are new and cover
> monitoring sessions (FR-280).

## Dependencies

- **Consumer contract**: [Engineering Assurance FR-069](ix://agent-ix/engineering-assurance/FR-069).
- **Command boundary**: [FR-068](./FR-068-producer-facing-change-assurance-cli-surface.md).
