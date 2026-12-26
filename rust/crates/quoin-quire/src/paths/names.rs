// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What an authored text can name in the loaded records (FR-268).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{Address, Record, outside};

/// The loaded records, by the names that a reference can use.
pub(super) struct Names<'a> {
    records: &'a BTreeMap<Address, Option<Record>>,
    /// The ids of all members in the encoding of an address, in lower case.
    ids: BTreeSet<String>,
    /// The titles in lower case.
    titles: BTreeSet<String>,
}

impl<'a> Names<'a> {
    pub(super) fn read(records: &'a BTreeMap<Address, Option<Record>>) -> Self {
        Self {
            records,
            ids: records.keys().filter_map(id).collect(),
            titles: records
                .values()
                .flatten()
                .filter_map(|record| record.fields.get("title")?.as_str())
                .map(folded)
                .filter(|title| !title.is_empty())
                .collect(),
        }
    }

    /// The type of the record that `target` names, authored in `repo`.
    pub(super) fn kind(&self, repo: &str, target: &str) -> Option<&'a str> {
        self.records.get(&address(repo, target)?)?.as_ref()?.kind()
    }

    /// Whether a value can hold a reference to a record: at any depth an `ix://`
    /// reference, the id or title of a loaded record in any case, or a key or text
    /// for which `is_relation` holds.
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

    /// Whether the text is an id or a title, or has an id or an `ix://` reference
    /// in it.
    fn mentions(&self, text: &str) -> bool {
        let is_id = |word: &str| {
            Address::new("any/member", word)
                .and_then(|address| id(&address))
                .is_some_and(|id| self.ids.contains(&id))
        };
        text.contains("ix://")
            || is_id(text.trim())
            || self.titles.contains(&folded(text))
            || text
                .split(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'))
                .any(|word| is_id(word) || is_id(word.trim_matches('.')))
    }
}

/// The address that `target` names, authored in `repo`.
pub(super) fn address(repo: &str, target: &str) -> Option<Address> {
    match outside::repo(target) {
        Some(named) => Address::new(&named, target.rsplit('/').next()?),
        None => Address::new(repo, target),
    }
}

fn id(address: &Address) -> Option<String> {
    let (_, id) = address.as_str().rsplit_once('/')?;
    Some(folded(id))
}

fn folded(text: &str) -> String {
    text.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "fixture values")]

    use std::collections::BTreeMap;

    use ix_trace_rs::trace;
    use serde_json::{Value, json};

    use super::Names;
    use crate::paths::{Address, Record};

    #[trace("FR-268-AC-17")]
    #[test]
    fn a_value_can_refer_to_a_record_at_any_depth() {
        let vendor = Address::new("example/identity", "VENDOR").expect("address");
        let owner = Address::new("example/identity", "P-1").expect("address");
        let fields = json!({ "title": "Mere Turbine Works diagnostician" });
        let owner_record = Record {
            path: "spec/P-1.md".into(),
            revision: "1".to_owned(),
            fields: fields.as_object().expect("fields").clone(),
        };
        let records = BTreeMap::from([(vendor, None), (owner, Some(owner_record))]);
        let names = Names::read(&records);
        let refers = |value: &Value| names.can_refer(value, &|key| key == "target");
        for value in [
            json!("VENDOR"),
            json!(["vendor"]),
            json!("p-1"),
            json!(["Mere turbine works diagnostician"]),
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
            json!("Mere Turbine Works"),
            json!("VENDORS"),
            json!({ "ticket": ["CHG-1", 7, null, true] }),
        ] {
            assert!(!refers(&value), "{value}");
        }
    }
}
