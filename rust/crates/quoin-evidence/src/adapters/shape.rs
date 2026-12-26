// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Reads the members of a report with a check of their type (FR-033, FR-034).
//!
//! A reader that asks for "a list, if there is one" takes a text in its place
//! for an empty list, and a report that it cannot read becomes a clean scan.
//! Here a member is stated, absent or refused: an absent member and `null` are
//! `None`, and a member of another type is refused with its name and value.

use ix_trace_rs::implements;
use serde_json::Value;

use crate::error::EvidenceError;

/// How many characters of an unreadable value a refusal shows.
const SHOWN_CHARACTERS: usize = 120;

/// The start of `value` as the report writes it.
fn shown(value: &Value) -> String {
    let value = value.to_string();
    let mut shown: String = value.chars().take(SHOWN_CHARACTERS).collect();
    if shown.len() < value.len() {
        shown.push('\u{2026}');
    }
    shown
}

/// The first member name that an object of `raw` has twice, at any depth.
/// Text that is not JSON has none: the reader's own parse refuses it.
fn repeated_member(raw: &str) -> Result<Option<String>, serde_json::Error> {
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::fmt;

    use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

    struct Scan<'a>(&'a RefCell<Option<String>>, usize);

    impl<'de> DeserializeSeed<'de> for Scan<'_> {
        type Value = ();

        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            deserializer.deserialize_any(self)
        }
    }

    impl<'de> Visitor<'de> for Scan<'_> {
        type Value = ();

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON value")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            if self.1 >= quoin_store::json::MAX_NESTING_DEPTH {
                return Err(A::Error::custom("JSON nesting exceeds the adapter limit"));
            }
            let mut seen = HashSet::new();
            while let Some(name) = map.next_key::<String>()? {
                if seen.contains(&name) {
                    *self.0.borrow_mut() = Some(name);
                    return Err(A::Error::custom("repeated member"));
                }
                map.next_value_seed(Scan(self.0, self.1 + 1))?;
                seen.insert(name);
            }
            Ok(())
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            if self.1 >= quoin_store::json::MAX_NESTING_DEPTH {
                return Err(A::Error::custom("JSON nesting exceeds the adapter limit"));
            }
            while seq.next_element_seed(Scan(self.0, self.1 + 1))?.is_some() {}
            Ok(())
        }

        fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
            Ok(())
        }

        fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
            Ok(())
        }

        fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
            Ok(())
        }

        fn visit_i128<E: Error>(self, _: i128) -> Result<(), E> {
            Ok(())
        }

        fn visit_u128<E: Error>(self, _: u128) -> Result<(), E> {
            Ok(())
        }

        fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
            Ok(())
        }

        fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
            Ok(())
        }

        fn visit_unit<E: Error>(self) -> Result<(), E> {
            Ok(())
        }
    }

    let found = RefCell::new(None);
    let mut deserializer = serde_json::Deserializer::from_str(raw);
    deserializer.disable_recursion_limit();
    let scanned = Scan(&found, 0).deserialize(&mut deserializer);
    if let Some(name) = found.into_inner() {
        return Ok(Some(name));
    }
    scanned?;
    deserializer.end()?;
    Ok(None)
}

/// Refuses `raw` with `refuse` when an object of it has a member name twice.
/// A reader that keeps the last of two members can turn a failure into a pass.
///
/// # Errors
///
/// The refusal, which names the repeated member.
#[implements("FR-033-AC-45")]
pub(super) fn no_repeated_member(
    raw: &str,
    refuse: impl FnOnce(String) -> EvidenceError,
) -> Result<(), EvidenceError> {
    match repeated_member(raw) {
        Ok(Some(name)) => Err(refuse(format!(
            "member `{name}` is repeated in one object, so the report has no one reading"
        ))),
        Ok(None) => Ok(()),
        Err(error) => Err(refuse(format!(
            "JSON member scan could not complete: {error}"
        ))),
    }
}

/// The reader of one adapter, at one place of its report.
#[derive(Debug, Clone, Copy)]
pub(super) struct Members<'p> {
    adapter: &'static str,
    place: &'p str,
}

