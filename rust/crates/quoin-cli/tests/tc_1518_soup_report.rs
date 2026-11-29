// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! The `quoin soup report` command surface (FR-144, FR-143, NFR-030).
//!
//! Records are written by hand, scans are stored through the evidence store's
//! own writer, and discharge facts through `quoin evidence record-discharge`.
//! Nothing here needs the `spec-objects-security` module: the report reads the
//! `soup_record` files it is pointed at.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_evidence::adapters::{AdapterSelection, FindingParser, select_finding_adapter};
use quoin_evidence::store::write_scan;
use quoin_evidence::types::FindingRecord;
use quoin_evidence::{DiskEvidence, STORE_SCHEMA_VERSION, SuiteId};
use serde_json::{Value, json};

const AS_OF: &str = "2026-08-15T00:00:00Z";
const SCANNED: &str = "2026-07-31T00:00:00.000Z";

/// One repository: records below `spec/soup`, scans in its store, the binding
/// report and the discharge facts.
struct Repo {
    dir: tempfile::TempDir,
    home: tempfile::TempDir,
}

fn quoin(home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .env("IX_HOME", home)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn audit_document(vulns: &[(&str, &str, &str)]) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/evidence/cargo-audit-real.json");
    let mut document: Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let list: Vec<Value> = vulns
        .iter()
        .map(|(id, name, version)| {
            json!({
                "advisory": { "id": id, "title": format!("{id} title") },
                "package": { "name": name, "version": version }
            })
        })
        .collect();
    document["vulnerabilities"] =
        json!({ "found": !list.is_empty(), "count": list.len(), "list": list });
    document["warnings"] = json!({});
    document.to_string()
}

/// A completed `producer-execute` result naming `report`, which the
/// `osv-scanner` adapter requires beside it (FR-149).
fn completed_osv_result(report: &str) -> String {
    format!(
        r#"{{"protocol":"engineering-assurance.producer-execution-result/v1","producer":{{"name":"osv-scanner"}},"state":{{"kind":"completed","observation":{{"exitCode":0}}}},"artifacts":[{{"role":"advisory-report","path":"out/osv-scanner.json","byteLength":{}}}]}}"#,
        report.len()
    )
}

fn scan_record(tool: &str, suite: &str, raw: &str, vacuous: bool) -> FindingRecord {
    scan_record_at(tool, suite, raw, SCANNED, vacuous)
}

fn scan_record_at(
    tool: &str,
    suite: &str,
    raw: &str,
    timestamp: &str,
    vacuous: bool,
) -> FindingRecord {
    let adapter = select_finding_adapter(AdapterSelection {
        adapter: None,
        tool: Some(tool),
    })
    .unwrap();
    let parsed = if matches!(adapter.parse, FindingParser::ProducerResult(_)) {
        adapter.run_with_artifact(&completed_osv_result(raw), None, Some(raw))
    } else {
        adapter.run(raw, None)
    }
    .unwrap();
    FindingRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new(suite),
        tool: tool.to_owned(),
        evidence_kind: None,
        timestamp: timestamp.to_owned(),
        ruleset: parsed.ruleset,
        rules_evaluated: if vacuous {
            Some(0)
        } else {
            parsed.rules_evaluated
        },
        findings: parsed.findings,
        evaluated: parsed.evaluated,
    }
}

impl Repo {
    fn new() -> Self {
        let repo = Self {
            dir: tempfile::tempdir().unwrap(),
            home: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(repo.records()).unwrap();
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn records(&self) -> PathBuf {
        self.path().join("spec/soup")
    }

    /// Write a `soup_record`; `extra` are further frontmatter lines.
    fn record(&self, file: &str, purl: &str, extra: &[&str]) -> PathBuf {
        let mut front = format!(
            "---\nid: SOUP-{file}\ntitle: \"{file}\"\ntype: soup_record\nobject: soup_record\npurl: \"{purl}\"\n"
        );
        for line in extra {
            front.push_str(line);
            front.push('\n');
        }
        front.push_str("---\n# ");
        front.push_str(file);
        front.push('\n');
        let path = self.records().join(format!("{file}.md"));
        std::fs::write(&path, front).unwrap();
        path
    }

    fn store(&self, scan: &FindingRecord) {
        write_scan(&mut DiskEvidence::new(self.path()), scan).unwrap();
    }

    fn audit(&self, vulns: &[(&str, &str, &str)]) {
        self.store(&scan_record(
            "cargo-audit",
            "audit",
            &audit_document(vulns),
            false,
        ));
    }

    fn write(&self, name: &str, body: &Value) -> PathBuf {
        let path = self.path().join(name);
        std::fs::write(&path, serde_json::to_string(body).unwrap()).unwrap();
        path
    }

    /// A binding report with the given binding clauses, and one approved
    /// disposition recorded for `C-DISP`.
    fn binding(&self, clauses: &[&str]) -> PathBuf {
        let clause = |id: &&str| {
            json!({"clauseId": id, "force": "mandatory", "outcome": "binding",
                   "reasons": [], "expectedOutputs": []})
        };
        let binding = self.write(
            "binding.json",
            &json!({
                "schemaVersion": "clause-binding-v1",
                "clauseSet": {"authority": "example.invalid", "id": "soup", "version": "1.0.0"},
                "context": {"product": "widget"},
                "clauses": clauses.iter().map(clause).collect::<Vec<_>>(),
            }),
        );
        self.ensure_clause_set(clauses);
        if clauses.contains(&"C-DISP") {
            let facts = self.write(
                "facts.json",
                &json!([{
                    "kind": "disposition", "clauseId": "C-DISP", "decision": "accepted_risk",
                    "owner": "risk-owner-1",
                    "rationale": "no reachable path", "approvalRef": "approval://CAB-7",
                    "attestation": {"attestedBy": "reviewer-1", "authority": "quality-lead",
                        "attestedAt": "2026-08-01T00:00:00Z", "expiresAt": "2026-09-01T00:00:00Z"}
                }]),
            );
            let recorded = quoin(
                self.home.path(),
                &[
                    "evidence",
                    "record-discharge",
                    "--repo",
                    self.path().to_str().unwrap(),
                    "--binding",
                    binding.to_str().unwrap(),
                    "--facts",
                    facts.to_str().unwrap(),
                ],
            );
            assert!(recorded.status.success(), "{}", text(&recorded.stderr));
        }
        binding
    }

    /// Install the synthetic owner of the binding's clause set into this
    /// fixture's isolated `IX_HOME`. `record-discharge` refuses a set that no
    /// installed module declares, even when the binding and facts are valid.
    fn ensure_clause_set(&self, clauses: &[&str]) {
        let marker = self.home.path().join("filament/modules/soup-clause-set");
        if marker.exists() {
            return;
        }
        let source = tempfile::tempdir().unwrap();
        let module = source.path().join("soup-clause-set");
        std::fs::create_dir_all(&module).unwrap();
        std::fs::write(
            module.join("manifest.yaml"),
            "name: soup-clause-set\nversion: 0.1.0\nclause_sets:\n  - set.yaml\n",
        )
        .unwrap();
        let mut set = String::from(
            "schemaVersion: clause-set-v1\nauthority: example.invalid\nid: soup\ntitle: Synthetic SOUP set\nversion: \"1.0.0\"\nrights:\n  structure: original\n  text: none\nclauses:\n",
        );
        for clause in clauses {
            writeln!(set, "  - id: {clause}\n    force: mandatory").unwrap();
        }
        std::fs::write(module.join("set.yaml"), set).unwrap();
        let installed = Command::new(env!("CARGO_BIN_EXE_quoin"))
            .args(["module", "install", &format!("path:{}", module.display())])
            .env("IX_HOME", self.home.path())
            .output()
            .unwrap();
        assert!(
            installed.status.success(),
            "installing the synthetic SOUP clause set failed: {}",
            text(&installed.stderr)
        );
    }

    fn report(&self, binding: &Path, extra: &[&str]) -> Output {
        let mut arguments = vec![
            "soup",
            "report",
            "--repo",
            self.path().to_str().unwrap(),
            "--binding",
            binding.to_str().unwrap(),
            "--as-of",
            AS_OF,
        ];
        arguments.extend_from_slice(extra);
        quoin(self.home.path(), &arguments)
    }

    /// Every file below the repository and its bytes, for before/after.
    fn snapshot(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
            let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
            entries.sort_by_key(std::fs::DirEntry::path);
            for entry in entries {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else {
                    found.push((path.clone(), std::fs::read(&path).unwrap()));
                }
            }
        }
        let mut found = Vec::new();
        walk(self.path(), &mut found);
        found
    }
}

/// Four records in the three groups, one resolved advisory, one unresolved,
/// one past end of support and one unmatched advisory.
fn standard() -> (Repo, PathBuf) {
    let repo = Repo::new();
    repo.record(
        "anyhow",
        "pkg:cargo/anyhow@1.0.102",
        &["version: \"1.0.102\"", "disposition_clause: \"C-DISP\""],
    );
    repo.record("bytes", "pkg:cargo/bytes@1.0.0", &["version: \"1.0.0\""]);
    repo.record(
        "old",
        "pkg:cargo/old@0.1.0",
        &["version: \"0.1.0\"", "end_of_support: \"2026-05-31\""],
    );
    repo.record("zed", "pkg:cargo/zed@1.0.0", &["version: \"1.0.0\""]);
    repo.audit(&[
        ("RUSTSEC-2026-0190", "anyhow", "1.0.102"),
        ("RUSTSEC-2026-0001", "bytes", "1.0.0"),
        ("RUSTSEC-2026-0002", "ghost", "9.9.9"),
    ]);
    let binding = repo.binding(&["C-DISP", "C-OTHER"]);
    (repo, binding)
}

fn report_json(repo: &Repo, binding: &Path, extra: &[&str]) -> Value {
    let mut arguments = vec!["--json"];
    arguments.extend_from_slice(extra);
    let output = repo.report(binding, &arguments);
    assert!(output.status.success(), "{}", text(&output.stderr));
    serde_json::from_str(&text(&output.stdout)).unwrap()
}

fn row<'a>(report: &'a Value, purl: &str) -> &'a Value {
    report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["purl"] == purl)
        .unwrap()
}

