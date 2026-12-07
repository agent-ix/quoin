---
id: FR-239
title: "Generate an assurance report from frozen evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-238"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-115"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-196"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-217"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-218"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-219"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-223"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-225"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-180"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-181"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-191"
    type: "references"
---

# FR-239: Generate an assurance report from frozen evidence

## Description

When a person requests an assurance report, Quoin SHALL load only the explicitly
selected, content-identified inputs and render one report model into offline
HTML, JSON, Markdown, and workflow-summary views. The report SHALL preserve the
source records' meanings, show evidence and gaps, and SHALL NOT infer execution,
independence, acceptance, compliance, or approval.

## Inputs

- A versioned `quoin.assurance-report-request/v1` JSON request containing a
  request schema version, `generate` or `compare` operation, output directory,
  report scope, software subjects, and evidence-set identity.
- An explicit list of frozen input identities, roles, paths, content formats
  (`json`, `text`, or `binary`), visibility dispositions, and expected SHA-256
  digests, with optional exact relationship targets by input identity.
- A selected release-assurance receipt and any applicable authenticated
  decisions, profile evaluations, anomaly sets, matrix records, and raw evidence.
- Inputs with role `criterion_matrix` SHALL be parsed as the existing
  `quoin_assurance::matrix::MatrixOutput`; inputs with role
  `assurance_argument` SHALL be parsed as the existing
  `quoin_assurance::AuthoredArgumentView`. Unsupported shapes SHALL be refused
  rather than rendered as if they were typed records.
- Inputs with role `test_activity` SHALL be parsed as the existing
  `quoin_evidence::types::RunRecord` and include explicit subject, activity
  kind, platform, and run identity metadata. Each activity remains a separate
  record in the report, including a failed attempt followed by a passing retry.
- An input with role `anomaly_set` SHALL be parsed as the existing
  `SnapshotAnomaly` record list. If no such input is selected the report SHALL
  say `not provided`; a selected empty list SHALL be stated as `none known`.
- An optional prior report manifest for comparison.

## Outputs

- For `generate`, `index.html`, `assurance-report.json`,
  `assurance-report.md`, `workflow-summary.md`, and a manifest identifying the
  exact request, selected inputs, and generated files by digest.
- For `compare`, a machine-readable comparison and a readable summary of
  changed, added, removed, and unchanged report inputs and outputs.
- Stable typed diagnostics for malformed requests, unreadable inputs, digest
  mismatches, unsupported record versions, invalid relationships, and output
  failures.

## Behavior

- The command SHALL be available as
  `quoin dossier assurance-report --request <path>`.
- The request SHALL reject unknown fields, missing required fields, unsupported
  schema versions and operations, duplicate input identities, paths outside the
  request's declared input root, and output paths that overlap an input.
- The command SHALL read each selected input once, verify its declared digest,
  and build every output from the same in-memory frozen model. It SHALL NOT
  rerun suites, refresh a checkout, discover newer evidence, or resolve an
  unselected input from the working tree.
- The request SHALL declare each input as JSON, UTF-8 text, or binary. The
  report SHALL render JSON and bounded text excerpts, reference binary content
  by exact path and digest, and omit the content of withheld inputs.
- The request MAY include an expected-population declaration of typed test
  activity items, each bound to a declared subject. When the request omits this
  declaration, the report SHALL state that population completeness was not
  assessed. When the declaration is empty, the report SHALL identify the empty
  declaration without implying meaningful execution. When the declaration is
  non-empty, the report SHALL count an item as supplied only when a
  library-owned `RunRecord` declares `evidenceKind=test`, names the same
  declared subject, and explicitly relates to the expected item with
  `satisfies_expected`; the report SHALL list every other expected item as
  missing.
- The report SHALL render only relationships explicitly supplied by input
  identity. It SHALL link a relationship when its exact target identity is
  present and mark an absent target as unresolved.
