# Release assurance inputs

`assurance-package-verify-request-v2.json` is the protected-base policy for the
Quoin release handoff. It binds the exact four native archives and two
Linux self-test archives, the producer workflow identity, and the Engineering
Assurance v0.21.0 signer identity for the v0.54.2 pilot. The caller is enabled
immediately before pushing the single approved, signed tag and disabled as soon
as its run appears. The published Quoin v0.54.1 exporter reads the source-bound
run records. Package preparation uses the frozen Engineering Assurance v0.17.2
and Quoin v0.46.0 renderer named in FR-186-AC-9.

`trusted-root.json` is a public Sigstore trusted-root snapshot retrieved with
`gh attestation trusted-root` on 2026-12-07. It is retained as historical
verifier input, including its GitHub Fulcio and timestamp-authority chains; it
is not a promise that those certificates remain current. The snapshot includes
a GitHub certificate chain entry with validity through 2026-12-11. The release
producer copies the root from the protected-base checkout into the package, and the EA
reusable workflow reads the same protected-base root through the policy. This
keeps package preparation and package sealing on identical trust bytes.

Before a tag run, confirm that the v0.21.0 verification path still accepts the
committed root for the producer and package signer chains. If Sigstore rotates
to a chain that requires a newer root, refresh this file on the protected base
branch before tagging. The tag workflow then uses that same committed root for
package preparation and EA verification.

The generic GitHub-instance TUF fetch does not refresh the
assurance-package signature path. Package preflight copies this protected root,
and `release-seal` constructs its verifier from that copied JSON file. A root
refresh must therefore be committed to protected base before the tag run.

The source build uploads `assurance-package-handoff` with exactly `package/`
and `prepare-result.json` at the artifact root. The prepare and report requests
remain outside the package; the package records the exact bytes and digests of
the frozen evidence, archives, signed statement, policy, and trust root.

Quoin stores a release test run as `evidenceKind: Unit`, while the offline
assurance report accepts test activities as `evidenceKind: test`. The producer
keeps each original SUITE-001 run record unchanged and hashes it as evidence;
when that record is structurally valid it also stores a digest-bound report
sidecar that changes only this classification field. The report reads the
sidecar and retains the original alongside it. If no valid run record exists,
the report request declares no test population and the EA seal step refuses
the package.
