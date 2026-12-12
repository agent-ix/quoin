---
id: FR-104
title: "Relationships typed table mapping to RelationDecl"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/US-020"
    type: "implements"
  - target: "ix://agent-ix/quoin/FR-071"
    type: "depends_on"
  - target: "ix://agent-ix/quoin/FR-072"
    type: "depends_on"
---

# FR-104: Relationships typed table mapping to RelationDecl

## Description

Quoin SHALL publish the mapping from a `## Relationships` section, authored as
one table with an optional source-bound column, to a semantic-core
`RelationDecl[]` with a name, both endpoint bounds and a source locus per row,
as golden fixtures that Quire implements, so that a domain
declaration's relationships are declared in its spec artifact and reach the
semantic IR without a second reading of the Markdown.

## Rationale

The domain model is declared in spec artifacts typed by module object types:
Quire extracts it, the extraction frontend lifts it to semantic IR, and Quire
checks clauses against it. FR-071 and FR-072 cover fields, clauses, and
operations; relationships are the remaining declaration kind that semantic-core
`RelationDecl` and the IR `relationships[]` (filament-core-data FR-028) carry.
A relationship target names another declaration by its artifact `id`, never by
its title. Verbs, categories, composition, and permitted targets come from the
FR-040 edge registry and object `allowed_links` the loaded modules declare
(`ix://agent-ix/quire-rs/FR-040`), so a relationship's category is never inferred
from its spelling. Every relationship is authored in its forward direction only;
the inverse label is a derived view of that edge (`ix://agent-ix/quire-rs/FR-041`,
quire-rs ADR-0008), so one edge has one declaration site.

The `## Relationships` table is the one authority for domain relationships
between declarations, including the verb, target and both endpoint bounds.
Frontmatter `relationships:` authors the artifact graph Quire validates under
quire-rs FR-040. Both surfaces may independently use the same verb and target.

## Inputs

- The `## Relationships` section of an object artifact, and every other section and the preamble of that artifact.
- The module manifest `semantic.mappings` list (FR-070) and the artifact's object type.
- The relation vocabulary, when the extracting surface supplies one: the merged `edge_types` registry of the loaded module set (verb → `{ category, inverse?, composite? }`), the object types' `roles`, and the object type's `allowed_links` map (verb → object type, role, or `*`).
- The bundle's package identity `<org>/<repo>` when the extracting surface knows it: the bundle package, else the package of an explicit `ix://<org>/<repo>/…` source identity, never the semantic module's package; and, when the extracting surface supplies a bundle index, its artifact `id`s with their object types; the package identities named in `semantic.imports`.
- The source identity and path that FR-072 uses to build a `SourceLocus`.

## Outputs

- `relations`: the complete typed domain extraction as `RelationDecl[]` in row order, each validating against the semantic-core `RelationDecl.json`. Each element carries `name`, `verb`, `category`, `composite`, `target`, `multiplicity`, `sourceMultiplicity` and `sourceSpan`.
- Record projections: `record.relations` and verb-specific keys such as `record.emits` and `record.persists` follow the record schema and quire-rs FR-076. An aggregate's `record.members` is the FR-123 projection. Projection SHALL NOT remove rows or fields from the typed extraction.
- `availability.relations`: `{ state, reason?, lossy }`, as FR-072 reports clauses and operations.
- Diagnostics on the quire-rs FR-075 shape: `code`, `severity`, `line`, `section`, `reason`, `sourceSpan` of the declaring line, and a `message`.

## Behavior

### Target design and the carrier

- Each row SHALL lower to one `RelationDecl` carrying the row's `Name` as `name` and the full row `SourceLocus` as `sourceSpan`. Quire SHALL carry both values on the declaration itself.
- Quire SHALL write the target bound to `multiplicity` and the source bound to `sourceMultiplicity`. The target bound SHALL be explicit. Quire SHALL materialize an absent or empty source bound as `0..*`, with no upper bound and neither `ordered` nor `unique` set.
- Quire SHALL derive each record projection from the typed extraction once. A verb with a typed record key SHALL retain its entire `RelationDecl` in the typed extraction, including when the record schema has no `relations` property.

### Mapping token and table shape

