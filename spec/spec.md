---
type: master-requirements
name: quoin
org: agent-ix
component_type: cli
implementation_language: typescript
title: "quoin Master Requirements Specification"
quality_attributes_not_applicable:
  - availability
  - safety
  - compliance
standards_alignment:
  - iso-iec-ieee-29148
relationships:
  - target: "ix://agent-ix/ix-cli-core"
    type: "depends_on"
  - target: "ix://agent-ix/ts-plugin-kit"
    type: "depends_on"
---

# Master Requirements Specification

## Purpose

`quoin` provides a standalone, installable CLI that gives a spec-authoring agent
everything it needs to start spec work: a catalog-driven authoring contract, a
user-extensible spec-module store, and launch points for governed
  review/planning workflows; a computed, evidence-backed test matrix; and
  trace-graph analyses. It runs on its own, so adopting spec-driven
development requires only this one tool on `PATH`.

This document is the top-level requirements artifact for the repository. It states
the scope and intent, indexes the requirement classes, and records how they trace
to one another. The authoritative requirements live as discrete files under
`spec/stakeholder/`, `spec/usecase/`, `spec/functional/`, `spec/non-functional/`,
and `spec/integration/`; this document indexes them.

## Scope

### In Scope

This specification governs:

- The `quoin` command surface: argument parsing; `version` and help; `catalog`
  list/show/validate; `write` authoring packs; `plugin`
  install/list/remove/ensure-defaults; the `review`/`to-plan` workflow
  launchers; the `matrix` evidence-backed matrix render; verification evidence
  retention and audit; ReqIF requirements import; and the `update` self-update command.
- Assembly of a Filament catalog from module roots (`QUOIN_MODULE_PATHS` and the
  installed module store) and the authoring contract it exposes — templates,
  schemas, and module roots.
- The committed default module set (`default-modules.yaml`) and its lazy,
  idempotent installation into `~/.ix/filament/modules`, plus user and community
  plugin records in `~/.ix/filament/registry.json`.
- Construction of the `quire validate` command an agent runs over authored spec
  files.
- The durable semantic-module architecture record that allocates authority and
  ownership across Quire, Quoin, `filament-core-data`, module repositories, and
  consumers without activating compiler, publication, or migration work.
- Read-only fan-out and change-impact views that consume a
  validated, source-grounded Quire assurance export and join it to Quoin's retained
  evidence and existing auditor verdicts without collecting evidence or defining policy.

