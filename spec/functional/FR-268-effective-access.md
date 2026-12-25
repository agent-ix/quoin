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
Applicable explicit deny takes precedence over competing paths while the snapshots
cover the instant of the query. Otherwise,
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
  record: it is empty, it has a NUL byte, it starts with a frontmatter fence or a
  part of one, or a line outside a code block starts with `id:`, `type:`,
  `object:` or `relationships:`
- a `.md` file of prose without a frontmatter block that stands in a record folder
  and is not called `README.md`, because it can be a record that lost its block
- a record with `relationships`, in the frontmatter or in a body table, that has no
  `id`, and one whose `relationships` are no list
- a folder that cannot be listed, and a link to a folder outside the snapshot
  root, because links are not followed
- a link to a Markdown file that was not loaded, wherever it is, and a link to a
  folder inside the snapshot root that holds one. A mounted Kubernetes `ConfigMap`
  is such a case: each file is a link into a hidden folder. A link to a file that
  was loaded is harmless
- a Markdown file with another extension than `.md`, such as `.markdown` or `.MD`,
  because only `.md` is read

A file of the last two items counts only when it has frontmatter, can be a damaged
record by the rule above, or cannot be read.

The record folders of a member are its `spec` directory, each folder that holds a
loaded record, and the folders below these. A loaded record is a document whose
`object` or `type` names a type of a loaded module. The snapshot root counts only
for the files that stand in it. A snapshot root that is the `spec` directory, or
stands below the `spec` directory of its repository, is a record folder with all
below it.

Unless the rules above make it a possible damaged record, prose is no record and
no gap in a `README.md` with text, in a file outside the record folders, and in a
file of the last two items of the list, such as a `CHANGELOG.MD`. A file that an
ignore file excludes is no gap either, nor is a hidden one.

A snapshot folder that does not exist is refused. An empty one is a source
without records: its coverage stays as the request states it.

**A record that departs from its type.** The loaded modules say which keys and
relations a record type has and which it needs. The answer is incomplete, and an
`invalid_declaration` gap names the repository and, in `reference`, the file and
the key, when a record of a type that the query reads:

- has a key that its type does not declare, such as `conditions` for `condition`
- has an entry in `relationships` with another key than `type` and `target`, such
  as `typ`, or without a usable `target`
- has an entry with a target and no `type`. This form is a plain reference only
  where the `allowed_links` of the type have `references` and allow the target
  there. A role may refer to a role. A group with a plain entry for a principal is
  faulty, and so is a role with one for a permission
- has a relation that its own type does not declare: one that no loaded module
  declares, one that a path query follows, such as `confers_permission` on a role,
  or another one whose target is a loaded record that a path relation can lead to,
  such as `contains` on a group for a principal. A role with `satisfies` for a
  requirement has no fault, because the loaded module says that this relation is
  none of access. For a type without `allowed_links`, a relation that no path query
  follows is a fault only if no loaded module declares it
- has a relation that no path query follows, such as `references`, to a record that
  the `allowed_links` of the type do not allow there
- lacks a key that its type requires, such as the tenant of a grant
- lacks a relation that its type requires and that the query follows, such as
  the recipient of a grant. This includes a relation that the type asks for in one
  of two alternatives, such as the asset of a permission that has only a `resource`
- has a key twice, in the frontmatter or in an entry of `relationships`. The loader
  keeps the last value only, so the first `relationships` or a first
  `decision: deny` is lost. A key that stands twice deeper in a value, such as in
  `validity_interval`, is not looked for

A wrong value of a known key is no fault here: the rules above judge it. The
record in question is still evaluated, and an explicit deny in it still applies.

*Which keys are declared.* The published types accept further keys in the
frontmatter, but no reader receives them. An author who writes `conditions` or
`ticket` can expect an effect that the key does not have, so such a key is a
fault, also when the record is valid for the module. A project that needs a key
of its own declares it: a module that the project loads lists the key in
`traceability.carried_fields`, with the record types that have it. The key is
then known, and no query uses it.

*Which records count.* A fault counts where it can change the answer:

- the query reached the record, from the principal or from the asset, over the
  declarations that are readable
- the query looks for records that declare a relation, and the fault can be the
  reason why this one was not found: an entry or a relation that cannot be read,
  a required relation that is missing, or an undeclared key that is not shown to be
  harmless

An undeclared key is harmless only if all of this holds:

- its name is no relation of a loaded module
- its value has at no depth an `ix://` reference, the id of a loaded record, a text
  that is the title of one, or a key or text that is `target` or a relation of a
  loaded module. Ids and titles are compared without regard to case

So `conditions: none` on a record that the query does not reach is no gap. The key
`has_member: ['ix://example/identity/VENDOR']` on a group is one, and so are
`has_members: [VENDOR]` and `links: {has_member: [VENDOR]}`: the query cannot see
that the group has this member.