- Quire SHALL read a `## Relationships` section as a relationship declaration only when `semantic.mappings` names the token `relationships`.
- A relationship-shaped table is a table whose header starts with `Name` and uses only the columns `Name`, `Verb`, `Target`, `Multiplicity`, `Source Multiplicity`.
- When `semantic.mappings` does not name `relationships` and no table in the artifact is relationship-shaped, Quire SHALL treat a `## Relationships` section as prose, with no diagnostic and no `availability.relations`.
- If `semantic.mappings` does not name `relationships` and a relationship-shaped table sits under any section or in the preamble, then Quire SHALL emit the error `semantic.feature-not-extractable` at the header line with `reason` `relationships` and `section` naming where the table was found (quire-rs FR-075 refusal rule).
- If `semantic.mappings` names `relationships` and a relationship-shaped table sits in the preamble or under a section other than `## Relationships`, then Quire SHALL emit the error `semantic.feature-not-extractable` at the header line with `reason` `relationships` and `section` naming where the table was found; the FR-075 refusal rule holds regardless of the token.
- If `semantic.mappings` names `relationships` and the `## Relationships` section holds no table, list, fence, or diagram, then Quire SHALL emit the warning `semantic.relationships-no-block` at the heading line with `reason` `no-block`. This departs from quire-rs FR-070 and FR-072, which report a prose-only section `unavailable` with reason `no-block`: a prose-only `## Relationships` section declares nothing, so there is nothing to extract, and the warning is enough.
- The table SHALL follow the ordered header `Name | Verb | Target | Multiplicity | Source Multiplicity`, where only the final column is optional. A declaring `table_row` locator SHALL use `columns: [Name, Verb, Target, Multiplicity, Source Multiplicity]` and `optional_columns: [Source Multiplicity]` (quire-rs FR-033).
- If the first block of the `## Relationships` section is a table that omits a required column, reorders the columns, or adds another column, then Quire SHALL emit the error `semantic.feature-not-extractable` at the header line with `reason` `relationships`.
- If the first block of the section is a bullet list, a fence, or a diagram, or a list, fence, or diagram follows the table, then Quire SHALL emit the error `semantic.feature-not-extractable` at that block's first line with `reason` `relationships`.
- Bullet-form and diagram-form `## Relationships` sections in the corpus are out of scope for this requirement. Converting them is owned by the corpus tickets, whose bodies list the artifacts: `agent-ix/config-service#5` (FR-005, FR-006, bullet lists), `agent-ix/catalog-service#6` (FR-017..FR-025, mermaid diagrams), and `agent-ix/config-overlay#4` (no `## Relationships` section).
- If the section holds a second table, then Quire SHALL emit the error `semantic.duplicate-section` at the second header line with `reason` `second-table`.
- If the artifact holds a second `## Relationships` section, then Quire SHALL emit the error `semantic.duplicate-section` at the second heading line with `reason` `second-section`.

### Relation vocabulary and bundle index