- If request validation, input loading, digest checking, or model validation
  fails, the command SHALL return a stable typed error. The command SHALL
  remove any temporary outputs from that failed operation and SHALL NOT publish
  a partial report directory.
- The report SHALL retain each selected record's supplied role and source data
  without merging records or changing source fields. It SHALL NOT claim that
  this generic rendering interprets record-specific semantics defined by
  [FR-238](./FR-238-profile-aware-assurance-claims.md).
- The report SHALL identify the evidence-set scope, software subjects, frozen
  source inventory, source revisions and run identities when supplied, and
  state that it does not independently evaluate source claims.
- The report SHALL preserve supplied counts, attempts, outcomes, procedure
  details, expected and actual values as source fields. This command SHALL NOT
  derive new inventory, case, criterion, retry, or outcome counts.
- The report SHALL render only explicit relationships by exact input identity.
  It SHALL NOT create links from matching names, paths, trace tags, or
  revisions. Unsupported targets SHALL remain visible as unresolved.
- The report SHALL retain matrix states, counterclaims, assumptions, and
  unadmitted statements as separate source records with their supplied roles
  and payloads; it SHALL NOT promote an unadmitted statement into a decision.
- The report SHALL retain attestations and verification observations as
  separate source records and render only relationships explicitly supplied
  by input identity. It SHALL NOT infer a claim, subject, or verification link.
- Each evidence item SHALL have an explicit public, controlled, withheld, or
  derivative visibility disposition when that disposition is supplied. A
  withheld item's metadata SHALL remain visible without exposing its content.
- HTML SHALL escape untrusted text, provide keyboard-operable search, filters,
  and expandable details, and include print styles. All report assets SHALL be
  local; opening `index.html` with `file://` SHALL require no network access.
- The command SHALL bound diagnostics and rendered excerpts.
- The report SHALL identify every truncated excerpt and retain a reference to
  its complete frozen source artifact.
- The command SHALL retain existing validation-report semantics and dossier
  export checks.
- The command SHALL preserve the meaning of legacy report statuses.
- The report SHALL state its scope and limitations.
- The report SHALL NOT emit a universal compliance badge, an assurance score,
  or inferred acceptance.
- The report SHALL NOT claim that a tool or person performed work absent from
  the frozen inputs.

## Constraints

