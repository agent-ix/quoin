---
id: IT-007
title: "Record first value, decide on Day 7 and Day 30, and close an evaluation"
type: IT
---

# IT-007: Record first value, decide on Day 7 and Day 30, and close an evaluation

## Objective

Show that an installation, a demonstration on our own sample and a report that
no client reviewed are each refused as first value, and that a named and dated
client review of exactly the produced report is accepted. Then exercise the
decisions of an evaluation and its closeout. The account, its people and its
dates are made up. The case records no actual client acceptance.

## Target Integration

The customer journey suite of [IT-004](./IT-004-customer-journey-acceptance.md)
runs both cases on its stated stack. The approvals of
[IT-005](./IT-005-onboarding-handoff-rehearsal.md) come before any use of the
stand-in for the client repository. Quire reports the trace link, Quoin records
the test run and Dossier generates the report. The client reviews three files: the
trace output of Quire, which names the test and its place, the report of Dossier,
which names the requirement and its gaps, and the source file that was traced. The
report alone names no test and no repository, so equal requirements give equal
reports. The source file is reviewed because a Quire release need not put its
content into the trace output. A release that does gives it as `sha256` on the
claim, and that value is the digest of the source file.

## Preconditions

Use the IT-004 stack file and revision 1 of the `pilot-v1` fixture together with
the account and the two repositories of IT-005. Kickoff is 2026-12-01. The
planning targets are 2026-12-07 for Day 7 and 2026-12-30 for Day 30. A decision
can be made on another date.

## Inputs

An attempt to record first value states what it rests on: the installation, or a
report with the repository it was made from and the SHA-256 of the trace output, of
the report and of the traced source file. A client review states the reviewer, the
date, the criterion, the SHA-256 of the three files that the reviewer read, and
whether the reviewer accepts them.

An evaluation decision states the date, the criterion, the reviewer and the
support owner. The decisions are:

| Decision | Also needs | Then |
| --- | --- | --- |
| `accepted` | A recorded first value, not reviewed after the decision date | Handoff is possible |
| `rejected` | A reason | Only closeout is possible |
| `blocked` | A reason and the date of the next check, after the decision date | A later decision is possible |
| `extended` | A reason and a new end date, after the decision date and after the present end date | A later decision is possible |
| `closed` | A reason | Only closeout is possible |

In the [pilot session](../../rust/crates/quoin-workflow-check/fixtures/customer-journey/pilot-v1/SESSION.md#5-the-support-owner-accepts),
the named support owner helps the operator and quality reviewer repeat the
stand-in trace, evidence recording and report generation, investigate CI failures
and explain differences. Coverage is during session work only, from the owner's
acceptance until the rehearsal stops, the pilot is cancelled or closeout is
complete, whichever comes first. Stopping early leaves closeout open.
The owner records unresolved questions, their next owner and the next check date.
The automated handoff checks who accepted. It does not measure support delivery.

Closeout states what happened to access and to retained data: resolved with a
date, or not applicable with a reason. It lists every open item with its state.

## Test Procedure

1. In `REG11-FIRST-VALUE-01`, probe the versions of the stack and try to record
   first value from this installation. Then trace the criterion, record a run and
   generate the report in our own sample repository, and try again. Then obtain
   the approvals of IT-005, do the same in the stand-in repository, and try again
   without a review.
   - IT-007-SC-01: the three attempts are refused with `installation_only`,
     `own_sample` and `no_client_review`, in this order. A review does not turn
     an installation or our own sample into first value. First value stays
     pending after each refusal. The stand-in repository is used once, and no use
     of it comes before the last approval.
2. Present reviews of the stand-in report that lack one thing each: the name of
   the reviewer, a valid date, the criterion, the right criterion, the right
   report, the right trace output, the right source file, or the acceptance. Also
   present the review of our own sample for the stand-in. Then change only the body
   of the stand-in test in a later copy, trace that copy, and present the review of
   the earlier content for it. The stand-in itself is not queried again.
   - IT-007-SC-02: each is refused with its own reason: `reviewer_not_named`,
     `review_not_dated`, `criterion_not_named`, `other_criterion`,
     `other_report` and `rejected_by_reviewer`. A name or a date of blanks
     counts as missing. Another trace output or another report gives
     `other_report`. So does the review of our own sample: its trace output names
     another test, although both reports can be the same. Another source file gives
     `other_report` too, with or without a digest in the trace output.
3. Present a review with a name, a date, the agreed criterion and the SHA-256 of
   the trace output and of the report that Quire and Dossier wrote in this case, and
   of the traced source file.
   - IT-007-SC-03: first value is recorded with exactly this reviewer, date,
     criterion and the three digests. The report says that the reviewer is made up, and
     states client acceptance as not requested.
4. In `REG11-CLOSEOUT-01`, make each decision of the table above, on Day 7 or on
   Day 30. Leave out the date, the criterion, the reviewer, the support owner
   and the additional entry of the table, one at a time. Try to accept without a
   recorded first value.
   - IT-007-SC-04: a complete decision is recorded with its date, criterion,
     reviewer and support owner. Each incomplete one is refused with its own
     reason and changes nothing. After `rejected` and `closed`, no further
     decision is taken.
5. Hand over after an accepted decision, first without the support owner's own
   acceptance, then with the acceptance of another person, then with that of the
   named support owner.
   - IT-007-SC-05: only the last one completes the handoff. A handoff without an
     accepted decision is refused.
6. Cancel one evaluation before first value and another one after an accepted
   pilot.
   - IT-007-SC-06: both cancellations need a date, a reason and the person who
     cancels. The first evaluation keeps first value pending. The second keeps
     the first value that was recorded. No decision, first value or handoff is
     possible after either one.
7. Try to close with access open, with retention open, with an item open, and
   while the stand-in copy still exists although access is stated as removed.
   Then resolve each and close.
   - IT-007-SC-07: each attempt is refused and names every unresolved point:
     `access_unresolved`, `retention_unresolved`, `item_unresolved` and
     `residual_access`. An entry of `not_applicable` needs a reason. After
     closeout, nothing can be changed. An evaluation that has neither ended nor
     been handed over cannot be closed.

## Expected Results

Both cases pass on two fresh runs with equal evidence. The gaps of the report
remain disclosed: the two gaps of the stand-in document that IT-004 also expects
of the sample.

The automated cases show the rules. They do not show that a second person can
work from the handoff, that a quality reviewer accepts the result, or what
support costs. Those steps are recorded separately with the
[session sheets](../../rust/crates/quoin-workflow-check/fixtures/customer-journey/README.md#sessions-with-people).
A person takes each role in them, or an independent agent that did not build the
suite stands in. The record names which of the two it was.

## Metadata

- Priority: High
- Target Integration: REG11 customer journey suite with Quire, Quoin and Dossier
- Automation: Automated replay; the sessions with people are separate

## Dependencies

IT-004, IT-005 and their fixtures.
