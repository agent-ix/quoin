// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-271 `OpenAPI` and JSON Schema projections and local references.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde_json::{Map, Value};

use super::inventory::{Format, Id, Kind, Parsed, Record, Reference, Refusal};

#[cfg(any(test, fuzzing))]
#[path = "json_rules.rs"]
pub(super) mod rules;

#[cfg(any(test, fuzzing))]
#[path = "json_schema_rules.rs"]
pub(super) mod schema_rules;

const METHODS: &[&str] = &[
    "get", "put", "post", "delete", "options", "head", "patch", "trace", "query",
];

pub(super) fn format_hint(path: &str) -> Option<Format> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, extension) = name.rsplit_once('.')?;
    if !matches!(extension, "yaml" | "yml" | "json") {
        return None;
    }
    if matches!(stem, "openapi" | "swagger") || stem.ends_with(".openapi") {
        Some(Format::OpenApi)
    } else if extension == "json" && (stem == "schema" || stem.ends_with(".schema")) {
        Some(Format::JsonSchema)
    } else {
        None
    }
}

/// Whether the text names a format that no other file names. A configuration
/// file for an editor has a `$schema` of another address.
#[implements("FR-271-AC-5")]
pub(super) fn names_format(text: &str) -> bool {
    text.contains("openapi") || text.contains("json-schema.org")
}

/// Whether the text holds a word that a contract without a sure marker holds
/// too. Many other files hold one, such as `$schema` in a configuration file. So
/// a file that cannot be read after this matters only to a comparison that
/// changes it.
pub(super) fn may_hold_contract(text: &str) -> bool {
    [
        "$schema",
        "asyncapi",
        "swagger",
        "$defs",
        "definitions",
        "properties",
    ]
    .iter()
    .any(|word| text.contains(word))
}

#[implements("FR-271-AC-1", "FR-271-AC-3", "FR-271-AC-5")]
pub(super) fn parse(
    path: &str,
    text: &str,
    hint: Option<Format>,
) -> Result<Option<Parsed>, Refusal> {
    let value = document(path, text).map_err(Refusal::Unreadable)?;
    if value.get("openapi").is_none() {
        for (member, name) in [("asyncapi", "AsyncAPI"), ("swagger", "OpenAPI 2 (Swagger)")] {
            if let Some(version) = value
                .get(member)
                .filter(|version| version.is_string() || version.is_number())
            {
                return Err(Refusal::Unsupported(format!(
                    "{name} {version} is not supported"
                )));
            }
        }
    }
    let format = hint.or_else(|| {
        if value.get("openapi").is_some() {
            Some(Format::OpenApi)
        } else if states_schema(&value) {
            Some(Format::JsonSchema)
        } else {
            None
        }
    });
    let records = match format {
        Some(Format::OpenApi) => openapi(path, &value),
        Some(Format::JsonSchema) => json_schema(path, (Position::Definition, &value)),
        Some(Format::Protobuf) | None => return Ok(None),
    }
    .map_err(Refusal::Unsupported)?;
    Ok(Some(Parsed {
        json: Some(value),
        ..Parsed::from(records)
    }))
}

/// Whether a document is a JSON Schema. Configuration files have a `$schema`
/// too, which names the schema of the file for an editor. So a dialect that is
/// not of json-schema.org needs the form of a schema beside it.
#[implements("FR-271-AC-5")]
fn states_schema(value: &Value) -> bool {
    let Some(dialect) = value.get("$schema") else {
        return schema_shaped(value);
    };
    let published = dialect
        .as_str()
        .and_then(|dialect| dialect.split_once("://"))
        .is_some_and(|(_, place)| place.starts_with("json-schema.org/"));
    let type_name = |name: &Value| {
        name.as_str().is_some_and(|name| {
            matches!(
                name,
                "array" | "boolean" | "integer" | "null" | "number" | "object" | "string"
            )
        })
    };
    let described = value.get("type").is_some_and(|kind| match kind.as_array() {
        Some(names) => !names.is_empty() && names.iter().all(type_name),
        None => type_name(kind),
    });
    let listed = ["allOf", "anyOf", "oneOf", "enum"]
        .iter()
        .any(|key| value.get(key).is_some_and(Value::is_array));
    // Each value of `properties` is a schema: an object, or `true` or `false`.
    let members = value
        .get("properties")
        .and_then(Value::as_object)
        .is_some_and(|members| {
            members
                .values()
                .all(|member| member.is_object() || member.is_boolean())
        });
    published
        || described
        || listed
        || members
        || value.get("$ref").is_some()
        || schema_shaped(value)
}

