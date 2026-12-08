# PLAT-2153 independent assurance challenge record

## Record identity and scope

- Challenge: `PLAT-2153-KA-01`, retained by this file and the test source below.
- Repository: `agent-ix/quoin`.
- Challenge source revision: `703255e22f33b66cea6e12ee30daf4af7b199085` (`peter/plat-2153-independent-assurance-challenge`).
- Product identity used in synthetic inputs: subject `quoin`, version `0.40.1`, source revision `challenge-rev-01`; these are fixture values and do not assert a built artifact identity.
- Requirements under challenge: FR-239-AC-15 (population membership/completeness), FR-239-AC-18 (distinct source-library and packaged test attempts), and FR-022-AC-1 (single executable archive member before replacement).
- Scope: synthetic frozen inputs to `quoin dossier assurance-report`, synthetic tar/zip member fixtures through the native updater's extraction path, and a structural inventory of the published release archive. External signature verification remains unsupported; this does not qualify a release or authenticate input claims.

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

The archive member challenge is `rust/crates/quoin-delivery/src/lib.rs::tc_2153_archive_member_known_answer_and_extra_member_controls`, run as:

```text
cargo test -p quoin-delivery tc_2153_archive_member_known_answer_and_extra_member_controls -- --nocapture
```

The retained known answer declares exactly `KA-ITEM-01` and `KA-ITEM-02` for subject `quoin`. Four typed source records include a failed source-library attempt, a passing retry linked to that attempt, a replayed passing attempt, and a passing packaged-executable attempt, with Linux and macOS platform values. The expected report has state `complete`, expected count 2, satisfied count 2, the two declared IDs in order, no missing IDs, and four distinct activity records preserving each activity ID, subject, source revision, kind, platform, run identity, outcome, and relationships. The retry and replay do not inflate the declared population count.

The actual known-answer JSON output is retained as `rust/crates/quoin-cli/tests/fixtures/assurance-report/PLAT-2153-KA-01.json` (7,813 bytes; SHA-256 `1c4af49fc6060834ead4c403852372ceed8c2020acc39a5ab3ec969462dba119`). The known-answer test pins this fixture digest and compares the complete generated JSON to the retained output, in addition to explicit literal assertions for population and every activity field.

Fault controls produced these expected results:

| Control | Expected result | Observed |
| --- | --- | --- |
| Omit the expected-item relation | Incomplete; expected 1, satisfied 0; `KA-ITEM-01` missing | Passed |
| Point the relation at an undeclared item | Incomplete; expected 1, satisfied 0; `KA-ITEM-01` missing | Passed |
| Supply malformed JSON with a matching digest | Refuse report publication with input-invalid error | Passed |
| Change source bytes after recording their digest | Refuse report publication with input-invalid error | Passed |
| Swap paths and matching digests for a passing and failing activity | Report keeps input activity IDs but assigns the opposite record outcomes; literal known-answer oracle detects the swap | Passed |
| Extract one expected executable member from tar.gz or zip | Return the exact known-answer payload | Passed |
| Use an unexpected tar member name or a traversal zip path | Reject the archive | Passed |
| Add a second member to tar.gz or zip | Reject the archive | Passed |

The test processes used the local Cargo-built Quoin CLI and delivery library from this source checkout. The final trace-tagged report run used ix-build request `72de9916676f7bd794db05c8ba9fa9ba:r3732` (exit 0); all three selected report tests passed. The final archive test request `72de9916676f7bd794db05c8ba9fa9ba:r3677` succeeded (exit 0; 1 selected test passed). The first report attempt (`r3596`) exited 101 because the semantic schema package inputs were absent; the documented `make build-inputs` populated them, and the focused rerun passed. The final focused report clippy run used request `72de9916676f7bd794db05c8ba9fa9ba:r3733` (exit 0) with `clippy::duplicate_mod` allowed because the integration harness has four pre-existing duplicate-module findings. The final archive-test clippy run used request `72de9916676f7bd794db05c8ba9fa9ba:r3678` (exit 0). `cargo fmt --check` passed. The first clippy request (`r3633`) found two test-local style issues, which were corrected, plus those four existing duplicate-module findings.

The swapped-activity control was rerun locally after replacing the digest-mismatch case with a real two-file swap: pinned Rust 1.100.0 `cargo test -p quoin-cli --test integration independent_swapped_artifact_files_change_activity_provenance -- --test-threads=4` passed (1 test). The toolchain emitted a non-fatal `rust-objcopy` warning because its `libLLVM.dylib` is missing; that tooling issue was reported separately.

