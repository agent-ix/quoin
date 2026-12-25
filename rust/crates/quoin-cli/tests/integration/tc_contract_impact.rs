// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercises the FR-271 and FR-272 native CLI with real Git objects.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a failed fixture or behavioral assertion is a test failure"
)]

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

fn git(repo: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        result.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .expect("UTF-8 Git result")
        .trim()
        .to_owned()
}

pub(crate) fn repository() -> TempDir {
    let dir = tempdir().expect("fixture repository");
    git(dir.path(), &["init", "-q"]);
    dir
}

pub(crate) fn commit(repo: &Path) -> String {
    git(repo, &["add", "--all"]);
    let tree = git(repo, &["write-tree"]);
    let previous = Command::new("git")
        .current_dir(repo)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .expect("check for fixture parent");
    let parent = if previous.status.success() {
        format!(
            "parent {}\n",
            String::from_utf8_lossy(&previous.stdout).trim()
        )
    } else {
        String::new()
    };
    let mut child = Command::new("git")
        .current_dir(repo)
        .args(["hash-object", "-w", "-t", "commit", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("create fixture commit object");
    write!(child.stdin.take().expect("commit pipe"),
        "tree {tree}\n{parent}author Fixture <test@example.invalid> 1 +0000\ncommitter Fixture <test@example.invalid> 1 +0000\n\nFixture revision\n"
    ).expect("write fixture commit object");
    let output = child.wait_with_output().expect("read commit object id");
    assert!(output.status.success());
    let oid = String::from_utf8(output.stdout)
        .expect("UTF-8 commit id")
        .trim()
        .to_owned();
    git(repo, &["update-ref", "HEAD", &oid]);
    oid
}

pub(crate) fn write(repo: &Path, path: &str, data: &str) {
    let path = repo.join(path);
    fs::create_dir_all(path.parent().expect("file parent")).expect("create fixture directory");
    fs::write(path, data).expect("write fixture data");
}

/// A module that declares the Rust `#[implements]` mark and no test tag form.
const TRACE_MODULE: &str = r"name: impact-trace-fixture
version: 0.1.0
description: Fixture
artifact_types:
  - name: FR
    grammar_ref: iso-spec-core
    defaults:
      id_pattern: FR-{next:03d}
traceability:
  trace_tags:
    implements:
      - name: rust-implements-attribute
        language: rust
        syntax: rust_attribute
        pattern: '#\[implements\(([^)]*)\)\]'
";

fn run(repo: &Path, command: &str, args: &[&str]) -> Output {
    let home = tempdir().expect("module home");
    write(
        home.path(),
        "filament/modules/impact-trace-fixture/manifest.yaml",
        TRACE_MODULE,
    );
    run_with_home(home.path(), repo, command, args)
}

pub(crate) fn run_with_home(ix_home: &Path, repo: &Path, command: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(repo)
        .env("IX_HOME", ix_home)
        .env_remove("IX_FILAMENT_MODULES_PATH")
        .env_remove("IX_SCHEMA_PATH")
        .env_remove("QUOIN_MODULE_PATHS")
        .args(["--no-project-config", "import", command])
        .args(args)
        .output()
        .expect("run native Quoin")
}

pub(crate) fn report(output: &Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).expect("the report is valid JSON")
}

fn inventory(doc: &Value) -> &[Value] {
    doc["records"].as_array().expect("inventory records")
}

fn by_locator<'a>(doc: &'a Value, locator: &str) -> &'a Value {
    inventory(doc)
        .iter()
        .find(|record| record["id"]["locator"] == locator)
        .expect("expected locator")
}

pub(crate) fn openapi(description: &str) -> String {
    format!(
        r"openapi: 3.1.0
info:
  title: Order API
  version: '1'
paths:
  /orders:
    get:
      summary: {description}
      responses:
        '200':
          description: Listed
  /status:
    get:
      responses:
        '200':
          description: Healthy
"
    )
}

fn openapi_with_components(description: &str, extras: &str) -> String {
    format!(
        "{}components:\n  schemas:\n    Retained: {{type: string}}\n    {extras}: {{type: integer}}\n",
        openapi(description),
    )
}

fn has_locator(doc: &Value, locator: &str) -> bool {
    inventory(doc)
        .iter()
        .any(|record| record["id"]["locator"] == locator)
}

#[trace("FR-271-AC-1", "FR-271-AC-2", "FR-271-AC-3")]
#[test]
fn imports_three_source_formats_and_refreshes_by_commit() {
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "openapi.yaml",
        &openapi_with_components("Read orders", "Removed"),
    );
    write(
        path,
        "orders.proto",
        r#"syntax = "proto3"; package shop; message Order { string id = 1; } message Deleted {} service Orders { rpc Get(Order) returns (Order); }"#,
    );
    write(
        path,
        "orders.schema.json",
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","$defs":{"Id":{"type":"string"},"Removed":{"type":"boolean"}},"$ref":"#/$defs/Id"}"##,
    );
    let base = commit(path);
    let old_output = run(path, "contracts", &["--revision", &base]);
    let old = report(&old_output, 0);
    assert_eq!(old["revision"], base);
    assert_eq!(
        by_locator(&old, "#/paths/~1orders/get")["service"],
        "Order API"
    );
    assert_eq!(
        by_locator(&old, "shop.Orders.Get")["references"][0]["targets"][0]["locator"],
        "shop.Order"
    );
    assert_eq!(inventory(&old).iter().find(|record| record["id"]["format"] == "json_schema" && record["id"]["locator"] == "#")
        .expect("JSON Schema root")["references"][0]["targets"][0]["locator"], "#/$defs/Id");

    write(
        path,
        "openapi.yaml",
        &openapi_with_components("List orders", "Added"),
    );
    write(
        path,
        "orders.proto",
        r#"syntax = "proto3"; package shop; message Order { uint32 id = 1; } message Added {} service Orders { rpc Get(Order) returns (Order); }"#,
    );
    write(
        path,
        "orders.schema.json",
        r##"{"$schema":"https://json-schema.org/draft/2020-12/schema","$defs":{"Id":{"type":"integer"},"Added":{"type":"boolean"}},"$ref":"#/$defs/Id"}"##,
    );
    let head = commit(path);
    write(path, "openapi.yaml", "uncommitted contents");
    let output = run(path, "contracts", &["--revision", &head]);
    let new = report(&output, 0);
    for locator in ["#/paths/~1orders/get", "shop.Order", "#/$defs/Id"] {
        let (before, after) = (by_locator(&old, locator), by_locator(&new, locator));
        assert_eq!(before["id"], after["id"]);
        assert_ne!(
            before["definition"], after["definition"],
            "changed source definition {locator}"
        );
    }
    assert_eq!(
        by_locator(&old, "#/paths/~1status/get"),
        by_locator(&new, "#/paths/~1status/get")
    );
    for (removed, added) in [
        ("#/components/schemas/Removed", "#/components/schemas/Added"),
        ("shop.Deleted", "shop.Added"),
        ("#/$defs/Removed", "#/$defs/Added"),
    ] {
        assert!(
            has_locator(&old, removed) && !has_locator(&new, removed),
            "{removed}"
        );
        assert!(
            !has_locator(&old, added) && has_locator(&new, added),
            "{added}"
        );
    }
    let retained = "#/components/schemas/Retained";
    assert_eq!(by_locator(&old, retained)["kind"], "component");
    assert_eq!(
        by_locator(&old, retained)["definition"],
        serde_json::json!({"type":"string"})
    );
    assert_eq!(by_locator(&old, retained), by_locator(&new, retained));
    assert_eq!(
        run(path, "contracts", &["--revision", &base]).stdout,
        old_output.stdout
    );
    assert_eq!(
        run(path, "contracts", &["--revision", &head]).stdout,
        output.stdout
    );
}

#[trace("FR-272-AC-1")]
#[test]
fn openapi_only_review_formats_the_changed_endpoint_and_agent_status() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Read orders"));
    let base = commit(path);
    write(path, "openapi.yaml", &openapi("List orders"));
    let head = commit(path);
    let args = [
        "--base",
        base.as_str(),
        "--head",
        head.as_str(),
        "--agent-ids",
        "42",
    ];
    let agent = report(
        &run(
            path,
            "impact",
            &[args.as_slice(), &["--actor-id", "42"]].concat(),
        ),
        0,
    );
    let other = report(
        &run(
            path,
            "impact",
            &[args.as_slice(), &["--actor-id", "17"]].concat(),
        ),
        0,
    );
    let unknown = report(&run(path, "impact", &args), 0);
    assert_eq!(agent["attribution"], "agent");
    assert_eq!(other["attribution"], "other");
    assert_eq!(unknown["attribution"], "unknown");
    assert_eq!(agent["contracts"], other["contracts"]);
    assert_eq!(agent["written"], serde_json::json!([]));
    let output = run(
        path,
        "impact",
        &[args.as_slice(), &["--actor-id", "42", "--markdown"]].concat(),
    );
    assert!(output.status.success());
    let summary = String::from_utf8(output.stdout).expect("summary text");
    assert!(summary.contains("GET /orders"), "{summary}");
    assert!(summary.contains("Order API"), "{summary}");
    assert!(summary.contains("coding agent"), "{summary}");
    assert!(!summary.contains("/status"), "{summary}");
    assert!(!summary.contains("FR-"), "{summary}");
}

#[trace("FR-271-AC-2", "FR-271-AC-3", "FR-272-AC-2")]
#[test]
fn reports_shared_schema_impact_but_a_parse_gap_does_not_prove_removal() {
    let repo = repository();
    let path = repo.path();
    let consumer = r"openapi: 3.0.3
info: {title: Shared API, version: '1'}
paths:
  /shared:
    get:
      responses:
        '200':
          description: Shared
          content:
            application/json:
              schema:
                $ref: model.schema.json
";
    write(path, "openapi.yaml", consumer);
    write(path, "model.schema.json", r#"{"type":"string"}"#);
    write(path, "malformed.openapi.yaml", &openapi("Present"));
    write(path, "deleted.openapi.yaml", &openapi("Will be deleted"));
    let base = commit(path);
    write(
        path,
        "model.schema.json",
        r#"{"type":"integer","$ref":"https://example.invalid/remote.json"}"#,
    );
    write(path, "malformed.openapi.yaml", "openapi: [broken");
    fs::remove_file(path.join("deleted.openapi.yaml")).expect("remove source");
    write(path, "large.openapi.yaml", &"x".repeat(1024 * 1024 + 1));
    write(path, "unsupported.openapi.yaml", "openapi: 2.0.0");
    let head = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
    let hits = data["contracts"].as_array().expect("impact rows");
    assert!(
        hits.iter().any(
            |hit| hit["id"]["locator"] == "#/paths/~1shared/get" && hit["change"] == "affected"
        ),
        "{data}"
    );
    assert!(
        hits.iter()
            .any(|hit| hit["id"]["path"] == "deleted.openapi.yaml" && hit["change"] == "removed"),
        "{data}"
    );
    assert!(
        !hits
            .iter()
            .any(|hit| hit["id"]["path"] == "malformed.openapi.yaml" && hit["change"] == "removed"),
        "{data}"
    );
    let gaps = data["gaps"].as_array().expect("coverage gaps");
    for path in [
        "malformed.openapi.yaml",
        "large.openapi.yaml",
        "unsupported.openapi.yaml",
    ] {
        assert!(
            gaps.iter()
                .any(|gap| gap["path"] == path && gap["code"] == "source_unavailable"),
            "{data}"
        );
    }
    assert!(
        gaps.iter()
            .any(|gap| gap["path"] == "model.schema.json" && gap["code"] == "reference_unresolved"),
        "{data}"
    );
}

#[trace("FR-272-AC-3", "FR-272-AC-4")]
#[test]
fn joins_written_spec_and_code_changes_with_side_provenance() {
    let repo = repository();
    let path = repo.path();
    let requirement = r"---
id: FR-001
type: FR
relationships:
  - {target: 'ix://example/shop/orders-contract', type: depends_on}
---
# Order requirement

## Description

The service returns one order.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-001-AC-1 | Returns an order. | Test |
";
    write(path, "spec/order.md", requirement);
    write(
        path,
        "spec/contract.md",
        r"---
id: orders-contract
type: interface
relationships:
  - {target: 'ix://example/shop/orders-service', type: owned_by}
---
# Order contract
",
    );
    write(
        path,
        "spec/service.md",
        "---\nid: orders-service\ntype: service\n---\n# Order service\n",
    );
    write(
        path,
        "spec/unbound.md",
        "---\nid: unbound\ntype: service\ntitle: Order service\n---\n",
    );
    write(
        path,
        "src/lib.rs",
        "#[implements(\"FR-001-AC-1\")]\nfn read_order() -> u8 { 1 }\n",
    );
    let base = commit(path);
    write(
        path,
        "src/lib.rs",
        "#[implements(\"FR-001-AC-1\")]\nfn read_order() -> u8 { 2 }\n",
    );
    let traced = commit(path);
    write(
        path,
        "spec/order.md",
        &requirement.replace("one order", "an order by ID"),
    );
    let changed = commit(path);
    fs::remove_file(path.join("spec/order.md")).expect("delete requirement");
    let deleted = commit(path);
    for (from, to, reason, side) in [
        (&base, &traced, "implements FR-001-AC-1", "head"),
        (&traced, &changed, "written artifact changed", "head"),
        (&changed, &deleted, "written artifact changed", "base"),
    ] {
        let output = run(
            path,
            "impact",
            &["--namespace", "example/shop", "--base", from, "--head", to],
        );
        let data = report(&output, 0);
        assert_eq!(data["contracts"], serde_json::json!([]));
        let hits = data["written"].as_array().expect("written impact");
        for id in ["FR-001", "orders-contract", "orders-service"] {
            assert!(
                hits.iter()
                    .any(|hit| hit["id"] == format!("ix://example/shop/{id}")
                        && hit["site"]["side"] == side),
                "{data}"
            );
        }
        assert!(
            hits.iter().any(|hit| hit["reason"]
                .as_str()
                .is_some_and(|value| value.contains(reason))),
            "{data}"
        );
        assert!(
            !hits
                .iter()
                .any(|hit| hit["id"] == "ix://example/shop/unbound"),
            "{data}"
        );
    }
}

#[trace("FR-272-AC-1", "FR-272-AC-5")]
#[test]
fn pull_request_comparison_excludes_changes_only_on_the_target_branch() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Common endpoint"));
    let common = commit(path);
    write(path, "openapi.yaml", &openapi("PR endpoint"));
    let head = commit(path);
    git(path, &["reset", "--hard", &common]);
    write(path, "another.openapi.yaml", &openapi("Target branch only"));
    let base = commit(path);

    let data = report(
        &run(
            path,
            "impact",
            &["--base", &base, "--head", &head, "--merge-base"],
        ),
        0,
    );
    assert_eq!(data["base_revision"], common);
    assert_eq!(data["head_revision"], head);
    let changes = data["contracts"].as_array().expect("impact rows");
    assert!(
        changes
            .iter()
            .any(|hit| hit["id"]["path"] == "openapi.yaml" && hit["change"] == "modified")
    );
    assert!(
        !changes
            .iter()
            .any(|hit| hit["id"]["path"] == "another.openapi.yaml")
    );
}

