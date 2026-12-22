// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The workspace's crates form a dependency DAG.
//!
//! Cargo refuses to resolve a cycle among normal or build dependencies, so a
//! successful `cargo metadata` is already the proof; this test additionally
//! walks the resolved graph itself, so a cycle is reported with its members
//! instead of as a resolver message.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

#[derive(Debug)]
struct UniqueRoles(BTreeMap<String, String>);

impl<'de> Deserialize<'de> for UniqueRoles {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RolesVisitor;

        impl<'de> Visitor<'de> for RolesVisitor {
            type Value = UniqueRoles;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a role map with unique crate names")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut roles = BTreeMap::new();
                while let Some((name, role)) = map.next_entry::<String, String>()? {
                    if roles.insert(name.clone(), role).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate role assignment for {name}"
                        )));
                    }
                }
                Ok(UniqueRoles(roles))
            }
        }

        deserializer.deserialize_map(RolesVisitor)
    }
}

fn cargo_metadata() -> Value {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--locked",
            "--all-features",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("metadata is JSON")
}

fn dependency_edges(
    metadata: &Value,
    workspace_only: bool,
    include_dev: bool,
) -> BTreeMap<String, BTreeSet<String>> {
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    let mut edges = BTreeMap::new();
    for node in metadata["resolve"]["nodes"].as_array().unwrap() {
        let id = node["id"].as_str().unwrap();
        if workspace_only && !members.contains(id) {
            continue;
        }
        let targets = node["deps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|dep| {
                include_dev
                    || dep["dep_kinds"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|kind| kind["kind"].is_null() || kind["kind"] == "build")
            })
            .map(|dep| dep["pkg"].as_str().unwrap())
            .filter(|pkg| !workspace_only || members.contains(pkg))
            .map(str::to_owned)
            .collect();
        edges.insert(id.to_owned(), targets);
    }
    edges
}

/// The build dependency graph among workspace members, excluding dev edges.
fn workspace_edges() -> BTreeMap<String, BTreeSet<String>> {
    dependency_edges(&cargo_metadata(), true, false)
}

fn compliance_boundary_violations(
    edges: &BTreeMap<String, BTreeSet<String>>,
    roles: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    fn reaches_compliance(
        node: &str,
        edges: &BTreeMap<String, BTreeSet<String>>,
        roles: &BTreeMap<String, String>,
        visited: &mut BTreeSet<String>,
    ) -> bool {
        if !visited.insert(node.to_owned()) {
            return false;
        }
        edges.get(node).into_iter().flatten().any(|next| {
            roles.get(next).is_some_and(|role| role == "compliance")
                || reaches_compliance(next, edges, roles, visited)
        })
    }

    edges
        .keys()
        .filter(|name| {
            matches!(
                roles.get(*name).map(String::as_str),
                Some("spec" | "evidence")
            )
        })
        .filter_map(|name| {
            reaches_compliance(name, edges, roles, &mut BTreeSet::new())
                .then(|| (name.clone(), "compliance".to_owned()))
        })
        .collect()
}

fn roles_by_package_id(
    metadata: &Value,
    roles: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|package| {
            let id = package["id"].as_str()?;
            if !members.contains(id) {
                return None;
            }
            let name = package["name"].as_str()?;
            roles.get(name).map(|role| (id.to_owned(), role.clone()))
        })
        .collect()
}

