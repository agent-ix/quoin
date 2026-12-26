---
id: IT-006
title: "Reproduce wind reference decisions offline"
type: IT
relationships:
  - target: "ix://agent-ix/quoin/FR-266"
    type: verifies
  - target: "ix://agent-ix/quoin/FR-267"
    type: verifies
---

# IT-006: Reproduce wind reference decisions offline

## Objective

Reproduce the maintenance, rollout and affected-unit results from one
versioned synthetic fixture. Check that unknown or conflicting evidence
survives the same Quire, Quoin and Dossier interfaces that produce the
positive outcomes.

Quoin states only FR-266-AC-1, FR-266-AC-2, FR-266-AC-6 and FR-267-AC-6. The
other expected evidence below describes what the program that writes a page shows. It verifies
no Quoin criterion.

## Target Integration

A local fixture feeds the real repository-normalization, traversal,
operational reporting and signed export verification interfaces. The
released-tool registry (PLAT-2459) runs the exercises and retains the case
reports. PLAT-2472 publishes inputs. PLAT-2480 implements the additional
released-tool cases and PLAT-2481 performs the independent acceptance
rehearsal. Samples, operators, credentials for synthetic signing and
operational history are synthetic. A local recipient stub supplies notice
receipts for the committed advisory clock results. Core replay uses local files
and the IT-004 admitted binaries.

## Preconditions

The [IT-004](./IT-004-customer-journey-acceptance.md) entry point supplies tool
admission and the supported stack. The run starts from a clean directory
with no ambient tool configuration or network. The reviewer checks that the
fixture and eligible evidence are present. Optional monitor and lab tooling
can be absent. Supplier signer and local operator trust material have distinct
identities. Materialize the tagged operator repository from the case-declared
local Git bundle and pass the separately provisioned operator signer file to
EA FR-041. The advisory case supplies its clock result as committed data.

## Inputs

Use the immutable [FR-266](../functional/FR-266-wind-reference-scenario.md)
fixture revision 1, [FR-267](../functional/FR-267-wind-reference-replay.md)
case IDs and clocks, normalized records from two implemented offline inventory
profiles, and their retained raw evidence and rejected-row reports. Use
two isolated runs and the following one-at-a-time mutations.

| Vector | Independent change | Expected evidence |
| --- | --- | --- |
| `WIND-NEG-IDENTITY` | Add the same NORTH inventory alias for both NORTH units in overlapping intervals, then separately propose a T7 to T-03 mapping. | `identity_conflict`, rejected row retained and no joined record. A matching display name at two different sites yields separate equipment. |
| `WIND-NEG-COLLISION` | Replay an inventory record twice, then change its installed digest under the same record ID. | One record for the exact repeat. `record_id_collision` for changed content with the original retained. |
| `WIND-NEG-STALE` | At fleet 10:00, compare inventory stamped at 09:44:59 and 09:45:00, holding all other valid inputs fixed. | Earlier result `unknown` with `stale_inventory`. Later result admits the inventory for an affected-release join. |
| `WIND-NEG-PARTIAL` | Remove one coverage unit from T7 post-removal access and a sample or action segment from the observation export. Mark both exports partial. | Access closure becomes unknown. Missing events or samples surface as a coverage gap. No execution or recipient is inferred from the access path. |
| `WIND-NEG-ROW-ISSUE` | During T7 closure, retain a rejected or conflicting relevant row while the expected and seen coverage counts stay equal and the source declares the export full. Separately remove the validation result. | The scoped issue makes the export partial and closure unknown. The absent validation result yields `coverage_unverified`, with no absence claim. |
| `WIND-AUDIT-EMPTY` | Replay the same manifest audit request for an event-free interval with a validated full export, with a partial export, and then with every action export removed. | All three audit objects retain the requested interval, cutoff and empty `event_ids`. The first cites its source as `full`, the second cites its source as `partial`, and the third retains `unknown` with empty `snapshot_ids` and `missing_evidence`. |
| `WIND-NEG-MISSING` | Remove T-03 inventory input and retain the missing coverage in its import record. | `unknown` and `missing_evidence`; distinct from T-04's `excluded` result. |
| `WIND-NEG-TRANSITION` | Point T-01 rollback at a superseded instance. Separately add two distinct install transitions for one equipment key at the same effective instant. | `installation_conflict` retains both history and conflicting input, and the current release join and rollout become unknown. |
| `WIND-NEG-RELEASE` | Verify a package against a different release. Repeat with changed disclosed bytes, with no admitted signer, and with a scope absent from the package. | Each case withholds acceptance and retains a reason naming the rejected binding. The withheld T-02 decision remains visible. |
| `WIND-NEG-LOCAL-APPROVAL` | Use a local review tag bound to the other site equipment or different evidence or release. Separately omit that tag from the declared repository bundle or use a signer admitted for the supplier export but outside the operator signer list. | `WF-D032` retains eligibility with `local_approval_unverified`. The valid case uses the declared bundle and independent operator signer file, and its EA request carries the `sha256:` digest of the canonical review. |
| `WIND-NEG-CLOCK-BINDING` | Present `CLOCK-RESULT-INITIAL` in the revised advisory case, then pair the revised advisory with the old incident review, then use a receipt for a different incident. | Each mismatched binding yields `clock_input_unverified` with no stage claim and unchanged equipment impact. Correct original and revised inputs replay their supplied stage times and receipt status on IT-004. |
| `WIND-NEG-VERSION` | Give the reader manifest schema version 2, then an unsupported fixture revision. In separate suite invocations make a required executable missing or install the wrong version. | Unsupported fixtures give `unsupported_replay`, `actual_result: failed`, and `matches_expected: true` only for the declared reason and gaps. The prerequisite variants report `actual_result: blocked`, `matches_expected: false`, and a failing suite. |
| `WIND-NEG-DISCLOSURE` | Place a distinct operator-only synthetic marker in source contents, an input filename, a digest reference, a private source identity, an error and nested metadata. | The operator can trace its evidence. Supplier maintenance, signed supplier release and public outputs exclude the markers and references to excluded content. |
| `WIND-JSON-UNICODE` | Pass a semantic tool label containing `Français` literally through one consumer and with `\u00e7` through another, and retain the qualified tool identity `agent-ix/quire-rs` in the registry handoff. | Both canonical decision objects contain the same literal UTF-8 bytes and retain the qualified identity. The registry identifies the source repository without conversion. |