fn keys(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                found.push(key.clone());
                keys(inner, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| keys(item, found)),
        _ => {}
    }
}

fn numeric_leaves(value: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                numeric_leaves(inner, &child, found);
            }
        }
        Value::Array(items) => {
            for (index, inner) in items.iter().enumerate() {
                numeric_leaves(inner, &format!("{path}[{index}]"), found);
            }
        }
        Value::Number(number) => found.push((path.to_owned(), number.to_string())),
        _ => {}
    }
}

fn assert_no_scoring_terms(text: &str, context: &str) {
    let tokens = text
        .split(|character: char| !character.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    for term in [
        "score",
        "scores",
        "rank",
        "ranks",
        "class",
        "classes",
        "percentage",
        "percent",
    ] {
        assert!(
            !tokens.iter().any(|token| token == term),
            "{context} contains scoring term {term:?}: {text}"
        );
    }
}

#[trace("FR-144-AC-1", "FR-144-AC-3", "FR-144-AC-11")]
#[test]
fn rows_carry_every_column_and_sort_unresolved_then_past_support_then_the_rest() {
    let (repo, binding) = standard();
    let report = report_json(&repo, &binding, &[]);
    let purls: Vec<&str> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["purl"].as_str().unwrap())
        .collect();
    assert_eq!(
        purls,
        [
            "pkg:cargo/bytes@1.0.0",
            "pkg:cargo/old@0.1.0",
            "pkg:cargo/anyhow@1.0.102",
            "pkg:cargo/zed@1.0.0",
        ]
    );
    for row in report["rows"].as_array().unwrap() {
        for column in [
            "purl",
            "version",
            "serves",
            "known_anomalies",
            "supplier",
            "license",
            "license_fact_ref",
            "support_status",
            "end_of_support",
            "advisories",
        ] {
            assert!(row.get(column).is_some(), "{column} in {row}");
        }
    }
    let unresolved = &row(&report, "pkg:cargo/bytes@1.0.0")["advisories"][0];
    assert_eq!(unresolved["resolution"]["state"], "unresolved");
    assert_eq!(unresolved["resolution"]["reason"], "no disposition clause");
    let resolved = &row(&report, "pkg:cargo/anyhow@1.0.102")["advisories"][0]["resolution"];
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved["decision"], "accepted_risk");
    assert_eq!(resolved["attested_by"], "reviewer-1");
    assert_eq!(
        row(&report, "pkg:cargo/old@0.1.0")["past_end_of_support"],
        true
    );
    assert_eq!(
        row(&report, "pkg:cargo/zed@1.0.0")["past_end_of_support"],
        false
    );

    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(markdown.starts_with("# SOUP report\n"), "{markdown}");
    assert!(
        markdown.contains("- Flags: unresolved advisory"),
        "{markdown}"
    );
    assert!(
        markdown.contains("- Flags: past end of support"),
        "{markdown}"
    );
}

#[trace("FR-144-AC-2")]
#[test]
fn absent_empty_and_stated_lists_render_not_stated_none_and_the_ids() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    repo.record(
        "b",
        "pkg:cargo/b@1.0.0",
        &["serves: []", "known_anomalies: []"],
    );
    repo.record(
        "c",
        "pkg:cargo/c@1.0.0",
        &[
            "serves: [\"FR-1\", \"FR-2\"]",
            "known_anomalies:",
            "  - statement: \"leaks on close\"",
        ],
    );
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    for (purl, serves, anomalies) in [
        ("pkg:cargo/a@1.0.0", "not stated", "not stated"),
        ("pkg:cargo/b@1.0.0", "none", "none"),
        ("pkg:cargo/c@1.0.0", "stated", "stated"),
    ] {
        let row = row(&report, purl);
        assert_eq!(row["serves"]["state"], serves, "{purl}");
        assert_eq!(row["known_anomalies"]["state"], anomalies, "{purl}");
    }
    assert_eq!(
        row(&report, "pkg:cargo/c@1.0.0")["serves"]["items"],
        json!(["FR-1", "FR-2"])
    );
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(markdown.contains("- Serves: not stated"), "{markdown}");
    assert!(markdown.contains("- Serves: none"), "{markdown}");
    assert!(markdown.contains("- Serves: FR-1; FR-2"), "{markdown}");
    assert!(
        markdown.contains("- Known anomalies: leaks on close"),
        "{markdown}"
    );
    // Nothing is defaulted: the unstated support is `unknown`, not a value.
    assert!(markdown.contains("- Support status: unknown"), "{markdown}");
}

