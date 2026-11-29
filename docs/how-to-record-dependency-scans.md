---
type: how-to
title: Record advisory and license scans
description: Retain cargo-audit and cargo-deny output and check SBOM licenses against your own policy.
---

# Record advisory and license scans

Retain the output of your dependency scans, so the inventory report shows each
component's advisories and license findings.

## Before you start

You need Quoin, the default modules (`quoin module ensure-defaults`), a Git
repository and an SBOM in CycloneDX or SPDX JSON, here `build/sbom.json`. The
advisory steps also need `cargo-audit` and `cargo-deny` for a Rust project, and
the OSV-Scanner step needs Engineering Assurance, `osv-scanner` and a local copy
of its database. Run the commands from the repository root.

Follow these steps:

1. Declare the scan suites.
2. Record the advisory scans.
3. Record an OSV-Scanner scan.
4. Check licenses against your policy.
5. Read the findings.

## Declare the scan suites

Save this as `spec/evidence/suites.md`:

```markdown
---
id: SR-001
type: SuiteRegistry
title: "Dependency scans"
---

# SR-001: Dependency scans

## Suites

| ID | Name | Command | Tool | Evidence Kind |
|----|------|---------|------|---------------|
| SUITE-001 | Rust advisories | `cargo audit --json` | cargo-audit | Static |
| SUITE-002 | Deny advisories | `cargo deny --format json check advisories` | cargo-deny | Static |
| SUITE-003 | License policy | `quoin evidence record` | licence-policy | Static |
```

## Record the advisory scans

Both scanners exit nonzero when they find something. Record the output either
way. `cargo-deny` writes its JSON to standard error.

```sh
mkdir -p build
cargo audit --json > build/cargo-audit.json
cargo deny --format json check advisories 2> build/cargo-deny.json
quoin evidence record --suite SUITE-001 --tool "cargo-audit 0.23.0" \
  --adapter cargo-audit --results build/cargo-audit.json
quoin evidence record --suite SUITE-002 --tool "cargo-deny 0.22.2" \
  --adapter cargo-deny --results build/cargo-deny.json
```

Give `--tool` the version your scanner prints.

## Record an OSV-Scanner scan

OSV-Scanner covers npm, PyPI, Go and Debian components. A run that fails can
still write a report that looks clean, so Quoin does not take the report on its
own. Run the scanner through Engineering Assurance and record the result of that
run.

Add the suite to `spec/evidence/suites.md`:

```markdown
| SUITE-004 | OSV advisories | `engineering-assurance producer-execute` | osv-scanner | Static |
```

Write `build/osv-request.json`, the OSV-Scanner producer request that
Engineering Assurance defines (its FR-044). The request scans the CycloneDX SBOM
placed at `in/sbom.cdx.json` under its `capabilityRoot`, offline, with
`--all-packages`, and admits exit codes 0 and 1 only.
`engineering-assurance producer-execute --schema request` prints the request
schema.

```sh
engineering-assurance producer-execute --request - \
  < build/osv-request.json > build/osv-result.json
quoin evidence record --suite SUITE-004 --tool "osv-scanner 2.7.1" \
  --results build/osv-result.json --capability-root /path/to/capability-root
```

`--capability-root` is the `capabilityRoot` of the request. Quoin reads the
`advisory-report` file the result names beneath it. It records nothing unless the
result is `completed` with exit status 0 or 1.

## Check licenses against your policy

Write the licenses your project accepts in `licence-policy.yaml`. `deny` and
`ban` are optional:

```yaml
format: licence-policy-v1
allow: [MIT, Apache-2.0]
deny: [GPL-3.0-only]
ban:
  - purl: pkg:npm/left-pad
    reason: "abandoned"
```

Quoin compares the licenses the SBOM states with this file. It ships no policy.

```sh
quoin evidence record --suite SUITE-003 --tool "licence-policy 1.0.0" \
  --adapter licence-policy --policy licence-policy.yaml \
  --results build/sbom.json
```

A component whose license is not in `allow`, or that states none, gets a finding.
An expression such as `MIT OR Apache-2.0` matches only when `allow` holds that
exact text.

## Read the findings

[Build the software inventory](how-to-build-a-soup-inventory.md) from the same
SBOM, then run its report:

```sh
quoin soup report --binding binding.json --as-of 2026-11-29T00:00:00Z
```

Each component lists its findings, and the report ends with the scans it read:

```text
  - cargo-audit RUSTSEC-2020-0071 time@0.1.43 (severity: vulnerability; scan 2026-11-29T08:46:24.586Z): unresolved: no disposition clause; VEX: no statement
```

## Result

Each scan is retained under `spec/evidence/scans/`. Commit it with the project.
The report reads the newest scan of each tool.
