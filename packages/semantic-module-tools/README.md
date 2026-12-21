# @agent-ix/semantic-module-tools

The shared emit driver for Quire semantic-module repositories. It runs the
official `@typespec/json-schema` emitter through `tsp compile`, keeps this
module's namespace, rewrites relative `$id`/`$ref` to absolute URLs under a
declared base (this module, semantic-core, or an imported module), and writes
`<package-dir>/schemas/`. It is a driver, not an emitter.

```
semantic-module-emit --package-dir my_module            # regenerate
semantic-module-emit --package-dir my_module --check    # fail on drift
```

| Flag                      | Default                                               |
| ------------------------- | ----------------------------------------------------- |
| `--package-dir`           | required                                              |
| `--repo-root`             | current directory (holds `node_modules`, `typespec/`) |
| `--source-dir`            | `<repo-root>/typespec`                                |
| `--manifest`              | `<package-dir>/manifest.yaml`                         |
| `--identity`              | `package.json` name without the leading `@`           |
| `--semantic-core-version` | installed `@agent-ix/semantic-core` version           |

The library entry exports `emit`, `filterModuleSchemas`, `absolutizeSchemas`,
`importedBases`, `checkOutput` and `writeOutput`. The repository using it
supplies `@typespec/compiler`, `@typespec/json-schema` and
`@agent-ix/semantic-core` as its own dependencies.

## npm payload staging

`semantic-module-stage` stages the configured payload entries from a module
directory into its npm package root. It validates all roots
and payload paths and prepares replacements before changing destinations, so
invalid roots, overlapping paths and symbolic links in source or destination
payload trees fail without clearing existing payloads. A missing individual
source entry removes its stale destination after validation. `--clean` removes
only listed staged paths and does not require `package.json`, including under a
release tag. A matching `GITHUB_REF_NAME` (`v?X.Y.Z` with an optional
prerelease or build suffix) stamps the top-level `package.json` version as part
of the same transaction. Stamping keeps authored JSON object order. If rollback
cannot restore a destination, the helper keeps its transaction directory and
reports that recovery path. Under a release tag, `package.json` is reserved for
release metadata and cannot be listed as a payload path, even when its version
already matches the tag.

```sh
semantic-module-stage --root . --source spec_objects_quality \
  --payload manifest.yaml --payload schemas --payload skeletons
semantic-module-stage --root . --source-prefix spec_ \
  --payload manifest.yaml --payload schemas --payload skeletons
semantic-module-stage --root . --payload manifest.yaml --payload schemas \
  --payload skeletons --clean
```

The shared staging implementation is Rust. The npm launcher forwards arguments
to the bundled crate, so `cargo` and Rust 1.98.1 are required when staging or
cleaning a package. On a shared build host, run the outer `npm pack` command
through `ix-build` so its Cargo child stays inside the admitted build lease.
