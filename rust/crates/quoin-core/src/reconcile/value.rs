// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Strict reading of JSON inputs: a member given twice is refused, and a
//! number keeps the text it was written with (FR-301).

use std::collections::BTreeMap;
use std::marker::PhantomData;

use ix_trace_rs::implements;
use serde::de::{Deserialize, DeserializeOwned, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

use super::refused;
use crate::error::CoreError;

const MAX_DEPTH: usize = 64;

/// The members of one object in the order written, repeated names included.
pub(super) struct Members<V = Box<RawValue>>(pub(super) Vec<(String, V)>);

impl<'de, V: Deserialize<'de>> Deserialize<'de> for Members<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Read<V>(PhantomData<V>);
        impl<'de, V: Deserialize<'de>> Visitor<'de> for Read<V> {
            type Value = Members<V>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Members<V>, A::Error> {
                let mut members = Vec::new();
                while let Some(member) = map.next_entry()? {
                    members.push(member);
                }
                Ok(Members(members))
            }
        }
        deserializer.deserialize_map(Read(PhantomData))
    }
}

/// The members of an object, each value in canonical text.
///
/// # Errors
///
/// Returns why the text is not one object that can be read in full.
pub fn object(text: &str) -> Result<BTreeMap<String, String>, String> {
    members(text, 0)
}

fn members(text: &str, depth: usize) -> Result<BTreeMap<String, String>, String> {
    let Members::<Box<RawValue>>(found) =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    let mut out = BTreeMap::new();
    for (name, raw) in found {
        let value = canonical(raw.get(), depth + 1)?;
        if out.insert(name.clone(), value).is_some() {
            return Err(format!("the member `{name}` is given twice"));
        }
    }
    Ok(out)
}

/// Canonical text of an object of already canonical values.
#[must_use]
pub fn encode(object: &BTreeMap<String, String>) -> String {
    let members: Vec<String> = object
        .iter()
        .map(|(name, value)| format!("{}:{value}", quoted(name)))
        .collect();
    format!("{{{}}}", members.join(","))
}

/// `text` as a JSON string.
#[must_use]
pub fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// Members in name order, no insignificant space, numbers as written.
///
/// # Errors
///
/// Returns why the text is not one JSON value that can be read in full.
#[implements("FR-301-AC-6")]
pub fn canonical(text: &str, depth: usize) -> Result<String, String> {
    if depth > MAX_DEPTH {
        return Err(format!("nested deeper than {MAX_DEPTH}"));
    }
    let text = text.trim();
    let error = |error: serde_json::Error| error.to_string();
    Ok(match text.bytes().next() {
        Some(b'{') => encode(&members(text, depth)?),
        Some(b'[') => {
            let items: Vec<Box<RawValue>> = serde_json::from_str(text).map_err(error)?;
            let items = items
                .iter()
                .map(|item| canonical(item.get(), depth + 1))
                .collect::<Result<Vec<_>, _>>()?;
            format!("[{}]", items.join(","))
        }
        Some(b'"') => quoted(&serde_json::from_str::<String>(text).map_err(error)?),
        _ => serde_json::from_str::<Box<RawValue>>(text)
            .map_err(error)?
            .get()
            .to_owned(),
    })
}

/// One typed document, refused when a member is given twice.
///
/// # Errors
///
/// Returns why the text cannot be read in full as `T`.
pub fn document<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    if !canonical(text, 0)?.starts_with('{') {
        return Err("not one object".to_owned());
    }
    serde_json::from_str(text).map_err(|error| error.to_string())
}

/// `T` from a JSON object already read.
///
/// # Errors
///
/// Returns why the object is not a `T`.
pub(super) fn typed<T: DeserializeOwned>(
    object: serde_json::Map<String, serde_json::Value>,
) -> Result<T, serde_json::Error> {
    serde_json::from_value(serde_json::Value::Object(object))
}

/// The text of each line of a JSON Lines file with its line number. A blank
/// line holds no record.
///
/// # Errors
///
/// Refuses a file that is not UTF-8.
pub fn records<'a>(name: &str, bytes: &'a [u8]) -> Result<Vec<(usize, &'a str)>, CoreError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| refused(format!("{name}: not UTF-8: {error}")))?;
    Ok(text
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| (index + 1, line))
        .collect())
}

/// Every line of a JSON Lines file as `T`, with its line number.
///
/// # Errors
///
/// Refuses the file at its first line that cannot be read in full.
pub fn lines<T: DeserializeOwned>(name: &str, bytes: &[u8]) -> Result<Vec<(usize, T)>, CoreError> {
    records(name, bytes)?
        .into_iter()
        .map(|(number, line)| {
            document(line)
                .map(|value| (number, value))
                .map_err(|error| refused(format!("{name}:{number}: {error}")))
        })
        .collect()
}