* **Semantic module contract (issue #293):** the optional `semantic` manifest block, the typed-Properties/`sysml`-fence and Invariants/Operations mapping fixtures Quire implements, `data_schema` by path, legacy forms at `warning`, and derived package manifests — without compiling, publishing, or migrating anything.

### Delegated Responsibilities

`quoin` delegates these responsibilities:

- **`ix-flow`** owns workflow lifecycle (resume, advance, gate, status) once a run
  is launched. `quoin` starts the run and hands control to `ix-flow`.
- **`quire`** owns frontmatter-driven validation of authored files. `quoin`
  constructs the scoped `quire validate` command and the agent runs it; both read
  the same shared module store, so the authoring contract matches the validation
  rules. Quire also owns the authoritative artifact/relationship projection and
  publishes it as a versioned assurance export; Quoin validates that offline
  artifact before deriving graph-analysis views and does not re-parse frontmatter.
- **`@agent-ix/ts-plugin-kit`** owns install, registry, and reconcile mechanics.
  `quoin` maps CLI source arguments to typed sources and delegates the install.
- **`@agent-ix/ix-cli-core`** owns the runtime context, config-root resolution,
  and the npm-backed self-update. `quoin` builds on it and delegates the `update`
  command to its self-update primitive.
- **Dossier** owns the compliance and document generation commands. It consumes
  Quoin's specification, retained verification evidence, and typed projections.
  See the [v0.47.0 migration note](../docs/release-notes/v0.47.0.md).

## System Overview

`quoin` is a single `main(argv)` dispatcher built on `@agent-ix/ix-cli-core`. It
parses a leading command (and, for `catalog` and `plugin`, a subcommand), resolves
a config root, configures the shared runtime context, and dispatches to the
catalog, authoring, plugin, workflow, or self-update surface.

It assembles a Filament catalog from module roots and returns the local
templates, schemas, and a scoped `quire validate` command that the calling agent
uses as its authoring contract. It installs user and community modules through
`@agent-ix/ts-plugin-kit`, and it launches review/planning workflows and
hands their lifecycle to `ix-flow`.

`quoin` declares its default module set in the committed `default-modules.yaml` as
`git-subdir` sources and auto-installs that set on first catalog access
into the shared `~/.ix/filament/modules` store that `quire` also reads — so
authoring and validation see one identical catalog, and repeated work stays local.

## Requirements Architecture

Requirements are decomposed into the ISO/IEC/IEEE 29148 classes below. Each
requirement is a discrete file in its class directory and traces to its
neighbours: stakeholder needs (StR) drive user stories (US), which drive
functional requirements (FR); non-functional requirements (NFR) constrain the FRs;
and integration tests (IT) verify the boundaries `quoin` owns. This section is the
index; the files are authoritative.

### Stakeholder Requirements

- [StR-001](./stakeholder/StR-001-standalone-cli.md) — run spec work from a standalone CLI.
- [StR-002](./stakeholder/StR-002-extensible-vocabulary.md) — extend the vocabulary with community modules.
- [StR-003](./stakeholder/StR-003-shared-catalog.md) — authoring and validation share one catalog.
- [StR-004](./stakeholder/StR-004-governed-workflows.md) — review and planning run as governed workflows.
- [StR-005](./stakeholder/StR-005-offline-reproducible.md) — authoring stays offline-safe and reproducible.
- [StR-006](./stakeholder/StR-006-current-via-self-update.md) — keep quoin current with one command.
- [StR-009](./stakeholder/StR-009-accepted-software-verified-by-tests-that-ran.md) — acceptance rests on tests that ran and passed.

### User Stories

- [US-001](./usecase/US-001-author-root-artifact-with-objects.md) — author a root artifact with supporting objects.
- [US-002](./usecase/US-002-discover-authoring-contract.md) — discover an authoring contract before editing.
- [US-003](./usecase/US-003-install-community-module.md) — install and use a community spec module.
- [US-004](./usecase/US-004-validate-changed-spec-files.md) — validate changed spec files.
- [US-005](./usecase/US-005-start-gated-spec-workflow.md) — start a gated spec workflow.
- [US-006](./usecase/US-006-detect-conflicting-type-definitions.md) — detect conflicting type definitions across modules.
- [US-007](./usecase/US-007-review-into-specreview-docs.md) — review a spec into validated review docs.
- [US-008](./usecase/US-008-create-implementation-plan.md) — create an implementation plan from accepted requirements.
- [US-009](./usecase/US-009-install-in-any-coding-agent.md) — install quoin in the coding agent of my choice.
- [US-010](./usecase/US-010-author-specs-for-my-own-organization.md) — author specs for my own organization.
- [US-011](./usecase/US-011-generate-property-tests-from-criteria.md) — generate property tests from acceptance criteria.
- [US-012](./usecase/US-012-generate-fuzz-harnesses.md) — generate fuzz harnesses for specified input surfaces.
- [US-013](./usecase/US-013-reason-about-semantic-module-boundaries.md) — reason about semantic modules without confusing definitions and projections.
- [US-014](./usecase/US-014-audit-default-module-semantic-fit.md) — audit the semantic fit of the complete default-module corpus. ⛔ **Withdrawn** (#654)
- [US-015](./usecase/US-015-assess-intervention-experiments.md) — assess intervention experiments without overstating causality.
- [US-020](./usecase/US-020-declare-a-semantic-module-contract-once.md) — declare a module's semantic contract once against the shared grammar.
- [US-022](./usecase/US-022-measure-the-corpus-against-completed-modules.md) — measure the governed corpus against the completed module schemas before promotion. ⛔ **Withdrawn** (#388)
- [US-023](./usecase/US-023-record-a-run-that-names-its-own-requirements.md) — record a run whose result file names the requirements it verified.
- [US-025](./usecase/US-025-report-a-quoin-security-vulnerability.md) — privately report a security vulnerability in quoin.

### Functional Requirements

**CLI framework**

- [FR-001](./functional/FR-001-parse-command-line.md) — parse the command line into command, flags, and positionals.
- [FR-002](./functional/FR-002-print-package-version.md) — report the installed package version.
- [FR-003](./functional/FR-003-print-usage-and-help.md) — print usage and command-scoped help.
- [FR-004](./functional/FR-004-resolve-config-root.md) — resolve the config root and configure the runtime context.
- [FR-005](./functional/FR-005-reject-unknown-commands.md) — reject unknown commands and subcommands.

**Catalog**

- [FR-006](./functional/FR-006-locate-module-roots.md) — locate a module root from a candidate path.
- [FR-007](./functional/FR-007-assemble-module-roots.md) — assemble module roots in a defined order.
- [FR-008](./functional/FR-008-deduplicate-modules.md) — deduplicate module roots and names first-wins.
- [FR-009](./functional/FR-009-read-module-manifest.md) — read each module manifest into catalog entries.
- [FR-010](./functional/FR-010-case-insensitive-type-lookup.md) — look up catalog types case-insensitively.
- [FR-011](./functional/FR-011-list-and-show-catalog.md) — list the catalog and show a single type.
- [FR-012](./functional/FR-012-detect-duplicate-types.md) — detect duplicate type definitions and validate the catalog.

**Authoring**

- [FR-013](./functional/FR-013-resolve-requested-types.md) — resolve the requested types for an authoring pack.
- [FR-014](./functional/FR-014-emit-authoring-contract.md) — emit an authoring contract per resolved type.
- [FR-015](./functional/FR-015-emit-quire-validate-command.md) — emit a scoped Quire validation command.

**Module store and plugins**

- [FR-016](./functional/FR-016-default-modules-schema.md) — default module set manifest schema (`object: data_schema`).
- [FR-017](./functional/FR-017-reconcile-default-modules.md) — reconcile the default module set into the shared store.
- [FR-018](./functional/FR-018-map-plugin-sources.md) — map plugin source arguments to typed sources.
- [FR-019](./functional/FR-019-manage-plugin-registry.md) — install, list, and remove plugins through the registry.
- [FR-024](./functional/FR-024-plugin-catalog-library-api.md) — expose plugin and catalog operations as a stable library API (withdrawn).

**Workflows**

- [FR-020](./functional/FR-020-resolve-workflow-skills.md) — expose workflow launchers and resolve their skills.
- [FR-021](./functional/FR-021-launch-ix-flow-runs.md) — launch workflow runs through ix-flow.

**Self-update**

- [FR-022](./functional/FR-022-self-update.md) — upgrade quoin to the latest published release.

**Configuration**

- [FR-023](./functional/FR-023-runtime-configuration.md) — quoin runtime configuration surface (`object: configuration`).
- [FR-025](./functional/FR-025-resolve-authoring-organization.md) — resolve the authoring organization.
- [FR-026](./functional/FR-026-dispatch-through-oclif-runner.md) — dispatch commands through the oclif runner (withdrawn).
- [FR-027](./functional/FR-027-store-the-authoring-organization.md) — store the authoring organization.

**Assurance evidence and reporting**

- [FR-028](./functional/FR-028-generate-property-tests-from-criteria.md) — generate property tests from classified criteria.
- [FR-029](./functional/FR-029-consume-the-quire-json-contract.md) — consume the published Quire JSON contract.
- [FR-030](./functional/FR-030-evidence-store.md) — retain the evidence store as the artifact of record.
- [FR-031](./functional/FR-031-catalog-driven-advisor.md) — advise verification methods from the catalog.
- [FR-032](./functional/FR-032-evidence-auditor.md) — audit freshness, suspicion, and vacuous evidence.
- [FR-033](./functional/FR-033-evidence-format-adapters.md) — transcribe supported evidence formats.
- [FR-034](./functional/FR-034-finding-shaped-evidence.md) — retain finding-shaped evidence.
- [FR-298](./functional/FR-298-mcdc-evidence.md) — retain MC/DC coverage read from llvm-cov and report it per decision.
- [FR-310](./functional/FR-310-static-analysis-evidence.md) — read Clippy and SARIF results with named exceptions and the source that was read.
- [FR-035](./functional/FR-035-combinatorial-coverage.md) — compute declared combinatorial coverage.
- [FR-036](./functional/FR-036-architecture-conformance.md) — verify architecture conformance.
- [FR-037](./functional/FR-037-declared-vocabulary-completeness.md) — verify declared-vocabulary completeness.
- [FR-038](./functional/FR-038-generate-fuzz-harnesses.md) — generate fuzz harnesses from Fuzz obligations.
- [FR-039](./functional/FR-039-mutation-score-threshold.md) — retain mutation score thresholds.
- [FR-040](./functional/FR-040-assurance-case-view.md) — provide evidence inputs for derived assurance cases.
- [FR-041](./functional/FR-041-sbom-inventory-evidence.md) — transcribe SBOM inventories.
- [FR-042](./functional/FR-042-agent-eval-evidence.md) — transcribe agent-eval reports.
- [FR-043](./functional/FR-043-quality-benchmark.md) — run the governed quality benchmark.
- [FR-044](./functional/FR-044-plan-governed-measurements.md) — retain plan-governed measurements.
- [FR-210](./functional/FR-210-retained-proof-integrity-statement.md) — retain signed proof integrity statements in independent storage.
- [FR-212](./functional/FR-212-module-lag-warning.md) — warn when an installed default module is not at the CLI pin, and fail when one is missing.
- [FR-283](./functional/FR-283-refuse-a-strict-audit-that-cannot-see-the-requirements.md) — refuse a strict audit that cannot see the requirements.
- [FR-299](./functional/FR-299-role-independence-report-command.md) — report the role independence of a release from a project's records.
- [FR-221](./functional/FR-221-quoin-vulnerability-reporting-policy.md) — document the private vulnerability reporting route for quoin.

**Authorization policy analysis**

- [FR-275](./functional/FR-275-generate-never-permits-questions-from-authored-policy-mappings.md) — generate stable never-permits questions from authored mappings.
- [FR-276](./functional/FR-276-record-policy-analysis-results-as-evidence.md) — adapt analyzer question results into Quoin evidence.
- [FR-279](./functional/FR-279-policy-questions-beside-configured-access.md) — report policy questions beside configured access.
- [FR-300](./functional/FR-300-record-results-of-a-built-image.md) — record results of a built image and show the image in the matrix.
- [FR-293](./functional/FR-293-compare-reported-actions-with-approved-access.md) — compare reported actions with approved access.

**Migration reconciliation**

- [FR-301](./functional/FR-301-reconcile-source-and-target-data.md) — reconcile source and target data of a stage; a difference without a recorded explanation fails it.
- [FR-302](./functional/FR-302-replay-recorded-behaviour.md) — replay a behaviour corpus, or run old and new on the same inputs.
- [FR-303](./functional/FR-303-report-lost-traces-between-matrices.md) — report code and test traces lost between two matrices.
- [FR-304](./functional/FR-304-maximum-evidence-age.md) — show evidence older than the maximum age of its suite, and do not count it as healthy.
- [FR-305](./functional/FR-305-recovery-query.md) — answer what is needed to recover a system and every system that needs it.
- [FR-306](./functional/FR-306-recovery-drill-evidence.md) — say which clauses a signed recovery drill is evidence for.
- [FR-307](./functional/FR-307-ix-module.md) — ship quoin as the `ix quoin` module, beside its own install.
- [FR-308](./functional/FR-308-continuity-query.md) — answer what is needed to keep a process going while its systems are down.
**Tool verification evidence**

- [FR-235](./functional/FR-235-quoin-selftest.md) — run self-tests against the installed binary.
- [FR-236](./functional/FR-236-selftest-run-record.md) — retain versioned self-test run records.
- [FR-237](./functional/FR-237-independent-validation-kit-verification.md) — independently verify each released tool validation kit (deferred: planned, not available).
- [FR-254](./functional/FR-254-import-reqif-requirements.md) — import bounded ReqIF requirements as source-owned records.

**Semantic-module architecture**

- [FR-117](./functional/FR-117-record-semantic-data-planes.md) — record the four semantic data planes.
- [FR-118](./functional/FR-118-allocate-semantic-module-ownership.md) — allocate subsystem ownership.
- [FR-119](./functional/FR-119-declare-authority-by-concern.md) — declare authority by concern.
- [FR-049](./functional/FR-049-preserve-dynamic-and-generated-modules.md) — preserve dynamic modules and finite generated packages.
- [FR-050](./functional/FR-050-reconcile-quire-decisions.md) — reconcile the architecture with Quire decisions.

**Trace marks in test result output** (ADR-100)

- [FR-120](./functional/FR-120-trace-marks-in-test-result-output.md) — trace ids are marks in test result output.
- [FR-121](./functional/FR-121-record-key-sections-mapping.md) — record-key sections map to a module's own record keys.
- [FR-122](./functional/FR-122-architecture-record-keys-mapping.md) — architecture object record keys mapping.
- [FR-123](./functional/FR-123-model-table-sections-mapping.md) — enumeration `## Values` and model-table sections map to record keys.
- [FR-124](./functional/FR-124-inspect-installed-semantic-modules.md) — `quoin module inspect` reports each installed module's semantic contract and import locks.
- [FR-130](./functional/FR-130-protocol-scenario-evidence-intake.md) — `evidence.record_scenario` files a typed Quire Protocol scenario-evidence record or refuses it by kind.
- [FR-137](./functional/FR-137-detect-and-place-licensed-packs.md) — a module with a restricted clause set or crosswalk set is a pack, derived at install, refused from inside a git work tree, and marked in `module list`.
- [FR-282](./functional/FR-282-refuse-a-clause-set-declared-twice-in-one-module.md) — a module that lists one clause-set key more than once is refused, naming the files.
- [FR-138](./functional/FR-138-packs-never-come-from-hosted-sources.md) — a pack is never installed from a hosted source and never sits in the default module set.
- [FR-139](./functional/FR-139-pack-writes-nothing-into-a-repository.md) — pack install, list, inspect and remove write only under `IX_HOME`.
- [FR-149](./functional/FR-149-osv-scanner-advisory-report-adapter.md) — the OSV-Scanner JSON report is a finding-shaped adapter behind a replaceable boundary: packages with no vulnerabilities form a clean scan; a missing `results` or `packages` array or a vulnerability without an id is refused; the database is stated `not recorded` when the report exposes none.
- [FR-151](./functional/FR-151-differential-report-v2-adapter.md) — the `differential-report` adapter reads `filament.differential-report/v2` directly (replacing the producerless `differential-summary/v1` reader): agreement is one `pass` or `fail`, inconclusive and unavailable are `error`, disagreement is named and not transcribed, and any other schema or non-canonical or malformed report is refused by `filament-analyze`'s own validator.
- [FR-152](./functional/FR-152-analysis-run-entry-link-to-obligation.md) — an analysis run entry binds to an obligation only through the recorder's `--discharges` ids (FR-041, admitted for `differential-report`); nothing is inferred from the symbol.
- [FR-153](./functional/FR-153-analysis-result-counting-by-disposition.md) — an analysis result counts only as a FR-078 `qualified-record` claim; fail, error and disagreement are `failed`, `errored` and `absent`.
- [FR-150](./functional/FR-150-licence-and-ban-policy-findings.md) — a person-authored `licence-policy-v1` file is evaluated over the licences in the ingested Syft SBOM as a finding-shaped adapter (no new producer, no shipped policy); disallowed, banned and unknown-licence components become findings that join onto SOUP records and the SOUP report with person-owned dispositions.
- [FR-171](./functional/FR-171-security-analysis-emits-typed-controls.md) — the security analysis skill writes typed `control` and `scope_exclusion` artifacts instead of a prose section.
- [FR-172](./functional/FR-172-clause-set-sources-and-licence-boundary.md) — mapped standards are clause sets: NIST and ASVS publishable, licensed sources only from local packs by clause id.
- [FR-242](./functional/FR-242-client-clause-text.md) — a person adds clause text from their own licensed copy to a text-free set, under the user config root; no report reads it.
- [FR-125](./functional/FR-125-content-addressed-measurement-attachments.md) — a measurement collection references immutable SHA-256 content-addressed binary attachments, verified on read.
- [FR-131](./functional/FR-131-percentage-metrics-over-enumerated-population.md) — a percentage metric is taken over a plan-enumerated population its observations must state exactly.
- [FR-132](./functional/FR-132-paired-run-metrics.md) — a metric that states two runs agree is computed from a paired comparison of two collections under the plan's `paired_run` relation, inconclusive below `minimum_pairs`.

**Semantic-module type-fit audit** — ⛔ **Withdrawn** (#654)

- [FR-051](./functional/FR-051-snapshot-semantic-audit-scope.md) — snapshot audit scope and provenance.
- [FR-052](./functional/FR-052-inventory-default-module-corpus.md) — inventory the complete default-module corpus.
- [FR-053](./functional/FR-053-score-semantic-type-fit.md) — score and disposition every declared type.
- [FR-054](./functional/FR-054-publish-semantic-audit-artifacts.md) — publish canonical audit artifacts.
- [FR-055](./functional/FR-055-reconcile-semantic-audit-findings.md) — reconcile findings with current contracts.

**Intervention-experiment evidence**

- [FR-056](./functional/FR-056-intervention-experiment-record.md) — define intervention-experiment evidence records.
- [FR-057](./functional/FR-057-intervention-experiment-intake-report.md) — ingest and report intervention-experiment evidence.
- [FR-058](./functional/FR-058-agent-eval-intervention-producer.md) — produce intervention evidence from retained real agent-evaluation runs.

**Operational evidence**

- [FR-059](./functional/FR-059-operational-evidence-records.md) — define standing-capability and exercise records.
- [FR-060](./functional/FR-060-operational-evidence-intake-report.md) — ingest operational evidence and evaluate clocked discharge.
- [FR-061](./functional/FR-061-github-actions-release-operational-producer.md) — produce linked operational records from retained GitHub Actions release run exports.
- [FR-266](./functional/FR-266-wind-reference-scenario.md) — identify the shared synthetic wind scenario and its authoritative sources.
- [FR-267](./functional/FR-267-wind-reference-replay.md) — publish the expected maintenance, rollout and advisory decisions of the wind scenario with scoped evidence.


**Semantic module contract (issue #293)**

- [FR-070](./functional/FR-070-semantic-module-manifest-extension.md) — optional, versioned `semantic` manifest block.
- [FR-071](./functional/FR-071-typed-properties-mapping.md) — typed Properties table and SysML fence map to one `FieldDecl[]`.
- [FR-072](./functional/FR-072-invariants-and-operations-mapping.md) — Invariants and Operations map to `ClauseRef[]` and `OperationDecl[]`.
- [FR-104](./functional/FR-104-relationships-mapping.md) — the Relationships typed table maps to `RelationDecl[]` with a locus per row.
- [FR-073](./functional/FR-073-data-schema-by-path.md) — `data_schema` by emitted-schema path.
- [FR-074](./functional/FR-074-legacy-authoring-forms.md) — legacy authoring forms at `warning` with a declared migration.
- [FR-075](./functional/FR-075-semantic-package-exports-and-locks.md) — package exports, imports, locks, and generated coordinates.

**Withdrawn semantic-module corpus requirements (issue #388)**

- [FR-084](./functional/FR-084-enumerate-the-governed-corpus.md) — enumerate the governed corpus. ⛔ **Withdrawn** (#388)
- [FR-085](./functional/FR-085-resolve-the-completed-module-set.md) — resolve the completed module set and its contract surfaces. ⛔ **Withdrawn** (#388)
- [FR-086](./functional/FR-086-assign-one-measurement-state-per-document.md) — assign exactly one measurement state to every corpus document. ⛔ **Withdrawn** (#388)
- [FR-087](./functional/FR-087-evaluate-declared-markdown-mappings.md) — evaluate declared Markdown mappings and validate the extracted record. ⛔ **Withdrawn** (#388)
- [FR-088](./functional/FR-088-measure-the-l3-properties-representation.md) — measure the L3 Properties representation of every measured document. ⛔ **Withdrawn** (#388)
- [FR-089](./functional/FR-089-partition-every-failure.md) — partition every failure with an owner and a disposition. ⛔ **Withdrawn** (#388)
- [FR-090](./functional/FR-090-publish-rates-with-unit-population-and-method.md) — publish every rate with its unit, population and method. ⛔ **Withdrawn** (#388)
- [FR-091](./functional/FR-091-account-for-known-tool-defects.md) — account for known tool defects as cited, distinct states. ⛔ **Withdrawn** (#388)
- [FR-092](./functional/FR-092-stay-advisory-and-read-only.md) — stay advisory and read-only over the corpus. ⛔ **Withdrawn** (#388)

### Non-Functional Requirements

- [NFR-001](./non-functional/NFR-001-idempotent-offline-reconcile.md) — default-module reconciliation is idempotent and offline-safe.
- [NFR-002](./non-functional/NFR-002-deterministic-catalog.md) — catalog assembly is deterministic.
- [NFR-003](./non-functional/NFR-003-actionable-errors.md) — failures surface as actionable errors.
- [NFR-004](./non-functional/NFR-004-standalone-dependencies.md) — quoin runs as a standalone package.
- [NFR-005](./non-functional/NFR-005-catalog-driven-workflows.md) — workflows reference catalog-defined types.
- [NFR-006](./non-functional/NFR-006-eval-metric-capture.md) — the agent eval set captures efficiency metrics.
- [NFR-007](./non-functional/NFR-007-external-tool-invocation.md) — `ix-flow` is invoked by name and its failures surface.
- [NFR-008](./non-functional/NFR-008-strict-manifest-parsing.md) — corrupt manifests abort assembly rather than drop silently.
- [NFR-013](./non-functional/NFR-013-traceable-semantic-architecture.md) — decisions remain traceable and standalone-readable.
- [NFR-014](./non-functional/NFR-014-non-disruptive-architecture-record.md) — architecture recording remains non-disruptive.
- [NFR-015](./non-functional/NFR-015-complete-reproducible-semantic-audit.md) — audit completeness and reproducibility. ⛔ **Withdrawn** (#654)
- [NFR-016](./non-functional/NFR-016-read-only-semantic-audit.md) — read-only, non-disruptive auditing. ⛔ **Withdrawn** (#654)
- [NFR-017](./non-functional/NFR-017-non-disruptive-manifest-evolution.md) — semantic manifest evolution invalidates no current manifest or artifact.
- [NFR-021](./non-functional/NFR-021-reproducible-corpus-measurement.md) — reproducible corpus measurement. ⛔ **Withdrawn** (#388)
- [NFR-022](./non-functional/NFR-022-bounded-read-only-measurement-run.md) — bounded, read-only measurement run. ⛔ **Withdrawn** (#388)
- [NFR-023](./non-functional/NFR-023-figures-carry-their-provenance.md) — published figures carry their provenance.
- [NFR-029](./non-functional/NFR-029-self-contained-result-evidence.md) — a result artifact is interpretable without its source tree.
- [NFR-032](./non-functional/NFR-032-differential-report-intake-is-bounded-and-deterministic.md) — differential report intake refuses input over `MAX_REPORT_BYTES` unparsed and is deterministic.
- [NFR-033](./non-functional/NFR-033-analysis-counting-never-infers-a-binding.md) — counting an analysis result infers no binding and gives the same result in any record order.
- [NFR-045](./non-functional/NFR-045-policy-analysis-evidence-preserves-verdicts.md) — preserve analyzer verdicts without turning failures or unknown output into passing evidence.

### Integration Tests

- [TC-001](./test/TC-001-differential-report-v2-adapter.md) — the differential report v2 adapter transcribes every disposition and refuses malformed reports.
- [TC-002](./test/TC-002-analysis-result-counting.md) — an analysis result is discharged, bound and counted only as a qualified passing record.
- [IT-001](./integration/IT-001-default-module-reconcile.md) — default module set reconciles from git, then serves offline.
- [IT-002](./integration/IT-002-github-plugin-install.md) — community plugin installs from a GitHub source into the catalog.

### Verification Layers

Three layers verify this specification, each named in the requirements above:

- **Unit tests** — deterministic command and module behaviour, mapped requirement
  to test by the trace tags `quoin matrix` computes (`make test`, 100% coverage).
- **Agent evals** — the agent-pty matrix [TM-002](./evals.md) drives the real
  agent through `quoin` + `quire` end to end and records efficiency metrics
  (NFR-006).
- **Integration tests** — the two live-git boundaries `quoin` owns
  (`spec/integration/`).

## Module Store

`quoin` declares its public default `spec-artifacts-*` and `spec-objects-*`
modules in the committed `default-modules.yaml` as `git-subdir` sources named by repository,
and installs that set on first catalog access into the Filament module store —
lazily, idempotently, and (once installed) entirely offline. The
install is triggered by the `catalog` and `write` commands and on demand via
`quoin plugin ensure-defaults`, the explicit entry point external tools such as
`quire validate` use to bootstrap the set. Private modules, including
`engineering-assurance`, require an explicit authorized installation and are
never fetched by default. User and community plugins are recorded in the local
registry and materialized into the same store. Because that store is the one
`quire` reads, installs and validation see an identical catalog.

## Quality Characteristics Not Applicable

The ISO 25010 characteristics `spec-artifacts-iso` declares are swept by
`quoin completeness` (FR-037). Three do not apply to this component, and a
characteristic excused without a written reason is a `high` finding — so the
reasons are here rather than in a bare frontmatter list.

| Characteristic | Justification |
| -------------- | ------------- |
| availability | quoin is a command-line tool, not a service. It has no uptime, no session and no request to fail; a run either completes or exits non-zero, which reliability already governs. |
| safety | quoin actuates nothing. Its outputs are files and an exit code, and no physical process, medical device or vehicle function reads them, so no hazard analysis has a subject. |
| compliance | no regulatory regime governs a developer specification tool. Licensing obligations are real but are a distribution property of the package, not a quality characteristic of its behaviour. |

## References

- ISO/IEC/IEEE 29148 — Requirements engineering.
- `@agent-ix/ix-cli-core` — runtime context, config root, and self-update.
- `@agent-ix/ts-plugin-kit` — marketplace install, reconcile, and registry
  primitives for the default set and for user and community plugins.
- `ix-flow` — workflow lifecycle (resume/advance/gate/status) after launch.
- `quire` — frontmatter-driven validation over authored spec files.
