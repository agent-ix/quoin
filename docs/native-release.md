# Native Quoin release contract

The native release artifact is named **`quoin`**. The CLI calls the governed
Rust runtime in-process.
The artifact contract is independent of the Rust crate name `quoin-cli`.

Every stable GitHub Release carries `quoin-update-manifest.json` and one asset
per supported target:

| Target | Asset | Archive member |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `quoin-v{version}-x86_64-unknown-linux-gnu.tar.gz` | `quoin` |
| `aarch64-unknown-linux-gnu` | `quoin-v{version}-aarch64-unknown-linux-gnu.tar.gz` | `quoin` |
| `aarch64-apple-darwin` | `quoin-v{version}-aarch64-apple-darwin.tar.gz` | `quoin` |
| `x86_64-pc-windows-msvc` | `quoin-v{version}-x86_64-pc-windows-msvc.zip` | `quoin.exe` |

The manifest has `schema_version: 2`, a stable SemVer `version`, and one
record per target containing `target`, `asset`, `archive` (`tar-gz` or `zip`),
`size`, and HTTPS asset `url`. Archives contain
exactly one regular member. The default updater endpoint is the GitHub
`releases/latest/download/quoin-update-manifest.json` URL, so prereleases are
not candidates for ordinary updates.

`quoin update --registry <url>` retains its legacy role as an explicit custom
update source, but the URL now names a manifest rather than an npm registry.
## Initial installation

Download the archive for the host target from the stable GitHub Release,
extract its sole executable, and place
that executable on `PATH`. The native `quoin update` command then manages later
updates from the same manifest contract. The release workflow smokes the
extracted archive on every supported target before publishing it.

## Install with npm

```bash
npm install -g @agent-ix/quoin
```

`@agent-ix/quoin` is a thin launcher; installing it pulls in the matching
platform package as an `optionalDependency`:

| Platform | Package |
| --- | --- |
| linux-x64 | `@agent-ix/quoin-linux-x64` |
| linux-arm64 | `@agent-ix/quoin-linux-arm64` |
| darwin-arm64 | `@agent-ix/quoin-darwin-arm64` |
| win32-x64 | `@agent-ix/quoin-win32-x64` |

The Linux packages need glibc >= 2.35 (Ubuntu 22.04 or newer, and most
current distributions); they declare `libc: ["glibc"]` so npm refuses to
resolve them on a musl host instead of installing a binary that will not run.

Under an npm install, `quoin update` given as the first argument defers to
npm: it makes no change to the installation and reports the
`npm install -g @agent-ix/quoin@latest` command to run instead, since npm
alone owns the files it placed under `node_modules`. The launcher only
recognises `update` as the first argument — an invocation such as
`quoin --no-project-config update` is not intercepted and reaches the
native updater; closing that gap needs npm-install detection inside the
native updater itself, tracked as PLAT-1013.

## Packaging the npm distribution

`.github/workflows/release.yml` (`workflow_dispatch`, inputs `tag` and
`publish`) repackages an existing GitHub Release's already-smoked assets into
the npm packages above; it never rebuilds the binary, and the npm version
always equals the release tag. `publish: false` (the default) verifies and
packages without publishing; `publish: true` publishes to public npm and
smokes the published packages. See
[FR-112](../spec/functional/FR-112-npm-distribution-from-release-assets.md).

## Propose the ix quoin module

Each native release also carries `quoin-{version}-{os}-{arch}.tar`, the `ix` module
package for Linux and Apple silicon, and `ix-index.json`, which lists them. In a
`quire-cli` checkout next to an `agent-plugins` checkout, record the release on a
new `agent-plugins` branch:

```bash
gh release download v<version> -R agent-ix/quoin \
  --pattern ix-index.json --pattern 'quoin-<version>-*.tar' --dir /tmp/quoin-module
cargo run --manifest-path tools/ix-module-release/Cargo.toml -- propose \
  --index /tmp/quoin-module/ix-index.json \
  --source-list ../agent-plugins/catalog.json
```

Run `ix module validate` and `ix module test` on the package of your platform.
Then generate the index as the `agent-plugins` contributing guide says and open
the pull request. See [FR-307](../spec/functional/FR-307-ix-module.md).

If the job "Build the ix module packages" failed, the release has no module files.
Fix the cause and propose the next release.

## Check a native module before staging

Run this command at the Quoin checkout root on the machine that built the
archive. Put the `ix-module-release` build pinned in `native-release.yml` on
`PATH`. Give the intended version without a leading `v`, the extracted
program and a fresh output directory.

```console
quoin-workflow-check module-package 0.54.0 ./release-smoke/quoin ./checked-module
```

The command compares the program's entire `--version` line with the intended
version before it starts the writer. A development build needs its exact
prerelease suffix. The command exposes the output directory only after
checking the archive name, module ID, version, dispatch and executable bytes. Run each
platform on its native runner. This operator check is independent of the
automated release jobs.

## Compare the default modules

Before you prepare a release, compare `default-modules.yaml` with the newest
published modules. Run this in the repository root:

