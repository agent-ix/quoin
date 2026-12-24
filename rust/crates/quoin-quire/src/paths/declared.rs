// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where a record departs from what its type declares (FR-268).
//!
//! A record with a misspelled key or without a required one still loads, and a
//! query then reads less than its author wrote. The module's own declarations
//! decide what is a fault. Only the frontmatter is checked, as path queries read
//! nothing else, and a wrong value is left to the query that reads it.
//!
//! A query follows readable relations. So a fault of a record that it did not
//! come to matters only if the fault can hide a relation, and it counts unless it
//! is shown that it cannot.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use quire_rs::path_query::{Address, GapCode, PathGap};
use quire_rs::validate::{SchemaValidationDetail, schema_validation_detail};
use quire_rs::{CompiledArchetype, Locator, LocatorPrimitive, Registry, base_concept_schema};
use serde_json::{Map, Value, json};

use super::names::{Names, address};
use super::unread::{Text, UNCHECKED};
use super::{Record, gap};

const ROOT: &str = "<root>";
const RELATIONSHIPS: &str = "relationships";
/// The verb that Quire reads for an entry with a target alone.
const REFERENCES: &str = "references";
/// The declaration place of a path family that reads the body table.
const ROWS: &str = "relationship_row";
/// The type of the records that access is given to. No path starts from it.
const PRINCIPAL: &str = "principal";
/// The type of the records that access is given on.
const ASSET: &str = "asset";
/// The type of the records that protect others.
const CONTROL: &str = "control";
/// The keys that say what a record is.
const IDENTITY: [&str; 3] = ["id", "type", "object"];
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
    /// Any relation of any type, as the type of the record is not known.
    AnyOfAnyType,
    /// A relation of another record to this one, which stands here instead.
    ToItself,
}

impl Hides {
    fn any_if(can_hide: bool) -> Self {
        if can_hide { Self::Any } else { Self::Nothing }
    }
}

/// How a query met a record.
#[derive(Debug, Default)]
pub(super) struct Meeting<'a> {
    /// The query came to the record over a relation.
    pub(super) is_reached: bool,
    /// The relations that the query follows from the record.
    pub(super) followed: Vec<&'a str>,
    /// The relations by which the query looks for records of this type.
    pub(super) searched: Vec<&'a str>,
    /// Whether the query looks for records of any type by their relations.
    pub(super) is_search: bool,
    /// The query starts at the record.
    pub(super) is_asked: bool,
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
    fn body_table(hides: Hides) -> Self {
        Self {
            code: GapCode::PartialSource,
            place: "relations stand in a body table, which this query does not read".to_owned(),
            hides,
        }
    }

    /// A key of which all values but the last are lost.
    #[implements("FR-268-AC-20")]
    fn repeated(key: &str, hides: Hides) -> Self {
        let place = if key == UNCHECKED {
            "the frontmatter cannot be checked for keys that stand more than once".to_owned()
        } else {
            format!("{key} stands more than once")
        };
        Self::new(place, hides)
    }

    /// Whether the fault can change what a query finds.
    pub(super) fn counts(&self, meeting: &Meeting<'_>) -> bool {
        let Meeting {
            is_reached,
            followed,
            searched,
            is_search,
            is_asked,
        } = meeting;
        match &self.hides {
            Hides::Nothing => *is_reached || !followed.is_empty(),
            Hides::OneOf(relations) => followed
                .iter()
                .chain(searched)
                .any(|verb| relations.iter().any(|relation| relation == verb)),
            Hides::Any => *is_reached || !followed.is_empty() || !searched.is_empty(),
            Hides::AnyOfAnyType => *is_reached || *is_search,
            Hides::ToItself => *is_reached || *is_asked,
        }
    }

    /// Whether the fault can keep a query from finding the record.
    pub(super) fn can_hide(&self) -> bool {
        self.hides != Hides::Nothing
    }

    pub(super) fn gap(&self, address: &Address, record: &Record) -> PathGap {
        let reference = format!("{}: {}", record.path.display(), self.place);
        gap(self.code, address.repo(), reference)
    }
}

/// The contract of the types that declare a relation of a path family.
pub(super) struct Declared<'a> {
    registry: &'a Registry,
    contracts: BTreeMap<&'a str, Contract<'a>>,
    principal: Option<Contract<'a>>,
    asset: Option<Contract<'a>>,
    vocabulary: Vocabulary<'a>,
}

