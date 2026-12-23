// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Minimal path declarations for tests of the regulated-assurance policy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

const GOVERNANCE: &str = "agent-ix/spec-objects-governance";
const SECURITY: &str = "agent-ix/spec-objects-security";

/// The vocabulary and direction of one fixture path family.
#[derive(Clone, Copy)]
pub(super) struct Family {
    pub(super) package: &'static str,
    pub(super) name: &'static str,
    pub(super) verb: &'static str,
    pub(super) from: &'static [&'static str],
    pub(super) to: &'static [&'static str],
}

macro_rules! family {
    ($package:expr, $name:literal, $verb:literal, $from:expr, $to:expr) => {
        Family {
            package: $package,
            name: $name,
            verb: $verb,
            from: $from,
            to: $to,
        }
    };
}

const SUBJECTS: &[&str] = &["principal", "access_group"];
const GROUP: &[&str] = &["access_group"];
const PRINCIPAL: &[&str] = &["principal"];
const GRANT: &[&str] = &["grant"];
const ASSIGNMENT: &[&str] = &["role_assignment"];
const DELEGATION: &[&str] = &["delegation"];
const PERMISSION: &[&str] = &["permission"];

const ACCESS: &[Family] = &[
    family!(GOVERNANCE, "has_member", "has_member", GROUP, SUBJECTS),
    family!(
        GOVERNANCE,
        "owned_by_principal",
        "owned_by_principal",
        GROUP,
        PRINCIPAL
    ),
    family!(GOVERNANCE, "granted_to", "granted_to", GRANT, SUBJECTS),
    family!(
        GOVERNANCE,
        "confers_permission",
        "confers_permission",
        GRANT,
        PERMISSION
    ),
    family!(
        GOVERNANCE,
        "approval_participant",
        "approval_participant",
        GRANT,
        PRINCIPAL
    ),
    family!(
        GOVERNANCE,
        "assigned_principal",
        "assigned_principal",
        ASSIGNMENT,
        SUBJECTS
    ),
    family!(
        GOVERNANCE,
        "assigned_role",
        "assigned_role",
        ASSIGNMENT,
        &["RoleSpec", "role"]
    ),
    family!(
        GOVERNANCE,
        "access_scope",
        "applies_to_scope",
        &["role_assignment", "grant"],
        &["organizational_unit", "team", "asset"]
    ),
    family!(
        GOVERNANCE,
        "delegation_scope",
        "applies_to_scope",
        DELEGATION,
        &["organizational_unit", "team"]
    ),
    family!(
        GOVERNANCE,
        "delegated_from",
        "delegated_from",
        DELEGATION,
        ASSIGNMENT
    ),
    family!(
        GOVERNANCE,
        "delegated_to",
        "delegated_to",
        DELEGATION,
        PRINCIPAL
    ),
    family!(
        GOVERNANCE,
        "administers_grant",
        "administers_grant",
        DELEGATION,
        GRANT
    ),
    family!(
        GOVERNANCE,
        "administers_membership",
        "administers_membership",
        DELEGATION,
        GROUP
    ),
    family!(
        GOVERNANCE,
        "administers_policy",
        "administers_policy",
        DELEGATION,
        &["governance_policy"]
    ),
    family!(
        SECURITY,
        "grants_permission",
        "grants",
        &["role"],
        PERMISSION
    ),
    family!(SECURITY, "acts_on", "acts_on", PERMISSION, &["asset"]),
];

const PUBLISHED: &[&str] = &[
    "spec_artifacts_iso",
    "spec_artifacts_process",
    "spec_objects_architecture",
    "spec_objects_business",
    "spec_objects_governance",
    "spec_objects_safety",
    "spec_objects_security",
];

/// Use the published roots if requested, otherwise stage local fixture modules.
pub(super) fn roots(scratch: &Path, extra: &[Family]) -> Vec<PathBuf> {
    if let Some(root) = std::env::var_os("QUOIN_ACCESS_TEST_MODULE_ROOT") {
        let root = PathBuf::from(root);
        return PUBLISHED.iter().map(|name| root.join(name)).collect();
    }
    staged(scratch, extra)
}

