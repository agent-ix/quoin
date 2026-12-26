---
id: FR-116
title: "Positive owner qualification for Quire retained evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-030"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-093"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-078"
    type: "references"
---

# FR-116: Positive owner qualification for Quire retained evidence

## Description

For the opt-in retained-evidence path of quire-rs
[FR-078](ix://agent-ix/quire-rs/FR-078), Quoin SHALL decide whether one requested
verification act supplies positive evidence for one exact selected obligation
and its declared method. Inspection, Analysis, an executed gate and an executed
doctest can qualify without being source-symbol declarations.

This is the **normative owner contract**. `quoin_evidence::qualify` qualifies
Analysis, executed-gate, executed-doctest and manual Inspection acts and
reports a signed waiver as `waived`. A manual Analysis act has no producer
definition yet. No live positive qualification has been performed, so this
contract claims no performed verification act or discharged downstream
criterion. PLAT-1162's apparatus intake is a separate concern and does not
establish these premises.

The contract uses [FR-030](./FR-030-evidence-store.md)'s canonical store,
[FR-032](./FR-032-evidence-auditor.md)'s existing audit and
[FR-093](./FR-093-evidence-producer-trust.md)'s bounded reliance decision. An
accepted reliance decision or `AuditReport.healthy` alone is not a positive
qualification result. Neither recording a run nor declaring `evidenceKind`
establishes that an act occurred.

### Scope and existing record boundary

The qualification boundary is the Quoin-owned check consumed by the
`quoin_quire::evidence::qualify` bridge in quire-rs FR-078. Its premises below are
a typed owner input contract, **not new fields asserted to exist in
`RunRecord`, a new retained-record wire schema, or a second evidence store**.
The bridge consumes the same owner decision rather than implementing another
method/provenance checker in Quire.

FR-030's records currently carry no source commit, and FR-032 no longer compares
a persisted run commit with HEAD. This contract SHALL preserve that legacy
record and auditor behavior. Source revision and freshness for this additional
path SHALL instead be checked using correlated observations supplied at
qualification time. A store record alone cannot answer those questions.

The strict waiver policy is decided by quire-rs FR-078-AC-8: a waiver is the
`waived` cause, adds no claim, and is rejected by strict mode under
`WaiverPolicy::Reject`, the default. This contract decides positive
verification only.

### Admitted observation artifacts

The host admits four artifacts. A field copied from any of them into another
input establishes nothing.

| Artifact | Form | Admission |
|---|---|---|
| CI execution observation | An in-toto statement of predicate type `application/vnd.agent-ix.execution-observation.v1+json`, version 1, signed by the producing GitHub workflow over the files the job produced. The predicate states the job, the selected targets, each sub-invocation (argument vector, tool and version, features, non-secret environment, configuration sources, exit code and result) and each documentation example result. | Engineering-assurance `execution-observation-verify` authenticates the bundle and its subjects. The host then reads the live run attempt, job and triggering actor through `gh api` and refuses a contradiction. |
| Inspection attestation | `quoin.inspection-attestation/v1` JSON in the repository: per target the material examined, the questions and their `pass`/`fail` findings; the procedure; the recording tool; and a CI-not-applicable reason from `requires-human-judgement`, `external-material` or `physical-environment`. | The commit that introduced the file's exact bytes, verified by engineering-assurance `signature-verify` under the trusted signers file below. |
| Signed Inspection attestation | `quoin.inspection-attestation/v2` JSON in the repository: the members of v1, with exactly one target, and `performed_revision`, the full id of the commit at which the material was examined. | A Signet response committed beside the file as `<file>.signet`, verified as **Signed response** below states. |
| Waiver | `quoin.waiver/v1` JSON in the repository: obligation, exact target, approval reference and reason. | As for an Inspection attestation. |

**Trusted signers file.** One file is the trust root for every signature the host checks: `.engineering-assurance/allowed_signers`, read from the protected default branch at verification time, the file is created by `engineering-assurance release-setup` (EA-192) and is the default `ALLOWED_SIGNERS_PATH` that quoin's tag-attestation workflow passes to release verification (PLAT-2010). A file on a pull request branch or at the observed commit is never read, so a committer cannot admit their own key.

**Signed response.** The response admits a v2 file when all of these hold:

- its statement is a Signet `manual_attestation` whose criterion is the obligation id, one space and the result (`fail` when any finding fails, else `pass`), whose record is the file name, whose subject digest is the SHA-256 of the committed bytes of the file, and whose audience is `quoin.inspection:<owner>/<name>` of the repository being read, in lower case;
- Signet grades it `approved` against the receiver's public enrollment of its principal and primary key fingerprint;
- its validity window is open at the host clock, and
- its primary key is trusted for that principal and namespace by the trusted signers file.

The enrollments are the `.engineering-assurance/signet/*.json` files of the commit that supplies the trusted signers file, or the files the caller names with `--signet-signer` beside `--allowed-signers`. The response, the checkout and the commit that carries them choose none. Two enrollments with the same principal and fingerprint are refused as input. One that cannot be decoded is reported as unevaluated for a record that no other enrollment matches, and changes no other record.

An obligation id with a character outside ASCII letters, digits and `@._:/+-` is refused, because the signed text would not state it exactly. When the selection holds the id more than once, a passing v2 record for it is `unevaluated`.

A response that is absent or cannot be evaluated leaves the record `unevaluated`; one that is evaluated and does not hold leaves it `qualification-rejected`. The signature on the commit that carries a v2 file admits nobody, and a response beside a v1 file has no effect.

**Held target.** A v2 record with a failing finding, whose material is not shown to have changed, holds its target when its committed response cannot be evaluated by this host, when its response is approved but outside its validity window, or when its signer is admitted and its performed revision cannot be compared. No record qualifies a held target. Every other target is judged as if the record were absent, and the read continues.

**Authority rule.** The principals of the trusted signers file are the
organization owners. The actor of a manual record is the mapped signer of its
introducing commit, and of a v2 Inspection attestation the principal of its signed response. The actor of a CI gate or doctest act is the triggering
actor of the run when GitHub reports that actor as an active organization
owner. The actor of an Analysis act is the signer of the record (FR-184). An
admitted owner is authorized for every obligation in the selected inventory; no
input claims a scope.

**Reliance.** Each act kind needs its own FR-093 decision for its positive use:
`qualify-analysis-act`, `qualify-inspection-act`, `qualify-gate-act` and
`qualify-doctest-act`. The host counts a decision only when an admitted owner's
signed commit introduced it (FR-093-AC-10), where an admitted owner is a principal of the trusted signers file.
A `qualify-inspection-act` decision whose accepted context names `quoin.inspection-attestation/v1`, or whose input contract names the version `v1`, does not cover a v2 attestation, and one that names only `quoin.inspection-attestation/v2` does not cover a v1 attestation. One that names neither covers both. For each protocol the latest decision that covers it governs.

**Store discovery.** The host reads every `*.json` file under
`spec/evidence/inspections` and `spec/evidence/waivers`; the caller names none.
A file the checked-out commit holds that is missing or edited in the checkout
refuses the read, so a failing record cannot be left out. The same holds for a
`.signet` file under `spec/evidence/inspections`. With a signature
verifier, the host also walks the first-parent history of each store directory,
including `spec/evidence/trust`: a commit that removed or rewrote the bytes of an
admitted record, and that does not itself admit a signer, refuses the read unless
the checked-out commit holds those bytes again. For a v2 attestation and its response
the host judges each pair of contents that stood together on that history: a commit
that admits no signer and removed or rewrote either file of a pair whose response is
approved refuses the read, and one that did so to a failing pair that this host cannot
evaluate holds its target. A merge whose first parent never held the record, and a
force push, show no removal; the protected branch prevents both. A shallow checkout cannot show
that history, so no record in it admits a signer. A record of a protocol this
build does not read is `unevaluated`.

**Selected HEAD.** The selected source HEAD is the commit `git rev-parse HEAD`
reports for the checkout. A caller value that differs refuses the read.

**Gate and doctest acts.** A gate lane is `cargo clippy` with exactly the
arguments and features the definition states, `--locked` optionally, and exactly
`-- -D warnings`; a `RUSTFLAGS`-style variable may only deny warnings, and a
replaced compiler, a compiler wrapper or `CLIPPY_CONF_DIR` is refused. A gate or
doctest run comes from the declared workflow, started by a `push` of a `v*` tag. A doctest invocation is `cargo test --doc` with package, feature, target
directory and build-mode options only: no `--` arguments, no `--no-run` and no
configuration override. No environment variable may change what its harness
prints or runs. This holds for every doctest invocation, and every one passes.
The examples run without `RUSTC_BOOTSTRAP`. A `compile_fail` example qualifies
only when the toolchain compared its declared error code: every run used a
nightly toolchain, or a separate `doctest-error-codes` invocation of the same
command under `RUSTC_BOOTSTRAP=1` ran.

**Current manual act.** An Inspection's performed revision is its introducing
commit. For a v2 attestation it is the signed `performed_revision`, which must be
an ancestor of the selected HEAD. It stays current while every material path of the target existed at
that commit, is unchanged at the selected HEAD and has no uncommitted change or
untracked file.

**Host git reads.** Local state does not change what the host reads for a trust
decision. Git runs without user or system configuration, replacement refs, graft
files, a filesystem monitor or a signature program the repository names; only the
caller's `safe.directory` entries are carried over. The
checkout must be the root of its work tree: a subdirectory, or a work tree moved
by `core.worktree`, admits no record and leaves currency unevaluated. A tracked
file is compared by the bytes and executable bit on disk and by the index against
HEAD, never by git's stat cache or a clean filter. Any assume-unchanged or
skip-worktree index entry leaves currency unevaluated. Only a committed, unedited
`.gitignore` keeps an untracked file from making material stale;
`.git/info/exclude`, `core.excludesFile` and an uncommitted `.gitignore` hide
nothing. Filtered content differs from its commit, and for Inspection currency
so do converted line endings. The other reads that compare a checkout with its
commit (manual record discovery, measurement tamper facts, source state,
campaign sources and sign-off) read CRLF as LF in a text file whose committed
attributes or `core.autocrlf` convert line endings, and run no filter program.
A committed manual record is attributed and parsed as its committed bytes.

`quoin observe exec` and `quoin observe doctest` run one sub-invocation and
journal what was observed. `quoin observe results` writes the run results of the observed examples,
each with its own outcome and the criteria its hidden `# // trace:` line names.
`quoin observe seal` selects its targets from the criteria that results name,
resolved through the FR-078 `SelectedInventory` (an id no selected row states is
`invalid-target`, one several rows state is `ambiguous-target`, and either, or no
criterion at all, refuses the seal), and writes the predicate and the SHA-256
checksum file the workflow attests. They authenticate nothing. A tool is
identified after its invocation. Only a known tool is asked for `--version`,
`filament-analyze` among them; a report never identifies the program that wrote
it. A `filament-analyze` that answers no version keeps its result with an empty
version. Any other invocation that cannot be identified, and one that cannot
start, is journalled with result `error`. `observe doctest` runs the examples
with `RUSTC_BOOTSTRAP` removed; when a `compile_fail` example exists it runs the
command a second time under `RUSTC_BOOTSTRAP=1`, journals it as
`doctest-error-codes`, takes the outcome of each passing `compile_fail` example
from that run and fails when it is not `ok`.

## Inputs

The Quoin qualification boundary SHALL receive these original owner inputs for
each requested act. The table specifies semantic members of the typed
input, not an existing JSON envelope or permission to place arbitrary keys in
`RunEntry.config`.

| Input | Required meaning |
|---|---|
| Selected target | The owner-issued `SelectedInventory` and exact requested target supplied by quire-rs FR-078, including its `CriterionIdentity`, origin, exact requested target and declared method. Selection equality includes the selected corpus identity and the selected target identity; a flat rendered criterion ID alone is insufficient when distinct source/document/origin rows share that ID. |
| Original audit premises | The original `AuditInput`, canonical `RunRecord` and `Binding` observations, method catalog and original record/run/entry locators from the owner read boundary. The bridge invokes the shared audit itself as quire-rs FR-078 specifies; a supplied `healthy` flag or precomputed pass list is insufficient. |
| Producer definition | A Quoin-owner-approved definition identity/version describing the allowed declared-method/act-kind pair, required verification acts, required result semantics, permitted target scope, actual tool/configuration premises and required CI or manual association. A suite or command name alone is not this definition. |
| Bounded reliance | The original FR-093 decision and current observation for the exact intended producer use, including accountable owner, permitted downstream decisions, validation evidence and accepted limitations. The requested positive use must be permitted, not merely another advisory use of the producer. |
| Actor authority | The actual performer or accountable attester identity, its owner-authorized scope for the requested obligation/method, and the host's authority-admission reference. A name copied into a record does not establish authority. |
| Performed-act observation | The actual completed act, its original result, performed-at time, material/scope examined, required invocation identities and their results, correlated with the selected canonical record and entry. A transcribed claim that an act passed is not an observation of that act. |
| Source context | The repository/selection context, the source revision actually examined or executed, and the actual source HEAD selected for this qualification call, supplied by the owner host. A current HEAD observation is not a substitute for the performed revision. |
| Tool and configuration context | The actual producer and exact tool version, adapter identity when used, and effective non-secret configuration facts required by the producer definition: configuration reference, arguments, feature selections and relevant environment facts. A repeated configuration label does not establish equal effective configuration. Manual acts identify the actual inspection/analysis procedure and the recording tool/version. |
| Execution association | Either the exact CI system/project/run/attempt/job and workflow/step or invocation association, or an explicit manual association permitted by the producer definition, with an accountable per-target attestation and the reason CI is not applicable. |
| Current observation | The caller-supplied observation time, current owner decision/context and the newest selected store observations needed to detect invalidation, supersession, absence or conflicting reads. Any owner-required time validity rule is explicit in the producer definition; no built-in age allowance is inferred. |

The host owns the authentication and admission of actual CI/manual observations
and actor authority. The qualifier SHALL distinguish those admitted observations
from transcribed fields and unobserved premises. It SHALL retain their owner
references so a consumer can identify the authority and observation on which a
decision relies. Quoin's comparison of supplied data does not authenticate a
person, prove an external CI service truthful, or make an untrusted host
trustworthy. That residual reliance is explicit and bounded by FR-093; shape
validation and matching strings alone cannot establish it.

## Outputs

For each exact requested target and method, Quoin SHALL return either a positive
qualification decision with its original record/entry locators and evaluated
premises, or a non-qualified result with all applicable causes. A positive
decision SHALL retain the producer-definition identity, bounded-decision and
authority references, actor, performed/current source revisions, actual
tool/configuration context, execution association and observation/freshness
basis. It is a use-specific decision, not a producer certificate.

The owner results SHALL preserve the following distinctions for quire-rs FR-078's
consumer mapping. Cause details name the unanswered or mismatched premise and
the available target/record/invocation locus. An absent record has no invented
record locator or producer outcome.

| Result/category | Meaning |
|---|---|
| Qualified passing act | Every required owner premise is positively evaluated and the original required act results passed. |
| `failed` | A required performed act reported failure. |
| `errored` | A required act or its producer reported an error. |
| `skipped` | A required act was skipped; it is not a waiver. |
| `absent` | A requested retained record or required act result is absent. |
| `unevaluated` | A required premise or authoritative observation is unavailable or was not evaluated; an unknown owner contract is not an accepted default. |
| `wrong-revision` | The actually performed source revision does not match the actual selected source HEAD/context required for this act. |
| `selection-mismatch` | The supplied audit, record association or admitted owner context identifies a different FR-078 selected corpus or target identity than the requested `SelectedInventory` target. The cause identifies the requested target and the available conflicting locus; it is distinct from `record-conflict`, which means observations for one selection contradict each other. |
| `stale` | Owner revalidation/time validity or newer selected evidence invalidates the earlier reliance. Original failed/error outcomes remain visible as well. |
| `invalid-target` / `ambiguous-target` | The requested target is not in the owner selection, or distinct owner targets cannot be resolved unambiguously. |
| `record-conflict` | Required owner observations contradict each other or cannot be correlated to one consistent selected record/read. |
| `qualification-rejected` | An evaluated premise refuses the method/act pairing, actor authority, bounded use, producer definition/version, tool/configuration or required execution association. |

The qualifier SHALL order results by the owner selection's target order, then
original record/entry locus and cause category, with stable premise identity
within a category. It SHALL retain all applicable causes rather than replace a
failed, stale or unavailable act with one generic unbacked result. Existing
FR-032 finding precedence remains unchanged; this result also carries the
additional owner-premise causes.

## Behavior

### Exact correlation and bounded authority

The qualifier SHALL correlate the producer definition, actor authority,
performed-act observation, source context, tool/configuration facts and
execution association with the **same selected canonical record and entry** and
the **same exact obligation and declared method**. Matching only a suite name,
timestamp, `evidenceKind`, command string or current HEAD is insufficient. A
passing unrelated CI job cannot make an older record current. Missing
correlation is unevaluated; contradictory correlations are record-conflict.

The qualifier SHALL preserve the authored method. The performed act kind and
the declared verification method are distinct: an Analysis obligation can
require an executed gate, and a catalog-declared method can require doctests.
The producer definition specifies the compatible pair. Quoin SHALL NOT relabel
an Analysis or Inspection obligation as Test to obtain a convenient binding.

When the original audit does not establish healthy evidence, the qualifier
SHALL retain the audit's original failure/unevaluated details without granting
positive qualification. When the catalog or a required owner premise is absent,
skipping that check in the legacy audit SHALL NOT constitute a positive answer
on this opt-in path.

An accepted or accepted-with-limitations FR-093 assessment is necessary but not
sufficient. The qualifier SHALL require a currently observed bounded use that
permits the requested downstream decision. A limitation that excludes a
required act or requested target cannot be treated as an accepted exception.
Unobserved, invalidated and not-accepted reliance cannot produce a positive
decision. The additional method, source, actor and execution premises in this
contract remain mandatory even if an FR-093 optional trigger did not ask them.

One performed act may supply evidence for several explicitly examined targets,
but the qualifier SHALL issue a separate per-target decision with the
corresponding observation for each. It SHALL NOT extend an accepted decision to
every Inspection row, a sibling criterion or a shared test-case reference.
FR-030's legacy indirect binding rules remain unchanged; they do not by
themselves establish these positive per-target observations.

### Evidence required for each act kind

| Act kind | Positive observation required |
|---|---|
| Inspection | An actual completed inspection report identifies the exact target, material at the performed revision, performer/attester, applicable inspection questions and their per-target passing findings. Manual association requires owner-authorized scope and an explicit reason CI is not applicable. A schema-valid inspections table or a transcribed `pass` alone is insufficient. |
| Analysis | An actual completed analysis identifies the target, method/procedure, inputs, result and every act required by its producer definition. A gate-shaped Analysis such as IR FR-038-AC-195 requires observations of **both** warnings-denied Clippy lanes, their actual arguments/features and results, and their association with the required CI `make lint` execution. A one-lane run or a command merely present in a Makefile cannot qualify the whole act. A permitted manual analysis uses the same per-target authority/attestation rule as manual Inspection. |
| Executed gate | Actual invocation observations identify the gate procedure at the performed revision, each required sub-invocation, effective configuration, exit/result semantics and correlated CI run/attempt/job. A zero exit that masks a failed required sub-invocation does not establish a passing gate. |
| Executed doctest | Actual harness output identifies the selected documentation example/target, execution mode, required cases and passing results under the observed tool/configuration. Discovery, compilation-only/`no-run`, ignored or skipped examples do not establish execution. A failed or errored example keeps its original outcome. A declared `compile_fail` example is the exception: its expected compiler refusal is the passing act, while a successful compilation or a refusal with a different declared error code is failed. |

For a definition requiring CI, the qualifier SHALL require the actual run,
attempt, job and invocation association; an arbitrary URL or unrelated green
job is insufficient. For a definition permitting a manual act, the qualifier
SHALL require the accountable per-target attestation and the explicit
not-applicable reason instead of inventing a CI run. A manual reason cannot
excuse a definition's required CI execution.

### Freshness at qualification time

The qualifier SHALL compare the performed revision from the correlated act
observation with the actual selected source HEAD supplied by the host. It SHALL
report a mismatch as wrong-revision and a missing/unanswered performed revision
as unevaluated. Supplying the current HEAD next to an unrelated old record
cannot satisfy this check. These are read-time premises of this opt-in use, not
restored commit fields, tool-revision pins or digest requirements in FR-030.

The qualifier SHALL evaluate the producer definition's current observation and
owner-required validity conditions using the caller-supplied time and facts.
It SHALL reject expired or invalidated reliance as stale, preserve a missing
observation as unevaluated and reject an internally contradictory time/context
as record-conflict. A recent timestamp alone does not establish freshness.

The qualifier SHALL use the newest selected canonical observations under
FR-030/FR-032. A newer failed or errored act SHALL prevent reuse of an older
passing act for that same required evidence; its original outcome and the
applicable stale cause remain visible. A changed or contradictory record/read
association cannot be resolved by choosing whichever positive record was
visited first. Qualification SHALL NOT write or repair the store to obtain a
pass.

### Trusted producers and criterion map

**CI producer.** CI is not always on. The only trusted producer of a CI
execution observation is the GitHub Actions workflow
`.github/workflows/evidence-observation.yml` of this repository, started by a
push of a `v*` tag.
It runs `quoin observe exec`, `quoin observe doctest` and `quoin observe seal`,
and signs the predicate with `actions/attest` (GitHub OIDC and Sigstore keyless
signing). Authentication is the signing certificate's workflow identity: the
issuer, repository, workflow path and ref that engineering-assurance
`execution-observation-verify` (engineering-assurance FR-092) reads from the
certificate, never a field of the predicate. Engineering-assurance owns that
verifier. Quoin owns the workflow and the consumer
(`quoin-cli`'s CI collector).

The observed ref is always a tag ref: every qualifying run's certificate ref is `refs/tags/v*`. Any branch ref, including `main`, and any pull request ref qualifies nothing. `.engineering-assurance/workflow-identities.json` lists the `execution_observer` entry with `event` `push` and `source_ref_prefix` `refs/tags/v` (engineering-assurance FR-064), and the host (`qualify/premises.rs`) accepts only a `refs/tags/v` ref.

**Binding.** Identity facts come from the signing certificate and the live run read, never from the predicate: repository, workflow path, ref, commit, run id and run attempt (certificate), and the triggering actor and its organization-owner status (live run). The job and each invocation identifier come from the signed predicate and are checked against the live run (`ci_collector.rs`); the certificate carries no job. Content facts come from the signed predicate, trusted because the signature binds them to the certificate identity: the selected targets (exact `CriterionIdentity`) and method; each sub-invocation's tool and version, argument vector, features, non-secret environment, effective-configuration source, exit code and result, in execution order; and, for a doctest, each example's name, mode and outcome. The certificate commit must equal the performed revision.

**Manual producer.** An Inspection (and a permitted manual Analysis) is attested
by an owner's SSH signature. For a `quoin.inspection-attestation/v1` file it is the
signature on the commit that introduced the file, made with the hardware FIDO key
that also signs release tags. For a `quoin.inspection-attestation/v2` file it is a
Signet signed response over the file. Signet also has software keys; the admission
reference names the response digest, the key fingerprint and the enrolled signer
mode, so a consumer sees which kind of key signed. An owner who accepts hardware
keys only lists no software key. Both are checked against the trusted signers
file. The signer is the attester and the authentication method is `ssh-signature`.

**Signature request.** `quoin evidence request-signature` writes the Signet request
for one v2 attestation that HEAD holds. It prints the obligation, method, result,
performed revision, procedure, material and every question, finding and note, and
the subject digest. It signs nothing, admits nobody and writes no store file. It
refuses, before anybody signs, a file the verifier would not accept: another
protocol, uncommitted or edited bytes, no question or no material, an obligation id
the signed text cannot state, a performed revision that is not in the history of
the protected default branch and of HEAD, or material that differs between that
revision, HEAD and the checkout. It replaces no file. The request uses the Signet
`summary64_v2` text when it fits and `full_v2` with a warning when it does not.

**Closing a monitoring violation.** A target of an Inspection attestation whose
material lists files of monitoring sessions
([FR-280](./FR-280-run-and-record-a-monitoring-session.md)) and nothing else is a closing target. It closes the violations of
the sessions it lists when it is admitted by the same signature and the same
trusted signers file, the listed files are unchanged, it has at least one
question, every finding is `pass`, and every finding has a note that is not
empty. Otherwise it closes nothing, and the audit says why. In each case it
qualifies nothing: for that target it yields no `qualified-record` and no
non-qualified cause. A target whose material lists any other file is an ordinary
inspection, is judged as before, and closes nothing.

**Monitoring sessions of a criterion.** A monitoring session is no act of this
requirement. Its run SHALL qualify nothing. While the monitoring sessions of a
criterion keep it from being healthy under FR-280, no act SHALL qualify the
criterion, whatever its declared method is: the result is `unevaluated` with the
`FR-032 audit` premise, and names the sessions. Otherwise their runs add no
cause, and the acts are judged as if the sessions were absent.
The state comes from the function that the FR-032 audit uses.

**Selected targets.** The inventory is the FR-078 `SelectedInventory` that the
caller supplies. `quoin_quire::evidence` resolves the requested target against
it: no match is `invalid-target`, several rows with the same rendered ID and no
exact identity match is `ambiguous-target`, and a different identity is
`selection-mismatch`. Each keeps the requested ID and original locator. No second
inventory or resolver exists. The workspace members that a doctest or gate invocation covers come from `cargo metadata` at the observed commit (FR-116-AC-26).

**Refusal.** An observation that is missing, unverifiable, from another ref,
run, attempt, job, commit or actor, or that contradicts another observation of
the same selection, qualifies nothing. Absent or unreadable premises are
`unevaluated`; contradictory ones are `record-conflict`; an evaluated premise
that disagrees with the producer definition is `qualification-rejected`. No
observation is invented for a run that did not occur.

| Criterion | Observable field | Negative case |
|---|---|---|
| FR-116-AC-2 | Signer of the introducing commit, or of the signed response for v2; per-target findings (`pass`/`fail`); CI-not-applicable reason (`requires-human-judgement`, `external-material`, `physical-environment`) | A recorded actor name with no allowed-signers signature, a transcribed pass, a missing reason or one outside the three values is not qualified |
| FR-116-AC-3 | The ordered sub-invocations of the lint job: each `cargo clippy` lane's arguments, features, exit code and result, and the job it ran in | One lane, a missing feature or argument, an unexecuted lane or a failed lane is not qualified |
| FR-116-AC-4 | One journalled sub-invocation per required step with its own exit code, result and configuration source | A zero aggregate exit with a failing or missing sub-invocation is not qualified |
| FR-116-AC-5 | Per selected example: `mode` (`run`, `compile_fail`, `no_run`, `ignored`, `discovered`) and `outcome` (`ok`, `failed`, `ignored`, `error`, `not_run`) in the predicate | A `discovered` or `no_run` example, an `ignored` outcome, a skipped example, a `failed` or `error` outcome each keeps its own value and does not qualify; a `compile_fail` example that compiled, or was refused with a different error code, is `failed` |
| FR-116-AC-9 | Certificate run id, run attempt, workflow path and ref; predicate job and invocation identifier checked against the live run | A different run, attempt, job, workflow or invocation is refused; a manual record never replaces a required CI observation |
| FR-116-AC-13 | Result cause (`failed`, `errored`, `skipped`, `absent`, `unevaluated`, `wrong-revision`, `selection-mismatch`, `stale`, `invalid-target`, `ambiguous-target`, `record-conflict`, `qualification-rejected`) with requested ID and original locator, in owner selection order, then record/entry locus and cause category | A target absent from the selection is `invalid-target`; same-ID rows without an exact identity match are `ambiguous-target`; each other cause stays its own value, and no cause collapses into a generic gap or reorders between runs |
| FR-116-AC-17 | The qualification status and cause for a `quoin.waiver/v1` record: `waived` when the introducing commit admits a signer, `unevaluated` when it does not (quire-rs FR-078-AC-8) | A waiver-shaped input has no positive qualification status and no claim, and its status is never Pass, Skip, Fail or absent |

### Consumer and waiver boundary

Only Quoin's evaluated owner result supplies these premises to the
quire-rs FR-078 bridge; a Quire-local configuration map, source tag or reconstructed
pass list cannot stand in for it. The bridge's owner-neutral projection retains
the original selected target and locators without manufacturing a
`SymbolGraph` node or source binder. A positive decision supplies no blanket
strict-coverage pass: the consumer still evaluates inventory completeness,
other requested acts and its inherited strict premises.

The qualifier SHALL NOT interpret a waiver as a passing verification act, and
SHALL NOT map it silently to Pass, Skip, Fail or absence. The strict waiver
policy is decided by quire-rs FR-078-AC-8: an owner-recognized waiver is the
`waived` cause, adds no claim, and is rejected by strict mode under
`WaiverPolicy::Reject`, the default. A waiver whose introducing commit admits
no signer is `unevaluated`. A file with an unknown protocol is refused as input.

## Constraints

| ID | Constraint | Type | Validation |
|----|------------|------|------------|
| FR-116-CON-1 | The qualification computation SHALL be a pure reader of supplied owner inputs, with no clock read, filesystem/network lookup, producer execution or store mutation inside it. The host assembles observations. | Architecture | Inspection |
| FR-116-CON-2 | The new opt-in path SHALL preserve FR-030 record formats, FR-032 legacy audit behavior and FR-115 legacy matrix semantics without adding a second store, persisted commit/digest gate or global producer badge. | Architecture | Inspection |
| FR-116-CON-3 | The owner result SHALL expose its conditional reliance on admitted host observations and bounded authority, identifying field presence, transcription and matching identity strings as insufficient to establish external authenticity. | Design | Inspection |

## Acceptance Criteria

The criteria below are obligations. This contract claims no live positive
qualification and no current downstream discharge.

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-116-AC-1 | A passing act with the complete admitted owner context qualifies only its exact requested selected target/method, retaining original record/entry locators and every evaluated authority, source, tool/configuration and execution premise. | Test |
| FR-116-AC-2 | A completed manual Inspection with authorized per-target findings and an allowed explicit CI-not-applicable reason can qualify; a valid inspections table, recorded actor name, transcribed pass or missing attestation cannot. | Test |
| FR-116-AC-3 | The Analysis producer definition for IR FR-038-AC-195 requires actual observations of both warning-denied Clippy lanes and their required CI gate association; one lane, a missing feature/argument, an unexecuted command or a failed lane does not qualify it, and its method remains Analysis. | Test |
| FR-116-AC-4 | A gate qualifies only when every required sub-invocation and result is observed under its effective configuration; a masked failing sub-invocation is not accepted from the aggregate zero exit. | Test |
| FR-116-AC-5 | A doctest qualifies from actual passing execution of the required selected examples; discovery-only, no-run, ignored, skipped, failed and errored controls retain their distinct non-qualified outcomes. For a declared `compile_fail` doctest, the expected compiler refusal is the passing act. A successful compilation is failed, and so is a refusal with a different declared error code. A refusal is never success for any other act. | Test |
| FR-116-AC-6 | Missing authority is unevaluated; evaluated authority excluding the target/method/use is qualification-rejected. An accepted advisory use or limitation excluding the required act grants no positive verification decision. | Test |
| FR-116-AC-7 | A mismatched performed revision is wrong-revision, an unavailable performed revision is unevaluated, and a current HEAD paired with an unrelated historical record cannot make it current. No persisted run commit is introduced. | Test |
| FR-116-AC-8 | A record, source/tool observation or execution witness belonging to a different selection, record/entry, obligation or method cannot qualify the requested act; missing correlation is unevaluated, a different selection is selection-mismatch, and contradictory correlations are record-conflict. | Test |
| FR-116-AC-9 | A definition requiring CI refuses a mismatched run/attempt/job/workflow/invocation association; a manual exception cannot replace required CI, while an allowed manual act retains its real attester and explicit not-applicable reason without an invented run. | Test |
| FR-116-AC-10 | The actual tool/version, adapter when required and effective configuration must match the bounded producer definition; a reused configuration name with different required arguments/features is rejected, and missing observations remain unevaluated. | Test |
| FR-116-AC-11 | The declared method/act-kind pair is checked through its original catalog and owner definition; absent catalog/premises do not become acceptance, unknown or incompatible evaluated methods are rejected, and `evidenceKind` alone grants nothing. | Test |
| FR-116-AC-12 | Invalidated/expired owner context is stale; absent observation is unevaluated; a newer failed/error canonical observation prevents an older passing act from qualifying while retaining both original outcome and owner freshness detail. | Test |
| FR-116-AC-13 | Failed, errored, skipped, absent, unevaluated, wrong-revision, selection-mismatch, stale, invalid-target, ambiguous-target, record-conflict and qualification-rejected causes retain their original target/available locator and stable deterministic ordering; applicable causes are not collapsed to one generic gap. | Test |
| FR-116-AC-14 | Two owner targets with a shared rendered ID are not collapsed; unknown or ambiguous targets cannot qualify, and a shared suite/test-case reference does not grant a sibling target a decision without its own observed act. | Test |
| FR-116-AC-15 | A genuine healthy audit with no positive owner premises, or a matching FR-093 reliance assessment alone, does not qualify an act; the bridge consumes the owner result rather than a precomputed healthy flag or a second checker. | Test |
| FR-116-AC-16 | Accepted retained claims create no source symbols/binders or copied store records; legacy no-evidence audit/matrix behavior and the original canonical store formats remain unchanged. | Test |
| FR-116-AC-17 | A waiver produces no positive qualification and no claim, and remains distinct from Pass, Skip, Fail and absence. A waiver admitted through its signed introducing commit is the `waived` cause (quire-rs FR-078-AC-8, rejected under `WaiverPolicy::Reject`, the default); one that admits no signer is `unevaluated`. | Test |
| FR-116-AC-18 | The result exposes the host-admission and bounded authority basis for every positive decision; an unadmitted self-asserted context cannot obtain a positive decision merely by copying the expected field values. | Test |
| FR-116-AC-19 | Given two FR-078 selected targets with the same rendered criterion ID but different source/document/origin identity, qualifying a record or admitted owner observation for one against the other returns `selection-mismatch` for the requested target and no positive decision; the matching-identity control retains the existing result. | Test |
| FR-116-AC-20 | `quoin observe` journals each sub-invocation's argument vector, tool, exit code and result, records an invocation it cannot identify or start as an error (a `filament-analyze` with no version keeps its result and an empty version), never runs an unknown program to learn its version, takes no identity from a report, and exits non-zero for one that does not pass; `seal` writes the predicate with every journalled invocation and one SHA-256 checksum line per store-relative subject, and refuses a subject outside the store. `observe results` keeps each example's own outcome, and `seal` takes its targets only from the criteria the results name, refusing an unselected id or no id. | Test |
| FR-116-AC-21 | With a signature verifier, a store read is refused when a commit that admits no signer removed or rewrote the bytes of an admitted trust decision, Inspection attestation or waiver and the checkout does not hold them again; removal of an unsigned record, and removal by an admitted signer, are not refused. AC-35 states the rule for a v2 attestation. | Test |
| FR-116-AC-22 | A replacement ref, graft file or repository signature program changes neither the commit that introduced a record nor an Inspection's material comparison. A filesystem monitor, clean filter, trusted stat cache, ignored file mode or staged change does not make edited material current. An assume-unchanged or skip-worktree index entry, a subdirectory or a work tree moved by `core.worktree` leaves currency unevaluated. An untracked material file is stale unless a committed, unedited `.gitignore` ignores it. A converted line ending makes Inspection material stale, and is no change to a manual record, measurement collection, source state or campaign source. | Test |
| FR-116-AC-23 | A CI observation qualifies only when its certificate names the `evidence-observation.yml` workflow of this repository at a `refs/tags/v*` ref (a tag push; a dispatch run qualifies nothing) and the run, attempt, job, commit and triggering owner match the live run; the same workflow at a branch ref including `main`, a pull request ref, another workflow, or an observation with no verified certificate qualifies nothing. | Test |
| FR-116-AC-24 | A `quoin.inspection-attestation/v1` Inspection qualifies only when the introducing commit's SSH signature verifies against `.engineering-assurance/allowed_signers` read from the commit the GitHub API reports for the protected default branch (present in the checkout; never a local or remote-tracking ref); an unsigned commit, an unlisted key, a key added only on a pull request branch or the observed commit, or a signature from a commit that is not the file's introducing commit does not. | Test |
| FR-116-AC-25 | A contradictory pair of observations for one selection is `record-conflict`, and a missing run or doctest invocation is `unevaluated`, while a missing lane or example stays `absent` with an `unevaluated` reliance refusal beside it; neither is replaced by an aggregate pass. | Test |
| FR-116-AC-26 | The workspace members a doctest or gate observation covers are those of `cargo metadata` at the observed commit; an observed package outside that set, or a member of the set with no observation, does not qualify. `--workspace` and `--all` cover every member; `-p` and `--exclude` select and remove packages by name; `--manifest-path` covers none unless `--workspace` or `--all` is also given. A cargo invocation with no package selection covers no package: cargo selects the default package by working directory (a root package, or the `default-members` `cargo metadata` reports, only from the workspace root), and an observation does not record where it ran, so a run must pass `--workspace`, `--all` or `-p`. | Test |
| FR-116-AC-27 | A target whose material lists session files only gives its criterion neither a `qualified-record` nor a non-qualified cause, whatever the declared method of the criterion is and whether or not it closes a violation. With a failing finding, an empty note or no question it closes none. An attestation for the same criterion that lists a session file beside another file, or no session file, is qualified as before and closes nothing. | Test |
| FR-116-AC-28 | A criterion with a qualifying act, once for each of the methods `Analysis`, `Inspection` and `Test`, has no `qualified-record` while a monitoring session for it recorded an open violation, is not accepted, or is the newest and does not support the criterion or is behind a hole. Its cause is `unevaluated` and names the session. `quoin matrix` and `quoin formal-rules coverage` show the same. With every suite of sessions in a good state the act qualifies as it does without sessions, and a session alone never qualifies. | Test |
| FR-116-AC-29 | A v2 attestation whose committed response is approved for an enrolled signer that the trusted signers file lists is admitted when an unsigned commit carries it, and its admission reference names the response digest, key fingerprint and signer mode. The old and the new key of one principal are both admitted. A v1 file is judged by its introducing commit alone, with or without a response beside it, and a store with no v2 file is read the same with and without Signet enrollments. | Test |
| FR-116-AC-30 | An absent, uncommitted, malformed or altered response, an unknown signer, a key that only the enrollment or only the trusted signers file holds, a namespace the trusted signers file does not permit, an enrollment added only on a branch, and any changed member of the attestation admit nobody. | Test |
| FR-116-AC-31 | A response for another purpose, repository, record, obligation or result, a response moved to another record, and an obligation id outside the permitted characters admit nobody. A passing v2 record for an id that several selected rows state is `unevaluated`. | Test |
| FR-116-AC-32 | The signed performed revision governs the currency of a v2 attestation: material changed after it is `wrong-revision` even when it changed before the attestation was committed, and a revision that is not a full commit id in the history of HEAD is `unevaluated`. | Test |
| FR-116-AC-33 | A response with no expiry is admitted at any later clock. One past its expiry or issued after the host clock admits nobody. | Test |
| FR-116-AC-34 | A failing v2 record whose response this host cannot evaluate (no trust option, no enrollment, no `ssh-keygen`, one that does not know the key type), whose response is outside its window, or whose admitted performed revision is not in the history of HEAD holds its own target: an older passing record does not qualify it. The read succeeds and no other target changes. A passing record in the same state is `unevaluated`, holds nothing, and an undecodable enrollment changes only records that no other enrollment matches. | Test |
| FR-116-AC-35 | The read is refused when the checkout misses or edited a `.signet` file that HEAD holds, and when a commit that admits no signer removed or rewrote either file of an approved pair, also when later commits added and removed the files one at a time. It is not refused when HEAD holds the pair again, when an admitted signer made the commit, or for a pair that is not approved; a removed failing pair that cannot be evaluated holds its target. | Test |
| FR-116-AC-36 | `quoin evidence request-signature` writes a request whose signed response the read admits, prints what is signed with control characters escaped, changes no store file and replaces no file. It refuses each input named in **Signature request**, and warns when the text does not fit a signing helper. | Test |
| FR-116-AC-37 | A `qualify-inspection-act` decision that names the v1 protocol or version does not cover a v2 attestation; one that names neither protocol covers both, and one that names only v2 leaves v1 as it was. | Test |

## Dependencies

- **Upstream**: [FR-030](./FR-030-evidence-store.md) for original canonical records and locators; [FR-032](./FR-032-evidence-auditor.md) for the existing shared audit; [FR-093](./FR-093-evidence-producer-trust.md) for bounded owner reliance and invalidation; the original method catalog and the caller's admitted CI/manual/source observations.
- **Downstream**: quire-rs [FR-078](ix://agent-ix/quire-rs/FR-078) / PLAT-1160's planned bridge and neutral backing projection; IR-1006 method-consumer qualification; the affected IR/RT Inspection and Analysis rows. [FR-115](./FR-115-evidence-backed-test-matrix.md)'s existing join is not itself this opt-in owner qualification.
- **Signed responses**: the `ix-signet` library owns the statement, enrollment and grading rules (Signet FR-001, FR-014, FR-017) and verifies with the `ssh-keygen` that is first on `PATH`.
- **Separate**: PLAT-1162's evidence-gate apparatus intake does not supply this contract. The strict waiver policy is decided by quire-rs FR-078-AC-8 (`waived` cause, no claim, rejected under `WaiverPolicy::Reject`, the default).
- **Producer**: engineering-assurance [FR-064](ix://agent-ix/engineering-assurance/FR-064) and [FR-092](ix://agent-ix/engineering-assurance/FR-092) own the workflow-identity policy and `execution-observation-verify`. The policy entry for `execution_observer` uses the `source_ref_prefix` form `refs/tags/v`. Quoin owns `.github/workflows/evidence-observation.yml` and its consumer.
