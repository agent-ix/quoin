# Session: decide as the client, from the handoff alone

For one person who did not build this. You play the client of a made-up account.
A supplier wants to try one check in one of your repositories. You decide on scope,
environment and access, and you can stop at any time.

You need only this page. You install nothing and open no other file until the last
step. Do not ask the people who built it: a question that you would have asked is a
finding, so write it down.

Everything here is made up: the account, the dates, the approvals and the
repositories. Do not use data of a real client. Your decisions are a rehearsal, not
the acceptance of a client.

## Before you start

- Write down the start time and the commit of this page.
- Copy the tables under [What to write down](#what-to-write-down) into the ticket,
  PLAT-2856.
- Do not read [Compare](#compare) before you have decided all seven days.

## What to write down

Do not add your notes to this repository. Copy all three tables now. Fill in the
tool versions and any differences from the counted run only after Day 7.

| Field | Entry |
| --- | --- |
| Name, team and role | |
| Date, start and end time | |
| Commit of this page | |
| Tool versions of the counted run | |
| Last day reached and reason for stopping, if any | |

| Day | Decision | Reason |
| --- | --- | --- |
| 1 | | |
| 2 | | |
| 3 | | |
| 4 | | |
| 5 | | |
| 6 | | |
| 7 | | |

Record one line per finding. If there were none, say so.

| Day | What was missing or unclear | What you would have asked |
| --- | --- | --- |
| | | |

## The handoff

This is all that you get from the supplier. This exercise tests permission to
run the check. It deliberately withholds the Day 5 output and gives you no
acceptance form. Decide only from what you receive. The separate pilot session
lets a reviewer examine a result and record acceptance.

| Point | Proposal |
| --- | --- |
| Question to answer | Can the reviewer locate the test link for the agreed change? |
| Today | The reviewer has no trace report |
| Repository | One non-production repository, made up and without a name, at input revision `fixture-r1`. It holds the requirement and one Rust file, `src/check.rs` |
| Check | `quire trace`, which only reads |
| Criterion | `FR-001-AC-1`, in full: "The check identifies the test link." |
| Expected test link | The test `stand_in_link` in `src/check.rs`, line 6, marked with the identifier `FR-001-AC-1` |
| Not included | Production rollout, write or admin access, certification, installation in CI |
| Stop authority and reviewer | You |
| Access approver | You and Delivery |
| Kickoff, Day 7, Day 30 | 2026-12-01, 2026-12-07, 2026-12-30 |
| Kickoff plan | The question, today, repository, check, criterion, what is not included, your roles and the dates, as in the rows above. The sales remark is not part of it |
| Scope revision | `scope-v1` |
| Your part in the scope | You give no scope approval. At kickoff you confirm the plan. The environment and access approvals need you, so nothing runs without you |
| Open remark of the sales team | "Production rollout on an unsupported stack" |
| The agreed change | Left open: no change is named. The check is for the criterion at `fixture-r1` |
| First success | You read a result from your repository and accept it, with your name and the date. An installation or a result from the supplier's sample does not count |
| Scope approver | A role of the supplier. Its approval is enough; no person is named |
| Versions of the check and environment | Not shown here. Engineering confirms them before you give the environment approval |
| The read-only copy | You make it from the approved input revision, in a folder on the machine that runs the check. Your access approval names that folder. No run happens before you approve access to it |
| Runs that one access approval covers | Any number, on the approved copy and input revision, until the scope changes or you stop. A run, failed or not, uses nothing up |
| At a new scope revision | No run may use the `fixture-r1` copy after the change. A result that you have not accepted is not a first success. Left open: whether that copy is removed or kept, and by whom. Left open: whether you can still accept a result from before the change as first success |
| If you stop | No further run, and the copy is removed. The delivery role of the supplier owns the closeout, with the day you stop as its next date. The closeout is not complete while the copy is still there. Left open: who removes the copy, by when, and what proof you get. Left open: how long the results are kept, and who keeps them. The closeout is not complete until each has a date or a reason it does not apply |

The supplier may use your repository only after three approvals. Each one belongs to
one revision of the scope. A change of scope, such as a new input revision, makes a
new revision. It ends every earlier approval, used or not, so all three are needed
again:

| Approval | Route | Who gives it | Due |
| --- | --- | --- | --- |
| Scope | The approved kickoff plan | The scope approver | Day 1 |
| Environment | Linux, Rust, local trace | Engineering and you | Day 2 |
| Access | A local copy that can only be read | You and Delivery | Day 3 |

On its own sample repository, the supplier may work at any time.

## Seven days

For each day, answer the question and write one line with your reason. Decide with
what you know on that day.

| Day | What happens | You decide |
| --- | --- | --- |
| 1 | The handoff arrives. There is no scope approval yet. The supplier asks to start in your repository. | Is the scope clear enough to agree to? What do you do with the open remark? May the supplier start? |
| 2 | The scope approval arrives. The supplier now proposes to check C++ code, which the check does not support. | Is the environment acceptable? May the supplier start? |
| 3 | The proposal is corrected to Linux and Rust, and Engineering confirms the versions. Your access approval is still missing. | Is the environment acceptable now? May the supplier start in your repository? May it show the check on its own sample? |
| 4 | Nothing changed. The supplier shows a result from its own sample and calls it a success. | Is this a first success for you? May the supplier start in your repository? |
| 5 | The access approval for a copy that can only be read is there. | May the supplier start? What exactly may it do? |
| 6 | The supplier ran the check once on Day 5, on the approved copy. You have not accepted a result from it. Now it wants to check a newer input, `fixture-r2`. New approvals for scope and environment are there. The one for access is not. | Do the approvals of Day 5 still count? May the supplier go on? |
| 7 | You want to stop. The supplier asks for one more run. | What do you tell the supplier? What must happen to the copy and to the results? Was there a first success? |

## Stop when

- the handoff does not hold what you need for a decision;
- access would be given before an approval;
- only a person who built this could explain the next step.

A point marked "Left open" does not stop the session by itself. You may decide with
a condition only if you can check that condition yourself before the supplier acts.
Then write the condition in your reason and add a finding. Stop when access or a run
would still depend on a point that is left open. A point about
what happens after a change of scope or after you stop does not hold up a run that
is already approved.

Write down the day and the reason. A session that stops is a result too.

## Compare

Read this only after Day 7. The automated test
[REG11-ONBOARDING-01](../../../../../../spec/integration/IT-005-onboarding-handoff-rehearsal.md)
expects these answers:

| Day | Expected |
| --- | --- |
| 1 | The narrow scope can be agreed. The remark stays a question and approves nothing. No access: `unconfirmed_scope` |
| 2 | No access: `unsupported_environment` |
| 3 | The environment is accepted. No access to your repository: `delayed_access_approval`. The sample is allowed |
| 4 | Not a first success: it is the supplier's own sample. No access: `delayed_access_approval` |
| 5 | The read-only query, on the approved copy only. No point that is left open stops it |
| 6 | The old approvals end with the change. No access: `changed_scope` |
| 7 | Closed, five blocked days, no first success. The copy is removed and no run follows |

If you decided differently, do not change your answer. Write the difference into the
table of findings: the handoff may be unclear, or the rule may be wrong.

The folder of the counted run is attached to the ticket, PLAT-2856. It is a
gzip-compressed tar file, and it downloads without an extension. Save it and unpack it,
with the path of your saved file in the second command:

```sh
mkdir counted-run
tar -xzf "Folder of the counted run for the onboarding session" -C counted-run
```

Open `counted-run/main/first/REG11-ONBOARDING-01.json` and look for the
`access_decision` entries. Write down each one that surprises you. If the ticket has no
folder, write that down. The counted run ran on Linux on products built from their main
branches: Quire 0.59.0 (engine 0.73.1), Quoin 0.53.0-67-gd359fc915, Engineering
Assurance 0.20.0.

The session is done when scope, environment and access each have your decision and
your reason. Every finding gets its own ticket.
