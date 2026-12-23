// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-271 `OpenAPI` and JSON Schema projections and local references.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ix_trace_rs::implements;
use serde_json::{Map, Value};

use super::inventory::{Format, Id, Kind, Parsed, Record, Reference};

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

pub(super) fn has_marker(text: &str) -> bool {
    text.contains("openapi") || text.contains("$schema")
}

#[implements("FR-271-AC-1", "FR-271-AC-3")]
pub(super) fn parse(
    path: &str,
    text: &str,
    hint: Option<Format>,
) -> Result<Option<Parsed>, String> {
    let value = document(path, text)?;
    let format = hint.or_else(|| {
        if value.get("openapi").is_some() {
            Some(Format::OpenApi)
        } else if json_path(path) && value.get("$schema").is_some() {
            Some(Format::JsonSchema)
        } else {
            None
        }
    });
    let records = match format {
        Some(Format::OpenApi) => openapi(path, &value)?,
        Some(Format::JsonSchema) => json_schema(path, (Position::Definition, &value))?,
        Some(Format::Protobuf) | None => return Ok(None),
    };
    Ok(Some(Parsed {
        json: Some(value),
        ..Parsed::from(records)
    }))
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
    /// A place that Quoin does not know. Nothing below it is skipped.
    Open,
}

impl Position {
    /// The position of the member `key`, or `None` where it is literal data.
    #[implements("FR-271-AC-4")]
    fn member(self, key: &str, value: &Value) -> Option<Self> {
        match self {
            Self::Open => Some(Self::Open),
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
                "$defs"
                | "additionalOperations"
                | "content"
                | "definitions"
                | "dependencies"
                | "dependentSchemas"
                | "encoding"
                | "headers"
                | "links"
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
        let names = matches!(position, Position::Names | Position::NamedMaps);
        let resource_base = resource_base || (!resource_root && !names && map.contains_key("$id"));
        for (key, value) in map {
            if key == "$ref"
                && let Some(raw) = value.as_str()
            {
                refs.insert(Reference::Json {
                    raw: raw.to_owned(),
                    resource_base,
                });
            } else if matches!(key.as_str(), "$dynamicRef" | "$recursiveRef")
                && let Some(raw) = value.as_str()
            {
                refs.insert(Reference::Json {
                    raw: raw.to_owned(),
                    resource_base: true,
                });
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
            let position = match category.as_str() {
                "callbacks" => Position::Names,
                "examples" => Position::Example,
                _ => Position::Definition,
            };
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
