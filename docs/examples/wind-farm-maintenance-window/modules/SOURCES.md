# Pinned module prerequisites

The walkthrough installs these upstream module distributions at exact Git
commits. The installed module roots are supplied explicitly to each query;
the fixture does not redefine their package types or path policy.

| Installed module | Quoin install source |
| --- | --- |
| `spec-objects-architecture` | `github:agent-ix/spec-objects-architecture//spec_objects_architecture@701d85204d422da6539b140104ec69aef0a47fa6` |
| `spec-objects-governance` | `github:agent-ix/spec-objects-governance//spec_objects_governance@df1b9c4c92437f5c88072e34c1079bb64ba93788` |
| `spec-objects-security` | `github:agent-ix/spec-objects-security//spec_objects_security@3a56f1fb7f5b0a329eb13495d16a3ae4433105f5` |
| `spec-artifacts-iso` | `github:agent-ix/spec-artifacts-iso//spec_artifacts_iso@0542b718e8cd0ac3de40c31ed56c7bfc06547f82` |
| `spec-artifacts-process` | `github:agent-ix/spec-artifacts-process//spec_artifacts_process@0e144a184f67d5ca6ce21f3a7fff84234a9fee07` |
| `spec-objects-business` | `github:agent-ix/spec-objects-business//spec_objects_business@244122c28d15803a9e01dec4b120c7cfbe09b1fc` |
| `spec-objects-safety` | `github:agent-ix/spec-objects-safety//spec_objects_safety@20f25cb959da4dbd90e5d0e93c0eba3cb472d326` |

Install into the example-local module home from the repository root, in this
dependency order:

```sh
./rust/target/debug/quoin module install github:agent-ix/spec-artifacts-iso//spec_artifacts_iso@0542b718e8cd0ac3de40c31ed56c7bfc06547f82 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-artifacts-process//spec_artifacts_process@0e144a184f67d5ca6ce21f3a7fff84234a9fee07 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-business//spec_objects_business@244122c28d15803a9e01dec4b120c7cfbe09b1fc --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-safety//spec_objects_safety@20f25cb959da4dbd90e5d0e93c0eba3cb472d326 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-architecture//spec_objects_architecture@701d85204d422da6539b140104ec69aef0a47fa6 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-security//spec_objects_security@3a56f1fb7f5b0a329eb13495d16a3ae4433105f5 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-governance//spec_objects_governance@df1b9c4c92437f5c88072e34c1079bb64ba93788 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
```

Remove `.module-home/` under this example after the walkthrough if you want
to clear its cache and installed module copies.