#[trace("FR-144-AC-5", "NFR-030-AC-2", "NFR-030-M-3")]
#[test]
fn unmatched_advisories_and_unusable_scans_follow_the_rows_and_no_record_is_called_free() {
    let (repo, binding) = standard();
    let report = report_json(&repo, &binding, &[]);
    assert_eq!(report["unmatched"][0]["rule_id"], "RUSTSEC-2026-0002");
    assert_eq!(report["unmatched"][0]["reason"], "no record");
    let state = |tool: &str| {
        report["scans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|scan| scan["tool"] == tool)
            .unwrap()["state"]
            .clone()
    };
    assert_eq!(state("cargo-audit"), "read");
    assert_eq!(state("cargo-deny"), "not run");
    // The deny scan never ran, so a record is not reported free of it.
    for row in report["rows"].as_array().unwrap() {
        let free = row["no_advisory_reported_by"].as_array().unwrap();
        assert!(!free.contains(&json!("cargo-deny")), "{row}");
    }
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(markdown.contains("cargo-deny: not assessed"), "{markdown}");
    assert!(markdown.find("## Unmatched advisories") > markdown.find("pkg:cargo/zed@1.0.0"));

    let vacuous = Repo::new();
    vacuous.record("a", "pkg:cargo/a@1.0.0", &[]);
    vacuous.store(&scan_record(
        "cargo-audit",
        "audit",
        &audit_document(&[]),
        true,
    ));
    let binding = vacuous.binding(&["C-DISP"]);
    let report = report_json(&vacuous, &binding, &[]);
    assert_eq!(report["scans"][0]["state"], "vacuous");
    let free = report["rows"][0]["no_advisory_reported_by"]
        .as_array()
        .unwrap();
    assert!(free.is_empty(), "{report}");
}

#[trace("NFR-030-AC-4")]
#[test]
fn failed_empty_and_idless_osv_reports_never_make_a_record_look_free_of_advisories() {
    let reports = [
        ("failed", "not JSON"),
        ("empty", r#"{"results":[]}"#),
        (
            "idless",
            r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/example@1.0.0"},"vulnerabilities":[{}],"groups":[]}]}]}"#,
        ),
    ];
    for (suite, raw) in reports {
        let adapter = select_finding_adapter(AdapterSelection {
            adapter: None,
            tool: Some("osv-scanner"),
        })
        .unwrap();
        assert!(
            adapter
                .run_with_artifact(&completed_osv_result(raw), None, Some(raw))
                .is_err(),
            "{suite} report must be refused"
        );

        let repo = Repo::new();
        repo.record("example", "pkg:npm/example@1.0.0", &[]);
        let binding = repo.binding(&[]);
        let report = report_json(&repo, &binding, &[]);
        let osv = report["scans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|scan| scan["tool"] == "osv-scanner")
            .unwrap();
        assert_eq!(osv["state"], "not run");
        let record = row(&report, "pkg:npm/example@1.0.0");
        assert_eq!(record["no_advisory_reported_by"], json!([]), "{suite}");
        let markdown = text(&repo.report(&binding, &[]).stdout);
        assert!(
            markdown.contains("osv-scanner: not assessed (see Scans)"),
            "{suite}: {markdown}"
        );
    }
}

#[trace("FR-144-AC-6")]
#[test]
fn two_records_with_one_purl_refuse_the_report_naming_both_files() {
    let repo = Repo::new();
    let first = repo.record("one", "pkg:cargo/a@1.0.0", &[]);
    let second = repo.record("two", "pkg:cargo/a@1.0.0", &[]);
    let binding = repo.binding(&["C-DISP"]);
    let output = repo.report(&binding, &[]);
    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(stderr.contains(first.to_str().unwrap()), "{stderr}");
    assert!(stderr.contains(second.to_str().unwrap()), "{stderr}");
    assert_eq!(output.stdout, [] as [u8; 0]);
}

#[trace("FR-144-AC-7", "FR-144-AC-8", "FR-144-AC-9")]
#[test]
fn the_same_inputs_give_the_same_bytes_without_the_sbom_and_write_nothing() {
    let (repo, binding) = standard();
    // The SBOM is not an input: one in the repository or none gives one report.
    let sbom = repo.path().join("bom.json");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/fixtures/evidence/cyclonedx-real.json"),
        &sbom,
    )
    .unwrap();
    let before = repo.snapshot();
    let with_sbom = repo.report(&binding, &[]);
    let json_with = repo.report(&binding, &["--json"]);
    assert_eq!(repo.snapshot(), before);
    std::fs::remove_file(&sbom).unwrap();
    let without = repo.report(&binding, &[]);
    let json_without = repo.report(&binding, &["--json"]);
    assert!(with_sbom.status.success() && without.status.success());
    assert_eq!(with_sbom.stdout, without.stdout);
    assert_eq!(json_with.stdout, json_without.stdout);
    let again = repo.report(&binding, &[]);
    assert_eq!(again.stdout, with_sbom.stdout);
}

#[trace("FR-144-AC-10", "NFR-030-AC-3", "NFR-030-M-2")]
#[test]
fn the_json_has_no_score_rank_class_or_percentage_key() {
    let (repo, binding) = standard();
    let mut found = Vec::new();
    let report = report_json(&repo, &binding, &[]);
    keys(&report, &mut found);
    assert_ne!(found, [] as [std::string::String; 0]);
    // The report has a closed set of keys. A new field cannot emit a score,
    // rank, or class under a less obvious name and slip past fragment checks.
    const REPORT_KEYS: &[&str] = &[
        "action_statement",
        "advisory",
        "advisories",
        "approval_ref",
        "as_of",
        "assessed_at",
        "assessed_by",
        "attested_by",
        "cargo_deny_policy_findings_read",
        "components_evaluated",
        "database",
        "decision",
        "diagnostics_not_read",
        "disagrees_with",
        "disposition_clause",
        "disposition_scope",
        "end_of_support",
        "evidence_refs",
        "findings",
        "id",
        "impact_statement",
        "items",
        "justification",
        "known_anomalies",
        "license",
        "license_fact_ref",
        "licence_policy_scan",
        "message",
        "no_advisory_reported_by",
        "older_suites_not_read",
        "origin",
        "package",
        "path",
        "past_end_of_support",
        "policy_findings",
        "policy_status",
        "purl",
        "rationale",
        "reason",
        "resolution",
        "rule_id",
        "ruleset",
        "rows",
        "scan_timestamp",
        "scans",
        "serves",
        "severity",
        "source",
        "source_ref",
        "state",
        "status",
        "statement",
        "support_disagreement",
        "support_status",
        "suite",
        "suites",
        "supplier",
        "timestamp",
        "tool",
        "unmatched",
        "unmatched_policy_findings",
        "unreadable_scans",
        "unresolved_advisory",
        "unresolved_policy_finding",
        "value",
        "version",
        "vex_statement",
        "vex_statements",
    ];
    for key in found {
        assert!(
            REPORT_KEYS.contains(&key.as_str()),
            "unexpected report key: {key}"
        );
        for banned in ["score", "rank", "class", "percent", "rating", "risk"] {
            assert!(!key.to_lowercase().contains(banned), "{key}");
        }
    }
    let mut numbers = Vec::new();
    numeric_leaves(&report, "", &mut numbers);
    assert_eq!(
        numbers,
        vec![
            ("scans[0].advisories".to_owned(), "3".to_owned()),
            ("scans[0].diagnostics_not_read".to_owned(), "0".to_owned()),
        ],
        "the report emits only the fixture's declared count fields; a numeric score/rank/class under an allowed key must fail"
    );
    assert_no_scoring_terms(&report.to_string(), "report JSON keys and values");
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert_no_scoring_terms(&markdown, "report Markdown prose");
}

#[trace("FR-144-AC-12")]
#[test]
fn a_missing_binding_is_a_usage_error_and_a_foreign_clause_is_unresolved_with_its_reason() {
    let (repo, binding) = standard();
    let output = quoin(
        repo.home.path(),
        &[
            "soup",
            "report",
            "--repo",
            repo.path().to_str().unwrap(),
            "--as-of",
            AS_OF,
        ],
    );
    assert!(!output.status.success());
    assert!(
        text(&output.stderr).contains("binding"),
        "{}",
        text(&output.stderr)
    );

    repo.record(
        "stray",
        "pkg:cargo/stray@1.0.0",
        &["disposition_clause: \"C-NOT-IN-BINDING\""],
    );
    let later_audit = scan_record_at(
        "cargo-audit",
        "audit-stray",
        &audit_document(&[("RUSTSEC-2026-0003", "stray", "1.0.0")]),
        "2026-08-01T00:00:00.000Z",
        false,
    );
    repo.store(&later_audit);
    let report = report_json(&repo, &binding, &[]);
    let resolution = &row(&report, "pkg:cargo/stray@1.0.0")["advisories"][0]["resolution"];
    assert_eq!(resolution["state"], "unresolved");
    assert_eq!(
        resolution["reason"],
        "the disposition clause is not a clause of the binding report"
    );
}

#[trace("FR-143-AC-1")]
#[test]
fn an_invalid_support_entry_refuses_the_whole_file_and_produces_no_report() {
    let (repo, binding) = standard();
    let entry = |extra: Value| {
        let mut entry = json!({"purl": "pkg:cargo/old", "support_status": "unsupported",
            "end_of_support": "2026-05-31", "source": "https://example.invalid/policy"});
        entry
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        entry
    };
    let valid = entry(json!({}));
    let cases = [
        json!([entry(json!({"source": ""}))]),
        json!([entry(json!({"support_status": "maintained"}))]),
        json!([entry(json!({"end_of_support": "soon"}))]),
        json!([valid.clone(), valid]),
    ];
    for (index, case) in cases.iter().enumerate() {
        let support = repo.write("support.json", case);
        let output = repo.report(&binding, &["--support", support.to_str().unwrap()]);
        assert!(!output.status.success(), "case {index}");
        assert!(output.stdout.is_empty(), "case {index}");
        assert!(
            text(&output.stderr).contains("pkg:cargo/old"),
            "{}",
            text(&output.stderr)
        );
    }
}

#[trace("FR-143-AC-2", "FR-143-AC-3", "FR-143-AC-5", "FR-143-AC-9")]
#[test]
fn supplied_support_fills_unknown_never_writes_the_record_and_dates_compare_by_utc() {
    let repo = Repo::new();
    let unknown = repo.record(
        "u",
        "pkg:cargo/u@1.0.0",
        &["end_of_support: unknown", "support_status: unknown"],
    );
    repo.record(
        "s",
        "pkg:cargo/s@1.0.0",
        &["end_of_support: \"2027-01-01\""],
    );
    let binding = repo.binding(&["C-DISP"]);
    let support = repo.write(
        "support.json",
        &json!([
            {"purl": "pkg:cargo/u", "support_status": "unsupported", "end_of_support": "2026-05-31",
             "source": "https://example.invalid/u"},
            {"purl": "pkg:cargo/s", "support_status": "supported", "end_of_support": "2026-06-01",
             "source": "https://example.invalid/s"},
        ]),
    );
    let record_before = std::fs::read(&unknown).unwrap();
    let report = report_json(&repo, &binding, &["--support", support.to_str().unwrap()]);
    let u = row(&report, "pkg:cargo/u@1.0.0");
    assert_eq!(u["end_of_support"]["value"], "2026-05-31");
    assert_eq!(u["end_of_support"]["origin"], "support file");
    assert_eq!(u["end_of_support"]["source"], "https://example.invalid/u");
    assert_eq!(u["past_end_of_support"], true);
    assert_eq!(std::fs::read(&unknown).unwrap(), record_before);

    let s = row(&report, "pkg:cargo/s@1.0.0");
    assert_eq!(s["end_of_support"]["value"], "2027-01-01");
    assert_eq!(s["end_of_support"]["origin"], "record");
    assert_eq!(s["end_of_support"]["disagrees_with"]["value"], "2026-06-01");
    assert_eq!(s["support_disagreement"], true);
    assert_eq!(s["past_end_of_support"], false);

    // 2026-05-31 ends a component; the as-of date decides, by its UTC date.
    let flagged = |as_of: &str| {
        let output = quoin(
            repo.home.path(),
            &[
                "soup",
                "report",
                "--repo",
                repo.path().to_str().unwrap(),
                "--binding",
                binding.to_str().unwrap(),
                "--as-of",
                as_of,
                "--support",
                support.to_str().unwrap(),
                "--json",
            ],
        );
        assert!(output.status.success(), "{}", text(&output.stderr));
        let report: Value = serde_json::from_str(&text(&output.stdout)).unwrap();
        row(&report, "pkg:cargo/u@1.0.0")["past_end_of_support"].clone()
    };
    assert_eq!(flagged("2026-05-31"), false);
    assert_eq!(flagged("2026-06-01"), true);
    assert_eq!(flagged("2026-05-31T12:00:00Z"), false);
    assert_eq!(flagged("2026-06-01T00:00:00Z"), true);
    assert_eq!(flagged("2026-05-31T23:00:00-02:00"), true);
}

#[trace("FR-143-AC-4")]
#[test]
fn a_record_with_no_support_data_is_unknown_and_not_flagged() {
    let repo = Repo::new();
    repo.record("u", "pkg:cargo/u@1.0.0", &["support_status: unknown"]);
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    let u = row(&report, "pkg:cargo/u@1.0.0");
    assert_eq!(u["support_status"]["value"], "unknown");
    assert_eq!(u["end_of_support"]["value"], "unknown");
    assert_eq!(u["past_end_of_support"], false);
}

#[trace("FR-143-AC-10")]
#[test]
fn a_record_outside_the_support_vocabulary_refuses_the_report_naming_the_record() {
    let repo = Repo::new();
    let bad = repo.record(
        "bad",
        "pkg:cargo/bad@1.0.0",
        &["support_status: maintained"],
    );
    let binding = repo.binding(&["C-DISP"]);
    let output = repo.report(&binding, &[]);
    assert!(!output.status.success());
    assert_eq!(output.stdout, [] as [u8; 0]);
    let stderr = text(&output.stderr);
    assert!(stderr.contains(bad.to_str().unwrap()), "{stderr}");
}

#[trace("FR-143-AC-6")]
#[test]
fn a_versioned_entry_beats_a_version_less_one() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    let binding = repo.binding(&["C-DISP"]);
    let support = repo.write(
        "support.json",
        &json!([
            {"purl": "pkg:cargo/a", "support_status": "supported", "end_of_support": "unknown",
             "source": "general"},
            {"purl": "pkg:cargo/a@1.0.0", "support_status": "unsupported", "end_of_support": "unknown",
             "source": "specific"},
            {"purl": "pkg:cargo/a@2.0.0", "support_status": "supported", "end_of_support": "unknown",
             "source": "other version"},
        ]),
    );
    let report = report_json(&repo, &binding, &["--support", support.to_str().unwrap()]);
    let status = &row(&report, "pkg:cargo/a@1.0.0")["support_status"];
    assert_eq!(status["value"], "unsupported");
    assert_eq!(status["source"], "specific");
}

#[trace("FR-144-AC-4")]
#[test]
fn a_record_with_both_flags_appears_once_in_the_first_group_showing_both() {
    let repo = Repo::new();
    repo.record(
        "both",
        "pkg:cargo/zboth@1.0.0",
        &["version: \"1.0.0\"", "end_of_support: \"2026-05-31\""],
    );
    repo.record("adv", "pkg:cargo/adv@1.0.0", &["version: \"1.0.0\""]);
    repo.record(
        "old",
        "pkg:cargo/old@1.0.0",
        &["version: \"1.0.0\"", "end_of_support: \"2026-05-31\""],
    );
    repo.audit(&[
        ("RUSTSEC-2026-0001", "zboth", "1.0.0"),
        ("RUSTSEC-2026-0002", "adv", "1.0.0"),
    ]);
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    let purls: Vec<&str> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["purl"].as_str().unwrap())
        .collect();
    // Once, and in the first group (ordered by purl), ahead of the record
    // that is only past end of support.
    assert_eq!(
        purls,
        [
            "pkg:cargo/adv@1.0.0",
            "pkg:cargo/zboth@1.0.0",
            "pkg:cargo/old@1.0.0"
        ]
    );
    let both = row(&report, "pkg:cargo/zboth@1.0.0");
    assert_eq!(both["unresolved_advisory"], true);
    assert_eq!(both["past_end_of_support"], true);
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert_eq!(
        markdown.matches("pkg:cargo/zboth@1.0.0").count(),
        1,
        "{markdown}"
    );
    assert!(
        markdown.contains("- Flags: unresolved advisory, past end of support"),
        "{markdown}"
    );
}