/// The relations of the loaded modules, whatever type declares them.
struct Vocabulary<'a> {
    /// Those of a path family, and their inverse names. A query does not read one
    /// in a record whose type does not declare it.
    paths: BTreeSet<&'a str>,
    others: BTreeSet<&'a str>,
    /// The types that a relation of a path family leads to.
    targets: BTreeSet<&'a str>,
}

struct Contract<'a> {
    archetype: &'a CompiledArchetype,
    /// Keys that some reader of the type declares.
    known: BTreeSet<String>,
    /// The members of the data record that the frontmatter gives, by name.
    members: BTreeMap<&'a str, &'a [String]>,
    /// The relations of this type that belong to a path family.
    paths: BTreeSet<&'a str>,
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
        let targets = families
            .values()
            .flat_map(|family| strings(family.get("to_types")))
            .collect();
        Self {
            paths,
            others,
            targets,
        }
    }

    fn names(&self, relation: &str) -> bool {
        self.paths.contains(relation) || self.others.contains(relation)
    }
}

impl<'a> Declared<'a> {
    /// `families` is the module's own form of the path families.
    pub(super) fn read(registry: &'a Registry, families: &'a Map<String, Value>) -> Self {
        let carried = registry
            .traceability()
            .map_or_default(|model| model.carried_fields.as_slice());
        let read = |kind: &str, archetype: &'a CompiledArchetype| {
            let mut contract = Contract::read(archetype);
            contract.known.extend(
                carried
                    .iter()
                    .filter(|field| field.from.iter().any(|from| from == kind))
                    .map(|field| field.key.clone()),
            );
            contract
        };
        let mut contracts = BTreeMap::new();
        for family in families.values() {
            let reads_rows = strings(family.get("declarations")).any(|place| place == ROWS);
            for kind in strings(family.get("from_types")) {
                let Some(archetype) = registry.archetype(kind) else {
                    continue;
                };
                let contract = contracts
                    .entry(kind)
                    .or_insert_with(|| read(kind, archetype));
                contract.paths.extend(verb(family));
                contract.rows.extend(verb(family).filter(|_| reads_rows));
                contract.known.extend(
                    family
                        .get("metadata_field")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                );
            }
        }
        // A lineage report lists the controls that protect what it reaches, and
        // no path family of the published modules has `protects` (FR-269).
        if let Some(archetype) = registry.archetype(CONTROL) {
            contracts
                .entry(CONTROL)
                .or_insert_with(|| read(CONTROL, archetype));
        }
        Self {
            registry,
            contracts,
            principal: registry
                .archetype(PRINCIPAL)
                .map(|archetype| read(PRINCIPAL, archetype)),
            asset: registry
                .archetype(ASSET)
                .map(|archetype| read(ASSET, archetype)),
            vocabulary: Vocabulary::read(registry, families),
        }
    }

    /// Whether records of this type declare or receive access.
    pub(super) fn is_access_type(&self, kind: &str) -> bool {
        kind == PRINCIPAL || self.contracts.contains_key(kind)
    }

    /// The keys of a principal or an asset that its type does not declare and
    /// that no fault of the record names.
    #[implements("FR-268-AC-29")]
    pub(super) fn unread_keys(
        &self,
        repo: &str,
        record: &Record,
        names: &Names<'_>,
    ) -> Vec<String> {
        let context = Context {
            declared: self,
            names,
            repo,
        };
        let (contract, is_principal) = match record.kind() {
            Some(PRINCIPAL) => (&self.principal, true),
            Some(ASSET) => (&self.asset, false),
            _ => return Vec::new(),
        };
        contract
            .iter()
            .flat_map(|contract| contract.undeclared_keys(&record.fields, &context))
            .filter(|(key, value)| !(is_principal && context.can_relate(key, value)))
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The places at which a record of the member `repo` departs from its type.
    /// `text` is what its file shows beside the fields.
    pub(super) fn faults(
        &self,
        repo: &str,
        record: &Record,
        text: &Text,
        names: &Names<'_>,
    ) -> BTreeSet<Fault> {
        let context = Context {
            declared: self,
            names,
            repo,
        };
        let fields = &record.fields;
        let kind = record.kind();
        let principal = self.principal.as_ref().filter(|_| kind == Some(PRINCIPAL));
        // The registry also finds a type by another case, and a query does not.
        let is_known = kind.is_some_and(|kind| {
            self.registry
                .archetype(kind)
                .is_some_and(|archetype| archetype.name == kind)
        });
        let (hides, mut faults) =
            if let Some(contract) = kind.and_then(|kind| self.contracts.get(kind)) {
                let faults = contract.faults(fields, &text.rows, &context);
                (Some(Hides::Any), faults)
            } else if let Some(principal) = principal {
                let faults = principal.faults_to_itself(fields, &context);
                (Some(Hides::ToItself), faults)
            } else if is_known {
                (None, BTreeSet::new())
            } else {
                let faults = context.faults_without_type(fields, &text.rows);
                (Some(Hides::AnyOfAnyType), faults)
            };
        for key in &text.repeated {
            let hides = if IDENTITY.contains(&key.as_str()) {
                Some(Hides::AnyOfAnyType)
            } else {
                hides.clone()
            };
            faults.extend(hides.map(|hides| Fault::repeated(key, hides)));
        }
        faults
    }
}