A record whose relations are all readable, and that no grant, assignment or
delegation leads to, does not count. In a query from a principal, a faulty role
or permission counts only when the principal reaches it, because the query finds
it by its id. In a query from an asset, a role whose `grants` entry is misspelled
always counts, because it can lead to a permission on that asset.

*A principal.* No path starts from a principal, so its type is not checked in full.
Its author can still have written there what belongs into a group or a grant, such as
`member_of: [DIAGNOSTICS]`. For a principal that the query asks about or reaches, an
undeclared key that is not harmless by the rule above, an entry of `relationships`
that cannot be read or has a relation that principals do not have, and a key that
stands twice are faults. Quoin does not read any other key of a principal, and no
key of an asset. `suspended: true` on a principal or `asset_type` on an asset does
not change the answer and gives no gap. Access is never derived from such a key. A
key that the type does not declare is listed in `not_applied`.

*A record without a known type.* No type says what such a record needs. When a
query looks for records by a relation, the answer is incomplete if the record has
that relation in readable form, as a `type_mismatch` gap. It is also incomplete if
the record names a relation of a path as a key of its own or in a body table, or
has an entry that cannot be read and that names no target or a record to which a
path relation can lead. An entry with a relation that no loaded module declares is
one, because the relation can be one of access. The gap names it and says that the
module which defines it must be loaded. When that is done, the gap is gone. When two records share an id, each fault that can hide a
relation of one of them counts in the same way.

*What is taken as written.* A relation that can be read is not questioned. A grant
to another principal than the author meant is taken as written. A relation whose
target has no record is named, and makes the answer incomplete where the query looks
over it, by the rules of "A relation to a record that is not there".

*Relations in a body table.* A grant, an assignment and a delegation can state
their relations in a `## Relationships` table in the body instead. That form is
valid, but the path declarations of these types cover the frontmatter only, so
this query does not read the table. The record is then a source that was read in
part: a `partial_source` gap names the file and says that its relations stand in
a body table. A table under that heading without a `Verb` column counts as well. A
row with the same verb and target as an entry in the frontmatter does not, as it
adds nothing. What the frontmatter lacks because of a table is no fault. To have
the record evaluated, state the relations in the frontmatter.

No other content of a body is read. A list below `## Relationships` or a section
`## Permissions` of a role gives no gap. The ids that a body names are listed by
the rules of "What is named and not applied".

**A relation to a record that is not there.** A relation of a path can name a record
that no available member holds, such as `granted_to: VENDRO` for `VENDOR`. A
removed principal leaves the same text, and nothing tells the two apart. Quire gives
a `dangling_target` gap for such a relation when a step of the query follows it from
a record that it has reached, and when a step looks over every declaration for the
records that relate to a known one. Quoin SHALL keep each of these gaps, whatever
the target looks like, so the answer is incomplete. This holds for a query from a
principal, for a query from an asset, for the role holders of FR-279 and for field
lineage.

Quire can resolve a reference that is not the full address of a record, such as
`ix://example/VENDOR` in the repository that holds `VENDOR`. The query applies such
a relation, so it is not a missing record.

A grant to a removed principal therefore leaves every answer incomplete whose search
looks over it, also an answer about another principal, and also when the dates of
the grant have ended. To make those answers complete again, remove the one
`has_member` line from a group, but remove a grant, an assignment or a delegation as a
whole: one of these that is in force and lacks a relation that its type requires is
still a gap.

**What is named and not applied.** The report SHALL list in `not_applied` what the
sources say and the answer does not use. Each entry has a `kind`, the repository
and, in `reference`, the file and the text in question. It never changes a decision
or the status.

- `unknown_target`: every relation of a path whose target lies in an available
  member and has no record
- `unread_key`: a key of a principal or an asset that its type does not declare,
  such as `suspended: true` on a principal, when the query reaches the record and
  the key gives no gap
- `unread_body`: the id of a loaded record in the body of a principal or of a
  record that declares access, outside code blocks and the table under
  `## Relationships`, when the query reaches that record or the named one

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

### The age of a snapshot

A snapshot shows its source at the time of the export. A membership can be removed,
or a deny lifted, one minute later. Quoin SHALL therefore answer from a snapshot
only for the time that its observation covers.

A member of the request can have an `observation` with two UTC times:

- `observed_at`: when the source was in the state that the records show
- `fresh_until`: the end of the time for which the producer lets the records count.
  This instant is no longer covered. It states the maximum age

The names and the rule are those of an entitlement export
([FR-270](./FR-270-entitlement-snapshots.md)) and of a deployed policy text
([FR-279](./FR-279-policy-questions-beside-configured-access.md)). Quoin has no
maximum age of its own: a nightly directory export and a yearly contract age at
different speeds, and only the producer knows which one it is.