#[trace("FR-143-AC-7")]
#[test]
fn the_report_is_the_same_with_no_network_available() {
    let (repo, binding) = standard();
    let normal = repo.report(&binding, &[]);
    assert!(normal.status.success(), "{}", text(&normal.stderr));
    let mut arguments = vec![
        "-rn".to_owned(),
        env!("CARGO_BIN_EXE_quoin").to_owned(),
        "soup".to_owned(),
        "report".to_owned(),
    ];
    arguments.extend(
        [
            "--repo",
            repo.path().to_str().unwrap(),
            "--binding",
            binding.to_str().unwrap(),
            "--as-of",
            AS_OF,
        ]
        .map(str::to_owned),
    );
    let probe = Command::new("unshare").args(["-rn", "true"]).output();
    if !probe.is_ok_and(|probe| probe.status.success()) {
        eprintln!("skipped: unshare -rn (a network namespace) is unavailable here");
        return;
    }
    let isolated = Command::new("unshare")
        .args(&arguments)
        .env("IX_HOME", repo.home.path())
        .output()
        .unwrap();
    assert!(isolated.status.success(), "{}", text(&isolated.stderr));
    assert_eq!(isolated.stdout, normal.stdout);
}

#[trace("FR-143-AC-8")]
#[test]
fn the_wall_clock_is_not_an_input_only_as_of_is() {
    let repo = Repo::new();
    // Past by today's clock, not yet at the `--as-of` instant of 2026-08-15.
    repo.record(
        "a",
        "pkg:cargo/a@1.0.0",
        &["end_of_support: \"2999-01-01\""],
    );
    repo.record(
        "b",
        "pkg:cargo/b@1.0.0",
        &["end_of_support: \"2026-10-01\""],
    );
    repo.record(
        "c",
        "pkg:cargo/c@1.0.0",
        &["end_of_support: \"2026-08-14\""],
    );
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    assert_eq!(
        row(&report, "pkg:cargo/a@1.0.0")["past_end_of_support"],
        false
    );
    assert_eq!(
        row(&report, "pkg:cargo/b@1.0.0")["past_end_of_support"],
        false
    );
    assert_eq!(
        row(&report, "pkg:cargo/c@1.0.0")["past_end_of_support"],
        true
    );
    let later = repo.report(&binding, &["--json"]);
    assert_eq!(later.stdout, repo.report(&binding, &["--json"]).stdout);
}

#[trace("FR-144-AC-5", "NFR-030-AC-2", "NFR-030-M-3")]
#[test]
fn a_cargo_deny_log_refused_at_recording_leaves_the_scan_not_run_and_no_record_free() {
    let refused = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../quoin-evidence/tests/fixtures/cargo-deny-failed-real.jsonl"),
    )
    .unwrap();
    let adapter = select_finding_adapter(AdapterSelection {
        adapter: None,
        tool: Some("cargo-deny"),
    })
    .unwrap();
    assert!(
        adapter.run(&refused, None).is_err(),
        "the log must be refused"
    );

    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    repo.audit(&[]);
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    let deny = report["scans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|scan| scan["tool"] == "cargo-deny")
        .unwrap();
    assert_eq!(deny["state"], "not run");
    let free = report["rows"][0]["no_advisory_reported_by"]
        .as_array()
        .unwrap();
    assert!(!free.contains(&json!("cargo-deny")), "{report}");
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(markdown.contains("cargo-deny: not assessed"), "{markdown}");
}

fn walk(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Object(map) => map.values().for_each(|inner| walk(inner, found)),
        Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
        other => found.push(other.clone()),
    }
}

#[trace("NFR-030-AC-1", "NFR-030-M-1")]
#[test]
fn with_every_optional_input_absent_every_value_is_unknown_not_stated_or_an_input() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    let binding = repo.binding(&[]);
    let report = report_json(&repo, &binding, &[]);
    let mut row = row(&report, "pkg:cargo/a@1.0.0").clone();
    for status in ["support_status", "end_of_support"] {
        assert_eq!(row[status]["origin"], "none");
        row[status].as_object_mut().unwrap().remove("origin");
    }
    let inputs = [
        row["purl"].as_str().unwrap(),
        row["id"].as_str().unwrap(),
        row["path"].as_str().unwrap(),
    ];
    let mut leaves = Vec::new();
    walk(&row, &mut leaves);
    for leaf in leaves {
        match leaf {
            Value::String(word) => assert!(
                [
                    "unknown",
                    "not stated",
                    // No licence-policy scan is retained: the one status a row
                    // states, rather than an invented verdict.
                    "policy findings not assessed: licence-policy not run",
                ]
                .contains(&word.as_str())
                    || inputs.contains(&word.as_str()),
                "{word} in {row}"
            ),
            // Absent, or a flag computed from the inputs (nothing is past
            // support or unresolved when no input says so).
            other => assert!(
                other.is_null() || other == Value::Bool(false),
                "{other} in {row}"
            ),
        }
    }
    assert_eq!(row["advisories"], json!([]));
}

#[trace("FR-144-AC-13")]
#[test]
fn a_records_directory_that_does_not_exist_refuses_naming_it() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    let binding = repo.binding(&["C-DISP"]);
    let output = repo.report(&binding, &["--records", "spec/typo"]);
    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("spec/typo") && stderr.contains("soup.path_missing"),
        "{stderr}"
    );
    assert_eq!(output.stdout, [] as [u8; 0]);
}

#[trace("FR-144-AC-14")]
#[test]
fn a_soup_record_with_no_purl_refuses_naming_its_file() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    let path = repo.records().join("nopurl.md");
    std::fs::write(
        &path,
        "---\nid: SOUP-x\ntitle: x\ntype: soup_record\n---\n# x\n",
    )
    .unwrap();
    let binding = repo.binding(&["C-DISP"]);
    let output = repo.report(&binding, &[]);
    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("nopurl.md") && stderr.contains("no purl"),
        "{stderr}"
    );
    assert_eq!(output.stdout, [] as [u8; 0]);
}

#[trace("FR-144-AC-15")]
#[test]
fn a_version_or_source_ref_of_the_wrong_type_refuses_instead_of_reading_as_not_stated() {
    for (extra, field) in [
        (vec!["version: 1.0"], "version"),
        (
            vec![
                "known_anomalies:",
                "  - statement: \"leaks\"",
                "    source_ref: 7",
            ],
            "known_anomalies",
        ),
    ] {
        let repo = Repo::new();
        repo.record("a", "pkg:cargo/a@1.0.0", &extra);
        let binding = repo.binding(&["C-DISP"]);
        let output = repo.report(&binding, &[]);
        assert!(!output.status.success(), "{field}");
        let stderr = text(&output.stderr);
        assert!(
            stderr.contains("soup.record_field_invalid") && stderr.contains(field),
            "{stderr}"
        );
        assert_eq!(output.stdout, [] as [u8; 0]);
    }
}

