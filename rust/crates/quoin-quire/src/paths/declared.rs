// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where a record departs from what its type declares (FR-268).
//!
//! A record with a misspelled key or without a required one still loads, and a
//! query then reads less than its author wrote. The module's own schemas decide
//! what is a fault. Only the frontmatter is checked, as path queries read
//! nothing else, and a wrong value is left to the query that reads it.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quire_rs::validate::{SchemaValidationDetail, schema_validation_detail};
use quire_rs::{CompiledArchetype, Locator, LocatorPrimitive, Registry, base_concept_schema};
use serde_json::{Map, Value, json};

const ROOT: &str = "<root>";
const RELATIONSHIPS: &str = "relationships";
const UNKNOWN: [&str; 2] = ["unevaluatedProperties", "additionalProperties"];

/// A place at which a record departs from its type.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Fault {
    /// The key as the author writes it, or the key and a relation type.
    pub(super) place: String,
    /// The relation types of which the record needs one and has none. Empty for
    /// every other fault.
    pub(super) relations: Vec<String>,
}

impl Fault {
    fn at(place: String) -> Self {
        Self {
            place,
            relations: Vec::new(),
        }
    }
}

/// The contract of the types that declare a relation of a path family.
pub(super) struct Declared<'a>(BTreeMap<&'a str, Contract<'a>>);

struct Contract<'a> {
    archetype: &'a CompiledArchetype,
    /// Keys that some reader of the type declares.
    known: BTreeSet<String>,
    /// The members of the data record that the frontmatter gives, by name.
    members: BTreeMap<&'a str, &'a [String]>,
    /// Every relation that a loaded module declares.
    relations: BTreeSet<&'a str>,
}

impl<'a> Declared<'a> {
    /// `families` is the module's own form of the path families.
    pub(super) fn read(registry: &'a Registry, families: &'a Map<String, Value>) -> Self {
        let carried = registry
            .traceability()
            .map(|model| model.carried_fields.as_slice())
            .unwrap_or_default();
        let relations: BTreeSet<&str> = registry
            .edge_types()
            .keys()
            .chain(registry.inverse_index().keys())
            .map(String::as_str)
            .collect();
        let mut contracts = BTreeMap::new();
        for family in families.values() {
            let kinds = family.get("from_types").and_then(Value::as_array);
            for kind in kinds.into_iter().flatten().filter_map(Value::as_str) {
                let Some(archetype) = registry.archetype(kind) else {
                    continue;
                };
                let contract = contracts
                    .entry(kind)
                    .or_insert_with(|| Contract::read(archetype, &relations));
                contract.known.extend(
                    carried
                        .iter()
                        .filter(|field| field.from.iter().any(|from| from == kind))
                        .map(|field| field.key.clone()),
                );
                contract.known.extend(
                    family
                        .get("metadata_field")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                );
            }
        }
        Self(contracts)
    }

    /// The places at which a record departs from its type.
    pub(super) fn faults(&self, kind: &str, fields: &Map<String, Value>) -> BTreeSet<Fault> {
        self.0
            .get(kind)
            .map(|contract| contract.faults(fields))
            .unwrap_or_default()
    }
}