/// Whether a document without `$schema` has the form of a JSON Schema: a root
/// that describes an object, or that holds named schemas.
#[implements("FR-271-AC-5")]
fn schema_shaped(value: &Value) -> bool {
    let schema = |value: &Value| {
        [
            "$ref",
            "type",
            "properties",
            "enum",
            "allOf",
            "anyOf",
            "oneOf",
        ]
        .iter()
        .any(|key| value.get(key).is_some())
    };
    let named = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_object)
            .is_some_and(|entries| {
                !entries.is_empty()
                    && entries.values().all(Value::is_object)
                    && entries.values().any(schema)
            })
    };
    let describes_object = value.get("type").and_then(Value::as_str) == Some("object")
        || value.get("required").is_some_and(Value::is_array);
    named("$defs")
        || named("definitions")
        || (describes_object && value.get("properties").is_some_and(Value::is_object))
}

fn json_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "json")
}

#[implements("FR-272-AC-1")]
fn document(path: &str, text: &str) -> Result<Value, String> {
    if json_path(path) {
        quoin_store::parse_external(text.as_bytes()).map_err(|error| error.to_string())
    } else {
        quoin_yaml::from_str_bounded(text, 64).map_err(|error| error.to_string())
    }
}

#[implements("FR-271-AC-2", "FR-271-AC-4")]
pub(super) fn fragment(path: &str, text: &str) -> Result<Parsed, String> {
    let value = document(path, text)?;
    // Without a format marker the root can also be a map of chosen names.
    let position = if value.get("$schema").is_some() {
        Position::Definition
    } else {
        Position::Open
    };
    let records = json_schema(path, (position, &value))?;
    Ok(Parsed {
        json: Some(value),
        ..Parsed::from(records)
    })
}

fn object(value: &Value) -> Result<&Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| "expected an object".to_owned())
}

fn child_map<'a>(value: &'a Value, key: &str) -> Result<Option<&'a Map<String, Value>>, String> {
    value.get(key).map(object).transpose()
}

fn title(value: &Value) -> Option<String> {
    value
        .get("title")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn segment(text: &str) -> String {
    text.replace('~', "~0").replace('/', "~1")
}

/// What stands at a place of a document. The same word is a member of the
/// format at one place and a name that its author chose at another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    /// An object of the format, whose members the format defines.
    Definition,
    /// A map from chosen names to definitions.
    Names,
    /// A map from chosen names to such maps, as `callbacks` is.
    NamedMaps,
    /// An Example Object, whose value is literal data.
    Example,
    /// A map from chosen names to Example Objects.
    Examples,
    /// A Link Object, which names an operation.
    Link,
    /// A map from chosen names to Link Objects.
    Links,
    /// A Discriminator Object, which names schemas.
    Discriminator,
    /// The `mapping` of a discriminator, from chosen values to schemas.
    Mapping,
    /// A place that Quoin does not know. Nothing below it is skipped.
    Open,
}

impl Position {
    /// The position of the member `key`, or `None` where it is literal data.
    #[implements("FR-271-AC-4")]
    fn member(self, key: &str, value: &Value) -> Option<Self> {
        match self {
            // An unknown place can hold a discriminator, which its own required
            // member shows.
            Self::Open if key == "discriminator" && value.get("propertyName").is_some() => {
                Some(Self::Discriminator)
            }
            Self::Open | Self::Mapping => Some(Self::Open),
            Self::Discriminator => Some(if key == "mapping" {
                Self::Mapping
            } else {
                Self::Open
            }),
            Self::Links => Some(Self::Link),
            // Values that a client sends to the operation, which are data.
            Self::Link => match key {
                "parameters" | "requestBody" => None,
                "server" => Some(Self::Definition),
                _ => Some(Self::Open),
            },
            Self::Names => Some(Self::Definition),
            Self::NamedMaps => Some(Self::Names),
            Self::Examples => Some(Self::Example),
            Self::Example => {
                (!matches!(key, "value" | "dataValue" | "serializedValue")).then_some(Self::Open)
            }
            Self::Definition => match key {
                "default" | "example" | "enum" | "const" => None,
                "examples" => value.is_object().then_some(Self::Examples),
                "callbacks" => Some(Self::NamedMaps),
                "discriminator" => Some(Self::Discriminator),
                "links" => Some(Self::Links),
                "$defs"
                | "additionalOperations"
                | "content"
                | "definitions"
                | "dependencies"
                | "dependentSchemas"
                | "encoding"
                | "headers"
                | "patternProperties"
                | "properties"
                | "responses"
                | "variables" => Some(Self::Names),
                "additionalItems"
                | "additionalProperties"
                | "allOf"
                | "anyOf"
                | "contains"
                | "contentSchema"
                | "else"
                | "if"
                | "itemEncoding"
                | "itemSchema"
                | "items"
                | "not"
                | "oneOf"
                | "parameters"
                | "prefixEncoding"
                | "prefixItems"
                | "propertyNames"
                | "requestBody"
                | "schema"
                | "server"
                | "servers"
                | "then"
                | "unevaluatedItems"
                | "unevaluatedProperties" => Some(Self::Definition),
                key if METHODS.contains(&key) => Some(Self::Definition),
                _ => Some(Self::Open),
            },
        }
    }

