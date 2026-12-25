---
id: FR-279
title: "Report policy questions beside configured access"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-016"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-268"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-270"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-275"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-276"
    type: "depends_on"
---

# FR-279: Report policy questions beside configured access

## Description

When supplied with a generated question set, its recorded answers, dated
entitlement exports and approved declarations, Quoin SHALL report for each
question what the policy text permits, what the configured grants permit, and
what changed between two points in time.

The report joins results that already exist. It SHALL NOT run Cedar, read
policy text, derive a digest or judge a recorded verdict again. The policy and
the configured grants stay two separate statements: no field combines them, and
neither one confirms or hides the other.

## Inputs

`quoin policy-analysis access --request <file> --module <root>` reads one JSON
request. Relative paths use the request directory, and every input stays within
that directory. Unknown fields are refused.

| Field | Meaning |
| --- | --- |
| `scope`, `as_of`, `known_at`, `limits`, `conditions`, `sources`, `exports`, `approved_members` | The current point, with the meaning they have in [FR-270](./FR-270-entitlement-snapshots.md). `conditions` is optional. |
| `policy_record` | The qualified address of the authorization-policy record. Its repository is an approved member with a local root. This repository also holds the roles and assets that the questions name. |
| `watched` | The regulated categories that the question set was generated for. |
| `question_set` | The directory that `quoin policy-analysis generate` wrote ([FR-275](./FR-275-generate-never-permits-questions-from-authored-policy-mappings.md)). |
| `evidence` | The repository directory whose store holds the recorded runs ([FR-276](./FR-276-record-policy-analysis-results-as-evidence.md)). |
| `analysis` | The suite and timestamp of the recorded answers to this set. |
| `comparison` | Optional. The suite and timestamp of a recorded change-impact analysis. |
| `deployed` | Optional. The policy text that the service used at the current point: a file, its source, `observed_at` and `fresh_until`. |
| `previous` | Optional. An earlier point, as in FR-270. |
| `previously_deployed` | Optional, and only with `previous`. The policy text at the earlier point, in the form of `deployed`. |

Nothing that Quoin reads binds a result to a policy text. That the named run
read the text in the question-set directory is a statement by the caller, and
the report SHALL say so.

## Behavior

Missing or doubtful input SHALL never make a row look better. It is refused, or
it adds a gap to each row it affects.

### Questions

- Quoin SHALL write one row for each `never_permits` question of the set. A row
  names the role and the asset by qualified address, and the verb.
- Quoin SHALL generate the FR-275 question set again from the current records
  and the watched categories. If `question-set.json` or a file below `policies/`
  differs in any byte, or is missing or extra, each row has the gap
  `questions_differ_from_records`. Without this gap, a question exists only
  where no record grants the role this access. `holds` then means that the
  analysed text adds nothing to the design there.
- Records from which FR-275 refuses to generate are refused here with the same
  error.
- A role or asset without exactly one record in the approved members is the gap
  `unresolved_record`. So is a role id that names a record of another type. FR-268
  refuses an asset id that does.

### Recorded answers

- Quoin SHALL read each named run with the FR-276 reader. A missing or damaged
  run is refused. A row shows the suite and timestamp of its answer, the
  recorded verdict and the recorded counterexample.
- A later policy analysis in the suite of a named run, a damaged one included,
  is the gap `later_analysis_recorded` on each row.
- A question without a result is `no_result`. A result whose kind, environment,
  input names or traces are not those of the question is
  `set_and_result_differ`. If the run answers a question that the set does not
  have, each row has this gap.
- A verdict other than `holds` and `does_not_hold` is `no_verdict`. The verdict
  stays visible.
- A set without a `never_permits` question gives no rows. The report then has
  the gap `no_questions`.

### Comparison

- A change-impact result belongs to this policy only if its
  `source_policy_path` and `source_schema_path` equal those of the question
  set. Quoin SHALL list each such result of an asked environment once, with its
  revisions as the caller wrote them. A row refers to the results of its
  environment.
- A row has the gap `no_comparison` if there is no such result, or if the run
  did not establish how the permitted requests changed. The value `unchanged` is
  an established result and gives no gap.
- One environment covers all roles, so a change that another role causes is in
  the same result. The fixed limit `comparison_covers_every_role` says so.
