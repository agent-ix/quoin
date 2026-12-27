---
id: FR-186
title: "Carry Quoin release verification evidence with the tag attestation"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-112"
    type: "references"
  - target: "ix://agent-ix/quoin/FR-185"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-069"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-070"
    type: "requires"
---

# FR-186: Carry Quoin release verification evidence with the tag attestation

## Description

FR-186 specifies the Quoin repository's release-CI workflow and evidence
handoff only. It does not change Quoin product behavior: the Quoin library and
engine do not create, sign, or retain attestations or run records. For a pushed
signed `v*` tag, repository CI runs the declared suite, produces fresh
run-specific bindings and a run record as ephemeral workflow output, uploads
them only in that tag's `release-evidence` artifact, and passes the artifact to
the shared Engineering Assurance attestation workflow. The suite declaration
and binding registry remain maintained in source control; per-tag run records
and generated bindings are never committed. [FR-030](./FR-030-evidence-store.md)
keeps run facts separate from authored suite declarations and does not add a
commit field to a run record. The artifact provenance identifies the signed
tag, its resolved source commit, and the workflow run that produced the
evidence. The artifact also contains a version-2 execution-provenance Sigstore
bundle, signed by the source release workflow, whose DSSE envelope contains an
in-toto Statement v1. Its predicate binds that commit to the complete computed
Test Matrix and exact run-record bytes. The shared consumer authenticates this
bundle under
[Engineering Assurance FR-069](ix://agent-ix/engineering-assurance/FR-069)
before passing it to Quoin's export. After the suite passes and its current run
record is validated, the release producer prepares an immutable
assurance-package handoff from the exact release archives and frozen evidence.
The protected Engineering Assurance workflow seals and verifies that handoff
without running checked-out Quoin code. The consumer produces no Test Result when
the artifact or provenance is missing, unreadable, invalid, untrusted, or does
not match the signed tag's subject revision. When authenticated provenance
matches the signed tag, incomplete evidence or failed or stale criteria produce
a signed `FAILED` Test Result for the affected obligations.

## Inputs

- The signed `v*` release tag selected by the Quoin tag-attestation workflow.
- The declared `SUITE-001` release-verification test suite in
  [`spec/evidence/suites.md`](../evidence/suites.md).

## Outputs

- A workflow artifact named `release-evidence` containing the maintained suite
  declaration and binding registry, the complete computed Test Matrix for the
  tagged source revision, fresh run-specific bindings, the `SUITE-001` run
  record when produced, and `execution-provenance.dsse.json`, the signed
  Sigstore bundle binding the revision, suite declaration, matrix, and
  run-record bytes.
- A call to the shared Engineering Assurance workflow with
  `evidence_artifact` equal to `release-evidence`.
- For a passing suite with a validated current run record, a handoff artifact
  with `package/` and `prepare-result.json`, containing the exact published
  release archives, frozen evidence, captured protected policy, original
  provenance bundle and the report generated from those frozen inputs.

## Behavior

- For each pushed `v*` tag, the Quoin tag-attestation workflow SHALL run
  `make evidence` at the tagged source revision for `SUITE-001`.
- After the `SUITE-001` run attempt is recorded, the Quoin tag-attestation
  workflow SHALL upload the maintained suite declaration and binding registry,
  the complete computed Test Matrix, any available run-specific bindings and
  run record, and signed execution provenance as `release-evidence`.
  Run-specific bindings, matrix, provenance, and records SHALL remain only in
  that artifact and SHALL NOT be committed.
- The Quoin tag-attestation workflow SHALL use
  `application/vnd.agent-ix.execution-provenance.v2+json` as the in-toto
  statement's `predicateType`.
- The Quoin tag-attestation workflow SHALL include exactly `version`,
  `sourceRevision`, `suiteDeclarationsSha256`, `testMatrix`, and `runs` in the
  statement predicate.
- The Quoin tag-attestation workflow SHALL set `version` to `2` in the
  statement predicate.
- The Quoin tag-attestation workflow SHALL set `sourceRevision` to the full
  resolved commit for the signed tag.
- The Quoin tag-attestation workflow SHALL set `suiteDeclarationsSha256` to the
  lowercase SHA-256 digest of the exact `spec/evidence/suites.md` bytes.
- The Quoin tag-attestation workflow SHALL set `testMatrix` to the complete
  `requirements` array that `quoin matrix --json` writes at `sourceRevision`,
  the shape FR-185 reads.
- The Quoin tag-attestation workflow SHALL list `runs` in suite-id order with
  exactly `suite`, `recordPath`, and `sha256` for each expected run.
- The Quoin tag-attestation workflow SHALL set each present run's `sha256` to
  the lowercase SHA-256 digest of the exact run-record bytes.
- The Quoin tag-attestation workflow SHALL set an expected run's `sha256` to
  `null` when that run record was not produced.
- The source release workflow identity SHALL sign the statement through the
  configured GitHub OIDC and Sigstore trust path. The retained file SHALL be
  the complete JSON Sigstore bundle emitted by the signing action.
- The Quoin tag-attestation workflow SHALL identify the signed tag name in the
  `release-evidence` artifact.
- The Quoin tag-attestation workflow SHALL identify the resolved commit checked
  out for that tag in the `release-evidence` artifact.
- The Quoin tag-attestation workflow SHALL identify the producing workflow run
  in the `release-evidence` artifact.
- The Quoin tag-attestation workflow SHALL use those artifact values to
  identify the source and run represented by the uploaded bindings and record
  without adding source identity fields to the FR-030 run record.
- The Quoin tag-attestation workflow SHALL compute the Test Matrix from the
  resolved source commit used to run the declared suites.
- The Quoin tag-attestation workflow SHALL create signed provenance after the
  suite run attempt completes, whether or not it produced a run record.
- The Quoin tag-attestation workflow SHALL include each expected run record's
  exact relative path and digest in provenance.
- The Quoin tag-attestation workflow SHALL refuse artifact upload when the
  suite declaration, matrix, or provenance is missing.
- The Quoin tag-attestation workflow SHALL refuse artifact upload when a
  computed digest differs from the bytes being uploaded.
- The Quoin tag-attestation workflow SHALL refuse artifact upload when a run
  record digest is non-null but the corresponding run record is unavailable.
- The Quoin tag-attestation workflow SHALL compare the payload's `testMatrix`
  with the complete `quire matrix` result computed from the exact tagged
  revision and suite declarations before signing.
- The Quoin tag-attestation workflow SHALL fail completeness validation when
  the payload omits an active obligation, even when the payload is otherwise
  syntactically valid.
- The Quoin tag-attestation workflow SHALL pass
  `evidence_artifact: release-evidence` to the shared Engineering Assurance
  workflow.
- The attestation job SHALL consume the uploaded artifact without checking out
  or running Quoin repository code, in accordance with NFR-011.
- The Quoin tag-attestation workflow SHALL fail before the shared attestation
  call when it cannot upload the evidence artifact or provenance.
- The Quoin tag-attestation workflow SHALL authenticate provenance before
  calling the shared consumer.
- The Quoin tag-attestation workflow SHALL pass a failed suite attempt to the
  shared consumer as valid, authenticated incomplete evidence.
- The Quoin tag-attestation workflow SHALL pass an absent run record to the
  shared consumer as valid, authenticated incomplete evidence.
- The shared consumer SHALL return a `FAILED` verdict for each obligation
  affected by incomplete evidence.
- The tag-attestation workflow SHALL NOT modify the committed suite or binding
  registries and SHALL NOT commit generated run records to the repository.
- The native release producer SHALL expose a passing suite workflow output
  only when the evidence command succeeds and one current run record is
  validated.
- When the evidence command fails, the native release producer SHALL report
  its exit status.
- The native release producer SHALL upload authenticated release evidence
  before assurance-package handoff preparation.
- When the suite workflow output is negative or absent, the native release
  producer SHALL skip assurance-package handoff preparation and upload.
- The native release producer SHALL create an assurance-package handoff from
  the release archives and retained evidence on a passing suite without
  rebuilding the software archives.
- The native release producer SHALL retain the complete original execution
  provenance bundle and its exact decoded DSSE payload as distinct package
  members.
- The native release producer SHALL bind every package evidence item to the
  digest of its exact retained bytes and every software subject to the digest
  of its exact release archive.
- The handoff SHALL bind the required population to the retained SUITE-001
  record and the platform observations for each packaged executable, including
  the packaged self-test observations for Linux. Each binding SHALL identify
  the software subject and its release archive digest.
- The native release producer SHALL derive the assurance report only from
  explicit, frozen package inputs and SHALL NOT rerun a suite during report
  generation.
- On a passing suite, the producer SHALL verify the report renderer archive
  against a separately pinned SHA-256 checksum before extracting the
  executable. Engineering Assurance v0.17.2 invokes Quoin v0.46.0 via
  `quoin dossier assurance-report --request <FILE>` and the
  `quoin.assurance-report-request/v1` interface. Only the current release
  archives serve as software subjects.
- That renderer knows only runs with `schemaVersion` 1. For a run that states its
  source (FR-296), the producer SHALL give it the run with `schemaVersion` 1 and
  without `source`, and SHALL keep the original record unchanged in the package.
- The tag-attestation workflow SHALL pass both
  `assurance_package_artifact` and `assurance_package_policy_path` to the
  shared Engineering Assurance workflow at the same pinned tooling tag only
  when the suite workflow output is passing. It SHALL supply empty values for
  both inputs on a negative or absent output so the shared consumer can sign
  the Test Result without sealing the package. When the shared call succeeds
  with a negative or absent suite output, the tag-attestation workflow SHALL
  fail the run after the shared call completes.
- The release producer SHALL preserve failed or absent test and platform
  results as evidence; the shared workflow SHALL refuse to seal or publish a
  package when required assurance conditions are not satisfied.
- When preflight is enabled, the Linux resource trial workflow SHALL check out
  the dispatch commit and run the workspace evidence profile and Jev
  separately, with fail-fast and the native release's pinned artifact-process
  fixture.
- While preflight is enabled, the Linux resource trial workflow SHALL skip
  the signed resource report.
- The Linux resource trial workflow SHALL generate a signed resource report
  by default.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-186-AC-1 | Every active FR-186 criterion verified by Test is a required `SUITE-001` release binding, derived from the Test Matrix rather than listed by hand; a healthy workflow run at the tagged source produces passing bindings for each, while a failed or missing run record is retained as incomplete evidence. A criterion verified by Inspection is not a Test Result binding. | Test |
| FR-186-AC-2 | A workflow test confirms that the shared Engineering Assurance call receives `evidence_artifact: release-evidence` after the suite run attempt completes and the evidence artifact uploads successfully, including when the suite failed or produced no run record; an artifact upload or provenance-authentication failure prevents the call. | Test |
| FR-186-AC-3 | Static inspection confirms that the OIDC-enabled attestation job consumes the evidence artifact and runs no checked-out Quoin code. The retained inspection record identifies the tagged source revision, inspector, checked workflow path, and result; it remains separate from `SUITE-001` bindings and the Test Result. | Inspection |
| FR-186-AC-4 | After a tag-attestation run, the uploaded artifact contains the maintained suite declaration and binding registry, any available fresh run-specific bindings and run record, and no generated run-specific bindings or records are committed to the repository. | Test |
| FR-186-AC-5 | A workflow test confirms that the artifact provenance identifies the signed tag, its resolved source commit, and the producing workflow run, and that each identifies the source and run represented by the uploaded bindings and run record. | Test |
| FR-186-AC-6 | A consumer integration test confirms that absent evidence, invalid or untrusted provenance, a subject or revision mismatch, or evidence stale for the current signed-tag workflow produces no Test Result and no release attestation. With valid authenticated provenance, a missing required Test binding or symbol, an expected run declared absent by signed null digest, or a failed required Test criterion produces a signed `FAILED` Test Result for the affected Test obligations and does not authorize a passing release attestation. Active criteria verified by Inspection, including AC-3, are not Test Result obligations. | Test |
| FR-186-AC-7 | A workflow test confirms that `release-evidence` contains the signed Sigstore bundle whose DSSE envelope carries an in-toto Statement v1 with the exact execution-provenance predicate type and fields, suite-declaration digest, and complete matrix from the tagged commit; a Quire matrix comparison detects an omitted active Test criterion even with a valid signature. | Test |
| FR-186-AC-8 | A workflow test confirms that an expected run with no record is represented by a signed null digest, while a non-null digest without its referenced bytes is refused as an integrity failure under Quoin FR-185. Present run records must match their digests. With valid provenance, a signed null digest and absent bindings or symbols produce a signed `FAILED` Test Result for affected Test obligations; invalid provenance produces no Test Result. | Test |
| FR-186-AC-9 | Focused workflow tests confirm that authenticated release evidence is uploaded before handoff preparation. Handoff preparation, upload, and both shared sealing inputs require a passing evidence command and one validated current run record. A negative or absent suite output skips the handoff, leaves the shared signed Test Result path available, and fails the tag run after the shared call. A passing handoff contains the exact current native archives, frozen run and platform evidence, evidence-set, decoded provenance payload and unchanged original bundle. Each declared digest matches the retained bytes; required population entries resolve to the current suite record and per-target observations bound to their archive subjects. On a passing suite the workflow verifies the separately pinned Quoin v0.46.0 renderer archive checksum before extraction and uses its frozen `quoin dossier assurance-report --request <FILE>` interface through Engineering Assurance v0.17.2. The request selects only frozen inputs, and failed or absent evidence remains explicit. A run that states its source is a report input with `schemaVersion` 1 and without `source`, and its original bytes are in the package. | Test |
| FR-186-AC-10 | A workflow test confirms that a manual Linux resource trial defaults to the signed resource report without Jev. An explicit release preflight checks out the dispatch commit, uses the native release's pinned artifact-process fixture, runs the workspace evidence profile with fail-fast and Jev separately, and skips the signed resource report. | Test |
| FR-186-AC-11 | `quoin evidence release-provenance` is refused with `release_provenance_matrix_incomplete`, exits non-zero and writes no file when `--repo` is not checked out at `--source-revision` with `spec/` unchanged outside `spec/evidence/`, when a document of the spec is not read or a criterion is read by no module, or when the matrix lacks a criterion of the spec or states another method or retirement for one. The complete matrix of that commit is accepted. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-112](./FR-112-npm-distribution-from-release-assets.md), [FR-185](./FR-185-in-toto-test-result-export.md), and [Engineering Assurance FR-069](ix://agent-ix/engineering-assurance/FR-069) and [FR-070](ix://agent-ix/engineering-assurance/FR-070).
- **Downstream**: the shared release-attestation workflow defined by Engineering Assurance FR-070.
