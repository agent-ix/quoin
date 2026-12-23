// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where a record departs from what its type declares (FR-268).
//!
//! A record with a misspelled key or without a required one still loads, and a
//! query then reads less than its author wrote. The module's own declarations
//! decide what is a fault. Only the frontmatter is checked, as path queries read
//! nothing else, and a wrong value is left to the query that reads it.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quire_rs::path_query::{Address, GapCode, PathGap};
use quire_rs::validate::{SchemaValidationDetail, schema_validation_detail};
use quire_rs::{CompiledArchetype, Locator, LocatorPrimitive, Registry, base_concept_schema};
use serde_json::{Map, Value, json};

use super::{Record, gap};

const ROOT: &str = "<root>";
const RELATIONSHIPS: &str = "relationships";
/// The verb that Quire reads for an entry with a target alone.
const REFERENCES: &str = "references";
/// The declaration place of a path family that reads the body table.
const ROWS: &str = "relationship_row";
/// A key that no module declares.
const NO_NAME: &str = "\n";
const UNKNOWN: [&str; 2] = ["unevaluatedProperties", "additionalProperties"];

/// What a query can miss because of a fault.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Hides {
    /// No relation: the record is found where its author expects it.
    Nothing,
    /// One of these relations, of which the record needs one and has none.
    OneOf(Vec<String>),
    /// Any relation that the record can declare.
    Any,
}

impl Hides {
    fn any_if(can_hide: bool) -> Self {
        if can_hide { Self::Any } else { Self::Nothing }
    }
}

/// A place at which a record departs from its type.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Fault {
    code: GapCode,
    /// The key as the author writes it, with an entry or a relation type in it,
    /// or what stands there that is not read.
    place: String,
    hides: Hides,
}

impl Fault {
    fn new(place: String, hides: Hides) -> Self {
        Self {
            code: GapCode::InvalidDeclaration,
            place,
            hides,
        }
    }

    /// Relations in a form that is valid for the type and that no path query
    /// reads.
    fn body_table() -> Self {
        Self {
            code: GapCode::PartialSource,
            place: "relations stand in a body table, which this query does not read".to_owned(),
            hides: Hides::Any,
        }
    }

    /// Whether the fault can change what a query finds. The query reached the
    /// record and follows the relations `followed` from it, and it looks for
    /// records that declare one of `searched`.
    pub(super) fn counts(&self, followed: &[&str], searched: &[&str]) -> bool {
        match &self.hides {
            Hides::Nothing => !followed.is_empty(),
            Hides::OneOf(relations) => followed
                .iter()
                .chain(searched)
                .any(|verb| relations.iter().any(|relation| relation == verb)),
            Hides::Any => !followed.is_empty() || !searched.is_empty(),
        }
    }

    pub(super) fn gap(&self, address: &Address, record: &Record) -> PathGap {
        let reference = format!("{}: {}", record.path.display(), self.place);
        gap(self.code, address.repo(), reference)
    }
}

/// The contract of the types that declare a relation of a path family.
pub(super) struct Declared<'a> {
    contracts: BTreeMap<&'a str, Contract<'a>>,
    vocabulary: Vocabulary<'a>,
}

/// The relations of the loaded modules, whatever type declares them.
struct Vocabulary<'a> {
    /// Those of a path family, and their inverse names. A query does not read one
    /// in a record whose type does not declare it.
    paths: BTreeSet<&'a str>,
    others: BTreeSet<&'a str>,
}

struct Contract<'a> {
    archetype: &'a CompiledArchetype,
    /// Keys that some reader of the type declares.
    known: BTreeSet<String>,
    /// The members of the data record that the frontmatter gives, by name.
    members: BTreeMap<&'a str, &'a [String]>,
    /// The relations of this type.
    relations: BTreeSet<&'a str>,
    /// Those that path queries also read in a body table.
    rows: BTreeSet<&'a str>,
}

