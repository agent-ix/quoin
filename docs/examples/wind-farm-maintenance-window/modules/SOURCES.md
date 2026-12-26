# Pinned module prerequisites

The walkthrough installs these module packages at exact versions from the public
npm registry. The installed module roots are supplied explicitly to each query;
the fixture does not redefine their package types or path policy.

| Installed module | Quoin install source |
| --- | --- |
| `spec-objects-architecture` | `package:@agent-ix/spec-objects-architecture@0.16.0` |
| `spec-objects-governance` | `package:@agent-ix/spec-objects-governance@0.3.1` |
| `spec-objects-security` | `package:@agent-ix/spec-objects-security@0.30.0` |
| `spec-artifacts-iso` | `package:@agent-ix/spec-artifacts-iso@0.31.0` |
| `spec-artifacts-process` | `package:@agent-ix/spec-artifacts-process@0.44.0` |
| `spec-objects-business` | `package:@agent-ix/spec-objects-business@0.15.0` |
| `spec-objects-safety` | `package:@agent-ix/spec-objects-safety@0.11.0` |

Install into the example-local module home from the repository root, in this
dependency order:

```sh
./rust/target/debug/quoin module install package:@agent-ix/spec-artifacts-iso@0.31.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-artifacts-process@0.44.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-objects-business@0.15.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-objects-safety@0.11.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-objects-architecture@0.16.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-objects-security@0.30.0 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install package:@agent-ix/spec-objects-governance@0.3.1 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
```

Remove `.module-home/` under this example after the walkthrough if you want
to clear its cache and installed module copies.
