# Wind reference fixture

Revision 1 lives in [v1/](v1/). It is the synthetic offline input set for
[FR-266](../../../spec/functional/FR-266-wind-reference-scenario.md),
[FR-267](../../../spec/functional/FR-267-wind-reference-replay.md) and
[IT-006](../../../spec/integration/IT-006-wind-reference-offline-replay.md).
The input file names, revision, source IDs, case times and decision IDs
are stable. The fixture contains no production credentials or live
equipment interfaces.

[names.json](names.json) gives each actor code of revision 1 a name, job and
company. It stands beside `v1`, which stays unchanged.

## Consume and reset

1. Use a checkout at the desired Git revision and copy the entire `v1`
   directory to a new temporary directory. The relative paths in its
   manifest resolve inside that directory. Use a separate writable run
   directory for tool output and a fresh local configuration.
2. Read `manifest.json`, select a case by `case_id`, and read only its
   `input_ids` from `records.json` at the case's `as_of` and `known_at`
   times. Use the source and site to resolve an alias. The two identically
   named fleet units at different sites are distinct. LEGACY/T7 is a
   separate equipment identity.
3. Open the case's artifacts by ID. Each access, action or inventory
   snapshot has its own source export and explicit coverage units. A
   validation result binds its counts and issue IDs. The normalized rows
   preserve the source IDs and source-export IDs. The release records
   refer to synthetic firmware/configuration bytes and release disclosure
   inputs. The PLAT-2473 adapters will consume the inventory exports via
   their registered source identities.
4. Compare replay output with the expected decision examples under
   `expected/<case_id>.json`. These are authored expectations for future
   released-tool integration (PLAT-2480), including the supplied advisory
   clock stages. Their empty tool lists indicate that no actual execution
   is represented. The registry of IT-004 owns actual run IDs, tool
   admission, per-case evidence and blocked/failing results.
5. For an identity negative, copy the positive fixture again and append one
   record from `negative-identity.json` to the normalized record list and
   the `rows` array of the source artifact identified by the record's
   `artifact_id` (the asset register for both vectors). Confirm the source
   row is bound before executing the query against the mutated copy. A rejected
   cross-site or overlapping alias supplies no joined equipment record.
   Reset by discarding the temporary directory and copying revision 1
   again. Do not mutate the committed input files.

All case timestamps and source observations are fixed UTC instants. No
network, lab, simulator, ambient signer configuration or wall clock is
needed to read the fixture. The optional brake monitor inputs and captures
are owned by QSL-4958. The fixture publication tests check source binding,
referential integrity, expected facts, the identity negatives and two
isolated local copies; downstream integration runs the real normalization
and replay commands.

## Cases and evidence

| Case | Expected decision(s) | Source evidence |
| --- | --- | --- |
| WIND-T7-BEFORE | WF-D001 out of scope | 08:59:59 full empty access export |
| WIND-T7-OPEN | WF-D002 allowed | A-T7, G-T7, full open access, two actual vibration recipients and a denied dispatch |
| WIND-T7-EXPIRED | WF-D003 residual access | G-RESIDUAL and administrator in the 11:00 export, partial action coverage |
| WIND-T7-CLOSED | WF-D004 closed | 11:15 full empty access export after removal |
| WIND-FLEET-ROLLOUT | WF-D011 eligible, WF-D012 withheld, WF-D013 unknown, WF-D014 withheld | Matching FW-2, T-02 local override plus denied settings action, T-03 observation at 09:44:59, T-04 FW-1 against FW-2 baseline |
| WIND-FLEET-ADVISORY | WF-D021/WF-D022 confirmed, WF-D023 unknown, WF-D024 excluded | Initial advisory and bound clock result |
| WIND-FLEET-RETEST | WF-D031 eligible | New full T-02 access/inventory, requirement-bound retest |
| WIND-FLEET-ACCEPTED | WF-D032 accepted | Retest and independently signed local review |
| WIND-FLEET-ROLLBACK | WF-D041 eligible | Approved FW-1 baseline and new rollback instance with earlier history retained |
| WIND-FLEET-ADVISORY-UPDATE | WF-D051 excluded | FW-3 installation, corrected awareness and local notice receipt |

The source export format inside each artifact is fixture data. Real
adapter-specific normalization and rejected-row reporting are downstream
work. A release package artifact is the supplier's disclosure input for
the existing signed export contract. It supplies the build identity,
tested configuration, requirement, scope, assumptions, limitations and
references to the included bytes. Actual supplier export signing and
verification are part of PLAT-2480's released-tool cases.

The accepted review has a real annotated SSH-signed tag in
`artifacts/operator-review.bundle`. Import the tag into an empty local Git
repository, using the bundle's local path and the separate
`artifacts/operator-allowed-signers` file. Use the FR-267 FR-041 request
with record ID `REVIEW-T02-ACCEPTED`, tag `wind-t02-accepted` and the
SHA-256 digest of the canonical review excluding its `approval_tag`.
The fixed digest is
`sha256:b3bea8aa3b104c6807c97d09e876df43efaa55905937e612bb8619013dda5a25`.
The signer principal is `OP-REVIEWER` and the signed meaning is
`wind-site-rollout-accepted`. The bundle contains the reviewed bytes and
the tag, and its verification material is independent of the supplier.
The synthetic private key is absent from the fixture.

## Presentation and simulator

The public example in `expected/public-observations.json` contains only
FR-267's public fields and approved gap codes. Its labels map to WF-D021,
WF-D023, WF-D004, WF-D003, WF-D011, WF-D012 and WF-D014 respectively.
Use this public example for presentations. Operator artifacts and full
decision objects contain operator-only fields and stay within operator
scope. The simulator can read the fixture's immutable case clock and
normalized equipment inputs. Captured or live-local monitor results and
actual evidence remain separate from these examples.
