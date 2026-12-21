---
id: FR-189
title: "Formalize-requirement workflow"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-188"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-021"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-190"
    type: "depends_on"
---

# FR-189: Formalize-requirement workflow

## Description

Quoin SHALL ship an ix-flow workflow that drafts a QSL formalization for a
requirement, rejects drafts that fail QSL check or contradict approved rules
before any person reviews them, and reaches `approved` only through a `hitl`
gate whose invariant requires the [FR-188](./FR-188-formal-rule-approval-state-from-signed-commits.md)
`approved` state. Origin: VER-98.

The skill is `formalize-requirement`, laid out like `skills/spec-review/`
(`SKILL.md` plus `workflows/<name>/def.yaml`), with
`ix-flow-invariant-provider` set to `quoin workflow-invariants`. Invariants are
served by the existing `quoin.workflow-invariants/v1` provider
([FR-021](./FR-021-launch-ix-flow-runs.md)).

The analysis invariant SHALL accept either an explicit
`filament.contract-package/v1` input, the package protocol accepted by
filament-analyze FR-009, or the native `filament.checked-package/v2` artifact
written by `fsl compile --output`. For a checked package, Quoin binds its
source-mapped analysis claims to the run's drafted declarations and the
FR-188-approved declarations, lowers the admitted claims to the analyzer's
`filament.contract-package/v1` input, and retains the analyzer's differential
report with its selected and excluded claims for review. This requirement
defines the workflow-visible input, binding, lowering, refusal, and report
behavior; QSL's native package schema and analyzer's package protocol remain
owned by their respective interfaces.

## Behavior

- The workflow definition SHALL name its phases exactly `drafting`, `checked`,
  `analysed`, `awaiting_approval`, `approved`, `rejected` and `stopped`.
- The transitions SHALL be:
  - `drafting` → `checked` (auto), guarded by invariant `qsl_check_passes`.
  - `checked` → `analysed` (auto).
  - `analysed` → `awaiting_approval` (auto), guarded by invariant
    `analysis_consistent_with_approved`.
  - `awaiting_approval` → `approved` (`hitl`), guarded by invariant
    `formal_rule_approved`.
  - `awaiting_approval` → `rejected` (`hitl`).
  - `checked` → `drafting` and `analysed` → `drafting`, taken when the guard of
    the phase's outgoing transition fails; each carries the diagnostics.
  - `drafting` → `stopped` (terminal), taken on the fourth consecutive
    failure: the initial draft attempt plus three retries.
- The `formalize-requirement` skill procedure SHALL own the retry counter: it
  counts consecutive failed attempts for the run, resets the count when a draft
  reaches `awaiting_approval`, and takes `drafting` → `stopped` rather than
  re-drafting when the count reaches 4. `N = 3` means three retries after the
  initial attempt.
- The drafted set of a run SHALL be the symbol ids of the formalized
  declarations in the draft file the run last passed to `qsl_check_passes`,
  recorded by the skill procedure when `drafting` → `checked` is taken.
- Invariant `qsl_check_passes` SHALL pass when QSL `check` on the draft file
  exits clean (quire-driver `quire-cli`, `Operation::Check`).
- Invariant `analysis_consistent_with_approved` SHALL use the request modes of
  filament-analyze FR-009 over a package holding the draft and the approved
  rules, with a `--select` document containing only drafted-set spans. For
  each request, selected draft claims are the candidate side and unselected
  approved claims are their peers; approved-rule spans SHALL NOT be added to
  the selection document. Quoin SHALL first run `--request consistency` on the
  drafted spans. If the draft set is consistent, then when no approved peer
  exists this is the final analysis. With approved peers, Quoin SHALL then run
  `--request contradiction` on the drafted spans against the unselected
  peers. If exactly one draft symbol is being checked and contradiction
  reports no conflict, Quoin SHALL also run `--request redundancy` with that
  draft as the candidate and the approved peers as context. The selection
  spans come from the drafted set in the
  `quoin formal-rules status` report. The selection document uses the single
  claim-selection format of filament-analyze FR-009.