- A result that no row shows is listed in `unmatched` with its verdict and the
  reason.

### Policy text

- The analysed input is the staged application policy of the question set. Quoin
  SHALL compare the deployed text of each point with it byte for byte. The value
  is `text_equals_analysed_input` or `text_differs_from_analysed_input`.
- For the current point, no deployed text is the gap
  `deployed_policy_not_supplied`, a different text is `deployed_policy_differs`,
  and a text whose `fresh_until` is not later than the point is
  `deployed_policy_stale`. The verdict does not change.
- An observation later than its point, or a `fresh_until` that is not later than
  the observation, is refused. So is a current text that was observed before the
  text of the earlier point.
- `text_change` compares the deployed texts of the two points: `same`,
  `different` or `unknown`. It is `unknown` if a text is missing or stale. With
  an earlier point, this is the gap `text_change_unknown`. Without an earlier
  point, the gap is `no_previous_point`.

### Configured access

- For each asset that a question names, Quoin SHALL evaluate FR-270 once and
  include its report unchanged.
- An export that FR-270 refuses, because of its tenant or its source, is refused
  here with the same error, also when the set has no `never_permits` question.
- When a loss of access in one of these reports is unproven because the request has no
  `previous.approved_members`, the command SHALL write the FR-270 diagnostic to stderr.
  It SHALL also write it for an access whose earlier answer is `deny` only because the
  current approved members call a group on its path foreign. The earlier access through
  this group cannot be judged. The values of the report stay as they are.
- The holders of a role are the subjects of its approved role assignments that
  FR-268 does not exclude by date. A group is replaced by its members in the
  selected directory exports, nested groups included. An assignment counts for
  its role whatever asset scope it names, because the policy text does not see
  that scope. The fixed limit `assignment_scope_not_applied` says so.
- The FR-268 tenant rule applies to each group that has an approved record, a
  nested one included. The members of a group of another tenant do not hold the
  role through it. A group without a verifiable tenant gives the gap
  `role_holders_incomplete`.
- A member that is not a known group is a person only if it is an approved
  principal or an account in a selected directory export. Any other member is not
  listed and gives the gap `role_holders_incomplete`, because it can be a group
  whose rows are missing.
- Quoin SHALL list each person who holds the role at one of the two points. For
  each point it shows whether the person holds the role, the approved decision
  and the configured decision. A decision that the FR-268 report does not list
  has the `absence` value of that report.
- If an expected directory is not `complete`, an assignment is unknown, or the
  search is not complete at one of the points, the gap is
  `role_holders_incomplete`. No holder is `no_role_holder`, and only when
  nothing is incomplete. It concerns the current point.
- A shown decision that is `unknown` is the gap `decision_unknown`.
- If no selected grant names the asset at the current point, the configured
  decision rests only on absence. This is the gap `asset_not_in_exports`.

## Outputs

The command and the Rust API return a
[`quoin.policy-access/v1` report](../../rust/crates/quoin-core/schemas/policy-access-v1.schema.json).
The schema is closed. An invalid request returns an error and no report.

| Field | Meaning |
| --- | --- |
| `policy` | The policy record, the analysed input and its basis, the named runs, the deployed text of each point, `text_change`, and the gaps that concern the whole report. Each of these gaps is also on every row. |
| `rows` | The question, its recorded answer or null, the ids of its comparisons, the role holders and the gaps. |
| `comparisons` | The change-impact results of this policy. |
| `access` | The FR-270 report of each asset, by qualified address. |
| `unmatched` | Results that no row shows, each with a reason: `question_not_in_set`, `other_question_kind`, `other_source_paths` or `environment_not_asked`. |
| `limits` | What the report never establishes. The list is the same in every report. |

