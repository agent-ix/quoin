// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Repeated keys, looked for in the parser's events.
//!
//! The loader builds each mapping as a hash map, so it keeps the last value of a
//! repeated key and the tree no longer shows that there was another. The events
//! still have every key, with its line, and expand no alias.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use saphyr::Yaml;
use saphyr_parser::{Event, Parser};

use crate::{YamlError, mapping_key};

/// A mapping or sequence that the events have opened and not closed.
enum Collection {
    Mapping {
        /// Each key so far and the line that gives it.
        lines: HashMap<String, usize>,
        /// The last key, or an empty one for a key that is no scalar.
        key: String,
        is_value_next: bool,
    },
    Sequence {
        items: usize,
    },
}

impl Collection {
    /// Take the next node. Whether it is a key.
    fn add(&mut self) -> bool {
        match self {
            Self::Sequence { items } => {
                *items += 1;
                false
            }
            Self::Mapping {
                key, is_value_next, ..
            } => {
                let is_key = !*is_value_next;
                *is_value_next = is_key;
                if is_key {
                    key.clear();
                }
                is_key
            }
        }
    }

    /// Keep the text of the key that was just taken. The line of the same key
    /// before it, if there is one.
    fn name(&mut self, text: String, line: usize) -> Option<usize> {
        let Self::Mapping { lines, key, .. } = self else {
            return None;
        };
        key.clone_from(&text);
        match lines.entry(text) {
            Entry::Vacant(entry) => {
                entry.insert(line);
                None
            }
            Entry::Occupied(entry) => Some(*entry.get()),
        }
    }

    /// The key or index of the last node.
    fn place(&self) -> String {
        match self {
            Self::Mapping { key, .. } => key.clone(),
            Self::Sequence { items } => items.saturating_sub(1).to_string(),
        }
    }
}

/// Call `on_repeated` for each key that its mapping has already, with the open
/// collections, the key, and the lines that give it first and again.
///
/// Two keys are the same when [`mapping_key`] gives one text for both. A sequence
/// or mapping that is a key is left to the conversion, which refuses it.
fn walk(
    yaml: &str,
    mut on_repeated: impl FnMut(&[Collection], String, usize, usize) -> Result<(), YamlError>,
) -> Result<(), YamlError> {
    let mut open: Vec<Collection> = Vec::new();
    // The key text of each anchored scalar, by anchor.
    let mut anchored: HashMap<usize, String> = HashMap::new();
    for event in Parser::new_from_str(yaml) {
        let (event, span) = event?;
        if matches!(event, Event::MappingEnd | Event::SequenceEnd) {
            open.pop();
            continue;
        }
        let is_node = matches!(
            event,
            Event::Scalar(..)
                | Event::Alias(_)
                | Event::MappingStart(..)
                | Event::SequenceStart(..)
        );
        let is_key = is_node && open.last_mut().is_some_and(Collection::add);
        let key = match event {
            Event::Scalar(text, style, anchor, tag) if is_key || anchor > 0 => {
                let node = Yaml::value_from_cow_and_metadata(text, style, tag.as_ref());
                let key = mapping_key(&node);
                if anchor > 0
                    && let Ok(key) = &key
                {
                    anchored.insert(anchor, key.clone());
                }
                if !is_key {
                    continue;
                }
                key?
            }
            Event::Alias(anchor) if is_key => anchored.get(&anchor).cloned().ok_or_else(|| {
                YamlError::Unrepresentable(
                    "an alias of something other than a scalar used as a mapping key".to_owned(),
                )
            })?,
            Event::MappingStart(..) => {
                open.push(Collection::Mapping {
                    lines: HashMap::new(),
                    key: String::new(),
                    is_value_next: false,
                });
                continue;
            }
            Event::SequenceStart(..) => {
                open.push(Collection::Sequence { items: 0 });
                continue;
            }
            _ => continue,
        };
        let line = span.start.line();
        if let Some(first) = open
            .last_mut()
            .and_then(|mapping| mapping.name(key.clone(), line))
        {
            on_repeated(&open, key, first, line)?;
        }
    }
    Ok(())
}

/// Refuse a document in which one mapping gives a key more than once.
pub(crate) fn refuse_repeated(yaml: &str) -> Result<(), YamlError> {
    walk(yaml, |_, key, first, again| {
        Err(YamlError::RepeatedKey { key, first, again })
    })
}

/// The keys that stand more than once in their mapping, each as the keys and the
/// sequence indexes that lead to it, for a text that another reader accepted.
///
/// # Errors
///
/// Returns [`YamlError::Scan`] when the input is not well-formed YAML and
/// [`YamlError::Unrepresentable`] for a key that has no text.
pub fn repeated_keys(yaml: &str) -> Result<BTreeSet<Vec<String>>, YamlError> {
    let mut repeated = BTreeSet::new();
    walk(yaml, |open, _, _, _| {
        repeated.insert(open.iter().map(Collection::place).collect());
        Ok(())
    })?;
    Ok(repeated)
}