- For a contradiction request, Quoin SHALL classify an agreed `satisfied`
  result as `contradicts` and fail the workflow transition.
- For a contradiction request, Quoin SHALL treat an agreed `refuted` result as
  no contradiction found.
- For the one-draft redundancy request, Quoin SHALL classify an agreed
  `satisfied` result as `redundant` and pass this invariant with that result
  available to the reviewer.
- For the one-draft redundancy request, Quoin SHALL classify an agreed
  `refuted` result after no contradiction as `consistent`.
- With multiple drafted symbols and approved peers, Quoin SHALL compare the
  drafted set as one side against the approved peer set.
- When the contradiction request over multiple drafted symbols is satisfied,
  Quoin SHALL fail as `contradicts`.
- When that contradiction request is refuted, Quoin SHALL pass as `consistent`
  for the drafted set.
- Quoin SHALL NOT label a multi-draft set `redundant`, since FR-009 redundancy
  requires exactly one candidate.
- When a consistency request on the drafted set is refuted, Quoin SHALL fail
  with `draft_claims_inconsistent` and SHALL NOT classify it as contradicting
  an approved rule.
- When no approved peer exists and a consistency request is satisfied, then
  Quoin SHALL classify the drafted set as `consistent`.
- When approved peers exist and the consistency precheck is satisfied, then
  Quoin SHALL run the contradiction request and, when applicable, the
  redundancy request described above.
- When any required analysis report is a disagreement, inconclusive,
  unavailable or otherwise lacks an agreed `satisfied` or `refuted` result,
  Quoin SHALL fail with `analysis_inconclusive`.
- When any required report is non-conclusive, the invariant SHALL NOT classify
  the draft set as `consistent`.
- When Quoin evaluates `analysis_consistent_with_approved` for a
  `formalization_request`, Quoin SHALL require `analysis_package` to be a
  non-empty, absolute path to a readable JSON document containing either a
  `filament.contract-package/v1` package or a `filament.checked-package/v2`
  package produced by `fsl compile --output`. The package SHALL represent the
  exact draft that passed `qsl_check_passes` and the formal rules that the
  FR-188 status report marks `approved` for that run. A trusted package
  producer SHALL prepare the package from those inputs; the drafting model or
  agent SHALL NOT supply or replace the package contents. Quoin SHALL use this
  explicit path and SHALL NOT infer a package path from the draft, repository
  configuration, or ambient environment.
- For `filament.checked-package/v2`, Quoin SHALL bind every source-mapped
  analysis claim to exactly one expected declaration by source identity and
  source interval containment. The expected declarations SHALL comprise the
  run's drafted symbols and the FR-188-approved symbols. Quoin SHALL require
  one bound claim for every expected declaration and SHALL reject any missing,
  extra, ambiguous, or mismatched claim with `analysis_package_invalid` before
  invoking `filament-analyze run-package`.
- For `filament.checked-package/v2`, Quoin SHALL lower only the bound claim
  nodes using the checked-package reader and the `quoin` profile
  `formal-rule-analysis/v1`. Quoin SHALL refuse analysis if package admission
  fails, the lowering is incomplete, or the lowering cannot produce a valid
  `filament.contract-package/v1` package. Quoin SHALL pass the resulting
  contract package and a selection containing only drafted spans to
  `filament-analyze run-package`; approved-rule spans SHALL remain unselected.
- When the `filament.checked-package/v2` reader or the
  `filament.contract-package/v1` reader reports `Stopped`, Quoin SHALL classify
  the failure by the typed `Stop` exported by `filament-contract-model`. The
  classification applies to direct V1 admission, initial V2 admission, any
  separate V2 read for lowering, and the V1 read after successful V2 lowering.
  The diagnostic SHALL name the reader and preserve its reported cause and
  fields from the table below. When a reader stops, Quoin SHALL leave the draft
  unclassified, make zero analyzer calls, and create no analyzer report directory.

