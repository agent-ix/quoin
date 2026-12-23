---
id: FR-268
title: "Explain effective access and its administrators"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quire-rs/FR-103"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-governance/FR-012"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-governance/FR-004"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-security/FR-044"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-security/FR-045"
    type: "depends_on"
---

# FR-268: Explain effective access and its administrators

## Description

When given named source snapshots and an access question at a specified time,
Quoin SHALL compute decisions from the applicable Governance and Security
declarations and return the located paths and decision inputs.

## Inputs

A request selects an exact tenant, a UTC point in time using the Quire path
format, a qualified seed address, and a direction. A caller asks which
resources a principal or group may access, which principals or groups may
access an asset, or which principals may perform an administrative action
on a named grant, group or policy. The query carries Quire's explicit depth,
path and work limits. Each grant, role, administrative or supporting traversal
applies these limits independently. A combined report may therefore contain
more paths than `max_paths`. The report echoes the per-traversal limits and
includes every bound that suppressed work in any traversal. The corpus
identifies the supplied snapshot revision
and declared coverage for each member. It uses the modules' composed
`regulated-assurance` version `1` path policy.

A caller may supply a boolean evaluation of a specific opaque condition for
an exact grant and condition text, applicable to this request's tenant and
instant. Quoin records that value as a supplied decision input. Without a
matching input, the condition is unsupported. Quoin does not interpret a
free-form condition as an expression.

## Behavior

### Operational access

Quoin SHALL follow the direct grant and role sequences defined in Governance
FR-012 with the same declarations in reverse for resource queries. A role
assignment is an allow candidate. Each Security permission verb identifies a
separate decision for the same subject and resource.

Before applying an operational path, Quoin SHALL check the decision-relevant
declaration constraints from Governance and Security on the parsed source
records. A grant needs one recipient and one conferred permission. A typed
permission needs one `acts_on` declaration, a valid verb, and no legacy resource
field. Count authored declarations even when a target cannot be resolved or did
not fit the search budget. A candidate with a malformed declaration is unknown
unless an independent applicable rule excludes it.

Quoin SHALL check the tenant of each group, grant, permission and asset in the
path against the requested tenant. A mismatched tenant excludes the candidate.
Missing or malformed required tenant data is unknown. Principals and roles
can be shared identities where their modules do not declare a tenant.

Quoin SHALL check the active dates on grants and role assignments. Dates in
Governance records compare as RFC 3339 instants. A validity interval includes
its start and excludes its end, and a revocation ends applicability at its
timestamp. Quoin SHALL report missing required validity on grants, direct
role assignments, delegations and source assignments as unknown. Malformed
interval fields, timestamps and revocations also yield unknown. Authored
timestamps follow Governance's UTC or offset format with at most six
fractional-second digits.

Quoin SHALL require a located scope relationship that names the reached asset.
If the declaration names only organizational scopes, the candidate is unknown
because these scopes do not establish asset coverage. If it names different
assets and no organizational scopes, the candidate is inapplicable. If a
grant names approval participants, Quoin SHALL use Governance FR-012's
verification rule and retain the authored order. Both authored references
must be authority-qualified and reach distinct qualified principals in the
same order. An unverifiable pair makes the candidate unknown. An approval pair identifies participants in a
declaration; independent evidence establishes any observed approval.

### Administrative authority

For administration queries Quoin SHALL follow the named administrative
target to a delegation and the delegation to its recipient. The requested
action must match the delegation's administrative action exactly. The
delegation must be active and name one source role assignment and at least
one organizational scope. A source assignment must be active at the query
instant. The delegation's tenant binds the administrative action. A grant
or group target must belong to that same tenant. A policy target has no
required tenant in the Governance vocabulary. A bare ownership path conveys
neither an operational permission nor a delegated action.

### Decision and coverage

Quoin SHALL retain each distinct candidate path and its disposition.
Applicable explicit deny takes precedence over competing paths. Otherwise,
an unresolved candidate or a source or traversal gap yields unknown. An
applicable allow yields allow when those inputs are complete; a complete
search with no applicable allow yields deny. Listed candidates retain their
individual dispositions even if a gap prevents a complete decision. The
report's absence decision applies to unlisted combinations within the
query's scope. It is unknown whenever the search is incomplete, including
when source coverage is partial, stale or unavailable.

### Approval findings

A grant can give access that nobody approved, or that its approver receives. The
declarations are valid, so the access decision stays as it is. Beside the report,
Quoin SHALL name each `allow` grant that a listed decision rests on or can rest
on, when

