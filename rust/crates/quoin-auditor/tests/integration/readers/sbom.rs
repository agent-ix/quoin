// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! `CycloneDX`: every component with an identity is in the inventory
//! (FR-041-AC-1, AC-5, AC-10, AC-12).

use quoin_evidence::adapters::{DeclaredLicence, read_inventory};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

/// Symbol, and the licence texts that a policy sees. `None` is an unreadable one.
type Component = (String, Vec<Option<String>>);

/// The components with an identity, and the number of those without one.
type Read = (Vec<Component>, usize);

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut want = Read::default();
    let components = list(&mut choices, &mut checked, &mut want, 0);
    let text = json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "components": components,
    })
    .to_string();
    if want == Read::default() {
        checked.has("empty inventory");
    }
    let read = read_inventory(&text).map_err(|error| error.to_string());
    let read = read.map(|inventory| {
        // The list claims that nothing is missing.
        assert_eq!(inventory.incomplete.len(), 0);
        let components = inventory.components.into_iter().map(|component| {
            let licences = component.licences.iter();
            let texts = licences.map(|it| DeclaredLicence::text(it).map(str::to_owned));
            (component.symbol, texts.collect())
        });
        (components.collect(), inventory.unidentified.len())
    });
    checked.compare(&text, &read, Some(&want));
    checked
}

fn list(
    choices: &mut Choices<'_>,
    checked: &mut Checked,
    want: &mut Read,
    depth: usize,
) -> Vec<Value> {
    let mut components = Vec::new();
    for _ in 0..choices.below(4) {
        let number = want.0.len() + want.1;
        let name = format!("part-{number}");
        let mut component = json!({ "type": "library" });
        let symbol = match choices.below(6) {
            0 | 1 => {
                let purl = format!("pkg:cargo/{name}@1.0.0");
                component["name"] = json!(name);
                component["purl"] = json!(purl);
                Some(purl)
            }
            2 | 3 => {
                component["name"] = json!(name);
                component["version"] = json!("1.0.0");
                Some(format!("{name}@1.0.0"))
            }
            4 => {
                component["name"] = json!(name);
                Some(name)
            }
            // Neither a purl nor a name: no name, or an empty one.
            _ => {
                checked.has("component without an identity");
                if choices.one_in(2) {
                    component["name"] = json!("");
                }
                component["version"] = json!("1.0.0");
                None
            }
        };
        let mut licences = Vec::new();
        let mut texts = Vec::new();
        for _ in 0..choices.below(3) {
            let (licence, text) = match choices.below(4) {
                0 => (json!({ "license": { "id": "MIT" } }), Some("MIT")),
                1 => (json!({ "license": { "name": "House" } }), Some("House")),
                2 => (json!({ "expression": "MIT OR ISC" }), Some("MIT OR ISC")),
                _ => {
                    checked.has("unreadable licence");
                    (json!({ "license": { "url": "https://e.example" } }), None)
                }
            };
            licences.push(licence);
            texts.push(text.map(str::to_owned));
        }
        component["licenses"] = json!(licences);
        match symbol {
            Some(symbol) => want.0.push((symbol, texts)),
            None => want.1 += 1,
        }
        if depth < 4 && choices.one_in(4) {
            let inner = list(choices, checked, want, depth + 1);
            if !inner.is_empty() {
                checked.has("nested component");
                component["components"] = json!(inner);
            }
        }
        components.push(component);
    }
    components
}
