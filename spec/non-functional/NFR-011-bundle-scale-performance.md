---
id: NFR-011
title: "Bundle-scale commands stay within a stated time budget"
type: NFR
quality_attribute: performance_efficiency
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-037"
    type: "constrains"
  - target: "ix://agent-ix/quoin/FR-032"
    type: "constrains"
---

# NFR-011: Bundle-scale commands stay within a stated time budget

## Statement

Every `quoin` command that walks a whole spec bundle SHALL complete within **5
seconds** on a bundle of 250 documents on ordinary developer hardware, and the
figure SHALL come from a measurement rather than an estimate.

## Scope

- Applies to: `quoin completeness`, `quoin advise`, `quoin evidence audit`,
  `quoin matrix` — the commands whose cost grows with bundle size. Quire's
  corpus contract determines the requirement and evidence documents selected
  for each caller-provided root. Policy files, catalog metadata and evidence-
  store records are separate inputs.
- For `quoin completeness`, the `--bundle` Markdown corpus remains a separate
  FR-037 input. Its intersection with documents in the returned snapshot reuses
  those contents; bundle-only Markdown files are handled by the completeness
  scanner and are outside NFR-011-M-2. This applies to the default bundle root
  and any non-default `--bundle` path.
- Operational context: a CI gate and an interactive terminal run.
- Excluded: `quire-rs` engine time, which the engine's own NFRs govern.

## Rationale

quoin has **no performance measurement of any kind** — no benchmark, no timing
assertion, no threshold anywhere in the repository. That was defensible while it
was a scaffolding tool run by hand. It is not now: `quoin evidence audit` and
`quoin completeness` are merge gates, and a gate people wait on is a gate people
route around.

The number is a **budget, not a prediction**. Its purpose is that a change making
a bundle walk an order of magnitude slower fails a test instead of being absorbed
as "CI got slower". 5s over 250 documents is roughly twice the current cost of the
most expensive command, which leaves headroom without licensing a regression.

Stating it also makes the cost model explicit: these commands are **O(documents)**
with a single pass, and any change that makes one O(documents × obligations) is a
design change, not a tuning question.

## Measurement and Evaluation

| Metric                                                        | Target | Threshold | Method |
| ------------------------------------------------------------- | ------ | --------- | ------ |
| Wall-clock for a bundle walk over 250 documents               | < 2s   | < 5s      | Test   |
| Quire `Spec` loader invocations per command invocation (NFR-011-M-2) | 1 | 1 | Test |

## Verification

A generated bundle of 250 documents is walked by each bundle-scale command, and
the elapsed time asserted against the threshold. For NFR-011-M-2, each command
invocation calls Quire's `Spec` loader once with the caller-provided document
root and reuses the returned `Spec` or snapshot across its consumers. Quire's
corpus contract owns file selection and enumeration for that root. The metric
counts Quoin loader invocations; it does not enumerate document paths or count
filesystem syscalls, bytes, or reads inside the `Spec::from_path` constructor.
Quoin makes no claim about that constructor's per-file filesystem behavior. A
zero-loader audit is not a corpus-independent exception.

The caller-provided roots are command-specific: `advise` uses its `--repo` and
`--module` roots; evidence audit uses the roots captured in `AuditOptions`;
matrix uses the roots from its shared audit assembly; completeness uses its
`--repo` and `--module` roots. Each command passes its document root to Quire;
Quire's corpus contract determines the selected document set. Evidence-store
records and matrix run observations are separate inputs.

Quoin's boundary is the public Quire `Spec` API: `Spec::from_path` constructs a
corpus and `Spec::documents()` exposes the selected loaded-document set.
NFR-011-M-2 guarantees one Quoin loader invocation for the caller-provided
document root, followed by reuse of that returned `Spec` or snapshot by command
consumers. Quire's corpus contract owns file selection and enumeration. Quoin
does not specify or test how many filesystem syscalls the Quire constructor
performs. Completeness returns its per-invocation snapshot to the CLI, which
also reuses it for the overlap with its `--bundle` corpus. Matrix passes one
Quire `Spec` to coverage and design-matrix computation. Advise passes the
selected snapshot from its coverage `Spec` load into property classification.
Evidence audit derives its obligations from its single coverage `Spec` load and
does not request a second document snapshot.

Tests assert that each command invokes its loader once for the caller-provided
roots and that command consumers reuse the returned `Spec` or snapshot. Matrix
asserts one `Spec` loader invocation for the caller's document root before
coverage and design-matrix computation. Advise passes the returned snapshot to
property classification; a focused test proves classification still works once
the selected source file has been removed. Evidence audit tests that it issues
one coverage request and no separate snapshot request. Quire owns document
selection and enumeration; these tests do not list fixture paths or observe
filesystem syscalls inside Quire's constructor. Tests fail if a command invokes
its loader more than once or a consumer reopens selected paths.

**Implementation status:** completeness reuses the selected snapshot, including
documents that overlap its `--bundle` corpus. Matrix loads one Quire `Spec` and
reuses it for coverage and design-matrix computation. Advise loads one Quire
`Spec` through coverage and passes the selected contents to property
classification, avoiding its prior per-document rereads. Evidence audit uses
one coverage load and consumes the derived obligations with store records. The
focused tests cover the caller root, one loader invocation, snapshot forwarding
and no-reopen behavior. The 250-document timing measurements remain open. The
gap is `agent-ix/quoin#133`.

## Dependencies

- **Upstream**: [FR-037](../functional/FR-037-declared-vocabulary-completeness.md),
  [FR-032](../functional/FR-032-evidence-auditor.md) — the bundle-scale commands.
- **Downstream**: [NFR-012](./NFR-012-ecosystem-compatibility.md), whose corpus-wide
  sweeps multiply this cost by the repository count.
