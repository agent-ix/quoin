---
type: how-to
description: Install Quoin's matching offline self-test runner and retain a run record.
---

# Run Quoin's offline self-tests

`quoin selftest --run` runs a set of Quoin's own command-level tests against the
installed Quoin binary and retains their outcomes in the normal FR-236 JSON
record. The command makes no network requests. Install the runner asset for
the exact Quoin version and Linux target before running the tests.

## What the tests cover

The tests are a configured subset of the normal test suite, and one fault check
for each feature below. A fault check runs one of those tests against the
installed program and against a wrapper script that alters one thing, and passes
only when the test passes on the first and fails on the second. Each test makes
its own inputs, or carries them in the runner, so no source checkout, installed
module or Git repository is needed. Only the fault checks need other tools, the
shell tools listed under [Before you start](#before-you-start).

| Feature | What is exercised |
| --- | --- |
| Self-test | The installed version and the configured test list |
| Validate and catalog | `quoin validate`, `quoin catalog list` and `catalog methods` |
| Evidence store | Recording a JUnit run and a customer artifact, and refusing a malformed result file |
| Matrix and audit | `quoin matrix` and `quoin evidence audit` with a class policy |
| Dependency evidence | License-policy and OSV-Scanner recording |
| Measurement | `quoin measurement record` for a planned and an unplanned metric |

A pass says these commands behaved as the tests state. It does not cover every
command or option. The configured cases run without Git history, installed
default modules, Quire, or an external signer.

`quoin selftest --list` prints the test names. The run record states the
acceptance criteria each test traces.

## Before you start

Install Quoin on Linux x86_64 or Linux aarch64 and make sure `quoin` is on
`PATH`. You also need `curl`, `tar`, and `jq` for the steps below. The fault
checks need `/bin/sh`, `cat`, `chmod`, `sed`, `cp`, `mv` and `head`. Other
platforms can list the tests but cannot run this Linux-only runner.

## Install the matching runner

1. **Read the installed version and host target.**

   ```sh
   version=$(quoin --version)
   case "$(uname -m)" in
     x86_64) target=x86_64-unknown-linux-gnu ;;
     aarch64|arm64) target=aarch64-unknown-linux-gnu ;;
     *) echo "unsupported self-test target: $(uname -m)" >&2; exit 1 ;;
   esac
   ```

   `version` must be the exact version printed by the installed command.

2. **Download the matching release asset and extract its executables into the
   version-and-target cache.**

   ```sh
   cache_root=${XDG_CACHE_HOME:-"$HOME/.cache"}/quoin/selftest
   install_dir="$cache_root/v$version/$target"
   asset="quoin-selftest-runner-v$version-$target.tar.gz"
   tmp=$(mktemp -d)
   curl --fail --location \
     "https://github.com/agent-ix/quoin/releases/download/v$version/$asset" \
     --output "$tmp/$asset"
   mkdir -p "$install_dir"
   tar -xzf "$tmp/$asset" -C "$install_dir"
   rm -rf "$tmp"
   ```

   The asset holds one executable for each group of tests. Keep them all in
   `$install_dir`. If your environment uses another cache location, set
   `QUOIN_SELFTEST_CACHE_DIR` to its root: the command then looks in
   `$QUOIN_SELFTEST_CACHE_DIR/quoin/selftest/v$version/$target`.

   The download is a separate setup step. `quoin selftest --run` itself makes no
   network request, and stops before any test with the asset name and cache path
   if a runner it needs is not installed.

## Run and inspect the record

Run all configured tests and retain the result:

```sh
run_dir=$(mktemp -d)
cd "$run_dir"
quoin selftest --list
quoin selftest --run --out "$run_dir/selftest.json"
jq '{toolVersion, suite, results: [.results[] | {id, status, criteria}]}' \
  "$run_dir/selftest.json"
```

Without `--case`, `--run` runs each configured test. Add one or more
`--case <test-name>` options to run only those. Each test has 60 seconds. A
failure or error makes the command exit non-zero, and the record keeps the
result, detail and standard error of every test that ran. With `--out`, the
command writes the record to that path and prints no record on standard output.

## Write the tool evidence kit

Add `--kit` to write one Markdown document for your assessor:

```sh
quoin selftest --run --out "$run_dir/selftest.json" --kit "$run_dir/kit.md"
```

The kit is built from that run and states:

- `pass`, `fail` or `not run` for each function in the table above;
- each function's intended use, what a wrong result could cause and how it
  would be noticed;
- each test with what it checks and its result, and for each requirement
  criterion the part that is checked and the part that is not;
- each fault check with what is altered, and the fault as `noticed`,
  `not noticed` or `not run`;
- the known-defect records the release embeds, which are not a complete list:
  ask the supplier for the defects open at your version;
- how to repeat the run and check that the tests fail against a faulted tool;
- blank entries for the IEC 61508, ISO 26262 and DO-330 tool classification,
  which your assessor decides;
- what the kit does not cover.

The command never overwrites an existing file, so entries already made in a kit
are kept. Name a new file for each run. A failed test still writes the kit, and
the command exits non-zero. The kit is not a certification or a qualification of
Quoin.

## Which tests the record expects

The record states in `expectedTests` every test that the installed binary ships,
as `quoin selftest --list` prints them. Each entry is written like a
`results[].id`. The list is the same when `--case` selects fewer tests, so the
tests that did not run are the ones in `expectedTests` with no result. A run of
one test writes, in part (the list is shortened here):

```json
{
  "schemaVersion": 1,
  "suite": "SELFTEST",
  "results": [
    { "id": "tc_selftest_runner_cli_reports_exact_installed_version", "status": "pass" }
  ],
  "expectedTests": [
    "tc_selftest_runner_cli_reports_exact_installed_version",
    "tc_selftest_runner_cli_lists_configured_test_ids"
  ]
}
```

To list the expected tests that have no result:

```sh
jq -r '.expectedTests - [.results[].id] | .[]' "$run_dir/selftest.json"
```

A record written by Quoin 0.53.0 or earlier has no `expectedTests`. It stays
readable, but it does not say which tests were expected, so it reads as
incomplete. Run the self-test again with this version.

## Clean up

Remove the temporary directory when it is no longer needed:

```sh
rm -rf "$run_dir"
```

