---
id: FR-270
title: "Compare dated entitlement evidence with approved access"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-268"
    type: "depends_on"
  - target: "ix://agent-ix/dossier/FR-248"
    type: "depends_on"
---

# FR-270: Compare dated entitlement evidence with approved access

## Description

When supplied with dated customer entitlement exports and approved declarations,
Quoin SHALL report their effective access differences for the requested tenant
and identify what the available evidence establishes about access removal.

## Inputs

The customer integration engine produces `quoin.entitlement-snapshot/v1` JSON.
The [JSON Schema](../../rust/crates/quoin-core/schemas/entitlement-snapshot-v1.schema.json)
defines the envelope and row shapes. Each export names one authority, tenant
and source kind. A directory export carries account states and membership
edges. A cloud IAM, database or repository export carries application grants.
The effective time is the source observation time. Capture time is when the
export became available. Freshness ends at the exclusive `fresh_until` instant.
The format carries identifiers and entitlement metadata. Customer credentials
remain in the customer workflow engine.

An evaluation names the expected sources, an effective time and a knowledge
cutoff, a bounded [FR-268](./FR-268-effective-access.md) operational query and
the local members of the corresponding approved corpus. A comparison can
also name an earlier effective time, its knowledge cutoff and approved
members. The same tenant, query direction, seed and traversal limits apply
to both points. An evaluation requires at least one expected directory.
It is about one tenant. An export of another tenant, or of a source that the
evaluation does not name, is refused. An export that is effective after the
current effective time, or captured after the current knowledge cutoff, is not
used at the current point, and the report names it. A named source with no
eligible observation is unavailable.

## Behavior

- When ingesting an export, Quoin SHALL reject unknown versions or fields,
  wrong row kinds, repeated row keys, conflicting reuse of an export
  identity or an observation/capture pair, and malformed dates or
  qualified addresses. Repeating the same export with its rows in another
  order has the same effect as supplying it once. The export key is
  tenant, authority, source kind and export ID.
- When reconstructing a point, Quoin SHALL select the newest effective
  export per expected source observed by that point and available by its
  knowledge cutoff. Capture time breaks ties between observations. Absent,
  partial and stale sources remain explicit. Selecting a newer partial
  export does not restore rows from an older complete export.
- When a supplied export is of another tenant, or its authority and kind are
  not one of the expected sources, Quoin SHALL refuse the evaluation. The
  refusal names the export, its authority and its kind, and says to add the
  source or to use one request for each tenant. Without this refusal, access
  that the export still allows would be reported as removed.
- When the effective time or the capture time of a supplied export leaves it out
  of the current point, Quoin SHALL name the export, its source and the reason in
  the findings of that point. This is no error, because a history can hold later
  exports, and it changes no decision. Such an export can be a correction that
  still allows an access which the report shows as removed.
- When evaluating a point, Quoin SHALL use FR-268 for approved declarations
  and independently for configured access reconstructed from the selected
  memberships and grants. Starts are inclusive. Revocation and expiry
  are exclusive. The original source export keeps both active and inactive
  rows. The explicit qualified GovernedAsset/Security Asset pair
  identifies the inventory item and the corresponding access resource.
  Quoin verifies the two record kinds and the Security tenant, and refuses
  conflicting bindings within one point. A change of binding between
  points has its own finding and prevents an access-removal conclusion
  from comparing the two identities. When an authored AccessGroup resolves,
  its declared tenant governs the projected group. If that group has no
  usable tenant, the path cannot establish an allow. A group known only from
  the selected directory records uses those records' tenant.
- When a fresh directory reports a principal disabled, Quoin SHALL block
  an otherwise applicable configured allowance if every expected directory
  is fresh and complete and no other fresh directory reports that principal
  as active or orphaned. If coverage is incomplete or fresh observations
  disagree about whether the account is disabled, Quoin SHALL mark that
  allowance unknown. The original paths, observed grants, account states,
  and reason for the adjusted decision remain visible. An account-state
  change alone cannot establish removal of the underlying permission.
- When comparing approved with configured access, Quoin SHALL identify
  configured allows outside approved access, expected removals that
  still leave configured access, and approved access missing from covered
  configurations. The report flags an active, overdue directory membership
  with a source-declared expected end and active evidence of an orphaned
  account. It distinguishes an account explicitly reported as orphaned
  from a principal missing from a fresh, complete directory population.
- When comparing consecutive points, Quoin SHALL show added, changed and
  removed entitlement rows by source and separately show changes in
  effective decisions. Revocation, expiry or an omitted row only
  establishes effective removal when the configured result denies or
  excludes the permission, the relevant bindings agree, the sources are
  fresh and complete, and the FR-268 traversal is complete. An independent
  surviving access path prevents a removal result. An approved withdrawal
  with a changed asset binding, incomplete evidence, or an account-state
  adjustment is unproven.
