---
id: FR-263
title: "A person signs an exported submission bundle, and anyone verifies it against a signer list"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-246"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-245"
    type: "references"
  - target: "ix://agent-ix/engineering-assurance/FR-041"
    type: "references"
---

# FR-263: A person signs an exported submission bundle, and anyone verifies it against a signer list

## Description

Tracked by Linear PLAT-2406. `quoin dossier export --submission` (FR-246)
writes one bundle file. The releases and approvals behind it are signed, but
the bundle itself was not, so a reader could not check that the file they
received is the one that was produced. `quoin dossier sign-export` SHALL let a
person sign a manifest of the bundle with their own OpenSSH key, the
signature format approval and release tags already use, and
`quoin dossier verify-export` SHALL let anyone holding the bundle, its
manifest, the signature and the signer list check it.

Signing is the person's act: Quoin builds the manifest and runs
`ssh-keygen -Y sign` with the key the person names, which may be a security
key that asks for a touch. Signet's own purposes do not yet name a package
(engineering-assurance EA-294); when they do, a Signet signature can be added
beside this one.

## Inputs

`sign-export`: `--bundle`, `--repo` (default `.`), `--source-rev`,
`--profile` (the profile's repository path), `--report` (the
`quoin dossier check --submission ... --json` report), `--accept
<section:item>` (repeatable), `--signer <principal>`, `--key <file>`.

`verify-export`: `--bundle`, `--allowed-signers <file>`, and optionally
`--repo`.

## Outputs

- `sign-export` writes `<bundle>.signature.json`, the manifest, and
  `<bundle>.signature.json.sig`, the OpenSSH signature, and prints both paths.
- `verify-export` prints the result as JSON: `status` (`verified` or
  `not_verified`), the manifest, whether the signature is valid with what
  OpenSSH reported, and `changed`.

## Behavior

- The manifest SHALL carry `schema` `quoin.submission-signature/v1`; the
  bundle's file name, size and SHA-256; the full source commit id; the
  profile's path, its git blob id and SHA-256 at that commit; the unconfirmed
  client-supplied items of the package index; the items the signer accepted;
  and the signer's principal.
- The unconfirmed items SHALL be the `client_item_unconfirmed` gaps (FR-245)
  of the report's submission package document, as `section:item`.
- `sign-export` SHALL refuse with `sign.unconfirmed_items`, writing nothing,
  while any unconfirmed item is not named by an `--accept`, and SHALL refuse
  an `--accept` that names no unconfirmed item.
- The signature SHALL use the namespace
  `quoin-submission-package@agent-ix`, so it cannot pass as a git, approval or
  release signature, nor one of those as this.
- `sign-export` SHALL refuse with `sign.exists` when the manifest or the
  signature already exists, and SHALL remove its manifest when `ssh-keygen`
  fails.
- `verify-export` SHALL check the signature with `ssh-keygen -Y verify` for
  the manifest's signer under the given signer list, recompute the bundle's
  size and SHA-256, and, with `--repo`, the profile's blob at the source
  commit. It reports `verified` only when the signature is valid and nothing
  changed, and otherwise exits refused with `sign.not_verified`.
- The signing time is not part of the manifest; a trusted signing time is
  separate work (engineering-assurance EA-293).

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-263-AC-1 | Signing a bundle with an ed25519 key writes a manifest naming the bundle digest, the full source commit and the profile blob, and a signature beside it. | Test |
| FR-263-AC-2 | With an unconfirmed client-supplied item not accepted, signing refuses naming `section:item` and writes nothing; an `--accept` naming no unconfirmed item is refused. | Test |
| FR-263-AC-3 | Verifying against a signer list holding the key reports `verified`, the signer and no change. | Test |
| FR-263-AC-4 | A changed bundle reports `changed: bundle`; a changed manifest fails the signature; both are `not_verified`. | Test |
| FR-263-AC-5 | A signer list without the key fails the signature, and signing again over existing outputs is refused. | Test |

## Constraints

Tests generate their own key; no real identity or key appears in the
repository. The tests need `ssh-keygen` (OpenSSH 8.1 or later) on `PATH`.
