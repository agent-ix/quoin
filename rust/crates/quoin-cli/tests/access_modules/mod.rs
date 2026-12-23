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

/// Give the record types the closed contracts that the published modules have,
/// and the permission an open frontmatter schema, which most published types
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
            let kind = object["name"].as_str().expect("type name").to_owned();
            // The published control type lists its one relation.
            if kind == "control" {
                object["allowed_links"] = json!({ "protects": ["*"] });
            }
            let Some((members, rules)) = contract(&kind) else {
                continue;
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
                "allOf": rules,
                "unevaluatedProperties": false,
            });
            object["body_extraction"] = json!({ "yield_pattern": { "match": locators } });
            if matches!(kind.as_str(), "permission" | "role") {
                object["allowed_links"] = json!({ "references": ["role"] });
            }
            if kind == "permission" {
                object["frontmatter_schema_ref"] = json!("permission.json");
                fs::write(root.join("permission.json"), open_permission().to_string())
                    .expect("open frontmatter schema");
            }
        }
        if !manifest["edge_types"]["grants"].is_null() {
            for relation in ["references", "satisfies"] {
                manifest["edge_types"][relation] =
                    json!({ "description": relation, "category": "traceability" });
            }
        }
        fs::write(path, manifest.to_string()).expect("closed fixture manifest");
    }
}

/// The frontmatter keys of a published type, and what its data schema asks for.
fn contract(kind: &str) -> Option<(&'static [&'static str], Value)> {
    Some(match kind {
        "grant" => (
            &[
                "tenant",
                "decision",
                "condition",
                "validity_interval",
                "revoked_at",
            ],
            json!([
                in_body_or(&["links", "tenant", "decision", "validity_interval"]),
                links(&json!([
                    one("granted_to"),
                    one("confers_permission"),
                    some("applies_to_scope")
                ])),
            ]),
        ),
        "asset" => (&["tenant", "asset_type"], json!([{}])),
        "access_group" => (
            &["tenant"],
            json!([
                { "required": ["links", "tenant"] },
                links(&json!([one("owned_by_principal")])),
            ]),
        ),
        "role_assignment" => (
            &["validity_interval"],
            json!([
                { "required": ["validity_interval"] },
                in_body_or(&["links"]),
                links(&json!([one("assigned_principal"), one("assigned_role"), some("applies_to_scope")])),
            ]),
        ),
        "delegation" => (
            &[
                "tenant",
                "administrative_action",
                "validity_interval",
                "revoked_at",
            ],
            json!([
                in_body_or(&[
                    "links",
                    "administrative_action",
                    "tenant",
                    "validity_interval"
                ]),
                links(&json!([
                    one("delegated_from"),
                    one("delegated_to"),
                    some("applies_to_scope")
                ])),
            ]),
        ),
        "permission" => (&["tenant", "verb", "resource"], json!([{}])),
        "principal" => (&["principal_kind", "affiliation"], json!([{}])),
        "data_field" => (&["field_path"], json!([{ "required": ["field_path"] }])),
        "field_mapping" => (&["kind", "operation"], json!([{ "required": ["kind"] }])),
        "data_sink" => (
            &[
                "kind",
                "processor",
                "processor_agreement",
                "region",
                "purpose",
                "audience_roles",
            ],
            json!([{ "required": ["kind", "processor_agreement"] }]),
        ),
        "class_reclassification" => (
            &["status", "owner", "rationale", "evidence"],
            json!([{ "required": ["status"] }]),
        ),
        "role" | "connection" | "part" => (&[], json!([{}])),
        _ => return None,
    })
}

/// The relations stand in a body table, or the frontmatter has these members.
fn in_body_or(members: &[&str]) -> Value {
    json!({ "oneOf": [{ "required": ["relations"] }, { "required": members }] })
}

fn links(rules: &Value) -> Value {
    json!({ "properties": { "links": { "allOf": rules } } })
}

fn one(verb: &str) -> Value {
    json!({ "contains": related(verb), "maxContains": 1 })
}

fn some(verb: &str) -> Value {
    json!({ "contains": related(verb) })
}

fn related(verb: &str) -> Value {
    json!({ "properties": { "type": { "const": verb } } })
}

fn open_permission() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": { "tenant": {}, "verb": {}, "resource": {}, "relationships": {} },
        "required": ["verb"],
        "unevaluatedProperties": {},
        "anyOf": [
            { "required": ["resource"] },
            {
                "required": ["relationships"],
                "properties": { "relationships": { "contains": {
                    "required": ["type"],
                    "properties": { "type": { "const": "acts_on" } },
                }}},
            },
        ],
    })
}

/// Stage the module of a project that gives grants a key of its own.
pub(super) fn own_key(scratch: &Path, key: &str) -> PathBuf {
    let root = scratch.join("own-keys");
    let manifest = json!({
        "name": "own-keys",
        "version": "1.0.0",
        "traceability": {
            "carried_fields": [{ "name": key, "key": key, "from": ["grant"] }],
        },
    });
    fs::create_dir_all(&root).expect("project module root");
    fs::write(root.join("manifest.yaml"), manifest.to_string()).expect("project manifest");
    root
}

/// Stage the module of a project that defines a record type and a relation.
pub(super) fn own_type(scratch: &Path, kind: &str, relation: &str) -> PathBuf {
    let mut manifest = manifest("example/own-types", &[], &[kind], &Map::new());
    manifest["edge_types"][relation] = json!({ "description": relation, "category": "structural" });
    let root = scratch.join("own-types");
    fs::create_dir_all(&root).expect("project module root");
    fs::write(root.join("manifest.yaml"), manifest.to_string()).expect("project manifest");
    root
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