- When the export selected for a source at the current point is older than the
  one selected at the previous point, the current point leaves out evidence
  that the previous point used. Quoin SHALL then report no loss of access as
  proven, and no omitted row of that source as removed. This happens only if the
  previous knowledge cutoff is the later one.
- When an access ends between two points, Quoin SHALL report its loss as proven
  only if no path of the current point can still give it. An applicable denial
  closes every path. Otherwise a path is closed only if a revocation, an expiry
  or a later start in the exports ends it, or if an approved group on it is of
  another tenant at both points. If an approved group moves to another tenant
  between the points, the approved record changed and not the configured access,
  so an active grant through that group leaves the loss unproven.
- When a comparison has no approved members for the earlier point, the current ones
  serve that point too. They do not show where a group was then, so Quoin SHALL
  close no path because of the tenant of a group. For each loss of access and each
  approved withdrawal that is unproven for this reason, the command SHALL write a
  diagnostic to stderr. It names the access and says to give
  `previous.approved_members`. The report lists the access in `unjudged_accesses` with the
  reason `loss_unproven`, so that a reader of the report alone sees it. The
  path in it has the reason `tenant_mismatch` at the current point.
- Without approved members for the earlier point, the earlier answer can also be
  `deny` only because a group on a path is of another tenant in the current ones. The
  report then shows no loss, although the access can have existed. The command SHALL
  write the same diagnostic for each such access. It says that the earlier access
  cannot be judged. The report lists the access in `unjudged_accesses` with the reason
  `previous_access_unjudged`. No other value of the report changes. The command SHALL give
  no diagnostic if the earlier access was closed in any case: by a revocation, an
  expiry, a later start, a denial or a disabled account. A denial also closes it if
  only groups of another tenant keep that denial from applying, and the path of the
  access goes through all of them: if they were of the evaluated tenant then, the
  denial applied.
- Without approved members for the earlier point, the current ones can also not cover
  that point. The earlier approved answer is then unknown, so no `missing_removal` and
  no `withdrawal_unproven` can be found. The command SHALL write the same diagnostic
  for each access that an approved path allows at the earlier point and that the
  current approval denies. It says that the withdrawal cannot be judged. The report lists the
  access in `unjudged_accesses` with the reason `withdrawal_unjudged`.

- When the capture time of a supplied export alone leaves it out of the previous point, Quoin
  SHALL name the export, its source and the reason `captured_after_known_at` in the findings of
  that point. It can correct the evidence that the previous point used. An export that is
  effective after the previous point is its normal later history and is not named there.

- When an evaluation of a point reaches one of the limits of the request, accesses
  can stay without a verdict. Quoin SHALL name the evaluation (`approved` or
  `configured`) and the limits in the finding `evaluation_stopped` of that point, and
  the command SHALL write a diagnostic to stderr that says to raise
  `evaluation.limits`. Without it an empty list of findings would read as "nothing
  wrong". The exit code stays 0, because the report is evidence of what was read.
- When a point has no fresh and complete export of an expected source, Quoin SHALL name
  the source and its coverage in the finding `source_not_covered` of that point, and the
  command SHALL write a diagnostic to stderr. The `coverage` of the source says so too,
  but an empty list of findings beside it read as "nothing wrong".
- When the approved declarations deny an access, the configured decision is `unknown`
  and a path gives the access or may give it, Quoin SHALL name the access in the finding
  `widening_unproven`. A path that stands in a partial or old export is no proof, because
  a denial can be missing there, and it is what a reviewer has to look at first.

## Outputs

`quoin entitlement-snapshots --request <file> --module <root>` and the Rust
API return a [`quoin.entitlement-drift/v1` report](../../rust/crates/quoin-core/schemas/entitlement-drift-v1.schema.json).
The report version stays v1 although PLAT-2551 added the finding kind
`export_not_used` with its `reason`, and PLAT-3552 the kind `evaluation_stopped`
with its `evaluation` and `limits`, the kind `source_not_covered` with its
`coverage`, and the kind `widening_unproven` with its `access`: the format is prerelease, and a reader takes
the current schema.
The caller supplies local exports and module roots. Dossier consumes the
report as evidence for PLAT-2371 release comparison and owns the
carry-forward decision. Access review can use the same output.