- If `semantic.mappings` names `relationships`, the `## Relationships` section holds a table with an accepted header, and the extracting surface supplies no relation vocabulary, then Quire SHALL report `availability.relations` `unavailable` with reason `no-relation-vocabulary`, emit no row diagnostic and no `relations`, and emit one advisory `semantic.relationships-no-vocabulary` at the section heading line with `reason` `no-relation-vocabulary`. A missing vocabulary is an explicit state, never a refusal per row; the `unavailable` state comes from the missing vocabulary, not from the advisory.
- If the relationships feature carries a shape error (a header, block, table, or section refusal of this requirement) and the surface supplies no relation vocabulary, then the shape error SHALL win: Quire SHALL report `availability.relations` `unavailable` with reason `entry-errors: lines <lines>` and SHALL NOT emit the `semantic.relationships-no-vocabulary` advisory.
- If `semantic.mappings` names `relationships`, the `## Relationships` section holds a table with an accepted header, the surface supplies a relation vocabulary, and no bundle package is known, then Quire SHALL report `availability.relations` `unavailable` with reason `no-bundle-package`, emit no row diagnostic and no `relations`, and emit one advisory `semantic.relationships-no-bundle-package` at the section heading line with `reason` `no-bundle-package`. Quire SHALL NOT qualify targets under the semantic module's package, which names the module, not the artifact's bundle.
- If the relationships feature carries a shape error and no bundle package is known, then the shape error SHALL win: Quire SHALL report `availability.relations` `unavailable` with reason `entry-errors: lines <lines>` and SHALL NOT emit the `semantic.relationships-no-bundle-package` advisory.
- The artifact's own `id`, with its frontmatter object type, SHALL count as a bundle artifact whether or not the surface supplies a bundle index.
- A target identity segment SHALL be in the semantic-core `SemanticId` id alphabet: an ASCII letter or digit, then ASCII letters, digits, `.`, `_`, `~`, `:`, or `-`. A `Target` whose id is outside that alphabet, such as a title with spaces, SHALL always be refused as `target-not-id`, with or without a bundle index. Without a bundle index, a title inside the alphabet (such as `ConfigOverlay`) cannot be told from an id and lowers with the `semantic.unresolved-target` advisory.
- If the extracting surface supplies no bundle index and a row's `Target` is a bare id in that alphabet other than the artifact's own `id`, or an `ix://<org>/<repo>/<id>` identity of the artifact's own package whose `<id>` is not the artifact's own `id`, then Quire SHALL emit the advisory `semantic.unresolved-target` at the row with `reason` `no-bundle-index` and a message naming the target, skip only the bundle-existence and `allowed_links` checks for that row, and lower the row with the target `ix://<org>/<repo>/<id>` under the artifact's own package.
- Quire SHALL emit the `semantic.unresolved-target` advisory only for a row that lowers. A row that fails another check SHALL yield exactly its one error diagnostic and no advisory.
- If any row of the table carries an error, then Quire SHALL emit no `semantic.unresolved-target` advisory for any row, including rows that passed every check: the feature is `unavailable` and no row lowers.
- The `semantic.unresolved-target` advisory SHALL NOT make `availability.relations` `unavailable` or lossy. The row is not lossy in the FR-072 sense: its target lowers to its real identity `ix://<org>/<repo>/<id>`, not a placeholder, so nothing in the row is left uninterpreted; only its existence in the bundle is unchecked.

### Rows

- Quire SHALL strip backticks around a cell value before interpreting it.
- The `Name` cell SHALL be an `Identifier` (`^[A-Za-z_][A-Za-z0-9_]*$`).
- The `Verb` cell SHALL be a forward key of the merged `edge_types` registry and a key of the object type's `allowed_links`.
- `RelationDecl.verb` SHALL be the `Verb` cell as authored.
- `RelationDecl.category` SHALL be the `category` of the verb's registry entry.
- `RelationDecl.composite` SHALL be present, and `true` exactly when the verb's registry entry declares `composite: true`.
- Quire SHALL resolve any inverse label only from the verb's registry entry. The inverse label and `composite` flag are independent registry facts, and an inverse label SHALL NOT create another authored row.
- The `Target` cell SHALL be the `id` of an artifact in the bundle, mapped to `ix://<org>/<repo>/<id>` with the bundle's package identity, or an `ix://<org>/<repo>/<id>` identity carried verbatim.
- An `ix://` target whose `<org>/<repo>` is the bundle's package SHALL name an artifact `id` in the bundle.
- An `ix://` target whose `<org>/<repo>` is not the bundle's package SHALL name a package in `semantic.imports`.
- A bundle target SHALL satisfy the verb's `allowed_links` entry under quire-rs FR-040 `target_satisfies`: the token is `*`, the target's object type, or a role of that object type.
- Quire SHALL skip the `allowed_links` target check for a target in an imported package, as quire-rs FR-040 Tier 2 does.
- A bundle target whose artifact declares no object type SHALL satisfy only the `allowed_links` token `*`. This departs from quire-rs FR-040 Tier 2, which skips the check for an untyped target: a domain relationship names a declaration, so an untyped target (a behavioural requirement, for example) is refused rather than passed.
- A row MAY target its own artifact.
- The `Multiplicity` cell and any nonempty `Source Multiplicity` cell SHALL independently use the FR-071 multiplicity grammar (`1`, `0..1`, `1..1`, `0..*`, `1..*`, `n..m` with `m >= n`, and the `ordered`/`unique` flags only on a collection). `*` SHALL emit an absent upper bound at either end.

### Refusals