## Test Procedure

1. Verify fixture inputs and tool prerequisites. Normalize both inventory
   profiles, retain source records and rejected rows, then inspect stable
   source-qualified joins.
   - IT-006-SC-01: input admitted, source rows trace to the exact bytes, and
     duplicate replay and identity errors match `WIND-NEG-IDENTITY` and
     `WIND-NEG-COLLISION`.
2. Run T7 and fleet cases with their pinned times. Compare the authorization,
   activity, rollout, advisory, retest and rollback outputs to the decision
   IDs and expected evidence.
   - IT-006-SC-02: all worked decisions agree. T7 closure requires full
     revocation evidence, T-02 requires local retest evidence, T-03 remains
     unknown, and T-04's otherwise eligible old release is withheld against
     its FW-2 baseline and excluded from the advisory. T-01 becomes eligible
     once its approved rollback baseline names FW-1. Stale, partial, missing,
     row issue, empty audit, transition and clock binding vectors give their
     specified results.
3. Verify the signed supplier view offline with its admitted signer
   material. Independently evaluate local operator acceptance and render
   both plus the public view.
   - IT-006-SC-03: altered bytes, wrong release, missing signer and
     unsupported scope fail verification or binding. The supplier view
     verifies after removing operator-only material. The T7 supplier view
     retains its approved vibration window without release information.
     Local acceptance has its own operator verification negatives. Canary
     checks cover both supplier projections and the public view.
4. Replay on a second clean installation without a monitor or lab. Compare
   semantic decisions and retained per-case evidence, including expected
   and actual results, against the first run. Exercise version negatives.
   - IT-006-SC-04: the two decision outputs agree byte for byte with
     distinct local run IDs, including the Unicode vector. Existing
     released-tool cases run independently. Unsupported fixture negatives
     retain their actual failure and expected match. Executable blockers
     fail the suite.
5. Where the optional monitor demonstration is selected, replay its
   captured driver output and compare with a real local execution using the
   rule, samples and versions pinned by QSL-4958.
   - IT-006-SC-05: 17, 18 and 19 RPM, missing brake, delayed or malformed
     input and interruption yield their specified verdict and coverage
     facts. Recorded and live-local outputs identify their provenance.
     Omission of the optional step leaves core acceptance evaluable.

## Expected Results

Every core assertion has the specified outcome. The registry retains an
expected negative's actual failure separately from its expected match and
the suite result. Report per-case scope, known
gaps, versions, evidence and outcome using the released-tool registry. Record
the independent reviewer, review evidence and actual result separately from
expected examples. No declaration of client acceptance follows from a
successful rehearsal.

## Traceability

The PLAT-2471 architecture review covers the separate T7 and fleet identity
domains, supplier release versus installed instance, producer scope and
authority, independent local approval, immutable replay tuples, disclosure
boundaries, and absence of an optional lab dependency. The review record
belongs on PLAT-2471 and identifies the reviewed specification revision,
reviewer, disposition against each boundary and unresolved items.
Architecture examples in FR-266 and FR-267 are design expectations.