| Limit | Meaning |
| --- | --- |
| `resource_type_level` | A question is about a resource type. |
| `no_field_level_statement` | Nothing is said about a field of a resource. |
| `granted_access_not_analysed` | No question asks whether the policy permits what the design grants. |
| `other_policy_files_not_analysed` | The service can load other policy files. One of them can permit what this text does not. |
| `deployed_schema_not_compared` | The verdict depends on the analysed Cedar schema. The deployed schema is not an input. |
| `cedar_role_membership_not_observed` | The role membership that the service gives to Cedar is not an input. |
| `comparison_revisions_not_bound` | The revisions of a comparison are the text that its caller wrote. |
| `comparison_covers_every_role` | A comparison covers all roles of its environment. |
| `assignment_scope_not_applied` | A holder can have the role by an assignment for another asset. The approved decision does apply that scope. |

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-279-AC-1 | A supplier's role may read a turbine's vibration and nothing else, in the records, the policy text and the exports. The row for `dispatch` names the role and asset by qualified address and shows `holds`, an approved `deny` and a configured `deny`. It has no gap. The FR-270 report beside it allows the supplier `read_vibration`. | Test |
| FR-279-AC-2 | The policy text also permits `dispatch` to that role. The row shows `does_not_hold` with Cedar's counterexample, and its comparison shows `widened` with a counterexample. The configured decision stays `deny`. | Test |
| FR-279-AC-3 | A second person joins the supplier's group in the directory, and an export adds a direct `dispatch` grant. The row shows the new holder and a configured `allow` that was `deny` before. The verdict stays `holds` and `text_change` is `same`. | Test |
| FR-279-AC-4 | No deployed text, a text that differs in one byte, and a stale text each add their gap to every row, and the verdict stays as recorded. An observation later than the point is refused, and so is a current text that was observed before the earlier one. | Test |
| FR-279-AC-5 | After a record change that adds a role, a grant or another Cedar name for a role, and after a change of a generated policy file, every row has `questions_differ_from_records`. | Test |
| FR-279-AC-6 | The row shows the suite and timestamp of the run that the request names. A later run in this suite, readable or damaged, is a gap on every row. A missing or damaged named run is refused. | Test |
| FR-279-AC-7 | A question without a result, a result for another environment, an additional result, and each verdict other than `holds` and `does_not_hold` add their gap. A set without questions gives the gap `no_questions` and no row. | Test |
| FR-279-AC-8 | A comparison with another policy path or schema path is in `unmatched`, not on a row, and the row has `no_comparison`. A comparison of this policy is listed once for its environment, also when two roles have a question about it, and both rows refer to it. | Test |
| FR-279-AC-9 | A partial or stale directory and an assignment without a valid interval each give `role_holders_incomplete`, also when no holder is found. A holder without a listed decision has the `absence` value, which is `unknown` for an incomplete search. An expired assignment gives no holder. A person in a nested group holds the role. A nested group of another tenant gives no holder, one without a tenant gives `role_holders_incomplete`, and so does a member without rows that is neither an approved principal nor an account. | Test |
| FR-279-AC-10 | Every report validates against the published schema and has all limits. An unknown request field, an input outside the request directory, an export that is not of one of the `sources` and an unknown policy record are refused without a report. | Test |
| FR-279-AC-11 | An export of another tenant, and an export that is not of one of the `sources`, are refused with the FR-270 error, also when the question set has no question. | Test |
| FR-279-AC-12 | The direct grant of a person ends, and another grant is active through a group that is of another tenant in the current approved members. Without `previous.approved_members`, the change in the FR-270 report is `removal_unproven`, and stderr names the access and says to give these members. | Test |
| FR-279-AC-13 | The only grant of a person goes through a group that is of another tenant in the current approved members, and is revoked between the points. Without `previous.approved_members`, the FR-270 report has no change, and stderr names the access and says to give these members. If the grant was revoked before the earlier point, stderr does not name the access. | Test |
| FR-279-AC-14 | A role assignment that keeps only prose without frontmatter, or is empty or white space, gives `role_holders_incomplete` and not `no_role_holder`. The FR-270 report beside the rows is partial and has a `partial_source` gap that names the file. Prose outside the record folders adds no gap. | Test |

## Dependencies

- [Operational control evidence use case](../usecase/US-016-assess-operational-controls.md)
- [FR-268](./FR-268-effective-access.md) decides approved and configured access.
- [FR-270](./FR-270-entitlement-snapshots.md) compares the dated exports.
- [FR-275](./FR-275-generate-never-permits-questions-from-authored-policy-mappings.md) defines the questions.
- [FR-276](./FR-276-record-policy-analysis-results-as-evidence.md) records the answers.
