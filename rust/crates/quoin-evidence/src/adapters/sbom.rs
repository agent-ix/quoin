// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `CycloneDX` and SPDX inventories → run entries, one per component (FR-041).
//!
//! **What an SBOM leaf in an assurance case contains, and why that settles the
//! record shape.** agent-ix/quoin#116 deferred this until FR-040 existed,
//! because the question was whether a supply-chain obligation is discharged by
//! an SBOM's *presence* or by its *contents*. FR-040 answered it: an argument
//! evidence leaf renders one line per obligation and does not render component
//! lists. So the claim an SBOM supports is **"a complete inventory was produced
//! at this commit"**, which is a run record.
//!
//! **One entry per component, deliberately.** The alternative — a single entry
//! with the count in `score` — makes an empty SBOM indistinguishable from a
//! healthy one without a new check. As entries, an inventory listing nothing
//! produces no entries, and `vacuous-evidence` reports it with no new machinery.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use serde_json::Value;

use super::{AdapterResult, UnrepresentedResult};
use crate::error::EvidenceError;
use crate::types::{Outcome, RunEntry};

/// Read a member as a string, the way `typeof x === "string"` does: a number or
/// a `null` is not a string and does not become one.
fn string_member<'a>(object: &'a Value, name: &str) -> Option<&'a str> {
    object.get(name).and_then(Value::as_str)
}

/// One licence a component declares, kept as written. The reader judges none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclaredLicence {
    /// A `CycloneDX` `license.id`, or an SPDX value that is one identifier.
    Id(String),
    /// A `CycloneDX` `license.name`.
    Name(String),
    /// A `CycloneDX` `expression`, or any other SPDX value.
    Expression(String),
    /// A `CycloneDX` `licenses` entry with no readable `license.id`,
    /// `license.name` or `expression` text. It has no text: the JSON of an
    /// entry is never licence text.
    Unreadable,
}

impl DeclaredLicence {
    /// The text as the document wrote it; `None` for an unreadable entry.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Id(text) | Self::Name(text) | Self::Expression(text) => Some(text),
            Self::Unreadable => None,
        }
    }
}

/// One component of an inventory, as the reader returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbomComponent {
    /// The purl, else `name@version`, else `name`: the identity a run entry carries.
    pub symbol: String,
    /// The purl, when the document states one.
    pub purl: Option<String>,
    /// The licences it declares, in document order. Empty when it declares none.
    pub licences: Vec<DeclaredLicence>,
    /// The name of the supplier the document declares: a `CycloneDX`
    /// `supplier.name` as written, or an SPDX `supplier` without its `Person:`
    /// or `Organization:` prefix and its email. `None` where it is absent or
    /// names nobody, or is an SPDX `NOASSERTION` or `NONE` (in `CycloneDX`
    /// those words are names).
    pub supplier: Option<String>,
}

/// A component with neither purl nor name. It has no identity, so it is never
/// an entry; a reader that judges components still has to see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnidentifiedComponent {
    /// Where it stands in the document, such as `components[2].components[0]`.
    pub place: String,
    /// The licences it declares, in document order.
    pub licences: Vec<DeclaredLicence>,
}

/// All that an inventory lists, and what it says that it does not list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inventory {
    /// The components of every depth, in document order, each before those
    /// nested in it.
    pub components: Vec<SbomComponent>,
    /// The components without an identity, in the same order.
    pub unidentified: Vec<UnidentifiedComponent>,
    /// Statements of the document that its list is not complete.
    pub incomplete: Vec<UnrepresentedResult>,
}

/// How many places of unidentified components a message names.
const NAMED_PLACES: usize = 10;

impl Inventory {
    /// What the record of this inventory does not carry: the number and the
    /// first places of the unidentified components, and what the document says
    /// is missing. `None` when there is nothing to name.
    #[implements("FR-041-AC-5", "FR-041-AC-16")]
    pub(super) fn unrepresented(&self) -> Option<Vec<UnrepresentedResult>> {
        let mut items = Vec::new();
        if !self.unidentified.is_empty() {
            let count = self.unidentified.len();
            let mut places: Vec<&str> = self
                .unidentified
                .iter()
                .take(NAMED_PLACES)
                .map(|component| component.place.as_str())
                .collect();
            if count > NAMED_PLACES {
                places.push("and more");
            }
            items.push(UnrepresentedResult {
                symbol: "sbom".to_owned(),
                state: "unidentified".to_owned(),
                reason: format!(
                    "components with neither a purl nor a name: {count}, at {}",
                    places.join(", ")
                ),
            });
        }
        items.extend(self.incomplete.iter().cloned());
        (!items.is_empty()).then_some(items)
    }

    /// Add what one entry of the document lists.
    fn push(
        &mut self,
        place: String,
        (purl, name, version): (Option<&str>, Option<&str>, Option<&str>),
        licences: Vec<DeclaredLicence>,
        supplier: Option<String>,
    ) {
        match symbol(purl, name, version) {
            Some(symbol) => self.components.push(SbomComponent {
                symbol,
                purl: purl.filter(|value| !value.is_empty()).map(str::to_owned),
                licences,
                supplier,
            }),
            None => self
                .unidentified
                .push(UnidentifiedComponent { place, licences }),
        }
    }

    fn names_other_documents(&mut self, member: &str, count: usize) {
        if count > 0 {
            self.incomplete.push(UnrepresentedResult {
                symbol: "sbom".to_owned(),
                state: "external".to_owned(),
                reason: format!(
                    "other SPDX documents named in `{member}`, whose packages are not read: {count}"
                ),
            });
        }
    }
}

/// Parse a `CycloneDX` or SPDX JSON inventory.
///
/// # Errors
///
/// As [`read_inventory`].
pub fn parse_sbom(raw: &str) -> Result<AdapterResult, EvidenceError> {
    // No `tool` here: run-shaped adapters do not report one, and the record
    // takes it from `--tool` at record time.
    let inventory = read_inventory(raw)?;
    let unrepresented = inventory.unrepresented();
    let entries = inventory
        .components
        .into_iter()
        .map(|component| RunEntry::new(component.symbol, Outcome::Pass))
        .collect();
    Ok(AdapterResult {
        unrepresented,
        ..AdapterResult::from_entries(entries)
    })
}