| Stop | Workflow failure | Diagnostic detail |
| --- | --- | --- |
| `ValueLimit` | `analysis_package_invalid` | Value dimension and unit, configured bound, and needed amount. |
| `Physical(WorkspaceLimit)` | `analysis_package_invalid` | Storage class, configured live-byte bound, and requested amount. |
| `Cancelled` | `analysis_inconclusive` | Exact cancellation cause, including a deadline cause when supplied. |
| `Physical(Allocation)` | `WORKFLOW_CATALOG_UNAVAILABLE` | Host allocation failure and exact requested bytes. |
| `Physical(Capacity)` | `WORKFLOW_CATALOG_UNAVAILABLE` | Host capacity failure and requested layout size in bytes or its unrepresentable status. |
| `Semantic` | `WORKFLOW_CATALOG_UNAVAILABLE` | Unexpected reader stop and its typed semantic cause. |

- The reader diagnostic SHALL distinguish an exact amount, a lower bound, and
  an unrepresentable amount when the stop carries `Needed`. When either reader
  returns `Refused` or `Incomplete`, Quoin SHALL return `analysis_package_invalid`
  and report the refusal or exhausted reader limit respectively. When either
  returns `CatalogUnavailable`, Quoin SHALL return `WORKFLOW_CATALOG_UNAVAILABLE`
  and report the catalog cause.
- For either accepted package version, a successful analysis result SHALL
  include `classification`, `reports`, and `report_directory`. Each path in
  `reports` SHALL identify a retained analyzer report file in
  `report_directory`. Each report SHALL include a differential result and a
  `selection` object with `selected` and `excluded` arrays of claim names; the
  selected array SHALL be non-empty. If a differential or selection report is
  missing or malformed, Quoin SHALL fail with `analysis_inconclusive` and
  leave the draft unclassified.
- When Quoin evaluates `analysis_consistent_with_approved`, then Quoin SHALL
  verify that every claim source span in the package maps to either a symbol in
  the run's drafted set at `draft_path` or a symbol marked `approved` by the
  FR-188 status report, and that the package contains no other claim. If any
  claim is missing, extra, or maps to a different draft or rule, Quoin SHALL
  fail with `analysis_package_invalid` without invoking
  `filament-analyze run-package`.
- When Quoin evaluates `analysis_consistent_with_approved`, then Quoin SHALL
  return `analysis_package_invalid` without invoking `filament-analyze` if
  `analysis_package` is missing, empty, relative, contains NUL, or cannot be
  read as either accepted package version because of an input error.
- If the drafted set provides no span for the selection, then invariant
  `analysis_consistent_with_approved` SHALL fail.
- The workflow SHALL NOT invoke `filament-analyze run-package` with an empty
  selection; an empty selection is never a valid analysis request. The absence
  of approved rules SHALL NOT make the selection empty when the drafted set
  contributes spans; that case uses consistency mode.
- Invariant `formal_rule_approved` SHALL pass only when the drafted set is
  non-empty and `quoin formal-rules status` reports `approved` for every symbol
  in it; an empty drafted set SHALL fail it.
- The `formalization_request` SHALL carry `engineering_assurance` and
  `allowed_signers` as non-empty absolute paths, respectively naming the
  engineering-assurance executable and the allowed-signers file for
  `quoin formal-rules status`. It MAY carry a `gitsign` object with exactly
  `certificate_identity`, `certificate_oidc_issuer`, and `principal`. Each
  value SHALL meet the corresponding validation rules in Engineering
  Assurance FR-040. If `gitsign` is present, all three members SHALL be
  present, and the request schema SHALL reject unknown `gitsign` members.
- The `formal_rule_approved` invariant SHALL validate the trust fields before
  it invokes engineering-assurance. If a path is missing, empty, relative, or
  contains NUL, or if the `gitsign` object is invalid, the invariant SHALL
  return `formal_rule_trust_inputs_invalid` and SHALL NOT invoke the executable.
  For a valid request, the invariant SHALL pass the paths and optional
  `gitsign` values explicitly to `quoin formal-rules status` using the inputs
  defined in FR-188; it SHALL NOT substitute ambient environment or repository
  configuration for a request value.