    /// The reference that the text `raw` of the member `key` of `map` is, if it
    /// is one.
    #[implements("FR-271-AC-6")]
    fn reference(
        self,
        map: &Map<String, Value>,
        (key, raw): (&str, &str),
        resource_base: bool,
    ) -> Option<Reference> {
        let json = |resource_base| Reference::Json {
            raw: raw.to_owned(),
            resource_base,
        };
        match (self, key) {
            (Self::Mapping, _) | (Self::Discriminator, "defaultMapping") => {
                Some(Reference::Mapping {
                    raw: raw.to_owned(),
                    resource_base,
                })
            }
            (Self::Link, "operationId") => Some(Reference::Operation(raw.to_owned())),
            (Self::Open, "operationId") if link_shaped(map) => {
                Some(Reference::Operation(raw.to_owned()))
            }
            (_, "$ref") | (Self::Link | Self::Open, "operationRef") => Some(json(resource_base)),
            (_, "$dynamicRef" | "$recursiveRef") => Some(json(true)),
            _ => None,
        }
    }
}

/// Whether an object at an unknown place has only members of a Link Object. An
/// operation has an `operationId` too, and other members beside it.
fn link_shaped(map: &Map<String, Value>) -> bool {
    map.keys().all(|key| {
        matches!(
            key.as_str(),
            "operationId" | "parameters" | "requestBody" | "description" | "server"
        ) || key.starts_with("x-")
    })
}

fn definition(
    format: Format,
    path: &str,
    locator: String,
    kind: Kind,
    (position, body): (Position, Value),
    service: Option<String>,
) -> Record {
    let mut references = BTreeSet::new();
    collect_refs(
        &body,
        position,
        false,
        format == Format::JsonSchema && locator == "#",
        &mut references,
    );
    let mut record = Record::new(format, path, locator, kind, body);
    record.declared = references;
    record.service = service;
    record
}

#[implements("FR-271-AC-4")]
fn collect_refs(
    value: &Value,
    position: Position,
    resource_base: bool,
    resource_root: bool,
    refs: &mut BTreeSet<Reference>,
) {
    if let Some(map) = value.as_object() {
        // A chosen name `$id` sets no base for the names beside it.
        let names = matches!(
            position,
            Position::Names | Position::NamedMaps | Position::Links | Position::Mapping
        );
        let resource_base = resource_base || (!resource_root && !names && map.contains_key("$id"));
        for (key, value) in map {
            if let Some(raw) = value.as_str() {
                refs.extend(position.reference(map, (key, raw), resource_base));
            } else if let Some(position) = position.member(key, value) {
                collect_refs(value, position, resource_base, false, refs);
            }
        }
    } else if let Some(values) = value.as_array() {
        for value in values {
            collect_refs(value, position, resource_base, false, refs);
        }
    }
}