/// Read every component of a `CycloneDX` or SPDX JSON inventory, with the
/// licences it declares (FR-041-AC-10). SPDX 2.3 packages and SPDX 3 JSON-LD
/// software packages use their format's package URL property when present. The
/// one SBOM reader: [`parse_sbom`] and the licence-policy adapter (FR-150-CON-1)
/// both go through it.
///
/// # Errors
///
/// Refuses input that is not JSON or is nested deeper than the parser allows,
/// input that is not a JSON object, a document that is neither a `CycloneDX`
/// nor an SPDX inventory, a list of components or packages that is not a list,
/// and an entry in it that is not an object.
pub fn read_inventory(raw: &str) -> Result<Inventory, EvidenceError> {
    let document: Value = serde_json::from_str(raw).map_err(|error| {
        EvidenceError::adapter(
            "sbom",
            format!(
                "not JSON: {error}. CycloneDX and SPDX both have JSON serialisations; the tag-value SPDX form is not read here."
            ),
        )
    })?;
    // `typeof document !== "object"` in the retained source, where `typeof []`
    // IS `"object"` and `typeof null` is too — so an array reaches the format
    // discrimination below and only a scalar or `null` is refused here.
    if !(document.is_object() || document.is_array()) {
        return Err(EvidenceError::adapter("sbom", "expected a JSON object"));
    }
    // `bomFormat` is a string constant, so only the exact string selects this
    // format.
    if string_member(&document, "bomFormat") == Some("CycloneDX") {
        cyclone_dx_inventory(&document)
    } else if document.get("@context").is_some_and(spdx3_context) {
        spdx3_inventory(&document)
            .ok_or_else(|| EvidenceError::adapter("sbom", "invalid SPDX 3 JSON-LD document"))
    } else if string_member(&document, "spdxVersion").is_some() {
        spdx_inventory(&document)
    } else {
        Err(unrecognised(&document))
    }
}

/// The list `name` of `object`, empty where it is absent or `null`.
#[implements("FR-041-AC-15")]
fn entries<'a>(object: &'a Value, name: &str, place: &str) -> Result<&'a [Value], EvidenceError> {
    let refuse = |place: String, wanted: &str| {
        EvidenceError::adapter("sbom", format!("{place} is not {wanted}"))
    };
    let entries = match object.get(name) {
        None | Some(Value::Null) => return Ok(&[]),
        Some(Value::Array(entries)) => entries.as_slice(),
        Some(_) => return Err(refuse(format!("`{place}{name}`"), "a list")),
    };
    match entries.iter().position(|entry| !entry.is_object()) {
        Some(index) => Err(refuse(format!("`{place}{name}[{index}]`"), "an object")),
        None => Ok(entries),
    }
}

/// `CycloneDX`: the `components` of the document and of the product it
/// describes, each with the components nested in it.
#[implements("FR-041-AC-1", "FR-041-AC-5", "FR-041-AC-16")]
fn cyclone_dx_inventory(root: &Value) -> Result<Inventory, EvidenceError> {
    let mut inventory = Inventory::default();
    if let Some(product) = root.pointer("/metadata/component") {
        cyclone_dx_components(product, "metadata.component.", &mut inventory)?;
    }
    cyclone_dx_components(root, "", &mut inventory)?;
    let mut statements: BTreeMap<&str, usize> = BTreeMap::new();
    for statement in entries(root, "compositions", "")? {
        let aggregate = string_member(statement, "aggregate").unwrap_or("not_specified");
        if aggregate != "complete" {
            let count = statements.entry(aggregate).or_default();
            *count = count.saturating_add(1);
        }
    }
    inventory
        .incomplete
        .extend(statements.into_iter().map(|(aggregate, count)| {
            UnrepresentedResult {
                symbol: "sbom".to_owned(),
                state: aggregate.to_owned(),
                reason: format!(
                    "entries of `compositions` that do not say that the listed parts are complete: {count}"
                ),
            }
        }));
    Ok(inventory)
}

/// The `components` of one object, each followed by those nested in it. The
/// parser bounds the depth of the document, so this recursion is bounded.
fn cyclone_dx_components(
    parent: &Value,
    place: &str,
    inventory: &mut Inventory,
) -> Result<(), EvidenceError> {
    for (index, component) in entries(parent, "components", place)?.iter().enumerate() {
        let place = format!("{place}components[{index}]");
        inventory.push(
            place.clone(),
            (
                string_member(component, "purl"),
                string_member(component, "name"),
                string_member(component, "version"),
            ),
            cyclone_dx_licences(component),
            component
                .get("supplier")
                .and_then(|supplier| string_member(supplier, "name"))
                .filter(|name| !name.trim().is_empty())
                .map(str::to_owned),
        );
        cyclone_dx_components(component, &format!("{place}."), inventory)?;
    }
    Ok(())
}

/// `licenses`: `{"license": {"id"|"name": …}}` or `{"expression": …}` entries.
///
/// An entry that names no readable licence (no `id` or `name`, a non-string or
/// empty text, not an object) is still a declared licence the document made and
/// the reader could not read. It is exposed as unreadable with no text, so a
/// policy classes it unknown and never reads the component as all-allowed
/// because the entry vanished (FR-150: unknown is never allowed).
fn cyclone_dx_licences(component: &Value) -> Vec<DeclaredLicence> {
    component
        .get("licenses")
        .and_then(Value::as_array)
        .map_or_default(Vec::as_slice)
        .iter()
        .map(|entry| {
            let declared = if let Some(license) = entry.get("license") {
                match (string_member(license, "id"), string_member(license, "name")) {
                    (Some(id), _) => Some(DeclaredLicence::Id(id.to_owned())),
                    (None, Some(name)) => Some(DeclaredLicence::Name(name.to_owned())),
                    (None, None) => None,
                }
            } else {
                string_member(entry, "expression")
                    .map(|text| DeclaredLicence::Expression(text.to_owned()))
            };
            declared
                .filter(|licence| licence.text().is_some_and(|text| !text.is_empty()))
                .unwrap_or(DeclaredLicence::Unreadable)
        })
        .collect()
}

