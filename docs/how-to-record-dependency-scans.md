---
type: how-to
title: Record advisory and license scans
description: Retain cargo-audit and cargo-deny output and check SBOM licenses against your own policy.
---

# Record advisory and license scans

Use Quoin v0.47.0 to retain dependency scans and license findings for each
component. The retained scans can be read by Dossier's SOUP report.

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
cargo deny --all-features --format json check advisories 2> build/cargo-deny.json
quoin evidence record --suite SUITE-001 --tool "cargo-audit 0.23.0" \
  --adapter cargo-audit --results build/cargo-audit.json --lockfile Cargo.lock
quoin evidence record --suite SUITE-002 --tool "cargo-deny 0.22.2" \
  --adapter cargo-deny --results build/cargo-deny.json --lockfile Cargo.lock
```

Give `--tool` the version your scanner prints.

The output of both scanners names only packages with a finding. `--lockfile` takes
the `Cargo.lock` that the scan read, and the record then lists in `evaluated` every
package from crates.io that the scan covered. Without the list, nobody can tell a
clean package from one that was not scanned. Quoin leaves the list out and says why
in a note when:

- the file holds another number of packages than the cargo-audit report counts;
- the settings of cargo-audit ignore advisories, limit the severity or target, or
  leave out a kind of `informational_warnings`;
- cargo-deny ran without the `advisories` check;
- `[advisories] ignore` in `deny.toml` left out an advisory that a package has.

In the last case cargo-deny counts the advisory and does not print it. Add
`--log-level info` before `check` to print it. Quoin then records it as a finding with
the severity `note`, and gives the list.

cargo-deny does not report the other limits of `deny.toml`. Use `--lockfile` for it
only under these conditions:

- `[graph]` sets no `targets` and no `exclude`.
- `[advisories]` sets `unmaintained` and `unsound` to `"all"`. Without the setting,
  `unsound` covers only packages on which the workspace depends directly.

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
result is `completed` with exit status 0 or 1. The record lists in `evaluated` every
package that the report names. Without `--all-packages` these are only the packages
with a finding.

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

## Read the retained scans

Quoin retains each scan under `spec/evidence/scans/`. Commit the records with
the project. To read the findings beside SOUP records, use `dossier soup report`
with the inventory and clause-binding inputs. See the [v0.47.0 migration note](release-notes/v0.47.0.md).