impl<'a> Contract<'a> {
    fn read(archetype: &'a CompiledArchetype, relations: &BTreeSet<&'a str>) -> Self {
        let members: BTreeMap<&str, &[String]> = archetype
            .body_extraction()
            .and_then(|dsl| dsl.yield_pattern.r#match.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|(member, locator)| Some((member.as_str(), frontmatter_path(locator)?)))
            .collect();
        let mut known: BTreeSet<String> = ["object".to_owned(), RELATIONSHIPS.to_owned()].into();
        known.extend(properties(&base_concept_schema()));
        known.extend(
            archetype
                .frontmatter_schema
                .as_deref()
                .map(properties)
                .unwrap_or_default(),
        );
        known.extend(members.values().filter_map(|path| path.first().cloned()));
        let mut relations = relations.clone();
        relations.extend(archetype.allowed_links().keys().map(String::as_str));
        Self {
            archetype,
            known,
            members,
            relations,
        }
    }

    #[implements("FR-268-AC-14")]
    fn faults(&self, fields: &Map<String, Value>) -> BTreeSet<Fault> {
        let mut faults: BTreeSet<Fault> = fields
            .iter()
            .filter(|(_, value)| !readable(value))
            .map(|(key, _)| Fault::at(key.clone()))
            .collect();
        if !faults.is_empty() {
            return faults;
        }
        faults.extend(
            fields
                .iter()
                .filter(|(key, value)| !self.known.contains(*key) && self.refuses(key, value))
                .map(|(key, _)| Fault::at(key.clone())),
        );
        if self.refuses_unknown_keys() {
            faults.extend(
                relation_types(fields.get(RELATIONSHIPS))
                    .filter(|relation| !self.relations.contains(relation))
                    .map(|relation| Fault::at(format!("{RELATIONSHIPS}: {relation}"))),
            );
        }
        let whole = Value::Object(fields.clone());
        if let Some(validator) = self.archetype.frontmatter_validator() {
            let schema = self.archetype.frontmatter_schema.as_deref();
            let names = |member: &str| Some(member.to_owned());
            faults.extend(validator.iter_errors(&whole).filter_map(|error| {
                let detail = schema_validation_detail(&error);
                let refusal = Refusal::new(&detail, schema, error.schema_path().as_str());
                refusal.missing(&whole, names)
            }));
        }
        if let Some(validator) = self.archetype.data_validator() {
            let schema = self.archetype.data_schema.as_deref();
            let extracted: Map<String, Value> = self
                .members
                .iter()
                .filter_map(|(member, path)| {
                    let value = path
                        .iter()
                        .try_fold(&whole, |value, segment| value.get(segment))?;
                    Some(((*member).to_owned(), value.clone()))
                })
                .collect();
            let extracted = Value::Object(extracted);
            let names = |member: &str| self.members.get(member).map(|path| path.join("."));
            faults.extend(validator.iter_errors(&extracted).filter_map(|error| {
                let detail = schema_validation_detail(&error);
                let refusal = Refusal::new(&detail, schema, error.schema_path().as_str());
                refusal.missing(&extracted, names)
            }));
        }
        faults
    }

    /// Whether the schemas of the type refuse this key. The key is given alone,
    /// so no other fault of the record changes the answer, and a schema that
    /// accepts further keys, or a pattern of them, does so here too.
    fn refuses(&self, key: &str, value: &Value) -> bool {
        let probe = json!({ key: value });
        [
            self.archetype.frontmatter_validator(),
            self.archetype.data_validator(),
        ]
        .into_iter()
        .flatten()
        .any(|validator| {
            validator.iter_errors(&probe).any(|error| {
                let detail = schema_validation_detail(&error);
                detail.path == ROOT && UNKNOWN.contains(&detail.schema_keyword.as_str())
            })
        })
    }

    fn refuses_unknown_keys(&self) -> bool {
        // No module can declare a key with a line break.
        self.refuses("\n", &Value::Null)
    }
}

fn frontmatter_path(locator: &Locator) -> Option<&[String]> {
    let primitive = match locator {
        Locator::Primitive(primitive) => primitive,
        Locator::Fallback(chain) => chain.first()?,
        _ => return None,
    };
    match primitive {
        LocatorPrimitive::FrontmatterField { path, .. } => Some(path),
        _ => None,
    }
}

fn properties(schema: &Value) -> Vec<String> {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default()
}

fn relation_types(relations: Option<&Value>) -> impl Iterator<Item = &str> {
    relations
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|relation| relation.get("type")?.as_str())
}

/// One refusal of a schema: where in the record, by which keyword, and where in
/// the schema.
struct Refusal<'a> {
    path: &'a str,
    keyword: &'a str,
    schema: Option<&'a Value>,
    rule: &'a str,
}

