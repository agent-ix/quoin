---
id: SR-212
title: "Gap analysis: quoin changes from 45c5347bb to 5ed9accc1"
type: SpecReview
analysis: gap-analysis
scope: "diff 45c5347bb...5ed9accc1: spec/, rust/, tests/, docs/, skills/"
review_set: subset
relationships:
  - { target: "ix://agent-ix/quoin", type: references }
---

# Gap analysis: quoin changes from 45c5347bb to 5ed9accc1

## Summary

The verdict and numbered findings refer to [the audited source](https://github.com/agent-ix/quoin/tree/5ed9accc177c5e882df538613a70422c0591bd00) (5ed9accc1). The follow-up below distinguishes changes on main from evidence collected at that revision.

This audit compares the requirements, tests and code of `quoin` that changed between
45c5347bb and 5ed9accc1. It is driven by the repository. plan completion was not assessed. It
found 11 high findings, each reproduced with the built program: false healthy results,
lost test results, crashes or failed rules, a wrong removal of access, impact reports
that claim complete coverage, and changed or missed input. The first pass deferred nine requirements.

## Verdict

**FAIL** at the audited revision. The review records 11 high, 17 medium, 7 low findings.

## Findings

| ID | Severity | Summary | Refs |
| --- | --- | --- | --- |
| FND-001 | high | A skipped tagged test reads as healthy when an untagged test of the same name in another file passed earlier in the run (reproduced, fix before release) | FR-032-AC-4, FR-032-AC-1, rust/crates/quoin-auditor/src/audit/ladder.rs::vacuous_run |
| FND-002 | high | The JUnit reader loses test cases, also failing ones, when the XML is valid but not in the form it expects (reproduced, fix before release) | FR-120-AC-5, FR-030-AC-4, FR-030-AC-18, rust/crates/quoin-evidence/src/adapters/junit.rs |
| FND-003 | high | A GoogleTest case that did not run is stored with the outcome pass (reproduced, fix before release) | FR-120-AC-5, rust/crates/quoin-evidence/src/adapters/junit.rs |
| FND-004 | high | An application export that `sources` does not list is ignored without a message, and access that it still allows is reported as removed (reproduced, fix before release) | FR-270-AC-5, rust/crates/quoin-core/src/entitlement_snapshots/mod.rs |
| FND-005 | high | The impact report misses operations that use a changed schema in a `default` response, and says that its coverage is complete (reproduced, fix before release) | FR-272-AC-2, FR-271-AC-2, rust/crates/quoin-cli/src/contracts/json.rs::collect_refs |
| FND-006 | high | ReqIF import drops `<`, `>` and `&` from texts in the nested THE-VALUE form (reproduced, fix before release) | FR-254-AC-1, FR-254-AC-7, rust/crates/quoin-cli/src/reqif_import.rs |
| FND-007 | high | The SBOM inventory and the licence check miss components nested in another component (reproduced, fix before release) | FR-041-AC-1, FR-150-AC-5, FR-150-AC-15, rust/crates/quoin-evidence/src/adapters/sbom.rs::cyclone_dx_components |
| FND-008 | high | Skipped configurations and configurations of other tests count as tested combinations (reproduced, fix before release) | FR-035-AC-6, FR-035-AC-10, rust/crates/quoin-auditor/src/audit/ladder.rs::combinatorial_gap |
| FND-009 | high | A libFuzzer log with a sanitizer error and no artifact line is stored like a clean campaign (reproduced, fix before release) | FR-278-AC-2, rust/crates/quoin-evidence/src/adapters/security_testing.rs::parse_libfuzzer_named |
| FND-010 | medium | A tagged GoogleTest test does not match its own JUnit result (reproduced, stated-limit) | FR-029, FR-030-AC-18, FR-120, rust/crates/quoin-evidence/src/adapters/junit.rs::qualified_name |
| FND-011 | medium | The mock inspection does not know common mock calls and reports the tests as inspected with 0 injections (reproduced, stated-limit) | FR-032, rust/crates/quoin-evidence/src/mock_inspection/ |
| FND-012 | medium | The query for records that still need a person omits a record whose review decision is pending or rejected when it needs no signed approval (inspection, later) | FR-274-AC-5, rust/crates/quoin-records-mcp/src/storage.rs::needing_person |
| FND-013 | medium | The requirement specifies `quoin clauses text`, and the program has no such command (reproduced, later) | FR-242-AC-1 to AC-6, spec/functional/FR-242-client-clause-text.md |
| FND-014 | medium | No code, test or workflow makes or checks the independent verification record (inspection, later) | FR-237-AC-1, AC-2, AC-3, AC-4, AC-6, CON-4, spec/functional/FR-237-independent-validation-kit-verification.md |
| FND-015 | medium | Record collision, admission refusals and installation conflict have no test (inspection, later) | FR-266-AC-3, AC-4, AC-5, spec/functional/FR-266-wind-reference-scenario.md |
| FND-016 | medium | The replay decisions have no test (inspection, later) | FR-267-AC-1, AC-2, AC-3, AC-4, AC-5, AC-7, spec/functional/FR-267-wind-reference-replay.md |
| FND-017 | medium | The two demonstrations with a licensed pack need a live skill run and none is recorded in a test (inspection, later) | FR-172-AC-3, FR-172-AC-4, rust/crates/quoin-cli/tests/integration/tc_171_security_analysis_skill.rs |
| FND-018 | medium | The check that each release criterion has a passing binding is an ignored, untagged test that no workflow or make target names (inspection, later) | FR-186-AC-1, rust/crates/quoin-cli/tests/integration/tc_release_artifact.rs |
| FND-019 | medium | No tagged test shows that each viable mutation has a recorded outcome (inspection, later) | NFR-042-M-1, spec/non-functional/NFR-042-behavioral-mutation-evidence-for-decision-kernels.md |
| FND-020 | medium | The Lean producer criteria are tested only by ignored tests, and no workflow or make target sets up the Lean toolchain for them (inspection, later) | FR-240-AC-1, AC-2, AC-3, AC-4, AC-7, rust/crates/quoin-cli/tests/integration/lean_proof_observation.rs |
| FND-021 | medium | The trace from an imported criterion to a test is tested only by an ignored probe (inspection, later) | FR-254-AC-9, rust/crates/quoin-cli/tests/integration/tc_plat2435_reqif_matrix.rs |
| FND-022 | low | The real-runner criterion is tested by an ignored test that has its own make target (inspection, later) | FR-275-AC-13, rust/crates/quoin-cli/tests/integration/policy_analysis/real_runner.rs |
| FND-023 | low | The verdict mapping is tested, but the tests carry the id NFR-045 and not the criterion ids (inspection, later) | NFR-045-AC-1, AC-2, M-1, M-2, rust/crates/quoin-evidence/tests/integration/tc_fr276_policy_analysis.rs |
| FND-024 | low | A test checks the growth of comparisons and carries the tag, but the matrix reports the criterion as untagged (reproduced, later) | FR-032-AC-49, rust/crates/quoin-evidence/src/mock_inspection/proof.rs |
| FND-025 | low | The criterion records an accepted limitation and has no demonstration (inspection, later) | NFR-007-AC-1, spec/non-functional/NFR-007* |
| FND-026 | medium | The portfolio reports, four core operations and their tests stay without an owning requirement, and no command reaches them (inspection, later) | FR-045, rust/crates/quoin-measurement/src/portfolio/, rust/crates/quoin-core/src/ops/measurement/portfolio.rs |
| FND-027 | low | The clause binding reader and its test name a removed requirement (inspection, later) | FR-046, rust/crates/quoin-quire/src/clauses.rs, rust/crates/quoin-quire-types/src/clauses.rs |
| FND-028 | low | Two scripts test a SACM export that is no longer in the repository (inspection, later) | FR-226, tests/scripts/test_sacm_metamodel.sh, tests/scripts/test_sacm_interop.py |
| FND-029 | low | Two SBOM tests carry a criterion id that no document here defines (inspection, later) | FR-141-AC-18, rust/crates/quoin-evidence/src/adapters/sbom.rs |
| FND-030 | high | The audit-script adapter drops FAIL lines whose rule name has a space or a slash, or that are coloured, listed or say FAILED (reproduced, fix before release) | FR-036-AC-2, rust/crates/quoin-evidence/src/adapters/audit_script.rs::parse_audit_script |
| FND-031 | high | The impact report says that its coverage is complete when a changed source file has an extension that it does not know (reproduced, fix before release) | FR-272, rust/crates/quoin-cli/src/contracts/written.rs::code_path |
| FND-032 | medium | The three tests that carry FR-100-AC-6 check the reader of evaluation reports, not a recorded retention answer for each capability (inspection, later) | FR-100-AC-6, rust/crates/quoin-measurement/src/intervention/agent_eval/ |
| FND-033 | medium | The graph portfolio comparison does not apply the build profile and protected apparatus checks of FR-044, and shows a delta where the normal comparison refuses one (inspection, later) | FR-067, FR-044-AC-15, rust/crates/quoin-measurement-graph/src/compare.rs::compatibility_reasons |
| FND-034 | medium | The tests look for instructions about absent profiles and failed evaluations. They never observe whether a failed, empty or malformed evaluation leaves controls or exclusions behind. | FR-171-AC-11, FR-171-AC-15, `rust/crates/quoin-cli/tests/integration/tc_171_profile_mappings.rs:253–304` |
| FND-035 | medium | The fixture test compares public labels and expected facts. It does not generate both supplier views, inspect their private canaries or reject a changed subject or an untrusted signer. | FR-267-AC-6, `rust/crates/quoin-cli/tests/integration/tc_2472_wind_fixture.rs:609–688` |

## Coverage

The following counts describe the original audit.

- Scope: diff 45c5347bbcd0e1271e49d2145c6e5b547554545e...5ed9accc1
- Reconciliation: quoin matrix (quoin 0.53.0-7-g5ed9accc1)
- Plan completion: not assessed
- Criteria of the changed requirements: 928. Tagged 781, untagged 31, tagged-by-ignored-test 7, method-without-symbol 85, retired 24
- Whole repository, static status only: tagged 1545, untagged 73, tagged-by-ignored-test 10, method-without-symbol 180, retired 213. The 42 untagged criteria of unchanged requirements were not judged
- Evidence: no run evidence
- Untraced behaviors: 3 (FND-026 to FND-028). The check covered what the removed requirements left behind, not every changed source file
- Requirements in scope: 66
- Semantic review: ran over 57 of them, and over FR-035 and FR-120, which the changed code reaches. For each, the criteria and the main code were read, and only some of the tests
- Judged: FR-016, FR-027, FR-029, FR-031, FR-036, FR-040, FR-044, FR-057, FR-059, FR-060, FR-063, FR-064, FR-065, FR-067, FR-068, FR-073, FR-093, FR-094, FR-100, FR-107, FR-113, FR-116, FR-132, FR-149, FR-153, FR-160, FR-186, FR-204, FR-205, FR-228, FR-235, FR-236, FR-240, FR-241, FR-249, FR-252, FR-030, FR-032, FR-041, FR-115, FR-150, FR-185, FR-254, FR-268, FR-269, FR-270, FR-271, FR-272, FR-273, FR-274, FR-275, FR-276, FR-277, FR-278, FR-279, FR-280, FR-281
- Judged in part: FR-100 (criteria and test names, three tests read), FR-240 (all code read, its ignored tests not run), FR-280 and FR-281 (code, criteria and main tests read, commands not run)
- No judgement of code: FR-171, FR-172. FR-237, FR-242. FR-266, FR-267. NFR-007, NFR-042. NFR-045. Reasons:
  - FR-171: the changes are instructions of a skill. Its tests check the shipped examples
  - FR-172: licence boundary of a skill. Two demonstrations need a live run (FND-017)
  - FR-237: a process for an independent person. No code exists (FND-014)
  - FR-242: the command does not exist (FND-013)
  - FR-266 and FR-267: a reference scenario and its replay, not a product function (FND-015, FND-016)
  - NFR-007: records an accepted limitation
  - NFR-042: mutation evidence, judged in a separate audit
  - NFR-045: its verdict mapping was judged under FR-276
- Critical criteria: 52 rows in the audit record. Missing counterexamples are unverified.
- Not requirement types, not judged: the changed FRR, IT, IU, TC and US documents
- The first pass identified FND-012 by reading. Its probe was not run.
- No test was built or run. Results marked reproduced come from the built program with hand-made or generated inputs
- Mutation runs, proof bounds, fuzz replay and old and new wire formats were out of scope

## Follow-up on 2026-12-26

A fresh replay of FND-001 on the audited binary stored a passing namesake
from tests/b.rs before the skipped tagged test from tests/a.rs.
`evidence audit --strict` returned 0 with one healthy obligation. This is
a historical counterexample. PR #1397 changed this behavior. For FND-030,
#1396 added `a_failing_audit_line_is_a_finding_however_its_name_is_written`
in `rust/crates/quoin-evidence/tests/integration/tc_scan_rows.rs:544–594`.
It checks exact findings for slash, space, list, color and FAILED variants.
The comparison revision also contains #1458. Its regression in
`rust/crates/quoin-records-mcp/src/server.rs:152` requires pending and
rejected reviews to appear even without required signatures (FND-012).

The follow-up read all nine requirements deferred in the first pass.
Paths below are relative to `rust/crates` unless stated otherwise.

| Requirement | What the evidence establishes |
| --- | --- |
| FR-171 | The profile tests check stored mappings but only inspect instructions for failure. See FND-034. |
| FR-172 | `tc_172_licensed_pack_boundary.rs:344–382` checks redaction during installation and listing. A historical example covers one reply. The second live demonstration remains unverified here. |
| FR-237 | The requirement explicitly defers the producer. No independent verification record was observed. |
| FR-242 | Absent in the audit. PR #1498 added the reader and six command cases in `quoin-cli/tests/integration/clause_text.rs`. |
| FR-266 | The fixture opens sources and rejects a cross-site identity. PR #1398 withdrew AC-3 through AC-5 from this component. |
| FR-267 | PR #1398 withdrew AC-1 through AC-5 and AC-7. AC-6 still needs evidence beyond the fixture (FND-035). |
| NFR-007 | `quoin-cli/src/flow.rs:54–71` checks a minimum version. The tests in `tests/nfr_populations/ix_flow.rs:239–256` require a named failure. Exact pinning is outside that check. |
| NFR-042 | PR #1460 covers outcome classification and invalid inputs in `quoin-workflow-check/src/mutation.rs:93–192`. This review did not run mutations. |
| NFR-045 | `quoin-evidence/tests/integration/tc_fr276_policy_analysis.rs:105–147,195–250` checks six verdicts and missing traces. A requirement-level tag alone does not identify a criterion. |

For FND-034, run an invalid evaluation and check that no control or
exclusion was written. For FND-035, inspect both generated views and
check a wrong subject and signer before relying on the public fixture.
These are missing assertions in the named tests. Neither establishes a
disclosure. PR #1497 subsequently exercised all five external tool sets
and the release binding check (FND-018 and FND-020 through FND-022).
No release was dispatched for this audit.

### Recomputed matrix

The archived Quoin build at `5ed9accc1` reproduced the original criterion IDs
and static statuses. The same tool read [the comparison tree](https://github.com/agent-ix/quoin/tree/4f8777f16f15c7c7a6b78ff53460d61b783c3115) (`4f8777f16`).
Both rows count the whole repository. Changes in the population can change
these totals. A tag alone gives no evidence of a passing execution.

| Tree | Criteria | Tagged | Untagged | Ignored only | Method without symbol | Retired |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Audited | 2021 | 1545 | 73 | 10 | 180 | 213 |
| Comparison | 2585 | 2119 | 58 | 2 | 184 | 222 |

The original critical-criterion sample had 52 entries, including 25 gaps or skips.
The release review keeps skipped and unmet checks open as evidence gaps.
The comparison was a static scan and focused reading. No full suite ran.

The first pass found three ownership gaps (FND-026 through FND-028). No additional product stub was established in the reviewed paths. FND-032, FND-034 and FND-035 show how a test can support less than its tag suggests.
