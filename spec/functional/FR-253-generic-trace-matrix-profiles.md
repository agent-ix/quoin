---
id: FR-253
title: "Select a reusable module profile for the dossier trace matrix"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-194"
    type: extends
  - target: "ix://agent-ix/quoin/FR-201"
    type: references
  - target: "ix://agent-ix/quoin/FR-244"
    type: references
  - target: "ix://agent-ix/quoin/FR-191"
    type: extends
  - target: "ix://agent-ix/quoin/StR-010"
    type: traces_to
---

# FR-253: Select a reusable module profile for the dossier trace matrix

## Description

Quoin MAY render its existing evidence-backed trace matrix through a
module-installed profile. The profile supplies display labels and directed
relationship selectors over existing Quire records and MatrixOutput data. The
engine adds no record type, invents no relationship, and makes no compliance
claim. With no selected profile, FR-194 output is unchanged.

## Inputs

- `--trace-matrix-profile <NAME>` on `quoin dossier generate`, `check` and
  `export`.
- The `trace-matrix-profile-v1` artifact at
  `trace-matrices/<NAME>.yaml` under exactly one module root selected for the
  run, using FR-244's module-root selection rules.

## Format

The YAML document is closed and has these members:

| Member | Type | Rule |
|---|---|---|
| `schemaVersion` | string | exactly `trace-matrix-profile-v1` |
| `name` | string | non-empty and equal to the file stem |
| `roles` | object | exactly the seven role keys below |
| `relationships` | list | zero or more directed Quire relationship selectors |

The role keys are `userNeed`, `designInput`, `designOutput`, `verification`,
`validation`, `designReview`, and `designTransfer`. Each value has a non-empty
`label`, a `source`, and, only for `records` or `matrix_criteria`, a non-empty
`recordKinds` list. `source` is one of `records`, `matrix_design_elements`,
`matrix_criteria`, or `release_snapshot`. The required source by role is:

| Role | Source |
|---|---|
| `userNeed` | `records`, exactly `[StR]` |
| `designInput` | `records`, exactly `[FR, NFR]` |
| `designOutput` | `matrix_design_elements`, no `recordKinds` |
| `verification` | `matrix_criteria`, exactly `[FR, NFR]` |
| `validation` | `matrix_criteria`, exactly `[StR]` |
| `designReview` | `records`, exactly `[Review]` |
| `designTransfer` | `release_snapshot`, no `recordKinds` |

The only supported relationship selectors are:

| From | To | Name | Direction |
|---|---|---|---|
| `designInput` | `userNeed` | `satisfies` | `source_to_target` |
| `designInput` | `userNeed` | `satisfied_by` | `target_to_source` |
| `designReview` | `designInput` | `reviews` | `source_to_target` |
| `designReview` | `designInput` | `reviewed_by` | `target_to_source` |

Each relationship has `from`, `to`, `name`, and `direction`. Any other
endpoint, name, or direction combination is invalid. A repeated selector is
invalid.

## Behavior

- When a caller selects a trace-matrix profile, Quoin SHALL read it only from
  `trace-matrices/<NAME>.yaml` under the selected module roots.
- Quoin SHALL refuse before writing output when the profile name is not one
  plain path component, no matching file exists, two module roots ship it, or
  its YAML or contract is invalid.
- Quoin SHALL apply a selected `--trace-matrix-profile` only to the
  `trace-matrix` document.
- Quoin SHALL preserve the submission's selected sections and clause ids when
  the caller selects `--trace-matrix-profile` with `--submission`.
- Quoin SHALL preserve FR-194's trace-matrix bytes and gaps when no profile is
  selected.
- A profile rendering SHALL retain FR-194's criterion rows and applicable
  evidence gaps, including statement, design cell, method, static and evidence
  status, criticality, software safety class, and their unassigned or missing
  evidence gaps.
- Quoin SHALL preserve each source and target identity, the profile-selected
  direction, and MatrixOutput's static and evidence statuses in each profile
  rendering.
- Quoin SHALL use FR-165's design blocks and resolved design-element ids in
  each profile rendering.
- Quoin SHALL NOT infer a design association from a matching label or id string.
- Quoin SHALL use FR/NFR criteria and their existing trace-tagged test binders
  for verification.
- Quoin SHALL use StR validation criteria and their own binders for validation.
- Quoin SHALL NOT use verification evidence to satisfy a validation role.
- The trace matrix SHALL render a validation gap when a validation criterion or
  its explicit binder is absent.
- Quoin SHALL select design review records only through the profile's directed
  `reviews` or `reviewed_by` relationship selectors.
- Quoin MAY render a release id and supplied snapshot baseline as standalone
  release evidence.
- Quoin SHALL report the missing design-output-to-release binding when the
  current release snapshot has no such relationship.
- Quoin SHALL NOT describe the release as a transferred design without that
  relationship.
- When the caller selects `--trace-matrix-profile` for the trace-matrix
  document and supplies `--snapshot` or `--release-verify`, Quoin SHALL use
  FR-201's closed readers and refuse with the source path and no selected
  document output when the supplied source is unreadable or invalid, including
  when trace-matrix is the only selected document.
- The trace matrix SHALL show each missing declared link.
- The trace matrix SHALL report each missing declared link as a
  `trace_link_missing` gap.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-253-AC-1 | A valid profile with all seven roles, exact role source and record-kind sets, and supported directed selectors loads from one module root; an unsafe name, missing or duplicate file, missing/extra role, wrong source/kinds, unsupported endpoint/name/direction combination, empty label/name, duplicate selector or unknown member refuses before output is written. | Test |
| FR-253-AC-2 | Without `--trace-matrix-profile`, the FR-194 trace-matrix body and gaps are byte-identical to the existing renderer. | Test |
| FR-253-AC-3 | A profile render follows `satisfies` and its declared inverse `satisfied_by` in the configured direction, preserving both endpoint ids; an unlinked design input renders a `trace_link_missing` gap. | Test |
| FR-253-AC-4 | FR-165 design blocks and design-element ids remain visible; FR/NFR criterion methods, test binders, static status and evidence status appear under verification, separately from StR validation criteria and binders. When verification evidence exists but no StR validation criterion or binder exists, validation remains a visible gap. | Test |
| FR-253-AC-5 | A Review document appears only when a declared directed `reviews` or `reviewed_by` edge connects it; an unrelated review does not appear and a missing review is a gap. A release id and snapshot baseline remain visible as standalone evidence, and a related or unrelated release still has the explicit unbound transfer gap. | Test |
| FR-253-AC-6 | `generate`, `check` and `export` accept the same selected trace-matrix profile; using one profile with two different submission profiles leaves each submission's section and clause selection unchanged. Selecting a profile without selecting `trace-matrix` refuses before output is written. | Test |
| FR-253-AC-7 | Profile mode retains the applicable FR-194 rows and gaps. When the caller selects `--trace-matrix-profile` and `trace-matrix` is the only selected document, each supplied unreadable or invalid snapshot or release-verify source is refused by the FR-201 reader with no selected output. A foreign-first merged relation still displays only its matched local endpoint and direction. | Test |

## Dependencies

- **Upstream**: [FR-194](./FR-194-dossier-trace-matrix-content.md),
  [FR-165](./FR-165-matrix-design-column.md),
  [FR-201](./FR-201-dossier-release-record-content.md),
  [FR-244](./FR-244-submission-profile.md).
- **Downstream**: module-owned profiles such as the FDA design-controls
  profile may select the generic contract without adding engine vocabulary.
