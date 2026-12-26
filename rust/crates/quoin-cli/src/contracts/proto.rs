// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Protobuf contract projection from parsed descriptors for FR-271.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write;

use ix_trace_rs::implements;
use prost::Message;
use prost_types::{DescriptorProto, EnumDescriptorProto, MethodDescriptorProto};

use super::inventory::{Format, Id, Kind, Parsed, Record, Reference};

#[cfg(any(test, fuzzing))]
#[path = "proto_rules.rs"]
pub(super) mod rules;

const MAX_NESTING: usize = 64;

#[implements("FR-271-AC-1", "FR-271-AC-3")]
pub(super) fn parse(path: &str, text: &str) -> Result<Parsed, String> {
    check_depth(text)?;
    let mut file = protox_parse::parse(path, text).map_err(|error| error.to_string())?;
    let package = file.package.as_deref().unwrap_or_default();
    let imports: BTreeSet<_> = file.dependency.iter().cloned().collect();
    let public_imports = file
        .public_dependency
        .iter()
        .filter_map(|index| file.dependency.get(usize::try_from(*index).ok()?).cloned())
        .collect();
    let mut records = Vec::new();

    for service in &mut file.service {
        let name = symbol(package, service.name());
        for method in std::mem::take(&mut service.method) {
            records.push(project_method(path, &name, package, &method));
        }
        records.push(project(path, name, Kind::Service, service));
    }
    for message in file.message_type {
        project_message(path, package, message, &mut records);
    }
    for enumeration in file.enum_type {
        records.push(project_enum(path, package, &enumeration));
    }

    // File-level options, extensions and imports belong to a separate
    // contract so an edit there cannot move a declaration's identity.
    file.message_type = Vec::new();
    file.enum_type = Vec::new();
    file.service = Vec::new();
    file.source_code_info = None;
    let mut root = project(path, "#".to_owned(), Kind::Component, &file);
    for import in &imports {
        root.declared.insert(Reference::Import(import.clone()));
    }
    records.push(root);
    Ok(Parsed {
        imports,
        public_imports,
        ..Parsed::from(records)
    })
}

fn project(path: &str, name: String, kind: Kind, descriptor: &impl Message) -> Record {
    let encoded = descriptor.encode_to_vec();
    let mut hex = String::with_capacity(2 * encoded.len());
    for byte in encoded {
        let _ = write!(hex, "{byte:02x}");
    }
    Record::new(
        Format::Protobuf,
        path,
        name,
        kind,
        serde_json::json!({"descriptor_hex": hex}),
    )
}

fn symbol(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_owned()
    } else {
        format!("{scope}.{name}")
    }
}

fn field_refs(record: &mut Record, names: impl IntoIterator<Item = String>, scope: &str) {
    record.declared.extend(
        names
            .into_iter()
            .filter(|name| !name.is_empty())
            .map(|name| Reference::Proto {
                name,
                scope: scope.to_owned(),
            }),
    );
}

fn project_message(
    path: &str,
    scope: &str,
    mut message: DescriptorProto,
    records: &mut Vec<Record>,
) {
    let name = symbol(scope, message.name());
    let mut nested = Vec::new();
    for child in std::mem::take(&mut message.nested_type) {
        nested.push(symbol(&name, child.name()));
        project_message(path, &name, child, records);
    }
    for enumeration in std::mem::take(&mut message.enum_type) {
        nested.push(symbol(&name, enumeration.name()));
        records.push(project_enum(path, &name, &enumeration));
    }
    let mut record = project(path, name.clone(), Kind::Message, &message);
    field_refs(
        &mut record,
        message
            .field
            .iter()
            .chain(&message.extension)
            .flat_map(|field| {
                [field.type_name.clone(), field.extendee.clone()]
                    .into_iter()
                    .flatten()
            })
            .chain(nested.into_iter().map(|id| format!(".{id}"))),
        &name,
    );
    records.push(record);
}

