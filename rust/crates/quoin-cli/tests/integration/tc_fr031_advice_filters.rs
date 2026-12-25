// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The native advice command filters rendered rows while retaining full-population tallies (FR-031).

#![allow(
    clippy::expect_used,
    reason = "test fixtures deliberately panic to report a failed command contract"
)]

use ix_trace_rs::trace;
use quoin_auditor::advise::{Advice, Recommendation};
use serde_json::{Value, json};
use std::fs;
use std::process::{Command, Output};

const MODULE: &str = r##"
name: advisor-fixture
verification_catalog:
  security-review:
    name: Security review
    class: Analysis
    definition: Review the stated security characteristic.
    applicability:
      characteristics: [security]
  unit-testing:
    name: Unit testing
    class: Test
    definition: Exercise the behavior under test.
traceability:
  trace_targets:
    - name: acceptance-criterion
      archetype: FR
      section: Acceptance Criteria
      id_column: ID
  obligations:
    - name: acceptance-criterion
      target: acceptance-criterion
      statement_column: Criteria
      method_column: Verification
  trace_tags:
    markers:
      - name: rust-trace-attribute
        language: rust
        pattern: '#\[trace\(([^)]*)\)\]'
        template: "#[trace({ids})]"
"##;

const SPEC: &str = "---\nid: FR-001\ntype: FR\ntitle: Advice fixture\n---\n\n\
## Acceptance Criteria\n\n\
| ID | Criteria | Verification |\n\
|----|----------|--------------|\n\
| FR-001-AC-1 | The service authenticates tokens. | Test |\n\
| FR-001-AC-2 | The value is retained. | Test |\n\
| FR-001-AC-3 | The service authorizes each request using its credential. | Smoke |\n";

const COMPARISON_METHODS: &str = r"  compare-executions:
    name: Compare executions
    class: Test
    definition: Compare observations across implementations.
    evidence_kind: Property
    applicability:
      characteristics: [cross-implementation-comparison]
      object_types: [unused-object]
    tooling: [z-tool, a-tool]
  compare-consumer-findings:
    name: Compare consumer findings
    class: Demonstration
    definition: Compare findings across module versions.
    evidence_kind: Demonstration
    applicability:
      characteristics: [downstream-consumer-comparison]
    tooling: [quire validate]
";

const LEGACY_METHODS: &str = r"  demonstration:
    name: Demonstration
    class: Demonstration
    definition: Show the system at work.
  reference-analysis:
    name: Reference analysis
    class: Analysis
    definition: Analyse equivalence with the reference implementation.
    applicability:
      characteristics: [reference-equivalence, temporal]
";

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    module: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let repo = tempfile::tempdir().expect("repository fixture");
        let home = tempfile::tempdir().expect("isolated config root");
        let module = tempfile::tempdir().expect("module fixture");
        fs::create_dir_all(repo.path().join("spec")).expect("spec directory");
        fs::write(repo.path().join("spec/FR-001.md"), SPEC).expect("spec document");
        fs::write(module.path().join("manifest.yaml"), MODULE).expect("module manifest");
        Self { repo, home, module }
    }

    fn run(&self, extra: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(["advise", "--repo"])
            .arg(self.repo.path())
            .args(["--module"])
            .arg(self.module.path())
            .args(extra)
            .env("IX_HOME", self.home.path())
            .output()
            .expect("the native quoin binary runs")
    }

    fn rendered(&self, extra: &[&str]) -> String {
        let output = self.run(extra);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("rendered advice is UTF-8")
    }

    fn advice(&self) -> Vec<Value> {
        let mut rendered: Value =
            serde_json::from_str(&self.rendered(&["--json"])).expect("advice JSON");
        let advice = rendered.get_mut("advice").expect("advice member").take();
        serde_json::from_value(advice).expect("advice rows")
    }
}

