---
id: FR-238
title: "Keep profile-aware assurance claims and acceptance decisions separate"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-115"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-196"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-217"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-218"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-219"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-223"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-225"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-180"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-181"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-233"
    type: "references"
---

# FR-238: Keep profile-aware assurance claims and acceptance decisions separate

## Description

The assurance report SHALL present a bounded account of the supplied software,
its evidence, selected applicability profiles, and separately authorized
conclusions. A report SHALL NOT turn a test result, trace tag, matrix status,
signature, or profile selection into a universal compliance or acceptance
claim.

The report SHALL preserve these independent questions:

1. Is the declared evidence population complete?
2. What factual outcomes did the retained activities record?
3. Which criteria have evidence backing according to the Quoin matrix?
4. What did the explicitly selected policy or profile evaluation conclude?
5. Did an authorized supplier explicitly authorize this software release?
6. Did an authorized customer accept this software for the stated intended use?

The questions above remain separate fields and conclusions. Complete evidence
can contain failed activities, a criterion trace is a static relationship
rather than proof that an adequate oracle ran, and supplier authorization is
not customer acceptance.

## Inputs

- Exact software subject identities, release revisions, and artifact digests
  supplied by the release evidence.
- Declared expected suites, test inventory, platforms, and other required
  evidence population.
- The presence, source identity, and exact contents of the expected-population
  declaration, including an explicitly empty declaration.
- Quoin matrix results and the retained activity records selected for the
  report.
- Person-supplied intended use, risk assessment, verification objectives,
  criteria, methods, procedures or oracles, expected behavior, observations,
  deviations, and authorized conclusions when available.
- Explicitly selected source-profile identities and exact clause-set versions,
  plus any AssuranceProfile records used to govern report scope or policy.
- Authenticated decisions and manual observations where the producer admits
  them as such.

## Outputs

- A readable report and machine-readable record with separate completeness,
  factual outcomes, criterion backing, policy evaluation, supplier
  authorization, and customer acceptance results.
- Existing library-owned matrix, profile-evaluation, anomaly, assurance-case,
  and authenticated-decision values rendered without creating duplicate record
  families.
- Supplied criterion-to-activity-to-raw-evidence relationships, including
  unsupported, missing, ambiguous, and unavailable links.
- Per-source-profile set disposition, clause applicability results, and source
  identity.
- Explicit gaps for unavailable, unresolved, missing, failed, excluded,
  unadmitted, or not-executed inputs.

## Behavior

- The report SHALL identify each software subject by its supplied product name,
  version, source revision when known, artifact name, and exact digest.
- The report SHALL calculate evidence completeness only against the supplied
  declared required population and SHALL identify that population's source.
- When no expected-population declaration is supplied, the report SHALL state
  that completeness was not computed and SHALL NOT infer a zero-item population.
- When the supplied expected population is explicitly empty, the report SHALL
  identify it as empty and SHALL NOT present that fact as evidence of meaningful
  execution or coverage.
- The report SHALL preserve the supplied FR-115 matrix status and rationale
  separately from report-level evidence-population completeness; it SHALL NOT
  recalculate or overwrite matrix semantics.
- When a required item is missing or unreadable, the report SHALL list it as an
  explicit gap.
- The report SHALL preserve factual pass, fail, error, skip, filtered,
  excluded, and not-executed states from their sources.
- The report SHALL retain each earlier failed attempt when a later retry passes.
- The report SHALL preserve the Quoin matrix result and its explanation for
  criterion backing.
- The report SHALL preserve supplied criterion-to-case or verification-to-raw
  evidence relationships, including one-to-many links.
- When a required relationship or raw evidence object is missing, ambiguous,
  mismatched, unsupported, or unavailable, the report SHALL show the gap
  explicitly.
- The report generator SHALL NOT infer a relationship from matching names,
  paths, trace tags, or revisions, and SHALL NOT create evidence joins.
- The report generator SHALL reuse existing library-owned matrix,
  profile-evaluation, anomaly, assurance-case, and decision types/builders
  while preserving their established meanings.
- The report SHALL identify a trace tag as a static relationship.
- The report SHALL NOT describe a trace tag as proof of execution, oracle
  quality, or effectiveness.
- The report SHALL list source-library tests, installed-command tests, and
  exact packaged-executable tests as distinct activities, each with its own
  subject, platform, and result when supplied.
- A source profile SHALL affect clause-report scope only when its identity and
  exact clause-set versions were explicitly selected or supplied by an
  authoritative producer.
- The report SHALL identify a source profile selected under
  [FR-180](./FR-180-source-profile-selection.md) separately from an
  AssuranceProfile.
- The report SHALL NOT infer either profile kind from product name, repository
  content, requirement text, file names, or neighboring releases.
- When an AssuranceProfile informs a report policy, the report SHALL identify
  its id, schema version, status, and the policy fields used.
- The report SHALL NOT interpret AssuranceProfile metadata as a source-profile
  clause applicability result.
- For each selected source-profile clause set, the report SHALL preserve its
  evaluated or unavailable disposition and exact authority, id, and version.
- For each evaluated clause set, the report SHALL preserve the evaluator's
  binding, not_binding, or unresolved result for every clause.
- When a clause result is unresolved or a selected set is unavailable, the
  report SHALL retain a visible gap.
- The report SHALL NOT omit an unresolved clause or unavailable set
  disposition.