- it names no approval participants: `no_approver`
- its approver is the recipient, or a direct or nested member of a recipient
  group: `approved_by_beneficiary`, with the approver

A role assignment has no approval participants in the Governance vocabulary, so
it has no such finding.

### Sources that were not read in full

The coverage that a request states for a snapshot says what its producer
exported. Quoin SHALL lower it when Quoin itself did not read the snapshot in
full, so an unread record never counts as a record that does not exist.

**A record file that was not loaded.** The answer is incomplete, the member's
effective coverage is at most `partial`, and a `partial_source` gap names the
repository and, in `reference`, the file. This applies to:

- a file that cannot be read, or whose frontmatter is no YAML mapping
- a Markdown file without a complete frontmatter block that can be a damaged
  record: it is empty, it starts with a frontmatter fence or a part of one, or a
  line outside a code block starts with `id:`, `type:`, `object:` or
  `relationships:`
- a record with `relationships` that has no `id`, or whose `relationships` are
  no list
- a folder that cannot be listed, and a link to a folder or a Markdown file
  outside the snapshot root, because links are not followed
- a Markdown file with another extension than `.md`, such as `.markdown` or
  `.MD`, because only `.md` is read

Any other Markdown file without frontmatter, such as a README, is no record. It
is not a gap. Neither is a file that an ignore file excludes, nor a hidden one.

A snapshot folder that does not exist is refused. An empty one is a source
without records: its coverage stays as the request states it.

**A record that departs from its type.** The schemas of the loaded modules say
which keys and relations a record type has and which it needs. The answer is
incomplete, and an `invalid_declaration` gap names the repository and, in
`reference`, the file and the key, when a record that declares a relation of the
query:

- has a key, or a relation type, that its type does not declare, such as
  `conditions` for `condition`
- lacks a key that its type requires, such as the tenant of a grant
- lacks a relation that its type requires and that the query follows, such as
  the recipient of a grant

This holds for each such record that the query could have reached, because a
record with such a fault is not found where its author expects it. A key that a
module declares, or that its schema admits as an extension, is no fault. A wrong
value of a known key is no fault here: the rules above judge it. The record in
question is still evaluated, and an explicit deny in it still applies.

**A repository that the request does not name.** When a declaration that can
take part in the answer names a target in a repository that is not among the
members, Quoin SHALL treat that repository as an unavailable source for this
query. The answer is incomplete, with a `missing_member` gap that names the
repository and a `dangling_target` gap at the declaration.

A reference can take part when the query follows its relation and

- the query reaches the declaring record, or
- the declaring record would be reached through the unread target. A grant to a
  group in an unnamed repository is one: the principal in question can be a
  member of that group.

These references are no gap:

- a relation that the query does not follow, such as a group's owner
- a declaration that a tenant, a date, a revocation, a condition that the
  request states as false, or a scope of other assets rules out
- an extra scope of a grant or an assignment whose stated scope already covers
  the asset, and of a delegation that has a scope
- a target that can only be the queried record itself, such as a permission on
  another asset in a query for one asset
- a declaration that leads to no asset, such as a group without a grant

A tenant, a date or another rule of the second item also rules out a fault of its
declaration.

A source that no loaded record names cannot be noticed when it is left out. The
caller lists every source that belongs to the question.

The same loading and the same rule apply to every query over named snapshots:
this one, [FR-269](./FR-269-field-lineage.md), the approved records of
[FR-270](./FR-270-entitlement-snapshots.md) and those of
[FR-279](./FR-279-policy-questions-beside-configured-access.md).

## Outputs

The public evaluator and `quoin effective-access --request <file> --module <root>`
return the same typed `quoin.effective-access/v1` report. The CLI request
contains an `evaluation` and a list of named local `members` whose available
snapshots have explicit roots. Module roots are repeatable. Successful
queries write a JSON report to stdout, including unknown decisions. Invalid
requests or unavailable policy definitions return an error without a report.