#[implements("FR-271-AC-3", "FR-272-AC-2")]
fn openapi(path: &str, value: &Value) -> Result<Vec<Record>, String> {
    let version = value
        .get("openapi")
        .and_then(Value::as_str)
        .and_then(|value| semver::Version::parse(value).ok())
        .filter(|version| version.major == 3 && version.minor <= 2)
        .ok_or("expected a supported OpenAPI 3 document")?;
    let info = value.get("info").ok_or("OpenAPI requires an info object")?;
    if ["title", "version"]
        .iter()
        .any(|key| info.get(key).and_then(Value::as_str).is_none())
    {
        return Err("OpenAPI requires string info.title and info.version fields".to_owned());
    }
    if version.minor == 0 && child_map(value, "paths")?.is_none() {
        return Err("OpenAPI 3.0 requires a paths object".to_owned());
    }
    if version.minor > 0
        && ["paths", "components", "webhooks"]
            .iter()
            .all(|key| value.get(key).is_none())
    {
        return Err("OpenAPI requires a paths, components or webhooks object".to_owned());
    }
    let service = title(info);
    let mut records = Vec::new();
    for key in ["security", "servers"] {
        if let Some(context) = value.get(key) {
            records.push(definition(
                Format::OpenApi,
                path,
                format!("#/{key}"),
                Kind::Component,
                (Position::Definition, context.clone()),
                service.clone(),
            ));
        }
    }
    for family in ["paths", "webhooks"] {
        if let Some(paths) = child_map(value, family)? {
            for (route, item) in paths.iter().filter(|(route, _)| !route.starts_with("x-")) {
                let pointer = format!("#/{family}/{}", segment(route));
                openapi_item(
                    path,
                    value,
                    item,
                    &pointer,
                    service.as_deref(),
                    &mut records,
                )?;
            }
        }
    }
    if let Some(components) = child_map(value, "components")? {
        for (category, entries) in components
            .iter()
            .filter(|(category, _)| !category.starts_with("x-"))
        {
            let position = component_position(category);
            for (name, content) in object(entries)? {
                records.push(definition(
                    Format::OpenApi,
                    path,
                    format!("#/components/{}/{}", segment(category), segment(name)),
                    Kind::Component,
                    (position, content.clone()),
                    service.clone(),
                ));
            }
        }
    }
    Ok(records)
}

/// What stands under a name in this category of the components.
fn component_position(category: &str) -> Position {
    match category {
        "callbacks" => Position::Names,
        "examples" => Position::Example,
        "links" => Position::Link,
        _ => Position::Definition,
    }
}

fn openapi_item(
    path: &str,
    root: &Value,
    item: &Value,
    pointer: &str,
    service: Option<&str>,
    records: &mut Vec<Record>,
) -> Result<(), String> {
    let item = object(item)?;
    for key in ["parameters", "servers"] {
        if let Some(context) = item.get(key) {
            records.push(definition(
                Format::OpenApi,
                path,
                format!("{pointer}/{key}"),
                Kind::Component,
                (Position::Definition, context.clone()),
                service.map(str::to_owned),
            ));
        }
    }
    if item.contains_key("$ref") {
        records.push(definition(
            Format::OpenApi,
            path,
            pointer.to_owned(),
            Kind::Component,
            (Position::Definition, Value::Object(item.clone())),
            service.map(str::to_owned),
        ));
    }
    for (method, body) in item
        .iter()
        .filter(|(method, _)| METHODS.contains(&method.as_str()))
    {
        records.push(operation(
            path,
            root,
            item,
            body,
            (pointer, method),
            service,
        )?);
    }
    if let Some(methods) = item.get("additionalOperations") {
        for (method, body) in object(methods)? {
            records.push(operation(
                path,
                root,
                item,
                body,
                (
                    pointer,
                    &format!("additionalOperations/{}", segment(method)),
                ),
                service,
            )?);
        }
    }
    Ok(())
}

fn operation(
    path: &str,
    root: &Value,
    item: &Map<String, Value>,
    body: &Value,
    location: (&str, &str),
    service: Option<&str>,
) -> Result<Record, String> {
    object(body)?;
    let (pointer, method) = location;
    let mut result = definition(
        Format::OpenApi,
        path,
        format!("{pointer}/{method}"),
        Kind::Operation,
        (Position::Definition, body.clone()),
        service.map(str::to_owned),
    );
    let mut depends = |raw| {
        result.declared.insert(Reference::Json {
            raw,
            resource_base: false,
        });
    };
    if item.contains_key("$ref") {
        depends(pointer.to_owned());
    }
    if item.contains_key("parameters") {
        depends(format!("{pointer}/parameters"));
    }
    if body.get("servers").is_none() {
        if item.contains_key("servers") {
            depends(format!("{pointer}/servers"));
        } else if root.get("servers").is_some() {
            depends("#/servers".to_owned());
        }
    }
    if body.get("security").is_none() && root.get("security").is_some() {
        depends("#/security".to_owned());
    }
    let security = body
        .get("security")
        .or_else(|| root.get("security"))
        .and_then(Value::as_array);
    for requirement in security.into_iter().flatten().filter_map(Value::as_object) {
        for scheme in requirement.keys() {
            result.declared.insert(Reference::Json {
                raw: format!("#/components/securitySchemes/{}", segment(scheme)),
                resource_base: false,
            });
        }
    }
    Ok(result)
}