/// What the check of one record looks things up in.
struct Context<'a> {
    declared: &'a Declared<'a>,
    names: &'a Names<'a>,
    /// The member that holds the record.
    repo: &'a str,
}

impl Context<'_> {
    /// Whether an undeclared key can hold relations that its author expects a
    /// query to follow. It cannot if neither its name nor a key in its value is a
    /// relation, and if the value names no record.
    #[implements("FR-268-AC-17")]
    fn can_relate(&self, key: &str, value: &Value) -> bool {
        let is_relation = |key: &str| key == "target" || self.declared.vocabulary.names(key);
        is_relation(key) || self.names.can_refer(value, &is_relation)
    }

    fn target_kind(&self, target: &str) -> Option<&str> {
        self.names.kind(self.repo, target)
    }

    /// Whether `allowed` target tokens admit a type: by its name, by one of its
    /// roles or by `*`.
    fn admits(&self, allowed: &[String], kind: &str) -> bool {
        allowed.iter().any(|token| {
            token == "*"
                || token == kind
                || self
                    .declared
                    .registry
                    .archetype(kind)
                    .is_some_and(|archetype| archetype.roles().contains(token))
        })
    }

    /// The relations that cannot be read in a record without a type that a loaded
    /// module declares. Quire reports a readable one as a type mismatch.
    #[implements("FR-268-AC-19")]
    fn faults_without_type(
        &self,
        fields: &Map<String, Value>,
        rows: &BTreeSet<(String, String)>,
    ) -> BTreeSet<Fault> {
        let vocabulary = &self.declared.vocabulary;
        let hidden = |place| Fault::new(place, Hides::AnyOfAnyType);
        let mut faults: BTreeSet<Fault> = fields
            .keys()
            .filter(|key| vocabulary.paths.contains(key.as_str()))
            .map(|key| hidden(key.clone()))
            .collect();
        for (index, entry) in entries(fields).enumerate() {
            let relation = text(entry, "type");
            let target = text(entry, "target");
            let is_known = relation.is_some_and(|relation| vocabulary.names(relation));
            if target.is_some_and(|target| is_known || !self.is_led_to(target)) {
                continue;
            }
            // A module that is not loaded can define both.
            faults.insert(hidden(match relation.filter(|_| !is_known) {
                Some(relation) => format!(
                    "{RELATIONSHIPS}: {relation} (no loaded module defines this relation: correct it, or load its module)"
                ),
                None => format!(
                    "{RELATIONSHIPS}[{index}] (no loaded module defines the type of this record: correct it, or load its module)"
                ),
            }));
        }
        if rows.iter().any(|(relation, target)| {
            vocabulary.paths.contains(relation.as_str())
                && !self.has_entry(fields, relation, target)
        }) {
            faults.insert(Fault::body_table(Hides::AnyOfAnyType));
        }
        faults
    }

    /// Whether the frontmatter has this row of the body table.
    #[implements("FR-268-AC-16")]
    fn has_entry(&self, fields: &Map<String, Value>, relation: &str, target: &str) -> bool {
        address(self.repo, target).is_some_and(|row| {
            entries(fields).any(|entry| {
                text(entry, "type") == Some(relation)
                    && text(entry, "target")
                        .and_then(|target| address(self.repo, target))
                        .is_some_and(|named| named == row)
            })
        })
    }

    /// Whether `target` is a loaded record of a type that a path relation leads
    /// to. A query comes to no other record, so it looks for no relation to one.
    fn is_led_to(&self, target: &str) -> bool {
        self.target_kind(target)
            .is_some_and(|kind| self.declared.vocabulary.targets.contains(kind))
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
            paths: BTreeSet::new(),
            rows: BTreeSet::new(),
        }
    }

    #[implements("FR-268-AC-14", "FR-268-AC-16", "FR-268-AC-17")]
    fn faults(
        &self,
        fields: &Map<String, Value>,
        rows: &BTreeSet<(String, String)>,
        context: &Context<'_>,
    ) -> BTreeSet<Fault> {
        let vocabulary = &context.declared.vocabulary;
        // Nothing else in such a record can be checked.
        let mut faults: BTreeSet<Fault> = fields
            .iter()
            .filter(|(_, value)| !readable(value))
            .map(|(key, _)| Fault::new(key.clone(), Hides::Any))
            .collect();
        if !faults.is_empty() {
            return faults;
        }
        faults.extend(self.undeclared(fields, context));
        let mut lacking = self.lacking(fields);
        if rows.iter().any(|(relation, target)| {
            !self.rows.contains(relation.as_str())
                && (vocabulary.paths.contains(relation.as_str())
                    || self.is_foreign(relation, vocabulary, context.is_led_to(target)))
                && !context.has_entry(fields, relation, target)
        }) {
            // What the frontmatter lacks can stand in the table.
            lacking.retain(|fault| !fault.can_hide());
            faults.insert(Fault::body_table(Hides::Any));
        }
        faults.extend(lacking);
        faults
    }

    /// The faults of a principal: what its author can have written there instead
    /// of a relation of a group or a grant to it.
    #[implements("FR-268-AC-21")]
    fn faults_to_itself(
        &self,
        fields: &Map<String, Value>,
        context: &Context<'_>,
    ) -> BTreeSet<Fault> {
        self.undeclared(fields, context)
            .into_iter()
            .filter(Fault::can_hide)
            .map(|fault| Fault {
                hides: Hides::ToItself,
                ..fault
            })
            .collect()
    }

    /// The keys that the type does not declare, and the faults of the entries of
    /// `relationships`.
    fn undeclared(&self, fields: &Map<String, Value>, context: &Context<'_>) -> Vec<Fault> {
        let mut faults: Vec<_> = self
            .undeclared_keys(fields, context)
            .map(|(key, value)| {
                Fault::new(key.clone(), Hides::any_if(context.can_relate(key, value)))
            })
            .collect();
        for (index, entry) in entries(fields).enumerate() {
            faults.extend(self.entry_faults(index, entry, context));
        }
        faults
    }

    fn undeclared_keys<'f>(
        &self,
        fields: &'f Map<String, Value>,
        context: &Context<'_>,
    ) -> impl Iterator<Item = (&'f String, &'f Value)> {
        let paths = &context.declared.vocabulary.paths;
        fields.iter().filter(move |(key, value)| {
            !self.known.contains(*key)
                && (paths.contains(key.as_str()) || !readable(value) || self.refuses(key, value))
        })
    }

    /// The faults of one entry of `relationships`. Quire reads `type` and
    /// `target`, passes over every other key, and takes a target alone as a
    /// reference.
    #[implements("FR-268-AC-14")]
    fn entry_faults(&self, index: usize, entry: &Value, context: &Context<'_>) -> Vec<Fault> {
        let place = format!("{RELATIONSHIPS}[{index}]");
        let Some(members) = entry.as_object() else {
            return vec![Fault::new(place, Hides::Any)];
        };
        let relation = text(entry, "type");
        let target = text(entry, "target");
        let is_readable = relation.is_some() && target.is_some();
        let mut faults: Vec<Fault> = members
            .iter()
            .filter(|(key, _)| !is_entry_key(key))
            .map(|(key, value)| {
                let can_hide = !is_readable || context.can_relate(key, value);
                Fault::new(format!("{place}.{key}"), Hides::any_if(can_hide))
            })
            .collect();
        if faults.is_empty() {
            if target.is_none() {
                faults.push(Fault::new(format!("{place}.target"), Hides::Any));
            }
            let is_reference =
                is_plain(entry) && target.is_none_or(|target| self.can_refer_to(target, context));
            if relation.is_none() && !is_reference {
                faults.push(Fault::new(format!("{place}.type"), Hides::Any));
            }
        }
        if let Some(relation) = relation {
            let vocabulary = &context.declared.vocabulary;
            let leads_on = target.is_some_and(|target| context.is_led_to(target));
            if self.is_foreign(relation, vocabulary, leads_on) {
                faults.push(Fault::new(
                    format!("{RELATIONSHIPS}: {relation}"),
                    Hides::Any,
                ));
            } else if leads_on
                && target.is_some_and(|target| self.misleads(relation, target, context))
            {
                faults.push(Fault::new(format!("{place}.target"), Hides::Any));
            }
        }
        faults
    }

    /// Whether the type has plain references, and to a record like `target`.
    fn can_refer_to(&self, target: &str, context: &Context<'_>) -> bool {
        self.archetype
            .allowed_links()
            .get(REFERENCES)
            .is_some_and(|allowed| {
                allowed.iter().any(|token| token == "*")
                    || context
                        .target_kind(target)
                        .is_some_and(|kind| context.admits(allowed, kind))
            })
    }

    /// Whether a relation that no path follows names a record that the type does
    /// not allow there. Its author can have meant another relation. Quire reports
    /// the wrong target of a relation that a path follows.
    fn misleads(&self, relation: &str, target: &str, context: &Context<'_>) -> bool {
        !self.paths.contains(relation)
            && self
                .archetype
                .allowed_links()
                .get(relation)
                .is_some_and(|allowed| {
                    context
                        .target_kind(target)
                        .is_some_and(|kind| !context.admits(allowed, kind))
                })
    }

    /// The keys and relations that the type requires and the record lacks.
    fn lacking(&self, fields: &Map<String, Value>) -> BTreeSet<Fault> {
        let whole = Value::Object(fields.clone());
        let mut faults: BTreeSet<Fault> = BTreeSet::new();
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
        for relation in self
            .archetype
            .frontmatter_schema
            .as_deref()
            .map_or_default(alternatives)
        {
            let place = format!("{RELATIONSHIPS}: {relation}");
            let relations = vec![relation];
            if !has_relation(fields.get(RELATIONSHIPS), &relations)
                && !faults.iter().any(|fault| fault.place.contains(&place))
            {
                faults.insert(Fault::new(place, Hides::OneOf(relations)));
            }
        }
        faults
    }

    /// Whether a relation that the type does not declare can stand for one that a
    /// query follows. A loaded module says what a known relation means, so that one
    /// can only if a path can lead to its target.
    fn is_foreign(&self, relation: &str, vocabulary: &Vocabulary<'_>, leads_on: bool) -> bool {
        let is_known = vocabulary.others.contains(relation) && !vocabulary.paths.contains(relation);
        !self.declares(relation, vocabulary) && (!is_known || leads_on)
    }

    /// Whether a record of this type can have the relation. A type that lists no
    /// relations can have one of no path family that a loaded module declares.
    fn declares(&self, relation: &str, vocabulary: &Vocabulary<'_>) -> bool {
        let allowed = self.archetype.allowed_links();
        self.paths.contains(relation)
            || allowed.contains_key(relation)
            || (allowed.is_empty()
                && !vocabulary.paths.contains(relation)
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

fn entries(fields: &Map<String, Value>) -> impl Iterator<Item = &Value> {
    fields
        .get(RELATIONSHIPS)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The usable text of an entry's member, by Quire's rule.
fn text<'v>(entry: &'v Value, key: &str) -> Option<&'v str> {
    entry.get(key)?.as_str().filter(|text| !text.is_empty())
}

fn is_entry_key(key: &str) -> bool {
    matches!(key, "type" | "target")
}

/// Whether the entry has no key but `target`.
fn is_plain(entry: &Value) -> bool {
    entry
        .as_object()
        .is_some_and(|members| members.keys().all(|key| key == "target"))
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
            ("minItems", false) => {
                let place = authored(self.path, names)?;
                (place == RELATIONSHIPS).then(|| Fault::new(place, Hides::Any))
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

/// The relations that a frontmatter schema asks for in one of its alternatives.
/// A record that takes another one is valid and has no such relation to follow.
fn alternatives(schema: &Value) -> Vec<String> {
    ["anyOf", "oneOf"]
        .iter()
        .filter_map(|rule| schema.get(rule)?.as_array())
        .flatten()
        .filter_map(|branch| {
            branch
                .get("properties")?
                .get(RELATIONSHIPS)?
                .get("contains")
        })
        .flat_map(relations)
        .collect()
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