The report identifies the tenant, instant, query, policy, effective member
coverage, and search limits. Each decision identifies the subject, target,
action, and candidate witnesses. Supporting scope, delegation-source and
approval paths preserve exact Quire occurrence locations. Each participating
record retains its qualified address, source revision, source file, and the
fields used in evaluation. Quire gaps and truncation retain their typed
details. The command adds the top-level member `approval_findings`, an array that is
empty when there is none. Every other member is as it was, so a reader that does
not know the new one can ignore it. The report distinguishes a computed declaration decision from any
producer-supplied evidence carried by a witness.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-268-AC-1 | Principal-first and resource-first queries agree on the subject, asset and separate read, configure and operate results. They retain the exact located Quire witness for each path. | Test |
| FR-268-AC-2 | Removing a nested membership or grant path leaves an independent valid grant effective. The same scoped verb is denied when an independent active deny applies. | Test |
| FR-268-AC-3 | A grant applies at its start and stops at its exact expiry or revocation. An expired or revoked delegation is inapplicable. A missing role or source assignment interval, or an out-of-format grant timestamp, yields unknown. | Test |
| FR-268-AC-4 | A cross-tenant candidate is inapplicable. A malformed tenant or unsupported condition yields unknown. A matching true or false condition input determines candidate applicability and appears in the report. | Test |
| FR-268-AC-5 | A partial identity export or truncated traversal yields an unknown absence decision and its gap or limit, while retaining known candidate witnesses. If each independent route exhaustively finds one path under a path limit of one, both paths are retained without truncation. | Test |
| FR-268-AC-6 | Explicit issue-grant, revoke-grant and maintain-membership delegations identify their recipients and retain their source assignments and scopes. Ownership alone does not grant either operational or administrative access. | Test |
| FR-268-AC-7 | The CLI loads a named local module corpus, returns the evaluator's JSON report, and emits no report for an invalid request. | Test |
| FR-268-AC-8 | Alternative, qualified scope and approval paths retain their original occurrences. An unqualified approval reference, identical resolved approval participants or an unproven scope leaves the path unknown. | Test |
| FR-268-AC-9 | Multiple recipients or conferred permissions on a grant, or multiple resource targets, a legacy resource field or a malformed verb on a typed permission, make the corresponding candidates unknown. | Test |
| FR-268-AC-10 | A request that leaves out the repository of a granted permission, of a role, of a recipient, of a group's member or of a permission's asset gives `absence` unknown, status partial, and a `missing_member` gap for the repository beside the located `dangling_target`. This holds in both query directions, and when the declaring record would only be reached through the target. | Test |
| FR-268-AC-11 | A reference to an unnamed repository leaves the answer complete when the query does not follow it, when its declaration is out of tenant, out of date, revoked, on a false condition or scoped to other assets, when the asset is in scope without it, or when it leads to no asset. | Test |
| FR-268-AC-12 | A record file cut off at any point before the end of its frontmatter, an empty one, and one that is unreadable or has no `id` give `absence` unknown and a `partial_source` gap that names the file. A grant that another record allows is then unknown and not allowed. A README without frontmatter changes nothing. | Test |
| FR-268-AC-13 | A folder that cannot be listed, a link that leads out of the snapshot root, and a Markdown file with another extension than `.md` are `partial_source` gaps that name the path. A link inside the root is none. | Test |
| FR-268-AC-14 | A grant with an undeclared key, without a recipient or without a tenant, and a group with an undeclared relation type, give `absence` unknown and an `invalid_declaration` gap that names the file and the key or relation. An `allow` of another record is then unknown. A declared optional key, a group without the owner that its type requires, and a fault of an expired grant give no gap. | Test |
| FR-268-AC-15 | An allowed grant without approval participants yields `no_approver`, and one whose approver is a direct or nested member of the recipient group yields `approved_by_beneficiary` with the approver. The decision stays `allow`. An expired grant and one approved by somebody else yield none. | Test |

## Dependencies

- [Operational control evidence use case](../usecase/US-016-assess-operational-controls.md)
- [Quire bounded paths](ix://agent-ix/quire-rs/FR-103)
- [Governed access declarations](ix://agent-ix/spec-objects-governance/FR-012)
- [Governance assignment and validity](ix://agent-ix/spec-objects-governance/FR-004)
- [Tenant resources](ix://agent-ix/spec-objects-security/FR-044) and [permissions](ix://agent-ix/spec-objects-security/FR-045)

> **CR note (PLAT-2558, 2026-12-22):** A repository left out of the request and a
> record file cut off inside its frontmatter both counted as fully read: the
> report said `absence: deny`, `status: complete` and no gaps, and a cut deny
> grant left `allow`. Quire leaves both to its caller. Its path query passes over
> a reference to a member outside the request (FR-103), and its loader reports a
> file without frontmatter without lowering the coverage. A record with a
> misspelled key or without a required one was evaluated as if it were whole. A
> grant that nobody approved, or that its approver receives, was not marked.
