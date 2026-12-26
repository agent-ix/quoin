---
id: IT-005
title: "Rehearse sales handoff and onboarding approval before access"
type: IT
---

# IT-005: Rehearse sales handoff and onboarding approval before access

## Objective

Exercise the intake and first-week decisions of the Client onboarding playbook
and First wins catalog on a fictitious account. Delivery owns the handoff,
Engineering checks readiness, and an independent reviewer plays the client
(access approver, acceptance reviewer and stop authority). The scenario has
no actual client, credentials, production access or client acceptance.

## Target Integration

The REG11 customer journey acceptance suite (IT-004) and its Quire
trace query on a synthetic Rust repository. Select the agentic software
engineering profile and the first trace report for one change. The catalog's
full first win also requires a CI run used in a real review; this pre-access
scenario does not establish that win.

## Preconditions

Use fixture revision 2 and the stack that the IT-004 stack file states. The
environment receipts approve "the stated acceptance stack"; the report puts the
versions of that stack in their place. Delivery works with the
[Client onboarding playbook](https://github.com/agent-ix/kb/blob/eb9d8c78b676ea5a9ed53a2fb914606a30906980/company/handbook/Client%20onboarding%20playbook.md)
and the [First wins catalog](https://github.com/agent-ix/kb/blob/2db3fb19cce85d03f6fd5d33875b6d8980998f87/company/handbook/First%20wins%20catalog.md).
The scenario models seven consecutive calendar days from kickoff. All account
records, approvals, repositories and dates are fictitious. The two synthetic
repositories are local fixture areas for the sample and the stand-in for the
proposed client repository. Actual client data must never be present.

## Inputs

The handoff record includes an unconfirmed promise, one decision, a single
non-production repository, one supported check and criterion, baseline,
exclusions, named role aliases, and prerequisite approval receipts. Scope,
environment and access approvals each carry a route, version, owner, due day,
receipt day and receipt ID bound to the scope revision. The synthetic source
has an identifiable trace link, distinct from the sample's link. The scenario
uses a fixed kickoff of 2026-12-01 and Day 7 of 2026-12-07.

## Test Procedure

1. Delivery records the incomplete sales promise and the agreed narrow scope,
   with exclusions, decision, baseline, reviewer, access approver and stop
   authority. Leave the unconfirmed promise excluded pending confirmation.
   - IT-005-SC-01: the retained handoff names each required field, one
     criterion and one non-production repository. An unresolved promise
     remains a question, and cannot authorize access.
2. Engineering checks the stated versions and an unsupported proposed environment.
   Correct the environment to Linux and Rust, but delay access approval. Try
   to proceed at each missing prerequisite, then run the sample while blocked.
   - IT-005-SC-02: each attempt to enter the stand-in client repository is
     refused until scope, supported environment and access receipts match the
     current revision. The trace command runs on the sample only, and the
     retained sample evidence is labelled sample with first value pending.
3. Receive and verify the missing receipt, resume through Ready, and execute
   the approved trace query against the stand-in. Change scope, and try to
   resume using the superseded receipts. Approve only the new scope and
   environment, so missing access approval still prevents the check.
   - IT-005-SC-03: the first authorized query runs once after Ready, with the
     expected trace link. A scope change returns to Intake, invalidates the
     old approvals and blocks further access until the new approvals match.
     Evidence includes the approved routes, versions, owners, dates and
     receipts; a blocked attempt invokes no stand-in query.
4. The client role withdraws approval on Day 7. Record closeout and the
   decision, with no handoff or first-value claim. Try to resume after
   withdrawal.
   - IT-005-SC-04: withdrawal closes the scenario and subsequent attempts
     remain denied. The timeline records kickoff, each blocked day by
     reason, Day 7 decision, next owner and date, and the access/retention
     disposition. The case identifies only synthetic data and evidence.
5. Replay the scenario twice through IT-004 and inspect the reports. An
   independent reviewer separately acts as the client, using the role card
   and the retained observations to record each approval, refusal and
   withdrawal decision on the ticket.
   - IT-005-SC-05: the automated report agrees across fresh runs, redacts the
     fictitious account identifier and reports cleanup. The synthetic trace
     source assets are materialized only in the isolated cases; the product
     repository's test matrix and coverage contain no synthetic binders for
     the product's FR-001-AC-1. The genuine CLI test binder remains present.
     The independent
     rehearsal has its own dated record of the role's decisions and evidence
     pointers. Both activities leave actual client acceptance unclaimed.

## Expected Results

Every designed denial and authorization is observed at the intended boundary.
An unexpected access attempt, incorrect trace result, missing receipt or
incorrect Day 7 tally fails the automated case. First value, the Day 7 and
Day 30 decisions and closeout are the subject of
[IT-007](./IT-007-first-value-and-closeout.md). The simulated blocked days are
one for unconfirmed scope, one for unsupported environment, two for delayed
access approval and one for changed scope. Day 7 is Close (withdrawn); first
value remains pending. The independent role-play record distinguishes the
rehearsal from automated regression and actual client acceptance.

## Metadata

- Priority: High
- Target Integration: REG11 customer journey suite and Quire CLI
- Automation: Automated replay with independent role-play rehearsal

## Dependencies

IT-004, the pinned playbook and catalog revisions, and the versioned synthetic
onboarding fixture.