| Field | Meaning |
| --- | --- |
| `current`, `previous` | The configured and approved queries at the requested times. `previous` is null for a single-point query. The configured decision includes account-state adjustments. Candidate paths still describe the observed entitlement. |
| `sources` | Expected authorities at each point, effective coverage (`complete`, `partial`, `stale`, `unavailable`), and selected original exports. An unavailable source has a null snapshot. |
| `grant_origins`, `membership_origins` | Original source authority, export ID and row ID for the configured path edges. |
| `account_restrictions` | Qualified principals for which a fresh directory reports a disabled account. `disabled` means covered and uncontradicted. `uncertain` means incomplete or conflicting directory evidence. These restrictions only adjust allowances. |
| `findings` | Point-level discrepancies. `missing_removal` means approval withdrew while access remained allowed. `withdrawal_unproven` means the observed configuration cannot establish that the withdrawal took effect. `widening_unproven` means that a path to an access beyond approval stands in the observed configuration, and the evidence leaves open whether something denies it. `export_not_used` names a supplied export that a point does not use, with its source and a `reason`: `effective_after_as_of` or `captured_after_known_at`. The previous point names only the second. `evaluation_stopped` says that the approved or the configured evaluation reached the named `limits`, so that the findings do not cover every access. `source_not_covered` names a source whose evidence is `partial`, `stale` or `unavailable`. |
| `row_changes` | Selected export record changes. An omitted row is `removed` with a fresh complete later export and `removal_unproven` otherwise. A changed row carries its complete previous and current values. Row removal alone does not establish loss of effective access. |
| `access_changes` | Decision transitions by qualified principal, Security asset and verb. Each carries `before`, `after`, and a `change`. `removed` is a proven loss of a previous allowance. `removal_unproven` means a previous allowance cannot be shown to have ended. `added` is a covered deny-to-allow transition with a stable binding. `decision_changed` carries other unequal decisions. Unchanged decisions are absent from this list. |
| `binding_changes` | Previous and current qualified GovernedAsset/Security asset pairs for each changed link. Affected access changes carry a null `governed_asset` because there is no stable pair across both points. |
| `unjudged_accesses` | The accesses for which the request lacks `previous.approved_members`: each with its `access` and a `reason`. `loss_unproven` is a loss that stays unproven only for this reason. `previous_access_unjudged` is an access that the previous point may have allowed. `withdrawal_unjudged` is an access whose approved withdrawal cannot be judged. The array is empty for a single-point query. |

A reader can state that access did not change between two points only if `previous` is not
null, `access_changes`, `binding_changes` and `unjudged_accesses` are empty, and at both points
every source has `coverage` `complete`, the approved and the configured report have `status`
`complete` with no `gaps` and no `truncation`, their `absence` is `deny`, no decision is
`unknown`, and no finding is `export_not_used`, `evaluation_stopped` or `withdrawal_unproven`. A `removal_unproven`
row in `row_changes` also forbids it. The statement covers the tenant, query direction and seed
of `configured.request` and nothing outside them.

