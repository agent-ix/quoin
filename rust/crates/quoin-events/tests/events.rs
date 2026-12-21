// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin events` over a real git history (FR-247) and the published
//! workflow engine contract (FR-248).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_trace_rs::trace;
use quoin_events::{Envelope, EventsError, Kind, Request, SCHEMA, compute, event_id};
use serde_json::Value;

fn git(repo: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write(repo: &Path, path: &str, text: &str) {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn record(id: &str, kind: &str, title: &str, extra: &str, body: &str) -> String {
    format!("---\nid: {id}\ntype: {kind}\ntitle: \"{title}\"\n{extra}---\n\n# {title}\n\n{body}\n")
}

fn commit(repo: &Path, message: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
    git(repo, &["rev-parse", "HEAD"])
}

/// A repository with a base commit and a head commit that adds one record,
/// changes a second, deletes a third, edits only the body of a fourth, and
/// adds a Markdown file that is not a record.
fn history() -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    git(repo, &["init", "-q"]);
    write(
        repo,
        "spec/anomalies/AN-001.md",
        &record(
            "AN-001",
            "Anomaly",
            "Crash on save",
            "status: open\nseverity: major\n",
            "Body.",
        ),
    );
    write(
        repo,
        "spec/anomalies/AN-002.md",
        &record(
            "AN-002",
            "Anomaly",
            "Old report",
            "status: closed\n",
            "Body.",
        ),
    );
    write(
        repo,
        "spec/functional/FR-001.md",
        &record("FR-001", "FR", "Save files", "", "First body."),
    );
    let base = commit(repo, "base");
    write(
        repo,
        "spec/anomalies/AN-001.md",
        &record(
            "AN-001",
            "Anomaly",
            "Crash on save",
            "status: assessed\nowner: dana\n",
            "Body.",
        ),
    );
    std::fs::remove_file(repo.join("spec/anomalies/AN-002.md")).unwrap();
    write(
        repo,
        "spec/anomalies/AN-003.md",
        &record(
            "AN-003",
            "Anomaly",
            "Slow export",
            "status: open\n",
            "Body.",
        ),
    );
    write(
        repo,
        "spec/functional/FR-001.md",
        &record("FR-001", "FR", "Save files", "", "Second body."),
    );
    write(repo, "spec/notes.md", "# Notes\n\nNo frontmatter here.\n");
    write(
        repo,
        "docs/AN-009.md",
        &record(
            "AN-009",
            "Anomaly",
            "Outside the scope",
            "status: open\n",
            "Body.",
        ),
    );
    let head = commit(repo, "head");
    (dir, base, head)
}

fn run(repo: &Path, base: &str, head: &str) -> Result<Envelope, EventsError> {
    compute(&Request {
        repo,
        base,
        head,
        scope: "spec",
        repository: Some("acme/widget"),
    })
}

#[test]
#[trace("FR-247-AC-1", "FR-247-AC-3")]
fn created_changed_and_removed_records_each_yield_one_event_in_path_order() {
    let (dir, base, head) = history();
    let envelope = run(dir.path(), &base, &head).unwrap();
    assert_eq!(envelope.schema, SCHEMA);
    assert_eq!(envelope.base, base);
    assert_eq!(envelope.head, head);
    let seen = envelope
        .events
        .iter()
        .map(|event| {
            (
                event.record.path.as_str(),
                event.kind,
                event.record.id.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        seen,
        vec![
            ("spec/anomalies/AN-001.md", Kind::Changed, "AN-001"),
            ("spec/anomalies/AN-002.md", Kind::Removed, "AN-002"),
            ("spec/anomalies/AN-003.md", Kind::Created, "AN-003"),
        ]
    );
    let created = &envelope.events[2];
    assert_eq!(created.record.record_type, "Anomaly");
    assert_eq!(created.record.title, "Slow export");
    assert_eq!(created.changes, Vec::new());
    assert_eq!(envelope.events[1].record.title, "Old report");
}

#[test]
#[trace("FR-247-AC-2")]
fn a_changed_event_lists_exactly_the_differing_fields() {
    let (dir, base, head) = history();
    let envelope = run(dir.path(), &base, &head).unwrap();
    let changed = &envelope.events[0];
    let fields = changed
        .changes
        .iter()
        .map(|change| {
            (
                change.field.as_str(),
                change.before.as_str(),
                change.after.as_str(),
                change.before_present,
                change.after_present,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fields,
        vec![
            ("owner", "", "dana", false, true),
            ("severity", "major", "", true, false),
            ("status", "open", "assessed", true, true),
        ]
    );
}

#[test]
#[trace("FR-247-AC-4")]
fn repeated_runs_are_identical_and_ids_hash_head_path_and_kind() {
    let (dir, base, head) = history();
    let first = serde_json::to_string(&run(dir.path(), &base, &head).unwrap()).unwrap();
    let second = serde_json::to_string(&run(dir.path(), &base, &head).unwrap()).unwrap();
    assert_eq!(first, second);
    let envelope = run(dir.path(), &base, &head).unwrap();
    for event in &envelope.events {
        assert_eq!(event.id, event_id(&head, &event.record.path, event.kind));
        assert_eq!(event.id.len(), 64);
    }
    let ids = envelope
        .events
        .iter()
        .map(|event| event.id.clone())
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), envelope.events.len());
}

#[test]
#[trace("FR-247-AC-5")]
fn an_unresolvable_revision_is_refused() {
    let (dir, base, _) = history();
    let refused = run(dir.path(), &base, "no-such-branch").unwrap_err();
    assert_eq!(
        refused,
        EventsError::UnknownRevision("no-such-branch".to_owned())
    );
    assert_eq!(refused.code(), "events.unknown_revision");
    let option = run(dir.path(), "--all", &base).unwrap_err();
    assert_eq!(option.code(), "events.unknown_revision");
}

#[test]
#[trace("FR-247-AC-5")]
fn a_scope_outside_the_checkout_is_refused() {
    let (dir, base, head) = history();
    for scope in ["../elsewhere", "/etc", ""] {
        let refused = compute(&Request {
            repo: dir.path(),
            base: &base,
            head: &head,
            scope,
            repository: None,
        })
        .unwrap_err();
        assert_eq!(refused.code(), "events.bad_scope", "{scope}");
    }
}

fn contract_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../spec/integration/workflow-engine")
}

fn yaml(name: &str) -> Value {
    let text = std::fs::read_to_string(contract_dir().join(name)).unwrap();
    quoin_yaml::from_str(&text).unwrap()
}

fn json_schema() -> Value {
    let text = std::fs::read_to_string(contract_dir().join("record-events.schema.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
#[trace("FR-247-AC-6")]
fn the_output_validates_against_the_published_schema() {
    let (dir, base, head) = history();
    let envelope = serde_json::to_value(run(dir.path(), &base, &head).unwrap()).unwrap();
    let schema = json_schema();
    let validator = quoin_jsonschema::SchemaValidator::compile_vendored(
        Path::new("record-events.schema.json"),
        &schema,
        &[],
    )
    .unwrap();
    assert!(
        validator.is_valid(&envelope),
        "{:?}",
        validator.errors(&envelope)
    );
    let without_repository = serde_json::to_value(
        compute(&Request {
            repo: dir.path(),
            base: &base,
            head: &head,
            scope: "spec",
            repository: None,
        })
        .unwrap(),
    )
    .unwrap();
    assert!(without_repository.get("repository").is_none());
    assert!(validator.is_valid(&without_repository));
}

/// One named schema: its name, each property with its type, and its required list.
type Shape = (String, Vec<(String, String)>, Vec<String>);

/// Every named schema's properties and required list, from one of the three
/// contract files, so they can be compared.
fn shapes(definitions: &Value) -> Vec<Shape> {
    let mut out = definitions
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, schema)| {
            let properties = schema["properties"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(field, spec)| {
                    let kind = spec
                        .get("type")
                        .and_then(Value::as_str)
                        .map_or_else(|| "ref".to_owned(), str::to_owned);
                    (field.clone(), kind)
                })
                .collect::<Vec<_>>();
            let mut required = schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            required.sort();
            (name.clone(), properties, required)
        })
        .collect::<Vec<_>>();
    out.sort();
    out
}

#[test]
#[trace("FR-248-AC-1", "FR-248-AC-4")]
fn the_openapi_document_declares_the_webhook_and_the_trigger() {
    let openapi = yaml("openapi.yaml");
    assert_eq!(openapi["openapi"], "3.1.0");
    let webhook = &openapi["webhooks"]["recordEvents"]["post"];
    assert_eq!(
        webhook["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/RecordEvents"
    );
    assert!(
        webhook["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |parameter| parameter["name"] == "X-Quoin-Signature" && parameter["in"] == "header"
            )
    );
    let trigger =
        &openapi["paths"]["/repos/{owner}/{repo}/actions/workflows/{workflow}/dispatches"]["post"];
    assert_eq!(trigger["operationId"], "startAgentStep");
    assert_eq!(
        openapi["components"]["securitySchemes"]["githubToken"]["scheme"],
        "bearer"
    );
    assert_eq!(
        openapi["components"]["schemas"]["RecordEvents"]["properties"]["schema"]["const"],
        SCHEMA
    );
    assert_eq!(json_schema()["properties"]["schema"]["const"], SCHEMA);
    assert_eq!(
        yaml("swagger2.yaml")["definitions"]["RecordEvents"]["properties"]["schema"]["enum"][0],
        SCHEMA
    );
}

#[test]
#[trace("FR-248-AC-2")]
fn the_three_contract_files_describe_the_same_envelope() {
    let openapi = yaml("openapi.yaml");
    let swagger = yaml("swagger2.yaml");
    let schema = json_schema();
    let event_names = ["RecordEvents", "RecordEvent", "RecordRef", "FieldChange"];
    let pick = |definitions: &Value| {
        let mut picked = serde_json::Map::new();
        for name in event_names {
            picked.insert(name.to_owned(), definitions[name].clone());
        }
        Value::Object(picked)
    };
    let mut standalone = schema["$defs"].clone();
    standalone["RecordEvents"] = schema.clone();
    let from_openapi = shapes(&pick(&openapi["components"]["schemas"]));
    assert_eq!(from_openapi, shapes(&pick(&swagger["definitions"])));
    assert_eq!(from_openapi, shapes(&pick(&standalone)));
    assert_eq!(
        shapes(&openapi["components"]["schemas"]).len(),
        shapes(&swagger["definitions"]).len()
    );
}

fn forbidden(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if ["oneOf", "anyOf", "allOf"].contains(&key.as_str()) {
                    found.push(format!("{at}/{key}"));
                }
                if key == "type" && child.is_array() {
                    found.push(format!("{at}/type"));
                }
                forbidden(child, &format!("{at}/{key}"), found);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                forbidden(child, &format!("{at}/{index}"), found);
            }
        }
        _ => {}
    }
}

#[test]
#[trace("FR-248-AC-3")]
fn no_contract_schema_uses_a_union() {
    let mut found = Vec::new();
    forbidden(&yaml("openapi.yaml"), "openapi.yaml", &mut found);
    forbidden(&yaml("swagger2.yaml"), "swagger2.yaml", &mut found);
    forbidden(&json_schema(), "record-events.schema.json", &mut found);
    assert!(found.is_empty(), "{found:?}");
}
