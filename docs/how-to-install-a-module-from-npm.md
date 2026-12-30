---
title: Install a module from npm
type: how-to
description: Install module packages from public npm or your own private registry, and inspect the modules in the local store.
---

# Install a module from npm

Install a public module package into the Quoin user store, then confirm that Quoin can list it.

## Before you start

Run the install commands from any directory. Each module stays in the user configuration store, outside the project repository.

Follow these steps:

1. Install the dependency module.
2. Install the module that imports it.
3. Check the installed modules.

## Install the packages

One package imports types from the other, so install the dependency first:

```sh
quoin module install package:@agent-ix/spec-artifacts-iso@0.28.0
quoin module install package:@agent-ix/spec-artifacts-app@0.10.1
```

Quoin downloads each package from the public npm registry, unless you set another registry for the package's scope. It then validates the module and records the install in the user store.

## Install from your own private registry

Quoin reads the registry for a scope from your npm settings, in `~/.npmrc`. Change the scope, address and token to your own:

```ini
@your-org-internal:registry=https://npm.example.com/your-registry/
//npm.example.com/your-registry/:_authToken=${YOUR_NPM_TOKEN}
```

Then install as usual:

```sh
quoin module install package:@your-org-internal/your-module@1.0.0
```

- Without a setting for a scope, its packages come from public npm.
- The address must use `https`. Quoin sends the token only to that address.
- Quoin ignores a project's `.npmrc`, so a cloned repository can't redirect your installs.
- Some registries give tokens that last an hour. If an install says that the registry refused access, get a new token and try again.
- A registry that redirects downloads to another address isn't supported.

## Confirm the install

```sh
quoin module list
```

The list shows the installed module names and their sources. To repair default modules that differ from the CLI pins, follow the [module setup steps](regulated-baseline.md#step-1-prepare-the-module-store).

## Result

The list includes both installed packages and identifies their npm sources.