fn accepted_graph_fixture() -> (TempDir, String, String) {
    let repo = repository();
    let path = repo.path();
    let modules = serde_json::json!([{
        "name":"example","version":"1.0.0","schemas":[{"archetype":"FR"}]
    }]);
    let premises =
        serde_json::json!({"format":"quire-assurance","format_version":1,"modules":modules});
    let relation_kinds: Vec<_> = quoin_graph_analysis::DEFAULT_RELATION_KINDS
        .iter()
        .map(|kind| {
            serde_json::json!({
                "kind":kind,"availability":"available","sources":["module_vocabulary"]
            })
        })
        .collect();
    let export = serde_json::json!({
        "format":"quire-assurance","format_version":1,"modules":modules,
        "artifacts":[
            {"id":"FR-001","artifact_type":"FR","locator":{"path":"spec/FR-001.md","line":1}},
            {"id":"FR-002","artifact_type":"FR","locator":{"path":"spec/FR-002.md","line":1}}
        ],
        "obligations":[{
            "source":"acceptance-criterion","id":"FR-001-AC-1","document":"spec/FR-001.md",
            "statement":"The contract contains an order.","target_ids":["TC-001"],
            "locator":{"path":"spec/FR-001.md","line":8}
        }],"symbols":[],"relation_kinds":relation_kinds,
        "relations":[{
            "kind":"corpus","source":"FR-002","target":"FR-001","edge_type":"depends_on","resolution":"resolved",
            "locator":{"path":"spec/FR-002.md","line":5},"freshness":"not_applicable"
        }],
        "relation_observations":[]
    });
    let audit = serde_json::json!({
        "format":"quoin-audit-envelope","format_version":1,"export":premises,
        "report":{"findings":[],"healthy":["FR-001-AC-1"],"unevaluated":[]}
    });
    write(
        path,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\nrelationships:\n  - {target: 'ix://local/repository/order', type: depends_on}\n---\n# Common\n",
    );
    write(
        path,
        "spec/FR-002.md",
        "---\nid: FR-002\ntype: FR\nrelationships:\n  - {target: 'ix://local/repository/dependent-order', type: depends_on}\n---\n# Dependent\n",
    );
    write(
        path,
        "spec/interface.md",
        "---\nid: order\ntype: interface\n---\n# Order contract\n",
    );
    write(
        path,
        "spec/dependent.md",
        "---\nid: dependent-order\ntype: interface\n---\n# Dependent order contract\n",
    );
    write(
        path,
        "spec/evidence/bindings.json",
        r#"{"schemaVersion":1,"bindings":[{"obligation":"FR-001-AC-1","suite":"unit","symbols":["checks_order"]}]}"#,
    );
    let base = commit(path);
    write(
        path,
        "spec/FR-001.md",
        "---\nid: FR-001\ntype: FR\nrelationships:\n  - {target: 'ix://local/repository/order', type: depends_on}\n---\n# Common changed\n",
    );
    let head = commit(path);
    for (name, value) in [
        ("export.json", export),
        ("premises.json", premises),
        ("audit.json", audit),
    ] {
        write(path, name, &value.to_string());
    }
    (repo, base, head)
}

#[trace("FR-272-AC-4")]
#[test]
fn accepted_graph_expands_the_head_requirement_and_refuses_a_stale_revision() {
    let (repo, base, head) = accepted_graph_fixture();
    let path = repo.path();
    let opts = [
        "--base",
        &base,
        "--head",
        &head,
        "--graph-export",
        "export.json",
        "--graph-premises",
        "premises.json",
        "--graph-audit",
        "audit.json",
        "--graph-revision",
    ];
    let current = report(
        &run(path, "impact", &[opts.as_slice(), &[&head]].concat()),
        0,
    );
    let dependent = current["written"]
        .as_array()
        .expect("written rows")
        .iter()
        .find(|row| row["id"] == "ix://local/repository/FR-002" && row["site"]["side"] == "head")
        .expect("accepted graph finds the dependent requirement");
    assert!(
        dependent["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("FR-062"))
    );

    // The graph also reaches a requirement that the head does not hold.
    let text = std::fs::read_to_string(path.join("export.json")).expect("export");
    let mut export: Value = serde_json::from_str(&text).expect("export JSON");
    let mut gone = |list: &str, member: &str| {
        let mut item = export[list][if list == "artifacts" { 1 } else { 0 }].clone();
        item[member] = json!("FR-003");
        export[list].as_array_mut().expect("a list").push(item);
    };
    gone("artifacts", "id");
    gone("relations", "source");
    write(path, "export.json", &export.to_string());
    let reached = report(
        &run(path, "impact", &[opts.as_slice(), &[&head]].concat()),
        1,
    );
    assert!(
        reached["gaps"].as_array().expect("gaps").iter().any(|gap| {
            gap["code"] == "graph_unavailable"
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("requirement FR-003"))
        }),
        "{reached}"
    );

    let stale = report(
        &run(path, "impact", &[opts.as_slice(), &[&base]].concat()),
        1,
    );
    assert!(
        stale["gaps"]
            .as_array()
            .expect("gaps")
            .iter()
            .any(|gap| gap["code"] == "graph_unavailable")
    );
    assert!(
        !stale["written"]
            .as_array()
            .expect("written rows")
            .iter()
            .any(|row| row["id"] == "ix://local/repository/FR-002")
    );
}

#[trace("FR-271-AC-3", "FR-272-AC-2")]
#[test]
fn invalid_openapi_shape_cannot_prove_removal_but_empty_paths_can() {
    let repo = repository();
    let path = repo.path();
    let valid = openapi("Read orders").replace("3.1.0", "3.0.3");
    write(path, "no-paths.openapi.yaml", &valid);
    write(path, "no-version.openapi.yaml", &valid);
    let base = commit(path);
    write(
        path,
        "no-paths.openapi.yaml",
        "openapi: 3.0.3\ninfo: {title: Orders, version: '1'}\n",
    );
    write(
        path,
        "no-version.openapi.yaml",
        "openapi: 3.0.3\ninfo: {title: Orders}\npaths: {}\n",
    );
    let invalid = commit(path);
    let report_invalid = report(
        &run(path, "impact", &["--base", &base, "--head", &invalid]),
        1,
    );
    assert_eq!(report_invalid["contracts"], serde_json::json!([]));
    let gaps = report_invalid["gaps"]
        .as_array()
        .expect("invalid input gaps");
    for (file, required) in [
        ("no-paths.openapi.yaml", "paths"),
        ("no-version.openapi.yaml", "info.version"),
    ] {
        assert!(
            gaps.iter().any(|gap| {
                gap["code"] == "source_unavailable"
                    && gap["side"] == "head"
                    && gap["path"] == file
                    && gap["detail"]
                        .as_str()
                        .is_some_and(|detail| detail.contains(required))
            }),
            "{report_invalid}"
        );
        write(
            path,
            file,
            "openapi: 3.0.3\ninfo: {title: Orders, version: '1'}\npaths: {}\n",
        );
    }
    let empty = commit(path);
    let report_empty = report(
        &run(path, "impact", &["--base", &base, "--head", &empty]),
        0,
    );
    let hits = report_empty["contracts"]
        .as_array()
        .expect("confirmed removals");
    assert_eq!(hits.len(), 4, "{report_empty}");
    assert!(
        hits.iter()
            .all(|hit| hit["change"] == "removed" && hit["site"]["side"] == "base")
    );
}

#[trace("FR-271-AC-2", "FR-272-AC-2")]
#[test]
fn bare_yaml_fragments_and_their_transitive_references_use_git_contents() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &format!("{}components:\n  schemas:\n    Order:\n      $ref: defs/order-model.yaml\n",
        openapi("Read orders").replace("description: Listed", "description: Listed\n          content:\n            application/json:\n              schema:\n                $ref: '#/components/schemas/Order'")));
    write(
        path,
        "defs/order-model.yaml",
        "type: object\nproperties:\n  id:\n    $ref: scalars.yaml#/$defs/id\n",
    );
    write(path, "defs/scalars.yaml", "$defs:\n  id: {type: string}\n");
    let base = commit(path);
    write(path, "defs/scalars.yaml", "$defs:\n  id: {type: integer}\n");
    let head = commit(path);
    write(path, "defs/scalars.yaml", "uncommitted invalid YAML [");
    let inventory_out = report(&run(path, "contracts", &["--revision", &head]), 0);
    let fragment = by_locator(&inventory_out, "#/$defs/id");
    assert_eq!(fragment["id"]["path"], "defs/scalars.yaml");
    assert_eq!(fragment["definition"]["type"], "integer");
    let impact = report(&run(path, "impact", &["--base", &base, "--head", &head]), 0);
    let hits = impact["contracts"].as_array().expect("impacted contracts");
    assert!(
        hits.iter().any(
            |hit| hit["id"]["locator"] == "#/paths/~1orders/get" && hit["change"] == "affected"
        ),
        "{impact}"
    );
    assert!(
        !hits
            .iter()
            .any(|hit| hit["id"]["locator"] == "#/paths/~1status/get"),
        "{impact}"
    );
    assert_eq!(impact["gaps"], serde_json::json!([]));
}

#[trace("FR-271-AC-2")]
#[test]
fn resolved_edges_are_capped_before_expanding_full_target_sets() {
    let repo = repository();
    let path = repo.path();
    let schemas: serde_json::Map<_, _> = (0..1000)
        .map(|index| {
            (
                format!("Schema{index:04}"),
                serde_json::json!({"type":"string"}),
            )
        })
        .collect();
    let responses: serde_json::Map<_, _> = (0..65)
        .map(|index| {
            (
                format!("Response{index:02}"),
                serde_json::json!({"$ref":"#/components/schemas"}),
            )
        })
        .collect();
    write(
        path,
        "openapi.json",
        &serde_json::json!({
            "openapi":"3.0.3","info":{"title":"Reports","version":"1"},"paths":{},
            "components":{"schemas":schemas,"responses":responses}
        })
        .to_string(),
    );
    let head = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &head]), 1);
    let edges: usize = inventory(&data)
        .iter()
        .flat_map(|record| record["references"].as_array().expect("references"))
        .map(|reference| reference["targets"].as_array().expect("targets").len())
        .sum();
    assert_eq!(edges, 64_000);
    assert_eq!(
        by_locator(&data, "#/components/responses/Response63")["references"][0]["targets"]
            .as_array()
            .expect("retained group")
            .len(),
        1000
    );
    assert_eq!(
        by_locator(&data, "#/components/responses/Response64")["references"],
        serde_json::json!([])
    );
    assert!(
        data["gaps"]
            .as_array()
            .expect("limit gaps")
            .iter()
            .any(|gap| gap["code"] == "input_limit"
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("expanded dependency edge limit")))
    );
}