fn project_enum(path: &str, scope: &str, enumeration: &EnumDescriptorProto) -> Record {
    project(
        path,
        symbol(scope, enumeration.name()),
        Kind::Enum,
        enumeration,
    )
}

fn project_method(
    path: &str,
    service: &str,
    scope: &str,
    method: &MethodDescriptorProto,
) -> Record {
    let mut record = project(
        path,
        symbol(service, method.name()),
        Kind::Operation,
        method,
    );
    record.service = Some(service.to_owned());
    field_refs(
        &mut record,
        [
            method.input_type().to_owned(),
            method.output_type().to_owned(),
        ],
        scope,
    );
    record
}

pub(super) fn symbol_index(inputs: &BTreeMap<String, Parsed>) -> BTreeMap<&str, Vec<&Id>> {
    let mut symbols: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for record in inputs.values().flat_map(|source| &source.records) {
        if record.id.format == Format::Protobuf && matches!(record.kind, Kind::Message | Kind::Enum)
        {
            symbols
                .entry(record.id.locator.as_str())
                .or_default()
                .push(&record.id);
        }
    }
    symbols
}

/// Apply protobuf lexical scoping and restrict visibility to direct imports
/// and the public imports they re-export.
#[implements("FR-271-AC-2")]
pub(super) fn resolve(
    inputs: &BTreeMap<String, Parsed>,
    symbols: &BTreeMap<&str, Vec<&Id>>,
    path: &str,
    name: &str,
    scope: &str,
) -> Option<Vec<Id>> {
    let mut visible = BTreeSet::from([path]);
    let mut queue: VecDeque<_> = inputs
        .get(path)?
        .imports
        .iter()
        .map(String::as_str)
        .collect();
    while let Some(import) = queue.pop_front() {
        if visible.insert(import)
            && let Some(source) = inputs.get(import)
        {
            if visible.len() > 256 {
                return None;
            }
            queue.extend(source.public_imports.iter().map(String::as_str));
        }
    }
    let mut candidates = Vec::new();
    if let Some(name) = name.strip_prefix('.') {
        candidates.push(name.to_owned());
    } else {
        let mut current = scope;
        while !current.is_empty() {
            candidates.push(symbol(current, name));
            current = current.rsplit_once('.').map_or("", |(parent, _)| parent);
        }
        candidates.push(name.to_owned());
    }
    for candidate in candidates {
        let Some(ids) = symbols.get(candidate.as_str()) else {
            continue;
        };
        let mut matching = ids.iter().filter(|id| visible.contains(id.path.as_str()));
        if let Some(id) = matching.next() {
            return matching.next().is_none().then(|| vec![(**id).clone()]);
        }
    }
    None
}

// The descriptor parser descends recursively through declarations and
// aggregate option values. Count nested syntax before entering that parser.
fn check_depth(text: &str) -> Result<(), String> {
    let mut bytes = text.bytes().peekable();
    let mut depth = 0usize;
    while let Some(byte) = bytes.next() {
        match (byte, bytes.peek().copied()) {
            (b'/', Some(b'/')) => {
                let _ = bytes.by_ref().find(|byte| *byte == b'\n');
            }
            (b'/', Some(b'*')) => {
                bytes.next();
                while let Some(byte) = bytes.next() {
                    if byte == b'*' && bytes.next_if_eq(&b'/').is_some() {
                        break;
                    }
                }
            }
            (b'"' | b'\'', _) => {
                while let Some(current) = bytes.next() {
                    if current == byte {
                        break;
                    }
                    if current == b'\\' {
                        bytes.next();
                    }
                }
            }
            (b'{' | b'[' | b'(' | b'<', _) => {
                depth += 1;
                if depth > MAX_NESTING {
                    return Err("protobuf nesting exceeds 64".to_owned());
                }
            }
            (b'}' | b']' | b')' | b'>', _) => depth = depth.saturating_sub(1),
            _ => (),
        }
    }
    Ok(())
}