/// A minimal `CycloneDX` inventory written by hand for the report fixtures; the
/// real Syft capture is exercised by the join tests.
fn hand_written_sbom(components: &[(&str, &str, Option<&str>)]) -> String {
    let components: Vec<Value> = components
        .iter()
        .map(|(name, version, licence)| {
            let mut component = json!({
                "name": name, "version": version,
                "purl": format!("pkg:{name}@{version}"),
            });
            if let Some(licence) = licence {
                component["licenses"] = json!([{ "license": { "id": licence } }]);
            }
            component
        })
        .collect();
    json!({ "bomFormat": "CycloneDX", "components": components }).to_string()
}

const LICENCE_POLICY: &str = "format: licence-policy-v1\nallow: [MIT]\ndeny: [GPL-3.0-only]\nban:\n  - purl: pkg:npm/banned-pkg\n    reason: abandoned\n";

impl Repo {
    /// Store a `licence-policy` scan made the way recording makes one.
    fn licence(&self, suite: &str, timestamp: &str, sbom: &str) {
        let parsed = quoin_evidence::adapters::parse_licence_policy(sbom, LICENCE_POLICY).unwrap();
        self.store(&FindingRecord {
            schema_version: STORE_SCHEMA_VERSION,
            suite: SuiteId::new(suite),
            tool: "licence-policy".to_owned(),
            evidence_kind: None,
            timestamp: timestamp.to_owned(),
            ruleset: parsed.ruleset,
            rules_evaluated: parsed.rules_evaluated,
            findings: parsed.findings,
            evaluated: parsed.evaluated,
        });
    }
}

/// An npm record with a denied licence resolved by an attested disposition, a
/// `PyPI` record with an unknown licence unresolved, and an npm record banned:
/// each on its own row with tool, rule id and severity word, apart from the
/// advisories, the unresolved ones in the first group.
#[trace("FR-144-AC-18")]
#[test]
fn policy_findings_render_on_their_rows_apart_from_advisories() {
    let repo = Repo::new();
    repo.record(
        "denied",
        "pkg:npm/denied-pkg@1.0.0",
        &["disposition_clause: \"C-DISP\""],
    );
    repo.record("unknown", "pkg:pypi/unknown-pkg@2.0.0", &[]);
    repo.record("banned", "pkg:npm/banned-pkg@3.0.0", &[]);
    repo.licence(
        "lic",
        SCANNED,
        &hand_written_sbom(&[
            ("npm/denied-pkg", "1.0.0", Some("GPL-3.0-only")),
            ("pypi/unknown-pkg", "2.0.0", None),
            ("npm/banned-pkg", "3.0.0", Some("MIT")),
        ]),
    );
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);

    let purls: Vec<&str> = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["purl"].as_str().unwrap())
        .collect();
    assert_eq!(
        purls,
        [
            "pkg:npm/banned-pkg@3.0.0",
            "pkg:pypi/unknown-pkg@2.0.0",
            "pkg:npm/denied-pkg@1.0.0",
        ]
    );
    let denied = row(&report, "pkg:npm/denied-pkg@1.0.0");
    assert_eq!(denied["advisories"], json!([]));
    let finding = &denied["policy_findings"][0];
    assert_eq!(finding["tool"], "licence-policy");
    assert_eq!(finding["rule_id"], "licence-denied");
    assert_eq!(finding["severity"], "denied");
    assert_eq!(finding["resolution"]["state"], "resolved");
    assert_eq!(finding["resolution"]["attested_by"], "reviewer-1");
    let unknown = &row(&report, "pkg:pypi/unknown-pkg@2.0.0")["policy_findings"][0];
    assert_eq!(unknown["rule_id"], "licence-unknown");
    assert_eq!(unknown["message"], "no licence declared");
    assert_eq!(unknown["resolution"]["state"], "unresolved");
    assert_eq!(unknown["resolution"]["reason"], "no disposition clause");
    let banned = row(&report, "pkg:npm/banned-pkg@3.0.0");
    assert_eq!(banned["policy_findings"][0]["rule_id"], "package-banned");
    assert_eq!(banned["policy_findings"][0]["severity"], "banned");
    assert_eq!(banned["unresolved_policy_finding"], true);
    assert_eq!(banned["unresolved_advisory"], false);

    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(
        markdown
            .contains("licence-policy package-banned pkg:npm/banned-pkg@3.0.0 (severity: banned;"),
        "{markdown}"
    );
    assert!(markdown.contains("unresolved policy finding"), "{markdown}");
}

/// Not run, vacuous, and a record absent from `evaluated` each state
/// their own status; none states `no policy findings`; a finding for a purl with
/// no record is appended as unmatched. A non-instant scan timestamp is refused at write.
#[trace("FR-144-AC-19", "NFR-030-AC-5")]
#[test]
fn a_row_states_why_it_has_no_policy_verdict_and_never_allowed() {
    let repo = Repo::new();
    repo.record("clean", "pkg:npm/clean-pkg@1.0.0", &[]);
    repo.record("later", "pkg:npm/later-pkg@1.0.0", &[]);
    let binding = repo.binding(&["C-DISP"]);
    let statuses = |report: &Value| -> Vec<String> {
        report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["policy_status"]["state"].as_str().unwrap().to_owned())
            .collect()
    };

    let not_run = report_json(&repo, &binding, &[]);
    assert_eq!(
        statuses(&not_run),
        ["policy findings not assessed: licence-policy not run"; 2]
    );
    assert!(text(&repo.report(&binding, &[]).stdout).contains("- licence-policy: not run"));

    let vacuous_sbom = r#"{"bomFormat":"CycloneDX","components":[]}"#;
    repo.licence("vacuous", SCANNED, vacuous_sbom);
    assert_eq!(
        statuses(&report_json(&repo, &binding, &[])),
        ["policy findings not assessed: licence-policy scan vacuous"; 2]
    );

    let sbom = hand_written_sbom(&[
        ("npm/clean-pkg", "1.0.0", Some("MIT")),
        ("npm/ghost-pkg", "9.9.9", Some("GPL-3.0-only")),
    ]);
    repo.licence("vacuous", "2026-08-03T00:00:00.000Z", &sbom);
    let read = report_json(&repo, &binding, &[]);
    let clean = row(&read, "pkg:npm/clean-pkg@1.0.0");
    assert_eq!(
        clean["policy_status"]["state"],
        "no policy findings in the scan read"
    );
    assert_eq!(
        clean["policy_status"]["scan_timestamp"],
        "2026-08-03T00:00:00.000Z"
    );
    assert!(
        clean["policy_status"]["ruleset"]
            .as_str()
            .unwrap()
            .contains("GPL-3.0-only")
    );
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(
        markdown.contains("no policy findings in the scan read (licence-policy, 2026-08-03T00:00:00.000Z, ruleset: "),
        "{markdown}"
    );
    // No record is ever stated allowed: no word `allowed` stands alone in either rendering.
    let json_text = serde_json::to_string(&read).unwrap();
    for rendering in [&markdown, &json_text] {
        assert!(
            !rendering
                .split(|c: char| !(c.is_alphanumeric() || c == '-'))
                .any(|word| word == "allowed"),
            "{rendering}"
        );
    }
    assert_eq!(
        row(&read, "pkg:npm/later-pkg@1.0.0")["policy_status"]["state"],
        "not evaluated by the licence-policy scan read"
    );
    assert_eq!(
        read["unmatched_policy_findings"][0]["package"],
        "pkg:npm/ghost-pkg@9.9.9"
    );
    assert_eq!(read["unmatched_policy_findings"][0]["reason"], "no record");
    assert!(text(&repo.report(&binding, &[]).stdout).contains("## Unmatched policy findings"));

    // A scan whose timestamp is not an instant never reaches the store, so the
    // report never meets an unordered scan: the write is refused and the
    // retained scan still states its verdict.
    let parsed = quoin_evidence::adapters::parse_licence_policy(&sbom, LICENCE_POLICY).unwrap();
    let garbled = FindingRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("garbled"),
        tool: "licence-policy".to_owned(),
        evidence_kind: None,
        timestamp: "not an instant".to_owned(),
        ruleset: parsed.ruleset,
        rules_evaluated: parsed.rules_evaluated,
        findings: parsed.findings,
        evaluated: parsed.evaluated,
    };
    let refused = write_scan(&mut DiskEvidence::new(repo.path()), &garbled).unwrap_err();
    assert!(refused.to_string().contains("canonical UTC"), "{refused}");
    assert!(
        text(&repo.report(&binding, &[]).stdout).contains("no policy findings in the scan read")
    );
}

/// One disposition attested between an advisory scan and a later
/// `licence-policy` scan leaves the advisory resolved and the ban finding
/// unresolved, and the row states the scope.
#[trace("FR-144-AC-20")]
#[test]
fn a_disposition_does_not_cover_a_later_policy_scan() {
    let repo = Repo::new();
    repo.record(
        "anyhow",
        "pkg:cargo/anyhow@1.0.102",
        &["disposition_clause: \"C-DISP\""],
    );
    repo.audit(&[("RUSTSEC-2026-0190", "anyhow", "1.0.102")]);
    let ban = "format: licence-policy-v1\nallow: [MIT]\nban:\n  - purl: pkg:cargo/anyhow\n";
    let sbom = hand_written_sbom(&[("cargo/anyhow", "1.0.102", Some("MIT"))]);
    let parsed = quoin_evidence::adapters::parse_licence_policy(&sbom, ban).unwrap();
    repo.store(&FindingRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("lic"),
        tool: "licence-policy".to_owned(),
        evidence_kind: None,
        timestamp: "2026-08-02T00:00:00.000Z".to_owned(),
        ruleset: parsed.ruleset,
        rules_evaluated: parsed.rules_evaluated,
        findings: parsed.findings,
        evaluated: parsed.evaluated,
    });
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    let anyhow = row(&report, "pkg:cargo/anyhow@1.0.102");
    assert_eq!(anyhow["advisories"][0]["resolution"]["state"], "resolved");
    assert_eq!(anyhow["policy_findings"][0]["rule_id"], "package-banned");
    assert_eq!(
        anyhow["policy_findings"][0]["resolution"]["state"],
        "unresolved"
    );
    assert_eq!(
        anyhow["policy_findings"][0]["resolution"]["reason"],
        "scan newer than attestation"
    );
    assert!(
        anyhow["disposition_scope"]
            .as_str()
            .unwrap()
            .contains("at or before its attestation")
    );
    let markdown = text(&repo.report(&binding, &[]).stdout);
    assert!(markdown.contains("- Disposition scope: "), "{markdown}");
}

