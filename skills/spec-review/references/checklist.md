# Requirements Review Checklist

## ID Format and Uniqueness
- [ ] All user stories use `US-XXX` format (3-digit).
- [ ] All functional requirements use `FR-XXX` format.
- [ ] Acceptance criteria use `{PARENT}-AC-N`.
- [ ] Options use `{PARENT}-OPT-{LETTER}`.
- [ ] Constraints use `{PARENT}-CON-N`.
- [ ] No duplicate IDs. IDs are sequential.

## User Story Quality
- [ ] Uses "As a/I want/So that" format.
- [ ] >= 2 acceptance criteria (Given/When/Then).
- [ ] Criteria are testable.
- [ ] Options document trade-offs.
- [ ] Constraints include rationale.
- [ ] Dependencies linked.
- [ ] Priority specified.
- [ ] User value focus (not implementation).

## Functional Requirement Quality
- [ ] Description clear/specific.
- [ ] Related US linked.
- [ ] Inputs defined (type, validation).
- [ ] Outputs defined (type).
- [ ] Behavior detailed.
- [ ] Options document impact.
- [ ] Constraints document rationale/validation.
- [ ] Error conditions documented (codes).
- [ ] Performance targets specific.
- [ ] Security addressed.
- [ ] Criteria verifiable.
- [ ] Dependencies documented.

## Criterion Coverage Quality
- [ ] Coverage: `quire matrix` shows no `untagged` criterion — every AC is carried by >= 1 test's trace tag.
- [ ] Option Permutation: All valid combinations have a criterion.
- [ ] Constraint Boundary: All boundaries have a criterion (min, max, over, under).
- [ ] Error Path: All error conditions have a criterion.
- [ ] State Transition: All transitions have a criterion (if applicable).
- [ ] Edge Case: Edge cases identified and stated as criteria.
- [ ] `Verification` cells name a method only, with no `TC-` id.

## Alignment

Mandatory in every review scope. For each thing the change decides, produces,
consumes or promises, answer:

1. What does it need to interface with? Name each counterpart and where it is.
2. What must agree: the meaning of values, outcomes and refusals, types and
   format, versions, ordering and limits.
3. How is that known? A shared definition, or a criterion backed by a test or
   comparison that would fail if the two drifted. Reading both and finding no
   difference is reported as exactly that; it is not proof.

Look for these counterparts: the same decision stated elsewhere (another route,
backend or input form); the producer of the input and the consumer of the
output; the checker; the upstream spec; stored or wire data written by other
versions; other repositories in the same dependency graph; and user-facing
commands and docs. Find them by searching for the name, link or value; a small
review scope stays small and does not read the whole spec tree to do it.

The spec change lists the counterparts. "None" says what was searched. Check the
list and look for a counterpart it misses. A counterpart that disagrees, with a
wrong result reachable, is a `high` finding. A counterpart with nothing that
would catch drift is `medium`.

- [ ] Counterparts are listed, and none is missing.
- [ ] Each rule is stated by one requirement. Others link to it in frontmatter relationships and do not restate it; a restatement that differs is a `high` finding.
- [ ] A rule that more than one route, backend, input form or checker applies names them all, and has a criterion that they agree.
- [ ] A checker is specified as independent of the producer's decision code, with a criterion that compares their answers on hand-derived expected values.
- [ ] Each outcome table covers the empty, undefined, limit-reached and boundary cases (strict and non-strict), so two implementers cannot choose differently.
- [ ] A mirrored requirement names its upstream owner; a conflict between them is a finding on the spec, not a choice for the code.

Cross-referencing, identifiers and boundary criteria are checked in their own
sections; do not repeat them here.

## Hash / Digest / Pin Antipattern (any hit is a `high` finding except the narrow identity-digest case)

**Mandatory in base, all, and subset reviews.** Mirror `/code-review`'s P0 rule
for unasked-for ceremony and file tracking: we have git; do not specify a second
file-tracking system. Review requirements, acceptance criteria, test cases, ADRs,
and implementation instructions before they become code.

Search for hash, digest, SHA, checksum, pin, manifest, ledger, provenance,
attestation, receipt, relocation, inventory, and recorded/reviewed revision uses;
a keyword alone is not a finding, but a requirement that instructs any of them is,
except for the identity-digest case below. For every violation, record a P0
finding with `Severity: high`, a FAIL verdict in the review summary, the exact
artifact/criterion references, and removal as the required correction. A valid
review document does not make a failing spec ready for implementation.

The sole exception is an **identity digest**: a canonical digest supplied or
verified only to bind a signed statement or proof to the exact content it
attests, when that identity binding is itself the feature. It must not serve as
a ledger, manifest, pin, version record, file-tracking index, or provenance
record. For example, it is allowed to verify that a signed in-toto statement's
subject `sha256` matches the exact artifact bytes it attests. It is not allowed
to store hashes for repository files in a manifest and compare them later to
track changes; that remains file tracking.

- [ ] No requirement, criterion, test case, ADR or instruction creates, keeps or checks a hash, digest, SHA, checksum, pin, checksum catalog, manifest, ledger, inventory, provenance record, attestation, receipt, relocation map, ID-block table or recorded/reviewed revision, except for the identity-digest case above.
- [ ] No test case counts or scans files, fixtures, versions, spec text or source text. Hashing exact content is allowed only for the identity-digest case above.
- [ ] No exact tool or toolchain version pinned in prose. Package versions live in `Cargo.toml` / `package.json` and their lockfiles only; a report may name the app version it ran.
- [ ] Existing use, another repo's format, or "a test needs it" is not a justification. No exception applies beyond the identity-digest case defined above; do not propose an "informational" carve-out or a replacement check.

## Cross-Referencing
- [ ] FR links to US.
- [ ] Test trace tags name AC ids, not `TC-` ids.
- [ ] Full IDs used.
- [ ] Links valid.
- [ ] Terminology consistent.