/// Stage local fixture modules.
pub(super) fn staged(scratch: &Path, extra: &[Family]) -> Vec<PathBuf> {
    let families: Vec<_> = ACCESS.iter().chain(extra).collect();
    let mut kinds = BTreeMap::new();
    let mut packages = BTreeMap::<_, Vec<_>>::new();
    for family in &families {
        packages.entry(family.package).or_default().push(*family);
        for kind in family.from {
            kinds.entry(*kind).or_insert(family.package);
        }
    }
    for family in &families {
        for kind in family.to {
            kinds.entry(*kind).or_insert(family.package);
        }
    }
    let policy: Map<_, _> = families
        .iter()
        .map(|family| {
            (
                qualified(family),
                json!({ "directions": ["forward", "reverse"], "minimum_confidence": "declared" }),
            )
        })
        .collect();
    packages
        .into_iter()
        .map(|(package, own)| {
            let objects: Vec<_> = kinds
                .iter()
                .filter_map(|(kind, owner)| (*owner == package).then_some(*kind))
                .collect();
            let manifest = manifest(package, &own, &objects, &policy);
            let root = scratch.join(package.rsplit('/').next().expect("module name"));
            fs::create_dir_all(&root).expect("fixture module root");
            fs::write(root.join("manifest.yaml"), manifest.to_string())
                .expect("fixture path manifest");
            root
        })
        .collect()
}

/// Give the grant and the group the closed contracts that the published modules
/// have. The published modules themselves are left alone.
pub(super) fn strict(roots: &[PathBuf]) {
    if std::env::var_os("QUOIN_ACCESS_TEST_MODULE_ROOT").is_some() {
        return;
    }
    for root in roots {
        let path = root.join("manifest.yaml");
        let text = fs::read_to_string(&path).expect("fixture manifest");
        let mut manifest: Value = serde_json::from_str(&text).expect("fixture manifest JSON");
        for object in manifest["object_types"]
            .as_array_mut()
            .expect("object types")
        {
            let (members, rule) = match object["name"].as_str() {
                Some("grant") => (
                    &[
                        "tenant",
                        "decision",
                        "condition",
                        "validity_interval",
                        "revoked_at",
                    ][..],
                    json!([
                        { "oneOf": [
                            { "required": ["relations"] },
                            { "required": ["links", "tenant", "decision", "validity_interval"] },
                        ]},
                        { "properties": { "links": { "allOf": [
                            { "contains": related("granted_to"), "maxContains": 1 },
                            { "contains": related("confers_permission"), "maxContains": 1 },
                            { "contains": related("applies_to_scope") },
                        ]}}},
                    ]),
                ),
                Some("access_group") => (
                    &["tenant"][..],
                    json!([
                        { "required": ["links", "tenant"] },
                        { "properties": { "links": {
                            "contains": related("owned_by_principal"),
                        }}},
                    ]),
                ),
                _ => continue,
            };
            let mut properties = json!({ "links": { "type": "array" }, "relations": {} });
            let mut locators = json!({ "links": field("relationships") });
            for member in members {
                properties[*member] = json!({});
                locators[*member] = field(member);
            }
            object["data_schema"] = json!({
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "type": "object",
                "properties": properties,
                "allOf": rule,
                "unevaluatedProperties": false,
            });
            object["body_extraction"] = json!({ "yield_pattern": { "match": locators } });
        }
        fs::write(path, manifest.to_string()).expect("closed fixture manifest");
    }
}

fn related(verb: &str) -> Value {
    json!({ "properties": { "type": { "const": verb } } })
}

fn field(key: &str) -> Value {
    json!({ "from": "frontmatter_field", "path": [key], "required": false })
}

fn qualified(family: &Family) -> String {
    format!("{}:{}", family.package, family.name)
}

fn manifest(
    package: &str,
    families: &[&Family],
    objects: &[&str],
    policy: &Map<String, Value>,
) -> Value {
    let path_families: Map<_, _> = families
        .iter()
        .map(|family| {
            (
                qualified(family),
                json!({
                    "verb": family.verb, "from_types": family.from, "to_types": family.to,
                    "declarations": ["frontmatter"], "edge_fields": {},
                }),
            )
        })
        .collect();
    let edge_types: Map<_, _> = families
        .iter()
        .map(|family| {
            (
                family.verb.to_owned(),
                json!({"description": family.verb, "category": "structural"}),
            )
        })
        .collect();
    let object_types: Vec<_> = objects
        .iter()
        .map(|kind| json!({"name": kind, "data_schema": {"type": "object"}}))
        .collect();
    let path_policies = if package == GOVERNANCE {
        vec![json!({"id": "regulated-assurance", "version": "1", "families": policy})]
    } else {
        Vec::new()
    };
    json!({
        "name": package.rsplit('/').next().expect("module name"),
        "version": "1.0.0",
        "manifest_version": "1.0.0",
        "semantic": {
            "package": package, "contract_version": "1.0.0", "exports": objects,
            "targets": ["json-schema", "markdown"], "mappings": ["relationships"],
        },
        "object_types": object_types, "edge_types": edge_types,
        "traceability": { "path_families": path_families, "path_policies": path_policies },
    })
}
