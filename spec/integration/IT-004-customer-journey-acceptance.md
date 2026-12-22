---
id: IT-004
title: "Replay the regulated customer journey acceptance suite"
type: IT
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "verifies"
  - target: "ix://agent-ix/dossier/FR-191"
    type: "verifies"
---

# IT-004: Replay the regulated customer journey acceptance suite

## Objective

Establish a repeatable customer journey suite for PLAT (Regulated 11).
Run checks across the released public command interfaces. A run is an
observation about a versioned synthetic case, with an explicit scope and
known gaps. Later journey cases can use the same runner and evidence format.

## Target Integration

Quire parses a requirement, Quoin retains a run against that requirement,
Dossier generates the software requirements document, and Engineering
Assurance inventories its content identity. The pinned replay uses
the `quoin dossier` command in Quoin 0.43.0. The [v0.47.0 migration note](../../docs/release-notes/v0.47.0.md)
describes the standalone Dossier entry point for newer stacks.

## Preconditions

The supported initial stack is Linux, Quire 0.57.0 (engine 0.69.0), Quoin
0.43.0 (including Dossier), and Engineering Assurance 0.17.2. Each case uses
explicit tool executables. A missing tool, unavailable or timed-out version
probe, or a version mismatch blocks the case. Each version probe has a
five-second deadline. A replay requires a new evidence directory.
The input module and records are committed synthetic files at fixture
revision 1. No customer repository, customer record, credential or ambient
module configuration is required. Delivery owns the case definition,
Engineering executes the released interfaces, and an independent reviewer
assesses the retained evidence when a rehearsal is performed.

## Inputs

The sample fixture consists of a local module, a requirement and normalized
run entries. Its title contains a fictitious customer identifier specifically
for the redaction check. The initial fixture has no assigned criticality or
software safety class; the dossier is expected to disclose both gaps. The
run's fixed sample observation instant is 2026-12-01T00:00:00Z.

## Test Procedure

1. Run `REG11-SAMPLE-01` in an empty isolated case directory. Check the
   parsed requirement identity, the exact bound criterion and retained passing
   run entry, the dossier contents and two declared gaps, and the dossier
   artifact's name and digest from Engineering Assurance.
   - IT-004-SC-01: every assertion succeeds against the public interfaces and
     the report records the pinned stack, fixture revision and input digests,
     roles, prerequisites, expected and actual observations, known gaps,
     outcome, source-project route and evidence pointers.
2. The replay entry point runs the same suite twice in fresh evidence
   directories, then compares both sets of retained semantic reports.
   - IT-004-SC-02: the semantic reports and their redacted case evidence agree
     across the fresh runs. Each case has separate working and configuration
     directories, starts without pre-existing case artifacts, and removes
     these directories on completion, failure or blocking. The replay retains
     both runs and fails if either fails or if their semantic evidence differs.
3. Run `REG11-SAMPLE-MISSING-01` with the same fixture and deliberately remove
   the run record after recording it, before checking the retained record.
   - IT-004-SC-03: the retained-record assertion fails for the missing record.
     The report retains that failure as an expected negative control; a
     different failure, or a successful assertion, fails the suite.
4. Run with an unavailable required executable, an executable whose version
   probe times out, or a release other than the pinned version.
   - IT-004-SC-04: the affected case is explicitly blocked, with the
     prerequisite and a safe replay instruction. The suite returns failure to
     the caller after retaining the blocked evidence.
5. Inspect the report and evidence from steps 1–4.
   - IT-004-SC-05: the fictitious customer identifier occurs in the raw
     synthetic inputs and generated dossier, but is absent from retained
     evidence. The report retains allowlisted semantic observations, not raw
     tool output, paths containing identifiers or customer data. Every report
     identifies the run as automated regression and separately states the
     independent rehearsal and actual client acceptance status.

## Expected Results

A successful replay contains two agreeing runs, each with a passing sample
and exactly the expected failed assertion in the negative control. Each
matching outcome must also disclose exactly its declared gap set. Any
unexpected failure, gap mismatch, cleanup failure, blocked case or unequal
reports makes the CI entry point fail. The retained report identifies
which source project should receive a defect and supplies the case and step
needed to reproduce it. A successful run does not grant a client decision.

## Metadata

- Priority: High
- Target Integration: Released Quire, Quoin, Dossier and Engineering Assurance
- Automation: Automated, with a documented local and CI replay entry point

## Dependencies

The released interfaces and committed fixtures above are required. Independent
rehearsal and client acceptance are separately performed activities, with their
own participants and evidence.

## Replay

See the [customer journey suite replay](../../rust/crates/quoin-workflow-check/fixtures/customer-journey/README.md)
for the explicit tool paths, CI entry point, evidence retention and defect route.