const FOUR_COLUMN_RELATIONSHIPS: &str = r"| Name | Verb | Target | Multiplicity |
|---|---|---|---|
| order | reads | order_schema | 1..1 |
";
const LOCATED_RELATIONSHIPS: &str = r"| Name | Verb | Target | Multiplicity | Source Multiplicity |
|---|---|---|---|---|
| order | reads | order_schema | 1..* ordered unique | 2..4 |
| default | reads | order_schema | 1..1 | |
";

fn architecture_fixture() -> (TempDir, String, String) {
    let repo = repository();
    let path = repo.path();
    let endpoint = format!(
        r"---
id: order_endpoint
title: Orders
type: api_endpoint
object: api_endpoint
---
# [order_endpoint] Orders

## Endpoint

Read the order by its ID.

## Routes

| Method | Path | Operation |
|---|---|---|
| GET | /orders/{{id}} | read_order |

## Operations

### read_order

Returns: String[1..1]

## Relationships

{FOUR_COLUMN_RELATIONSHIPS}"
    );
    write(path, "spec/endpoint.md", &endpoint);
    write(
        path,
        "spec/order.md",
        r"---
id: order_schema
title: Order Record
type: data_schema
object: data_schema
---
# [order_schema] Order Record

## Properties

| Field | Type | Multiplicity | Constraints |
|---|---|---|---|
| order_id | UUID | 1..1 | identity |
",
    );
    write(
        path,
        "spec/service.md",
        r"---
id: orders_service
title: Orders Service
type: part
object: part
tags: [service]
relationships:
  - {type: owned_by, target: 'ix://example/shop/order_endpoint'}
---
# [orders_service] Orders Service

## Part

| Owner | Declared Type | Multiplicity |
|---|---|---|
| order_endpoint | order_schema | 1..1 |
",
    );
    write(
        path,
        "spec/queue.md",
        "---\nid: order_queue\ntitle: Orders\ntype: queue\nobject: queue\n---\n# Orders\n",
    );
    let base = commit(path);
    write(
        path,
        "spec/endpoint.md",
        &endpoint
            .replace("Read the order by its ID.", "Read the order by its UUID.")
            .replace(FOUR_COLUMN_RELATIONSHIPS, LOCATED_RELATIONSHIPS),
    );
    write(
        path,
        "spec/queue.md",
        "---\nid: order_queue\ntitle: Order Events\ntype: queue\nobject: queue\n---\n# Order Events\n",
    );
    let head = commit(path);
    (repo, base, head)
}

#[trace("FR-272-AC-3", "FR-272-AC-4")]
#[test]
fn joins_catalog_endpoint_relationships_and_flags_an_unsupported_kind() {
    let (repo, base, head) = architecture_fixture();
    let path = repo.path();
    let data = report(
        &run(
            path,
            "impact",
            &[
                "--namespace",
                "example/shop",
                "--base",
                &base,
                "--head",
                &head,
            ],
        ),
        1,
    );
    let written = data["written"].as_array().expect("located artifacts");
    for (id, kind, reason) in [
        ("order_endpoint", "contract", "written artifact changed"),
        ("order_schema", "contract", "reads order_schema"),
        ("orders_service", "service", "owned_by"),
    ] {
        for side in ["base", "head"] {
            assert!(
                written.iter().any(|row| row["site"]["side"] == side
                    && row["kind"] == kind
                    && row["id"] == format!("ix://example/shop/{id}")
                    && row["reason"]
                        .as_str()
                        .is_some_and(|text| text.contains(reason))),
                "{data}"
            );
        }
    }
    assert!(
        data["gaps"]
            .as_array()
            .expect("unsupported source gap")
            .iter()
            .any(|gap| {
                gap["code"] == "record_not_analysed"
                    && gap["side"] == "head"
                    && gap["path"] == "spec/queue.md"
                    && gap["detail"] == "record type queue is not analysed"
            }),
        "{data}"
    );
}

#[trace("FR-272-AC-3", "FR-272-AC-4")]
#[test]
fn malformed_relationship_columns_and_bounds_leave_the_head_join_unavailable() {
    let (repo, _, base) = architecture_fixture();
    let path = repo.path();
    let valid = fs::read_to_string(path.join("spec/endpoint.md")).expect("valid endpoint fixture");
    for (target, source, diagnostic) in [
        ("many", "2..4", "invalid relationship Multiplicity"),
        ("5..2", "2..4", "invalid relationship Multiplicity"),
        ("", "2..4", "invalid relationship Multiplicity"),
        ("1 ordered", "2..4", "invalid relationship Multiplicity"),
        ("1", "4..2", "invalid relationship Source Multiplicity"),
        (
            "1",
            "2147483648",
            "invalid relationship Source Multiplicity",
        ),
        ("many", "5..2", "invalid relationship Multiplicity"),
    ] {
        let invalid = valid.replace(
            "1..* ordered unique | 2..4",
            &format!("{target} | {source}"),
        );
        assert_invalid_relationship(path, &base, &invalid, diagnostic);
    }
    let reversed = valid.replace(
        "| Multiplicity | Source Multiplicity |",
        "| Source Multiplicity | Multiplicity |",
    );
    assert_invalid_relationship(
        path,
        &base,
        &reversed,
        "expected Name, Verb, Target, Multiplicity",
    );
}

fn assert_invalid_relationship(path: &Path, base: &str, invalid: &str, diagnostic: &str) {
    write(path, "spec/endpoint.md", invalid);
    let head = commit(path);
    let data = report(
        &run(
            path,
            "impact",
            &[
                "--namespace",
                "example/shop",
                "--base",
                base,
                "--head",
                &head,
            ],
        ),
        1,
    );
    assert!(
        data["gaps"]
            .as_array()
            .expect("relationship coverage gap")
            .iter()
            .any(|gap| {
                gap["code"] == "written_unavailable"
                    && gap["side"] == "head"
                    && gap["revision"] == head
                    && gap["path"] == "spec/endpoint.md"
                    && gap["detail"]
                        .as_str()
                        .is_some_and(|detail| detail.starts_with(diagnostic))
            }),
        "{data}"
    );
    let written = data["written"]
        .as_array()
        .expect("retained base relationships");
    for id in ["order_endpoint", "order_schema"] {
        let id = format!("ix://example/shop/{id}");
        assert!(
            written
                .iter()
                .any(|row| row["id"] == id && row["site"]["side"] == "base"),
            "{data}"
        );
        assert!(
            !written
                .iter()
                .any(|row| row["id"] == id && row["site"]["side"] == "head"),
            "{data}"
        );
    }
}

#[trace("FR-272-AC-4")]
#[test]
fn deleted_symbol_trace_gap_keeps_its_base_site() {
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "src/orders.rs",
        "#[implements(\"FR-404-AC-1\")]\nfn read_order() -> u8 { 1 }\n",
    );
    let base = commit(path);
    fs::remove_file(path.join("src/orders.rs")).expect("delete traced source");
    let head = commit(path);
    let args = ["--base", base.as_str(), "--head", head.as_str()];
    let data = report(&run(path, "impact", &args), 1);
    let gaps = data["gaps"].as_array().expect("trace gaps");
    assert!(
        gaps.iter().any(|gap| {
            gap["side"] == "base"
                && gap["revision"] == base
                && gap["path"] == "src/orders.rs"
                && gap["code"] == "trace_incomplete"
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("FR-404-AC-1"))
        }),
        "{data}"
    );
    assert!(
        !gaps
            .iter()
            .any(|gap| gap["side"] == "head" && gap["path"] == "src/orders.rs"),
        "{data}"
    );
    let summary = run(path, "impact", &[args.as_slice(), &["--markdown"]].concat());
    assert_eq!(summary.status.code(), Some(1));
    let summary = String::from_utf8(summary.stdout).expect("Markdown gap summary");
    assert!(
        summary.contains(&format!("Base {base} · TraceIncomplete · src/orders.rs")),
        "{summary}"
    );
}

#[trace("FR-272-AC-11")]
#[test]
fn a_changed_test_is_no_trace_gap() {
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "tests/orders.rs",
        "#[test]\nfn reads_an_order() { assert_eq!(1, 1); }\n",
    );
    let base = commit(path);
    write(
        path,
        "tests/orders.rs",
        "#[test]\nfn reads_an_order() { assert_eq!(2, 2); }\n",
    );
    let head = commit(path);
    let args = ["--base", base.as_str(), "--head", head.as_str()];
    let data = report(&run(path, "impact", &args), 0);
    assert_eq!(data["gaps"].as_array().map(Vec::len), Some(0), "{data}");
}

/// `0` and `-0` are one JSON number, so rewriting a bound from one to the other
/// changes no definition; a real change beside it is still reported.
#[trace("FR-272-AC-1")]
#[test]
fn a_zero_that_gains_a_sign_is_not_a_changed_definition() {
    let repo = repository();
    let path = repo.path();
    let schema = |minimum: &str, maximum: &str| {
        format!(
            r#"{{"$schema":"https://json-schema.org/draft/2020-12/schema","$defs":{{
              "Low":{{"type":"integer","minimum":{minimum}}},
              "High":{{"type":"integer","maximum":{maximum}}}}}}}"#
        )
    };
    write(path, "limits.schema.json", &schema("0", "1"));
    let base = commit(path);
    write(path, "limits.schema.json", &schema("-0", "1"));
    let signed = commit(path);
    write(path, "limits.schema.json", &schema("-0", "2"));
    let raised = commit(path);

    let same = report(
        &run(path, "impact", &["--base", &base, "--head", &signed]),
        0,
    );
    assert_eq!(same["contracts"], serde_json::json!([]), "{same}");
    let changed = report(
        &run(path, "impact", &["--base", &base, "--head", &raised]),
        0,
    );
    let locators: Vec<_> = changed["contracts"]
        .as_array()
        .expect("changed definitions")
        .iter()
        .map(|hit| hit["id"]["locator"].to_string())
        .collect();
    assert!(
        locators.iter().any(|locator| locator.contains("High")),
        "{changed}"
    );
    assert!(
        locators.iter().all(|locator| !locator.contains("Low")),
        "{changed}"
    );
}

pub(crate) fn record(kind: &str, id: &str, body: &str) -> String {
    format!("---\nid: {id}\ntitle: {id}\ntype: {kind}\n---\n# {id}\n\n{body}\n")
}

/// The report's coverage gaps as sorted `(side, path, detail)` rows, asserting
/// that each one is an unanalysed-record gap.
fn not_analysed(data: &Value) -> Vec<(String, String, String)> {
    let text = |gap: &Value, field: &str| gap[field].as_str().expect("gap field").to_owned();
    let mut rows: Vec<_> = data["gaps"]
        .as_array()
        .expect("coverage gaps")
        .iter()
        .map(|gap| {
            assert_eq!(gap["code"], "record_not_analysed", "{data}");
            (text(gap, "side"), text(gap, "path"), text(gap, "detail"))
        })
        .collect();
    rows.sort();
    rows
}

fn rows(expected: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
    let mut rows: Vec<_> = expected
        .iter()
        .map(|(side, path, kind)| {
            (
                (*side).to_owned(),
                (*path).to_owned(),
                format!("record type {kind} is not analysed"),
            )
        })
        .collect();
    rows.sort();
    rows
}

