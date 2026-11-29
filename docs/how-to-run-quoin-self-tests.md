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

## Verify a released kit independently

`quoin selftest --verify` records an independent check of one release: that its
tests pass, and that each test fails when an output it compares is changed.

A person does this, and they must not have written any of the tests being
verified. Quoin records the names it is given. It does not check who typed
them, that they are independent, or that the machine is clean.

1. On a clean machine with no source checkout, install the released Quoin binary
   and its runner asset as above.
2. Find who wrote each test and write `authors.json`, an object from each test
   name `quoin selftest --list` prints to a list of its authors:

   ```json
   {
     "tc_selftest_runner_cli_reports_exact_installed_version": ["<author name>"]
   }
   ```

3. Run the verification with your own name and the full commit id the release
   tag points at. It must be the commit the binary was built from:

   ```sh
   quoin selftest --verify --out verification.json \
     --reviewer "<your name>" \
     --case-authors authors.json \
     --source-revision "<revision of the release tag>"
   ```

   Run all the tests: with `--case` the outcome cannot be `passed`. The record
   lists the system programs the verification itself runs. Add
   `--external-tool <name>=<version>` once for any other tool your run relies on.

4. Read `verification.json` and keep it with the run records written beside it:
   `verification.run.json` for the unmodified run and
   `verification.seeded-<channel>.run.json` for each changed channel.

The channels are exit status, standard output, standard error and the content
of written files. Each test is changed only in the channels it compares. A
changed output counts as detected when the test then fails on an assertion,
which the record quotes; read it to see that the test failed for that output.

Compare `builtFromRevision` in the record with the commit of the release tag in
the upstream repository: a tag made only in a local clone can make a local build
look released.

| `outcome` | Meaning |
| --- | --- |
| `passed` | Every test of the kit passed and failed on each changed output, the reviewer and authors are named, and the stated revision is that of a release build |
| `failed` | A test failed or errored, a changed output was not detected, or a change could not be made |
| `incomplete` | Nothing failed, but a test was left out or not run, a name or the revision is missing or a placeholder, the revision does not match, the reviewer authored a test, or the binary is not a release build |

`findings` lists every reason, with the test and channel it concerns, and
`unselectedCases` lists the tests `--case` left out. The command exits non-zero
unless the outcome is `passed`. The record states test outcomes only: it is not
a risk rating, a compliance result or an acceptance of the tool.
