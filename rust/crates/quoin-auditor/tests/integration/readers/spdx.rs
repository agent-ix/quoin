// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! SPDX 2.3 and SPDX 3: every package with an identity is in the inventory, under
//! its first purl, and the others are counted (FR-041-AC-2, AC-10).

use quoin_evidence::adapters::{DeclaredLicence, read_inventory};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

/// Symbol, further purls, licence texts and supplier.
type Package = (String, Vec<String>, Vec<String>, Option<String>);

/// The packages with an identity, the number of those without one, and whether
/// the list says that it is not complete.
type Read = (Vec<Package>, usize, bool);

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let is_spdx3 = choices.one_in(3);
    checked.has(if is_spdx3 { "SPDX 3" } else { "SPDX 2.3" });
    let mut want = Read::default();
    let mut packages = Vec::new();
    for number in 0..choices.below(5) {
        let mut purls = Vec::new();
        for version in 0..choices.below(if is_spdx3 { 2 } else { 3 }) {
            purls.push(format!("pkg:cargo/part-{number}@{version}"));
        }
        let name = (!choices.one_in(5)).then(|| format!("part-{number}"));
        let version = choices.one_in(2).then_some("1.0.0");
        let mut package = json!({});
        let (mut licences, mut supplier) = (Vec::new(), None);
        if let Some(name) = &name {
            package["name"] = json!(name);
        }
        if is_spdx3 {
            package["type"] = json!("software_Package");
            package["spdxId"] = json!(format!("urn:part-{number}"));
            if let Some(version) = version {
                package["software_packageVersion"] = json!(version);
            }
            if let Some(purl) = purls.first() {
                package["software_packageUrl"] = json!(purl);
            }
        } else {
            if let Some(version) = version {
                package["versionInfo"] = json!(version);
            }
            let references = purls
                .iter()
                .map(|purl| json!({ "referenceType": "purl", "referenceLocator": purl }));
            package["externalRefs"] = json!(references.collect::<Vec<_>>());
            let licence = choices.pick(&["", "MIT", "MIT OR ISC", "NOASSERTION", "NONE"]);
            if !licence.is_empty() {
                package["licenseDeclared"] = json!(licence);
            }
            if licence.starts_with("MIT") {
                licences.push(licence.to_owned());
            }
            let (written, read) = choices.pick(&[
                ("NOASSERTION", None),
                ("Organization: House", Some("House")),
                ("Person: Ann (ann@e.example)", Some("Ann")),
                ("House", Some("House")),
            ]);
            package["supplier"] = json!(written);
            supplier = read.map(str::to_owned);
        }
        packages.push(package);
        let symbol = purls
            .first()
            .cloned()
            .or_else(|| name.map(|name| version.map_or(name.clone(), |it| format!("{name}@{it}"))));
        match symbol {
            Some(symbol) => {
                if purls.len() > 1 {
                    checked.has("further purl");
                }
                let others = purls.into_iter().skip(1).collect();
                want.0.push((symbol, others, licences, supplier));
            }
            None => {
                checked.has("package without an identity");
                want.1 += 1;
            }
        }
    }
    let mut document = if is_spdx3 {
        json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": packages,
        })
    } else {
        json!({ "spdxVersion": "SPDX-2.3", "packages": packages })
    };
    if !is_spdx3 && choices.one_in(4) {
        checked.has("names another document");
        document["externalDocumentRefs"] = json!([{ "externalDocumentId": "DocumentRef-1" }]);
        want.2 = true;
    }
    let mut must_refuse = false;
    if choices.one_in(6) {
        checked.has("not a list");
        document[if is_spdx3 { "@graph" } else { "packages" }] = json!({});
        must_refuse = true;
    }
    let mut text = document.to_string();
    if choices.one_in(8) {
        text.truncate(choices.place(text.len()));
        must_refuse = true;
    }
    let read = read_inventory(&text).map_err(|error| error.to_string());
    let read = read.map(|inventory| {
        let packages = inventory.components.into_iter().map(|component| {
            let licences = component.licences.iter();
            let texts = licences
                .filter_map(DeclaredLicence::text)
                .map(str::to_owned);
            let texts = texts.collect();
            (
                component.symbol,
                component.other_purls,
                texts,
                component.supplier,
            )
        });
        (
            packages.collect(),
            inventory.unidentified.len(),
            !inventory.incomplete.is_empty(),
        )
    });
    checked.compare(&text, &read, (!must_refuse).then_some(&want));
    checked
}