#[trace("FR-272-AC-6")]
#[test]
fn a_commit_changing_only_a_control_is_named_and_incomplete() {
    let repo = repository();
    let path = repo.path();
    let control = "spec/controls/CTRL-101-own-orders-only.md";
    write(path, control, &record("control", "CTRL-101", "Own orders."));
    write(
        path,
        "spec/controls/CTRL-102.md",
        &record("control", "CTRL-102", "Unchanged."),
    );
    let base = commit(path);
    write(path, control, &record("control", "CTRL-101", "Any order."));
    let head = commit(path);
    let args = ["--base", base.as_str(), "--head", head.as_str()];

    let data = report(&run(path, "impact", &args), 1);
    assert_eq!(data["complete"], false, "{data}");
    assert_eq!(
        not_analysed(&data),
        rows(&[("base", control, "control"), ("head", control, "control")]),
        "{data}"
    );

    let output = run(path, "impact", &[&args[..], &["--markdown"]].concat());
    assert_eq!(output.status.code(), Some(1));
    let summary = String::from_utf8(output.stdout).expect("UTF-8 summary");
    assert!(summary.contains("Coverage: incomplete"), "{summary}");
    for (side, revision) in [("Base", &base), ("Head", &head)] {
        let line = format!(
            "- {side} {revision} · RecordNotAnalysed · {control} · record type control is not analysed"
        );
        assert!(summary.contains(&line), "{summary}");
    }
    assert!(!summary.contains("CTRL-102"), "{summary}");
}

#[trace("FR-272-AC-6")]
#[test]
fn unanalysed_records_are_named_on_the_side_that_holds_them() {
    let repo = repository();
    let path = repo.path();
    let removed = record("control", "CTRL-1", "Removed.");
    let renamed = record("control", "CTRL-2", "Renamed.");
    write(path, "spec/removed.md", &removed);
    write(path, "spec/old-name.md", &renamed);
    write(path, "spec/to-control.md", &record("FR", "FR-001", "Text."));
    write(
        path,
        "spec/from-control.md",
        &record("control", "CTRL-3", "Text."),
    );
    write(path, "spec/notes.md", "# Notes\n");
    write(path, "spec/plain.md", "---\ntitle: Plain\n---\n# Plain\n");
    write(path, "spec/kept.md", &record("control", "CTRL-4", "Kept."));
    write(
        path,
        "spec/leaves.md",
        &record("control", "CTRL-5", "Leaves."),
    );
    std::os::unix::fs::symlink("../elsewhere", path.join("spec/linked")).expect("symlink");
    let base = commit(path);
    fs::remove_file(path.join("spec/removed.md")).expect("remove control");
    fs::rename(path.join("spec/old-name.md"), path.join("spec/new-name.md"))
        .expect("rename control");
    fs::create_dir(path.join("archive")).expect("directory outside spec");
    fs::rename(path.join("spec/leaves.md"), path.join("archive/leaves.md"))
        .expect("move control out of spec");
    write(path, "spec/added.md", &record("hazard", "HAZ-1", "Added."));
    write(
        path,
        "spec/to-control.md",
        &record("control", "FR-001", "Text."),
    );
    write(
        path,
        "spec/from-control.md",
        &record("FR", "FR-002", "Text."),
    );
    write(path, "spec/notes.md", "# Edited notes\n");
    write(path, "spec/plain.md", "---\ntitle: Edited\n---\n# Edited\n");
    write(
        path,
        "spec/listed-type.md",
        "---\ntype: [control]\n---\n# Listed\n",
    );
    fs::remove_file(path.join("spec/linked")).expect("remove symlink");
    std::os::unix::fs::symlink("../other", path.join("spec/linked")).expect("symlink");
    let head = commit(path);

    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
    let mut gaps: Vec<_> = data["gaps"].as_array().expect("coverage gaps").clone();
    gaps.retain(|gap| gap["code"] != "unlinked_requirement");
    let mut data = data.clone();
    data["gaps"] = Value::Array(gaps);
    let mut expected = rows(&[
        ("base", "spec/removed.md", "control"),
        ("base", "spec/old-name.md", "control"),
        ("head", "spec/new-name.md", "control"),
        ("base", "spec/leaves.md", "control"),
        ("head", "spec/added.md", "hazard"),
        ("head", "spec/to-control.md", "control"),
        ("base", "spec/from-control.md", "control"),
        ("head", "spec/listed-type.md", r#"["control"]"#),
    ]);
    for side in ["base", "head"] {
        expected.push((
            side.to_owned(),
            "spec/linked".to_owned(),
            "symbolic link or submodule is not analysed".to_owned(),
        ));
    }
    expected.sort();
    assert_eq!(not_analysed(&data), expected, "{data}");
}

const RESERVED_NAMES: [&str; 4] = ["default", "example", "enum", "const"];

/// Every reference that the record at `locator` resolves, and every gap.
fn resolved(data: &Value, locator: &str) -> BTreeSet<String> {
    by_locator(data, locator)["references"]
        .as_array()
        .expect("references")
        .iter()
        .map(|reference| reference["declared"].as_str().unwrap().to_owned())
        .collect()
}

#[trace("FR-271-AC-4", "FR-272-AC-9")]
#[test]
fn a_change_reaches_an_operation_through_its_default_response() {
    let repo = repository();
    let path = repo.path();
    let source = |kind: &str| {
        format!(
            "openapi: 3.1.0\ninfo: {{title: Order API, version: '1'}}\npaths:\n  /orders:\n    get:\n      responses:\n        default:\n          description: Failed\n          content:\n            application/json:\n              schema: {{$ref: '#/components/schemas/Error'}}\ncomponents:\n  schemas:\n    Error: {{type: {kind}}}\n"
        )
    };
    write(path, "openapi.yaml", &source("string"));
    let base = commit(path);
    write(path, "openapi.yaml", &source("integer"));
    let head = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 0);
    assert!(
        data["contracts"].as_array().unwrap().iter().any(|hit| {
            hit["id"]["locator"] == "#/paths/~1orders/get" && hit["change"] == "affected"
        }),
        "{data}"
    );
}

#[trace("FR-271-AC-4")]
#[test]
fn a_definition_named_as_a_literal_member_is_followed() {
    let repo = repository();
    let path = repo.path();
    let mut schemas = serde_json::Map::new();
    let mut named = [(); 5].map(|()| serde_json::Map::new());
    for name in RESERVED_NAMES {
        for (index, map) in named.iter_mut().enumerate() {
            let target = format!("T{index}-{name}");
            let schema = json!({"$ref": format!("#/components/schemas/{target}")});
            schemas.insert(target, json!({"type": "string"}));
            let entry = match index {
                0 | 1 => json!({"description": "d", "content": {"a/b": {"schema": schema}}}),
                2 => json!({"schema": schema}),
                _ => schema,
            };
            map.insert(name.to_owned(), entry);
        }
    }
    let [responses, components, headers, properties, patterns] = named;
    let document = json!({
        "openapi": "3.1.0",
        "info": {"title": "API", "version": "1"},
        "paths": {"/a": {"get": {"responses": responses}}},
        "components": {
            "responses": components,
            "schemas": schemas,
            "headers": headers,
            "pathItems": {},
        }
    });
    write(path, "openapi.json", &document.to_string());
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "properties": {"default": {"$ref": "#/$defs/default"}, "enum": {"$ref": "#/$defs/enum"}},
        "patternProperties": {"const": {"$ref": "#/$defs/const"}, "example": {"$ref": "#/$defs/example"}},
        "$defs": {
            "default": {"$ref": "#/$defs/const"}, "enum": {}, "const": {}, "example": {}
        }
    });
    write(path, "names.schema.json", &schema.to_string());
    // The two maps of the first loop that belong to a schema.
    let object = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "properties": properties,
        "patternProperties": patterns,
        "components": {"schemas": document["components"]["schemas"]},
    });
    write(path, "object.schema.json", &object.to_string());
    let revision = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &revision]), 0);
    let targets = |index: usize| -> BTreeSet<String> {
        RESERVED_NAMES
            .iter()
            .map(|name| format!("#/components/schemas/T{index}-{name}"))
            .collect()
    };
    assert_eq!(resolved(&data, "#/paths/~1a/get"), targets(0));
    for name in RESERVED_NAMES {
        for (index, category) in [(1, "responses"), (2, "headers")] {
            assert_eq!(
                resolved(&data, &format!("#/components/{category}/{name}")),
                BTreeSet::from([format!("#/components/schemas/T{index}-{name}")])
            );
        }
    }
    let root = |file: &str| -> BTreeSet<String> {
        let record = inventory(&data)
            .iter()
            .find(|record| record["id"]["path"] == file && record["id"]["locator"] == "#")
            .expect("schema root");
        record["references"]
            .as_array()
            .unwrap()
            .iter()
            .map(|reference| reference["declared"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(root("object.schema.json"), &targets(3) | &targets(4));
    assert_eq!(
        root("names.schema.json"),
        RESERVED_NAMES
            .iter()
            .map(|name| format!("#/$defs/{name}"))
            .collect()
    );
    assert_eq!(
        resolved(&data, "#/$defs/default"),
        BTreeSet::from(["#/$defs/const".to_owned()])
    );
}

#[trace("FR-271-AC-4")]
#[test]
fn literal_data_adds_no_reference_and_a_fragment_of_names_is_followed() {
    let repo = repository();
    let path = repo.path();
    let literal = json!({"$ref": "nowhere.json"});
    let document = json!({
        "openapi": "3.1.0",
        "info": {"title": "API", "version": "1"},
        "paths": {"/a": {"get": {"responses": {"200": {
            "description": "d",
            "content": {"a/b": {
                "example": literal,
                "examples": {"one": {"value": literal}},
                "schema": {"$ref": "names.yaml#/default"}
            }}
        }}}}},
        "components": {
            "examples": {"two": {"value": literal}},
            "schemas": {"S": {
                "default": literal, "example": literal, "enum": [literal], "const": literal,
                "examples": [literal]
            }}
        }
    });
    write(path, "openapi.json", &document.to_string());
    write(
        path,
        "names.yaml",
        "default: {$ref: '#/enum'}\nenum: {$ref: 'other.yaml'}\n",
    );
    write(path, "other.yaml", "type: string\n");
    let revision = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &revision]), 0);
    let operation = by_locator(&data, "#/paths/~1a/get");
    assert_eq!(
        operation["references"].as_array().unwrap().len(),
        1,
        "{operation}"
    );
    assert_eq!(resolved(&data, "#/components/schemas/S"), BTreeSet::new());
    let names = inventory(&data)
        .iter()
        .find(|record| record["id"]["path"] == "names.yaml")
        .expect("the fragment is read");
    let declared: Vec<_> = names["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reference| reference["declared"].as_str().unwrap())
        .collect();
    assert_eq!(declared, ["#/enum", "other.yaml"]);
}

/// An `OpenAPI` document in which operations and schemas name each other
/// without `$ref`.
fn named_references(target: &str, kind: &str) -> Value {
    let link = |members: Value| json!({"responses": {"200": {"description": "d", "links": {"default": members}}}});
    json!({
        "openapi": "3.1.0",
        "info": {"title": "API", "version": "1"},
        "paths": {
            "/target": {"get": {"operationId": "read", "summary": target, "responses": {}}},
            "/by-id": {"get": link(json!({"operationId": "read", "parameters": {"operationRef": "nowhere.yaml"}}))},
            "/by-ref": {"get": link(json!({"operationRef": "#/paths/~1target/get"}))},
            "/pet": {"get": {"responses": {"200": {"description": "d", "content": {"a/b": {"schema": {
                "oneOf": [{"type": "object"}],
                "discriminator": {"propertyName": "kind", "mapping": {
                    "default": "Dog", "cat": "#/components/schemas/Cat"}}
            }}}}}}}
        },
        "components": {
            "schemas": {"Dog": {"type": kind}, "Cat": {"type": "string"}},
            "links": {"shared": {"operationId": "read"}}
        }
    })
}