```bash
grep -E '^ +(url|ref):' default-modules.yaml | paste - - |
  while read -r _ url _ ref; do
    newest="$(git ls-remote --tags --refs --sort=-version:refname \
      "https://github.com/$url" 'v*' | sed -n '1s|.*/||p')"
    test "$ref" = "$newest" || echo "$url: default $ref, newest ${newest:-unknown}"
  done
```

No output means that the defaults are current. For each line that it prints, move
the `ref` before the release, or say in the release note why it stays. A `ref` that is
a commit always moves to the release that contains it. Read what
the new module version refuses that the old one accepted, and put that in the
release note. `every_default_module_accepts_its_own_examples` in `make rust-test`
checks that the set works together.

## Preflight an unsigned release candidate

From the unsigned release candidate checkout, dispatch **Linux resource trial**
with `release_preflight=true` on the GitHub branch holding that candidate.
Use the full commit SHA to confirm that GitHub tested the candidate you intend
to sign. The workflow checks out the dispatch SHA and records the selected
ref and SHA in the run summary.

```bash
candidate_ref="$(git branch --show-current)"
candidate_sha="$(git rev-parse HEAD)"
gh workflow run linux-resource-trial.yml --ref "$candidate_ref" -f release_preflight=true
```

Use the run ID from that dispatch's returned URL. If the CLI returns no URL,
find the new dispatch in the workflow's Actions history. Inspect the specific
run with `gh run view RUN_ID --json headBranch,headSha,conclusion,jobs`.
Before signing, confirm that the run and its **Linux release preflight** job
succeeded and that `headBranch` and `headSha` exactly match `candidate_ref`
and `candidate_sha`. Dispatch again for the new SHA if the candidate changes.
The Ubuntu preflight uses the native release's pinned artifact-process
fixture and nextest evidence profile. It stops at a failed workspace test
and runs Jev separately after
the workspace passes. Leave `release_preflight` off to run the original
resource measurements without Jev and retain their signed report.

Preflight produces test logs and a commit summary. It skips signing and
packaging.

## Tagged source checks

Before packaging, the manual release resolves the tag to a commit. Its
read-only release job checks out that commit and runs `make release-binding-test`.
Each active FR-186 Test criterion needs a passing result from a test named by
the source matrix. A failure or missing result stops the build. To replay
locally, set `QUOIN_RELEASE_REVISION` to the full checked-out commit.

The same job runs five external checks. Use absolute executable paths for
the variables below. The workflow pins the downloads and source revisions.

| Make target | Inputs |
| --- | --- |
| `release-lean-test` | `QUOIN_LEAN_4_36_DIR` points to the official Lean 4.36.0 installation |
| `release-filament-test` | `FILAMENT_ANALYZE_BIN` at commit `6177be3` and `QUOIN_TEST_ENGINEERING_ASSURANCE` 0.20.0 |
| `release-policy-test` | The same Engineering Assurance binary, `QUOIN_TEST_CEDAR` 4.14.1 with analysis and `QUOIN_TEST_CVC5` 1.3.1 |
| `release-reqif-test` | Quire CLI 0.58.0 on PATH and network access to the four compatible ISO module revisions pinned in `release_tools.rs` |
| `release-network-test` | Network access to the repositories in `default-modules.yaml` |

Download the `release-checks-<commit>-<attempt>` artifact for the logs and
per-tool JSON results. Missing tools report `not run` and block publication.
The other tool sets still run. Local results go to `rust/target/release-checks/`.

**A Quoin release has no signed evidence.** `native-release.yml` on `main` builds
the named tag again with `include_evidence: false`. It requires no earlier run for
the tag and no assurance package, and it writes "This release has no signed
evidence package." into the release notes.

`tag-attestation.yml` is written to build the evidence of a pushed version tag and
to have the shared Engineering Assurance workflow sign it. None of its runs has
succeeded, and it is switched off. No published release depends on it.

## Workflow release gate

The Quoin agent plugin ships workflow definitions and instructions beside its
skills. The single native executable supplies their Rust invariant provider.
The native release matrix runs the Rust `quoin-workflow-check smoke` harness
against each extracted artifact, using published ix-flow 0.4.1 (0.3.4 on Windows), synthetic live
catalog modules, an isolated home and a copied installation of the released
plugin skills. The npm release checks out its release tag and runs the same
lifecycle smoke through the installed public launcher and plugin files.

The primary test starts the workflows through `ix-flow run --path`, as an agent
or CI does. It also checks Quoin's explicit --path convenience launcher. Missing
review documents and tasks, invalid live contracts and automatic acceptance must
fail; valid artifacts reach an explicit human gate. Runs retain the installed
skill path. No workflow extraction or private runtime credential is used.
Existing semantic build inputs are independent. The CLI archive still contains
one executable; plugin files are distributed through the Quoin agent plugin and
the release's source archive, rather than inside that executable.

The lifecycle smoke exercises LF and CRLF skill frontmatter on every platform.
ix-flow 0.3.1 fixes the trailing-carriage-return parsing defect exposed by the
Windows gate for the unpublished Quoin 0.29.0 candidate.