#[trace("FR-144-AC-21", "FR-144-AC-23")]
#[test]
fn a_matching_vex_statement_is_authored_row_data_separate_from_resolution() {
    let repo = Repo::new();
    repo.record(
        "matched",
        "pkg:cargo/matched@1.0.0",
        &[
            "disposition_clause: \"C-DISP\"",
            "vex_statements:",
            "  - advisory: RUSTSEC-SYNTHETIC-1",
            "    status: not_affected",
            "    justification: vulnerable_code_not_present",
            "    impact_statement: synthetic impact details",
            "    action_statement: synthetic action details",
            "    assessed_by: synthetic reviewer",
            "    assessed_at: '2026-08-02'",
            "    evidence_refs: [evidence://review/synthetic-1]",
        ],
    );
    repo.record("absent", "pkg:cargo/absent@1.0.0", &[]);
    repo.record(
        "mismatch",
        "pkg:cargo/mismatch@1.0.0",
        &[
            "vex_statements:",
            "  - advisory: RUSTSEC-SYNTHETIC-OTHER",
            "    status: under_investigation",
            "    assessed_by: synthetic reviewer",
            "    assessed_at: '2026-08-02'",
        ],
    );
    repo.audit(&[
        ("RUSTSEC-SYNTHETIC-1", "matched", "1.0.0"),
        ("RUSTSEC-SYNTHETIC-2", "absent", "1.0.0"),
        ("RUSTSEC-SYNTHETIC-3", "mismatch", "1.0.0"),
    ]);
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);

    let matched = &row(&report, "pkg:cargo/matched@1.0.0")["advisories"][0];
    assert_eq!(matched["rule_id"], "RUSTSEC-SYNTHETIC-1");
    assert_eq!(matched["resolution"]["state"], "resolved");
    assert_eq!(matched["vex_statement"]["status"], "not_affected");
    assert_eq!(
        matched["vex_statement"]["justification"],
        "vulnerable_code_not_present"
    );
    assert_eq!(
        matched["vex_statement"]["impact_statement"],
        "synthetic impact details"
    );
    assert_eq!(
        matched["vex_statement"]["action_statement"],
        "synthetic action details"
    );
    assert_eq!(
        matched["vex_statement"]["assessed_by"],
        "synthetic reviewer"
    );
    assert_eq!(matched["vex_statement"]["assessed_at"], "2026-08-02");
    assert_eq!(
        matched["vex_statement"]["evidence_refs"],
        json!(["evidence://review/synthetic-1"])
    );
    assert_eq!(
        row(&report, "pkg:cargo/absent@1.0.0")["advisories"][0]["vex_statement"],
        "no statement"
    );
    assert_eq!(
        row(&report, "pkg:cargo/mismatch@1.0.0")["advisories"][0]["vex_statement"],
        "no statement"
    );
    let markdown = text(&repo.report(&binding, &[]).stdout);
    let matched_markdown = markdown
        .split("## pkg:cargo/matched@1.0.0")
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap();
    let matched_advisory = matched_markdown
        .lines()
        .find(|line| line.contains("RUSTSEC-SYNTHETIC-1"))
        .unwrap();
    for field in [
        "VEX: statement (status: not_affected; assessed by synthetic reviewer; assessed at 2026-08-02)",
        "justification: vulnerable_code_not_present",
        "impact: synthetic impact details",
        "action: synthetic action details",
        "evidence: evidence://review/synthetic-1",
    ] {
        assert!(matched_advisory.contains(field), "{matched_advisory}");
    }
    assert!(matched_advisory.starts_with("  - cargo-audit RUSTSEC-SYNTHETIC-1 "));
    assert!(
        markdown.contains("resolved: accepted_risk by reviewer-1"),
        "{markdown}"
    );
    assert!(markdown.contains("VEX: no statement"), "{markdown}");
}

#[trace("FR-144-AC-21")]
#[test]
fn authored_vex_statuses_are_copied_without_derivation_from_resolution() {
    let repo = Repo::new();
    let authored = [
        ("not_affected", "pkg:cargo/vex-not-affected@1.0.0"),
        ("affected", "pkg:cargo/vex-affected@1.0.0"),
        ("fixed", "pkg:cargo/vex-fixed@1.0.0"),
        (
            "under_investigation",
            "pkg:cargo/vex-under-investigation@1.0.0",
        ),
    ];
    for (index, (status, purl)) in authored.iter().enumerate() {
        let advisory = format!("RUSTSEC-VEX-STATUS-{index}");
        repo.record(
            &format!("vex-{index}"),
            purl,
            &[
                "disposition_clause: \"C-DISP\"",
                "vex_statements:",
                &format!("  - advisory: {advisory}"),
                &format!("    status: {status}"),
                "    assessed_by: human author",
                "    assessed_at: '2026-08-02'",
            ],
        );
    }
    repo.record(
        "vex-absent",
        "pkg:cargo/vex-absent@1.0.0",
        &["disposition_clause: \"C-DISP\""],
    );
    repo.record(
        "vex-mismatch",
        "pkg:cargo/vex-mismatch@1.0.0",
        &[
            "disposition_clause: \"C-DISP\"",
            "vex_statements:",
            "  - advisory: RUSTSEC-VEX-STATUS-OTHER",
            "    status: not_affected",
            "    assessed_by: human author",
            "    assessed_at: '2026-08-02'",
        ],
    );
    let findings = authored
        .iter()
        .enumerate()
        .map(|(index, (_, purl))| {
            (
                format!("RUSTSEC-VEX-STATUS-{index}"),
                purl.strip_prefix("pkg:cargo/")
                    .and_then(|name| name.split('@').next())
                    .expect("Cargo package name in purl")
                    .to_owned(),
                "1.0.0".to_owned(),
            )
        })
        .collect::<Vec<_>>();
    let mut findings = findings;
    findings.extend([
        (
            "RUSTSEC-VEX-STATUS-ABSENT".to_owned(),
            "vex-absent".to_owned(),
            "1.0.0".to_owned(),
        ),
        (
            "RUSTSEC-VEX-STATUS-MISMATCH".to_owned(),
            "vex-mismatch".to_owned(),
            "1.0.0".to_owned(),
        ),
    ]);
    let findings = findings
        .iter()
        .map(|(advisory, name, version)| (advisory.as_str(), name.as_str(), version.as_str()))
        .collect::<Vec<_>>();
    repo.audit(&findings);
    let binding = repo.binding(&["C-DISP"]);
    let report = report_json(&repo, &binding, &[]);
    let mut resolution_states = Vec::new();
    for (status, purl) in authored {
        let advisory = &row(&report, purl)["advisories"][0];
        assert_eq!(advisory["vex_statement"]["status"], status);
        resolution_states.push(advisory["resolution"]["state"].clone());
    }
    assert_eq!(
        row(&report, "pkg:cargo/vex-absent@1.0.0")["advisories"][0]["vex_statement"],
        "no statement"
    );
    assert_eq!(
        row(&report, "pkg:cargo/vex-mismatch@1.0.0")["advisories"][0]["vex_statement"],
        "no statement"
    );
    assert!(
        resolution_states
            .iter()
            .all(|state| state == &resolution_states[0]),
        "resolution remains a separate fact while authored VEX statuses vary: {resolution_states:?}"
    );
}

#[trace("FR-144-AC-23")]
#[test]
fn an_affected_vex_statement_does_not_resolve_an_unresolved_advisory() {
    let repo = Repo::new();
    repo.record(
        "affected",
        "pkg:cargo/affected@1.0.0",
        &[
            "vex_statements:",
            "  - advisory: RUSTSEC-SYNTHETIC-AFFECTED",
            "    status: affected",
            "    justification: synthetic_affected_reason",
            "    impact_statement: synthetic affected impact",
            "    action_statement: synthetic mitigation",
            "    assessed_by: synthetic assessor",
            "    assessed_at: '2026-08-02'",
            "    evidence_refs: [evidence://synthetic/affected]",
        ],
    );
    repo.audit(&[("RUSTSEC-SYNTHETIC-AFFECTED", "affected", "1.0.0")]);
    let binding = repo.binding(&[]);
    let report = report_json(&repo, &binding, &[]);
    let row = row(&report, "pkg:cargo/affected@1.0.0");
    let advisory = &row["advisories"][0];

    assert_eq!(advisory["rule_id"], "RUSTSEC-SYNTHETIC-AFFECTED");
    assert_eq!(advisory["resolution"]["state"], "unresolved");
    assert_eq!(advisory["resolution"]["reason"], "no disposition clause");
    assert_eq!(advisory["vex_statement"]["status"], "affected");
    assert_eq!(advisory["vex_statement"]["state"], "statement");
    assert!(advisory["resolution"].get("status").is_none());
    assert_eq!(row["unresolved_advisory"], true);

    let markdown = text(&repo.report(&binding, &[]).stdout);
    let affected_row = markdown
        .split("## pkg:cargo/affected@1.0.0")
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap();
    let advisory_line = affected_row
        .lines()
        .find(|line| line.contains("RUSTSEC-SYNTHETIC-AFFECTED"))
        .unwrap();
    assert!(
        advisory_line
            .contains("unresolved: no disposition clause; VEX: statement (status: affected"),
        "{advisory_line}"
    );
    assert!(advisory_line.contains("synthetic affected impact"));
    assert!(advisory_line.contains("synthetic mitigation"));
    assert!(advisory_line.contains("evidence://synthetic/affected"));
}

