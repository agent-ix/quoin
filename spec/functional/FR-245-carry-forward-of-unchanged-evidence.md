---
id: FR-245
title: "quoin release carry-forward: state which bound evidence ran before this release and whether anything it covers has changed since"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-030"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-115"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-167"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-244"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-102"
    type: "depends_on"
---

# FR-245: quoin release carry-forward: state which bound evidence ran before this release and whether anything it covers has changed since

## Description

A team that releases often does not re-run every verification activity for every release. A criterion can stay
`bound` ([FR-115](./FR-115-evidence-backed-test-matrix.md)) on a run recorded several releases ago, because the
evidence store keeps the newest run of each suite and run records carry no commit
([FR-030](./FR-030-evidence-store.md)). Today nothing says whether that older run still speaks for the code being
released.

`quoin release carry-forward` answers that per criterion, under one stated rule: evidence carried from before this
release counts as unchanged only when nothing it covers changed in between. What a suite covers is declared by a
person in an evidence footprint file. What changed comes from Engineering Assurance, which runs git and writes the
release changes file (`ix://agent-ix/engineering-assurance/FR-102`): the paths changed between the previous release's
baseline and this one, and the run records added in that range. Quoin runs no git.

The result is a classification, not an acceptance. A person still decides whether carried evidence is enough; the
result tells them where they need to decide and why. A missing footprint, a cut-short change list, or a changed
requirement always leads to `needs_reverification`, never to `carried_forward`.

## Inputs

- `--changes <file>`: one `engineering-assurance.release-changes/v1` file, read for `previous_baseline_commit`,
  `baseline_commit`, `changed_paths` (each `{ path, change }`, with `from` for a rename), `truncated` and
  `added_evidence_runs` (repository-relative paths of run records added in the range).
- `--previous <file>` and `--current <file>`: the two `quoin.release-snapshot/v1` files.
- `--repo <dir>`: the repository whose evidence store (FR-030) and requirement documents FR-115 reads, for the
  bindings of each criterion and the newest run of each bound suite.
- The evidence footprint file `spec/evidence/footprints.yaml` under `--repo`, protocol `quoin.evidence-footprint/v1`:
  per suite id, a non-empty list of repository-relative paths (files or directories) whose change means a run of that
  suite no longer covers the code. Authored and reviewed by a person; Quoin never writes it.

## Outputs

One canonical JSON document, protocol `quoin.carry-forward/v1`, with `tool_identity`, `previous_baseline_commit`,
`baseline_commit` (both copied from `--changes`) and `criteria`: one entry per criterion of the candidate snapshot's
`coverage`, with `id`, `requirement`, `class` and `reasons`.

| `class` | Meaning |
|---------|---------|
| `reverified` | The criterion is `bound` and the newest run of every bound suite was added in the range. |
| `carried_forward` | The criterion is `bound` in both snapshots, at least one bound suite's newest run predates the range, and for each such suite the footprint is declared and no changed path falls under it; the requirement's document is unchanged; the change list is not cut short. |
| `needs_reverification` | The criterion is `bound`, at least one bound suite's newest run predates the range, and one or more `reasons` apply. |
| `not_bound` | The criterion's evidence status in the candidate is not `bound`; `reasons` holds that status. |

A reason is one of `footprint_touched` (with the suite and the changed paths under its footprint),
`footprint_undeclared` (with the suite), `requirement_changed` (with the document path), `changes_truncated`, and
`not_bound_at_previous_release` (with the previous status, or `absent`).

## Behavior

- The command SHALL NOT run git and SHALL NOT read a commit.
- The command SHALL classify every criterion of the candidate snapshot's `coverage`, once.
- The command SHALL take a criterion's bound suites from the FR-115 bindings over `--repo`, and each suite's newest
  run as FR-030 selects it.
- The command SHALL treat a run as added in the range only when its repository-relative path is in
  `added_evidence_runs`, compared bytewise.
- The command SHALL treat a changed path as under a footprint entry when it equals the entry or the entry is a
  directory that contains it; a rename counts for both `from` and `path`.
- If a carried suite has no footprint entry, then the command SHALL add `footprint_undeclared` and SHALL NOT classify
  the criterion `carried_forward`.
- If `truncated` is `true`, then the command SHALL add `changes_truncated` to every criterion with a carried suite and
  SHALL NOT classify any criterion `carried_forward`.
- If the requirement document of the criterion is among the changed paths, then the command SHALL add
  `requirement_changed`.
- If the criterion is not `bound` in the previous snapshot, then the command SHALL add
  `not_bound_at_previous_release` and SHALL NOT classify it `carried_forward`.
- The command SHALL refuse with `carry_forward_pairing_mismatch` when `--changes` names a `previous_baseline_commit`
  other than the previous snapshot's `baseline_commit`, or a `baseline_commit` other than the candidate's, naming both
  values.
- The command SHALL refuse a footprint file with an unknown member, an empty path list, an absolute path or a `..`
  segment with `carry_forward_footprint_invalid` naming the entry.
- The command SHALL order `criteria` as the candidate snapshot's `coverage`, and each `reasons` list by reason, then
  suite, then path, bytewise.
- The command SHALL NOT include a score, a grade or the word accepted.
- Running the command twice over the same inputs SHALL yield byte-identical output.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-245-AC-1 | In a fictional repository, a criterion whose only suite has a run listed in `added_evidence_runs` is `reverified`. | Test |
| FR-245-AC-2 | A criterion bound in both snapshots whose suite's newest run is not in the range, whose footprint is declared and untouched and whose requirement document is unchanged is `carried_forward`. | Test |
| FR-245-AC-3 | The same criterion with one changed path inside its suite's footprint directory is `needs_reverification` with `footprint_touched` naming the suite and that path; with a rename whose `from` is inside the footprint, likewise. | Test |
| FR-245-AC-4 | A carried suite with no footprint entry gives `footprint_undeclared`; a changed requirement document gives `requirement_changed`; `truncated` `true` gives `changes_truncated` on every carried criterion and no `carried_forward` anywhere. | Test |
| FR-245-AC-5 | A criterion that is `stale` in the candidate is `not_bound` with reason `stale`; one that is bound now but was `undischarged` in the previous snapshot is `needs_reverification` with `not_bound_at_previous_release`. | Test |
| FR-245-AC-6 | A changes file whose `previous_baseline_commit` differs from the previous snapshot's is refused with `carry_forward_pairing_mismatch` naming both values. | Test |
| FR-245-AC-7 | A footprint entry with an absolute path, a `..` segment or an empty list is refused with `carry_forward_footprint_invalid`. | Test |
| FR-245-AC-8 | The command runs with `git` absent from `PATH`, and two runs over the same inputs are byte-identical. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md), [FR-115](./FR-115-evidence-backed-test-matrix.md),
  [FR-167](./FR-167-release-snapshot-format.md); `ix://agent-ix/engineering-assurance/FR-102` for the release changes
  file.
- **Downstream**: [FR-244](./FR-244-release-change-report.md) carries the classification into the change report.
