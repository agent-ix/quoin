---
id: FR-271
title: "Import API and schema definitions as source-owned contracts"
type: FR
---

# FR-271: Import API and schema definitions as source-owned contracts

## Description

Quoin SHALL project declared interfaces from OpenAPI 3, protobuf and JSON
Schema into a source-owned inventory. Teams can use the source files they
already maintain as specifications for the FR-272 pull request check.

## Inputs

The caller SHALL select a local Git repository and a commit through
`quoin import contracts --repo <DIR> --revision <COMMIT>`. An omitted
repository or revision defaults to the current directory or HEAD,
respectively. The command SHALL resolve the commit and read its Git objects.

## Outputs

The command SHALL emit a deterministic, versioned JSON inventory with the
resolved commit, records and coverage gaps. A record SHALL carry the format,
repo-relative source path, native locator, contract kind, any declared
service, the normalized source definition and its declared references.

## Behavior

- Quoin SHALL identify an OpenAPI operation by its method and path, a
  protobuf declaration by its qualified symbol, and a JSON Schema resource
  or named definition by its document or pointer location. Quoin SHALL
  also retain reusable OpenAPI components and protobuf service declarations.
- Quoin SHALL discover tracked protobuf files by extension and OpenAPI
  and JSON Schema documents by recognized names or root format markers.
  Quoin SHALL accept OpenAPI and JSON Schema in YAML or JSON, and protobuf
  source. A source with a recognized name and invalid contents,
  unsupported dialect, or unreadable data SHALL produce a source gap.
- A document without a format marker is a JSON Schema when its root has the
  form of one: an object `properties` beside `type: object` or a list
  `required`, or an object `$defs` or `definitions` that holds only objects,
  one of them with a member of a schema. Other JSON and YAML files hold no
  contract that Quoin can recognize.
- A root member `asyncapi`, or `swagger` without `openapi`, marks a contract
  in a format that Quoin does not analyse. Quoin SHALL name such a source as
  unavailable. So SHALL it do with a schema whose `$schema` names an
  unsupported dialect. Configuration files have a `$schema` too, for an
  editor. A dialect outside json-schema.org marks a schema only where the
  root also has a member that a schema has: a JSON type or a list of them as
  `type`, `$ref`, a list `allOf`, `anyOf`, `oneOf` or `enum`, an object
  `properties` that holds only schemas, or the form above.
- A JSON or YAML file that holds a word of a contract and that Quoin cannot
  read leaves it open whether the file is one. Quoin SHALL name it as not
  analysed in the inventory, and in a comparison that changes it. A recognized
  name, or `openapi` or `json-schema.org` in the text, makes such a file a
  contract that every comparison names, because it can depend on what changed.
  Another `$schema` does not: a configuration file for an editor, such as
  `tsconfig.json`, can hold comments and so be no JSON.
- Quoin SHALL require string `info.title` and `info.version` in OpenAPI 3.
  For OpenAPI 3.0, Quoin SHALL require an object-valued `paths` member.
  For OpenAPI 3.1 and 3.2, Quoin SHALL require at least one object-valued
  `paths`, `components` or `webhooks` member. A present empty `paths`
  object supplies an empty operation inventory.
- Quoin SHALL resolve repo-relative references within the selected revision.
  Quoin SHALL load referenced JSON or YAML schema fragments from tracked
  blobs, including fragments without a format marker or standard file name.
  The importer SHALL limit the expanded dependency graph to 64,000 edges.
  When a reference would exceed that limit, Quoin SHALL omit its target
  set and report incomplete coverage.
  A remote reference, unsupported reference form, invalid local path or
  unresolved target SHALL produce a coverage gap. Quoin SHALL bound source
  reads and parsing, treat source metadata as data, and make no network
  requests.
- Quoin SHALL collect the references of a definition from its whole body. It
  SHALL skip a member only where the format says that the member holds literal
  data: `default`, `example`, `enum`, `const` and a list of `examples` of a
  schema, parameter, header, media type or server variable, and the value of an
  Example Object. The same word as a name, such as the `default` response, a
  property `enum` or a component `example`, holds a definition, and Quoin SHALL
  follow it. Below a member that Quoin does not know, and in a referenced
  fragment without a format marker, the position is unknown and Quoin SHALL skip
  nothing: a reference too many shows as a gap, and one too few would not.
- A document can also name an operation or a schema without `$ref`. Quoin
  SHALL follow the `operationRef` and the `operationId` of a Link Object, and
  each value of `discriminator.mapping`. An `operationId` names an operation
  of the same document, else of any document of the revision. This includes
  an operation of a path in a file of its own, of a component and of a
  callback. If several documents have the operation, the Link refers to each:
  a change too many is seen, and one too few would not be. A value of
  `mapping` is the name of a schema of the same document, else of any
  document, else a reference. The values that a Link sends (`parameters` and
  `requestBody`) are data.
- When invoked, Quoin SHALL regenerate the inventory from the
  selected commit. When a definition changes, Quoin SHALL preserve its
  identity and update its content. When a definition is absent in a
  successfully parsed source, Quoin SHALL omit it. Quoin SHALL perform no
  writes to the source tree.

## Dependencies

FR-271 reads the local Git object store and supplies the inventory to FR-272.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-271-AC-1 | The importer emits stable source records for OpenAPI operations and components, protobuf declarations, and JSON Schema resources and definitions. Updating each format changes the relevant normalized records, removing a definition removes its record, and unrelated records keep their identities. | Test |
| FR-271-AC-2 | Local references, including references to a bare YAML schema, resolve against the selected commit. A reference whose expanded targets would exceed the edge limit yields an incomplete result without those targets. Remote or unresolved references report a gap and cause no network reads. | Test |
| FR-271-AC-3 | Malformed, unsupported or oversized recognized inputs are named as unavailable. An OpenAPI 3.0 document with missing `paths` or `info.version` is unavailable, while a valid empty `paths` object establishes an empty operation inventory. Running the command twice on the same commit produces byte-identical output even when the checkout has uncommitted edits. | Test |
| FR-271-AC-4 | A reference in a response, a header, a media type, a property, a pattern property, a definition and a component that is named `default`, `example`, `enum` or `const` is resolved, in OpenAPI and in JSON Schema, and also in a fragment whose root maps these names. A `$ref` member inside literal data of each of the four members, in a list of `examples` and in the value of an Example Object adds no reference and no gap. | Test |
| FR-271-AC-5 | A JSON Schema in YAML gives records as in JSON. So does a JSON or YAML file without a format marker whose root describes an object with `properties`, or holds named schemas in `$defs` or `definitions`. An AsyncAPI document, a Swagger 2 document and a schema of an unsupported dialect are named as unavailable, whatever their file name is. Beside another `$schema`, each of `properties`, a list of types and `enum` at the root alone marks a schema. A configuration file whose `$schema` names its own schema outside json-schema.org, in JSON or YAML, is no contract and no gap. A JSON or YAML file that can hold a contract and cannot be read is a gap of the inventory. A schema of json-schema.org that cannot be read is a gap of every comparison. A configuration file with another `$schema` and comments is one only where the comparison changes it. | Test |
| FR-271-AC-6 | The `operationId` and the `operationRef` of a Link Object, in a response and in a component, and each value of `discriminator.mapping`, as a schema name and as a reference, resolve to the operation or schema that they name. An `operationId` is also found in a file that the document refers to and in a callback, and a change of that file reports the operation with the Link as affected although another document has the same `operationId`. A changed schema that an operation reaches only through a `mapping` reports this operation as affected. A name without a target is a gap. | Test |