#[trace("FR-144-AC-22")]
#[test]
fn stale_vex_requires_every_applicable_scan_to_be_read_and_unambiguous() {
    let make_record = |repo: &Repo| {
        repo.record(
            "vex",
            "pkg:npm/example@1.0.0",
            &[
                "vex_statements:",
                "  - advisory: OSV-SYNTHETIC-1",
                "    status: under_investigation",
                "    assessed_by: synthetic reviewer",
                "    assessed_at: '2026-08-02'",
            ],
        );
    };
    let raw = r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/example@1.0.0"},"vulnerabilities":[],"groups":[]}]}]}"#;
    let report_state = |repo: &Repo, binding: &Path| {
        report_json(repo, binding, &[])["rows"][0]["vex_statements"][0]["state"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    let stale = Repo::new();
    make_record(&stale);
    stale.store(&scan_record_at(
        "osv-scanner",
        "osv-clean",
        raw,
        "2026-08-03T00:00:00.000Z",
        false,
    ));
    let stale_binding = stale.binding(&[]);
    assert_eq!(report_state(&stale, &stale_binding), "stale statement");
    let markdown = text(&stale.report(&stale_binding, &[]).stdout);
    assert!(markdown.contains("stale statement"), "{markdown}");

    let unavailable = Repo::new();
    make_record(&unavailable);
    assert_eq!(
        report_state(&unavailable, &unavailable.binding(&[])),
        "statement"
    );

    let unordered = Repo::new();
    make_record(&unordered);
    let garbled = scan_record_at("osv-scanner", "osv-unordered", raw, "not-an-instant", false);
    assert!(write_scan(&mut DiskEvidence::new(unordered.path()), &garbled).is_err());
    assert_eq!(
        report_state(&unordered, &unordered.binding(&[])),
        "statement"
    );

    let vacuous = Repo::new();
    make_record(&vacuous);
    vacuous.store(&scan_record_at(
        "osv-scanner",
        "osv-vacuous",
        raw,
        "2026-08-03T00:00:00.000Z",
        true,
    ));
    assert_eq!(report_state(&vacuous, &vacuous.binding(&[])), "statement");
}

#[trace("FR-144-AC-22")]
#[test]
fn stale_vex_is_not_masked_by_other_ids_and_requires_all_tools_read() {
    let make_record = |repo: &Repo, purl: &str| {
        repo.record(
            "vex",
            purl,
            &[
                "vex_statements:",
                "  - advisory: OSV-SYNTHETIC-OLD",
                "    status: under_investigation",
                "    assessed_by: synthetic reviewer",
                "    assessed_at: '2026-08-02'",
            ],
        );
    };
    let report_state = |repo: &Repo, binding: &Path| {
        report_json(repo, binding, &[])["rows"][0]["vex_statements"][0]["state"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    let other_live_advisory = Repo::new();
    make_record(&other_live_advisory, "pkg:npm/example@1.0.0");
    let live = r#"{"results":[{"packages":[{"package":{"name":"example","version":"1.0.0","ecosystem":"npm","purl":"pkg:npm/example@1.0.0"},"vulnerabilities":[{"id":"OSV-SYNTHETIC-LIVE"}],"groups":[]}]}]}"#;
    other_live_advisory.store(&scan_record(
        "osv-scanner",
        "osv-live-advisory",
        live,
        false,
    ));
    let other_binding = other_live_advisory.binding(&[]);
    let other_report = report_json(&other_live_advisory, &other_binding, &[]);
    assert_eq!(
        report_state(&other_live_advisory, &other_binding),
        "stale statement"
    );
    assert_eq!(
        row(&other_report, "pkg:npm/example@1.0.0")["advisories"][0]["rule_id"],
        "OSV-SYNTHETIC-LIVE"
    );

    let possible_match = Repo::new();
    make_record(&possible_match, "pkg:npm/example@1.0.0");
    let no_purl = r#"{"results":[{"packages":[{"package":{"name":"example","version":"1.0.0","ecosystem":"npm"},"vulnerabilities":[{"id":"OSV-SYNTHETIC-AMBIGUOUS"}],"groups":[]}]}]}"#;
    possible_match.store(&scan_record(
        "osv-scanner",
        "osv-possible-match",
        no_purl,
        false,
    ));
    let possible_binding = possible_match.binding(&[]);
    let possible_report = report_json(&possible_match, &possible_binding, &[]);
    assert_eq!(
        report_state(&possible_match, &possible_binding),
        "statement"
    );
    assert_eq!(possible_report["unmatched"][0]["reason"], "no purl");

    let partial_cargo_scans = Repo::new();
    make_record(&partial_cargo_scans, "pkg:cargo/example@1.0.0");
    partial_cargo_scans.store(&scan_record(
        "cargo-audit",
        "cargo-audit-clean",
        &audit_document(&[]),
        false,
    ));
    let partial_binding = partial_cargo_scans.binding(&[]);
    let partial_report = report_json(&partial_cargo_scans, &partial_binding, &[]);
    assert_eq!(
        report_state(&partial_cargo_scans, &partial_binding),
        "statement"
    );
    assert_eq!(partial_report["scans"][0]["tool"], "cargo-audit");
    assert_eq!(partial_report["scans"][0]["state"], "read");
    assert_eq!(partial_report["scans"][1]["tool"], "cargo-deny");
    assert_eq!(partial_report["scans"][1]["state"], "not run");
}

#[trace("FR-144-AC-17")]
#[test]
fn unsupported_purl_is_in_the_last_group_and_never_claims_clean_advisory_coverage() {
    let repo = Repo::new();
    repo.record("unsupported", "pkg:lake/example@1.0.0", &[]);
    repo.record(
        "past",
        "pkg:cargo/past@1.0.0",
        &["version: \"1.0.0\"", "end_of_support: \"2026-05-31\""],
    );
    repo.record("unresolved", "pkg:cargo/unresolved@1.0.0", &[]);
    repo.audit(&[("RUSTSEC-SYNTHETIC-1", "unresolved", "1.0.0")]);
    let binding = repo.binding(&[]);
    let report = report_json(&repo, &binding, &[]);
    let purls = report["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["purl"].as_str().unwrap())
        .collect::<Vec<_>>();

    assert_eq!(
        purls,
        [
            "pkg:cargo/unresolved@1.0.0",
            "pkg:cargo/past@1.0.0",
            "pkg:lake/example@1.0.0",
        ]
    );
    let unsupported = row(&report, "pkg:lake/example@1.0.0");
    assert_eq!(unsupported["no_advisory_reported_by"], json!([]));
    let markdown = text(&repo.report(&binding, &[]).stdout);
    let row = markdown
        .split("## pkg:lake/example@1.0.0")
        .nth(1)
        .unwrap()
        .split("\n## ")
        .next()
        .unwrap();
    assert!(
        row.contains("advisories not assessed: unsupported purl type"),
        "{row}"
    );
    assert!(!row.contains("free of advisories"), "{row}");
}

/// An unmatched no-purl finding could belong to an evaluated record, so the row
/// states why it cannot be called clean (FR-144's closed status list names it).
#[trace("FR-144-AC-19", "NFR-030-AC-5")]
#[test]
fn an_unmatched_finding_that_could_belong_blocks_a_clean_statement() {
    let repo = Repo::new();
    repo.record("clean", "pkg:npm/clean-pkg@1.0.0", &[]);
    let binding = repo.binding(&["C-DISP"]);
    let sbom = r#"{"bomFormat":"CycloneDX","components":[
        {"name":"clean-pkg","version":"1.0.0","purl":"pkg:npm/clean-pkg@1.0.0","licenses":[{"license":{"id":"MIT"}}]},
        {"name":"mystery","version":"2"}]}"#;
    repo.licence("lic", SCANNED, sbom);
    let report = report_json(&repo, &binding, &[]);
    assert_eq!(
        row(&report, "pkg:npm/clean-pkg@1.0.0")["policy_status"]["state"],
        "policy findings not assessed: an unmatched licence-policy finding could belong to this record"
    );
    assert_eq!(report["unmatched_policy_findings"][0]["reason"], "no purl");
}

/// The dossier and the report share the FR-144 library builder.
#[trace("FR-197-AC-1", "FR-197-AC-6", "FR-197-AC-7", "FR-197-AC-10")]
#[test]
fn dossier_soup_rows_equal_the_report_and_pass_optional_source_inputs() {
    let (repo, binding) = standard();
    let records = repo.path().join("selected-records");
    std::fs::rename(repo.records(), &records).unwrap();
    let support = repo.write("support.json", &json!([{
        "purl":"pkg:cargo/zed@1.0.0", "support_status":"supported", "end_of_support":"2027-01-01", "source":"https://example.invalid/support"
    }]));
    let report = report_json(
        &repo,
        &binding,
        &[
            "--records",
            records.to_str().unwrap(),
            "--support",
            support.to_str().unwrap(),
        ],
    );
    let out = repo.path().join("dossier");
    let run = || {
        quoin(
            repo.home.path(),
            &[
                "dossier",
                "generate",
                "--doc",
                "soup",
                "--scope",
                repo.path().to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--version",
                "1",
                "--as-of",
                AS_OF,
                "--soup-binding",
                binding.to_str().unwrap(),
                "--soup-records",
                records.to_str().unwrap(),
                "--soup-support",
                support.to_str().unwrap(),
                "--json",
            ],
        )
    };
    let generated = run();
    assert_eq!(generated.status.code(), Some(1), "{generated:?}");
    let file = out.join("DOS-SOUP.md");
    let first = std::fs::read_to_string(&file).unwrap();
    let rows: Vec<_> = first
        .lines()
        .filter(|line| line.starts_with("| pkg:"))
        .collect();
    let source = report["rows"].as_array().unwrap();
    assert_eq!(rows.len(), source.len());
    for (rendered, source) in rows.iter().zip(source) {
        assert!(rendered.starts_with(&format!(
            "| {} | {} |",
            source["purl"].as_str().unwrap(),
            source["version"].as_str().unwrap()
        )));
        assert!(rendered.contains(source["policy_status"]["state"].as_str().unwrap()));
        assert!(rendered.contains(source["support_status"]["value"].as_str().unwrap()));
        assert!(rendered.contains(source["end_of_support"]["value"].as_str().unwrap()));
        for advisory in source["advisories"].as_array().unwrap() {
            assert!(rendered.contains(advisory["rule_id"].as_str().unwrap()));
            assert!(rendered.contains(advisory["resolution"]["state"].as_str().unwrap()));
        }
    }
    assert!(first.contains("accepted_risk by reviewer-1"));
    assert!(first.contains("https://example.invalid/support"));
    assert!(!first.contains("allowed"));
    std::fs::write(repo.path().join("sbom.json"), "unreadable inventory").unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(first, std::fs::read_to_string(&file).unwrap());
    std::fs::remove_file(repo.path().join("sbom.json")).unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(first, std::fs::read_to_string(&file).unwrap());
    std::fs::create_dir_all(repo.records()).unwrap();
    repo.record(
        "added",
        "pkg:cargo/added@1.0.0",
        &["serves: []", "known_anomalies: []"],
    );
    // Put this new record into the explicitly selected source directory.
    std::fs::rename(repo.records().join("added.md"), records.join("added.md")).unwrap();
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(&file)
            .unwrap()
            .matches("| pkg:cargo/added@1.0.0 |")
            .count(),
        1
    );
    assert_eq!(
        report_json(&repo, &binding, &["--records", records.to_str().unwrap()])["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["purl"] == "pkg:cargo/added@1.0.0")
            .count(),
        1
    );
}

#[trace("FR-197-AC-5", "FR-197-AC-8", "FR-197-AC-9")]
#[test]
fn dossier_soup_cli_binding_and_time_failures_keep_exit_and_no_write_contracts() {
    let repo = Repo::new();
    let out = repo.path().join("out");
    let run = |extra: &[&str]| {
        let mut args = vec![
            "dossier",
            "generate",
            "--doc",
            "soup",
            "--scope",
            repo.path().to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--version",
            "1",
            "--json",
        ];
        args.extend_from_slice(extra);
        quoin(repo.home.path(), &args)
    };
    // An RMM binding does not select the SOUP source or require time.
    let no_source = run(&["--clause-binding", "does-not-exist"]);
    assert_eq!(no_source.status.code(), Some(1), "{no_source:?}");
    let payload: Value = serde_json::from_slice(&no_source.stdout).unwrap();
    assert_eq!(
        payload["documents"][0]["gaps"][0]["gap_kind"],
        "no_clause_binding"
    );
    assert!(
        !std::fs::read_to_string(out.join("DOS-SOUP.md"))
            .unwrap()
            .contains("as_of:")
    );
    std::fs::remove_dir_all(&out).unwrap();
    let no_time = run(&["--soup-binding", "missing-binding"]);
    assert_eq!(no_time.status.code(), Some(2), "{no_time:?}");
    assert!(!out.exists());
    let unreadable = run(&[
        "--soup-binding",
        "missing-binding",
        "--as-of",
        AS_OF,
        "--doc",
        "stub-a",
    ]);
    assert_eq!(unreadable.status.code(), Some(3), "{unreadable:?}");
    let payload: Value = serde_json::from_slice(&unreadable.stdout).unwrap();
    assert_eq!(payload["source_failure"]["source"], "quoin soup report");
    assert!(text(&unreadable.stderr).contains("missing-binding"));
    assert!(
        !out.exists(),
        "no selected document is written after a source failure"
    );
}

/// The rendered Markdown block of one record's row.
fn block<'a>(markdown: &'a str, purl: &str) -> &'a str {
    let start = markdown.find(&format!("## {purl}\n")).unwrap();
    let rest = &markdown[start..];
    rest.find("\n## ").map_or(rest, |end| &rest[..end])
}

#[trace("FR-144-AC-24")]
#[test]
fn each_row_states_the_supplier_and_licence_its_record_carries() {
    let repo = Repo::new();
    repo.record(
        "stated",
        "pkg:cargo/stated@1.0.0",
        &["supplier: \"Example Supplier\"", "license: \"MIT\""],
    );
    repo.record("bare", "pkg:cargo/bare@1.0.0", &[]);
    repo.record(
        "fact",
        "pkg:cargo/fact@1.0.0",
        &["license_fact_ref: \"ix://example/licence/1\""],
    );
    let binding = repo.binding(&["C-OTHER"]);

    let output = repo.report(&binding, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let markdown = text(&output.stdout);
    let stated = block(&markdown, "pkg:cargo/stated@1.0.0");
    assert!(
        stated.contains("- Supplier: Example Supplier\n"),
        "{stated}"
    );
    assert!(stated.contains("- Licence: MIT\n"), "{stated}");
    let bare = block(&markdown, "pkg:cargo/bare@1.0.0");
    assert!(bare.contains("- Supplier: not stated\n"), "{bare}");
    assert!(bare.contains("- Licence: not stated\n"), "{bare}");
    let fact = block(&markdown, "pkg:cargo/fact@1.0.0");
    assert!(
        fact.contains("- Licence: licence fact: ix://example/licence/1\n"),
        "{fact}"
    );

    let report = report_json(&repo, &binding, &[]);
    let stated = row(&report, "pkg:cargo/stated@1.0.0");
    assert_eq!(stated["supplier"], "Example Supplier");
    assert_eq!(stated["license"], "MIT");
    assert_eq!(stated["license_fact_ref"], Value::Null);
    let bare = row(&report, "pkg:cargo/bare@1.0.0");
    assert_eq!(bare["supplier"], "not stated");
    assert_eq!(bare["license"], "not stated");
    let fact = row(&report, "pkg:cargo/fact@1.0.0");
    assert_eq!(fact["license"], Value::Null);
    assert_eq!(fact["license_fact_ref"], "ix://example/licence/1");
}

#[trace("FR-144-AC-27")]
#[test]
fn a_record_with_both_a_licence_and_a_licence_fact_refuses_the_report() {
    let repo = Repo::new();
    repo.record(
        "both",
        "pkg:cargo/both@1.0.0",
        &[
            "license: \"MIT\"",
            "license_fact_ref: \"ix://example/licence/1\"",
        ],
    );
    let binding = repo.binding(&["C-OTHER"]);
    let output = repo.report(&binding, &[]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "{}", text(&output.stdout));
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("both `license` and `license_fact_ref`"),
        "{stderr}"
    );
}

#[trace("FR-144-AC-25")]
#[test]
fn a_supplier_or_licence_that_is_not_text_refuses_the_report_naming_the_field() {
    for field in ["supplier", "license", "license_fact_ref"] {
        let repo = Repo::new();
        let line = format!("{field}: 42");
        repo.record("odd", "pkg:cargo/odd@1.0.0", &[&line]);
        let binding = repo.binding(&["C-OTHER"]);
        let output = repo.report(&binding, &[]);
        assert!(!output.status.success(), "{field}");
        assert!(output.stdout.is_empty(), "{field}");
        let stderr = text(&output.stderr);
        assert!(stderr.contains(&format!("`{field}`")), "{stderr}");
    }
}

#[trace("FR-144-AC-26")]
#[test]
fn the_report_reads_modules_from_ix_config_root_ahead_of_ix_home() {
    let repo = Repo::new();
    repo.record("a", "pkg:cargo/a@1.0.0", &[]);
    let binding = repo.binding(&["C-OTHER"]);
    // A registry the module host cannot parse shows which home was read.
    let broken = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(broken.path().join("filament")).unwrap();
    std::fs::write(broken.path().join("filament/registry.json"), "not json").unwrap();
    let good = repo.home.path();
    let run = |config_root: Option<&Path>, ix_home: &Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(["soup", "report", "--as-of", AS_OF])
            .arg("--repo")
            .arg(repo.path())
            .arg("--binding")
            .arg(&binding)
            .env_remove("IX_CONFIG_ROOT")
            .env("IX_HOME", ix_home);
        if let Some(root) = config_root {
            command.env("IX_CONFIG_ROOT", root);
        }
        command.output().unwrap()
    };
    assert!(run(None, good).status.success());
    assert!(!run(None, broken.path()).status.success());
    assert!(run(Some(good), broken.path()).status.success());
    assert!(!run(Some(broken.path()), good).status.success());
}
