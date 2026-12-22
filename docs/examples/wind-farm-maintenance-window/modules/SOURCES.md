# Pinned module prerequisites

The walkthrough installs these upstream module distributions at exact Git
commits. The installed module roots are supplied explicitly to each query;
the fixture does not redefine their package types or path policy.

| Installed module | Quoin install source |
| --- | --- |
| `spec-objects-architecture` | `github:agent-ix/spec-objects-architecture//spec_objects_architecture@8d252f503aad71aca5fa46718e7fdd3e77bda821` |
| `spec-objects-governance` | `github:agent-ix/spec-objects-governance//spec_objects_governance@f8f7ad33c33924eb5677b3a531d8e266507b0dc9` |
| `spec-objects-security` | `github:agent-ix/spec-objects-security//spec_objects_security@7c072e2e96690bea37a8eb9575e5aade1acd6274` |
| `spec-artifacts-iso` | `github:agent-ix/spec-artifacts-iso//spec_artifacts_iso@c04b5c8e4567c39cbf09af319fbf9abc60f0ce74` |
| `spec-artifacts-process` | `github:agent-ix/spec-artifacts-process//spec_artifacts_process@3f24b9b11eed500d30ae2b2fac1df2d69f03e1b7` |
| `spec-objects-business` | `github:agent-ix/spec-objects-business//spec_objects_business@ed7298fd2b8f9fdb96503936d5131ed2984f64c3` |
| `spec-objects-safety` | `github:agent-ix/spec-objects-safety//spec_objects_safety@7b7d95232226f16a210bfb68fb1f7ab41ec41559` |

Install into the example-local module home from the repository root, in this
dependency order:

```sh
./rust/target/debug/quoin module install github:agent-ix/spec-artifacts-iso//spec_artifacts_iso@c04b5c8e4567c39cbf09af319fbf9abc60f0ce74 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-artifacts-process//spec_artifacts_process@3f24b9b11eed500d30ae2b2fac1df2d69f03e1b7 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-business//spec_objects_business@ed7298fd2b8f9fdb96503936d5131ed2984f64c3 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-safety//spec_objects_safety@7b7d95232226f16a210bfb68fb1f7ab41ec41559 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-architecture//spec_objects_architecture@8d252f503aad71aca5fa46718e7fdd3e77bda821 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-security//spec_objects_security@7c072e2e96690bea37a8eb9575e5aade1acd6274 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
./rust/target/debug/quoin module install github:agent-ix/spec-objects-governance//spec_objects_governance@f8f7ad33c33924eb5677b3a531d8e266507b0dc9 --config-root docs/examples/wind-farm-maintenance-window/.module-home --no-project-config
```

Remove `.module-home/` under this example after the walkthrough if you want
to clear its cache and installed module copies.