fn package_id(metadata: &Value, name: &str) -> String {
    metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[trace("FR-073-AC-6")]
#[test]
fn cargo_embeds_the_semantic_contract_without_a_build_script() {
    let metadata = cargo_metadata();
    let semantic = metadata["packages"]
        .as_array()
        .expect("Cargo reports workspace packages")
        .iter()
        .find(|package| package["name"] == "quoin-semantic")
        .expect("Cargo reports quoin-semantic");
    let targets = semantic["targets"]
        .as_array()
        .expect("Cargo reports quoin-semantic targets");

    // The former build script looked up schemas in the checkout's node_modules.
    // Cargo metadata reports that build target without running the script.
    assert!(
        targets.iter().all(|target| {
            target["kind"]
                .as_array()
                .expect("Cargo reports the target kinds")
                .iter()
                .all(|kind| kind.as_str() != Some("custom-build"))
        }),
        "quoin-semantic must compile the pinned Rust schema exports directly"
    );
}

#[trace("FR-100-AC-12")]
#[test]
fn workspace_roles_match_and_guard_transitive_compliance_dependencies() {
    let metadata = cargo_metadata();
    let edges = dependency_edges(&metadata, false, true);
    let map_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crate-roles.json");
    let role_text = std::fs::read_to_string(map_path).expect("crate role map exists");
    let roles = serde_json::from_str::<UniqueRoles>(&role_text)
        .expect("crate role map is valid JSON with unique assignments")
        .0;
    let members: BTreeSet<String> = metadata["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| {
            metadata["packages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|package| package["id"] == *id)
                .unwrap()["name"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        roles.keys().collect::<BTreeSet<_>>(),
        members.iter().collect::<BTreeSet<_>>(),
        "every workspace crate must have exactly one role"
    );
    assert!(
        roles
            .values()
            .all(|role| matches!(role.as_str(), "spec" | "evidence" | "compliance"))
    );
    let package_roles = roles_by_package_id(&metadata, &roles);
    assert_eq!(
        compliance_boundary_violations(&edges, &package_roles),
        Vec::<(String, String)>::new(),
        "spec and evidence crates must not depend transitively on compliance"
    );
}

#[trace("FR-100-AC-12")]
#[test]
fn conflicting_workspace_role_assignments_are_rejected() {
    let duplicate = r#"{"quoin-core":"evidence","quoin-core":"compliance"}"#;
    let error = serde_json::from_str::<UniqueRoles>(duplicate).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("duplicate role assignment for quoin-core")
    );
}

#[trace("FR-100-AC-12")]
#[test]
fn the_compliance_boundary_detects_an_injected_transitive_edge() {
    let edges = BTreeMap::from([
        (
            "quoin-cli".to_owned(),
            BTreeSet::from(["quoin-core".to_owned()]),
        ),
        (
            "quoin-core".to_owned(),
            BTreeSet::from(["quoin-store".to_owned()]),
        ),
        (
            "quoin-store".to_owned(),
            BTreeSet::from(["quoin-compliance".to_owned()]),
        ),
        ("quoin-compliance".to_owned(), BTreeSet::new()),
    ]);
    let roles = BTreeMap::from([
        ("quoin-cli".to_owned(), "spec".to_owned()),
        ("quoin-core".to_owned(), "evidence".to_owned()),
        ("quoin-store".to_owned(), "evidence".to_owned()),
        ("quoin-compliance".to_owned(), "compliance".to_owned()),
    ]);
    assert_eq!(
        compliance_boundary_violations(&edges, &roles),
        vec![
            ("quoin-cli".to_owned(), "compliance".to_owned()),
            ("quoin-core".to_owned(), "compliance".to_owned()),
            ("quoin-store".to_owned(), "compliance".to_owned()),
        ]
    );
}

#[trace("FR-100-AC-12")]
#[test]
fn the_compliance_boundary_checks_dev_and_non_workspace_paths() {
    let edges = BTreeMap::from([
        (
            "quoin-core".to_owned(),
            BTreeSet::from(["test-helper".to_owned()]),
        ),
        (
            "test-helper".to_owned(),
            BTreeSet::from(["quoin-compliance".to_owned()]),
        ),
        ("quoin-compliance".to_owned(), BTreeSet::new()),
    ]);
    let roles = BTreeMap::from([
        ("quoin-core".to_owned(), "evidence".to_owned()),
        ("quoin-compliance".to_owned(), "compliance".to_owned()),
    ]);
    assert_eq!(
        compliance_boundary_violations(&edges, &roles),
        vec![("quoin-core".to_owned(), "compliance".to_owned())]
    );
}

/// Depth-first walk that reports the first back edge as a path.
fn find_cycle(edges: &BTreeMap<String, BTreeSet<String>>) -> Option<Vec<String>> {
    fn visit(
        node: &str,
        edges: &BTreeMap<String, BTreeSet<String>>,
        done: &mut BTreeSet<String>,
        path: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        if let Some(at) = path.iter().position(|seen| seen == node) {
            let mut cycle = path[at..].to_vec();
            cycle.push(node.to_owned());
            return Some(cycle);
        }
        if done.contains(node) {
            return None;
        }
        path.push(node.to_owned());
        for next in edges.get(node).into_iter().flatten() {
            if let Some(cycle) = visit(next, edges, done, path) {
                return Some(cycle);
            }
        }
        path.pop();
        done.insert(node.to_owned());
        None
    }
    let mut done = BTreeSet::new();
    for node in edges.keys() {
        if let Some(cycle) = visit(node, edges, &mut done, &mut Vec::new()) {
            return Some(cycle);
        }
    }
    None
}

#[trace("FR-100-AC-1")]
#[test]
fn the_workspace_dependency_graph_has_no_cycle() {
    let edges = workspace_edges();
    assert!(edges.len() > 1, "the walk must reach more than one crate");
    assert_eq!(find_cycle(&edges), None);
}

/// The detector itself must be able to fail: a two-node loop is found.
#[trace("FR-100-AC-1")]
#[test]
fn the_cycle_detector_finds_a_loop_when_there_is_one() {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    edges.insert("a".into(), BTreeSet::from(["b".to_owned()]));
    edges.insert("b".into(), BTreeSet::from(["a".to_owned()]));
    assert_eq!(
        find_cycle(&edges),
        Some(vec!["a".into(), "b".into(), "a".into()])
    );
}

/// Crates with a normal or build edge onto `quoin-cli`. The CLI is the
/// delivery surface; the engine crates must load without it.
fn cli_dependents(edges: &BTreeMap<String, BTreeSet<String>>, cli_id: &str) -> Vec<String> {
    edges
        .iter()
        .filter(|(id, targets)| id.as_str() != cli_id && targets.contains(cli_id))
        .map(|(id, _)| id.clone())
        .collect()
}

/// FR-036-AC-7: the CLI is a leaf.
#[trace("FR-036-AC-7")]
#[test]
fn no_workspace_crate_depends_on_the_cli() {
    let metadata = cargo_metadata();
    let edges = dependency_edges(&metadata, true, false);
    let cli_id = package_id(&metadata, "quoin-cli");
    assert!(
        edges.contains_key(&cli_id),
        "the walk must reach the CLI crate"
    );
    assert_eq!(cli_dependents(&edges, &cli_id), Vec::<String>::new());
}

/// The check must be able to fail: an edge onto the CLI is reported, and a
/// crate whose name merely contains `quoin-cli` is not the CLI.
#[trace("FR-036-AC-7")]
#[test]
fn the_cli_leaf_check_reports_an_injected_edge() {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    edges.insert(
        "quoin-core".into(),
        BTreeSet::from(["quoin-cli".to_owned()]),
    );
    edges.insert("quoin-cli".into(), BTreeSet::new());
    assert_eq!(
        cli_dependents(&edges, "quoin-cli"),
        vec!["quoin-core".to_owned()]
    );

    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    edges.insert(
        "quoin-cli-extras".into(),
        BTreeSet::from(["quoin-core".to_owned()]),
    );
    edges.insert("quoin-core".into(), BTreeSet::new());
    assert_eq!(cli_dependents(&edges, "quoin-cli"), Vec::<String>::new());
}