impl<'a> Refusal<'a> {
    fn new(detail: &'a SchemaValidationDetail, schema: Option<&'a Value>, rule: &'a str) -> Self {
        Self {
            path: &detail.path,
            keyword: &detail.schema_keyword,
            schema,
            rule,
        }
    }

    /// The fault, if the refusal is about a key or relation that is missing or
    /// unknown. `names` gives the authored key of a member, and nothing for a
    /// member that the body gives.
    fn missing(&self, instance: &Value, names: impl Fn(&str) -> Option<String>) -> Option<Fault> {
        match (self.keyword, self.path == ROOT) {
            ("required" | "unevaluatedProperties" | "additionalProperties", false) => {
                Some(Fault::at(authored(self.path, names)?))
            }
            ("contains", false) => {
                let key = authored(self.path, names)?;
                let relations = self.contained();
                if relations.is_empty() {
                    return Some(Fault::at(key));
                }
                // The same keyword refuses one relation too many.
                (!has_relation(instance.get(self.path), &relations)).then(|| Fault {
                    place: format!("{key}: {}", relations.join(" or ")),
                    relations,
                })
            }
            ("oneOf" | "anyOf", true) => {
                let alternatives: Vec<_> = self
                    .schema?
                    .pointer(self.rule)?
                    .as_array()?
                    .iter()
                    .filter_map(|branch| lacks(branch, instance, &names))
                    .collect();
                (!alternatives.is_empty()).then(|| Fault::at(alternatives.join(" or ")))
            }
            _ => None,
        }
    }

    /// The relations that a `contains` rule asks for. An error of the rule can
    /// name its lower or upper bound beside it.
    fn contained(&self) -> Vec<String> {
        self.rule
            .rsplit_once('/')
            .and_then(|(parent, _)| self.schema?.pointer(parent)?.get("contains"))
            .map(relations)
            .unwrap_or_default()
    }
}

/// `path` with its first member as the author writes it.
fn authored(path: &str, names: impl Fn(&str) -> Option<String>) -> Option<String> {
    let end = path.find(['.', '[']).unwrap_or(path.len());
    let (member, rest) = path.split_at(end);
    Some(format!("{}{rest}", names(member)?))
}

/// What `instance` lacks for one alternative, or nothing if the alternative
/// asks for a member that the body gives or if nothing is missing.
fn lacks(
    branch: &Value,
    instance: &Value,
    names: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut lacking = Vec::new();
    let required = branch.get("required").and_then(Value::as_array)?;
    for member in required.iter().filter_map(Value::as_str) {
        let name = names(member)?;
        let value = instance.get(member);
        if value.is_none() {
            lacking.push(name);
            continue;
        }
        let asked = branch
            .get("properties")
            .and_then(|properties| properties.get(member)?.get("contains"))
            .map(relations)
            .unwrap_or_default();
        if !asked.is_empty() && !has_relation(value, &asked) {
            lacking.push(format!("{name}: {}", asked.join(" or ")));
        }
    }
    (!lacking.is_empty()).then(|| lacking.join(" and "))
}

/// The relation types that the subschema of a `contains` rule accepts.
fn relations(rule: &Value) -> Vec<String> {
    let Some(kind) = rule
        .get("properties")
        .and_then(|properties| properties.get("type"))
    else {
        return Vec::new();
    };
    let listed = kind.get("enum").and_then(Value::as_array);
    kind.get("const")
        .into_iter()
        .chain(listed.into_iter().flatten())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn has_relation(authored: Option<&Value>, types: &[String]) -> bool {
    relation_types(authored).any(|relation| types.iter().any(|kind| kind == relation))
}

/// Whether the validator can read every number of a value. It panics on one
/// outside the range of `f64`.
fn readable(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_f64().is_some_and(f64::is_finite),
        Value::Array(items) => items.iter().all(readable),
        Value::Object(members) => members.values().all(readable),
        _ => true,
    }
}
