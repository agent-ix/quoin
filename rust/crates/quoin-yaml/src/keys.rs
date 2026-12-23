// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Repeated keys, looked for in the parser's events.
//!
//! The loader builds each mapping as a hash map, so it keeps the last value of a
//! repeated key and the tree no longer shows that there was another. The events
//! still have every key, with its line, and expand no alias.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use saphyr::Yaml;
use saphyr_parser::{Event, Parser};

use crate::{YamlError, mapping_key};

/// A sequence or mapping whose end has not been read.
enum Open {
    Sequence,
    Mapping {
        /// Each key so far and the line that gives it.
        lines: HashMap<String, usize>,
        /// Whether the next node is a key and not a value.
        key_next: bool,
    },
}

/// The keys of the open mapping, when the node that starts now is one of them.
///
/// Called once for each node, because keys and values take turns.
fn takes_key(open: &mut [Open]) -> Option<&mut HashMap<String, usize>> {
    let Some(Open::Mapping { lines, key_next }) = open.last_mut() else {
        return None;
    };
    *key_next = !*key_next;
    (!*key_next).then_some(lines)
}

/// Keep `key`, or refuse it when the mapping has it already.
fn keep(lines: &mut HashMap<String, usize>, key: String, line: usize) -> Result<(), YamlError> {
    match lines.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(line);
            Ok(())
        }
        Entry::Occupied(entry) => Err(YamlError::RepeatedKey {
            first: *entry.get(),
            again: line,
            key: entry.remove_entry().0,
        }),
    }
}

/// Refuse a document in which one mapping gives a key more than once.
///
/// Two keys are the same when [`mapping_key`] gives one text for both. A sequence
/// or mapping that is a key is left to the conversion, which refuses it.
pub(crate) fn refuse_repeated(yaml: &str) -> Result<(), YamlError> {
    let mut open: Vec<Open> = Vec::new();
    // The key text of each anchored scalar, by anchor.
    let mut anchored: HashMap<usize, String> = HashMap::new();
    for event in Parser::new_from_str(yaml) {
        let (event, span) = event?;
        match event {
            Event::Scalar(text, style, anchor, tag) => {
                let keys = takes_key(&mut open);
                if keys.is_none() && anchor == 0 {
                    continue;
                }
                let node = Yaml::value_from_cow_and_metadata(text, style, tag.as_ref());
                let key = mapping_key(&node);
                if anchor > 0
                    && let Ok(key) = &key
                {
                    anchored.insert(anchor, key.clone());
                }
                if let Some(lines) = keys {
                    keep(lines, key?, span.start.line())?;
                }
            }
            Event::Alias(anchor) => {
                if let Some(lines) = takes_key(&mut open) {
                    let key = anchored.get(&anchor).ok_or_else(|| {
                        YamlError::Unrepresentable(
                            "an alias of something other than a scalar used as a mapping key"
                                .to_owned(),
                        )
                    })?;
                    keep(lines, key.clone(), span.start.line())?;
                }
            }
            Event::SequenceStart(..) => {
                takes_key(&mut open);
                open.push(Open::Sequence);
            }
            Event::MappingStart(..) => {
                takes_key(&mut open);
                open.push(Open::Mapping {
                    lines: HashMap::new(),
                    key_next: true,
                });
            }
            Event::SequenceEnd | Event::MappingEnd => {
                open.pop();
            }
            _ => (),
        }
    }
    Ok(())
}