/// Provenance: PLAT-2919
#[trace("FR-271-AC-6")]
#[test]
fn links_and_discriminators_are_references() {
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "openapi.json",
        &named_references("one", "string").to_string(),
    );
    let base = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &base]), 0);
    for (locator, declared) in [
        ("#/paths/~1by-id/get", ["read"].as_slice()),
        ("#/paths/~1by-ref/get", ["#/paths/~1target/get"].as_slice()),
        ("#/components/links/shared", ["read"].as_slice()),
        (
            "#/paths/~1pet/get",
            ["#/components/schemas/Cat", "Dog"].as_slice(),
        ),
        ("#/paths/~1target/get", [].as_slice()),
    ] {
        let declared: BTreeSet<String> = declared.iter().map(ToString::to_string).collect();
        assert_eq!(resolved(&data, locator), declared, "{locator}");
    }
    let impact = |head: &str| {
        let data = report(&run(path, "impact", &["--base", &base, "--head", head]), 0);
        data["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|hit| hit["change"] == "affected")
            .map(|hit| hit["id"]["locator"].as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>()
    };
    write(
        path,
        "openapi.json",
        &named_references("two", "string").to_string(),
    );
    let target = impact(&commit(path));
    for locator in [
        "#/paths/~1by-id/get",
        "#/paths/~1by-ref/get",
        "#/components/links/shared",
    ] {
        assert!(target.contains(locator), "{locator}: {target:?}");
    }
    assert!(!target.contains("#/paths/~1pet/get"), "{target:?}");
    write(
        path,
        "openapi.json",
        &named_references("one", "integer").to_string(),
    );
    let schema = impact(&commit(path));
    assert!(schema.contains("#/paths/~1pet/get"), "{schema:?}");
}

/// An API that keeps its paths in files of their own, and a second API with the
/// same `operationId`.
///
/// Provenance: PLAT-2919
#[trace("FR-271-AC-6")]
#[test]
fn a_link_finds_an_operation_in_a_referenced_file_and_in_a_callback() {
    let repo = repository();
    let path = repo.path();
    let link = |name: &str| json!({"responses":{"200":{"description":"x","links":{"next":{"operationId":name}}}}});
    let callback = json!({"responses":{},"callbacks":{"done":{"{$url}":{
        "post":{"operationId":"notify","responses":{}}}}}});
    let api = json!({"openapi":"3.1.0","info":{"title":"Orders","version":"1"},"paths":{
        "/orders":{"$ref":"./paths/orders.json"},
        "/jobs":{"post":callback},
        "/first":{"get":link("read")},
        "/second":{"get":link("notify")}}});
    write(path, "openapi.json", &api.to_string());
    let orders = |text: &str| {
        json!({"get":{"operationId":"read","summary":text,"responses":{}}}).to_string()
    };
    write(path, "paths/orders.json", &orders("one"));
    let alone = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &alone]), 0);
    for (locator, name) in [
        ("#/paths/~1first/get", "read"),
        ("#/paths/~1second/get", "notify"),
    ] {
        assert_eq!(
            resolved(&data, locator),
            BTreeSet::from([name.to_owned()]),
            "{locator}"
        );
    }
    let other = json!({"openapi":"3.1.0","info":{"title":"Other","version":"1"},"paths":{
        "/other":{"get":{"operationId":"read","responses":{}}}}});
    write(path, "other/openapi.json", &other.to_string());
    let base = commit(path);
    write(path, "paths/orders.json", &orders("two"));
    let head = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 0);
    assert!(
        data["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["change"] == "affected" && hit["id"]["locator"] == "#/paths/~1first/get"),
        "{data}"
    );
}

/// Provenance: PLAT-2919
#[trace("FR-271-AC-6")]
#[test]
fn a_link_or_a_mapping_without_a_target_is_a_gap() {
    let repo = repository();
    let path = repo.path();
    let mut document = named_references("one", "string");
    document["paths"]["/by-id"]["get"]["responses"]["200"]["links"]["default"]["operationId"] =
        json!("absent");
    document["components"]["schemas"]
        .as_object_mut()
        .unwrap()
        .remove("Dog");
    write(path, "openapi.json", &document.to_string());
    let revision = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &revision]), 1);
    let details: Vec<&str> = data["gaps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|gap| gap["code"] == "reference_unresolved")
        .map(|gap| gap["detail"].as_str().unwrap())
        .collect();
    assert_eq!(details.len(), 2, "{data}");
    for name in ["absent", "Dog"] {
        assert!(
            details.iter().any(|detail| detail.contains(name)),
            "{details:?}"
        );
    }
}

/// A contract in a format that is not analysed never reads as covered.
///
/// Provenance: PLAT-2576
#[trace("FR-271-AC-5", "FR-272-AC-10")]
#[test]
fn a_contract_in_a_format_that_is_not_supported_is_a_gap() {
    for (file, source, said) in [
        (
            "events.yaml",
            "asyncapi: 3.0.0\ninfo: {title: Events, version: '1'}\n",
            "AsyncAPI",
        ),
        (
            "orders.json",
            r#"{"swagger":"2.0","info":{"title":"Orders","version":"1"},"paths":{}}"#,
            "Swagger",
        ),
        ("swagger.yaml", "swagger: '2.0'\npaths: {}\n", "Swagger"),
        (
            "old.yaml",
            "$schema: http://json-schema.org/draft-03/schema#\ntype: object\n",
            "draft-03",
        ),
        (
            "own.yaml",
            "$schema: https://example.com/dialect\ntype: object\nproperties: {}\n",
            "example.com",
        ),
        // One member of a schema is enough beside another `$schema`.
        (
            "members.json",
            r#"{"$schema":"https://example.com/dialect","properties":{"id":{}}}"#,
            "example.com",
        ),
        (
            "kinds.json",
            r#"{"$schema":"https://example.com/dialect","type":["string","null"]}"#,
            "example.com",
        ),
        (
            "values.json",
            r#"{"$schema":"https://example.com/dialect","enum":["a","b"]}"#,
            "example.com",
        ),
    ] {
        let repo = repository();
        let path = repo.path();
        write(path, "openapi.yaml", &openapi("Same"));
        let base = commit(path);
        write(path, file, source);
        let head = commit(path);
        let named = |data: &Value| {
            data["gaps"].as_array().unwrap().iter().any(|gap| {
                gap["code"] == "source_unavailable"
                    && gap["path"] == file
                    && gap["detail"].as_str().unwrap().contains(said)
            })
        };
        let impact = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
        assert_eq!(impact["complete"], false, "{file}");
        assert_eq!(impact["set_aside"], json!([]), "{file}");
        assert!(named(&impact), "{impact}");
        let contracts = report(&run(path, "contracts", &["--revision", &head]), 1);
        assert!(named(&contracts), "{contracts}");
    }
}

/// Provenance: PLAT-2576
#[trace("FR-271-AC-5")]
#[test]
fn a_schema_is_read_in_yaml_and_without_its_format_member() {
    let repo = repository();
    let path = repo.path();
    let schemas = [
        (
            "order.yaml",
            "$schema: https://json-schema.org/draft/2020-12/schema\ntype: object\n",
        ),
        (
            "plain.yaml",
            "type: object\nproperties:\n  id: {type: KIND}\n",
        ),
        (
            "listed.json",
            r#"{"required":["id"],"properties":{"id":{"type":"KIND"}}}"#,
        ),
        ("named.json", r#"{"definitions":{"Id":{"type":"KIND"}}}"#),
        ("defs.yaml", "$defs:\n  Id: {type: KIND}\n"),
    ];
    // The words of a schema in a file that is none.
    let others = [
        ("settings.json", r#"{"properties":{"color":"KIND"}}"#),
        ("build.yaml", "definitions:\n  steps: [KIND]\n"),
        // The schema of the file for an editor.
        (
            "tsconfig.json",
            r#"{"$schema":"https://json.schemastore.org/tsconfig","compilerOptions":{"target":"KIND"}}"#,
        ),
        (
            "workspace.yaml",
            "$schema: https://moonrepo.dev/schemas/workspace.json\nprojects: [KIND]\n",
        ),
    ];
    let mut revisions = Vec::new();
    for kind in ["string", "integer"] {
        for (file, text) in schemas.iter().chain(&others) {
            write(path, file, &text.replace("KIND", kind));
        }
        write(
            path,
            "order.yaml",
            &format!("{}title: {kind}\n", schemas[0].1),
        );
        revisions.push(commit(path));
    }
    let args = ["--base", &revisions[0], "--head", &revisions[1]];
    let data = report(&run(path, "impact", &args), 0);
    let changed: BTreeSet<&str> = data["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["id"]["path"].as_str().unwrap())
        .collect();
    let expected: BTreeSet<&str> = schemas.iter().map(|(file, _)| *file).collect();
    assert_eq!(changed, expected);
    assert_eq!(
        data["set_aside"],
        json!([
            "build.yaml",
            "settings.json",
            "tsconfig.json",
            "workspace.yaml"
        ])
    );
}

/// Provenance: PLAT-2576
#[trace("FR-271-AC-5")]
#[test]
fn a_file_that_cannot_be_read_leaves_the_inventory_open() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Same"));
    write(path, "broken.yaml", "properties: [\n");
    let revision = commit(path);
    let data = report(&run(path, "contracts", &["--revision", &revision]), 1);
    let gaps = data["gaps"].as_array().unwrap();
    assert!(
        gaps.iter()
            .any(|gap| gap["path"] == "broken.yaml" && gap["code"] == "source_not_analysed"),
        "{data}"
    );
}

/// A schema that cannot be read can depend on the changed one.
///
/// Provenance: PLAT-2576
#[trace("FR-271-AC-5")]
#[test]
fn a_published_schema_that_cannot_be_read_opens_every_comparison() {
    let repo = repository();
    let path = repo.path();
    write(
        path,
        "order.json",
        "{\n  // The order.\n  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n  \"$ref\": \"address.json\"\n}\n",
    );
    let address = |kind: &str| {
        json!({"$schema":"https://json-schema.org/draft/2020-12/schema","type":kind}).to_string()
    };
    write(path, "address.json", &address("string"));
    let base = commit(path);
    write(path, "address.json", &address("object"));
    let head = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
    assert_eq!(data["complete"], false, "{data}");
    assert!(
        gaps_of(&data, "source_unavailable")
            .iter()
            .any(|(_, file)| file == "order.json"),
        "{data}"
    );
}

/// A configuration file with comments is no JSON. It says nothing about a
/// comparison that does not change it.
///
/// Provenance: PLAT-2576
#[trace("FR-271-AC-5", "FR-272-AC-10")]
#[test]
fn a_configuration_file_with_a_comment_matters_only_to_a_change_of_it() {
    let repo = repository();
    let path = repo.path();
    let config = |target: &str| {
        format!(
            "{{\n  // For the editor.\n  \"$schema\": \"https://json.schemastore.org/tsconfig\",\n  \"compilerOptions\": {{\"target\": \"{target}\"}}\n}}\n"
        )
    };
    write(path, "openapi.yaml", &openapi("One"));
    write(path, "tsconfig.json", &config("es2022"));
    let base = commit(path);
    write(path, "openapi.yaml", &openapi("Two"));
    let api = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &api]), 0);
    assert_eq!(data["complete"], true, "{data}");
    assert_eq!(data["gaps"], json!([]), "{data}");
    write(path, "tsconfig.json", &config("es2024"));
    let changed = commit(path);
    let args = ["--base", &api, "--head", &changed];
    let data = report(&run(path, "impact", &args), 1);
    assert_eq!(data["complete"], false, "{data}");
    assert!(
        gaps_of(&data, "source_not_analysed")
            .iter()
            .any(|(_, file)| file == "tsconfig.json"),
        "{data}"
    );
}

/// Provenance: PLAT-2576
#[trace("FR-272-AC-10")]
#[test]
fn criteria_in_a_table_with_other_headings_join_the_code() {
    let repo = repository();
    let path = repo.path();
    let table = "| Nr | Text |\n|---|---|\n| FR-001-AC-1 | Returns an order. |\n";
    write(
        path,
        "spec/FR-001.md",
        &format!("---\nid: FR-001\ntype: FR\n---\n# Order\n\n## Acceptance Criteria\n\n{table}"),
    );
    let source = |value: u8| {
        format!("#[implements(\"FR-001-AC-1\")]\nfn read_order() -> u8 {{ {value} }}\n")
    };
    write(path, "src/lib.rs", &source(1));
    let base = commit(path);
    write(path, "src/lib.rs", &source(2));
    let head = commit(path);
    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    // The requirement links no contract, which is a gap of its own.
    let data = report(&run(path, "impact", &args), 1);
    assert!(!gaps_of(&data, "unlinked_requirement").is_empty(), "{data}");
    assert!(
        data["written"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "ix://example/shop/FR-001"),
        "{data}"
    );
}