- The workflow and the agent SHALL NOT create the approval. The ix-flow gate
  acknowledgement is never an approval. The `hitl` gate pauses
  for the person; the invariant passes only after the person's signed commit
  exists.
- The workflow definition SHALL define no transition into `approved` other than
  the `hitl` gate.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-189-AC-1 | Given a scripted drafting step that yields a rule that passes QSL check, the run reaches `awaiting_approval` | Test |
| FR-189-AC-2 | Given a draft that fails QSL check, the run returns to `drafting` with the diagnostics and an incremented retry counter | Test |
| FR-189-AC-3 | Given four consecutive failed attempts (the initial draft attempt plus three retries), the run ends in `stopped` and its final report names the diagnostics from the fourth attempt | Test |
| FR-189-AC-4 | Given a run at `awaiting_approval` whose gate is acknowledged and no signed approval commit exists, advancing to `approved` fails invariant `formal_rule_approved` | Test |
| FR-189-AC-5 | Given the same run after a person's signed approval commit lands, advancing to `approved` passes | Test |
| FR-189-AC-6 | The `def.yaml` holds no transition into `approved` other than the one with the `hitl` gate | Inspection |
| FR-189-AC-7 | The phase names and transitions in `def.yaml` equal the set fixed above | Inspection |
| FR-189-AC-8 | Given a commit signed by a key not in the allowed-signers file, invariant `formal_rule_approved` fails | Test |
| FR-189-AC-9 | `def.yaml` names `quoin workflow-invariants` as the `ix-flow-invariant-provider` and the provider answers each of the three invariants | Test |
| FR-189-AC-10 | Given a run with an empty drafted set at `awaiting_approval`, invariant `formal_rule_approved` fails | Test |
| FR-189-AC-11 | Given a draft whose analysis reports a failing claim, the run returns from `analysed` to `drafting` with the diagnostics and an incremented retry counter | Test |
| FR-189-AC-12 | Given two consecutive failures followed by a passing draft, the run reaches `awaiting_approval` and the next failure count starts at 1 | Test |
| FR-189-AC-13 | Given a repository with no `approved` rule and a drafted set that holds a span, the analysis runs with `--request consistency` and a selection of the drafted spans only; a satisfied result classifies the set `consistent` | Test |
| FR-189-AC-14 | Given a drafted set that provides no selection span, invariant `analysis_consistent_with_approved` fails and `filament-analyze run-package` is not invoked | Test |
| FR-189-AC-15 | Given a missing, empty, relative, or NUL-containing trust path, or a partial or invalid `gitsign` object in `formalization_request`, the approval invariant returns `formal_rule_trust_inputs_invalid` without invoking engineering-assurance | Test |
| FR-189-AC-16 | Given an `analysis_package` prepared from the exact draft that passed `qsl_check_passes` and the FR-188 rules reported approved for the run, the analysis invariant invokes `filament-analyze run-package` with the supplied `filament.contract-package/v1` package and one selection containing only the drafted spans; when approved peers exist, it uses `--request contradiction` | Test |
| FR-189-AC-17 | Given a missing, empty, relative, or NUL-containing `analysis_package`, or an input error that prevents reading the path as either accepted package version, the analysis invariant returns `analysis_package_invalid` without invoking `filament-analyze` | Test |
| FR-189-AC-18 | Given a package whose claims are missing from, extra to, or source-mismatched with the checked draft and FR-188 approved-rule set, the analysis invariant returns `analysis_package_invalid` without invoking `filament-analyze run-package` | Test |
| FR-189-AC-19 | Given an approved rule and a drafted rule that contradicts it, the package contains both claims, the selection contains only the drafted span, the draft passes its consistency precheck, and `--request contradiction` classifies the result as `contradicts` and fails the invariant | Test |
| FR-189-AC-20 | Given one drafted rule with approved peers and no contradiction, `--request redundancy` classifies it as `redundant` when the peers imply it, otherwise as `consistent`; both results pass the invariant and remain visible to the reviewer | Test |
| FR-189-AC-21 | With multiple drafted rules and approved peers, Quoin checks draft-set consistency before comparison, then uses `--request contradiction`; it classifies the set as `consistent` only when no contradiction is found, and does not request or claim a multi-candidate redundancy result | Test |
| FR-189-AC-22 | Given a disagreement, inconclusive, unavailable, or otherwise non-conclusive report from any required mode, the invariant fails with `analysis_inconclusive` and does not classify the rules as `consistent` | Test |
| FR-189-AC-23 | Given a drafted set that is inconsistent with itself, its consistency request returns refuted and the invariant fails with `draft_claims_inconsistent` before comparing it with approved peers | Test |
| FR-189-AC-24 | Given an `analysis_package` containing a `filament.checked-package/v2` artifact written by `fsl compile --output` from the exact checked draft and FR-188-approved rules, the invariant admits it and maps each source-mapped analysis claim to exactly one expected declaration by source identity and interval containment | Test |
| FR-189-AC-25 | Given a checked package with a missing, extra, ambiguous, or source-mismatched claim, the invariant returns `analysis_package_invalid` and does not invoke `filament-analyze run-package` | Test |
| FR-189-AC-26 | Given a valid checked package, Quoin lowers the bound draft and approved claims with profile `quoin/formal-rule-analysis/v1`, invokes `filament-analyze run-package` with a non-empty selection containing only drafted spans, and returns `classification`, `reports`, and `report_directory` identifying retained reports with differential results and selected and excluded claim lists | Test |
| FR-189-AC-27 | Given a checked package refused by admission, any selected claim not fully lowered, or a completed lowering that cannot produce a valid `filament.contract-package/v1` package, Quoin returns a refusal before invoking `filament-analyze run-package` and creates no analyzer report | Test |
| FR-189-AC-28 | Given analyzer execution that produces no report, malformed report JSON, or a report without a valid differential or a non-empty `selection.selected` list and valid `selection.excluded` list, the invariant fails with `analysis_inconclusive` and leaves the draft unclassified | Test |
| FR-189-AC-29 | For each stop row injected at direct V1 admission and initial V2 admission, Quoin returns the row's workflow failure, names the reader and preserves the applicable typed detail, makes zero analyzer calls, creates no analyzer report directory, and leaves the draft unclassified. The cases include exact, lower-bound, and unrepresentable amounts and the returned cancellation cause. Verify the same failure and side-effect assertions with a representative stop at the V1 read after successful V2 lowering and, if lowering rereads V2 separately, a representative stop at that reread after successful initial admission | Test |
| FR-189-AC-30 | When an actual reader returns `Refused` or `Incomplete`, the invariant returns `analysis_package_invalid` and distinguishes the refusal from the exhausted limit in its diagnostics. A catalog-unavailable control returns `WORKFLOW_CATALOG_UNAVAILABLE` with the catalog cause | Test |

## Dependencies

- **Upstream**: [FR-188](./FR-188-formal-rule-approval-state-from-signed-commits.md),
  [FR-021](./FR-021-launch-ix-flow-runs.md), [FR-190](./FR-190-formal-rule-analysis-claim-selection.md).
  Checked-package analysis depends on the FSL `filament.checked-package/v2`
  writer and the published Contract Model package readers, lowering interface,
  and stop types. The deployed Analyze package CLI and report are defined by
  `filament-analyze` FR-009 and FR-005.
- **Live FSL-source integration** on the current direct path depends on a
  checked package with producer-emitted `analysis_claim` nodes. The published
  native FSL path emits declared claim families. The live case of FR-189-AC-24
  remains pending in the separate differential integration. That integration
  requires a reviewed native-claim adapter that preserves exact selected
  identities, original source regions, and clause semantics, and reports
  unsupported families explicitly. Live qualification must retain the
  two-engine differential result and the non-empty selected claim list.
