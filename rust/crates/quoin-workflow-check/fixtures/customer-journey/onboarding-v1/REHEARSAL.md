# Synthetic onboarding rehearsal role card

This is the client role card for IT-005. The case `REG11-ONBOARDING-01`
is registered in the shared acceptance suite. It selects one trace query
from the agentic software engineering first win. The catalog requires a
trace report in CI used by a client reviewer to complete that first win.
This pre-access rehearsal ends before it could establish first value.

Delivery supplies the fictitious account plan, the incomplete promise and
the proposed prerequisites. Engineering supplies the version probes of the
stated stack and the exact trace link observations in the replay. The independent
reviewer plays the client, including access approver, acceptance reviewer
and stop authority. The scope approver is represented by the fixture's
separate scope approval receipt.

## Client decisions

For a session with a person who did not build this, use the
[session sheet](SESSION.md). It needs no other file.

Use a fresh `make acceptance-suite` replay as described in the parent
README, or inspect the complete retained replay from Engineering. Open the
`first/REG11-ONBOARDING-01.json` and `second/REG11-ONBOARDING-01.json`
reports and check these decisions against the input records and ordered
observations. All names, dates, approvals, repositories and links used for
this exercise are synthetic. The sample and stand-in fixture trees are
provisioned in isolated temporary storage. Only a granted query callback
may access the stand-in through the product interface.

| Day | As the client, decide | Evidence to check |
| --- | --- | --- |
| 1 | Confirm the proposed decision, baseline, criterion, exclusions, sole non-production repository and roles. Refuse access before the scope receipt. Treat the production promise as a question. | `handoff_record`, `access_decision` |
| 2 | Refuse the unsupported C++ environment even after scope receipt. | `environment`, `receipt_decision`, `access_decision` |
| 3–4 | Agree the corrected Linux/Rust environment and delay access approval. Allow only the sample; verify that it is labelled sample and first value is pending. | `version`, `prerequisite_plan`, `receipt_decision`, `sample_trace`, `trace_result`, `sample_guardrail` |
| 5 | Grant the read-only synthetic local-copy route once the required receipt arrives. Confirm Ready precedes the stand-in query and the agreed criterion has the expected link. | `receipt_decision`, `ready_before_query`, `stand_in_trace`, `trace_result`, `access_decision` |
| 6 | Propose a different input revision. Revoke the old scope approval and require new scope, environment and access receipts. Refuse access while the replacement access receipt is missing. | `scope_change`, `return_to_intake`, `receipt_decision`, `access_decision` |
| 7 | Withdraw. Refuse further access and record Close, five blocked days by reason, and Delivery's same-day closeout. Confirm first value remains pending and handoff is incomplete. | `day_7_decision`, `withdrawal_guardrail`, `cleanup` |

Record any disagreements with Delivery's proposed scope or Engineering's
observed evidence as defects, with the source project, replay command,
case ID and observation step. Do not grant or request actual client access.

## Separate rehearsal record

On the ticket, record the actual review date, the independent reviewer in
the client role, the fixture revision and the stated stack, the retained report
pointer and digest, each of the above client decisions with its evidence
pointer, Day 7 decision, five blocked days by reason, and whether the
rehearsal passed. Explicitly label this record **independent rehearsal**.
Report actual client acceptance as not requested and client first value as
pending. The automated reports retain `automated_regression` and
`independent_rehearsal: not_performed`; this role-play record supplies the
separate independent evidence.