/// The sorted `(side, path)` pairs of the gaps with `code`.
fn gaps_of(data: &Value, code: &str) -> Vec<(String, String)> {
    let mut gaps: Vec<_> = data["gaps"]
        .as_array()
        .expect("coverage gaps")
        .iter()
        .filter(|gap| gap["code"] == code)
        .map(|gap| {
            (
                gap["side"].as_str().unwrap_or_default().to_owned(),
                gap["path"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    gaps.sort();
    gaps
}

#[trace("FR-272-AC-7")]
#[test]
fn every_changed_file_that_is_not_analysed_is_named() {
    for name in [
        "src/view.jsx",
        "src/view.mjs",
        "src/Press.kt",
        "src/press.rb",
        "src/Press.swift",
        "src/press.unknown",
        "Makefile",
        "spec/model.py",
    ] {
        let repo = repository();
        let path = repo.path();
        write(path, name, "one\n");
        let base = commit(path);
        write(path, name, "two\n");
        let head = commit(path);
        let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
        assert_eq!(data["complete"], false, "{name}");
        assert_eq!(
            gaps_of(&data, "source_not_analysed"),
            [
                ("base".to_owned(), name.to_owned()),
                ("head".to_owned(), name.to_owned())
            ],
            "{data}"
        );
    }
    // The Quire engine names these itself.
    for name in [
        "src/press.cpp",
        "src/press.cc",
        "src/press.h",
        "src/press.hpp",
        "src/press.ts",
    ] {
        let repo = repository();
        let path = repo.path();
        write(path, name, "one\n");
        let base = commit(path);
        write(path, name, "two\n");
        let head = commit(path);
        let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
        assert!(
            gaps_of(&data, "trace_incomplete")
                .iter()
                .any(|(_, path)| path == name),
            "{data}"
        );
    }
}

#[trace("FR-272-AC-7")]
#[test]
fn changed_links_and_unreadable_sources_are_named() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Same"));
    let base = commit(path);
    std::os::unix::fs::symlink("openapi.yaml", path.join("linked.yaml")).expect("symlink");
    std::os::unix::fs::symlink("docs", path.join("link.png")).expect("symlink");
    fs::write(path.join("latin.json"), [b'"', 0xff, b'"']).expect("write bytes");
    write(
        path,
        "large.yaml",
        &format!("a: {}\n", "x".repeat(1024 * 1024)),
    );
    let head = commit(path);
    let data = report(&run(path, "impact", &["--base", &base, "--head", &head]), 1);
    assert_eq!(
        gaps_of(&data, "source_not_analysed"),
        ["large.yaml", "latin.json", "link.png", "linked.yaml"]
            .map(|name| ("head".to_owned(), name.to_owned())),
        "{data}"
    );
    assert_eq!(data["set_aside"], json!([]));
}

#[trace("FR-272-AC-8")]
#[test]
fn files_that_carry_no_contract_and_no_trace_are_set_aside_and_counted() {
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Same"));
    let base = commit(path);
    let files = ["Cargo.lock", "README.md", "docs/press.png", "settings.json"];
    for name in files {
        write(path, name, "{}\n");
    }
    let head = commit(path);
    let args = ["--base", base.as_str(), "--head", head.as_str()];
    let data = report(&run(path, "impact", &args), 0);
    assert_eq!(data["complete"], true);
    assert_eq!(data["set_aside"], json!(files));
    let summary = |args: &[&str]| {
        let output = run(path, "impact", &[args, &["--markdown"]].concat());
        assert_eq!(output.status.code(), Some(0));
        String::from_utf8(output.stdout).expect("UTF-8 summary")
    };
    let with = summary(&args);
    assert!(with.contains("Coverage: complete"), "{with}");
    assert!(with.contains("a trace marker: 4"), "{with}");
    let without = summary(&["--base", &head, "--head", &head]);
    assert!(!without.contains("set aside"), "{without}");
}

fn linked_requirement(id: &str, targets: &[&str]) -> String {
    let links = targets
        .iter()
        .map(|target| format!("  - {{target: '{target}', type: depends_on}}\n"))
        .collect::<Vec<_>>()
        .concat();
    format!("---\nid: {id}\ntype: FR\nrelationships:\n{links}---\n# {id}\n")
}

/// The side and written path of each unresolved-link gap that names `target`.
fn broken_links(data: &Value, target: &str) -> Vec<(String, String)> {
    data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .filter(|gap| {
            gap["code"] == "written_link_unresolved"
                && gap["detail"] == format!("depends_on {target}")
        })
        .map(|gap| {
            (
                gap["side"].as_str().expect("side").to_owned(),
                gap["path"].as_str().expect("path").to_owned(),
            )
        })
        .collect()
}

#[trace("FR-272-AC-12")]
#[test]
fn a_link_to_an_endpoint_that_does_not_exist_is_a_gap_on_that_side() {
    const LISTED: &str = "ix://example/shop/openapi.yaml#/paths/~1orders/get";
    const MISSPELLED: &str = "ix://example/shop/openapi.yaml#/paths/~1order/get";
    let elsewhere = [
        "ix://example/other/openapi.yaml#/paths/~1gone/get",
        "ix://example/shop/spec/notes.md#scope",
        "ix://example/shop/retention-control",
    ];
    let repo = repository();
    let path = repo.path();
    write(path, "openapi.yaml", &openapi("Read orders"));
    write(
        path,
        "spec/notes.md",
        &record("control", "retention-control", "# Notes\n"),
    );
    write(
        path,
        "spec/listed.md",
        &linked_requirement("FR-001", &[LISTED]),
    );
    write(
        path,
        "spec/unrelated.md",
        &linked_requirement("FR-003", &elsewhere),
    );
    let valid = commit(path);
    write(path, "logo.png", "one");
    let still_valid = commit(path);
    write(
        path,
        "spec/misspelled.md",
        &linked_requirement("FR-002", &[MISSPELLED]),
    );
    let misspelled = commit(path);
    write(path, "openapi.yaml", &openapi("List orders"));
    let edited = commit(path);
    write(
        path,
        "openapi.yaml",
        &openapi("List orders").replace("  /orders:", "  /purchases:"),
    );
    let removed = commit(path);
    let compare = |base: &str, head: &str, code: i32| {
        let args = [
            "--namespace",
            "example/shop",
            "--base",
            base,
            "--head",
            head,
        ];
        let data = report(&run(path, "impact", &args), code);
        for target in elsewhere {
            assert_eq!(broken_links(&data, target), [], "{data}");
        }
        data
    };
    let on = |side: &str, file: &str| (side.to_owned(), file.to_owned());

    let data = compare(&valid, &still_valid, 0);
    assert_eq!(data["gaps"], json!([]), "{data}");

    // The change edits the endpoint that the misspelled link does not reach.
    let data = compare(&misspelled, &edited, 1);
    assert_eq!(data["complete"], false, "{data}");
    assert_eq!(
        broken_links(&data, MISSPELLED),
        [
            on("base", "spec/misspelled.md"),
            on("head", "spec/misspelled.md")
        ],
        "{data}"
    );
    assert_eq!(broken_links(&data, LISTED), [], "{data}");

    let data = compare(&edited, &removed, 1);
    assert_eq!(
        broken_links(&data, LISTED),
        [on("head", "spec/listed.md")],
        "{data}"
    );

    let data = compare(&removed, &edited, 1);
    assert_eq!(
        broken_links(&data, LISTED),
        [on("base", "spec/listed.md")],
        "{data}"
    );
}

#[trace("FR-272-AC-12")]
#[test]
fn a_misspelled_own_target_is_a_gap_and_a_record_that_is_not_analysed_is_none() {
    const FOLLOWED: [&str; 2] = [
        "ix://example/shop/orders-endpoint",
        "ix://example/shop/retention-control",
    ];
    // Not followed, so these stand in a requirement that no change reaches.
    const NOT_FOLLOWED: [&str; 2] = ["FR-001-AC-1", "ix://example/other/order-endpoint"];
    const BROKEN: [&str; 4] = [
        "ix://example/shop/order-endpoint",
        "order-endpoint",
        "ix://example/shop/openapi.YAML#/paths/~1orders/get",
        "ix://example/shop/openapi.yaml/paths/~1orders/get",
    ];
    let repo = repository();
    let path = repo.path();
    let endpoint = |title: &str| record("api_endpoint", "orders-endpoint", title);
    write(path, "openapi.yaml", &openapi("Read orders"));
    write(path, "spec/endpoint.md", &endpoint("# Orders\n"));
    write(
        path,
        "spec/control.md",
        &record("control", "retention-control", "# Retention\n"),
    );
    write(
        path,
        "spec/named.md",
        &format!(
            "{}\n## Acceptance Criteria\n\n| ID | Criteria |\n| --- | --- |\n\
             | FR-001-AC-1 | Orders are read. |\n",
            linked_requirement("FR-001", &FOLLOWED)
        ),
    );
    write(
        path,
        "spec/aside.md",
        &linked_requirement("FR-003", &NOT_FOLLOWED),
    );
    let base = commit(path);
    write(path, "spec/endpoint.md", &endpoint("# Order list\n"));
    let named = commit(path);
    write(
        path,
        "spec/broken.md",
        &linked_requirement("FR-002", &BROKEN),
    );
    let broken = commit(path);
    write(path, "spec/endpoint.md", &endpoint("# All orders\n"));
    let edited = commit(path);
    let compare = |base: &str, head: &str, code: i32| {
        let args = [
            "--namespace",
            "example/shop",
            "--base",
            base,
            "--head",
            head,
        ];
        report(&run(path, "impact", &args), code)
    };

    let data = compare(&base, &named, 0);
    assert_eq!(data["complete"], true, "{data}");
    assert_eq!(data["gaps"], json!([]), "{data}");

    let data = compare(&broken, &edited, 1);
    assert_eq!(data["complete"], false, "{data}");
    for target in BROKEN {
        assert_eq!(
            broken_links(&data, target),
            [
                ("base".to_owned(), "spec/broken.md".to_owned()),
                ("head".to_owned(), "spec/broken.md".to_owned())
            ],
            "{target}: {data}"
        );
    }
    for target in FOLLOWED.into_iter().chain(NOT_FOLLOWED) {
        assert_eq!(broken_links(&data, target), [], "{target}: {data}");
    }
}

#[trace("FR-272-AC-12")]
#[test]
fn an_address_resolves_by_its_last_segment() {
    const CORRECT: &str = "ix://example/shop/spec/api/orders-endpoint";
    const MISSPELLED: &str = "ix://example/shop/spec/api/order-endpoint";
    let repo = repository();
    let path = repo.path();
    let endpoint = |title: &str| record("api_endpoint", "orders-endpoint", title);
    write(path, "spec/api/endpoint.md", &endpoint("# Read orders\n"));
    write(
        path,
        "spec/functional/FR-001.md",
        &linked_requirement("FR-001", &[CORRECT]),
    );
    write(
        path,
        "spec/functional/FR-002.md",
        &linked_requirement("FR-002", &[MISSPELLED]),
    );
    let base = commit(path);
    write(path, "spec/api/endpoint.md", &endpoint("# List orders\n"));
    let head = commit(path);

    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    let data = report(&run(path, "impact", &args), 1);
    let reached = data["written"]
        .as_array()
        .expect("written impact")
        .iter()
        .any(|hit| hit["id"] == "ix://example/shop/FR-001");
    assert!(reached, "{data}");
    assert_eq!(broken_links(&data, CORRECT), [], "{data}");
    assert_eq!(
        broken_links(&data, MISSPELLED),
        [
            ("base".to_owned(), "spec/functional/FR-002.md".to_owned()),
            ("head".to_owned(), "spec/functional/FR-002.md".to_owned())
        ],
        "{data}"
    );
}

/// A requirement, three C++ marks that bind and one inside a body that does not,
/// with a commit that changes every marked function.
fn marked_cpp_change(path: &Path) -> (String, String) {
    write(
        path,
        "spec/functional/FR-001-pump.md",
        "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n| --- | --- | --- |\n\
         | FR-001-AC-1 | The pump stops. | Test |\n\
         | FR-001-AC-2 | The pump starts. | Test |\n\
         | FR-001-AC-3 | The pump drains. | Test |\n\
         | FR-001-AC-4 | The pump primes. | Test |\n",
    );
    let sources = [
        (
            "src/pump.cpp",
            "IX_IMPLEMENTS(\"FR-001-AC-1\");\nint pump_stop(int rpm) {\n  return rpm >= 1;\n}\n",
        ),
        (
            "include/pump.hpp",
            "#pragma once\nnamespace plant {\nclass PUMP_API Pump {\n public:\n  \
             IX_IMPLEMENTS(\"FR-001-AC-2\");\n  int start(int rpm) {\n    return rpm >= 2;\n  }\n\
             };\n}  // namespace plant\n",
        ),
        (
            "include/drain.h",
            "#pragma once\nIX_IMPLEMENTS(\"FR-001-AC-3\");\n\
             static inline int pump_drain(int rpm) {\n  return rpm >= 3;\n}\n",
        ),
        (
            "src/prime.cpp",
            "int pump_prime(int rpm) {\n  IX_IMPLEMENTS(\"FR-001-AC-4\");\n  return rpm >= 4;\n}\n",
        ),
    ];
    for (file, source) in sources {
        write(path, file, source);
    }
    let base = commit(path);
    for (file, source) in sources {
        write(path, file, &source.replace(">=", ">"));
    }
    (base, commit(path))
}

#[trace("FR-272-AC-13")]
#[test]
fn a_changed_cpp_function_reports_the_requirement_that_the_matrix_binds() {
    let scratch = tempdir().expect("scratch folder");
    let ix_home = crate::tc_catalog_command::install_defaults(&scratch.path().join("home"));
    let repo = repository();
    let path = repo.path();
    let (base, head) = marked_cpp_change(path);

    let matrix = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(path)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .arg("matrix")
        .output()
        .expect("run the matrix");
    let matrix = String::from_utf8(matrix.stdout).expect("UTF-8 matrix");

    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    let data = report(&run_with_home(&ix_home, path, "impact", &args), 1);
    let reasons: Vec<&str> = data["written"]
        .as_array()
        .expect("written impact")
        .iter()
        .filter(|hit| hit["id"] == "ix://example/shop/FR-001")
        .filter_map(|hit| hit["reason"].as_str())
        .collect();
    for (criterion, file) in [
        ("FR-001-AC-1", "src/pump.cpp"),
        ("FR-001-AC-2", "include/pump.hpp"),
        ("FR-001-AC-3", "include/drain.h"),
    ] {
        assert!(
            matrix.contains(&format!("- {criterion}: {file} (")),
            "{matrix}"
        );
        assert!(
            reasons.iter().any(|reason| reason.starts_with(file)
                && reason.ends_with(&format!("implements {criterion}"))),
            "{data}"
        );
    }
    assert!(!matrix.contains("- FR-001-AC-4: src/prime.cpp"), "{matrix}");
    // Each trace finding, as its path and its JSON.
    let findings: Vec<(String, String)> = data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .filter(|gap| gap["code"] == "trace_incomplete")
        .map(|gap| {
            (
                gap["path"].as_str().expect("path").to_owned(),
                gap["detail"].as_str().expect("detail").to_owned(),
            )
        })
        .collect();
    let found = |path: &str, part: &str| {
        findings
            .iter()
            .any(|(file, detail)| file == path && detail.contains(part))
    };
    assert!(found("src/prime.cpp", "unlinked_symbol"), "{data}");
    for (file, symbol) in [
        ("src/pump.cpp", "pump_stop"),
        ("include/pump.hpp", "plant.Pump.start"),
        ("include/drain.h", "pump_drain"),
    ] {
        assert!(!found(file, &format!("\"{symbol}\"")), "{data}");
        assert!(!found(file, "non_binding_marker"), "{data}");
    }
}

/// One marked function in each of `files`, then a change of each. The head
/// adds an ignore file that the base does not have.
fn commit_marked_pumps(path: &Path, files: &[&str]) -> (String, String) {
    let requirement = "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
         ## Acceptance Criteria\n\n\
         | ID | Criteria | Verification |\n| --- | --- | --- |\n\
         | FR-001-AC-1 | The pump stops. | Test |\n";
    write(path, "spec/functional/FR-001-pump.md", requirement);
    write(path, "sub/spec/functional/FR-001-pump.md", requirement);
    let marked = |value: u8| {
        format!("IX_IMPLEMENTS(\"FR-001-AC-1\");\nint pump_stop() {{\n  return {value};\n}}\n")
    };
    for file in files {
        write(path, file, &marked(1));
    }
    // Git tracks the files that the ignore files name.
    git(path, &["add", "--all"]);
    write(path, ".gitignore", "build/\n");
    write(path, "src/gen/.gitignore", "pump.cpp\n");
    let base = commit(path);
    for file in files {
        write(path, file, &marked(2));
    }
    write(path, "lib/.gitignore", "pump.cpp\n");
    let head = commit(path);
    (base, head)
}

/// The sides that have a trace gap for `file` whose detail says `why`.
fn trace_gap_sides<'a>(gaps: &'a [Value], file: &str, why: &str) -> BTreeSet<&'a str> {
    gaps.iter()
        .filter(|gap| {
            gap["code"] == "trace_incomplete"
                && gap["path"] == file
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains(why))
        })
        .filter_map(|gap| gap["side"].as_str())
        .collect()
}