impl<'a> Vocabulary<'a> {
    fn read(registry: &'a Registry, families: &'a Map<String, Value>) -> Self {
        let inverse = registry.inverse_index();
        let mut paths: BTreeSet<&str> = families.values().filter_map(verb).collect();
        let labels: Vec<_> = inverse
            .iter()
            .filter(|(_, relation)| paths.contains(relation.as_str()))
            .map(|(label, _)| label.as_str())
            .collect();
        paths.extend(labels);
        let others = registry
            .edge_types()
            .keys()
            .chain(inverse.keys())
            .map(String::as_str)
            .chain([REFERENCES])
            .collect();
        Self { paths, others }
    }
}

impl<'a> Declared<'a> {
    /// `families` is the module's own form of the path families.
    pub(super) fn read(registry: &'a Registry, families: &'a Map<String, Value>) -> Self {
        let carried = registry
            .traceability()
            .map_or_default(|model| model.carried_fields.as_slice());
        let mut contracts = BTreeMap::new();
        for family in families.values() {
            let reads_rows = strings(family.get("declarations")).any(|place| place == ROWS);
            for kind in strings(family.get("from_types")) {
                let Some(archetype) = registry.archetype(kind) else {
                    continue;
                };
                let contract = contracts
                    .entry(kind)
                    .or_insert_with(|| Contract::read(archetype));
                contract.relations.extend(verb(family));
                contract.rows.extend(verb(family).filter(|_| reads_rows));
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
        Self {
            contracts,
            vocabulary: Vocabulary::read(registry, families),
        }
    }

    /// The places at which a record departs from its type. `rows` are the verbs
    /// of the relation table in its body.
    pub(super) fn faults(&self, record: &Record, rows: &BTreeSet<String>) -> BTreeSet<Fault> {
        record
            .kind()
            .and_then(|kind| self.contracts.get(kind))
            .map_or_default(|contract| contract.faults(&record.fields, rows, &self.vocabulary))
    }
}

impl<'a> Contract<'a> {
    fn read(archetype: &'a CompiledArchetype) -> Self {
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
                .map_or_default(properties),
        );
        known.extend(members.values().filter_map(|path| path.first().cloned()));
        Self {
            archetype,
            known,
            members,
            relations: archetype
                .allowed_links()
                .keys()
                .map(String::as_str)
                .collect(),
            rows: BTreeSet::new(),
        }
    }

    #[implements("FR-268-AC-14", "FR-268-AC-16", "FR-268-AC-17")]
    fn faults(
        &self,
        fields: &Map<String, Value>,
        rows: &BTreeSet<String>,
        vocabulary: &Vocabulary<'_>,
    ) -> BTreeSet<Fault> {
        // Nothing else in such a record can be checked.
        let mut faults: BTreeSet<Fault> = fields
            .iter()
            .filter(|(_, value)| !readable(value))
            .map(|(key, _)| Fault::new(key.clone(), Hides::Any))
            .collect();
        if !faults.is_empty() {
            return faults;
        }
        faults.extend(
            fields
                .iter()
                .filter(|(key, value)| !self.known.contains(*key) && self.refuses(key, value))
                .map(|(key, value)| {
                    Fault::new(key.clone(), Hides::any_if(can_be_relations(value)))
                }),
        );
        let relations = fields.get(RELATIONSHIPS);
        let entries = relations.and_then(Value::as_array).into_iter().flatten();
        faults.extend(
            entries
                .enumerate()
                .flat_map(|(index, entry)| entry_faults(index, entry)),
        );
        faults.extend(
            relation_types(relations)
                .filter(|relation| !self.declares(relation, vocabulary))
                .map(|relation| Fault::new(format!("{RELATIONSHIPS}: {relation}"), Hides::Any)),
        );
        let mut lacking = self.lacking(fields);
        if rows.iter().any(|relation| {
            !self.rows.contains(relation.as_str())
                && (vocabulary.paths.contains(relation.as_str())
                    || !self.declares(relation, vocabulary))
        }) {
            // What the frontmatter lacks can stand in the table.
            lacking.retain(|fault| fault.hides == Hides::Nothing);
            faults.insert(Fault::body_table());
        }
        faults.extend(lacking);
        faults
    }

    /// The keys and relations that the type requires and the record lacks.
    fn lacking(&self, fields: &Map<String, Value>) -> BTreeSet<Fault> {
        let mut faults = BTreeSet::new();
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

    /// Whether a record of this type can have the relation. One of no path family
    /// leads no query astray, so any loaded module can declare it.
    fn declares(&self, relation: &str, vocabulary: &Vocabulary<'_>) -> bool {
        self.relations.contains(relation)
            || (!vocabulary.paths.contains(relation)
                && (vocabulary.others.contains(relation) || self.is_open()))
    }

    /// Whether the type says nothing about its relations.
    fn is_open(&self) -> bool {
        self.archetype.allowed_links().is_empty() && !self.refuses(NO_NAME, &Value::Null)
    }

    /// Whether a schema of the type refuses this key. The key is given alone, so
    /// no other fault of the record changes the answer.
    ///
    /// One refusal is enough. The published frontmatter schemas are open and
    /// accept every key, but the closed data schema behind them never receives an
    /// undeclared one, so what the author wrote there has no effect. A module that
    /// lists the key in its `carried_fields` declares it.
    fn refuses(&self, key: &str, value: &Value) -> bool {
        let authored = json!({ key: value });
        // The names of the data record are not the keys of the frontmatter, so
        // its schema is only asked whether it is closed.
        let nameless = json!({ NO_NAME: null });
        [
            (self.archetype.frontmatter_validator(), &authored),
            (self.archetype.data_validator(), &nameless),
        ]
        .into_iter()
        .filter_map(|(validator, probe)| Some((validator?, probe)))
        .any(|(validator, probe)| {
            validator.iter_errors(probe).any(|error| {
                let detail = schema_validation_detail(&error);
                detail.path == ROOT && UNKNOWN.contains(&detail.schema_keyword.as_str())
            })
        })
    }
}

fn verb(family: &Value) -> Option<&str> {
    family.get("verb")?.as_str()
}

fn strings(list: Option<&Value>) -> impl Iterator<Item = &str> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The faults of one entry of `relationships`. Quire reads `type` and `target`,
/// passes over every other key, and takes a target alone as a reference.
#[implements("FR-268-AC-14")]
fn entry_faults(index: usize, entry: &Value) -> Vec<Fault> {
    let place = format!("{RELATIONSHIPS}[{index}]");
    let Some(entry) = entry.as_object() else {
        return vec![Fault::new(place, Hides::Any)];
    };
    let has_text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
    };
    let mut keys: Vec<&str> = entry
        .keys()
        .map(String::as_str)
        .filter(|key| !matches!(*key, "type" | "target"))
        .collect();
    if keys.is_empty() {
        if entry.contains_key("type") && !has_text("type") {
            keys.push("type");
        }
        if !has_text("target") {
            keys.push("target");
        }
    }
    let hides = Hides::any_if(!has_text("type") || !has_text("target"));
    keys.into_iter()
        .map(|key| Fault::new(format!("{place}.{key}"), hides.clone()))
        .collect()
}

/// Whether the value of an undeclared key can be a list of relations under a
/// misspelled name.
fn can_be_relations(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(Value::is_object),
        Value::Object(members) => members.contains_key("target"),
        _ => false,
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
        .map_or_default(|properties| properties.keys().cloned().collect())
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
                let place = authored(self.path, names)?;
                let is_list = place == RELATIONSHIPS;
                // The entries of the list have a check of their own.
                (is_list || !place.starts_with(RELATIONSHIPS))
                    .then(|| Fault::new(place, Hides::any_if(is_list)))
            }
            ("contains", false) => {
                let key = authored(self.path, names)?;
                let relations = self.contained();
                if relations.is_empty() {
                    return Some(Fault::new(key, Hides::Any));
                }
                // The same keyword refuses one relation too many.
                (!has_relation(instance.get(self.path), &relations)).then(|| {
                    let place = format!("{key}: {}", relations.join(" or "));
                    Fault::new(place, Hides::OneOf(relations))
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
                let place = alternatives.join(" or ");
                let hides = Hides::any_if(place.contains(RELATIONSHIPS));
                (!place.is_empty()).then(|| Fault::new(place, hides))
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
            .map_or_default(relations)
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
            .map_or_default(relations);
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