#[trace("FR-031-AC-24")]
#[test]
fn tc_fr031_combined_advice_filters_are_a_union_with_full_population_footer() {
    let fixture = Fixture::new();
    let rendered = fixture.rendered(&["--mismatch-only", "--inconclusive-only"]);

    assert!(rendered.contains("FR-001-AC-1"), "{rendered}");
    assert!(rendered.contains("FR-001-AC-2"), "{rendered}");
    assert!(!rendered.contains("FR-001-AC-3"), "{rendered}");
    assert!(
        rendered.contains(
            "2 of 3 obligation(s) shown. Of all 3: 1 mismatch, 1 uncatalogued, 1 inconclusive."
        ),
        "{rendered}"
    );
}

#[trace(
    "FR-031-AC-25",
    "FR-031-AC-26",
    "FR-031-AC-27",
    "FR-031-AC-28",
    "FR-031-AC-29"
)]
#[test]
fn tc_fr031_comparison_advice_projects_full_catalog_metadata_and_preserves_legacy_results() {
    let fixture = Fixture::new();
    let statements = "| FR-001-AC-4 | Run the same retained input through the candidate and a reference implementation and compare their observations for equality. | Test |\n\
        | FR-001-AC-5 | Revalidate downstream repository `acme/cloud-ui` under the baseline and candidate module versions and compare structured findings. | Demonstration |\n";
    fs::write(
        fixture.repo.path().join("spec/FR-001.md"),
        format!("{SPEC}{statements}"),
    )
    .expect("comparison obligations");
    let prior_catalog = MODULE
        .replace(
            "characteristics: [security]",
            "characteristics: [security, reference-equivalence]",
        )
        .replacen(
            "traceability:",
            &format!("{LEGACY_METHODS}traceability:"),
            1,
        );
    let manifest = fixture.module.path().join("manifest.yaml");
    fs::write(&manifest, &prior_catalog).expect("earlier catalog");
    let prior_rows = fixture.advice();
    assert_eq!(
        prior_rows.get(3).expect("prior differential row"),
        &json!({
            "obligation": "FR-001-AC-4", "authored": "Test", "mismatch": true,
            "uncatalogued": false, "inconclusive": false,
            "recommended": [
                { "method": "reference-analysis", "class": "Analysis",
                    "applicability": {"characteristics": ["reference-equivalence", "temporal"]},
                    "tooling": [], "reasons": [{"rule": "characteristics", "value": "reference-equivalence"}] },
                { "method": "security-review", "class": "Analysis",
                    "applicability": {"characteristics": ["security", "reference-equivalence"]},
                    "tooling": [], "reasons": [{"rule": "characteristics", "value": "reference-equivalence"}] }
            ]
        }),
    );
    assert_eq!(
        prior_rows.get(4).expect("prior downstream row"),
        &json!({"obligation": "FR-001-AC-5", "authored": "Demonstration", "mismatch": false,
            "uncatalogued": false, "inconclusive": true, "recommended": []}),
    );

    let catalog = prior_catalog.replacen(
        "traceability:",
        &format!("{COMPARISON_METHODS}traceability:"),
        1,
    );
    fs::write(manifest, catalog).expect("extended catalog");
    let current_rows = fixture.advice();
    assert_eq!(current_rows.get(..3), prior_rows.get(..3));
    let differential: Advice =
        serde_json::from_value(current_rows.get(3).expect("differential row").clone())
            .expect("typed differential advice");
    assert!(!differential.mismatch);
    let recommendations = differential.recommended;
    let [comparison, ..]: &[Recommendation; 3] = recommendations
        .as_slice()
        .try_into()
        .expect("the new method and both legacy reference-equivalence recommendations");
    assert_eq!(
        serde_json::to_value(recommendations.get(1..).expect("legacy methods"))
            .expect("legacy JSON"),
        *prior_rows
            .get(3)
            .and_then(|row| row.get("recommended"))
            .expect("legacy recommendations in their original order"),
    );
    assert_eq!(comparison.method, "compare-executions");
    assert_eq!(comparison.class, "Test");
    assert_eq!(comparison.evidence_kind.as_deref(), Some("Property"));
    assert_eq!(comparison.tooling, ["z-tool", "a-tool"]);
    assert_eq!(
        comparison.applicability.get("object_types"),
        Some(&vec!["unused-object".to_owned()]),
    );
    assert_eq!(comparison.reasons.len(), 1);
    assert_eq!(
        comparison.reasons.first().expect("match").value,
        "cross-implementation-comparison"
    );
    assert_eq!(
        current_rows.get(4).expect("downstream row"),
        &json!({"obligation": "FR-001-AC-5", "authored": "Demonstration", "mismatch": false,
            "uncatalogued": false, "inconclusive": false,
            "recommended": [{"method": "compare-consumer-findings", "class": "Demonstration",
                "evidenceKind": "Demonstration", "applicability": {"characteristics": ["downstream-consumer-comparison"]},
                "tooling": ["quire validate"], "reasons": [{"rule": "characteristics", "value": "downstream-consumer-comparison"}]}]}),
    );
    let human = fixture.rendered(&[]);
    assert!(human.lines().any(|line| line == "FR-001-AC-4  authored=Test  recommend: compare-executions (cross-implementation-comparison); reference-analysis (reference-equivalence); security-review (reference-equivalence)"), "{human}");
}