| ID | Constraint | Type | Validation |
| --- | --- | --- | --- |
| FR-239-CON-1 | Report generation SHALL consume only request-selected frozen inputs whose bytes match their declared digests. | Integrity | Test |
| FR-239-CON-2 | The report renderer SHALL derive every output format from one validated report model. | Integrity | Test |
| FR-239-CON-3 | HTML SHALL not load scripts, styles, fonts, images, or other resources from the network. | Security | Test |
| FR-239-CON-4 | The report SHALL not upgrade source evidence into an unsupported acceptance or compliance conclusion. | Safety | Inspection |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-239-AC-1 | Given a malformed, unsupported, or path-escaping request, the command returns the corresponding stable typed diagnostic and publishes no report outputs. | Test |
| FR-239-AC-2 | Given valid frozen inputs, generation writes HTML, JSON, Markdown, workflow summary, and a manifest from one model; repeated generation over identical bytes produces identical content digests. | Test |
| FR-239-AC-3 | Given an input whose bytes differ from the request digest, generation fails before publishing outputs and identifies the input role and expected and observed digests. | Test |
| FR-239-AC-4 | Given a selected test-run JSON source containing attempts, mixed outcomes, and counts, the report preserves the source identity, role, and supplied JSON fields without deriving or collapsing counts. | Test |
| FR-239-AC-5 | Given supplied source relationships, HTML and Markdown link only exact present input identities and show absent targets as unresolved. | Test |
| FR-239-AC-6 | Given matrix states, counterclaims, assumptions, and unadmitted statements as separately selected JSON inputs, the JSON report retains each distinct role and payload without promoting a statement into a decision. | Test |
| FR-239-AC-7 | Given supplied attestations and source-artifact-evidence relationships, the report retains each source and renders only the explicitly supplied input-identity edges; absent targets remain unresolved. | Test |
| FR-239-AC-8 | Given creation-time and consumer-verification observations as separate JSON inputs, the report preserves each role and its supplied actor, time, scope, and result fields without merging them. | Test |
| FR-239-AC-9 | Given public, controlled, withheld, and derivative evidence, outputs apply the supplied disposition; withheld content is absent while its identity and reason remain visible. | Test |
| FR-239-AC-10 | Given hostile text and oversized diagnostic or evidence fields, generated views escape active markup, mark bounded excerpts as truncated, and retain source references. | Test |
| FR-239-AC-11 | Given the generated HTML opened with `file://` in a browser, users can search, expand source details, and print the report without network requests. | Test |
| FR-239-AC-12 | Given a legacy validation-report JSON selected as a frozen input, the JSON report preserves its supplied status field and value under the source's identity and role. | Test |
| FR-239-AC-13 | Given a prior report manifest and current frozen inputs, the `compare` operation identifies added, removed, changed, and unchanged inputs and changed report model content without modifying the prior report. | Test |
| FR-239-AC-14 | Existing dossier and validation-report commands retain their established status semantics and export validation behavior. | Test |
| FR-239-AC-15 | Given no expected-population declaration, every report view marks completeness as `not_assessed`; given a supplied typed test-activity inventory, views identify its source, count, and exact missing items, and count an item only when a library-owned test record explicitly maps to the declared subject and expected item. | Test |
| FR-239-AC-16 | Given an explicitly empty expected population and no selected inputs, generation publishes an empty report marked `empty` rather than refusing or treating it as complete execution. | Test |
| FR-239-AC-17 | Given library-owned matrix and assurance-argument records, the machine-readable report preserves their typed meanings and the readable views show criterion evidence status and the top claim separately. | Test |
| FR-239-AC-18 | Given source-library and packaged-executable test activities with different platforms and outcomes, each typed activity retains its subject, run identity, platform, source revision, and result without merging retries. | Test |
| FR-239-AC-19 | Given no anomaly-set input and, separately, a selected empty anomaly set, the report distinguishes `not provided` from `none known`. | Test |
| FR-239-AC-20 | Given an output destination that appears after report staging begins, publication refuses to replace it and preserves its contents. | Test |
| FR-239-AC-21 | Given a library-owned criterion matrix, the readable views preserve each binding's suite, run identity, timestamp, tool, revision, recorded outcome counts, findings, and unevaluated checks without inferring a verdict or a source join. | Test |
| FR-239-AC-22 | Given a library-owned assurance argument, the readable views show its assumptions, participant authority and independence, criterion decisions, challenges, and claim evidence references; given typed clause attestations, the view names the exact claim and subject alongside the attested clause, evidence, actor, authority, and validity interval. | Test |

## Dependencies

- **Upstream**: [FR-238](./FR-238-profile-aware-assurance-claims.md) defines separated assurance conclusions; [FR-115](./FR-115-requirement-matrix.md) defines matrix semantics; [FR-196](./FR-196-release-receipt.md) defines release receipts; [FR-217](./FR-217-validation-report.md), [FR-218](./FR-218-validation-report-completeness-and-signoff.md), and [FR-219](./FR-219-validation-report-tool-evidence.md) define retained validation-report content; [FR-223](./FR-223-assurance-case-context-and-counter-claims.md) and [FR-225](./FR-225-signed-acceptance-of-case-content.md) define case context and signed acceptance; [FR-180](./FR-180-source-profile-selection.md) and [FR-181](./FR-181-clause-applicability-evaluation.md) define explicit source profiles and clause results; [FR-191](./FR-191-dossier-command.md) defines dossier generation and export checks.