fn json_schema(path: &str, (position, body): (Position, &Value)) -> Result<Vec<Record>, String> {
    if !(body.is_object() || body.is_boolean()) {
        return Err("expected a JSON Schema object or boolean".to_owned());
    }
    if let Some(dialect) = body.get("$schema") {
        let dialect = dialect.as_str().unwrap_or_default().trim_end_matches('#');
        if !matches!(
            dialect,
            "https://json-schema.org/draft/2020-12/schema"
                | "https://json-schema.org/draft/2019-09/schema"
                | "http://json-schema.org/draft-07/schema"
                | "http://json-schema.org/draft-06/schema"
                | "http://json-schema.org/draft-04/schema"
        ) {
            return Err(format!("unsupported JSON Schema dialect: {dialect}"));
        }
    }
    let mut records = Vec::new();
    schema_nodes(path, "#", (position, body), &mut records)?;
    Ok(records)
}

fn schema_nodes(
    path: &str,
    pointer: &str,
    (position, body): (Position, &Value),
    records: &mut Vec<Record>,
) -> Result<(), String> {
    if !(body.is_object() || body.is_boolean()) {
        return Err("expected a JSON Schema definition object or boolean".to_owned());
    }
    let mut normalized = body.clone();
    for container in ["$defs", "definitions"] {
        if let Some(definitions) = child_map(body, container)? {
            for (name, content) in definitions {
                schema_nodes(
                    path,
                    &format!("{pointer}/{container}/{}", segment(name)),
                    (position, content),
                    records,
                )?;
            }
            if let Some(map) = normalized.as_object_mut() {
                map.remove(container);
            }
        }
    }
    records.push(definition(
        Format::JsonSchema,
        path,
        pointer.to_owned(),
        Kind::Schema,
        (position, normalized),
        None,
    ));
    Ok(())
}

/// Resolve Git-relative document references and JSON pointer fragments.
#[implements("FR-271-AC-2", "FR-272-AC-2")]
pub(super) fn resolve(
    inputs: &BTreeMap<String, Parsed>,
    path: &str,
    raw: &str,
    resource_base: bool,
    remaining: usize,
) -> Result<Option<Vec<Id>>, ()> {
    let Some((target_path, pointer)) = reference_location(path, raw, resource_base) else {
        return Ok(None);
    };
    let Some(target) = inputs.get(&target_path) else {
        return Ok(None);
    };
    if target
        .json
        .as_ref()
        .and_then(|document| document.pointer(&pointer))
        .is_none()
    {
        return Ok(None);
    }
    let locator = format!("#{pointer}");
    let record = target
        .records
        .iter()
        .filter(|record| {
            record.id.locator == locator
                || locator
                    .strip_prefix(&record.id.locator)
                    .is_some_and(|tail| tail.starts_with('/'))
        })
        .max_by_key(|record| record.id.locator.len());
    if let Some(record) = record {
        if remaining == 0 {
            return Err(());
        }
        Ok(Some(vec![record.id.clone()]))
    } else {
        let targets: Vec<_> = target
            .records
            .iter()
            .filter(|record| {
                record
                    .id
                    .locator
                    .strip_prefix(&locator)
                    .is_some_and(|tail| tail.starts_with('/'))
            })
            .take(remaining.saturating_add(1))
            .collect();
        if targets.len() > remaining {
            return Err(());
        }
        Ok((!targets.is_empty()).then(|| {
            targets
                .into_iter()
                .map(|record| record.id.clone())
                .collect()
        }))
    }
}

/// The names by which one part of an `OpenAPI` document refers to another
/// without a reference.
pub(super) struct Names<'a> {
    operations: BTreeMap<&'a str, BTreeSet<&'a Id>>,
    schemas: BTreeMap<&'a str, BTreeSet<&'a Id>>,
}