#[trace("FR-272-AC-13")]
#[test]
fn a_marked_file_outside_the_matrix_scope_reports_no_requirement() {
    const IN_SCOPE: &str = "src/pump.cpp";
    const EXCLUDED: &str = "tests/fixtures/pump.cpp";
    const NESTED: &str = "sub/src/pump.cpp";
    const HIDDEN: &str = ".tools/pump.cpp";
    const IGNORED: &str = "build/pump.cpp";
    const IGNORED_BELOW: &str = "src/gen/pump.cpp";
    // Ignored from the head revision on.
    const IGNORED_LATER: &str = "lib/pump.cpp";
    const FILES: [&str; 7] = [
        IN_SCOPE,
        EXCLUDED,
        NESTED,
        HIDDEN,
        IGNORED,
        IGNORED_BELOW,
        IGNORED_LATER,
    ];
    let scratch = tempdir().expect("scratch folder");
    let ix_home = crate::tc_catalog_command::install_defaults(&scratch.path().join("home"));
    let repo = repository();
    let path = repo.path();
    let (base, head) = commit_marked_pumps(path, &FILES);

    let matrix = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .current_dir(path)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .arg("matrix")
        .output()
        .expect("run the matrix");
    let matrix = String::from_utf8(matrix.stdout).expect("UTF-8 matrix");
    assert!(
        matrix.contains(&format!("- FR-001-AC-1: {IN_SCOPE} (")),
        "{matrix}"
    );
    for file in [EXCLUDED, HIDDEN, IGNORED, IGNORED_BELOW, IGNORED_LATER] {
        assert!(!matrix.contains(file), "{file}: {matrix}");
    }
    assert!(
        !matrix.contains(&format!("FR-001-AC-1: {NESTED}")),
        "{matrix}"
    );

    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    let data = report(&run_with_home(&ix_home, path, "impact", &args), 1);
    let implementing: BTreeSet<(&str, &str)> = data["written"]
        .as_array()
        .expect("written impact")
        .iter()
        .filter_map(|hit| Some((hit["site"]["side"].as_str()?, hit["reason"].as_str()?)))
        .filter(|(_, reason)| reason.ends_with("implements FR-001-AC-1"))
        .filter_map(|(side, reason)| Some((side, reason.split(':').next()?)))
        .collect();
    assert_eq!(
        implementing,
        BTreeSet::from([
            ("base", IN_SCOPE),
            ("head", IN_SCOPE),
            ("base", IGNORED_LATER)
        ]),
        "{data}"
    );
    let gaps = data["gaps"].as_array().expect("gaps");
    let both = BTreeSet::from(["base", "head"]);
    for (file, why) in [
        (EXCLUDED, "source_exclude"),
        (NESTED, "nested project"),
        (HIDDEN, "hidden path"),
        (IGNORED, "ignore file"),
        (IGNORED_BELOW, "ignore file"),
    ] {
        assert_eq!(trace_gap_sides(gaps, file, why), both, "{file}: {data}");
    }
    assert_eq!(
        trace_gap_sides(gaps, IGNORED_LATER, "ignore file"),
        BTreeSet::from(["head"]),
        "{data}"
    );
    assert!(!gaps.iter().any(|gap| gap["path"] == IN_SCOPE), "{data}");
}

#[trace("FR-272-AC-14")]
#[test]
fn a_changed_test_reports_the_requirement_that_it_verifies() {
    let scratch = tempdir().expect("scratch folder");
    let ix_home = crate::tc_catalog_command::install_defaults(&scratch.path().join("home"));
    let repo = repository();
    let path = repo.path();
    for (file, id, criterion) in [
        ("spec/functional/FR-001.md", "FR-001", "FR-001-AC-1"),
        ("spec/functional/FR-002.md", "FR-002", "FR-002-AC-1"),
        ("spec/functional/FR-003.md", "FR-003", "FR-003-AC-1"),
    ] {
        let requirement = format!(
            "---\nid: {id}\ntitle: Brake\ntype: FR\n---\n\n# {id}: Brake\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | {criterion} | The brake closes. | Test |\n"
        );
        write(path, file, &requirement);
    }
    let member = |limit: u8| {
        format!(
            "class Brake {{\npublic:\n    IX_IMPLEMENTS(\"FR-001-AC-1\");\n    \
             bool closes(int rpm) const {{ return rpm >= {limit}; }}\n}};\n"
        )
    };
    let cpp_test = |rpm: u8| {
        format!(
            "#include <gtest/gtest.h>\n\nIX_TRACE(\"FR-002-AC-1\");\n\
             TEST(Brake, ClosesAboveTheLimit) {{\n  EXPECT_TRUE(Brake().closes({rpm}));\n}}\n"
        )
    };
    let rust_test = |rpm: u8| {
        format!(
            "#[trace(\"FR-003-AC-1\")]\n#[test]\nfn closes_the_brake() {{\n    \
             assert!(closes({rpm}));\n}}\n"
        )
    };
    let write_sources = |value: u8| {
        write(path, "src/brake.hpp", &member(value));
        write(path, "tests/brake_test.cpp", &cpp_test(value));
        write(path, "tests/brake.rs", &rust_test(value));
    };
    write_sources(19);
    let base = commit(path);
    write_sources(18);
    let head = commit(path);

    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    let output = run_with_home(&ix_home, path, "impact", &args);
    let data: Value = serde_json::from_slice(&output.stdout).expect("a report");
    for (requirement, path, verb) in [
        ("FR-001", "src/brake.hpp", "implements FR-001-AC-1"),
        ("FR-002", "tests/brake_test.cpp", "verifies FR-002-AC-1"),
        ("FR-003", "tests/brake.rs", "verifies FR-003-AC-1"),
    ] {
        let sides: BTreeSet<&str> = data["written"]
            .as_array()
            .expect("written impact")
            .iter()
            .filter(|hit| {
                hit["id"] == format!("ix://example/shop/{requirement}")
                    && hit["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.starts_with(path) && reason.ends_with(verb))
            })
            .filter_map(|hit| hit["site"]["side"].as_str())
            .collect();
        assert_eq!(
            sides,
            BTreeSet::from(["base", "head"]),
            "{requirement}: {data}"
        );
    }
}

#[trace("FR-272-AC-13")]
#[test]
fn a_changed_source_without_a_traceability_model_is_a_gap() {
    let home = tempdir().expect("empty module home");
    let repo = repository();
    let path = repo.path();
    write(path, "src/lib.rs", "fn read_order() -> u8 { 1 }\n");
    let base = commit(path);
    write(path, "src/lib.rs", "fn read_order() -> u8 { 2 }\n");
    let head = commit(path);
    let args = ["--base", base.as_str(), "--head", head.as_str()];
    let data = report(&run_with_home(home.path(), path, "impact", &args), 1);
    assert!(
        data["gaps"].as_array().expect("gaps").iter().any(|gap| {
            gap["code"] == "trace_incomplete"
                && gap["path"] == "src/lib.rs"
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains("traceability"))
        }),
        "{data}"
    );
}

/// The language forms of a trace mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkForm {
    Rust,
    CppTest,
    CppMember,
    /// A Unity test whose `RUN_TEST` stands in another changed file.
    Unity,
    /// The same, with the runner outside the change.
    UnityRunnerUnchanged,
}

/// The state of the id that a mark names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkState {
    Present,
    RemovedAtHead,
    Respelled,
    OtherRepository,
}

/// One row: a mark of one kind, in one form, naming an id in one state. Each
/// row has its own requirement and files.
#[derive(Debug, Clone, Copy)]
struct MarkRow {
    verifies: bool,
    form: MarkForm,
    state: MarkState,
    number: usize,
}

impl MarkRow {
    /// Every combination can be written, so none is left out.
    fn all() -> Vec<Self> {
        use MarkForm::{CppMember, CppTest, Rust, Unity, UnityRunnerUnchanged};
        use MarkState::{OtherRepository, Present, RemovedAtHead, Respelled};
        let mut rows = Vec::new();
        for verifies in [false, true] {
            for form in [Rust, CppTest, CppMember, Unity, UnityRunnerUnchanged] {
                for state in [Present, RemovedAtHead, Respelled, OtherRepository] {
                    let number = rows.len() + 1;
                    rows.push(Self {
                        verifies,
                        form,
                        state,
                        number,
                    });
                }
            }
        }
        rows
    }

    fn id(self) -> String {
        let number = self.number;
        match self.state {
            MarkState::Present | MarkState::RemovedAtHead => format!("FR-{number:03}-AC-1"),
            // The Rust `implements` form reads hyphenated ids only, so an
            // underscore spelling is no implements mark.
            MarkState::Respelled if self.form == MarkForm::Rust && self.verifies => {
                format!("FR_{number:03}_AC_1")
            }
            MarkState::Respelled => format!("fr-{number:03}-ac-1"),
            MarkState::OtherRepository => format!("FSpec-FR-{number:03}-AC-1"),
        }
    }

