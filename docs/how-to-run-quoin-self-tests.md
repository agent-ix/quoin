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

The tests are a configured subset of the normal test suite. Each one makes its
own inputs, or carries them in the runner, so no source checkout, installed
module, Git repository or other tool is needed.

| Feature | What is exercised |
| --- | --- |
| Self-test | The installed version and the configured test list |
| Validate and catalog | `quoin validate`, `quoin catalog list` and `catalog methods` |
| Evidence store | Recording a JUnit run and a customer artifact, and refusing a malformed result file |
| Matrix and audit | `quoin matrix` and `quoin evidence audit` with a class policy |
| Discharge | `quoin discharge --rmm` over a recorded discharge fact |
| Anomaly | `quoin anomaly refs` |
| SBOM and SOUP | `quoin soup promote`, licence-policy and OSV-Scanner recording |
| Dossier | The SRS, trace matrix, requirements mapping and release-record documents |
| Assurance case | `quoin assurance --argument`, with its GSN and SACM exports |
| Measurement | `quoin measurement record` for a planned and an unplanned metric |
| Risk | `quoin risk discrepancies` and `quoin risk-summary` |

A pass says these commands behaved as the tests state. It does not cover every
command or option. In particular, behaviour that needs Git history (such as
`anomaly check`, `anomaly report` and `measurement verify`), installed default
modules, Quire or an external signer is not run.

`quoin selftest --list` prints the test names. The run record states the
acceptance criteria each test traces.

## Before you start

Install Quoin on Linux x86_64 or Linux aarch64 and make sure `quoin` is on
`PATH`. You also need `curl`, `tar`, and `jq` for the steps below. Other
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
Remove the temporary directory when it is no longer needed:

```sh
rm -rf "$run_dir"
```