- Quire SHALL apply the row checks in this order: `Name` (`name-not-identifier`, then `duplicate-name`), `inverse-verb`, `generalization`, `unknown-verb`, `verb-not-allowed`, the target checks (`target-not-id`, then `target-not-allowed`), `multiplicity`, and `source-multiplicity`.
- Quire SHALL report only the first failing check for a row, so each failing row yields exactly one diagnostic.
- If a row's `Name` is not an `Identifier`, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `name-not-identifier`.
- If a second row repeats a `Name`, then Quire SHALL emit `semantic.duplicate-model-entry` at the second row with `reason` `duplicate-name`.
- If a row's `Verb` is registered only as another entry's `inverse` label, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `inverse-verb`.
- The `inverse-verb` message SHALL name the forward verb and the target artifact, which is the artifact that declares the edge.
- If a row's `Verb` is `specializes`, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `generalization`, and a message that names the quire-rs FR-075 `generalization` mapping as the place a specialization is declared.
- If a row's `Verb` is neither a forward key nor an inverse label of the merged `edge_types` registry, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `unknown-verb`.
- If a row's `Verb` is registered but not listed under the object type's `allowed_links`, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `verb-not-allowed`.
- If a row's `Target` is a title, a bare token that is no artifact `id` in the bundle, an `ix://` identity of the bundle's package that names no bundle artifact, or an `ix://` identity of a package that is neither the bundle's nor imported, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `target-not-id`.
- If a bundle target does not satisfy the verb's `allowed_links` entry, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `target-not-allowed`.
- If a row's `Multiplicity` cell is empty or does not match the FR-071 multiplicity grammar, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `multiplicity`.
- If a row's nonempty `Source Multiplicity` cell does not match the FR-071 multiplicity grammar, then Quire SHALL emit `semantic.invalid-model-cell` at the row with `reason` `source-multiplicity`. Both bound diagnostics SHALL name the failing column.
- Quire SHALL validate frontmatter graph edges and typed domain rows independently. A graph edge with the same verb and resolved target as a typed row SHALL leave the typed row's admission unchanged. Quire SHALL derive no `RelationDecl` from a frontmatter edge.

### Diagnostics and availability

- Every diagnostic this requirement emits (`semantic.feature-not-extractable`, `semantic.invalid-model-cell`, `semantic.duplicate-model-entry`, `semantic.duplicate-section`, `semantic.relationships-no-block`, `semantic.relationships-no-vocabulary`, `semantic.unresolved-target`) SHALL carry `section` and `reason`. quire-rs FR-075 defines that shape for `semantic.feature-not-extractable`; this requirement extends it to the other codes.
- `section` SHALL be `Relationships` for a diagnostic inside a `## Relationships` section, `preamble` for the preamble, and the heading text of any other section (quire-rs FR-075).
- Every diagnostic message SHALL name the artifact path, the section, and the feature `relationships` (quire-rs FR-075).
- Every `sourceSpan` SHALL cover the declaring line: `startLine` and `endLine` that line, `startColumn` 1, and `endColumn` one past the line's byte length.
- When `semantic.mappings` names `relationships` and the artifact has no `## Relationships` section, Quire SHALL report `availability.relations` `not_applicable` (quire-rs FR-071 absent section).
- When `semantic.mappings` names `relationships` and the table has a header and no rows, Quire SHALL report `availability.relations` `available`, not lossy, with empty `relations` (quire-rs FR-070 empty typed table).
- When every row maps without error, Quire SHALL report `availability.relations` `available` and not lossy.
- When `semantic.mappings` names `relationships` and the `## Relationships` section holds no block, Quire SHALL report `availability.relations` `not_applicable`.
- If any row, header, block, or section of the relationships feature carries an error, then Quire SHALL report `availability.relations` `unavailable` with reason `entry-errors: lines <lines>` and omit `relations` and its record projections.
- `<lines>` SHALL be the error lines, sorted ascending, deduplicated, and joined with `, ` (a comma and one space), for example `entry-errors: lines 20, 21`.

## Constraints

| ID | Constraint | Type | Validation |
|---|---|---|---|
| FR-104-CON-1 | Quire SHALL take relationship category, composition and inverse label independently from the corresponding fields of the forward verb's registry entry. | Correctness | Fixture inspection |

