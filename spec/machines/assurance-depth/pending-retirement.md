---
id: M70PendingRetirement
title: "First protected assessment retirement"
type: value_object
object: value_object
relationships:
  - type: references
    target: ix://agent-ix/quoin/M70EvidenceDutyHandoff
---

# [M70PendingRetirement] First protected assessment retirement

The plan controller captures the first authorized withdrawal or replacement against the current original plan revision and protected record version. The candidate is the original M02 E020 or M45 E196, or an independent assessment supersession request joined to the authoritative original M02/M45 record. Verify the issuer, original occurrence, exact subject and pins, reason and successor or withdrawal before capture. For direct owning receipts that lack an M70 version on the wire, the reader independently resolves the current expected plan version for the compare.

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| original_candidate | JsonObject | 1..1 | |
| source_authority | JsonObject | 1..1 | |
| plan | JsonObject | 1..1 | |
| expected_plan_version | String | 1..1 | minLength: 1 |
| reason | JsonObject | 1..1 | |
| successor | JsonObject | 0..1 | |
| frozen_cut | JsonObject | 1..1 | |
| settlement_requests | JsonObject | 0..* ordered | |

## Protected capture and progress

The single capture commits RetirePending, its fence, the plan-owned request/duty/effect cut, and one durable settlement request per unresolved key. Freeze the exact original plan and method-request revisions, known duty identities, the original admission and effect lookup keys, and the cut reference used to verify complete owning coverage. The freeze and the fresh-effect compare share the plan version and handoff admission boundary. If agreement or admission wins first, its exact request or possibly applied effect appears in the cut. If retirement wins first, an undispatched opening request gains no fresh admission. An already admitted or possibly applied operation keeps its original custody and reconciles in place. Capturing the local cut requires no terminal owner result. Missing owner coverage remains unknown and cannot stand for verified emptiness.

Same immutable candidate identity and content read the existing progress or terminal disposition. A stale candidate, changed content under the same identity, or an independently valid competing retirement cannot replace the first candidate or re-journal requests. Owner readbacks may supply original admission or effect facts for frozen keys. An unmatched scope or additional unbound owning obligation records a discrepancy for its owning operator and prevents finalization. It supplies no authority to add new work to the plan. Progress compares the same original retirement and current protected record version.

RetirePending permits exact owning settlement and historical readback. It fences fresh depth, agreement, evidence credit, downstream accepted use and other new plan effects. D-125 still blocks use of the old subject. An eligible Failed outcome already committed as Rejected stays terminal. When retirement wins first, retain a subsequently read eligible failure as original adverse history for the old cut, without creating a second decision or crediting a successor.

## Final comparison

Resolve the same first candidate, unchanged frozen keys and qualified complete M68 dispositions and independently verified protected-effect settlement or custody at a current compare. Only that final write records Superseded and one E283, caused by the first original candidate. Recovery reads that original decision and publication identity. Neither capture nor partial readback emits E283.
