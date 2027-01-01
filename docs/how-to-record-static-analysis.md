---
type: how-to
title: Record static analysis
description: Retain Clippy or SARIF findings, accept one by name, and see when the code has changed since.
---

# Record static analysis

Keep the results of a code analysis beside your tests: what it found, who accepted
which finding, and which version of the code it read.

## Before you start

You need Quoin, a Git repository and a suite in `spec/evidence/suites.md`, here
`SUITE-LINT`. Run the commands from the repository root.

## Say which files the analysis reads

Add the suite to `spec/evidence/footprints.yaml`. Without it, Quoin can't tell you
when a scan is about older code:

```yaml
protocol: quoin.evidence-footprint/v1
suites:
  SUITE-LINT: [src, Cargo.toml, Cargo.lock]
```

## Record a scan

For Rust:

```sh
cargo clippy --message-format=json -- --cap-lints warn > build/clippy.json
quoin evidence record --suite SUITE-LINT --tool "clippy 0.1.100" \
  --results build/clippy.json --discharges FR-001-AC-1
```

Give `--tool` the version that `cargo clippy --version` prints.

`--cap-lints warn` lets the run reach every crate. A run that stops at an error is
refused, because the crates after it were never checked.

For a tool that writes SARIF, such as Semgrep or CodeQL, use `--adapter sarif`.

## Accept a finding

Write who accepts it and why in `spec/evidence/scan-exceptions.yaml`, then record the
scan again. `git hash-object src/limit.rs` prints the `object`:

```yaml
protocol: quoin.scan-exceptions/v1
exceptions:
  - suite: SUITE-LINT
    rule: clippy::float_cmp
    path: src/limit.rs
    line: 5
    object: "3b18e512dba79e4c8300dd08aeb37f8e728b8dad"
    name: Robin Example
    reason: The limit is a whole number that a float holds exactly.
    date: 2026-12-01
```

The exception holds for this version of the file only. After a change the finding is
open again until somebody looks at it once more.

## Check

```sh
quoin evidence audit
```

A criterion with an open finding is not healthy, even if its tests pass. Neither is one
whose scan read other code than you have now: the answer names what changed.