> **CR note (2026-09-30, agent-ix/quoin#658):** FR-104-CON-2 is withdrawn. It required the golden
> fixtures to record the `agent-ix/spec-artifacts-iso` and
> `agent-ix/spec-objects-business` revisions their context comes from, which is
> a record of pinned revisions, not behaviour; the `revision` fields are removed
> from quoin's copies of the goldens. TC-1726 is withdrawn with it. The
> matrix and Dependencies no longer cite the quire-rs commit the delegated tests
> ran at. The id is not reused.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-104-AC-1 | `relationships.md` rows `overlay \| references \| FR-005 \| 1..1`, `entries \| contains \| FR-007 \| 0..*`, `predecessor \| references \| FR-006 \| 0..1`, and `aggregate \| aggregates \| FR-007 \| 0..*` yield one ordered `RelationDecl[]` in which `references` is traceability with `composite: false` and the two composition verbs are structural with `composite: true` (`contains.inverse: contained_in` and `aggregates.inverse: part_of` in the registry). Each target is qualified under `ix://agent-ix/config-service/`, each explicit target bound is retained, and each absent source bound becomes `0..*` with no upper bound. Every element validates against `RelationDecl.json` and carries its row's `name` and full `sourceSpan`. | Test |
| FR-104-AC-2 | `verb-unknown` (`belongs_to`) has `reason` `unknown-verb`; `verb-inverse-label` (`composed_by`) has `reason` `inverse-verb` with a message containing `composes` and `FR-005`; `verb-not-allowed` (`depends_on`) has `reason` `verb-not-allowed`; `verb-specializes` has `reason` `generalization`; each is `semantic.invalid-model-cell` at the row. | Test |
| FR-104-AC-3 | `target-title`, `target-undeclared-id`, `target-own-package-undeclared-id` (`ix://agent-ix/config-service/FR-999`), and `target-qualified-not-imported` have `reason` `target-not-id`; `target-not-allowed-object-type` (`references` → nested_entity `FR-007`) and `target-not-allowed-behavioral` (`references` → behavioural `FR-010`) have `reason` `target-not-allowed`; `target-qualified-import` carries `ix://agent-ix/spec-artifacts-iso/FR-001` verbatim with no diagnostic. | Test |
| FR-104-AC-4 | `multiplicity-malformed` (`one`), `multiplicity-inverted` (`5..2`), and `multiplicity-empty` have `semantic.invalid-model-cell` with `reason` `multiplicity` at the row, naming `Multiplicity`. The same malformed or inverted bound in `Source Multiplicity` with a valid `Multiplicity` yields exactly one row error with reason `source-multiplicity`, naming `Source Multiplicity`. If both bounds are malformed, the target error is the only diagnostic for the row. | Test |
| FR-104-AC-5 | `name-not-identifier` has `reason` `name-not-identifier` and `duplicate-name` has `semantic.duplicate-model-entry` with `reason` `duplicate-name` at line 21. A frontmatter graph edge and a typed row with the same verb and resolved target yield one graph edge and one `RelationDecl`, without a duplicate-entry diagnostic for the pair. A frontmatter-only edge yields no `RelationDecl`. | Test |
| FR-104-AC-6 | `column-missing`, `column-extra`, `bullet-list`, and `list-after-table` (a list after a valid table, at the list's line) have `semantic.feature-not-extractable` with `section` `Relationships` and `reason` `relationships`; `second-table` has `semantic.duplicate-section` `reason` `second-table` and `second-section` has `reason` `second-section`, each with `availability.relations` `unavailable`. | Test |
| FR-104-AC-7 | Under `mappings: [typed-table]`, `mapping-not-declared` has `semantic.feature-not-extractable` at the header with `section` `Relationships`, `subset-header-unowned-section` (`Name \| Target` under `## Associations`) has it with `section` `Associations`, `preamble-table` has it with `section` `preamble`, and `prose-without-mapping` has no diagnostic and no `availability.relations`. | Test |
| FR-104-AC-8 | `good-and-bad-rows` has no `relations` and `availability.relations` `unavailable` with reason `entry-errors: lines 21`; `two-error-lines` has reason `entry-errors: lines 20, 21`; `header-only` is `available` with empty `relations`; `section-absent` is `not_applicable`; `first-failing-check-only` (a row failing the verb, target, and multiplicity checks) has exactly one diagnostic, `inverse-verb`. | Test |
| FR-104-AC-9 | Under the token, `token-table-other-section` (the exact header under `## Associations`) has `semantic.feature-not-extractable` with `section` `Associations` and `token-preamble-table` has it with `section` `preamble`, each with `availability.relations` `unavailable`; `prose-only-section` has the warning `semantic.relationships-no-block` at the heading with `reason` `no-block` and `availability.relations` `not_applicable`. | Test |
| FR-104-AC-10 | `no-relation-vocabulary` (rows that would fail the verb and multiplicity checks) has exactly one diagnostic, the advisory `semantic.relationships-no-vocabulary` at the heading, no `relations`, and `availability.relations` `unavailable` with reason `no-relation-vocabulary`; `no-bundle-index` lowers both rows under `ix://agent-ix/config-service/`, with the advisory `semantic.unresolved-target` `reason` `no-bundle-index` naming `FR-005` at its row, no diagnostic for the artifact's own `FR-006`, and `availability.relations` `available`, not lossy; `no-bundle-index-title-target` (`Config Overlay`) is still `target-not-id`; `no-relation-vocabulary-second-table` has only `semantic.duplicate-section` with reason `entry-errors: lines 22` and no vocabulary advisory; `no-bundle-index-bad-multiplicity` has only the `multiplicity` error and no advisory; `no-bundle-index-own-package-identity` carries `ix://agent-ix/config-service/FR-005` verbatim with the `no-bundle-index` advisory. | Test |
| FR-104-AC-11 | `no-bundle-index-mixed-rows` (`references FR-005 1..1`, which passes its checks, and `references FR-006 many`) has exactly one diagnostic, the `multiplicity` error at line 21, no `semantic.unresolved-target` advisory, no `relations`, and `availability.relations` `unavailable` with reason `entry-errors: lines 21`. | Test |
| FR-104-AC-12 | `no-bundle-package` (rows that would fail the verb and multiplicity checks) has exactly one diagnostic, the advisory `semantic.relationships-no-bundle-package` at the heading with `reason` `no-bundle-package`, no `relations`, and `availability.relations` `unavailable` with reason `no-bundle-package`; `no-bundle-package-second-table` has only `semantic.duplicate-section` with reason `entry-errors: lines 22` and no bundle-package advisory. | Test |
| FR-104-AC-13 | A table with the final `Source Multiplicity` column yields target `1..*` and source `2..4` from a row with those bounds, and source `0..*` from a row with a blank source cell. A row under the four-column header yields the same default. Putting `Source Multiplicity` before `Multiplicity` or omitting `Multiplicity` yields `semantic.feature-not-extractable` at the header. | Test |
| FR-104-AC-14 | A forward registry verb with an inverse and `composite: false` preserves `composite: false`. A registry verb with `composite: true` and no inverse preserves `composite: true`. Each produces one typed row. An `emits` row in a record whose schema projects `emits` and has no `relations` key yields its target in `record.emits` and an intact `RelationDecl` in the typed extraction. | Test |
| FR-104-AC-15 | Two admitted rows with distinct names and the same forward verb and resolved target yield two typed declarations in row order. The declarations retain their distinct names and row spans, and Quire emits no duplicate diagnostic for the pair. | Test |

## Dependencies

- **Upstream**: [FR-070](./FR-070-semantic-module-manifest-extension.md), [FR-071](./FR-071-typed-properties-mapping.md) (multiplicity grammar), [FR-072](./FR-072-invariants-and-operations-mapping.md) (`SourceLocus` and availability), semantic-core `RelationDecl`/`Multiplicity`/`SourceLocus` (`agent-ix/filament-core-data` FR-028, FR-031), quire-rs FR-033 `optional_columns`, FR-040 edge registry and `target_satisfies`, FR-041 inverse edges, and FR-075 diagnostic shape, refusal rule and `generalization` mapping
- The typed carrier rollout requires semantic-core to add `name`, `sourceSpan` and `sourceMultiplicity` to `RelationDecl`, and quire-rs FR-076 to retain complete typed extraction alongside record projections. The quire-rs FR-081 nested `recordRelations` carrier is outside this change.
- **Downstream**: `agent-ix/quire-rs#418` (PR agent-ix/quire-rs#436; quire-rs FR-076), `agent-ix/quoin#557` (quoin-quire passes the bundle package to `validate_document_in_bundle`), `agent-ix/filament-core-data` FR-094 (`RelationDecl` from extraction, `agent-ix/filament-core-data#156`)
