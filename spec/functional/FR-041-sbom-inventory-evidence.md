---
id: FR-041
title: "SBOM inventories as run evidence"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/StR-004"
    type: "traces_to"
  - target: "ix://agent-ix/quoin/FR-033"
    type: "extends"
  - target: "ix://agent-ix/quoin/FR-040"
    type: "requires"
  - target: "ix://agent-ix/quoin/FR-150"
    type: "references"
  - target: "ix://agent-ix/dossier/FR-141"
    type: "references"
---

# FR-041: SBOM inventories as run evidence

## Description

The verification catalog declares `sca-sbom` and nothing could discharge it. `quoin` SHALL read
CycloneDX and SPDX inventories through the FR-033 adapter registry, so a supply-chain obligation has a
discharge path.

### The record shape was a real question, and FR-040 answered it

`agent-ix/quoin#116` was **deliberately deferred** — not dropped — because the shape depended on a
consumer that did not exist:

> If the answer is *"an SBOM's presence at HEAD discharges a supply-chain obligation"*, this is a thin
> freshness record and barely needs an adapter. If the answer is *"the assurance case argues over the
> SBOM's contents"*, the evidence is the cross-product of the SBOM and an advisory scan.

FR-040 is that consumer, and its answer is legible in what it renders. **An argument evidence leaf is one
line per obligation** — statement, supported-or-open, and the auditor's reason. It renders no
component list, and could not usefully: an assurance case is read by a person, and a thousand-row
inventory inside an argument is not an argument.

So the claim an SBOM supports is *"a complete inventory was produced"* — a **run
record**. Contents-level judgement, *component X at version Y carries advisory Z*, is finding-shaped
and already lands through `cargo-audit` and SARIF (FR-034).

**There is no third record type**, which is the outcome the deferral was protecting: building the
intake before the consumer existed is how a record type gets a shape nothing needs.

### One entry per component, and the reason is vacuity

The obvious alternative is a single entry carrying the component count in `score`. It is wrong, and
the way it is wrong is instructive: **an SBOM listing nothing would be indistinguishable from a
healthy one** without a new check to notice.

As entries, an empty inventory produces zero entries, and `vacuous-evidence` (FR-034) names it with
no new machinery — *a tool that ran and found nothing* is precisely what that check exists to catch.
The general rule earns its keep here: model the thing so the existing checks apply, rather than
summarise it and then re-derive what the summary lost.

### Identity is the purl, from wherever the format keeps it

CycloneDX carries `purl` at the component; SPDX 2.3 keeps it in
`externalRefs[referenceType = purl]`, while SPDX 3.0 JSON-LD carries it in
`software_packageUrl` or an `externalIdentifier` of type `packageUrl`. Reading
`name` alone would give the same component two identities depending on which
tool produced the document, and a binding is only as good as the identity it
names.

An SPDX package can state several purls, for example one of its registry and one of its source repository. They name one
component, so it has one entry, under the first purl. The inventory keeps the others, a ban of any of them holds
([FR-150](./FR-150-licence-and-ban-policy-findings.md)), and the answer of `evidence record` names them.

