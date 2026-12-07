# PLAT-2153 independent assurance challenge record

## Record identity and scope

- Challenge: `PLAT-2153-KA-01`, retained by this file and the test source below.
- Repository: `agent-ix/quoin`.
- Challenge source revision: `d5f229f1f04939f255b1a858b5ff7813bbc93554` (`peter/plat-2153-independent-assurance-challenge`).
- Product identity used in synthetic inputs: subject `quoin`, version `0.40.1`, source revision `challenge-rev-01`; these are fixture values and do not assert a built artifact identity.
- Requirements under challenge: FR-239-AC-15 (population membership/completeness) and FR-239-AC-18 (distinct source-library and packaged test attempts).
- Scope: synthetic frozen inputs to the `quoin dossier assurance-report` executable. This challenges report population joins and preservation; it does not qualify a release or authenticate input claims.

## Executor, reviewer, and independence facts

- Executor: Codex automated coding agent in the PLAT-2153 coder lane, operating in Peter's `quoin` checkout. The runtime does not expose a stable agent principal or model build identifier; no personal identity is asserted.
- Reviewer: none for this execution record. No independent human review or approval is claimed.
- The expected population IDs, subjects, exact counts, and expected missing-item sets are literal values in the CLI integration test. The test does not call the report's production population-completeness function to compute its oracle.
- The command under challenge is the Quoin CLI built from the same repository checkout. The expected values are independently specified from that implementation path, but this is not an independently implemented verifier, an independent organization, or a human independence determination.
- Related evidence: [PLAT-1849](https://linear.app/agent-ix/issue/PLAT-1849) tracks independent validation-kit evidence. Its named independent-person and released-kit verification prerequisites were not evidenced here; this record neither duplicates nor closes that work.

## Procedure and outcomes

The challenge is implemented in `rust/crates/quoin-cli/tests/integration/tc_239_assurance_report.rs` and run as:

```text
cargo test -p quoin-cli --test integration tc_239_assurance_report -- --nocapture
```

The retained known answer declares exactly `KA-ITEM-01` and `KA-ITEM-02` for subject `quoin`. Four typed source records include a failed source-library attempt, a passing retry linked to that attempt, a replayed passing attempt, and a passing packaged-executable attempt. The expected report has state `complete`, expected count 2, satisfied count 2, the two declared IDs in order, no missing IDs, and four distinct activity records preserving their outcomes, retry relationship, replay identity, and packaged activity kind. The retry and replay do not inflate the declared population count.

Fault controls produced these expected results:

| Control | Expected result | Observed |
| --- | --- | --- |
| Omit the expected-item relation | Incomplete; expected 1, satisfied 0; `KA-ITEM-01` missing | Passed |
| Point the relation at an undeclared item | Incomplete; expected 1, satisfied 0; `KA-ITEM-01` missing | Passed |
| Supply malformed JSON with a matching digest | Refuse report publication with input-invalid error | Passed |
| Change source bytes after recording their digest | Refuse report publication with input-invalid error | Passed |

The test process used the local Cargo-built Quoin binary from this source checkout. ix-build request `72de9916676f7bd794db05c8ba9fa9ba:r3651` succeeded (exit 0); all three tests in the focused integration target passed. The first attempt (`r3596`) exited 101 because the semantic schema package inputs were absent; the documented `make build-inputs` populated them, and the focused rerun passed. Focused clippy request `72de9916676f7bd794db05c8ba9fa9ba:r3650` succeeded (exit 0) with `clippy::duplicate_mod` allowed because the integration harness has four pre-existing duplicate-module findings. `cargo fmt --check` passed. The first clippy request (`r3633`) found the two test-local style issues, which were corrected, plus those four existing duplicate-module findings.

## External artifact verification attempt

The published macOS arm64 release archive was downloaded from GitHub Release `v0.40.1`:

- Release tag object: `b0fce376d4dfb68a1096b7b2678e8864dd94d578` (peeled commit `a016d3b7ebbd7b2ca4db879bb44b5e2eb23445cd`).
- Asset: `quoin-v0.40.1-aarch64-apple-darwin.tar.gz`.
- Release metadata SHA-256 and locally computed SHA-256: `bf6f98b8327eead231b565dd608185da341824155e1daa2591eb0128cbf358e4`.
- External consumer: GitHub CLI `gh version 2.92.0 (2026-04-28)`.
- Attempt: `gh attestation download quoin-v0.40.1-aarch64-apple-darwin.tar.gz --repo agent-ix/quoin`.
- Outcome: GitHub returned HTTP 404 for the attestation lookup at this digest. No bundle was available for `gh attestation verify`; therefore signer identity, source ref, predicate, trusted-root policy, and wrong-signer/wrong-policy negative controls are unsupported and unverified. This is not a verification pass.

## Limitations

- No released validation-kit binary was independently exercised; see PLAT-1849.
- The challenge uses synthetic records and does not verify real population extraction, source/test joins supplied by an external producer, test-run authenticity, retry provenance beyond preserved relation data, or truth of result claims.
- No external attestation bundle was available, so signer and policy controls were not run.
- This record makes no human identity, approval, regulatory qualification, or blanket assurance claim.