#[trace("FR-031-AC-29")]
#[test]
fn tc_fr031_recommendations_without_catalog_metadata_still_deserialize() {
    let previous: Recommendation = serde_json::from_value(json!({
        "method": "example", "class": "Test", "reasons": []
    }))
    .expect("old payload without catalog metadata");
    assert!(previous.applicability.is_empty());
    assert_eq!(previous.tooling, Vec::<String>::new());
}

/// A renamed test is no evidence for the advisor either: the obligation reads as
/// unbound, so neither its missing score nor its old one recommends a method.
#[trace("FR-031-AC-30")]
#[test]
fn a_renamed_test_mints_no_fault_detection_fact() {
    let method = r"  seed-faults:
    name: Seed faults
    class: Test
    definition: Measure whether the tests notice a fault.
    applicability:
      characteristics: [fault-detection-unmeasured, fault-detection-failed]
";
    let test = "#[trace(\"FR-001-AC-2\")]\n#[test]\nfn works() {}\n";
    for entry in [
        json!({"symbol": "works", "outcome": "pass"}),
        json!({"symbol": "works", "outcome": "pass", "score": 0.5, "metric": "mutation-score"}),
    ] {
        let fixture = Fixture::new();
        let catalog = MODULE.replacen("traceability:", &format!("{method}traceability:"), 1);
        fs::write(fixture.module.path().join("manifest.yaml"), catalog).expect("catalog");
        let store = fixture.repo.path().join("spec/evidence");
        fs::create_dir_all(store.join("runs/unit")).expect("store");
        crate::suite_registry::declare_suites(fixture.repo.path(), &["unit"]);
        fs::write(
            store.join("bindings.json"),
            json!({"schemaVersion": 1, "bindings": [{"obligation": "FR-001-AC-2", "suite": "unit",
                "symbols": ["works"], "origins": {"works": "tagged"}}]})
            .to_string(),
        )
        .expect("bindings");
        fs::write(
            store.join("runs/unit/2026-01-01T00~3A00~3A00Z.json"),
            json!({"schemaVersion": 1, "suite": "unit", "tool": "t 1.0.0",
                "timestamp": "2026-01-01T00:00:00Z", "entries": [entry]})
            .to_string(),
        )
        .expect("run");
        fs::create_dir(fixture.repo.path().join("tests")).expect("tests");
        let source = fixture.repo.path().join("tests/a.rs");
        let is_recommended = || {
            let rows = fixture.advice();
            rows.get(1)
                .expect("row")
                .to_string()
                .contains("seed-faults")
        };
        fs::write(&source, test).expect("source");
        assert!(is_recommended(), "{entry}");
        fs::write(&source, test.replace("works", "renamed")).expect("source");
        assert!(!is_recommended(), "{entry}");
    }
}