impl Members<'_> {
    /// The reader of `adapter` at the top of a report.
    pub(super) const fn of(adapter: &'static str) -> Self {
        Self { adapter, place: "" }
    }

    /// The same reader at `place`, such as `run 1, result 2`, which a refusal
    /// names.
    pub(super) const fn at(self, place: &str) -> Members<'_> {
        Members {
            adapter: self.adapter,
            place,
        }
    }

    /// A refusal at this place.
    pub(super) fn refuse(self, message: &str) -> EvidenceError {
        let message = if self.place.is_empty() {
            message.to_owned()
        } else {
            format!("{}: {message}", self.place)
        };
        EvidenceError::adapter(self.adapter, message)
    }

    /// The refusal of `value`, which is not `kind`. `path` names the value.
    #[implements("FR-034-AC-39")]
    pub(super) fn wrong(self, path: &str, kind: &str, value: &Value) -> EvidenceError {
        self.refuse(&format!("`{path}` is not {kind}: {}", shown(value)))
    }

    /// The member that `path` ends with, where `object` states it. The rest of
    /// the path only names the place in a refusal.
    pub(super) fn stated<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        let (parent, name) = path.rsplit_once('.').unwrap_or(("", path));
        let members = object.as_object().ok_or_else(|| {
            if parent.is_empty() {
                self.refuse(&format!("not an object: {}", shown(object)))
            } else {
                self.wrong(parent, "an object", object)
            }
        })?;
        Ok(members.get(name).filter(|value| !value.is_null()))
    }

    fn read<'a, T>(
        self,
        object: &'a Value,
        path: &str,
        kind: &str,
        typed: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>, EvidenceError> {
        self.stated(object, path)?
            .map(|value| typed(value).ok_or_else(|| self.wrong(path, kind, value)))
            .transpose()
    }

    /// An object.
    pub(super) fn object<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a Value>, EvidenceError> {
        self.read(object, path, "an object", |value| {
            value.is_object().then_some(value)
        })
    }

    /// A list of any values.
    pub(super) fn list<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a [Value]>, EvidenceError> {
        self.read(object, path, "a list", |value| {
            value.as_array().map(Vec::as_slice)
        })
    }

    /// A list of objects.
    pub(super) fn objects<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a [Value]>, EvidenceError> {
        self.stated(object, path)?
            .map(|value| self.each_object(value, path))
            .transpose()
    }

    /// `value` as a list of objects.
    pub(super) fn each_object<'a>(
        self,
        value: &'a Value,
        path: &str,
    ) -> Result<&'a [Value], EvidenceError> {
        let entries = value
            .as_array()
            .ok_or_else(|| self.wrong(path, "a list", value))?;
        for (index, entry) in entries.iter().enumerate() {
            if !entry.is_object() {
                return Err(self.wrong(&format!("{path}[{index}]"), "an object", entry));
            }
        }
        Ok(entries)
    }

    /// A list of texts.
    pub(super) fn texts<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Vec<&'a str>, EvidenceError> {
        self.list(object, path)?
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                entry
                    .as_str()
                    .ok_or_else(|| self.wrong(&format!("{path}[{index}]"), "a text", entry))
            })
            .collect()
    }

    /// A text, which can be empty.
    pub(super) fn text<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        self.read(object, path, "a text", Value::as_str)
    }

    /// A text that names something. An empty text names nothing.
    pub(super) fn name<'a>(
        self,
        object: &'a Value,
        path: &str,
    ) -> Result<Option<&'a str>, EvidenceError> {
        Ok(self.text(object, path)?.filter(|text| !text.is_empty()))
    }

    /// A whole number that is not negative.
    pub(super) fn count(self, object: &Value, path: &str) -> Result<Option<u64>, EvidenceError> {
        self.read(object, path, "a count", Value::as_u64)
    }

    /// A whole number.
    pub(super) fn integer(self, object: &Value, path: &str) -> Result<Option<i64>, EvidenceError> {
        self.read(object, path, "a whole number", Value::as_i64)
    }

    /// `true` or `false`.
    pub(super) fn flag(self, object: &Value, path: &str) -> Result<Option<bool>, EvidenceError> {
        self.read(object, path, "true or false", Value::as_bool)
    }
}