/// SPDX 2.3 JSON: the `packages` array.
#[implements("FR-041-AC-2", "FR-041-AC-5", "FR-041-AC-16")]
fn spdx_inventory(root: &Value) -> Result<Inventory, EvidenceError> {
    let mut inventory = Inventory::default();
    for (index, package) in entries(root, "packages", "")?.iter().enumerate() {
        let locator = package
            .get("externalRefs")
            .and_then(Value::as_array)
            .map_or_default(Vec::as_slice)
            .iter()
            .find(|reference| string_member(reference, "referenceType") == Some("purl"))
            .and_then(|reference| string_member(reference, "referenceLocator"));
        inventory.push(
            format!("packages[{index}]"),
            (
                locator,
                string_member(package, "name"),
                string_member(package, "versionInfo"),
            ),
            spdx_licence(package).into_iter().collect(),
            string_member(package, "supplier")
                .and_then(spdx_supplier)
                .map(str::to_owned),
        );
    }
    inventory.names_other_documents(
        "externalDocumentRefs",
        entries(root, "externalDocumentRefs", "")?.len(),
    );
    Ok(inventory)
}

/// The SPDX 3 element types that are packages: `software_Package` and its
/// subtypes.
const SPDX3_PACKAGES: [&str; 3] = ["software_Package", "ai_AIPackage", "dataset_DatasetPackage"];

/// SPDX 3 JSON-LD: package elements in the flat `@graph`.
#[implements(
    "FR-041-AC-2",
    "FR-041-AC-10",
    "FR-041-AC-11",
    "FR-041-AC-13",
    "FR-041-AC-16",
    "FR-041-AC-17"
)]
fn spdx3_inventory(root: &Value) -> Option<Inventory> {
    let graph = root.get("@graph")?.as_array()?;
    let mut elements = BTreeMap::new();
    let mut licences_by_package: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for element in graph {
        let id = spdx3_id(element)?;
        if elements.insert(id, element).is_some() {
            return None;
        }
        if string_member(element, "type") == Some("Relationship")
            && string_member(element, "relationshipType") == Some("hasDeclaredLicense")
            && let Some(package_id) = string_member(element, "from")
        {
            licences_by_package
                .entry(package_id)
                .or_default()
                .push(element);
        }
    }
    let mut inventory = Inventory::default();
    let mut other_documents: usize = 0;
    for (index, element) in graph.iter().enumerate() {
        let kind = string_member(element, "type");
        if kind == Some("SpdxDocument") {
            let imported = match element.get("import") {
                None | Some(Value::Null) => 0,
                Some(Value::Array(imported)) => imported.len(),
                Some(_) => 1,
            };
            other_documents = other_documents.saturating_add(imported);
        }
        if !kind.is_some_and(|kind| SPDX3_PACKAGES.contains(&kind)) {
            continue;
        }
        inventory.push(
            format!("@graph[{index}]"),
            (
                spdx3_package_url(element),
                string_member(element, "name"),
                string_member(element, "software_packageVersion")
                    .or_else(|| string_member(element, "packageVersion")),
            ),
            spdx3_id(element).map_or_else(Vec::new, |id| {
                spdx3_licences(licences_by_package.get(id), &elements)
            }),
            spdx3_supplier(&elements, element),
        );
    }
    inventory.names_other_documents("import", other_documents);
    Some(inventory)
}

/// The SPDX 3 global context URL is versioned independently of the package
/// properties. JSON-LD permits multiple context URLs, so accept an array that
/// contains the SPDX context as well as the usual single string.
fn spdx3_context(context: &Value) -> bool {
    let is_spdx_context = |value: &str| {
        value.starts_with("https://spdx.org/rdf/3.") && value.ends_with("/spdx-context.jsonld")
    };
    match context {
        Value::String(value) => is_spdx_context(value),
        Value::Array(values) => values
            .iter()
            .any(|value| value.as_str().is_some_and(is_spdx_context)),
        _ => false,
    }
}

/// The identifier alias used by SPDX 3 JSON-LD, or its native JSON-LD key.
fn spdx3_id(element: &Value) -> Option<&str> {
    string_member(element, "spdxId").or_else(|| string_member(element, "@id"))
}

/// A package URL is a direct package property in SPDX 3. An SPDX 3
/// `ExternalIdentifier` of type `packageUrl` is also a valid representation.
fn spdx3_package_url(package: &Value) -> Option<&str> {
    string_member(package, "software_packageUrl")
        .or_else(|| string_member(package, "packageUrl"))
        .or_else(|| {
            package
                .get("externalIdentifier")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|identifier| {
                    string_member(identifier, "externalIdentifierType") == Some("packageUrl")
                })
                .and_then(|identifier| string_member(identifier, "identifier"))
        })
}

/// Resolve a package's `suppliedBy` Agent reference to its authored name.
#[implements("FR-041-AC-11")]
fn spdx3_supplier(elements: &BTreeMap<&str, &Value>, package: &Value) -> Option<String> {
    let reference = package.get("suppliedBy")?;
    let id = reference
        .as_str()
        .or_else(|| reference.get("@id").and_then(Value::as_str))
        .or_else(|| reference.get("spdxId").and_then(Value::as_str))?;
    let supplier = *elements.get(id)?;
    if !matches!(
        string_member(supplier, "type"),
        Some("Agent" | "Person" | "Organization" | "SoftwareAgent")
    ) {
        return None;
    }
    string_member(supplier, "name")
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
}

