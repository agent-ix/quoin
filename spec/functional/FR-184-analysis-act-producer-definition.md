---
id: FR-184
title: "FR-116 producer definition for the analysis act"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-009"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-116"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-153"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-152"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-151"
    type: "references"
  - target: "ix://agent-ix/quoin/NFR-033"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-093"
    type: "references"
  - target: "ix://agent-ix/filament-analyze/FR-009"
    type: "references"
  - target: "ix://agent-ix/filament-analyze/FR-005"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-019"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-029"
    type: "references"
  - target: "ix://agent-ix/quire-rs/FR-078"
    type: "references"
---

# FR-184: FR-116 producer definition for the analysis act

## Description

[FR-116](./FR-116-owner-qualified-quire-evidence.md) requires a Quoin-owner-approved producer definition before an
act can qualify, and [FR-153](./FR-153-analysis-result-counting-by-disposition.md) names the content of the
definition for the analysis act as a decision it does not take. This requirement defines what runs, what the host
supplies, what a positive decision means and what it does not mean. The Owner approval section records the decisions
made for this definition. Values that the owner has not selected for the FR-093 context remain unaccepted.

The definition has the identity `analysis-act` and the version `2`. It
cites the owners of the report, the runner and the executor and does not restate them.

### What runs

The act is one invocation of `filament-analyze run-package` ([filament-analyze FR-009](ix://agent-ix/filament-analyze/FR-009))
with `--package`, `--z3`, `--cvc5`, `--producer-execute` and `--output`, the arguments and their absolute-path rules
as that requirement states them. The runner builds one consistency request over all analysable clauses of the
package. It starts the Z3 and cvc5 solvers only through `producer-execute`, which is the
`engineering-assurance producer-execute` command ([engineering-assurance FR-019 and FR-029](ix://agent-ix/engineering-assurance/FR-029)),
one invocation for each engine's version and one for its query. No other way of starting a solver is part of this
act, and a report from a solver started any other way is not an observation of it.

## Inputs

| Input | Source and meaning |
|---|---|
| Contract package | The `filament.contract-package/v1` document given as `--package` (filament-analyze FR-009 / `ContractPackageWireV1`). It names no analysis request; the runner fixes the request. |
| Solver executables | `--z3` and `--cvc5`, absolute paths with no symbolic-link component (filament-analyze FR-009). |
| Executor | `--producer-execute`, the absolute path of the `engineering-assurance` executable, never searched for on `PATH`. |
| Declared method | The selected obligation's declared method, which must be Analysis (FR-116 method/act pairing; FR-152; FR-153). |
| Obligation statement | The `--discharges` id the recorder gave to `quoin evidence record` (FR-152). It is the only binding source. |
| Run purpose | The host's explicit run kind, `analysis` for an ordinary analysis report or `formal_rule` for a formal-rule judgement. Existing ordinary projections without this member are treated as `analysis`. |
| Formal-rule claim mapping | For `run_kind: formal_rule`, the host supplies the mapping retained as `formal_rule_selection` by FR-151. It maps every selected claim id and source span to its QSL symbol and the `approved` or `draft` status returned by FR-188 when the run was prepared. |
| Current formal-rule approval observation | For `run_kind: formal_rule`, the host obtains the complete FR-188 status result at qualification time for the selected repository HEAD, using the current engineering-assurance verifier and allowed-signers bytes. The result includes each selected symbol's state, reason, source span and approval reference where present. A status object supplied by the report or caller is transcribed and cannot satisfy this premise. |

## Outputs

- One `filament.differential-report/v2` document and the runner's exit status, whose classes are those of
  [filament-analyze FR-009](ix://agent-ix/filament-analyze/FR-009). The report is read by
  the `differential-report` adapter, which accepts it only when `filament_analyze::validate_report_document` does
  (FR-151).
- When recorded, the source report is validated and reduced to the FR-151
  allowlisted projection in the FR-030
  `analysis-reports/<suite>/<timestamp>.json` companion file. It is linked to
  exactly one run by the shared canonical suite/timestamp key and is covered
  together with that run by the host's signature-verification of the commit
  that adds the pair. The projection adds no member to the source report schema,
  `RunRecord`, `RunEntry` or `--run-observation` object.
- The source report is validated against the closed `filament.differential-report/v2` schema. The FR-151 projection
  retains only `producer.name`, `producer.version`, each engine's `configuredExecutable`, observed `identity.path`
  and `identity.version` when present, each engine's `status` and `outcome`, the `disposition`, and the `agreedStatus`,
  plus the run kind and the formal-rule claim mapping when `run_kind` is `formal_rule`, as FR-151 defines. The projection adds no member to the source report,
  `RunRecord` or `RunEntry`. The exact suite/timestamp key
  pairs it with one run; qualification requires the run cardinality and outcome mapped from the disposition and
  agreed status (one entry for agreement, inconclusive or unavailable; zero entries for disagreement). It does not
  retain query, model, stdout, stderr or raw solver output. These projected values are the transcribed observations
  the performed-act premise reads.
- The report supplies no CI system, run, attempt or job, no actor, no performed-at time and no source revision. The
  adapter's entry carries no `evidenceKind` and no `traceIds` (FR-151). Those premises come from the host (FR-116) or
  are open points below.

### Execution association

The act SHALL run only in the Quoin repository's GitHub Actions workflow
`.github/workflows/evidence-observation.yml` at `refs/heads/main` through the `workflow_dispatch` event. This is a
manually started CI workflow execution, not a local/manual act; no `push`, `pull_request`, `schedule`, or other
automatic trigger is admitted by this definition. The dispatching principal SHALL be an active organization owner.
The workflow commit is the one the run's signing certificate states, and it SHALL be the performed revision of the
record; no commit is pinned. The run SHALL be refused for positive qualification when its workflow, ref, event,
repository or dispatch principal differs from this context.

The GitHub Actions runner SHALL be treated as an artifact publisher, not as the FR-116 observation authority.
JSON the workflow emits does not authenticate itself. The host collector admits a CI observation only from the
signed execution observation (FR-116) that engineering-assurance `execution-observation-verify` authenticates, and
then reads the run attempt, job and triggering actor through the GitHub API. The FR-116 host SHALL reject
raw workflow output, caller-authored context and unverified collector data.

The signed observation's subjects SHALL be the retained run record and its FR-151 projection, and its certificate
states the run and attempt that signed them. The report SHALL validate under FR-151, and one `run-package`
invocation yields one `filament.differential-report/v2` report. The signed invocation's tool version SHALL be the
one the invoked binary's own `--version` reported and SHALL equal the report's producer version; a binary that
reports none leaves the result `unevaluated`. No report or artifact digest is added to validation evidence, `RunRecord`, `RunEntry`,
the report schema or its projection. No workflow artifact is required, so an expired artifact changes nothing.

### Source revision

The qualifier SHALL take the performed Quoin revision FR-116 compares with the selected HEAD from the commit the
signed observation's certificate states for the `run-package` job. The observation SHALL state the
`filament-analyze` tool and version the invocation ran. The report carries neither. Without an observed revision or
tool identity the result is `unevaluated`, naming the performed-revision or tool/configuration premise.

The run and projection pair is committed after the run, so the performed revision is normally an earlier commit than
the selected HEAD. The performed revision SHALL be current only when all of these hold:

- it is the selected HEAD or an ancestor of it;
- nothing differs between it and the selected HEAD, outside the evidence records;
- the work tree has no uncommitted change outside the evidence records;
- every untracked file outside the evidence records is ignored by a committed `.gitignore`. A rule from
  `.git/info/exclude`, the user's excludes file or an uncommitted `.gitignore` hides nothing.

The signed observation names no list of analysed files, so the whole work tree is the analysed material. The evidence
records are a fixed set: the record directories of the store under `spec/evidence` (`runs`, `analysis-reports`,
`scans`, `mock-inspections`, `trust`, `experiments`, `operational`, `scenarios`, `customer-artifacts`, `inspections`,
`waivers` and `observations`) and `spec/evidence/bindings.json`. No input adds to the set. A signed observation bundle
kept in the checkout belongs in `spec/evidence/observations`; anywhere else it is material. `suites.md` and
`inspections.md` are not records.

The host SHALL compare as FR-116 Host git reads states: without local configuration or replacement refs, and by the
bytes on disk, so no stat setting stands in for a file's content; a converted line ending is a change. A performed
revision that is not current is `wrong-revision`. The result is `unevaluated` when the checkout is shallow or is not the
root of its work tree, or when the index marks any file assume-unchanged or skip-worktree.

The `run-package` invocation SHALL name exactly one `--package`: a regular file of the performed revision, outside the
evidence records, stated relative to the checkout or under the hosted runner's workspace
`/home/runner/work/quoin/quoin/`. A symbolic link, a path through one, or any other path is `qualification-rejected`,
naming the execution-association premise.

### Formal-rule claim qualification

When a formal-rule judgement is qualified, the host SHALL supply expected
`run_kind: formal_rule`, and the FR-151 projection SHALL carry that same
discriminator. The host SHALL provide the `formal_rule_selection` mapping from
the selection used for `run-package` and the FR-188 status report used to build
it. The mapping SHALL contain exactly one entry for each id in the report's
`selection.selected` array. Each entry SHALL name that claim id, the matching
report source span, its QSL symbol, and the status reported for that symbol
when the run was prepared. The host SHALL obtain the current FR-188 status
report at qualification time from the selected repository HEAD, invoking the
configured engineering-assurance verifier with the current allowed-signers
file; a caller-supplied status report is transcribed and cannot satisfy this
premise. The qualifier SHALL confirm that the mapping's ids equal
`selection.selected` exactly, that every source span matches the report and
current declaration, and that every selected symbol is `approved` in the
current FR-188 result. A mapping that said `approved` when prepared does not
override a current `draft` result such as `changed_since_approval`. An
unavailable verifier or missing current result is `unevaluated`; a current
draft, missing symbol, or source mismatch is `qualification-rejected` with
reason `draft_rule_in_judgement`. If expected `run_kind` is
`formal_rule` and the projection's discriminator is missing or different, the
source report has no `selection`, the mapping is missing or malformed, the ids
or spans differ, or any selected rule is not currently approved, the
qualifier SHALL fail closed and SHALL NOT infer a missing mapping from the
current checkout. Ordinary analysis qualification does not require a
`formal_rule_selection` mapping. This mapping records no digest, checkout
revision, version pin, or additional repository file path.

### Real producer-to-qualified-record composition

The Quoin integration test for this definition SHALL execute the real
`filament-analyze run-package` binary selected by the test environment variable
`FILAMENT_ANALYZE_BIN`, pass its actual report through Quoin's production
`differential-report` recording path, and invoke the production
`qualified-record` consumer path over that retained record. The test SHALL NOT
substitute a hand-authored report for the analyzer output or mock the analyzer
process. It SHALL assert that the real report's disposition, producer and
engine observations survive validation, projection, recording and qualification
with the expected per-target result. A positive result requires all FR-116
host, authority, source, execution-association and bounded-reliance premises to
be admitted under their existing rules; unavailable premises remain
`unevaluated` and do not count as a passing composition. The focused test may
be run with `FILAMENT_ANALYZE_BIN` set to an executable absolute path for a
real analyzer binary; without that binary its positive composition partition
has not executed and SHALL NOT be reported as passing. This test adds no
report, run-record or projection field and changes no Filament or
Engineering-assurance contract.

### Tool and configuration

The supported environment is the GitHub-hosted runner labelled `ubuntu-24.04`, which the collector reads from the
live job. The producer identity is the `filament-analyze` tool and version the signed observation states, with solver
identities from the report where those fields exist. This requirement pins no language toolchain or tool version. The observed executables SHALL provide the FR-009 and engineering-assurance interfaces
required for the act, including `producer-execute` and `signature-verify` where used. A missing tool or unsupported
command leaves the relevant premise unevaluated or refused. The version recorded for any required tool is the
observed version, not a version prescribed by this requirement.

The executable SHALL run `run-package` with the FR-009 `filament.contract-package/v1` input and its absolute
`--z3`, `--cvc5`, `--producer-execute`, and `--output` paths, subject to FR-009's bounds and refusal behavior. The
signed observation states the invocation's arguments, tool and non-secret environment; the qualifier requires the
`run-package`, `--z3`, `--cvc5` and `--producer-execute` arguments and a passing invocation. The FR-151 projection
already carries the report's observed producer and solver identity fields; this requirement adds none. Secrets SHALL
NOT be copied into the report, observation, artifact metadata or FR-093 decision.

### Validation corpus and positive reliance boundary

The validation corpus SHALL be a versioned, owner-approved `filament-analyze` TC-006 artifact at an exact source
revision. The owning ticket VER-17 tracks the missing retained corpus. The artifact must enumerate exact case
identities and input bytes, expected
classifications, real-engine versus controlled-failure cases, tool/configuration identities, and the reports or
non-report outcomes that each case is expected to produce. A category list or test name without those identities is
not a validation corpus. The validation-evidence reference SHALL identify the approved corpus artifact, source
revision, each case identity and expected outcome, and the corresponding observed outcome. Partial or stub-only
evidence does not satisfy this definition.

The two cases in `official_z3_cvc5_differential_corpus_agrees` (`real-sat` and `real-unsat`) are only the current
real-engine SAT/UNSAT controls. They SHALL NOT be described as the complete TC-006 corpus or as a `run-package`
end-to-end result. The current filament-analyze test matrix states that the complete retained corpus (#24) remains
open, and VER-17 does not yet provide exact case identities. Therefore the exact `validationCorpus` identity remains
unresolved: no FR-093 assessment based on this definition can be accepted and no analysis obligation can qualify
until the owning team defines and retains it. This requirement does not claim that the corpus, workflow, or any live
run exists, and does not create a live run.

### Actor authority

The qualifier SHALL take the asserting actor to be the signer of the record, mapped to a person through the
signed-records feature ([PLAT-1433](https://linear.app/agent-ix/issue/PLAT-1433)). `--discharges` together with that authority is sufficient
to bind the obligation only when the complete signature result targets commit C's exact object identity, C contains
the exact selected run and companion projection bytes, and both canonical paths were absent from C's first-parent
tree (or the empty tree for a root commit) before C adds them together. A signature result for a later commit whose
tree merely retains the pair, for a commit adding only one member, for another commit with matching tree contents,
or for mismatching bytes does not admit actor authority. No commit id is persisted in the store.

### What a positive qualifier decision means

The bridge SHALL NOT emit a record claim for an obligation unless **all** of these hold, and each is a premise the
qualifier evaluates and retains (FR-116):

1. the report's `disposition` is `agreement` and `agreedStatus` is `satisfied`, so both engines, Z3 and cvc5, are
   conclusive with the same status (FR-151: entry outcome `pass`);
2. the entry is bound to the obligation by `--discharges` and the binding survives the FR-032 audit (FR-152);
3. the obligation's declared method is Analysis;
4. the entry is in the latest run of its suite and no later run of that suite fails, errors or lacks its symbol
   (FR-153; the run is not superseded);
5. every other FR-116 premise holds: bounded reliance (FR-093), actor authority, performed revision current at the
   selected HEAD (Source revision), tool and configuration, execution association, and freshness. Freshness is revision and
   supersession only; no age rule applies;
6. the report is an observation of a solver started through `producer-execute` (see Producer-execute evidence below).

Freshness SHALL be decided by the performed revision and supersession only; the qualifier SHALL apply no age rule.

The decision is use-specific (FR-116): it says that this act, run under this definition, completed with both solvers
agreeing the analysed clauses are consistent, for this exact target and method. A report whose `--discharges` states more than
one obligation qualifies none of them: each stays `unevaluated`, and only a report stating a single obligation can
qualify (the reading of owner answer 8, flagged in Open points). The credit is **consistency evidence only**: it says the analysed clauses are consistent and
nothing about the obligation's meaning. The requirement-to-formalization link
([Linear VER-75](https://linear.app/agent-ix/issue/VER-75)) will tighten it. A decision **does not assert**:

- that the analysis request is relevant to the obligation's statement, that it is the right analysis, or that it
  proves the obligation. The `--discharges` id is the recorder's assertion. Quoin does not judge it (FR-153); the
  actor-authority premise of FR-116 evaluates only whether the asserting actor may make it;
- that a solver is sound, or that any property beyond the one consistency request the runner built holds;
- the outcome of any other obligation bound to the same entry, or of a sibling criterion (FR-116 per-target rule);
- anything about a `disagreement`, which is stored as a zero-entry run and counts as `absent` (FR-153).

### Producer-execute evidence

A report is an observation of the act only when its solvers were started through `producer-execute`
(filament-analyze FR-009 starts them no other way). The qualifier SHALL read only the FR-151 projection's fields to decide
this, as FR-184-CON-2 requires: `producer.name` and `producer.version` of the runner, and for each of the Z3 and cvc5
engines a `configuredExecutable` that is an absolute path, an observed `identity.path` and `identity.version` (the
version invocation that `producer-execute` ran first, FR-009), and a `status` and `outcome` from the closed set
(FR-005-AC-6; FR-009 result-state table). If any required value is absent for either engine, the projection does not
establish an observation of the act; the result is `unevaluated` naming the tool and configuration premise, and no
positive decision is made.

A `refuted` agreement is `failed`; an `inconclusive` or `unavailable` report is `errored`; neither can qualify.

### Default `unevaluated`

Three premises keep the result `unevaluated`, each named in the result:

- **Premise: no FR-093 assessment.** Bounded reliance on `filament-analyze` and the solvers for this positive use
  ([FR-093](./FR-093-evidence-producer-trust.md)) is open: no assessment exists. Every analysis-backed obligation
  SHALL stay `unevaluated` and uncounted until an assessment is written.
- **Premise: no authenticated workflow association.** A result without the collector-authenticated workflow
  association and artifact identity specified above SHALL be `unevaluated`.
- **Premise: unresolved validation corpus.** A result whose validation evidence does not identify the owner-approved
  TC-006 corpus artifact and its exact cases SHALL remain `unevaluated` naming bounded reliance.

### Open points

- **Currency of the performed revision.** The currency rule under Source revision lets a performed revision earlier
  than the selected HEAD count. Owner answers 1 and 7 do not state it, and the owner has not approved it.
- **Report stating several obligations.** Rule stated by the lead from answer 8, owner may amend: a report whose
  `--discharges` states more than one obligation qualifies none of them.
- **Producer-execute marker.** The report carries no field that names `producer-execute` directly; the qualifier
  reads the engine fields listed above. A dedicated marker would be a filament-analyze change and is not required here.

## Owner approval

Owner approval for version 1 was recorded 2026-11-13 via the planner relay, confirmed by the owner in session. The
FR-116 owner (Peter) approved that definition with these answers:

1. **Source revision.** The commit of the `run-package` job's CI run, as its signed observation states it; without
   one the result is `unevaluated`.
2. **CI only.** No local/manual acts. The workflow step needs the owner's clearance to edit, so this requirement
   originally named the step without editing a workflow file.
3. **Package to obligation.** The recorder's `--discharges` plus actor authority is sufficient; FR-152 is unchanged.
   The credit is consistency evidence only, and the requirement-to-formalization link (Linear VER-75) will tighten it.
4. **Tool and configuration.** The version 1 decision named no solver version set; observed solver versions are used. Version 2 requires the actual tools and interfaces for the act and records observed versions without prescribing a value.
5. **Actor authority.** The signer mapped to a person through the signed-records feature (PLAT-1433).
6. **Bounded reliance (FR-093).** OPEN. No assessment exists. It is a premise that keeps every analysis-backed
   obligation `unevaluated` until an assessment is written.
7. **Freshness.** Nothing beyond revision and supersession.
8. **Scope of one act.** One report qualifies only the one obligation stated.
9. **Waiver.** Ruled (FR-116 owner, relayed by the planner 2026-11-13). Option A: a
   waiver is a named person's decision with an approval reference, signed through the signed-records feature
   ([PLAT-1433](https://linear.app/agent-ix/issue/PLAT-1433)), and reported as its own waiver outcome and never as a
   pass. Strict mode still fails by default; a policy setting must opt in before approved waivers pass. It reuses the
   person-owned disposition pattern of the advisory join (PLAT-1516) and the anomaly release rationale (PLAT-1584).
   The strict waiver policy is decided by quire-rs FR-078-AC-8: the `waived` cause adds no claim, and strict rejects it
   under `WaiverPolicy::Reject`, the default. A signed waiver record is admitted as FR-116 states.

On 2026-11-22, the owner authorized a `workflow_dispatch`-only workflow job, with no automatic triggers and no live
run during this effort, and accepted recording bounded FR-093 reliance. That acceptance does not assert a completed
assessment or real validation evidence.

On 2026-11-29 the context values were decided as stated under Execution association and Tool and configuration:
workflow `.github/workflows/evidence-observation.yml` at `refs/heads/main`, the certificate's commit as the performed
revision, an organization owner as the dispatching principal, runner label `ubuntu-24.04` and observed, unpinned tool
versions. No validation corpus identity is supplied, and no actual run or completed TC-006 corpus is claimed here.
Until the corpus and accepted FR-093 assessment exist, nothing counts as covered.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-184-CON-1 | The definition SHALL add no field to the closed v2 report schema, `RunRecord` or `RunEntry` (FR-116-CON-2). | Compatibility | Inspection |
| FR-184-CON-2 | Qualification SHALL run no solver and read only supplied observations (FR-116-CON-1; FR-153-CON-2). | Architecture | Inspection |
| FR-184-CON-3 | The store SHALL retain only the FR-151 allowlisted projection, never the source report or its query/model/solver output, and never copy it into the run record; an older run with no companion remains unevaluated and is not migrated. | Compatibility | Inspection |
| FR-184-CON-4 | The workflow evidence SHALL add no report or artifact digest, or other new field, to the closed `filament.differential-report/v2` schema, `RunRecord`, `RunEntry` or FR-151 projection. Authenticated workflow, artifact and output identity is supplied to the FR-116 host by its trusted GitHub evidence collector (FR-116-CON-2). | Architecture | Inspection |

## Acceptance Criteria

The criteria describe the definition; AC-27 states the currency rule the owner has not approved (Open points). None
claims a live positive qualification.

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-184-AC-1 | With no FR-093 assessment of `filament-analyze` and the solvers, every analysis-backed obligation is `unevaluated` naming the bounded-reliance premise and none is counted. | Test |
| FR-184-AC-2 | A `satisfied` agreement bound by `--discharges` to an Analysis obligation, latest in its suite, with the authenticated workflow association, accepted workflow source/dispatch authority, the certificate's Quoin revision, the observed analyzer identity, and every other FR-116 premise admitted, yields a positive decision for that target only. | Test |
| FR-184-AC-3 | A `refuted` agreement report bound to an Analysis obligation yields `failed` and no positive decision. | Test |
| FR-184-AC-4 | An `inconclusive` report yields `errored` and no positive decision. | Test |
| FR-184-AC-5 | An `unavailable` report yields `errored` and no positive decision. | Test |
| FR-184-AC-6 | A `disagreement` report yields `absent` (zero-entry run) and no positive decision. | Test |
| FR-184-AC-7 | A passing run followed by a later run of the suite that fails or errors on the bound symbol yields `stale` and no positive decision. | Test |
| FR-184-AC-8 | A passing run followed by a later run of the suite that lacks the bound symbol yields `absent` and no positive decision. | Test |
| FR-184-AC-9 | A passing report stated for an obligation whose declared method is Test yields `qualification-rejected` naming the method and act pairing premise. | Test |
| FR-184-AC-10 | A passing report with an observed local/manual act, an observed automatic workflow trigger, or an authenticated association that mismatches the accepted workflow, actor, run, attempt, job, invocation or revision yields `qualification-rejected`, naming the execution-association premise. A missing association or an absent, unauthenticated or unverifiable collector observation yields `unevaluated`, naming that premise (FR-116-AC-13; quire-rs FR-078-AC-7). An authenticated matching `workflow_dispatch` execution is CI and is admitted only when its accepted workflow source, actor, run, attempt, job, invocation and certificate commit agree. | Test |
| FR-184-AC-11 | A passing report with no supplied execution association yields `unevaluated` naming the execution association premise (FR-078-AC-7). | Test |
| FR-184-AC-12 | A passing report whose engine record lacks the observed `identity.version`, `configuredExecutable` or a `status` and `outcome` (so it is not an observation of a solver started through `producer-execute`) yields `unevaluated` naming the tool and configuration premise and no positive decision. | Test |
| FR-184-AC-13 | A satisfied agreement for an Analysis obligation yields a decision whose retained premises and result name the credit as consistency evidence only, and do not assert that the analysis request is relevant to the obligation's statement; the bridge adds no relevance claim. | Test |
| FR-184-AC-14 | A satisfied agreement with no signed observation of the `run-package` job yields `unevaluated` naming the performed-revision premise. | Test |
| FR-184-AC-15 | One report with `--discharges` for one obligation yields a decision for that obligation only; no sibling obligation is qualified by it. | Test |
| FR-184-AC-16 | One satisfied report recorded with `--discharges FR-001-AC-1,FR-001-AC-2` qualifies neither obligation: each is `unevaluated` and uncounted. | Test |
| FR-184-AC-17 | A report qualified with expected `run_kind: formal_rule` may qualify only when the FR-151 projection has the same run kind, its mapping matches every selected claim and source span, and a host-obtained FR-188 status recomputed at qualification for the selected repository HEAD reports every selected symbol `approved`. | Test |
| FR-184-AC-18 | A formal-rule qualification whose projection lacks `run_kind: formal_rule`, whose report has no selection, whose mapping is missing, incomplete, extra, duplicate, or source-mismatched, or whose current FR-188 result reports a selected claim as `draft`, yields `qualification-rejected` with reason `draft_rule_in_judgement` and no positive decision; an unavailable current verifier/result remains `unevaluated`. | Test |
| FR-184-AC-19 | An ordinary analysis report with no `formal_rule_selection` mapping remains eligible for qualification under the existing FR-116 premises and is not rejected as `draft_rule_in_judgement`. | Test |
| FR-184-AC-20 | A `workflow_dispatch` run whose authenticated workflow, ref or dispatch principal differs from the owner-approved FR-093 context yields no positive decision. A revision or `filament-analyze` identity that is reported only by workflow-authored JSON is not admitted: the version is measured from the invoked binary, a signed invocation version that the report does not state is refused, and a binary that reports no version is `unevaluated`. | Test |
| FR-184-AC-21 | A raw workflow-supplied run record, artifact locator, report or context object cannot establish execution association. The FR-116 host accepts a CI observation only from its host-authenticated GitHub evidence collector after collector-side API and artifact checks; missing or invalid collector authority leaves the association `unevaluated`. | Test |
| FR-184-AC-22 | A signed observation whose subjects are not the files read, a run or attempt the live reads contradict, no report, multiple reports for one observation, or a report that fails FR-151 validation yields no positive decision. The collector binds the selected report projection to the authenticated run/job/invocation observation without adding report or artifact digests. | Test |
| FR-184-AC-23 | An FR-093 assessment using the two `real-sat`/`real-unsat` controls alone, a category list without exact corpus identity, any stub-only corpus, or incomplete TC-006 validation evidence remains `unevaluated`; the owner-approved retained TC-006 corpus and its source revision, case identities, expected outcomes and observed results are required before analysis can qualify. | Test |
| FR-184-AC-24 | An observed environment or producer/tool/configuration value that is absent from or differs from the owner-approved FR-093 context cannot produce a positive decision. The requirement names no fixed runner, language toolchain or executable version. | Test |
| FR-184-AC-25 | A formal-rule projection whose mapping says `approved` from preparation time yields no positive decision when a fresh FR-188 verification at qualification reports the selected symbol `draft` with reason `changed_since_approval`; missing verifier/result remains `unevaluated`, and a current approved result is the positive control. | Test |
| FR-184-AC-26 | One composition test executes the real binary named by `FILAMENT_ANALYZE_BIN`, records its actual report through Quoin's production differential-report path, and invokes the production `qualified-record` path, asserting the per-target result from the observed report; the test cannot pass its positive partition without the real executable and all FR-116 premises admitted. | Test |
| FR-184-AC-27 | A run made on one commit, whose pair an owner commits in a later one, qualifies while the performed revision is an ancestor of the selected HEAD and nothing outside the evidence records changed. A committed or uncommitted change outside them, an untracked file no committed `.gitignore` ignores, or a performed revision that is no ancestor, is `wrong-revision`; a shallow checkout or an assume-unchanged or skip-worktree entry is `unevaluated`. No caller path extends the records, replacement refs hide nothing, and a `--package` that is not a regular file of the performed revision outside them is `qualification-rejected`. | Test |

## Dependencies

- **Upstream**: [FR-116](./FR-116-owner-qualified-quire-evidence.md), [FR-151](./FR-151-differential-report-v2-adapter.md),
  [FR-152](./FR-152-analysis-run-entry-link-to-obligation.md), [FR-153](./FR-153-analysis-result-counting-by-disposition.md),
  [NFR-033](../non-functional/NFR-033-analysis-counting-never-infers-a-binding.md), [FR-093](./FR-093-evidence-producer-trust.md).
- **Cross-repository**: filament-analyze FR-005 and FR-009; engineering-assurance FR-019 and FR-029; quire-rs FR-078.