An unknown decision or an unproven withdrawal is insufficient evidence for
closure. Coverage and binding evidence apply to the requested tenant and scope.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-270-AC-1 | A directory and three application export kinds pass the v1 schema and importer. Unknown fields, wrong versions, invalid UTC ordering and row/source mismatches are rejected with no accepted export. | Test |
| FR-270-AC-2 | Reordered reingestion is idempotent and conflicting duplicates are rejected. Equal IDs and times in distinct tenant or source populations remain separate. For observations at the same effective time, selection uses the latest capture at or before the cutoff. | Test |
| FR-270-AC-3 | Configured membership and grant paths resolve through FR-268 to qualified Security assets. Distinct inventory identities remain distinct even when their local IDs collide. A known foreign-tenant group confers no access. An invalid asset pair is rejected and a changed valid pair yields binding drift. | Test |
| FR-270-AC-4 | The report identifies an overdue membership, an orphaned account, a newly widened permission and an approved withdrawal with surviving configured access. A grant-only change appears while the approved revision stays fixed. A covered disabled account's eligible grant yields deny with the candidate retained, and conflicting directory states yield unknown. | Test |
| FR-270-AC-5 | A partially observed, stale or absent export leaves a previous allowance's removal unproven. Omitting required directory authorities is rejected. Changed asset bindings and account restrictions cannot establish a withdrawal. Fresh complete evidence proves removal at the exact revocation boundary only after the last independent path stops. The original revoked row remains in the report. | Test |
| FR-270-AC-6 | A release consumer validates the offline CLI report against the report schema and distinguishes proven removal, unproven withdrawal, unknown configured decisions and changed bindings. The CLI includes source identifiers and path witnesses and returns no report for an invalid request. | Test |
| FR-270-AC-7 | An export that still allows an access is supplied, and the request does not name its source. The request is refused without a report, and the refusal names the export, its authority and its kind. The same holds for an export of a named authority with another kind. With the source named, the same exports give `missing_removal` and no removed access. A source that is named twice is refused. | Test |
| FR-270-AC-8 | An export of another tenant is refused, also when its authority and kind are one of the sources. The refusal names the export, its source and its tenant. | Test |
| FR-270-AC-9 | An export that is effective or captured after a point is not selected there and is no error. If the previous point selects a later observation of a source than the current point, an ended allowance and an omitted row are `removal_unproven`, and an approved withdrawal is `withdrawal_unproven`. | Test |
| FR-270-AC-10 | An approved group moves to another tenant between the points, and its grant is still active in the exports. The lost allowance is `removal_unproven`, and the approved withdrawal is `withdrawal_unproven`. The same holds if the grant to the group is new at the current point, if the group had no approved record before, and if another group on the path has no usable tenant. If the group is of the other tenant at both points, a revoked direct grant is `removed`. | Test |
| FR-270-AC-11 | A correction of the current export still allows an access and is captured after the knowledge cutoff. The finding `export_not_used` names the correction, its source and `captured_after_known_at`, and the access change stays `removed`. An export that is effective after the current point is named with `effective_after_as_of`. With a cutoff at the capture time of the correction, the report uses it, gives `missing_removal` and does not name it. | Test |
| FR-270-AC-12 | An allowance of the previous point ends, and the exports are fresh and complete. The loss is `removed` if an active denial applies beside a grant that still allows the access, also if the group of that grant moved to another tenant. It is `removed` if every grant expires at the current point, or if the only grant that is not revoked starts later. If the denial is revoked and the group of an active grant moved to another tenant, the loss is `removal_unproven` and the approved withdrawal is `withdrawal_unproven`. | Test |
| FR-270-AC-13 | One grant of an access ends between the points, and another is active through a group that is of another tenant in the current approved members. Without `previous.approved_members`, the loss is `removal_unproven`, the approved withdrawal is `withdrawal_unproven`, the exit code is 0, and stderr names the access and `previous.approved_members`. With earlier members in which the group is of the evaluated tenant, both stay unproven without this diagnostic. With earlier members in which it is of the other tenant, the loss is `removed`. If every grant of the access is revoked, the loss is `removed` without `previous.approved_members` too. | Test |
| FR-270-AC-14 | The only grant of an access is active at the earlier point, through a group that is of another tenant in the current approved members, and revoked at the current one. Without `previous.approved_members`, the report has no change of this access, and stderr names it and says that the earlier access cannot be judged and to give `previous.approved_members`. With earlier members in which the group is of the evaluated tenant, the change is `removed`, and there is no diagnostic. There is none either if the grant was already revoked at the earlier point, if it is a denial, if a denial applied, if a denial goes through the same group, or if the account was disabled. A denial through another such group, which is not on the path of the access, does not prevent the diagnostic. | Test |
| FR-270-AC-15 | An approved grant ends between the points, the exports still allow the access, and the request has no `previous.approved_members`. With approved members that are observed before the earlier point, the report has `missing_removal` and there is no diagnostic. With approved members that are observed after it, stderr names the access, says that the withdrawal cannot be judged and to give `previous.approved_members`, and the exit code is 0. The same holds if the exports end the access too. | Test |
| FR-270-AC-16 | The cases of AC-13, AC-14 and AC-15 without `previous.approved_members` list the access in `unjudged_accesses` of the report on stdout, with `loss_unproven`, `previous_access_unjudged` and `withdrawal_unjudged`. With earlier approved members, and for a single-point query, the array is empty. The published schema requires the member. | Test |
| FR-270-AC-17 | A correction of an observation of the previous point is captured after its knowledge cutoff. The findings of the previous point name it with `captured_after_known_at`. An export that is effective after the previous point is not named there. | Test |
| FR-270-AC-18 | (PLAT-3552) A request whose limits are too low for the exports gives a finding `evaluation_stopped` with the evaluation and each limit it reached, for each point, and stderr says the same and to raise `evaluation.limits`. The report passes its schema and the exit code is 0. With limits that suffice, no such finding and no such line is given. | Test |
| FR-270-AC-19 | (PLAT-3552) With an export of an application that states `partial`, one that is older than its `fresh_until`, or none of a listed source, the point has a finding `source_not_covered` with the source, the export if there is one, and `partial`, `stale` or `unavailable`, and stderr says that an access that is missing there is not judged. With a fresh and complete export of each source there is none. The exit code stays 0. | Test |
| FR-270-AC-20 | (PLAT-3552) Each `widened_permission` that a fresh and complete export shows is `widening_unproven` when the same export states `partial` or is older than its `fresh_until`, and stderr names the kind. With a fresh and complete export of each source there is no `widening_unproven`. | Test |

## Dependencies

- [Operational control evidence use case](../usecase/US-016-assess-operational-controls.md)
- [FR-268 effective access and delegated administration](./FR-268-effective-access.md)
- [FR-248](ix://agent-ix/dossier/FR-248) defines the customer workflow engine boundary.