- When the instant of the query lies before `observed_at`, or at or after
  `fresh_until`, every decision and the absence decision SHALL be unknown. The
  effective coverage of the member is `stale`, and a `stale_source` gap names the
  repository and, in `reference`, the revision, both times of the observation and
  the time in question. An earlier time is not covered either, because the snapshot
  does not show what was removed before it.
- When an available member has no `observation`, every decision and the absence
  decision SHALL be unknown, and a `missing_field` gap names the repository and
  says that the age of the revision was not checked.
- An explicit deny is unknown in both cases, and when the request itself states the
  coverage `stale`. It can have been lifted since. The candidate paths stay in the
  report with their dispositions.
- Quoin SHALL refuse an observation that does not end after it starts, or that
  lacks one of the two times.

The report lists the stated observations in `observations`, by repository, so a
reader of a complete answer sees the age on which it rests. Quoin takes both times
from the request and does not check them against the source. An unavailable member
has no records and needs no observation.

The same loading and the same two rules, for sources that were not read in full and
for the age of a snapshot, apply to every query over named snapshots:
this one, [FR-269](./FR-269-field-lineage.md), the approved records of
[FR-270](./FR-270-entitlement-snapshots.md) and those of
[FR-279](./FR-279-policy-questions-beside-configured-access.md). The configured
answer of FR-270 has the observation of each selected export: its `effective_at` and
its `fresh_until`. Where an approved record gives a group or an asset its tenant,
the configured answer also takes the observation, and a stated coverage `stale`, of
that approved member.

## Outputs

The public evaluator and `quoin effective-access --request <file> --module <root>`
return the same typed `quoin.effective-access/v1` report. The CLI request
contains an `evaluation` and a list of named local `members` whose available
snapshots have explicit roots and an `observation`. Module roots are repeatable. Successful
queries write a JSON report to stdout, including unknown decisions. Invalid
requests or unavailable policy definitions return an error without a report.

