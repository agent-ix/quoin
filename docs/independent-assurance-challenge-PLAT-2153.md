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
| Extract one expected executable member from tar.gz or zip | Return the exact known-answer payload | Passed |
| Use an unexpected tar member name or a traversal zip path | Reject the archive | Passed |
| Add a second member to tar.gz or zip | Reject the archive | Passed |

The test processes used the local Cargo-built Quoin CLI and delivery library from this source checkout. The final trace-tagged report run used ix-build request `72de9916676f7bd794db05c8ba9fa9ba:r3732` (exit 0); all three selected report tests passed. The final archive test request `72de9916676f7bd794db05c8ba9fa9ba:r3677` succeeded (exit 0; 1 selected test passed). The first report attempt (`r3596`) exited 101 because the semantic schema package inputs were absent; the documented `make build-inputs` populated them, and the focused rerun passed. The final focused report clippy run used request `72de9916676f7bd794db05c8ba9fa9ba:r3733` (exit 0) with `clippy::duplicate_mod` allowed because the integration harness has four pre-existing duplicate-module findings. The final archive-test clippy run used request `72de9916676f7bd794db05c8ba9fa9ba:r3678` (exit 0). `cargo fmt --check` passed. The first clippy request (`r3633`) found two test-local style issues, which were corrected, plus those four existing duplicate-module findings.

## External artifact verification attempt

The published macOS arm64 release archive was downloaded from GitHub Release `v0.40.1`:

- Release tag object: `b0fce376d4dfb68a1096b7b2678e8864dd94d578` (peeled commit `a016d3b7ebbd7b2ca4db879bb44b5e2eb23445cd`).
- Asset: `quoin-v0.40.1-aarch64-apple-darwin.tar.gz`.
- Release metadata SHA-256 and locally computed SHA-256: `bf6f98b8327eead231b565dd608185da341824155e1daa2591eb0128cbf358e4`.
- Independent host `tar` inventory (`tar -tzf` and `tar -tvzf`) listed exactly one regular executable member, `quoin`, size `47,656,128` bytes. The synthetic negative member fixtures reject an extra member in both tar.gz and zip.
- External consumer: GitHub CLI `gh version 2.92.0 (2026-04-28)`.
- Attempt: `gh attestation download quoin-v0.40.1-aarch64-apple-darwin.tar.gz --repo agent-ix/quoin`.
- Outcome: GitHub returned HTTP 404 for the attestation lookup at this digest. Direct `gh attestation verify /private/tmp/plat2153-evidence/quoin-v0.40.1-aarch64-apple-darwin.tar.gz --repo agent-ix/quoin` exited 1 before verification with `error creating Sigstore verifier: no valid Sigstore verifiers could be initialized`. No bundle was available and the external verifier was not initialized. Signer identity, source ref, predicate, caller trusted-root policy, and wrong-signer/wrong-policy negative controls are unsupported and unverified. This is not a verification pass.

## Prepared independent consumer procedure

The following procedure is ready for the first successful Quoin candidate run that retains a standard GitHub artifact attestation. It uses the installed GitHub CLI as an external consumer and supplies the acceptance policy at invocation time. It has not passed against a Quoin release because the `v0.40.1` evidence job failed before producing its attestation.

After obtaining the exact archive and source revision from the successful candidate run, download the matching release asset and preserve its observed SHA-256, tag, source revision, and workflow run URL. Then verify the local archive with:

```sh
gh attestation verify "$ASSET" \
  --repo agent-ix/quoin \
  --signer-repo agent-ix/quoin \
  --signer-workflow agent-ix/quoin/.github/workflows/native-release-build.yml \
  --predicate-type application/vnd.agent-ix.execution-provenance.v2+json \
  --source-ref "refs/tags/$TAG" \
  --source-digest "$SOURCE_REVISION" \
  --deny-self-hosted-runners \
  --format json > "$VERIFY_OUTPUT"
```

This asks GitHub CLI to verify the signature and transparency evidence for the archive digest, while the command-line policy pins the repository, reusable signer workflow, predicate type, signed source tag and source revision, and runner class. Retain the full JSON result, command exit status, CLI version, and the candidate run URL as evidence. The predicate contents are workflow supplied; they are not treated as cryptographically authenticated claims beyond the signed statement.

Run negative controls against the same downloaded bytes. Each invocation must exit nonzero when the signer workflow path is changed, the source ref is changed, or the predicate type is changed. A copy with one archive byte changed must also fail verification. Record the command, exit code, and stderr for each control. A missing attestation, verifier initialization failure, or unavailable transparency/root material is an incomplete run, never a pass. For a historical offline check, first retain the standard bundle and trusted root independently, then pass both with `--bundle` and `--custom-trusted-root`; preserve the online result separately because offline verification does not repeat live GitHub checks.

## Limitations

- No released validation-kit binary was independently exercised; see PLAT-1849.
- The archive member tests exercise Quoin's local extractor against synthetic tar.gz/zip fixtures. The external `tar` inventory confirms only the member structure of the fetched archive; it does not verify signatures or archive semantics under an independent update consumer.
- The challenge uses synthetic records and does not verify real population extraction, source/test joins supplied by an external producer, test-run authenticity, retry provenance beyond preserved relation data, or truth of result claims.
- No external attestation bundle was available and the Sigstore verifier did not initialize, so external signer and policy controls were not run. Required follow-up evidence is a standard attestation bundle for the exact release digest and a working trusted verifier invocation with caller-selected policy.
- The 404 and verifier initialization failure are recorded limitations, not accepted passing evidence for that acceptance criterion. PLAT-2153 remains incomplete for external standard-attestation verification, and PLAT-1849 remains open for its own independent validation-kit evidence.
- This record makes no human identity, approval, regulatory qualification, or blanket assurance claim.