/// Read each declared licence reached by a package's SPDX 3 relationship.
/// A missing or unreadable target stays visible as an unreadable declaration.
#[implements("FR-041-AC-10", "FR-041-AC-14")]
fn spdx3_licences(
    relationships: Option<&Vec<&Value>>,
    elements: &BTreeMap<&str, &Value>,
) -> Vec<DeclaredLicence> {
    relationships
        .into_iter()
        .flatten()
        .flat_map(|relationship| {
            let targets = relationship.get("to");
            let targets: Vec<&Value> = match targets {
                Some(Value::Array(values)) => values.iter().collect(),
                Some(value) => vec![value],
                None => Vec::new(),
            };
            if targets.is_empty() {
                return vec![DeclaredLicence::Unreadable];
            }
            targets
                .into_iter()
                .filter_map(|target| {
                    let Some(id) = target
                        .as_str()
                        .or_else(|| target.get("@id").and_then(Value::as_str))
                        .or_else(|| target.get("spdxId").and_then(Value::as_str))
                    else {
                        return Some(DeclaredLicence::Unreadable);
                    };
                    if spdx3_absent_licence(id) {
                        return None;
                    }
                    let Some(licence) = elements.get(id) else {
                        return Some(DeclaredLicence::Unreadable);
                    };
                    if string_member(licence, "type") != Some("simplelicensing_LicenseExpression") {
                        return Some(DeclaredLicence::Unreadable);
                    }
                    let expression = string_member(licence, "simplelicensing_licenseExpression")
                        .or_else(|| string_member(licence, "licenseExpression"));
                    if let Some(text) = expression.filter(|text| !text.is_empty()) {
                        return spdx_licence_value(text);
                    }
                    Some(DeclaredLicence::Unreadable)
                })
                .collect()
        })
        .collect()
}

/// SPDX 3 expresses the SPDX 2.3 `NONE` and `NOASSERTION` values as named
/// Licensing individuals referenced directly by IRI.
fn spdx3_absent_licence(id: &str) -> bool {
    let Some(versioned_target) = id.strip_prefix("https://spdx.org/rdf/3.") else {
        return false;
    };
    let Some((version, individual)) = versioned_target.split_once("/terms/Licensing/") else {
        return false;
    };
    version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        && matches!(individual, "None" | "NoAssertion")
}

/// The name in a package's `supplier` value. SPDX writes it as `Person:` or
/// `Organization:`, the name, and an optional `(<email>)`; the prefix and the
/// email are not part of the name. The final parenthesised group is taken as the
/// email only when it holds an `@` or is empty, so a name such as `Acme (UK)`
/// keeps its own. A value with neither prefix is kept as written. `NOASSERTION`,
/// `NONE`, a blank value and a prefix with no name are no supplier.
#[implements("FR-041-AC-11")]
fn spdx_supplier(value: &str) -> Option<&str> {
    if value.trim().is_empty() || matches!(value, "NOASSERTION" | "NONE") {
        return None;
    }
    let Some(rest) = value
        .strip_prefix("Organization:")
        .or_else(|| value.strip_prefix("Person:"))
    else {
        return Some(value);
    };
    // Only spaces are trimmed: any other control character stays in the name, so
    // a caller still sees it (FR-141 omits such a supplier and reports it).
    let rest = rest.trim_matches(' ');
    let name = rest
        .strip_suffix(')')
        .and_then(|open| open.rsplit_once('('))
        .filter(|(_, email)| email.is_empty() || email.contains('@'))
        .map_or(rest, |(name, _)| name.trim_end_matches(' '));
    (!name.trim().is_empty()).then_some(name)
}

/// The `licenseDeclared` value of a package. `NOASSERTION` and `NONE` declare
/// nothing; a value with no whitespace, parenthesis or operator is one
/// identifier, any other is an expression.
fn spdx_licence(package: &Value) -> Option<DeclaredLicence> {
    let text = string_member(package, "licenseDeclared")?;
    spdx_licence_value(text)
}

/// Classify the expression string shared by SPDX 2.3 and SPDX 3 JSON-LD.
fn spdx_licence_value(text: &str) -> Option<DeclaredLicence> {
    if text.is_empty() || text == "NOASSERTION" || text == "NONE" {
        return None;
    }
    let single = !text.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '+'));
    let text = text.to_owned();
    Some(if single {
        DeclaredLicence::Id(text)
    } else {
        DeclaredLicence::Expression(text)
    })
}

/// `locator ?? (version ? name@version : name)`, and `None` when neither a
/// locator nor a name is present.
///
/// The empty string is falsy in JavaScript, so `version: ""` takes the
/// name-only branch and `purl: ""` falls through to the name. Both are
/// reproduced here rather than treated as present.
fn symbol(locator: Option<&str>, name: Option<&str>, version: Option<&str>) -> Option<String> {
    let locator = locator.filter(|value| !value.is_empty());
    let name = name.filter(|value| !value.is_empty());
    match (locator, name) {
        (Some(locator), _) => Some(locator.to_owned()),
        (None, Some(name)) => Some(match version.filter(|value| !value.is_empty()) {
            Some(version) => format!("{name}@{version}"),
            None => name.to_owned(),
        }),
        (None, None) => None,
    }
}