    /// The source that carries the mark.
    fn path(self) -> String {
        let number = self.number;
        match self.form {
            MarkForm::Rust if self.verifies => format!("tests/row{number}.rs"),
            MarkForm::Rust => format!("src/row{number}.rs"),
            MarkForm::CppTest => format!("tests/row{number}_test.cpp"),
            MarkForm::CppMember => format!("src/row{number}.hpp"),
            MarkForm::Unity | MarkForm::UnityRunnerUnchanged => {
                format!("tests/row{number}_test.c")
            }
        }
    }

    /// Whether the mark binds its relation where it stands.
    fn binds(self) -> bool {
        match self.form {
            // `quoin matrix` reads a Unity file alone, where the function is
            // production code; with the runner in the change it is a test.
            MarkForm::Rust | MarkForm::Unity => true,
            MarkForm::CppTest => self.verifies,
            // A test tag does not bind on production code.
            MarkForm::CppMember | MarkForm::UnityRunnerUnchanged => !self.verifies,
        }
    }

    fn write_sources(self, repo: &Path, value: u8) {
        let (number, id) = (self.number, self.id());
        let c_mark = if self.verifies {
            "IX_TRACE"
        } else {
            "IX_IMPLEMENTS"
        };
        let source = match self.form {
            MarkForm::Rust if self.verifies => format!(
                "#[trace(\"{id}\")]\n#[test]\nfn row{number}() {{\n    \
                 assert_eq!({value}, {value});\n}}\n"
            ),
            MarkForm::Rust => {
                format!("#[implements(\"{id}\")]\nfn row{number}() -> u8 {{\n    {value}\n}}\n")
            }
            MarkForm::CppTest => format!(
                "#include <gtest/gtest.h>\n\n{c_mark}(\"{id}\");\n\
                 TEST(Row{number}, Holds) {{\n  EXPECT_EQ({value}, {value});\n}}\n"
            ),
            MarkForm::CppMember => format!(
                "class Row{number} {{\npublic:\n    {c_mark}(\"{id}\");\n    \
                 int get() const {{ return {value}; }}\n}};\n"
            ),
            MarkForm::Unity | MarkForm::UnityRunnerUnchanged => {
                let runner = if self.form == MarkForm::Unity {
                    value
                } else {
                    0
                };
                write(
                    repo,
                    &format!("tests/row{number}_runner.c"),
                    &format!(
                        "#include \"unity.h\"\n\nvoid test_row{number}(void);\n\n\
                         int main(void) {{\n  UNITY_BEGIN();\n  RUN_TEST(test_row{number});\n  \
                         return UNITY_END() + {runner};\n}}\n"
                    ),
                );
                format!(
                    "#include \"unity.h\"\n\n{c_mark}(\"{id}\");\n\
                     void test_row{number}(void) {{\n  TEST_ASSERT_EQUAL_INT({value}, {value});\n}}\n"
                )
            }
        };
        write(repo, &self.path(), &source);
    }

    fn write_requirement(self, repo: &Path, head: bool) {
        let removed = head && self.state == MarkState::RemovedAtHead;
        write_row_requirement(repo, self.number, if removed { 2 } else { 1 });
    }

    /// Whether the report names the requirement for this mark on `side`.
    fn is_named(self, data: &Value, side: &str) -> bool {
        let verb = if self.verifies {
            "verifies"
        } else {
            "implements"
        };
        let (path, id) = (self.path(), self.id());
        data["written"]
            .as_array()
            .expect("written impact")
            .iter()
            .any(|hit| {
                hit["id"] == format!("ix://example/shop/FR-{:03}", self.number)
                    && hit["site"]["side"] == side
                    && hit["reason"].as_str().is_some_and(|reason| {
                        reason.starts_with(&path) && reason.ends_with(&format!("{verb} {id}"))
                    })
            })
    }

    /// Whether a trace gap of `side` names this mark.
    fn is_gap(self, data: &Value, side: &str) -> bool {
        let (path, id) = (self.path(), self.id());
        data["gaps"].as_array().expect("gaps").iter().any(|gap| {
            gap["code"] == "trace_incomplete"
                && gap["path"] == path.as_str()
                && gap["side"] == side
                && gap["detail"]
                    .as_str()
                    .is_some_and(|detail| detail.contains(&id))
        })
    }
}

/// Write a requirement with one criterion.
fn write_row_requirement(repo: &Path, number: usize, criterion: usize) {
    write(
        repo,
        &format!("spec/functional/FR-{number:03}.md"),
        &format!(
            "---\nid: FR-{number:03}\ntitle: Row\ntype: FR\n---\n\n# FR-{number:03}: Row\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | FR-{number:03}-AC-{criterion} | The row holds. | Test |\n"
        ),
    );
}

/// Sources whose one mark binds to FR-900, beside something that is no mark: it
/// names no id, or it stands in a string, in a body or on another item. `VALUE`
/// is what the change edits.
const NO_MARKS: [(&str, &str); 14] = [
    (
        "src/span_path.rs",
        "#[implements(\"FR-900-AC-1\")]\n#[fastrace::trace(name = \"do\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/span_flag.rs",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(short_name = true)]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/span_text.rs",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(\"load page\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/span_number.rs",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(\"load_v2\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "tests/in_string.rs",
        "#[trace(\"FR-900-AC-1\")]\n#[test]\nfn reads() {\n    \
         let source = \"/// Implements: FR-901-AC-1\";\n    assert_eq!(source.len(), VALUE);\n}\n",
    ),
    (
        "tests/in_body_comment.rs",
        "#[trace(\"FR-900-AC-1\")]\n#[test]\nfn reads() {\n    \
         // Implements: FR-901-AC-1\n    assert_eq!(VALUE, VALUE);\n}\n",
    ),
    (
        "tests/on_inner_item.rs",
        "#[trace(\"FR-900-AC-1\")]\n#[test]\nfn reads() {\n    \
         /// Implements: FR-900-AC-1\n    fn helper() -> u8 {\n        1\n    }\n    \
         assert_eq!(helper(), VALUE);\n}\n",
    ),
    (
        "tests/on_item_above.rs",
        "/// Implements: FR-900-AC-1\nstruct Other;\n\n#[trace(\"FR-900-AC-1\")]\n#[test]\n\
         fn reads() {\n    assert_eq!(VALUE, VALUE);\n}\n",
    ),
    (
        "src/log.ts",
        "export const start = implementing(\"FR-900-AC-1\")((): number => {\n  \
         log.trace(\"request done\");\n  trace(\"request done\");\n  return VALUE;\n});\n",
    ),
    (
        "tests/test_data.py",
        "import pytest\n\n\n@pytest.mark.trace(\"FR-900-AC-1\")\ndef test_reads():\n    \
         assert len(\"Implements: FR 901\") != VALUE\n",
    ),
    (
        "src/text.go",
        "package shop\n\n//ix:implements FR-900-AC-1\nfunc Text() string {\n\t\
         _ = VALUE\n\treturn \"ixtrace.Verifies(t, load)\"\n}\n",
    ),
    (
        "src/Text.java",
        "@Implements(\"FR-900-AC-1\")\nclass Text {\n    @Implements(\"FR-900-AC-1\")\n    String get() {\n        \
         int n = VALUE;\n        return \"@Trace(FR-901-AC-1)\" + n;\n    }\n}\n",
    ),
    (
        "src/Text.cs",
        "[Implements(\"FR-900-AC-1\")]\nclass Text {\n    [Implements(\"FR-900-AC-1\")]\n    string Get() {\n        \
         int n = VALUE;\n        return \"[Trace(FR-901-AC-1)]\" + n;\n    }\n}\n",
    ),
    (
        "src/text.cpp",
        "IX_IMPLEMENTS(\"FR-900-AC-1\");\nint text() {\n  \
         const char* s = \"IX_TRACE(FR-901-AC-1);\";\n  return VALUE + s[0];\n}\n",
    ),
];

/// Sources with a mark that binds nothing where it stands, and its id.
const UNBOUND_MARKS: [(&str, &str, &str); 9] = [
    (
        "src/tagged.rs",
        "FR-901-AC-1",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(\"FR-901-AC-1\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/tagged_respelled.rs",
        "FR_901_AC_1",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(\"FR_901_AC_1\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/tagged_span.rs",
        "FR-901-AC-1",
        "#[implements(\"FR-900-AC-1\")]\n#[fastrace::trace(\"FR-901-AC-1\")]\n\
         pub fn load() -> u8 {\n    VALUE\n}\n",
    ),
    (
        "src/tagged_type.rs",
        "FR_901_AC_1",
        "#[implements(\"FR-900-AC-1\")]\n#[trace(\"FR_901_AC_1\")]\n\
         pub struct Page {\n    text: [u8; VALUE],\n}\n",
    ),
    (
        "tests/doc_line.rs",
        "FR-901-AC-1",
        "/// Implements: FR-901-AC-1\n#[trace(\"FR-900-AC-1\")]\n#[test]\n\
         fn reads() {\n    assert_eq!(VALUE, VALUE);\n}\n",
    ),
    (
        "src/tagged.ts",
        "FR-901-AC-1",
        "export const start = trace(\"FR-901-AC-1\")((): number => {\n  return VALUE;\n});\n",
    ),
    (
        "tests/test_marked.py",
        "FR-901-AC-1",
        "@implements(\"FR-901-AC-1\")\ndef test_reads():\n    assert VALUE\n",
    ),
    (
        "src/helper.go",
        "FR-901-AC-1",
        "package shop\n\n//ix:implements FR-900-AC-1\nfunc check(t *testing.T) int {\n\t\
         ixtrace.Verifies(t, \"FR-901-AC-1\")\n\treturn VALUE\n}\n",
    ),
    (
        "src/Tagged.java",
        "FR-901-AC-1",
        "class Tagged {\n    @Trace(\"FR-901-AC-1\")\n    int get() {\n        \
         return VALUE;\n    }\n}\n",
    ),
];

/// Write the sources of both tables with `value` in them.
fn write_mark_places(repo: &Path, value: u8) {
    let unbound = UNBOUND_MARKS.map(|(path, _, source)| (path, source));
    for (path, source) in NO_MARKS.into_iter().chain(unbound) {
        write(repo, path, &source.replace("VALUE", &value.to_string()));
    }
}

/// What the report says against the two tables.
fn wrong_mark_places(data: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    let gaps = data["gaps"].as_array().expect("gaps");
    let written = data["written"].as_array().expect("written impact");
    for side in ["base", "head"] {
        for (path, _) in NO_MARKS {
            let named = written.iter().any(|hit| {
                hit["id"] == "ix://example/shop/FR-900"
                    && hit["site"]["side"] == side
                    && hit["reason"]
                        .as_str()
                        .is_some_and(|reason| reason.starts_with(path))
            });
            if !named || gaps.iter().any(|gap| gap["path"] == path) {
                wrong.push(format!("{side} {path} is no mark"));
            }
        }
        for (path, id, _) in UNBOUND_MARKS {
            let start = format!("trace mark {id} binds nothing");
            if !gaps.iter().any(|gap| {
                gap["path"] == path
                    && gap["side"] == side
                    && gap["detail"]
                        .as_str()
                        .is_some_and(|detail| detail.starts_with(&start))
            }) {
                wrong.push(format!("{side} {path} {id} binds nothing"));
            }
        }
    }
    wrong
}

#[trace("FR-272-AC-14")]
#[test]
fn every_mark_on_a_changed_symbol_is_named_or_is_a_gap() {
    let scratch = tempdir().expect("scratch folder");
    let ix_home = crate::tc_catalog_command::install_defaults(&scratch.path().join("home"));
    let repo = repository();
    let path = repo.path();
    let rows = MarkRow::all();
    for row in &rows {
        row.write_requirement(path, false);
        row.write_sources(path, 1);
    }
    write_row_requirement(path, 900, 1);
    write_row_requirement(path, 901, 1);
    write_mark_places(path, 1);
    let base = commit(path);
    for row in &rows {
        row.write_requirement(path, true);
        row.write_sources(path, 2);
    }
    write_mark_places(path, 2);
    let head = commit(path);

    let args = [
        "--namespace",
        "example/shop",
        "--base",
        &base,
        "--head",
        &head,
    ];
    let data = report(&run_with_home(&ix_home, path, "impact", &args), 1);
    let mut wrong = wrong_mark_places(&data);
    for row in rows {
        for side in ["base", "head"] {
            let holds_id = match row.state {
                MarkState::Present => true,
                MarkState::RemovedAtHead => side == "base",
                MarkState::Respelled | MarkState::OtherRepository => false,
            };
            let named = holds_id && row.binds();
            if row.is_named(&data, side) != named || (!named && !row.is_gap(&data, side)) {
                wrong.push(format!("{side} {} {row:?}", row.id()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}\n{data}");
}
