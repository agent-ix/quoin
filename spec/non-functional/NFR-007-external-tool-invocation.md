---
id: NFR-007
title: "ix-flow is invoked by name and its failures surface"
type: NFR
quality_attribute: reliability
relationships:
  - target: "ix://agent-ix/quoin/FR-021"
    type: "constrains"
  - target: "ix://agent-ix/quoin/StR-001"
    type: "traces_to"
---

# NFR-007: ix-flow is invoked by name and its failures surface

## Statement

`quoin` SHALL invoke the external tool `ix-flow` by name from `PATH`, and its
absence or non-zero exit SHALL surface as a non-zero `quoin` exit. The fixed
process dependencies are `git`, `ix-flow`, `node`, `engineering-assurance`, the
`quoin` executable used by `selftest`, the release-provided `quoin-selftest-runner`
used to list and execute the packaged self-test cases, `/bin/sh` for the Linux self-test sandbox,
the `quire` CLI used by dossier export, and `fsl`, started by
`quoin evidence monitor` only (FR-280). Quoin also uses linked quire-rs APIs;
the `quire` CLI is a subprocess (FR-036-AC-8). Quoin may also start the
operator's `$EDITOR` for `config edit`, the programs the operator names in a `quoin reconcile`
replay (FR-302) and tool paths explicitly supplied through
configured runtime/capability inputs. `ix-flow` is not version-pinned, which is
a known and accepted limitation.

## Scope

- Applies to: the workflow launch path.
- Operational context: any invocation that reaches `ix-flow`.

## Rationale

Resolving `ix-flow` from `PATH` keeps `quoin` decoupled from its release cycle and
out of its dependency graph. Surfacing its failures as a non-zero exit makes
problems visible to the caller.

## Measurement and Evaluation

| Metric                                                          | Target | Threshold | Method |
| --------------------------------------------------------------- | ------ | --------- | ------ |
| `ix-flow` failures surfaced as a non-zero `quoin` exit          | 100%   | 100%      | Test   |

## Verification

`quoin-cli` `src/flow.rs` ::
`ix_flow_error_envelope_is_reported_before_missing_run_id` asserts that an `ix-flow` failure is
reported. `quoin_process_launches_match_the_declared_tool_policy` (TC-203, FR-036-AC-8) checks the
production process inventory and fails closed on an unrecognized executable expression.

NFR-007-M-1 is measured over each workflow command crossed with twelve ways `ix-flow` fails,
by plan [MP-252](../assurance/MP-252-nfr007-external-tool-failures.md) with the test
`tc_3004_the_nfr007_population_is_stated_by_failure_mode` (FR-131-AC-10): absent from `PATH`,
an old or unreadable version, a hang in the handshake or in the run, a non-zero exit, output
that is garbage, empty or over the bound, an error payload, a missing instance id, and a
failing context step. Each must be a non-zero `quoin` exit whose message names the failure.

## Acceptance Criteria


| ID | Criteria | Verification |
|----|----------|--------------|
| NFR-007-AC-1 | The absence of `ix-flow` version pinning is an accepted limitation, recorded here rather than as a metric; it is revisited if pinning becomes required. | Demonstration |

## Dependencies

- **Upstream**: [FR-021](../functional/FR-021-launch-ix-flow-runs.md), whose
  `ix-flow` invocation this constrains.
- **Downstream**: none.