impl<'a> Names<'a> {
    pub(super) fn of(inputs: &'a BTreeMap<String, Parsed>) -> Self {
        let mut names = Self {
            operations: BTreeMap::new(),
            schemas: BTreeMap::new(),
        };
        for record in inputs.values().flat_map(|source| &source.records) {
            let position = match record.id.format {
                Format::Protobuf => continue,
                // A file that a document refers to, such as one with a path.
                Format::JsonSchema => Position::Open,
                Format::OpenApi => {
                    let component = record.id.locator.strip_prefix("#/components/");
                    let category = component.and_then(|place| place.split_once('/'));
                    if let Some(("schemas", name)) = category {
                        names.schemas.entry(name).or_default().insert(&record.id);
                    }
                    category.map_or(Position::Definition, |(category, _)| {
                        component_position(category)
                    })
                }
            };
            let mut found = Vec::new();
            if record.kind == Kind::Operation {
                found.extend(operation_id(&record.definition));
            }
            operation_ids(&record.definition, position, &mut found);
            for name in found {
                names.operations.entry(name).or_default().insert(&record.id);
            }
        }
        names
    }
}

fn operation_id(operation: &Value) -> Option<&str> {
    operation.get("operationId").and_then(Value::as_str)
}

/// The ids of the operations below `value`: of a path item in a file of its
/// own, among the components, or of a callback.
fn operation_ids<'a>(value: &'a Value, position: Position, found: &mut Vec<&'a str>) {
    if let Some(map) = value.as_object() {
        for (key, value) in map {
            let Some(below) = position.member(key, value) else {
                continue;
            };
            if matches!(position, Position::Definition | Position::Open) {
                if METHODS.contains(&key.as_str()) {
                    found.extend(operation_id(value));
                } else if key == "additionalOperations" {
                    let operations = value.as_object().into_iter().flat_map(Map::values);
                    found.extend(operations.filter_map(operation_id));
                }
            }
            operation_ids(value, below, found);
        }
    } else if let Some(values) = value.as_array() {
        for value in values {
            operation_ids(value, position, found);
        }
    }
}

/// The records with a name: those of the same document, else those of every
/// document. A document that others refer to can name a part of the document
/// that refers to it.
fn nearest(
    named: Option<&BTreeSet<&Id>>,
    path: &str,
    remaining: usize,
) -> Result<Option<Vec<Id>>, ()> {
    let Some(named) = named else {
        return Ok(None);
    };
    let own: Vec<Id> = named
        .iter()
        .filter(|id| id.path == path)
        .map(|id| (*id).clone())
        .collect();
    let targets = if own.is_empty() {
        named.iter().map(|id| (*id).clone()).collect()
    } else {
        own
    };
    if targets.len() > remaining {
        return Err(());
    }
    Ok(Some(targets))
}

/// Resolve a value of `discriminator.mapping`: a reference, or the name of a
/// schema among the components. A name comes first, as the format says.
#[implements("FR-271-AC-6")]
pub(super) fn resolve_mapping(
    (inputs, names): (&BTreeMap<String, Parsed>, &Names<'_>),
    path: &str,
    raw: &str,
    resource_base: bool,
    remaining: usize,
) -> Result<Option<Vec<Id>>, ()> {
    if let Some(targets) = nearest(names.schemas.get(raw), path, remaining)? {
        return Ok(Some(targets));
    }
    resolve(inputs, path, raw, resource_base, remaining)
}

/// Resolve the `operationId` that a Link names.
#[implements("FR-271-AC-6")]
pub(super) fn resolve_operation(
    names: &Names<'_>,
    path: &str,
    name: &str,
    remaining: usize,
) -> Result<Option<Vec<Id>>, ()> {
    nearest(names.operations.get(name), path, remaining)
}

pub(super) fn reference_location(
    path: &str,
    raw: &str,
    resource_base: bool,
) -> Option<(String, String)> {
    if resource_base {
        return None;
    }
    let (file, pointer) = raw.split_once('#').unwrap_or((raw, ""));
    let target_path = if file.is_empty() {
        path.to_owned()
    } else {
        local_path(path, &decode(file)?)?
    };
    let pointer = decode(pointer)?;
    (pointer.is_empty() || pointer.starts_with('/')).then_some((target_path, pointer))
}

fn decode(input: &str) -> Option<String> {
    let mut bytes = input.bytes();
    let mut decoded = Vec::with_capacity(input.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
}

fn local_path(path: &str, file: &str) -> Option<String> {
    if file.starts_with('/') || file.contains([':', '\\', '?', '\0']) {
        return None;
    }
    let mut parts: Vec<_> = path.split('/').collect();
    parts.pop();
    for part in file.split('/') {
        match part {
            "." => (),
            ".." => {
                parts.pop()?;
            }
            "" => return None,
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}
