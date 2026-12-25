---
id: FR-016
title: "Default module set manifest schema"
type: FR
object: data_schema
relationships:
  - target: "ix://agent-ix/quoin/StR-005"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/US-001"
    type: "implements"
---

# FR-016: Default module set manifest schema

## Description

The quoin CLI SHALL read the committed default module set from the
`ts-plugin-kit` marketplace manifest at `default-modules.yaml`. Each default
module SHALL declare a typed source named by repository. The quoin CLI SHALL
use a module's release tag as `source.ref` when its repository provides one.
The quoin CLI SHALL use the repository's default branch as `source.ref` when
its repository provides no release tag for that module.

When Quoin needs a change of a module that is on the module's default branch and in
no release, `source.ref` SHALL be the full id of a commit on that branch. The next
release of the module that contains the commit replaces it, at the latest in the
Quoin release that ships it. [FR-212](./FR-212-module-lag-warning.md) states what
happens to a module that is already installed.

Such an entry SHALL state in `followsRelease` the last release of the module that the
commit contains. An installed release that is not newer than it is then known to be
older than the commit. `followsRelease` SHALL be a semantic version with an optional
leading `v`, and SHALL stand only in an entry whose `source.ref` is a commit id.

This document defines
the structural schema of that file; its
behavioral installation is specified by
[FR-017](./FR-017-reconcile-default-modules.md).

The entries SHALL name releases that work together with the Quire engine that
Quoin uses. The examples that the modules ship are the measure: templates,
example documents and example records.

## Properties

| Field         | Type       | Multiplicity | Constraints    |
| ------------- | ---------- | ------------ | -------------- |
| schemaVersion | Integer    | 1..1         | min: 1, max: 1 |
| name          | String     | 0..1         |                |
| entries       | JsonObject | 0..*         |                |

The table declares the manifest's top-level fields and their cardinality. Which
keys are required, and the nested shape of each entry, are stated only by the
schema below, which is the full contract. `schemaVersion` is the constant `1`.

## Schema

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "DefaultModulesManifest",
  "type": "object",
  "required": ["schemaVersion", "entries"],
  "properties": {
    "schemaVersion": { "const": 1 },
    "name": { "type": "string" },
    "entries": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["name", "source"],
        "properties": {
          "name": { "type": "string" },
          "defaultEnabled": { "type": "boolean" },
          "followsRelease": { "type": "string" },
          "source": {
            "type": "object",
            "required": ["type"],
            "properties": {
              "type": {
                "type": "string",
                "enum": ["git-subdir", "github", "path", "npm"]
              },
              "url": { "type": "string" },
              "repo": { "type": "string" },
              "path": { "type": "string" },
              "ref": { "type": "string" },
              "package": { "type": "string" }
            }
          }
        }
      }
    }
  }
}
```

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-016-AC-1 | `default-modules.yaml` validates as a `ts-plugin-kit` marketplace manifest. | Test |
| FR-016-AC-5 | A declared `source.ref` is a string. | Test |
| FR-016-AC-6 | Every default module entry is a Git source with a non-empty explicit `source.ref`. | Test |
| FR-016-AC-7 | After a clean install of the default set, with all default modules loaded, each document under `templates/` (or `skeletons/`) and `examples/` of each default module validates without an error, except a blank form. A blank form is a template or skeleton whose frontmatter has at least one value besides `id`, `title`, `type` and `object`, and leaves every such value an empty string, in lists and maps too. A blank form is refused as it ships, and validates when its empty values are filled in. Each `<Type>.record.json` under `examples/` satisfies that type's data schema. The check names each document that is refused, each blank form that is accepted and each module that ships no example document. | Test |
| FR-016-AC-8 | Each entry of `default-modules.yaml` whose `source.ref` is a commit id has a `followsRelease`. A manifest is refused, with the entry named, when `followsRelease` is not a semantic version or its entry has another ref than a commit id. | Test |

> **CR note (2026-09-29, agent-ix/quoin#654):** FR-016-AC-3 is withdrawn. It
> required every committed copy of a module's pin to agree and the manifest's
> declared `version` to equal the crate dependency's. That is a check over
> recorded versions, not behaviour: the `version` field is removed from the
> manifest and from `MarketplaceEntry`, and its test, `tc_1032_pin_agreement.rs`,
> is deleted. The `version` property is removed from the schema above.
> TC-1929 is withdrawn with it. The id is not reused.

> **CR note (PLAT-2832, 2026-12-22):** a default module can be a commit between two
> releases of the module.

> **CR note (2026-11-23, PLAT-1839):** FR-016-AC-2 and FR-016-AC-4 are
> withdrawn. They stated which modules and which release refs the committed file
> holds, a check over recorded versions rather than behaviour, and their test
> asserted exact pins. The ids are not reused. FR-016-AC-6 states the checkable
> property that [FR-212](./FR-212-module-lag-warning.md) depends on: every entry
> carries an explicit ref, so a pin can be compared.

## Dependencies

- **Upstream**: [StR-005](../stakeholder/StR-005-offline-reproducible.md)
  offline-safe, reproducible authoring;
  [US-001](../usecase/US-001-author-root-artifact-with-objects.md).
- **Downstream**: [FR-017](./FR-017-reconcile-default-modules.md) installs the
  modules this schema describes.
