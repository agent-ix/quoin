// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What an authored text can name in the loaded records (FR-268).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{Address, Record, outside};

/// The loaded records, by the names that a reference can use.
pub(super) struct Names<'a> {
    records: &'a BTreeMap<Address, Option<Record>>,
    /// The ids of all members in the encoding of an address.
    ids: BTreeSet<&'a str>,
}

impl<'a> Names<'a> {
    pub(super) fn read(records: &'a BTreeMap<Address, Option<Record>>) -> Self {
        Self {
            records,
            ids: records.keys().filter_map(id).collect(),
        }
    }

    /// The type of the record that `target` names, authored in `repo`.
    pub(super) fn kind(&self, repo: &str, target: &str) -> Option<&'a str> {
        let address = match outside::repo(target) {
            Some(named) => Address::new(&named, target.rsplit('/').next()?),
            None => Address::new(repo, target),
        }?;
        self.records.get(&address)?.as_ref()?.kind()
    }

    /// Whether a value can hold a reference to a record: at any depth an `ix://`
    /// reference, the id of a loaded record, or a key or text for which
    /// `is_relation` holds.
    pub(super) fn can_refer(&self, value: &Value, is_relation: &dyn Fn(&str) -> bool) -> bool {
        match value {
            Value::String(text) => is_relation(text.trim()) || self.mentions(text),
            Value::Number(number) => self.mentions(&number.to_string()),
            Value::Array(items) => items.iter().any(|item| self.can_refer(item, is_relation)),
            Value::Object(members) => members.iter().any(|(key, value)| {
                is_relation(key) || self.mentions(key) || self.can_refer(value, is_relation)
            }),
            Value::Null | Value::Bool(_) => false,
        }
    }

    /// Whether the text is an id, or has an id or an `ix://` reference in it.
    fn mentions(&self, text: &str) -> bool {
        let is_id = |word: &str| {
            Address::new("any/member", word)
                .is_some_and(|address| id(&address).is_some_and(|id| self.ids.contains(id)))
        };
        text.contains("ix://")
            || is_id(text.trim())
            || text
                .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'))
                .any(|word| is_id(word) || is_id(word.trim_matches('.')))
    }
}

fn id(address: &Address) -> Option<&str> {
    address.as_str().rsplit_once('/').map(|(_, id)| id)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "fixture values")]

    use std::collections::BTreeMap;

    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::Names;
    use crate::paths::Address;

    #[trace("FR-268-AC-17")]
    #[test]
    fn a_value_can_refer_to_a_record_at_any_depth() {
        let vendor = Address::new("example/identity", "VENDOR").expect("address");
        let records = BTreeMap::from([(vendor, None)]);
        let names = Names::read(&records);
        let refers = |value: &Value| names.can_refer(&value, &|key| key == "target");
        for value in [
            json!("VENDOR"),
            json!(["OTHER", "VENDOR"]),
            json!("members: VENDOR, OTHER"),
            json!("ix://example/elsewhere/OTHER"),
            json!({ "people": [{ "name": "VENDOR." }] }),
            json!({ "VENDOR": true }),
            json!([{ "target": null }]),
            json!([{ "kind": "target" }]),
        ] {
            assert!(refers(&value), "{value}");
        }
        for value in [
            json!("none"),
            json!("approved_ticket"),
            json!("VENDORS"),
            json!({ "ticket": ["CHG-1", 7, null, true] }),
        ] {
            assert!(!refers(&value), "{value}");
        }
    }
}
