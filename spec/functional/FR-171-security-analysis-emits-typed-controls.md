---
id: FR-171
title: "The security analysis skill writes control and scope_exclusion artifacts, not a prose section"
type: FR
relationships:
  - target: "ix://agent-ix/spec-objects-security/FR-014"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-security/FR-016"
    type: "depends_on"
  - target: "ix://agent-ix/dossier/FR-180"
    type: "depends_on"
  - target: "ix://agent-ix/dossier/FR-181"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-security/FR-021"
    type: "depends_on"
---

# FR-171: The security analysis skill writes control and scope_exclusion artifacts, not a prose section

## Description

The `spec-security-analysis` skill writes its result as typed spec-objects-security artifacts: one `control` artifact per
control the component implements, whose `## Mappings` table names clause references, and one `scope_exclusion` artifact per
clause outside the component's boundary. It no longer writes Section 19 "Compliance Standards Traceability" into
`spec/spec.md`.

## Rationale

The prose section cannot be validated, resolved against a clause set or fed to the discharge report. Typed artifacts can.
Nothing is written into `spec/spec.md` because the artifacts are the record.

## Behavior

- The skill's output step SHALL author each control with `quoin write` using the `control` template.
- The skill SHALL fill `## Mappings` with Set and Clause rows (spec-objects-security FR-014).
- The skill SHALL link each control to the FR, NFR or StR it implements, in the control's frontmatter `relationships`.
- The skill SHALL report a clause that applies with no covering requirement as a gap in its reply.
- For a clause outside the component, the skill SHALL author a `scope_exclusion` with `## Set`, `## Clause`, `## Responsible` and `## Rationale` sections (spec-objects-security FR-016). `## Responsible` names the responsible component by the bare id of a bundle artifact.
- When no responsible party is known, the skill SHALL write no exclusion.
- When no responsible party is known, the skill SHALL list the clause as having no responsible party in its reply.
- The skill SHALL write a control's `## Effectiveness` section as `not_assessed` unless a person supplied another value.
- The skill SHALL run `quire validate` over the artifacts it wrote and report failures.
- The skill's template and example SHALL be a `control` and a `scope_exclusion` artifact, replacing the Section 19 template and example.
- The skill's `scope_exclusion` template SHALL list, as the values of `## Decision`, the values the `ScopeExclusion` schema of the spec-objects-security module pinned in `default-modules.yaml` accepts (spec-objects-security FR-016).
- `SKILL.md` SHALL name, as the sections of a `scope_exclusion` artifact, the sections that schema requires and `## Expires at` for a `temporary_exception`, with a statement that the recorded decision is not itself an approval.
- The skill SHALL cite NIST SP 800-53 as Rev 5.2.0, the version of the clause set key `nist/sp800-53@5.2.0` ([FR-172](./FR-172-clause-set-sources-and-licence-boundary.md)).
- The change to the skill SHALL correct each NIST SP 800-53 and OWASP ASVS control number that the skill cites and that either is not a control of the cited release of the free source or identifies a control other than the one the citing row describes. A row that carries a shortened, older or reworded title of the control its number identifies is not wrong, and the change does not rename it.
- When an ASVS chapter id or title differs from the cited release, the change to the skill SHALL replace it with the cited release's chapter id and title.
- The PLAT-1426 change to the skill SHALL leave every other standard name in `SKILL.md` and the references of the free sources as it is.
- When a source profile is selected, the skill SHALL run `dossier profile evaluate --out-dir <tmp>` before mapping controls.
- When deciding which clauses apply, the skill SHALL use only the resulting `source-profile-evaluation-v1` document.
- When deciding which clauses apply, the skill SHALL NOT independently recompute clause applicability.
- For a clause whose evaluated outcome is `binding`, the skill SHALL author a `control` or `scope_exclusion` according to the component boundary and the other rules in this requirement.
- For a clause whose evaluated outcome is `unresolved`, the skill SHALL add a SpecReview item naming the missing context dimension.
- For a clause whose evaluated outcome is `unresolved`, the skill SHALL NOT author a `control` or `scope_exclusion` for that clause.
- The skill SHALL NOT map a `not_binding` clause or a clause from a set absent from the selected profile.
- When a selected profile includes a set reported `unavailable`, the skill SHALL report `not mapped, set not installed` for that set.
- When a selected profile includes a set reported `unavailable`, the skill SHALL continue mapping the other evaluated sets.
- When no source profile is selected, the skill SHALL report that no profile is selected, name `.ix/source-profile.yaml` as the missing selection file the repository supplies, and stop before mapping.
- When no source profile is selected, the skill SHALL NOT prompt a user.
- When no source profile is selected, the skill SHALL name the three default profile names defined by [spec-objects-security FR-021](ix://agent-ix/spec-objects-security/FR-021).
- When no source profile is selected, the skill SHALL NOT imply that a named profile is currently shipped or selectable unless its profile artifact is present.
- When no source profile is selected, the skill SHALL NOT default to all sources.
- The skill SHALL NOT write or change `.ix/source-profile.yaml` or any `context` value; the repository supplies profile selection and product facts.
- If `dossier profile evaluate` exits nonzero, the skill SHALL report the evaluation failure and stop before mapping.
- If `dossier profile evaluate` emits no document or a document that fails `source-profile-evaluation-v1` validation, the skill SHALL report the evaluation output failure and stop before mapping.
- If profile evaluation exits nonzero or emits no valid evaluation document, the skill SHALL NOT author any control or scope_exclusion.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-171-AC-1 | `skills/spec-security-analysis/SKILL.md` contains no instruction to write Section 19, and its output step names the `control` and `scope_exclusion` artifacts. | Inspection |
| FR-171-AC-2 | The shipped template and example artifacts each pass `quire validate` with the spec-objects-security module installed. | Test |
| FR-171-AC-3 | `SKILL.md` instructs `not_assessed` as the default `## Effectiveness` value and instructs no exclusion without a responsible party. | Inspection |
| FR-171-AC-4 | A diff of the PLAT-1426 change to the skill against its base shows no changed standard name in `SKILL.md` or the free-source references, other than ASVS chapter ids and titles replaced by those of ASVS 5.0.0. | Inspection |
| FR-171-AC-5 | `SKILL.md` instructs the gap and no-responsible-party reply and the `quire validate` run. | Inspection |
| FR-171-AC-6 | Every NIST SP 800-53 and OWASP ASVS control number cited anywhere under `skills/spec-security-analysis` is a control of Rev 5.2.0 and of ASVS 5.0.0 respectively and identifies the control its row describes, checked against the published catalogues; a number is wrong when the catalogue has no such control, or when the control it identifies is a different control from the one the row's name and description denote, and a shortened, older or reworded title of the same control does not make a number wrong; each wrong number is listed in the PR with its correction, and none remains. | Analysis |
| FR-171-AC-7 | `SKILL.md` names NIST SP 800-53 as Rev 5.2.0 and no other revision string. | Inspection |
| FR-171-AC-8 | Given a selected profile, the skill runs `dossier profile evaluate --out-dir <tmp>` and maps only clauses reported `binding`; a `not_binding` clause and a clause from a set absent from the evaluation document produce no artifact. | Test (TC-005), Test (TC-009) |
| FR-171-AC-9 | An `unresolved` clause appears in the SpecReview with its missing dimension named and produces no `control` or `scope_exclusion`. | Test (TC-006) |
| FR-171-AC-10 | An `unavailable` selected set is reported `not mapped, set not installed`, while binding clauses from evaluated sets are still mapped. | Test (TC-010) |
| FR-171-AC-11 | With no `.ix/source-profile.yaml`, the skill stops before mapping, emits no control or exclusion, reports that no profile is selected, names `.ix/source-profile.yaml` as the missing selection file the repository supplies, does not prompt a user, and names only the three profile names defined by spec-objects-security FR-021 without claiming each is currently shipped or selectable. | Test (TC-011) |
| FR-171-AC-12 | Fixture A's `source-profile.yaml` selects `web-app-baseline`, whose evaluation contains exactly `nist/sp800-53@5.2.0` and `owasp/asvs@5.0.0`, with `baseline=low` and `level=1`; every emitted mapping uses one of those keys and names a clause reported `binding` by that set's evaluation, and a mapping to a `not_binding` clause fails the test. | Test (TC-007) |
| FR-171-AC-13 | Fixture B's `source-profile.yaml` selects a profile containing only the OWASP set shared with Fixture A, `owasp/asvs@5.0.0`; every B mapping uses that key and a `binding` clause, B emits no NIST mapping, and the source-key sets are exactly the profile coverage: A uses only NIST and shared OWASP keys, while B uses only the shared OWASP key. | Test (TC-009) |
| FR-171-AC-14 | Before and after a skill run, `.ix/source-profile.yaml` and the evaluated profile context are unchanged; the skill authors neither selection nor product facts. | Test (TC-008) |
| FR-171-AC-15 | If profile evaluation exits nonzero, emits no document, or emits an invalid `source-profile-evaluation-v1` document, the skill reports the failure, emits no control or exclusion, and does not map any clause. | Test (TC-012) |
| FR-171-AC-16 | The `## Decision` values that the `scope_exclusion` template lists are exactly those the `ScopeExclusion` schema of the module pinned in `default-modules.yaml` accepts, `not_applicable` among them. | Test |
| FR-171-AC-17 | The sections that `SKILL.md` names for a `scope_exclusion` artifact are exactly those the pinned `ScopeExclusion` schema requires, plus `## Expires at`, which it gives for `temporary_exception` only; it says that the decision is not itself an approval. | Test |

## Dependencies

- **Upstream**: spec-objects-security [FR-014](ix://agent-ix/spec-objects-security/FR-014), [FR-016](ix://agent-ix/spec-objects-security/FR-016), [FR-021](ix://agent-ix/spec-objects-security/FR-021); [FR-180](ix://agent-ix/dossier/FR-180), [FR-181](ix://agent-ix/dossier/FR-181)
- **Downstream**: [FR-172](./FR-172-clause-set-sources-and-licence-boundary.md), [FR-173](ix://agent-ix/dossier/FR-173)