The report identifies the tenant, instant, query, policy, effective member
coverage, and search limits. Each decision identifies the subject, target,
action, and candidate witnesses. Supporting scope, delegation-source and
approval paths preserve exact Quire occurrence locations. Each participating
record retains its qualified address, source revision, source file, and the
fields used in evaluation. Quire gaps and truncation retain their typed
details. The top-level member `observations` holds the stated observation of each
repository, and `not_applied` lists what the sources say and the answer does not
use. The command adds the top-level member `approval_findings`, an array that is
empty when there is none. Every other member is as it was, so a reader that does
not know the new ones can ignore them. The report distinguishes a computed declaration decision from any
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
| FR-268-AC-12 | A record file cut off at any point before the end of its frontmatter, an empty one, and one that is unreadable, consists of NUL bytes or has relations and no `id` give `absence` unknown and a `partial_source` gap that names the file. A grant that another record allows is then unknown and not allowed. A README without frontmatter changes nothing. | Test |
| FR-268-AC-13 | A folder that cannot be listed, a link to a folder outside the snapshot root, and a Markdown record behind a link that was not loaded or with another extension than `.md` are `partial_source` gaps that name the path. This holds for a grant that is a link into a hidden folder of the snapshot, for an allow and for a deny. A link to a loaded record or folder is none, and neither is prose in a file with another extension or behind a link. | Test |
| FR-268-AC-14 | A key that the type does not declare, a misspelled key in an entry of `relationships`, a relation of another type, and a missing required key or relation give `absence` unknown and an `invalid_declaration` gap that names the file and the key or relation. This holds for a grant, a group, a role assignment, a role, a permission and a delegation. An `allow` of another record is then unknown. An entry without `type` is such a gap on a grant, on a group, on a role for a permission and on a permission for an asset. `contains` on a group for a principal is one too. `satisfies` on a role for a requirement, a key that a loaded module declares, a plain reference of a role to a role, a group without the owner that its type requires, and a fault of an expired grant give no gap. | Test |
| FR-268-AC-15 | An allowed grant without approval participants yields `no_approver`, and one whose approver is a direct or nested member of the recipient group yields `approved_by_beneficiary` with the approver. The decision stays `allow`. An expired grant and one approved by somebody else yield none. | Test |
| FR-268-AC-16 | A grant whose relations stand in a body table gives `absence` unknown and a `partial_source` gap that names the file and the table, and no `invalid_declaration` gap for the relations that its frontmatter lacks. A table that repeats the frontmatter gives no gap, and one with a further row gives one. | Test |
| FR-268-AC-17 | An undeclared key of a role, a permission or a grant that the query does not reach gives no gap, and the same key gives one when the query reaches the record. A misspelled relation entry of such a role gives no gap in a query from a principal, and one in a query from an asset. So does a permission that names no asset. A group that has its member only in a key of its own, such as `has_member`, `has_members` or `links`, gives a gap in a query from that member, also when the id is in another case or the title stands for it. A role that has its permission in the key `grants` gives one in a query from the asset. | Test |
| FR-268-AC-18 | In the published wind farm example, the open window gives the vendor one allowed action and a complete answer. Leaving out the facility repository, cutting the grant, misspelling a key or a relation of it or of the group, removing its recipient or its permission, and renaming its file to `.markdown` each give an incomplete answer without an allowed action. | Test |
| FR-268-AC-19 | A group whose type no loaded module declares gives `absence` unknown in a query from its member, also when its member entry is misspelled. Two groups that share an id and have a misspelled member entry each give an `invalid_declaration` gap that names the file. A record of an unknown type whose relation leads to no loaded record gives none. One with an unknown relation to an asset gives a gap that names the relation and the missing module, and no gap when the module is loaded. | Test |
| FR-268-AC-20 | A group with two `relationships` blocks, a grant with `decision: deny` and then `decision: allow`, and an entry with two `type` keys each give `absence` unknown and an `invalid_declaration` gap that says which key stands more than once. The same text in a block value, a comment or the body gives none. | Test |
| FR-268-AC-21 | `member_of: [DUTY]` on the queried principal, as a key and as a relation, gives `absence` unknown and an `invalid_declaration` gap. The same on a principal that the query does not come to gives none, and neither does `suspended: true` on the queried one. | Test |
| FR-268-AC-22 | At `observed_at` and one second before `fresh_until` an answer is complete, and the report lists the observation. One second before `observed_at`, at `fresh_until` and later, an allow, an explicit deny and `absence` are unknown, the candidates stay listed, the member is `stale` and the status is partial. A `stale_source` gap names the repository, the revision, both times of the observation and the time in question. | Test |
| FR-268-AC-23 | A member without an observation makes every decision and `absence` unknown and the status partial, with a `missing_field` gap that names the repository and says that the age was not checked. A second member with an observation has no such gap, and neither has an unavailable member. | Test |
| FR-268-AC-24 | An observation that ends at or before its start, and one that lacks a time, are refused without a report. | Test |
| FR-268-AC-25 | In the published wind farm example, the records of the open window, asked for 10:45 or 11:05, allow nothing and exclude nothing. The gap names the snapshot `ACCESS-T7-OPEN`, both times of its observation and the time asked. | Test |
| FR-268-AC-26 | Approved records without an observation, or with one that does not cover the point, give unknown approved decisions in `quoin entitlement-snapshots` and `quoin policy-analysis access`, and the row of a policy question has `decision_unknown`. The configured answer takes the observation of each export. Where an approved record gives a group or an asset its tenant, an approved member without an observation, with one that does not cover the point, or with a stated coverage `stale`, makes the configured decisions and `absence` unknown too, with a gap that names the member. | Test |
| FR-268-AC-27 | A grant to `VENDRO` gives the query from `VENDOR` status partial, `absence` unknown and a `dangling_target` gap with the target, and `not_applied` names the file, the relation and the target. So does a grant to a misspelled id of a group of which the queried principal is a member. | Test |
| FR-268-AC-28 | In a query from a principal, a grant to a removed principal, ended or not, a grant to `P-71` or `P-1` in a query from `P-17`, and a grant to the asked id in another form, such as `[[VENDOR]]` or `ix://example/VENDOR`, in a repository that does not hold the record, give status partial and a `dangling_target` gap, and `not_applied` names each target. | Test |
| FR-268-AC-29 | `suspended: true` on the queried principal, an undeclared key of the queried asset and the id of a record in a list in a body are listed in `not_applied`, and the answer stays complete. A reference that Quire resolves to a record is not listed. | Test |
| FR-268-AC-30 | A query from an asset that comes to a grant with a missing permission, or to an assignment with a missing role, is partial, with a `dangling_target` gap, and `not_applied` names the relation. | Test |
| FR-268-AC-31 | A record file that keeps only prose without frontmatter, an empty one and one of white space, in the `spec` directory of a member, also when that directory is the snapshot root, give `absence` unknown and a `partial_source` gap that names the file. Prose outside the record folders changes nothing (quire-rs FR-103-AC-13). | Test |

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
> a reference to a member outside the request, and its loader reports a file
> without frontmatter without lowering the coverage. A record with a
> misspelled key or without a required one was evaluated as if it were whole. A
> grant that nobody approved, or that its approver receives, was not marked.

> **CR note (PLAT-2968, 2026-12-22):** The request had no place to state when a
> snapshot was observed, and the report did not say so. The records of a window that
> had ended at 09:00 gave `absence: deny`, `status: complete` for 11:05.
