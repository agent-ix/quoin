---
id: FR-169
title: "quoin risk-summary: a read-only report of the hazard-to-decision chain, one row per hazard and situation"
type: FR
relationships:
  - target: "ix://agent-ix/spec-objects-safety/StR-001"
    type: "traces_to"
  - target: "ix://agent-ix/spec-objects-safety/FR-305"
    type: "implements"
  - target: "ix://agent-ix/spec-objects-safety/FR-104"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-102"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-202"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-203"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-204"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-205"
    type: "depends_on"
  - target: "ix://agent-ix/spec-objects-safety/FR-103"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-145"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-146"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-170"
    type: "references"
  - target: "ix://agent-ix/spec-objects-safety/FR-107"
    type: "depends_on"
---

# FR-169: quoin risk-summary: a read-only report of the hazard-to-decision chain, one row per hazard and situation

## Description

Tracked by Linear PLAT-1576. `quoin risk-summary <scope>` is the command that
[FR-305](ix://agent-ix/spec-objects-safety/FR-305) defines in the safety module. It reads the risk records below
`<scope>` and prints the whole chain for each hazard: the hazardous situation, the harms, the pre-control and
post-control estimates, the controls with their implementing requirements and verifications, and the residual-risk
decisions. It is a view of what people wrote, as `quoin risk advise` ([FR-145](./FR-145-risk-advise-command.md))
and the SOUP report of [FR-144](./FR-144-soup-report.md) are: it persists nothing, adds no record type and changes
no record.

### What this command adds to the two existing risk reports

`quoin risk advise` is organised per estimate and per undecided record (FR-145). `quoin risk discrepancies`
([FR-154](./FR-154-risk-discrepancies-command.md)) lists only places where a decision disagrees with the policy.
Neither shows a hazard with its situation, harms and controls in one place, and neither lists a hazard or a
situation that has no link. This command is the chain view, and it carries exactly what those two cannot:

- one row for every hazard and situation pairing, including a hazard with no situation and a situation with no hazard;
- the harms of each situation;
- the controls the post-control estimates assume, with the ids of the requirements that implement them and of the verifications that verify them;
- the residual-risk decision, its decider and its rationale as recorded;
- the authored title and text of each hazard, situation and harm, as recorded;
- every `benefit_risk` record and every `overall_residual_risk_evaluation` record with its decision, decider, rationale and the records it references, as recorded;
- the completeness findings of the chain, placed against the row they name ([FR-170](./FR-170-risk-summary-row-findings.md)).

It does not repeat what those reports carry. The policy cell, the cell's `outside_acceptable` flag and the reason a
region is missing stay in `quoin risk advise` ([FR-146](./FR-146-risk-advise-policy-cells.md)); the queue of
undecided decisions stays in `quoin risk advise` ([FR-148](./FR-148-risk-advise-decision-queue.md)). This report
shows only the region name, resolved by the rules of FR-146, so that where both reports show a value they show the
same value.

### Region lookup is shared, not repeated

The `policy_region` of an estimate entry is the region name that the FR-146 policy-source rules and the
[FR-102](ix://agent-ix/spec-objects-safety/FR-102) lookup give for that estimate. The command SHALL use the same
implementation as `quoin risk advise`. This requirement states no second lookup rule.

## Behavior

### Surface and reading

- When a user runs `quoin risk-summary <scope> [--format markdown|json] [--module DIR]...`, the command SHALL print the report described below.
- The command SHALL render `markdown` when `--format` is not given.
- The command SHALL read the records below `<scope>` and check them against the safety module exactly as FR-145 does: the quire engine's reader, the `body_extraction` of each type's declaring module, taken from each `--module` root or, with none given, from the installed modules.
- The command SHALL read these record kinds: `hazard`, `harm`, `hazardous_situation`, `risk_estimate`, `control`, `residual_risk`, `benefit_risk`, `overall_residual_risk_evaluation`, the `acceptability_policy` documents they reference, and every document of any type that has a `satisfies` or `verifies` edge to a control, because a retained-evidence record owned by another repository verifies a control as a test does ([FR-302](ix://agent-ix/spec-objects-safety/FR-302)).
- The command SHALL take the edges of a record from the frontmatter `relationships` only; a link in a table cell or elsewhere in the body is no edge.
- A `risk_estimate` that has no `estimates` edge to a hazardous situation belongs to no row. The command SHALL show that estimate, and the residual risks that reference only such estimates, in no row, and `quoin risk advise` lists them ([FR-147](./FR-147-risk-advise-evidence-gaps.md), `estimate-without-situation`; [FR-148](./FR-148-risk-advise-decision-queue.md)).
- The command SHALL skip a `risk_estimate` whose `phase` is not `pre_control` or `post_control`, or that breaks the contract of its type, as FR-145 does, and SHALL be silent about it.

### Exit codes and diagnostics

- The command SHALL exit zero whenever it renders, whatever the rows contain.
- If `<scope>` does not exist or is unreadable, a module does not load, a type it must check is declared by no loaded module, or a `residual_risk`, `benefit_risk`, `overall_residual_risk_evaluation` or `acceptability_policy` breaks the contract of its type, then the command SHALL exit 2, name the path or the record and the reason, and print no report. Each failure SHALL use the diagnostic code that `quoin risk advise` uses for the same failure, and the "type declared by no loaded module" message SHALL name `--module DIR`.
- If the reader cannot load a file below `<scope>`, then the command SHALL name the file and the reason on stderr and still render, and the file is absent from the report.
- If `--format` has any value but `markdown` or `json`, then the command SHALL exit 2 as a usage error and print no report.
- If `<scope>` contains no hazard and no hazardous situation, then the command SHALL print the attribution and an empty `rows` list, and exit zero; its `benefit_risks` and `overall_evaluations` lists hold the records of those kinds in scope, and are empty when there are none.

### Output contract

- `--format json` SHALL write one JSON object with exactly the keys `attribution` (a string), `rows` (an array), `benefit_risks` (an array) and `overall_evaluations` (an array).
- `--format markdown` SHALL write the attribution statement, then one table whose columns are the row keys below, in the order of the table, then one table whose columns are the `benefit_risks` entry keys below, then one table whose columns are the `overall_evaluations` entry keys below, then nothing else. Each table holds its header row and one line per entry, and only its header row when the list is empty.
- In a Markdown cell, a list of ids SHALL render as its elements joined by `, `, an empty list as `[]`, and an absent value as `null`.
- In a Markdown cell, a list of entries SHALL render as its entries joined by `<br>`, and one entry SHALL render as its `key=value` pairs in key-table order joined by `; `, with a list value rendered as above.
- In a Markdown cell, an estimate entry with a region SHALL render its last pair as "the policy marks this cell as <region>" in place of `policy_region=<region>`, and one without a region SHALL render `policy_region=null`.
- In a Markdown cell, the command SHALL write each `|` of a value copied from a record as `\|`, so that a row has exactly one cell for each column.
- In a Markdown cell, the command SHALL write each line break of a value copied from a record, including the multi-line `## Condition` and `## Description` section texts, as `<br>`, so that a row stays on one line; JSON keeps the line breaks as written.
- The `attribution` string SHALL state that regions come from the project's policy and that decisions come from the named person.
- The command SHALL write one row for each pairing of a hazard and a hazardous situation that `arises_from` it ([FR-202](ix://agent-ix/spec-objects-safety/FR-202)). A hazard with no such situation has one row with `situation: null`. A situation with no `arises_from` edge to a hazard has one row with `hazard: null`. A situation that arises from two hazards appears in two rows with the same situation content.
- Every row SHALL have exactly the keys below, each present, `null` or `[]` when empty.

| Key | Content |
|---|---|
| `hazard` | the hazard id, or `null` |
| `hazard_title` | the hazard's frontmatter `title`, or `null` |
| `hazard_text` | the hazard's `## Condition` section text as written, or `null` |
| `situation` | the situation id, or `null` |
| `situation_title` | the situation's frontmatter `title`, or `null` |
| `situation_text` | the situation's `## Description` section text as written, or `null` |
| `harms` | ids of the harms that `arises_from` the situation, ascending |
| `harm_texts` | harm-text entries for those harms |
| `pre_control` | estimate entries for the `pre_control` estimates that `estimates` the situation |
| `controls` | control entries for each control that a `post_control` estimate of the situation `assumes` |
| `post_control` | estimate entries for the `post_control` estimates that `estimates` the situation |
| `residual_risks` | residual-risk entries for each `residual_risk` whose `estimate` edge names a `post_control` estimate of the situation |
| `findings` | finding objects of [FR-170](./FR-170-risk-summary-row-findings.md) that name this row |

- Every estimate entry SHALL have exactly the keys `estimate`, `severity`, `probability` and `policy_region`. `severity` and `probability` are as entered, including the markers `unknown`, `not_assessed` and `not_applicable`. `policy_region` is the policy's own region name for those levels, or `null` where the FR-146 rules yield no region; it is a key of the entry and not of the row.
- Every control entry SHALL have exactly the keys `control`, `requirements`, `retired_requirements` and `verifications`. `requirements` SHALL hold the ids of all `FR` and `NFR` documents with a `satisfies` edge to the control. `retired_requirements` SHALL hold the subset whose linked document has `status: retired` in its frontmatter, using an exact lowercase value match; it SHALL NOT be inferred from body text or a matrix `static_status`. A missing status or any status value other than exactly `retired` SHALL not place an id in this subset. Each list SHALL be ascending, and `[]` when empty. The complete `requirements` list SHALL retain every id in `retired_requirements`. This field reports status only and SHALL NOT imply discharge, satisfaction, acceptance, or a change to verification or decision state. `verifications` SHALL hold the ids of the documents of any type with a `verifies` edge to the control.
- Every harm-text entry SHALL have exactly the keys `harm`, `title` and `text`: the harm id, its frontmatter `title` and its `## Description` section text as written, each `null` when the record has none, ascending by `harm`.
- Every residual-risk entry SHALL have exactly the keys `residual_risk`, `decision`, `decided_by` and `rationale`. `decision` SHALL be `undecided`, `accepted` or `not_accepted` as the record wrote it. `decided_by` SHALL be as the record wrote it, `null` where the record has none. `rationale` SHALL be the `Rationale` cell of the record's `Determination` table as written, `null` where it is empty.
- Every `benefit_risks` entry SHALL have exactly the keys `benefit_risk`, `benefit`, `decision`, `decided_by`, `rationale` and `residual_risks`: the record id, its `Benefit` cell, its decision word, its `Decided by` cell and its `Rationale` cell as written (each `null` where empty), and the ids of the `residual_risk` documents it `references`, ascending. The list SHALL hold every `benefit_risk` in scope, ascending by `benefit_risk`.
- Every `overall_evaluations` entry SHALL have exactly the keys `evaluation`, `product`, `decision`, `decided_by`, `rationale` and `references`: the record id, its `Product` cell, its decision word, its `Decided by` cell and its `Rationale` cell as written (each `null` where empty), and the ids of the `residual_risk` and `benefit_risk` documents it `references`, ascending. The list SHALL hold every `overall_residual_risk_evaluation` in scope, ascending by `evaluation`.
- When two or more estimates of a phase exist for one situation, the command SHALL list all of them and SHALL mark none as in force (the choice among them belongs to the people who authored them, [FR-203](ix://agent-ix/spec-objects-safety/FR-203)).
- A control assumed by several post-control estimates of one situation SHALL appear once in that row.

### Two policy sources

- The command SHALL take `policy_region` from the estimate's single policy by the FR-146 rules, and SHALL take the region behind each residual-risk finding from that residual risk's own `policy` reference, as [FR-155](./FR-155-risk-discrepancy-findings.md) does. The two agree whenever the estimate has exactly one policy. Where two residual risks on one estimate name different policies, `policy_region` is `null` (FR-146 `policy-ambiguous`) while each residual risk's finding rests on its own policy's region; the row SHALL state neither as the other.

### Ordering

- The command SHALL order rows by hazard id, then situation id, with `null` after every id in each position: the rows of a hazard with no situation follow that hazard's rows, and the rows with `hazard: null` come last, ordered by situation id.
- The command SHALL order the entries of every list by the entry's id, ascending in byte order, and the `findings` as FR-170 states.

### No verdict, no score, no stored value

These rules bind this command itself. NFR-031 binds `quoin risk advise` only and is not widened.

- The command SHALL NOT write any file or any record, and SHALL store no score, region, finding or verdict.
- The command SHALL emit no key named or typed as a score, weight, total, rank, verdict, recommendation, proposal, priority or count of risk.
- The command SHALL NOT combine, average or compare levels, and SHALL NOT compare a pre-control entry with a post-control entry.
- The command SHALL print a level, a marker, a decision and a decider as entered, and SHALL NOT substitute a scale value or a blank for an absent value or a marker.
- The command SHALL render an absent value in Markdown as the literal `null`.
- The command SHALL print the stem "accept" only in the attribution, in a finding token, and in a value copied from a record.
- The command SHALL NOT read a hazard's `status` as a decision ([FR-103](ix://agent-ix/spec-objects-safety/FR-103)).
- For identical inputs, each format SHALL render byte-identical output.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-169-AC-1 | Over a complete fixture chain, `--format json` parses as one object whose keys equal `attribution`, `rows`, `benefit_risks` and `overall_evaluations` exactly, and has one row per hazard and situation pairing. | Test |
| FR-169-AC-2 | The keys of every row equal the row key table exactly, including `hazard_title`, `hazard_text`, `situation_title`, `situation_text` and `harm_texts`; the keys of every estimate entry equal `estimate`, `severity`, `probability`, `policy_region` exactly; of every control entry `control`, `requirements`, `retired_requirements`, `verifications` exactly; of every residual-risk entry `residual_risk`, `decision`, `decided_by`, `rationale` exactly; of every harm-text entry `harm`, `title`, `text` exactly; of every `benefit_risks` entry `benefit_risk`, `benefit`, `decision`, `decided_by`, `rationale`, `residual_risks` exactly; of every `overall_evaluations` entry `evaluation`, `product`, `decision`, `decided_by`, `rationale`, `references` exactly. | Test |
| FR-169-AC-3 | A hazard with no situation yields one row with `situation: null` and empty lists; a situation with no hazard yields one row with `hazard: null`; a situation arising from two hazards appears in two rows with equal situation content. | Test |
| FR-169-AC-4 | A fixture estimate with `probability: not_assessed` shows `not_assessed` and `policy_region: null`, while another estimate in the same row keeps its own region name. | Test |
| FR-169-AC-5 | A fixture residual risk with `decision: undecided` shows `undecided` and `decided_by: null`, and no row shows `accepted` that a record did not write; a hazard with `status: accepted` changes no residual-risk entry. | Test |
| FR-169-AC-6 | Two post-control estimates on one situation both appear in `post_control`, and two pre-control estimates in `pre_control`, and no key marks any as in force. | Test |
| FR-169-AC-7 | A control assumed by two post-control estimates of one situation appears once in `controls`; a requirement with a `satisfies` edge and a test with a `verifies` edge to it appear by id in `requirements` and `verifications`; a link to the control in the body of a requirement appears in neither. | Test |
| FR-169-AC-8 | Rows are ordered by hazard id then situation id, with the `situation: null` rows of a hazard after its other rows and the `hazard: null` rows last; entries within every list are ordered by id. | Test |
| FR-169-AC-9 | For every estimate of a fixture, `policy_region` equals the `region` that `quoin risk advise` shows for that estimate over the same fixture, `null` exactly where `region` is `null`. | Test |
| FR-169-AC-10 | After the command runs, with each format, over a fixture repository, no file is created, changed or removed. | Test |
| FR-169-AC-11 | Two runs over the same inputs give byte-identical Markdown and byte-identical JSON. | Test |
| FR-169-AC-12 | No key anywhere in the JSON is named or typed as a score, weight, total, rank, verdict, recommendation, proposal, priority or count of risk, and no value is numeric except where copied from a record. | Test |
| FR-169-AC-13 | In the Markdown over every fixture the stem "accept" appears only in the attribution, in a finding token, and in values copied from a record; each resolved region reads "the policy marks this cell as" followed by the region name; an absent value reads `null`; an estimate whose region is `null` because of a marker, `policy-not-found` and `policy-ambiguous` each renders `policy_region=null` and no other region wording. | Test |
| FR-169-AC-14 | The attribution string names the policy as the source of regions and the named person as the source of decisions. | Test |
| FR-169-AC-15 | Over an empty scope the command exits zero and prints an empty `rows` list with the attribution. | Test |
| FR-169-AC-16 | A nonexistent scope, a `residual_risk` with an unknown decision word, an `acceptability_policy` with an unfilled placeholder level, and a type declared by no loaded module each exit 2 naming the path or record, print no report, and use the diagnostic code of the same failure in `quoin risk advise`; the last message names `--module DIR`. | Test |
| FR-169-AC-20 | A fixture module that fails to load, a scope that exists but is unreadable, and a `benefit_risk` whose header is not the declared one each exit 2 naming the module, path or record, print no report, and use the diagnostic code of the same failure in `quoin risk advise`. | Test |
| FR-169-AC-21 | A file below scope that the reader cannot load is named with its reason on stderr, the report still renders with exit 0, and the file is absent from every row. | Test |
| FR-169-AC-22 | A control verified only by a retained-evidence record of a type outside `FR`, `NFR`, `IT` and `TC` through a `verifies` edge lists that record in `verifications` and carries no `control-without-verification`. | Test |
| FR-169-AC-23 | In the Markdown, ids in a list cell are joined by `, `, entries by `<br>`, an entry as `key=value` pairs joined by `; `, an empty list reads `[]`, and a snapshot with one list of two entries fails if any separator changes. | Test |
| FR-169-AC-24 | A `risk_estimate` with no `estimates` edge, and a residual risk that references only it, appear in no row, and `quoin risk advise` lists the estimate with `estimate-without-situation`. | Test |
| FR-169-AC-25 | Over a fixture where two residual risks on different policies reference one post-control estimate, the row shows `policy_region: null` for that estimate and each residual risk's finding rests on the region its own policy lists; where the estimate has one policy, `policy_region` equals the region behind each finding. | Test |
| FR-169-AC-26 | Without `--format` the output equals the output of `--format markdown`. | Test |
| FR-169-AC-27 | A residual risk whose `Decided by` value contains a vertical bar renders it in the Markdown with a backslash before the bar, and the row of that residual risk splits into exactly one cell per column at its unescaped bars. | Test |
| FR-169-AC-28 | For a control linked by `satisfies` to three requirements in id order, where one has `status: retired`, one has `status: draft`, and one omits `status`, `requirements` lists all three ids in ascending order and `retired_requirements` lists only the retired id. The retired id remains in `requirements`; neither list treats its status as discharge, satisfaction or acceptance. A status value other than the exact lowercase `retired` is not reported as retired. | Test |
| FR-169-AC-17 | A `risk_estimate` with a `phase` outside the two members, and one with no judgement table, are skipped silently and the command exits zero. | Test |
| FR-169-AC-18 | `--format xml` exits 2 and prints no report; omitting `--format` renders Markdown. | Test |
| FR-169-AC-19 | Over a snapshot fixture corpus holding one complete chain and one chain with each gap of FR-170, the Markdown and the JSON each equal their checked-in snapshots byte for byte. | Test |
| FR-169-AC-29 | A fixture hazard, situation and two harms with titles and bodies give `hazard_title`, `hazard_text` (its `## Condition`), `situation_title`, `situation_text` (its `## Description`) and `harm_texts` entries (`## Description`) equal to what the records wrote, ascending by harm id; a record with no such text gives `null`. | Test |
| FR-169-AC-30 | A residual risk whose `Rationale` cell holds text gives that text in `rationale`; an empty cell gives `null`. | Test |
| FR-169-AC-31 | A fixture `benefit_risk` gives `benefit`, `decision`, `decided_by`, `rationale` and the ascending ids of the residual risks it references, and appears whatever its decision; two records are ascending by id. | Test |
| FR-169-AC-32 | A fixture `overall_residual_risk_evaluation` gives `product`, `decision`, `decided_by`, `rationale` and the ascending ids of the residual-risk and benefit-risk records it references, and appears whatever its decision; with none in scope `overall_evaluations` is `[]`. | Test |
| FR-169-AC-33 | The Markdown holds the rows table, then a `benefit_risks` table and an `overall_evaluations` table, each with its header row and one line per entry, and only its header row when empty. | Test |
| FR-169-AC-34 | An `overall_residual_risk_evaluation` that breaks the contract of its type exits 2 naming the record, prints no report, and uses the diagnostic code of the same failure in `quoin risk advise`. | Test |
| FR-169-AC-35 | A hazard whose `## Condition` text spans three lines, with a blank line between two of them, renders in the Markdown with each line break written as `<br>`, the row stays on one line with exactly one cell per column, and the `--format json` `hazard_text` holds the text with its line breaks unchanged. | Test |
| FR-169-AC-36 | A control verified by a `TC` through `verifies_implementation` or `verifies_effectiveness` lists that test case in `verifications` and carries no `control-without-verification`. | Test |

## Dependencies

- **Upstream**: [FR-145](./FR-145-risk-advise-command.md), [FR-146](./FR-146-risk-advise-policy-cells.md); [FR-102](ix://agent-ix/spec-objects-safety/FR-102), [FR-104](ix://agent-ix/spec-objects-safety/FR-104), [FR-202](ix://agent-ix/spec-objects-safety/FR-202), [FR-203](ix://agent-ix/spec-objects-safety/FR-203), [FR-204](ix://agent-ix/spec-objects-safety/FR-204), [FR-205](ix://agent-ix/spec-objects-safety/FR-205), [FR-103](ix://agent-ix/spec-objects-safety/FR-103).
- **Context only**: [FR-144](./FR-144-soup-report.md), [FR-148](./FR-148-risk-advise-decision-queue.md), [FR-154](./FR-154-risk-discrepancies-command.md); [FR-305](ix://agent-ix/spec-objects-safety/FR-305).
- **Downstream**: [FR-170](./FR-170-risk-summary-row-findings.md).