- The report SHALL identify each selected source, version, profile, and
  evidence obligation.
- The report SHALL NOT invent a licensed clause mapping or substitute another
  version when the selected source is absent.
- The report SHALL present policy evaluation separately from factual outcomes.
- When a profile authorizes a deviation or exclusion, the report SHALL state
  its authority, rationale, scope, and affected evidence.
- The report SHALL NOT alter or hide the underlying failed, missing, or
  excluded facts.
- The report SHALL leave an unsigned manual record unadmitted.
- The report SHALL preserve an authenticated manual record's stated
  observation, identity, scope, and authentication result.
- The report SHALL NOT upgrade a manual observation into a test outcome.
- When an anomaly set is absent, the report SHALL state not provided; when
  the version-matched supplied set is empty, it SHALL state none known.
- The report SHALL name the supplier decision, signer, meaning, time, exact
  evidence set, and exact software subjects for a release authorization.
- When supplier authorization is missing or stale, the report SHALL state that
  condition.
- The report SHALL report customer intended-use acceptance only from an
  explicit authenticated customer decision bound to the intended use, exact
  evidence-set digest, and exact software subjects.
- The report generator SHALL NOT make the customer acceptance decision.
- The report SHALL state organizational controls that remain outside Quoin's
  product boundary, including access administration, record-retention
  operations, recovery operation, and regulated electronic-signature
  procedures when they are required by the selected use.
- The report SHALL state its tested qualification scope and deferred
  capabilities.
- The report SHALL NOT imply that the reporting mechanism is qualified for
  every deployment or intended use.
- The initial Quoin pilot SHALL explicitly identify Jev as excluded.
- The report SHALL NOT describe the initial pilot evidence as unrestricted
  full-suite evidence.
- The report SHALL NOT emit a universal compliance badge, inferred approval,
  aggregate assurance score, or an acceptance conclusion derived from a
  passing suite or complete evidence status.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-238-AC-1 | Given complete retained evidence containing a failed test, the report says evidence is complete, preserves the failure, and reports criterion backing and policy evaluation separately. | Test |
| FR-238-AC-2 | Given a missing expected test, the report says evidence is incomplete, names the missing item, preserves all observed outcomes, and does not mark the criterion backed by that absent result. | Test |
| FR-238-AC-3 | Given a criterion with a trace tag but no retained run, the report shows the static trace relationship and the source matrix status separately and makes no execution or effectiveness claim. | Test |
| FR-238-AC-4 | Given source-library, installed-command, and exact packaged-binary runs for different platforms, the report identifies each activity's exact subject, platform, and outcome without merging their evidence. | Test |
| FR-238-AC-5 | Given a selected source profile with one evaluated set and one unavailable set, and clause outcomes binding, not_binding, and unresolved in the evaluated set, the report preserves each exact state and version; an absent selected version is not replaced. | Test |
| FR-238-AC-6 | Given no selected profile, the report states that no profile was selected and does not infer one from repository or product content; given an explicitly selected profile, its source kind and version are named. | Test |
| FR-238-AC-7 | Given an authorized deviation for a failed activity, the report retains the failed fact and separately states the deviation authority, rationale, scope, and policy result. An unsigned manual record remains unadmitted. | Test |
| FR-238-AC-8 | Given no anomaly inventory and a version-matched empty inventory in separate fixtures, the report says not provided for the first and none known for the second. | Test |
| FR-238-AC-9 | Given a valid supplier authorization without customer acceptance, the report identifies supplier authorization and leaves customer acceptance unasserted; a missing, stale, evidence-set-digest-mismatched, or wrong-subject customer decision is not accepted. | Test |
| FR-238-AC-10 | Given a human-authored intended use and risk assessment with verification objectives, criteria, procedures, expected behavior, observations, and conclusions, the report links each supplied item while leaving any missing link explicit. | Test |
| FR-238-AC-11 | The report identifies organizational controls outside Quoin, its tested qualification scope, deferred capabilities, and the initial pilot's Jev exclusion; it emits no universal compliance badge or aggregate assurance score. | Inspection |
| FR-238-AC-12 | Given one criterion linked to multiple cases, a missing raw evidence object, and an ambiguous unsupported link, the report preserves all supplied one-to-many relationships, exposes the missing and unsupported links, and does not infer a replacement join. | Test |
| FR-238-AC-13 | Given no expected-population declaration and, separately, an explicitly empty declaration, the report says completeness was not computed for the first, identifies the empty declaration for the second, and claims neither a zero-item denominator nor meaningful execution from absence. | Test |

## Dependencies

- **Upstream**: [FR-115](./FR-115-evidence-backed-test-matrix.md) defines criterion
  backing; [FR-180](./FR-180-source-profile-selection.md) and
  [FR-181](./FR-181-source-profile-evaluation.md) define explicit source-profile
  selection and evaluation; [FR-223](./FR-223-assurance-case-context-and-counter-claims.md)
  and [FR-225](./FR-225-signed-acceptance-of-case-content.md) preserve assurance
  argument and human acceptance semantics.
- **Downstream**: [FR-196](./FR-196-dossier-verification-report-content.md),
  [FR-217](./FR-217-validation-report.md),
  [FR-218](./FR-218-validation-report-completeness-and-signoff.md),
  and [FR-219](./FR-219-validation-report-tool-evidence.md) render the report
  surfaces; PLAT-2151 implements frozen-evidence rendering.