The final focused Clippy check passed with `clippy::duplicate_mod` allowed for pre-existing integration-harness duplicates and `clippy::map_unwrap_or` allowed for pre-existing findings in the unchanged `quoin-dossier` dependency: `cargo-clippy clippy -p quoin-cli --test integration -- -D warnings -A clippy::duplicate_mod -A clippy::map_unwrap_or`.

## External candidate-artifact verification

The signed v0.40.2 tag run produced an attestation for its candidate archive even though the workflow later failed while creating the EA assurance-package handoff:

- Run: `47947974485` ([GitHub Actions run](https://github.com/agent-ix/quoin/actions/runs/47947974485)); source tag `v0.40.2`; source commit `1b3747016018048aeecd154576aae23c032285ef`.
- Candidate asset: `quoin-v0.40.2-x86_64-unknown-linux-gnu.tar.gz`.
- SHA-256: `ca03fff1afa9db5b3e72d42f2095c0f9a151abd17bf125d493971dd7be98ff49`.
- External consumer: GitHub CLI `gh version 2.92.0 (2026-04-28)`.
- Retained bundle SHA-256: `6f095cdfc35b3d2df617162b1ff92b72c6ab8d5810560d46a9c85502fb392296`.
- GitHub trusted-root SHA-256: `b751601b8a079b8cbacff365715fa4f4dd769f90aed105cf517debc3903fcd91`.
- Verification output SHA-256: `5c9be19029961b43fd4f8d6559f31f04fddb0acad9ffe83977a9d5ef48edc76b`.
- Verified certificate SAN: `https://github.com/agent-ix/quoin/.github/workflows/native-release-build.yml@refs/tags/v0.40.2`; certificate source repository identifier: `1269592442`.
- Verified predicate type: `application/vnd.agent-ix.execution-provenance.v2+json`; statement source revision matches the tag commit above.

The successful offline verification used the GitHub API bundle for the exact archive digest and GitHub's fetched trusted root:

```sh
gh api "repos/agent-ix/quoin/attestations/sha256:$DIGEST" \
  --jq '.attestations[].bundle|tojson' > "$BUNDLE"
gh attestation trusted-root > "$TRUSTED_ROOT"
gh attestation verify "$ASSET" \
  --bundle "$BUNDLE" \
  --custom-trusted-root "$TRUSTED_ROOT" \
  --repo agent-ix/quoin \
  --signer-workflow agent-ix/quoin/.github/workflows/native-release-build.yml \
  --predicate-type application/vnd.agent-ix.execution-provenance.v2+json \
  --source-ref refs/tags/v0.40.2 \
  --source-digest 1b3747016018048aeecd154576aae23c032285ef \
  --deny-self-hosted-runners \
  --format json > "$VERIFY_OUTPUT"
```

The retained bundle and trusted root allow an offline signature and policy check. They do not repeat live GitHub checks. The signed predicate is workflow-supplied metadata; only the certificate and verified transparency timestamps are cryptographically authenticated claims.

Negative controls against the same candidate bytes refused:

| Control | Result |
| --- | --- |
| Change signer workflow to `agent-ix/quoin/.github/workflows/untrusted.yml` | Exit 1; verification refused |
| Change source ref to `refs/tags/v0.40.1` | Exit 1; expected `refs/tags/v0.40.1`, got `refs/tags/v0.40.2` |
| Change predicate type to `https://slsa.dev/provenance/v1` | Exit 1; no attestations found for that predicate |
| Change the first byte of a copy of the archive | Exit 1; verification refused |

This verifies the standard GitHub execution-provenance attestation for an unpublished candidate artifact. It does not supply the missing EA-signed package, and the failed workflow run cannot pass the protected publisher's successful-run check.

## Limitations

- No released validation-kit binary was independently exercised; see PLAT-1849.
- The archive member tests exercise Quoin's local extractor against synthetic tar.gz/zip fixtures. The external `tar` inventory confirms only the member structure of the fetched archive; it does not verify signatures or archive semantics under an independent update consumer.
- The challenge uses synthetic records and does not verify real population extraction, source/test joins supplied by an external producer, test-run authenticity, retry provenance beyond preserved relation data, or truth of result claims.
- The swapped-file control shows that the report reflects the bytes attached to each input while preserving caller-provided activity IDs and relationships. The known-answer oracle detects the changed outcomes; the report generator does not independently authenticate those joins.
- The external verification covers candidate build provenance only. No EA-signed assurance package was created, and no public release exists for v0.40.2. PLAT-2153 remains incomplete for verification of the released assurance package; PLAT-1849 remains open for its own independent validation-kit evidence.
- This record makes no human identity, approval, regulatory qualification, or blanket assurance claim.