/// Neither format recognised.
///
/// # Divergence from the retained TypeScript, in the refusal text only
///
/// `Object.keys(root).slice(0, 6)` lists the document's own member order;
/// `serde_json::Map`'s backing decides what this adapter lists instead:
/// `BTreeMap` (byte order) when `preserve_order` is off, or an
/// insertion-ordered `IndexMap` when it is on -- ON in this workspace since
/// PLAT-837, whose five `typesafe-sdk-*` dependencies request it directly
/// (`canonical_json` in `quoin-core/src/protocol.rs` sorts explicitly rather
/// than relying on either). The set of names is the same for a document with
/// six or fewer members; for a larger one the six named may differ from the
/// retained reader's own list. Nothing but this diagnostic reads them, and no
/// record byte changes. Recorded in quoin#456.
///
/// Rejected rather than returning zero entries. Zero entries means "the SBOM
/// listed nothing", which `vacuous-evidence` reports as a real finding about
/// the consumer's build — and a file this adapter simply could not read must
/// not masquerade as that.
fn unrecognised(root: &Value) -> EvidenceError {
    // `Object.keys(root).slice(0, 6)`: an object's own keys, or an array's
    // indices rendered as decimal strings.
    let keys: Vec<String> = match root {
        Value::Object(object) => object.keys().take(6).cloned().collect(),
        Value::Array(items) => (0..items.len().min(6))
            .map(|index| index.to_string())
            .collect(),
        _ => Vec::new(),
    };
    let listed = if keys.is_empty() {
        "(none)".to_owned()
    } else {
        keys.join(", ")
    };
    EvidenceError::adapter(
        "sbom",
        format!(
            "neither a CycloneDX (`bomFormat`) nor an SPDX (`spdxVersion`) document — top-level keys: {listed}"
        ),
    )
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{DeclaredLicence, SbomComponent, parse_sbom, read_inventory};
    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    fn components(raw: &str) -> Vec<SbomComponent> {
        read_inventory(raw).unwrap().components
    }

    fn symbols(document: &Value) -> Vec<String> {
        parse_sbom(&document.to_string())
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.symbol.to_string())
            .collect()
    }

    /// What the answer names beside the entries: state and reason.
    fn named(document: &Value) -> Vec<(String, String)> {
        parse_sbom(&document.to_string())
            .unwrap()
            .unrepresented
            .unwrap_or_default()
            .into_iter()
            .map(|item| (item.state, item.reason))
            .collect()
    }

    fn refusal(document: &Value) -> String {
        read_inventory(&document.to_string())
            .unwrap_err()
            .to_string()
    }

    #[trace("FR-041-AC-1", "FR-041-AC-5")]
    #[test]
    fn components_of_every_depth_are_read_in_document_order() {
        let document = json!({
            "bomFormat": "CycloneDX",
            "metadata": {
                "component": {"name": "product", "components": [{"name": "part"}]},
                "tools": {"components": [{"name": "scanner"}]}
            },
            "components": [
                {"name": "app", "components": [
                    {"purl": "pkg:npm/lib@1", "name": "lib", "components": [{"name": "deep"}]},
                    {"version": "1", "components": [{"name": "below-the-nameless"}]}
                ]},
                {"name": "last", "pedigree": {"ancestors": [{"name": "ancestor"}]}}
            ]
        });
        assert_eq!(
            symbols(&document),
            [
                "part",
                "app",
                "pkg:npm/lib@1",
                "deep",
                "below-the-nameless",
                "last"
            ]
        );
        assert_eq!(
            named(&document),
            [(
                "unidentified".to_owned(),
                "components with neither a purl nor a name: 1, at components[0].components[1]"
                    .to_owned()
            )]
        );
        let many = json!({"bomFormat": "CycloneDX", "components": vec![json!({}); 12]});
        let (_, reason) = named(&many).remove(0);
        assert!(reason.contains(": 12, at components[0],"), "{reason}");
        assert!(reason.ends_with("components[9], and more"), "{reason}");
    }

    #[trace("FR-041-AC-15")]
    #[test]
    fn an_unreadable_list_or_entry_is_refused_with_its_place() {
        for (document, said) in [
            (
                json!({"bomFormat": "CycloneDX", "components": {"name": "a"}}),
                "`components` is not a list",
            ),
            (
                json!({"bomFormat": "CycloneDX", "components": [{"name": "a", "components": "b"}]}),
                "`components[0].components` is not a list",
            ),
            (
                json!({"bomFormat": "CycloneDX", "components": [{"name": "a"}, "b"]}),
                "`components[1]` is not an object",
            ),
            (
                json!({"spdxVersion": "SPDX-2.3", "packages": ["b"]}),
                "`packages[0]` is not an object",
            ),
        ] {
            let error = refusal(&document);
            assert!(error.contains(said), "{error}");
        }
        assert_eq!(
            symbols(&json!({"bomFormat": "CycloneDX", "components": null})),
            [] as [&str; 0]
        );
    }

    #[trace("FR-041-AC-15")]
    #[test]
    fn deep_nesting_is_read_whole_or_refused() {
        let nested = |depth: usize| {
            format!(
                r#"{{"bomFormat":"CycloneDX","components":[{}{}]}}"#,
                r#"{"name":"n","components":["#.repeat(depth),
                "]}".repeat(depth)
            )
        };
        assert_eq!(components(&nested(60)).len(), 60);
        for depth in [70, 100_000] {
            let error = read_inventory(&nested(depth)).unwrap_err().to_string();
            assert!(error.contains("recursion limit"), "{error}");
        }
    }

    #[trace("FR-041-AC-16")]
    #[test]
    fn a_statement_that_the_list_is_not_complete_is_named() {
        let composed = |aggregates: &[&str]| {
            let compositions: Vec<Value> = aggregates
                .iter()
                .map(|aggregate| json!({"aggregate": aggregate}))
                .collect();
            json!({
                "bomFormat": "CycloneDX",
                "components": [{"name": "a"}],
                "compositions": compositions
            })
        };
        assert_eq!(named(&composed(&["complete"])), []);
        let document = composed(&["incomplete", "complete", "unknown", "incomplete"]);
        assert_eq!(symbols(&document), ["a"]);
        let found = named(&document);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, "incomplete");
        assert!(found[0].1.ends_with(": 2"), "{found:?}");
        assert_eq!(found[1].0, "unknown");

        for document in [
            json!({
                "spdxVersion": "SPDX-2.3",
                "packages": [{"name": "a"}],
                "externalDocumentRefs": [{"externalDocumentId": "DocumentRef-b"}]
            }),
            json!({
                "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
                "@graph": [
                    {"type": "SpdxDocument", "spdxId": "urn:d", "import": [{"externalSpdxId": "urn:b"}]},
                    {"type": "software_Package", "spdxId": "urn:a", "name": "a"}
                ]
            }),
        ] {
            assert_eq!(symbols(&document), ["a"]);
            let found = named(&document);
            assert_eq!(found[0].0, "external", "{found:?}");
        }
    }

    #[trace("FR-041-AC-17")]
    #[test]
    fn spdx3_package_subtypes_are_packages() {
        let document = json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type": "ai_AIPackage", "spdxId": "urn:m", "name": "model", "software_packageVersion": "2"},
                {"type": "dataset_DatasetPackage", "spdxId": "urn:s", "name": "set"},
                {"type": "software_File", "spdxId": "urn:f", "name": "file.txt"}
            ]
        });
        assert_eq!(symbols(&document), ["model@2", "set"]);
    }

    /// Three named packages and an anonymous one, as SPDX 2.3 JSON.
    fn tag_value_document() -> serde_json::Value {
        serde_json::json!({
            "spdxVersion": "SPDX-2.3",
            "packages": [
                {
                    "name": "widget",
                    "versionInfo": "1.2.3",
                    "supplier": "Organization: Acme Corp",
                    "licenseDeclared": "MIT OR Apache-2.0",
                    "externalRefs": [{
                        "referenceType": "purl",
                        "referenceLocator": "pkg:npm/widget@1.2.3"
                    }]
                },
                {
                    "name": "bare",
                    "versionInfo": "4.5.6",
                    "externalRefs": [{
                        "referenceType": "purl",
                        "referenceLocator": "pkg:cargo/bare@4.5.6"
                    }]
                },
                {
                    "name": "plain",
                    "versionInfo": "7.8.9",
                    "licenseDeclared": "MIT",
                    "externalRefs": [{
                        "referenceType": "purl",
                        "referenceLocator": "pkg:npm/plain@7.8.9"
                    }]
                },
                {"name": "", "versionInfo": "1"}
            ]
        })
    }

    /// The same packages as an SPDX 3 JSON-LD graph.
    fn graph_document() -> serde_json::Value {
        serde_json::json!({
            "@context": [
                "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
                {"example": "https://example.invalid/"}
            ],
            "@graph": [
                {
                    "type": "Organization",
                    "spdxId": "urn:acme",
                    "name": "Acme Corp"
                },
                {
                    "type": "simplelicensing_LicenseExpression",
                    "spdxId": "urn:widget-license",
                    "simplelicensing_licenseExpression": "MIT OR Apache-2.0"
                },
                {
                    "type": "software_Package",
                    "spdxId": "urn:widget",
                    "name": "widget",
                    "software_packageVersion": "1.2.3",
                    "software_packageUrl": "pkg:npm/widget@1.2.3",
                    "suppliedBy": "urn:acme"
                },
                {
                    "type": "Relationship",
                    "spdxId": "urn:widget-license-relation",
                    "from": "urn:widget",
                    "relationshipType": "hasDeclaredLicense",
                    "to": ["urn:widget-license"]
                },
                {
                    "type": "simplelicensing_LicenseExpression",
                    "spdxId": "urn:plain-license",
                    "simplelicensing_licenseExpression": "MIT"
                },
                {
                    "type": "software_Package",
                    "spdxId": "urn:plain",
                    "name": "plain",
                    "software_packageVersion": "7.8.9",
                    "software_packageUrl": "pkg:npm/plain@7.8.9"
                },
                {
                    "type": "Relationship",
                    "spdxId": "urn:plain-license-relation",
                    "from": "urn:plain",
                    "relationshipType": "hasDeclaredLicense",
                    "to": ["urn:plain-license"]
                },
                {
                    "type": "software_Package",
                    "spdxId": "urn:bare",
                    "name": "bare",
                    "software_packageVersion": "4.5.6",
                    "externalIdentifier": [{
                        "type": "ExternalIdentifier",
                        "externalIdentifierType": "packageUrl",
                        "identifier": "pkg:cargo/bare@4.5.6"
                    }]
                },
                {
                    "type": "software_Package",
                    "spdxId": "urn:anonymous",
                    "name": "",
                    "software_packageVersion": "1"
                }
            ]
        })
    }

    #[trace("FR-041-AC-2", "FR-041-AC-10", "FR-041-AC-11", "FR-141-AC-18")]
    #[test]
    fn tc_2436_spdx3_json_ld_exposes_the_same_soup_component_facts_as_spdx23() {
        let tag_value = tag_value_document();
        let graph = graph_document();

        let mut graph_components = components(&graph.to_string());
        let mut tag_value_components = components(&tag_value.to_string());
        graph_components.sort_by(|left, right| left.symbol.cmp(&right.symbol));
        tag_value_components.sort_by(|left, right| left.symbol.cmp(&right.symbol));
        assert_eq!(graph_components, tag_value_components);

        let mut graph_symbols: Vec<_> = parse_sbom(&graph.to_string())
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.symbol.to_string())
            .collect();
        let mut tag_value_symbols: Vec<_> = parse_sbom(&tag_value.to_string())
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.symbol.to_string())
            .collect();
        graph_symbols.sort();
        tag_value_symbols.sort();
        assert_eq!(graph_symbols, tag_value_symbols);
    }

    #[trace(
        "FR-041-AC-10",
        "FR-041-AC-11",
        "FR-041-AC-13",
        "FR-041-AC-14",
        "FR-141-AC-18"
    )]
    #[test]
    fn tc_2436_spdx3_absence_unreadable_text_and_invalid_graph_match_spdx23() {
        let spdx23 = serde_json::json!({
            "spdxVersion": "SPDX-2.3",
            "packages": [
                {"name":"none","supplier":"NONE","licenseDeclared":"NONE"},
                {"name":"noassertion","supplier":"NOASSERTION","licenseDeclared":"NOASSERTION"}
            ]
        });
        let spdx3_absent = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:none","name":"none","suppliedBy":"urn:not-agent"},
                {"type":"software_Package","spdxId":"urn:noassertion","name":"noassertion","suppliedBy":"urn:not-agent"},
                {"type":"Relationship","spdxId":"urn:none-license","from":"urn:none","relationshipType":"hasDeclaredLicense","to":["https://spdx.org/rdf/3.0.1/terms/Licensing/None"]},
                {"type":"Relationship","spdxId":"urn:noassertion-license","from":"urn:noassertion","relationshipType":"hasDeclaredLicense","to":["https://spdx.org/rdf/3.0.1/terms/Licensing/NoAssertion"]}
            ]
        });
        let mut expected = components(&spdx23.to_string());
        let mut actual = components(&spdx3_absent.to_string());
        expected.sort_by(|left, right| left.symbol.cmp(&right.symbol));
        actual.sort_by(|left, right| left.symbol.cmp(&right.symbol));
        assert_eq!(expected, actual);

        let spdx3_mixed = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:none-and-mit","name":"none-and-mit"},
                {"type":"software_Package","spdxId":"urn:noassertion-and-mit","name":"noassertion-and-mit"},
                {"type":"Relationship","spdxId":"urn:none-mit-rel","from":"urn:none-and-mit","relationshipType":"hasDeclaredLicense","to":["https://spdx.org/rdf/3.0.1/terms/Licensing/None","urn:mit"]},
                {"type":"Relationship","spdxId":"urn:noassertion-mit-rel","from":"urn:noassertion-and-mit","relationshipType":"hasDeclaredLicense","to":["https://spdx.org/rdf/3.0.1/terms/Licensing/NoAssertion","urn:mit"]},
                {"type":"simplelicensing_LicenseExpression","spdxId":"urn:mit","simplelicensing_licenseExpression":"MIT"}
            ]
        });
        let mixed = components(&spdx3_mixed.to_string());
        assert_eq!(mixed.len(), 2);
        assert!(
            mixed
                .iter()
                .all(|component| component.licences == [DeclaredLicence::Id("MIT".to_owned())])
        );

        let lookalike_iri = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:lookalike","name":"lookalike"},
                {"type":"Relationship","spdxId":"urn:lookalike-rel","from":"urn:lookalike","relationshipType":"hasDeclaredLicense","to":["https://spdx.org/rdf/3.0.1.evil/terms/Licensing/None"]},
                {"type":"simplelicensing_LicenseExpression","spdxId":"https://spdx.org/rdf/3.0.1.evil/terms/Licensing/None","simplelicensing_licenseExpression":"MIT"}
            ]
        });
        assert_eq!(
            components(&lookalike_iri.to_string())[0].licences,
            [DeclaredLicence::Id("MIT".to_owned())]
        );

        let spdx3_license_text = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:none","name":"none","suppliedBy":"urn:text"},
                {"type":"Relationship","spdxId":"urn:license-text","from":"urn:none","relationshipType":"hasDeclaredLicense","to":["urn:text"]},
                {"type":"simplelicensing_LicenseText","spdxId":"urn:text","simplelicensing_licenseText":"full license text must not become a licence name"}
            ]
        });
        assert_eq!(
            components(&spdx3_license_text.to_string())[0].licences,
            [DeclaredLicence::Unreadable]
        );
        assert_eq!(
            components(&spdx3_license_text.to_string())[0].supplier,
            None
        );
        let organization_target = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:organization-target","name":"organization-target"},
                {"type":"Relationship","spdxId":"urn:invalid-license","from":"urn:organization-target","relationshipType":"hasDeclaredLicense","to":["urn:organization"]},
                {"type":"Organization","spdxId":"urn:organization","name":"MIT","simplelicensing_licenseExpression":"MIT"}
            ]
        });
        assert_eq!(
            components(&organization_target.to_string())[0].licences,
            [DeclaredLicence::Unreadable]
        );

        let duplicate_id = serde_json::json!({
            "spdxVersion": "SPDX-2.3",
            "packages": [{"name":"fallback-must-not-be-used","versionInfo":"1"}],
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type":"software_Package","spdxId":"urn:duplicate","name":"a"},
                {"type":"Organization","spdxId":"urn:duplicate","name":"Ambiguous"}
            ]
        });
        assert!(read_inventory(&duplicate_id.to_string()).is_err());
        let missing_id = serde_json::json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [{"type":"software_Package","name":"missing-id"}]
        });
        assert!(read_inventory(&missing_id.to_string()).is_err());
    }

    #[trace("FR-041-AC-11")]
    #[test]
    fn tc_2436_spdx3_supplier_resolves_only_agent_classes() {
        let spdx3 = serde_json::json!({
            "@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph":[
                {"type":"Agent","spdxId":"urn:agent","name":"Generic Agent"},
                {"type":"SoftwareAgent","spdxId":"urn:software-agent","name":"Software Agent"},
                {"type":"Tool","spdxId":"urn:tool","name":"Tool Name"},
                {"type":"software_Package","spdxId":"urn:p1","name":"one","suppliedBy":"urn:agent"},
                {"type":"software_Package","spdxId":"urn:p2","name":"two","suppliedBy":"urn:software-agent"},
                {"type":"software_Package","spdxId":"urn:p3","name":"three","suppliedBy":"urn:tool"}
            ]
        });
        let components = components(&spdx3.to_string());
        assert_eq!(
            components
                .iter()
                .find(|item| item.symbol == "one")
                .unwrap()
                .supplier
                .as_deref(),
            Some("Generic Agent")
        );
        assert_eq!(
            components
                .iter()
                .find(|item| item.symbol == "two")
                .unwrap()
                .supplier
                .as_deref(),
            Some("Software Agent")
        );
        assert_eq!(
            components
                .iter()
                .find(|item| item.symbol == "three")
                .unwrap()
                .supplier,
            None
        );
    }

    #[trace("FR-041-AC-11")]
    #[test]
    fn tc_2436_spdx23_supplier_normalization_and_absence_are_exact() {
        let document = serde_json::json!({
            "spdxVersion":"SPDX-2.3",
            "packages":[
                {"name":"organization","supplier":"Organization:   Acme Corp   "},
                {"name":"person","supplier":"Person: Jane Doe (jane@example.test)"},
                {"name":"bare","supplier":"  Literal Supplier  "},
                {"name":"empty","supplier":"Organization:   "},
                {"name":"none","supplier":"NONE"},
                {"name":"noassertion","supplier":"NOASSERTION"}
            ]
        });
        let suppliers = components(&document.to_string())
            .into_iter()
            .map(|component| component.supplier)
            .collect::<Vec<_>>();
        assert_eq!(
            suppliers,
            [
                Some("Acme Corp".to_owned()),
                Some("Jane Doe".to_owned()),
                Some("  Literal Supplier  ".to_owned()),
                None,
                None,
                None
            ]
        );
    }

    #[trace("FR-041-AC-11")]
    #[test]
    fn tc_1812_001_the_declared_supplier_is_exposed_as_its_name() {
        let cdx = components(
            r#"{"bomFormat":"CycloneDX","components":[
                {"name":"a","supplier":{"name":"Acme, Inc."}},
                {"name":"b","supplier":{"name":""}},
                {"name":"c","supplier":{"name":"  "}},
                {"name":"d"},
                {"name":"e","supplier":{"name":"NONE"}}]}"#,
        );
        let suppliers: Vec<_> = cdx.iter().map(|c| c.supplier.as_deref()).collect();
        assert_eq!(
            suppliers,
            [Some("Acme, Inc."), None, None, None, Some("NONE")]
        );
        // SPDX 7.5: `Person:` or `Organization:`, a name and an optional
        // `(<email>)`. The supplier is the name; only an email group, or the
        // empty group some tools write, is taken off the end of it.
        for (written, name) in [
            ("Organization: Example Corp", Some("Example Corp")),
            ("Organization:   Acme Corp   ", Some("Acme Corp")),
            ("Person: Jane Doe (jane.doe@example.com)", Some("Jane Doe")),
            ("Person: Jane Doe ()", Some("Jane Doe")),
            ("Organization: Acme (UK) Ltd", Some("Acme (UK) Ltd")),
            ("Organization: Acme (UK)", Some("Acme (UK)")),
            ("Organization: Acme (UK) (a@acme.test)", Some("Acme (UK)")),
            ("Example Corp", Some("Example Corp")),
            ("Organization: ", None),
            ("Person: (jane.doe@example.com)", None),
            ("NOASSERTION", None),
            ("NONE", None),
        ] {
            let document = serde_json::json!({
                "spdxVersion": "SPDX-2.3",
                "packages": [{"name": "a", "supplier": written}],
            });
            let spdx = components(&document.to_string());
            assert_eq!(spdx[0].supplier.as_deref(), name, "{written}");
        }
    }

    #[trace("FR-041-AC-12")]
    #[test]
    fn tc_1812_002_an_unreadable_licence_entry_carries_no_text() {
        let components = components(
            r#"{"bomFormat":"CycloneDX","components":[
                {"name":"a","licenses":[{"license":{"url":"https://example.org/l"}}]},
                {"name":"b","licenses":[{"license":{"name":""}}]},
                {"name":"c","licenses":[{"license":{"id":"MIT"}},{"expression":42}]}]}"#,
        );
        for component in &components[..2] {
            assert_eq!(component.licences.len(), 1);
            assert_eq!(component.licences[0], DeclaredLicence::Unreadable);
        }
        assert_eq!(
            components[2].licences,
            [
                DeclaredLicence::Id("MIT".to_owned()),
                DeclaredLicence::Unreadable
            ]
        );
    }

    /// One entry per component, keyed on the purl where the document carries
    /// one — and a component with no identity at all is dropped rather than
    /// given a fabricated symbol that binds to nothing.
    ///
    /// Provenance: quoin#458
    #[trace("FR-041-AC-1", "FR-041-AC-5", "FR-041-CON-4")]
    #[test]
    fn tc_458_230_cyclonedx_prefers_purl_then_name_at_version_then_name() {
        let result = parse_sbom(
            r#"{"bomFormat":"CycloneDX","components":[
                {"purl":"pkg:npm/a@1","name":"a","version":"1"},
                {"name":"b","version":"2"},
                {"name":"c"},
                {"version":"4"}
            ]}"#,
        )
        .unwrap();
        let symbols: Vec<&str> = result.entries.iter().map(|e| e.symbol.as_str()).collect();
        assert_eq!(symbols, ["pkg:npm/a@1", "b@2", "c"]);
        // The catalog and the suite registry carry the evidence-kind
        // vocabulary; an adapter that minted a fourth copy would be declaring
        // what only the consumer can say.
        assert!(result.evidence_kind.is_none());
    }

    /// SPDX puts the purl in `externalRefs`, not in a top-level field: reading
    /// `name` alone would give the same component a different identity
    /// depending on which format produced it.
    ///
    /// Provenance: quoin#458
    #[trace("FR-041-AC-2")]
    #[test]
    fn tc_458_231_spdx_reads_the_purl_external_ref() {
        let result = parse_sbom(
            r#"{"spdxVersion":"SPDX-2.3","packages":[
                {"name":"a","versionInfo":"1","externalRefs":[
                    {"referenceType":"cpe23Type","referenceLocator":"cpe:x"},
                    {"referenceType":"purl","referenceLocator":"pkg:cargo/a@1"}]},
                {"name":"b","versionInfo":"2"}
            ]}"#,
        )
        .unwrap();
        let symbols: Vec<&str> = result.entries.iter().map(|e| e.symbol.as_str()).collect();
        assert_eq!(symbols, ["pkg:cargo/a@1", "b@2"]);
    }

    /// Provenance: quoin#458
    #[trace("FR-041-AC-3")]
    #[test]
    fn tc_458_232_an_empty_inventory_is_entries_zero_and_not_a_refusal() {
        // The distinction the record type exists to make: a tool that ran and
        // listed nothing is a finding about the build, not an unreadable file.
        let result = parse_sbom(r#"{"bomFormat":"CycloneDX","components":[]}"#).unwrap();
        assert_eq!(result.entries.len(), 0);
    }

    /// Zero entries is a real finding about the consumer's build; a file the
    /// adapter simply could not read must not masquerade as one.
    ///
    /// Provenance: quoin#458
    #[trace("FR-041-AC-4")]
    #[test]
    fn tc_458_233_an_unrecognised_document_names_its_first_six_keys() {
        let error = parse_sbom(r#"{"a":1,"b":2,"c":3,"d":4,"e":5,"f":6,"g":7}"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "sbom: neither a CycloneDX (`bomFormat`) nor an SPDX (`spdxVersion`) document — top-level keys: a, b, c, d, e, f"
        );
        let empty = parse_sbom("{}").unwrap_err();
        assert!(empty.to_string().ends_with("top-level keys: (none)"));
        assert!(
            parse_sbom("not json at all")
                .unwrap_err()
                .to_string()
                .contains("not JSON")
        );
    }
}
