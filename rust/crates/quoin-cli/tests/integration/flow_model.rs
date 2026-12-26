// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A model with four data sinks and its data-flow rules, in a repository with
//! one criterion, and the flow report that the Quire engine gives for it.
//!
//! The sinks have the names and the processors of the example streams of sink
//! events, so that those streams are writes to this model.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::Path;

use agent_ix_flow_monitor::{CATEGORIES, KINDS};
use quoin_quire::coverage::Request;
use quoin_quire::{ModuleSelection, ScopeRoot, flow_report};
use serde_json::json;

use crate::monitoring_support::MODULE;

/// The rule about prompts and tool calls.
pub(crate) const RULE: &str = "regulated-prompt-to-uncovered-processor";
/// A rule about connections, which no sink write can check.
pub(crate) const CONNECTION_RULE: &str = "regulated-connection";

const ARCHETYPES: &str = "  - name: data_classification
    frontmatter_schema_ref: schemas/data_classification.json
  - name: connection
    allowed_links:
      carries: [data_classification]
      delivers_to: [data_sink]
  - name: data_sink
    frontmatter_schema_ref: schemas/data_sink.json
    allowed_links:
      carries: [data_classification]
  - name: control
    frontmatter_schema_ref: schemas/control.json
    allowed_links:
      protects: [data_sink]
edge_types:
  carries: {description: the source carries the target, category: traceability}
  delivers_to: {description: the source delivers to the target, category: traceability}
  protects: {description: the source protects the target, category: traceability}
";
const FLOW_RULES: &str = "  flow_rules:
    - name: regulated-prompt-to-uncovered-processor
      subject: [data_sink]
      match:
        - {path: [], field: kind, any_of: [llm_prompt, tool_call]}
        - any_path:
            - - {edge: delivers_to, direction: incoming, to: [connection]}
              - {edge: carries, direction: outgoing, to: [data_classification]}
            - - {edge: carries, direction: outgoing, to: [data_classification]}
          field: regulated_categories
          any_of: [health]
        - {path: [], field: processor_agreement, any_of: [not_covered, unknown]}
      unless_any:
        - {path: [], field: processor_agreement, any_of: [covered]}
        - path:
            - edge: protects
              direction: incoming
              to: [control]
              require:
                - {field: status, none_of: [rejected]}
                - {field: validity_interval, in_effect: true}
          field: safeguards
          any_of: [pseudonymize]
      check: regulated-prompt-to-uncovered-processor
      rationale: Health data goes only to a processor with an agreement.
    - name: sink-facts
      subject: [data_sink]
      match:
        - {path: [], field: processor, present: true}
      unless_any:
        - {path: [], field: id, present: true}
      check: sink-facts
      rationale: The flow report states the processor of each sink.
    - name: regulated-connection
      subject: [connection]
      match:
        - path: [{edge: carries, direction: outgoing, to: [data_classification]}]
          field: regulated_categories
          any_of: [health]
      check: regulated-connection
      rationale: A connection with health data is known.
";
const SINKS: [(&str, &str, &str, &str); 4] = [
    (
        "SINK-ASSIST",
        "llm_prompt",
        "covered",
        "processor: prov-y\n",
    ),
    (
        "SINK-PARTNER",
        "tool_call",
        "covered",
        "processor: ix://acme/p\n",
    ),
    (
        "SINK-CALENDAR",
        "tool_call",
        "not_covered",
        "processor: prov-x\n",
    ),
    ("SINK-WARD-SCREEN", "ui_screen", "not_applicable", ""),
];

/// Add the module and the model to a repository with one criterion.
pub(crate) fn write(repo: &Path) {
    let manifest = MODULE.replace("traceability:\n", &format!("{ARCHETYPES}traceability:\n"));
    fs::write(
        repo.join("manifest.yaml"),
        format!("{manifest}{FLOW_RULES}"),
    )
    .unwrap();
    fs::create_dir(repo.join("schemas")).unwrap();
    let schema = |archetype: &str, properties: serde_json::Value| {
        let schema = json!({ "type": "object", "properties": properties });
        let path = repo.join(format!("schemas/{archetype}.json"));
        fs::write(path, schema.to_string()).unwrap();
    };
    schema(
        "data_classification",
        json!({ "regulated_categories": { "type": "array", "items": { "enum": CATEGORIES } } }),
    );
    schema(
        "data_sink",
        json!({
            "kind": { "enum": KINDS },
            "processor_agreement": { "enum": ["covered", "not_covered", "not_applicable", "unknown"] },
            "processor": { "type": "string" },
        }),
    );
    document(
        repo,
        "CLASS-HEALTH",
        "data_classification",
        "regulated_categories: [health]\n",
    );
    schema(
        "control",
        json!({
            "status": { "type": "string" },
            "validity_interval": { "type": "object" },
            "safeguards": { "type": "array", "items": { "enum": ["pseudonymize"] } },
        }),
    );
    for (id, kind, agreement, processor) in SINKS {
        document(repo, id, "data_sink", &sink(kind, agreement, processor));
    }
}

fn sink(kind: &str, agreement: &str, processor: &str) -> String {
    format!(
        "kind: {kind}\nprocessor_agreement: {agreement}\n{processor}relationships:\n  - target: CLASS-HEALTH\n    type: carries\n"
    )
}

fn document(repo: &Path, id: &str, archetype: &str, fields: &str) {
    let text = format!("---\nid: {id}\ntype: {archetype}\ntitle: {id}\n{fields}---\n# {id}\n");
    fs::write(repo.join(format!("spec/{id}.md")), text).unwrap();
}

/// End the agreement with the processor of `SINK-ASSIST`.
pub(crate) fn withdraw(repo: &Path) {
    let (id, kind, _, processor) = SINKS[0];
    document(repo, id, "data_sink", &sink(kind, "not_covered", processor));
}

/// Add a control that pseudonymizes what goes to `SINK-CALENDAR`, with this
/// `validity_interval`.
pub(crate) fn protect(repo: &Path, validity: &str) {
    let fields = format!(
        "safeguards: [pseudonymize]\nvalidity_interval: {validity}\nrelationships:\n  - target: SINK-CALENDAR\n    type: protects\n"
    );
    document(repo, "CTRL-001", "control", &fields);
}

/// Add a second sink with the id of the first.
pub(crate) fn repeat_an_id(repo: &Path) {
    let first = fs::read(repo.join("spec/SINK-ASSIST.md")).unwrap();
    fs::write(repo.join("spec/SINK-OTHER.md"), first).unwrap();
}

/// The flow report of the repository, as `quire relations --flow --json` prints it.
pub(crate) fn report(repo: &Path) -> String {
    let request = Request {
        scope: ScopeRoot::open(repo).unwrap(),
        modules: ModuleSelection::ScopeOrAmbient(None),
    };
    let (report, _) = flow_report::compute(&request).unwrap();
    serde_json::to_string(&report.expect("a flow report")).unwrap()
}