Where a component carries neither purl nor name it gets **no entry and no invented name**. A fabricated symbol
binds to nothing *and* inflates the count that proves the inventory is non-empty — it would make an
unreadable SBOM look healthier than an empty one. It is not left out in silence either: the answer of
`evidence record` counts such components and names their places in `unrepresented` (FR-034, "Nothing is left out
in silence").

### Every component at every depth

A CycloneDX component can hold `components` of its own, for example the libraries bundled in a jar or in an
application image. The reader SHALL return the components of every depth, in document order, a component before
those in it. The components in `metadata.component` belong to the inventory too. The described product itself
does not, nor do the tools that made the document (`metadata.tools`), `services`, or the history of a component
(`pedigree`). SPDX has no nesting: every package is in one list. For SPDX 3 a `software_Package` and its
subtypes `ai_AIPackage` and `dataset_DatasetPackage` are packages.

cargo-cyclonedx lists the library and the programs that a product is built into in `metadata.component.components`,
with the package and version of the product. These are the product and no part of it. Read as components, they would
be judged by the licence policy for the parts of the product. So an entry there whose purl has the type, namespace,
name and version of the product's own purl is counted in the answer and not in the inventory.

There is one reader and one inventory type. The run adapter and the licence check ([FR-150](./FR-150-licence-and-ban-policy-findings.md))
both use it, so neither can see a component that the other misses.

The reader SHALL refuse a document whose list of components or packages is not a list, or whose entry in it is
not an object, with its place. JSON nested deeper than 128 levels is refused by the parser.

A document can state that it does not list everything. The answer of `evidence record` names this in
`unrepresented`, and the inventory is recorded:

- a CycloneDX `compositions` entry whose `aggregate` is anything but `complete`;
- the other SPDX documents that an SPDX document refers to, whose packages are not read
  (`externalDocumentRefs` in SPDX 2.3, `import` in SPDX 3).

### An unrecognised document is refused

Zero entries is a real finding about the consumer's build. A file the adapter could not read must not
be able to masquerade as one, so a document that is neither CycloneDX nor SPDX raises rather than
returning nothing.

### Which obligation an SBOM discharges is stated, not inferred

An SBOM entry is a component, and carries no trace id, so the join a test result makes (entry → trace id →
obligation) has nothing to read. The recorder therefore states the obligation, as a scan's recorder does
(FR-034-AC-16): `quoin evidence record --adapter sbom --discharges <obligation-id>` adds the stated id to
every entry as a trace id, so the inventory binds through the same join and under the same rules as any run
— each passing component is a symbol bound to the obligation, an id no obligation states is reported
`unmatched` (checked against the obligations directly, so an inventory listing nothing still reports it), and an
inventory listing nothing has no entry to bind and discharges nothing.

`--discharges` is accepted on the sbom adapter, on finding-shaped recordings and on the `differential-report` adapter
([FR-152](./FR-152-analysis-run-entry-link-to-obligation.md)), on the `fsl-monitor` adapter
([FR-277](./FR-277-fsl-monitor-run-evidence.md)) and on the `fsl-monitor-session` adapter
([FR-280](./FR-280-run-and-record-a-monitoring-session.md)). For `fsl-monitor`, the stated criterion id is copied to each represented clause entry; the store binds only passing symbols, while a failing entry remains visible as recorded evidence and cannot satisfy the criterion. It is **refused on every other run adapter** with an error naming the adapter: a test run derives what it discharges from the trace ids its entries carry, and stating an obligation on one would let a failing suite discharge it.

### quoin does not generate the SBOM

The consumer's CI produces it (ADR-0011 invariant 1). This reads what was produced.

### SPDX 3.0 JSON-LD package declarations

The reader accepts SPDX 3.0 JSON-LD with the versioned SPDX global context and
reads `software_Package` elements from `@graph`. Package URL, package name and
version are read from the package element. `suppliedBy` references an Agent
element whose authored `name` is the supplier name. A package's declared
licence is read from its `hasDeclaredLicense` relationship to a licensing
element. Unresolved identities are not invented, and missing optional values
remain absent. The resulting components have the same shape as the matching
SPDX 2.3 packages in the run adapter. Dossier v0.1.0 uses Quoin v0.46.0 for
SOUP promotion and accepts CycloneDX and SPDX 2.3 there. Every graph element
must have a unique SPDX identifier. A
missing or duplicate identifier refuses the document. A `suppliedBy` target
that does not resolve to an Agent, Person, Organization or SoftwareAgent
contributes no supplier. Person, Organization and SoftwareAgent are concrete
Agent kinds; Tool is not a supplier kind.

### The reader exposes declared licences, and judges none

The reader also exposes, for each component it returns, the licences the document declares, each kept as written with
a kind: `id` (a CycloneDX `license.id`, or an SPDX declared-licence value that is a single identifier with no
whitespace, parenthesis or operator), `name` (a CycloneDX `license.name`), `expression` (a CycloneDX `expression`, or
any other SPDX value) or `unreadable` (a CycloneDX `licenses` entry with no readable `license.id`, `license.name` or
`expression` text, because each is absent, empty or not a string). An `unreadable` licence carries no text: the reader
never exposes the JSON of an entry as licence text. For SPDX 3, a declared
expression is exposed using the same identifier/expression classification as
SPDX 2.3. `NONE` and `NOASSERTION` are exposed as no declared licence;
`licenseText` without an identifier or expression is unreadable and its full
text is never projected into a licence name. An SPDX 2.3 `licenseDeclared` of
`NOASSERTION` or `NONE` has the same absent result. Nothing is exposed where
none is declared. This is data for callers ([FR-150](./FR-150-licence-and-ban-policy-findings.md)); the run entries it
emits are unchanged, and the reader judges no licence (FR-041-CON-3).

### The reader exposes the declared supplier's name, and judges none

The reader also exposes, for each component it returns, the name of the supplier the document declares: a
CycloneDX component's `supplier.name` as written, or the name in an SPDX package's `supplier` value. An SPDX 2.3
`supplier` (clause 7.5) is `NOASSERTION`, or `Person:` or `Organization:` followed by the name and an optional
`(<email>)`. The reader exposes the name without that prefix, the surrounding spaces and the email. The final
parenthesised group is taken as the email only where it contains `@` or is empty, so a parenthesis that belongs to
the name is kept. An SPDX value with neither prefix is kept as written. An absent value, an empty or
whitespace-only value, a prefix with no name, and an SPDX value of `NOASSERTION` or `NONE` are exposed as no
supplier. The record that receives the supplier has one `supplier` string and no field for its kind or its contact
address, so neither is exposed. This is data for
callers ([FR-141](ix://agent-ix/dossier/FR-141)); the run entries it emits are unchanged.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-041-AC-1 | A CycloneDX document yields one passing entry per component at every depth, `metadata.component.components` included, identified by purl. | Test |
| FR-041-AC-2 | An SPDX 2.3 document is read through its purl external refs, and SPDX 3.0 JSON-LD through `software_packageUrl` or an `externalIdentifier` whose type is `packageUrl`, not package names. | Test |
| FR-041-AC-3 | An inventory listing nothing yields no entries, so the existing vacuity check names it. | Test |
| FR-041-AC-4 | A document that is neither format is refused, not read as empty. | Test |
| FR-041-AC-5 | A component with neither purl nor name, at any depth, yields no entry and no invented identity; the answer counts such components and names the first places. | Test |
| FR-041-AC-6 | The adapter is selected by `--adapter sbom` and by the tools that emit these formats. | Test |
| FR-041-AC-7 | `--discharges` on an SBOM recording binds the stated obligation to the components it listed; without `--discharges` the SBOM binds nothing. | Test |
| FR-041-AC-8 | A `--discharges` id that no obligation states is reported `unmatched` and binds nothing, including when the inventory lists no component. | Test |
| FR-041-AC-9 | `--discharges` on a run adapter other than sbom, differential-report and fsl-monitor is refused with an error naming the adapter, and records nothing. On fsl-monitor it is copied to each represented clause entry, and the store binds only passing clause symbols. | Test |
| FR-041-AC-10 | For a CycloneDX component with a `license.id`, one with a `license.name`, one with an `expression` and one with no `licenses`, the reader exposes the declared text as written for the first three and nothing for the last; SPDX 2.3 declared-licence values and SPDX 3.0 JSON-LD `hasDeclaredLicense` relationships expose equivalent id, expression and absent values (`NONE` and `NOASSERTION` are absent); SPDX 3 accepts a `simplelicensing_LicenseExpression` target, while unrelated element kinds are unreadable. SPDX 3 `licenseText` alone is unreadable and never exposed as a name. The run entries emitted for matching documents are byte-identical to those emitted before licences were exposed. | Test |
| FR-041-AC-11 | For a CycloneDX component with a `supplier.name`, one with an empty `supplier.name` and one with no `supplier`, the reader exposes the name as written for the first and nothing for the others. For SPDX 2.3, it removes a `Person:` or `Organization:` prefix and optional final email group, trims the name's surrounding spaces, keeps a bare value as written, and exposes no supplier for empty/prefix-only, `NONE` or `NOASSERTION` values. SPDX 3.0 JSON-LD `suppliedBy` references to Agent, Person, Organization or SoftwareAgent elements expose equivalent supplier names, while absent, unresolved, Tool or other wrong-kind targets expose no supplier. The run entries emitted for matching documents are byte-identical to those emitted before supplier was exposed. | Test |
| FR-041-AC-12 | A CycloneDX component whose `licenses` entry is `{"license":{"url":"https://example.org/l"}}`, and one whose entry is `{"license":{"name":""}}`, each expose one licence of kind `unreadable` with no text, and a component with one readable and one unreadable entry exposes both, in document order. | Test |
| FR-041-AC-13 | `quoin evidence record --adapter sbom` refuses an SPDX 3 JSON-LD graph containing a missing or duplicate element identifier. It writes no run and does not fall back to SPDX 2.3 parsing when legacy SPDX 2.3 fields are present. | Test |
| FR-041-AC-14 | In an SPDX 3 `hasDeclaredLicense` relationship, only a `simplelicensing_LicenseExpression` graph target is read as an expression; an Organization or other unrelated graph target is unreadable. The standard `/terms/Licensing/None` and `/terms/Licensing/NoAssertion` IRIs mean no declared licence, matching SPDX 2.3 `NONE` and `NOASSERTION`. | Test |
| FR-041-AC-15 | A list of components or packages that is not a list, and an entry in it that is not an object, are refused with the place; a document nested deeper than 128 levels is refused without a crash, and one with 60 levels of components is read whole. | Test |
| FR-041-AC-16 | A CycloneDX `compositions` entry with an `aggregate` other than `complete`, and a reference to another SPDX document in SPDX 2.3 and in SPDX 3, are each named in the answer, and the inventory is recorded. | Test |
| FR-041-AC-17 | An SPDX 3 `ai_AIPackage` and a `dataset_DatasetPackage` are read as packages. | Test |
| FR-041-AC-18 | A package that states several purls, in SPDX 2.3 or in each form that SPDX 3 allows, is one component. Its first purl names its entry, the inventory holds the others, and the answer counts them and names the first ten. An identifier that an SPDX 3 document names and does not hold is counted. | Test |
| FR-041-AC-19 | An entry of `metadata.component.components` with the package and version of the described product is not in the inventory; the answer counts such entries. The components in it, and an entry of another package or version, are in the inventory. | Test |

## Constraints

| ID | Constraint | Type | Validation |
|----|-----------|------|------------|
| FR-041-CON-1 | quoin SHALL NOT generate an SBOM. The consumer's CI produces it (ADR-0011 invariant 1). | Design | Inspection |
| FR-041-CON-2 | quoin SHALL NOT introduce a record type for inventories. An SBOM is a run record; advisory findings are FR-034's. | Design | Inspection |
| FR-041-CON-3 | The SBOM reader SHALL NOT judge the inventory's contents. Whether a component's version or licence passes is the auditor's and the consumer's gate policy; the only evaluation of a licence is FR-150's application of a policy a person authored, which reports and does not decide. | Design | Inspection |
| FR-041-CON-4 | The adapter SHALL NOT declare an `evidenceKind`. The catalog and the suite registry already carry that vocabulary. | Design | Test |

## Dependencies

- **Downstream**: [Dossier FR-141](ix://agent-ix/dossier/FR-141) uses the parsed inventory for SOUP promotion.

- **Upstream**: [FR-033](./FR-033-evidence-format-adapters.md) (the registry), [FR-040](./FR-040-assurance-case-view.md) (the consumer whose rendering settled the record shape), [FR-034](./FR-034-finding-shaped-evidence.md) (where advisory findings land)
- **Downstream**: [FR-141](ix://agent-ix/dossier/FR-141), [FR-150](./FR-150-licence-and-ban-policy-findings.md). This closes the adapter family opened by `agent-ix/quoin#91`.
