---
type: how-to
description: Install Quoin's matching offline self-test runner and retain a run record.
---

# Run Quoin's offline self-tests

`quoin selftest --run` runs the configured command-level tests against the
installed Quoin binary and retains their outcomes in the normal FR-236 JSON
record. The command makes no network requests. Install the runner asset for
the exact Quoin version and Linux target before running the tests.

## Before you start

Install Quoin on Linux x86_64 or Linux aarch64 and make sure `quoin` is on
`PATH`. You also need `curl`, `tar`, and `jq` for the steps below. Other
platforms can list cases but cannot run this Linux-only runner.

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

2. **Download the matching release asset and install its executable in the
   version-and-target cache.**

   ```sh
   cache_root=${XDG_CACHE_HOME:-"$HOME/.cache"}/quoin/selftest
   install_dir="$cache_root/v$version/$target"
   asset="quoin-selftest-runner-v$version-$target.tar.gz"
   tmp=$(mktemp -d)
   curl --fail --location \
     "https://github.com/agent-ix/quoin/releases/download/v$version/$asset" \
     --output "$tmp/$asset"
   test "$(tar -tzf "$tmp/$asset")" = quoin-selftest-runner
   mkdir -p "$install_dir"
   tar -xzf "$tmp/$asset" -C "$install_dir"
   chmod 0755 "$install_dir/quoin-selftest-runner"
   rm -rf "$tmp"
   ```

   If your environment uses another cache location, set
   `QUOIN_SELFTEST_CACHE_DIR` to its root for both installation and execution.
   The runner is a release asset, so no source checkout or Cargo toolchain is
   needed. The download is a separate setup step; `quoin selftest --run` itself
   remains strictly offline. The command fails closed with the required asset
   name and cache path if the matching runner is not already installed.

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

`--list` shows the configured normal-suite test IDs. Without `--case`,
`--run` executes each configured ID. Add one or more `--case <case-id>`
options to select cases. A failure or error makes the command return non-zero;
the record retains the result for every test that ran. With `--out`, the
command writes the FR-236 record to that path and writes no run-result JSON to
stdout. Remove the temporary record directory when it is no longer needed:

```sh
rm -rf "$run_dir"
```
