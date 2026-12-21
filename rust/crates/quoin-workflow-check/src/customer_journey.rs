// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Regulated customer journey regression over released command interfaces.

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const MODULE: &str = include_str!("../fixtures/customer-journey/v1/manifest.yaml");
const REQUIREMENT: &str = include_str!("../fixtures/customer-journey/v1/FR-001.md");
const RESULTS: &str = include_str!("../fixtures/customer-journey/v1/results.json");
const CUSTOMER: &str = "SyntheticCustomer-REDACT-001";
const RECORD: &str = "spec/evidence/runs/SUITE-ACCEPT-SAMPLE/2026-12-01T00~3A00~3A00Z.json";
const FIXTURE: [(&str, &str); 3] = [
    ("manifest.yaml", MODULE),
    ("spec/FR-001.md", REQUIREMENT),
    ("results.json", RESULTS),
];
const SAMPLE: CaseSpec = CaseSpec {
    id: "REG11-SAMPLE-01",
    expected: Outcome::Passed,
    remove_record: false,
};
const MISSING: CaseSpec = CaseSpec {
    id: "REG11-SAMPLE-MISSING-01",
    expected: Outcome::Failed,
    remove_record: true,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Passed,
    Failed,
    Blocked,
}

#[derive(Clone, Copy)]
struct CaseSpec {
    id: &'static str,
    expected: Outcome,
    remove_record: bool,
}

#[derive(Clone, Copy)]
enum Product {
    Quire,
    Quoin,
    Dossier,
    Ea,
    Suite,
}

impl Product {
    fn name(self) -> &'static str {
        match self {
            Self::Quire => "Quire",
            Self::Quoin => "Quoin",
            Self::Dossier => "Dossier (Quoin)",
            Self::Ea => "Engineering Assurance",
            Self::Suite => "Acceptance suite",
        }
    }

    fn project(self) -> &'static str {
        match self {
            Self::Quire | Self::Quoin | Self::Dossier | Self::Suite => "PLAT",
            Self::Ea => "EA",
        }
    }
}

struct Tool {
    product: Product,
    executable: PathBuf,
    version: &'static str,
}

struct Tools {
    quire: Tool,
    quoin: Tool,
    ea: Tool,
}

impl Tools {
    fn new(quire: &str, quoin: &str, ea: &str) -> Result<Self, String> {
        let tool = |product, path, version| -> Result<Tool, String> {
            Ok(Tool {
                product,
                executable: if path.is_empty() { PathBuf::new() } else { std::path::absolute(path)
                    .map_err(|_| "acceptance: cannot resolve tool path".to_owned())? },
                version,
            })
        };
        Ok(Self {
            quire: tool(Product::Quire, quire, "quire 0.54.3 (engine 0.64.1)")?,
            quoin: tool(Product::Quoin, quoin, "0.39.4")?,
            ea: tool(Product::Ea, ea, "engineering-assurance 0.13.0")?,
        })
    }

    fn all(&self) -> [&Tool; 3] {
        [&self.quire, &self.quoin, &self.ea]
    }
}

#[derive(Debug, Serialize)]
struct Failure {
    outcome: Outcome,
    step: &'static str,
    reason: &'static str,
    product: &'static str,
    source_project: &'static str,
}

impl Failure {
    fn new(outcome: Outcome, product: Product, step: &'static str, reason: &'static str) -> Self {
        Self {
            outcome,
            step,
            reason,
            product: product.name(),
            source_project: product.project(),
        }
    }
}

type CaseResult<T> = Result<T, Failure>;

#[derive(Serialize)]
struct Observation {
    step: &'static str,
    product: &'static str,
    expected: &'static str,
    actual: Value,
    matched: bool,
}

#[derive(Serialize)]
struct CaseReport {
    case_id: &'static str,
    activity: &'static str,
    independent_rehearsal: &'static str,
    client_acceptance: &'static str,
    fixture_revision: u32,
    input_sha256: Vec<(&'static str, String)>,
    supported_stack: Value,
    roles: Value,
    prerequisites: &'static [&'static str],
    expected_result: Outcome,
    expected_gaps: &'static [&'static str],
    observed_gaps: Vec<&'static str>,
    actual_result: Outcome,
    matches_expected: bool,
    failure: Option<Failure>,
    cleanup: &'static str,
    observations: Vec<Observation>,
    evidence: String,
    reproduction: &'static str,
}

const GAPS: &[&str] = &["criticality_unassigned", "safety_class_unassigned"];
const REPLAY: &str = "make acceptance-suite ACCEPTANCE_QUIRE=<pinned-executable> ACCEPTANCE_QUOIN=<pinned-executable> ACCEPTANCE_EA=<pinned-executable> ACCEPTANCE_OUT=<new-directory>";

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn stack(tools: &Tools) -> Value {
    json!({
        "platform": "linux",
        "quire": tools.quire.version,
        "quoin": tools.quoin.version,
        "dossier": "quoin dossier 0.39.4",
        "engineering_assurance": tools.ea.version,
    })
}

struct Case<'a> {
    root: &'a Path,
    observations: Vec<Observation>,
    observed_gaps: Vec<&'static str>,
}

impl Case<'_> {
    fn note(&mut self, product: Product, step: &'static str, expected: &'static str, actual: Value, matched: bool) {
        self.observations.push(Observation { step, product: product.name(), expected, actual, matched });
    }

    // Persist only fixed-label semantic projections. Tool output can contain
    // customer identifiers, arbitrary error text and absolute paths.
    #[implements("IT-004-SC-05")]
    fn check(&mut self, product: Product, step: &'static str, expected: &'static str, matched: bool) -> CaseResult<()> {
        self.note(product, step, expected, json!(matched), matched);
        if matched {
            Ok(())
        } else {
            Err(Failure::new(Outcome::Failed, product, step, "assertion_failed"))
        }
    }

    fn command(&self, tool: &Tool) -> Command {
        let mut command = Command::new(&tool.executable);
        command.env_clear()
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.root.join("home"))
            .env("IX_HOME", self.root.join("ix-home"))
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("XDG_CACHE_HOME", self.root.join("cache"))
            .env("XDG_DATA_HOME", self.root.join("data"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CEILING_DIRECTORIES", self.root)
            .env("LANG", "C")
            .env("TZ", "UTC")
            .current_dir(self.root.join("repo"))
            .stdin(Stdio::null());
        command
    }

    #[implements("IT-004-SC-04")]
    fn version(&mut self, tool: &Tool) -> CaseResult<()> {
        let output = self.command(tool).arg("--version").output();
        let (reason, actual, matched) = match output {
            Ok(output) if output.status.success() => {
                let matched = String::from_utf8_lossy(&output.stdout).trim() == tool.version;
                ("version_mismatch", json!({"version_matches": matched}), matched)
            }
            Ok(output) => ("version_probe_failed", json!({"exit_code": output.status.code()}), false),
            Err(_) => ("executable_unavailable", json!({"started": false}), false),
        };
        self.note(tool.product, "version", tool.version, actual, matched);
        if matched { Ok(()) } else { Err(Failure::new(Outcome::Blocked, tool.product, "version", reason)) }
    }

    fn execute(&mut self, tool: &Tool, product: Product, step: &'static str, args: &[&str], expected_code: i32) -> CaseResult<Output> {
        let output = self.command(tool).args(args).output().map_err(|_| Failure::new(Outcome::Blocked, product, step, "executable_unavailable"))?;
        let matched = output.status.code() == Some(expected_code);
        self.note(product, step, "expected command exit", json!({"expected_exit_code": expected_code, "exit_code": output.status.code()}), matched);
        if matched { Ok(output) } else { Err(Failure::new(Outcome::Failed, product, step, "unexpected_exit")) }
    }

    fn json_output(output: &Output, product: Product, step: &'static str) -> CaseResult<Value> {
        serde_json::from_slice(&output.stdout).map_err(|_| Failure::new(Outcome::Failed, product, step, "invalid_json"))
    }

    fn repo(&self, file: &str) -> PathBuf {
        self.root.join("repo").join(file)
    }

    #[implements("IT-004-SC-02")]
    fn setup(&mut self) -> CaseResult<()> {
        let io = |_| Failure::new(Outcome::Failed, Product::Suite, "fixture_setup", "fixture_io");
        self.check(Product::Suite, "empty_case", "fresh working and configuration directories", fs::read_dir(self.root).map_err(io)?.next().is_none())?;
        fs::create_dir_all(self.repo("spec")).map_err(io)?;
        fs::create_dir(self.root.join("home")).map_err(io)?;
        for (path, content) in FIXTURE {
            quoin_test_support::write_file(&self.repo(path), content.as_bytes()).map_err(io)?;
        }
        Ok(())
    }

    #[implements("IT-004-SC-01", "IT-004-SC-03", "IT-004-SC-05")]
    fn sample(&mut self, tools: &Tools, remove_record: bool) -> CaseResult<()> {
        self.parse_requirement(&tools.quire)?;
        self.record_run(&tools.quoin)?;
        if remove_record {
            fs::remove_file(self.repo(RECORD)).map_err(|_| Failure::new(Outcome::Failed, Product::Suite, "remove_record", "fixture_io"))?;
            self.check(Product::Suite, "remove_record", "deliberate omission of retained run record", !self.repo(RECORD).exists())?;
        }
        self.check_record()?;
        self.generate_dossier(&tools.quoin)?;
        self.inventory_dossier(&tools.ea)
    }

    fn parse_requirement(&mut self, tool: &Tool) -> CaseResult<()> {
        let output = self.execute(tool, Product::Quire, "quire_parse", &["parse", "spec/FR-001.md"], 0)?;
        let parsed = Self::json_output(&output, Product::Quire, "quire_parse")?;
        self.check(Product::Quire, "requirement_identity", "FR-001 and raw synthetic title are present", parsed.pointer("/frontmatter/id").and_then(Value::as_str) == Some("FR-001") && parsed.pointer("/frontmatter/title").and_then(Value::as_str).is_some_and(|title| title.contains(CUSTOMER)))
    }

    fn record_run(&mut self, tool: &Tool) -> CaseResult<()> {
        let output = self.execute(tool, Product::Quoin, "quoin_evidence_record", &[
            "evidence", "record", "--repo", ".", "--module", ".", "--suite", "SUITE-ACCEPT-SAMPLE", "--tool", "sample 1.0.0", "--kind", "Unit", "--adapter", "entries", "--results", "results.json", "--timestamp", "2026-12-01T00:00:00Z", "--json",
        ], 0)?;
        let recorded = Self::json_output(&output, Product::Quoin, "quoin_evidence_record")?;
        self.check(Product::Quoin, "bound_criterion", "only FR-001-AC-1 is bound and no IDs are unmatched", recorded.get("bound") == Some(&json!(["FR-001-AC-1"])) && recorded.get("unmatched") == Some(&json!([])))
    }

    #[implements("IT-004-SC-03")]
    fn check_record(&mut self) -> CaseResult<()> {
        let bytes = fs::read(self.repo(RECORD));
        let missing = bytes.as_ref().is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
        self.note(Product::Quoin, "retained_record_present", "retained run record is readable", json!({"readable": bytes.is_ok(), "missing": missing}), bytes.is_ok());
        let bytes = bytes.map_err(|_| Failure::new(Outcome::Failed, Product::Quoin, "retained_record_present", if missing { "record_missing" } else { "record_unreadable" }))?;
        let record: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::new(Outcome::Failed, Product::Quoin, "retained_record_content", "invalid_json"))?;
        self.check(Product::Quoin, "retained_record_content", "exact passing entry, suite, tool and timestamp", record.get("entries") == Some(&json!([{"symbol": "sample::check", "outcome": "pass", "traceIds": ["FR-001-AC-1"]}])) && record.get("suite") == Some(&json!("SUITE-ACCEPT-SAMPLE")) && record.get("tool") == Some(&json!("sample 1.0.0")) && record.get("timestamp") == Some(&json!("2026-12-01T00:00:00Z")))
    }

    fn generate_dossier(&mut self, tool: &Tool) -> CaseResult<()> {
        let output = self.execute(tool, Product::Dossier, "dossier_generate", &["dossier", "generate", "--doc", "srs", "--scope", ".", "--module", ".", "--out", "artifacts", "--version", "1.0", "--json"], 1)?;
        let generated = Self::json_output(&output, Product::Dossier, "dossier_generate")?;
        let gaps = generated.pointer("/documents/0/gaps").and_then(Value::as_array);
        for gap in GAPS {
            if gaps.is_some_and(|items| items.iter().any(|item| item.get("gap_kind").and_then(Value::as_str) == Some(gap) && item.get("subject").and_then(Value::as_str) == Some("FR-001"))) {
                self.observed_gaps.push(gap);
            }
        }
        self.check(Product::Dossier, "dossier_gaps", "DOS-SRS is incomplete with the two named gaps for FR-001", generated.pointer("/documents/0/id").and_then(Value::as_str) == Some("DOS-SRS") && generated.pointer("/documents/0/status").and_then(Value::as_str) == Some("incomplete") && gaps.is_some_and(|items| items.len() == GAPS.len()) && self.observed_gaps == GAPS)?;
        let dossier = fs::read_to_string(self.repo("artifacts/DOS-SRS.md")).map_err(|_| Failure::new(Outcome::Failed, Product::Dossier, "dossier_content", "document_unreadable"))?;
        self.check(Product::Dossier, "dossier_content", "requirement, criterion, synthetic title and both gaps in generated document", ["FR-001", "FR-001-AC-1", CUSTOMER, "criticality_unassigned", "safety_class_unassigned"].iter().all(|item| dossier.contains(item)))
    }

    fn inventory_dossier(&mut self, tool: &Tool) -> CaseResult<()> {
        let request = br#"{"protocol":"engineering-assurance.artifact-subjects-request/v1","directory":"artifacts","output_path":"subjects.json"}"#;
        quoin_test_support::write_file(&self.repo("request.json"), request).map_err(|_| Failure::new(Outcome::Failed, Product::Suite, "ea_request", "fixture_io"))?;
        let output = self.execute(tool, Product::Ea, "artifact_subjects", &["artifact-subjects", "--request", "request.json"], 0)?;
        let inventory = Self::json_output(&output, Product::Ea, "artifact_subjects")?;
        let subjects: Value = fs::read(self.repo("subjects.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).ok_or_else(|| Failure::new(Outcome::Failed, Product::Ea, "artifact_subjects", "subjects_unreadable"))?;
        let dossier = fs::read(self.repo("artifacts/DOS-SRS.md")).map_err(|_| Failure::new(Outcome::Failed, Product::Dossier, "dossier_content", "document_unreadable"))?;
        self.check(Product::Ea, "artifact_identity", "one DOS-SRS.md subject with exact SHA-256 of generated bytes", inventory.get("status") == Some(&json!("written")) && inventory.get("count") == Some(&json!(1)) && subjects == json!([{"name": "DOS-SRS.md", "digest": {"sha256": sha256(&dossier)}}]))
    }
}

#[implements("IT-004-SC-01", "IT-004-SC-02", "IT-004-SC-03", "IT-004-SC-04", "IT-004-SC-05")]
fn run_case(spec: CaseSpec, tools: &Tools) -> CaseReport {
    let mut observations = Vec::new();
    let mut observed_gaps = Vec::new();
    let (failure, cleanup) = match tempfile::tempdir() {
        Ok(root) => {
            let mut case = Case { root: root.path(), observations, observed_gaps };
            let result = (|| {
                case.setup()?;
                if env::consts::OS != "linux" {
                    return Err(Failure::new(Outcome::Blocked, Product::Suite, "platform", "unsupported_platform"));
                }
                for tool in tools.all() { case.version(tool)?; }
                case.sample(tools, spec.remove_record)
            })();
            observations = case.observations;
            observed_gaps = case.observed_gaps;
            if root.close().is_ok() {
                (result.err(), "removed")
            } else {
                (Some(Failure::new(Outcome::Failed, Product::Suite, "cleanup", "cleanup_failed")), "failed")
            }
        }
        Err(_) => (Some(Failure::new(Outcome::Failed, Product::Suite, "fixture_setup", "temporary_directory_unavailable")), "not_created"),
    };
    let actual_result = failure.as_ref().map_or(Outcome::Passed, |failure| failure.outcome);
    let matches_expected = match spec.expected {
        Outcome::Passed => actual_result == Outcome::Passed,
        Outcome::Failed => failure.as_ref().is_some_and(|failure| failure.step == "retained_record_present" && failure.reason == "record_missing") && cleanup == "removed",
        Outcome::Blocked => actual_result == Outcome::Blocked,
    };
    CaseReport {
        case_id: spec.id,
        activity: "automated_regression",
        independent_rehearsal: "not_performed",
        client_acceptance: "not_requested",
        fixture_revision: 1,
        input_sha256: FIXTURE.iter().map(|(path, text)| (*path, sha256(text.as_bytes()))).collect(),
        supported_stack: stack(tools),
        roles: json!({"case_owner": "Delivery", "executor": "Engineering", "rehearsal_reviewer": "independent reviewer"}),
        prerequisites: &["Linux", "pinned tool executables", "synthetic versioned fixture", "fresh isolated case directory"],
        expected_result: spec.expected,
        expected_gaps: if spec.remove_record { &["record_missing"] } else { GAPS },
        observed_gaps,
        actual_result,
        matches_expected,
        failure,
        cleanup,
        observations,
        evidence: format!("{}.json", spec.id),
        reproduction: REPLAY,
    }
}

fn write_report(path: &Path, report: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(report).map_err(|_| "acceptance: cannot serialize report".to_owned())?;
    // The report is built from fixed labels, boolean assertions and digests.
    // Guard the specific redaction sentinel before publishing any evidence.
    if String::from_utf8_lossy(&bytes).contains(CUSTOMER) {
        return Err("acceptance: customer identifier in report".to_owned());
    }
    quoin_test_support::write_file(path, &bytes).map_err(|_| "acceptance: cannot retain report".to_owned())
}

#[implements("IT-004-SC-01", "IT-004-SC-04", "IT-004-SC-05")]
pub(crate) fn run(quire: &str, quoin: &str, ea: &str, output: &str) -> Result<(), String> {
    let tools = Tools::new(quire, quoin, ea)?;
    let output = Path::new(output);
    fs::create_dir(output).map_err(|_| "acceptance: output must be a new directory with an existing parent".to_owned())?;
    let reports = [run_case(SAMPLE, &tools), run_case(MISSING, &tools)];
    for report in &reports {
        write_report(&output.join(&report.evidence), report)?;
    }
    let matched = reports.iter().all(|report| report.matches_expected);
    write_report(&output.join("report.json"), &json!({
        "schema": "quoin.customer-journey-acceptance/v1",
        "suite": "REG11",
        "activity": "automated_regression",
        "independent_rehearsal": "not_performed",
        "client_acceptance": "not_requested",
        "status": if matched { "passed" } else { "failed" },
        "cases": reports,
    }))?;
    if matched { Ok(()) } else { Err("acceptance: unexpected case result; see report.json".to_owned()) }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[trace("IT-004-SC-03")]
    #[test]
    fn missing_record_fails_the_same_assertion_as_a_real_case() {
        let root = tempfile::tempdir().unwrap();
        let mut case = Case { root: root.path(), observations: vec![], observed_gaps: vec![] };
        case.setup().unwrap();
        let record = case.repo(RECORD);
        quoin_test_support::write_file(&record, br#"{"entries":[{"symbol":"sample::check","outcome":"pass","traceIds":["FR-001-AC-1"]}],"suite":"SUITE-ACCEPT-SAMPLE","tool":"sample 1.0.0","timestamp":"2026-12-01T00:00:00Z"}"#).unwrap();
        case.check_record().unwrap();
        fs::remove_file(&record).unwrap();
        let failure = case.check_record().unwrap_err();
        assert_eq!(failure.outcome, Outcome::Failed);
        assert_eq!(failure.step, "retained_record_present");
        assert_eq!(failure.reason, "record_missing");
        assert!(!case.observations.last().unwrap().matched);
    }

    #[trace("IT-004-SC-02", "IT-004-SC-04", "IT-004-SC-05")]
    #[test]
    fn unavailable_tool_reports_blocked_cases_in_two_fresh_runs() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join(CUSTOMER);
        let missing = missing.to_str().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        for output in [&first, &second] {
            let result = run(missing, missing, missing, output.to_str().unwrap());
            assert!(result.is_err());
            let bytes = fs::read(output.join("report.json")).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            let report: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(report["status"], "failed");
            assert_eq!(report["activity"], "automated_regression");
            assert_eq!(report["independent_rehearsal"], "not_performed");
            assert_eq!(report["client_acceptance"], "not_requested");
            let cases = report["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 2);
            for case in cases {
                assert_eq!(case["actual_result"], "blocked");
                assert_eq!(case["failure"]["reason"], "executable_unavailable");
                assert_eq!(case["cleanup"], "removed");
                assert_eq!(case["observations"][0]["step"], "empty_case");
                assert_eq!(case["observations"][0]["matched"], true);
                let evidence = output.join(case["evidence"].as_str().unwrap());
                let retained = fs::read(&evidence).unwrap();
                assert!(!String::from_utf8_lossy(&retained).contains(CUSTOMER));
                assert_eq!(serde_json::from_slice::<Value>(&retained).unwrap(), *case);
            }
        }
        assert_eq!(fs::read(first.join("report.json")).unwrap(), fs::read(second.join("report.json")).unwrap());
        assert!(run(missing, missing, missing, first.to_str().unwrap()).is_err());
    }

    #[trace("IT-004-SC-02")]
    #[test]
    fn case_state_and_configuration_are_isolated() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let mut first_case = Case { root: first.path(), observations: vec![], observed_gaps: vec![] };
        let mut second_case = Case { root: second.path(), observations: vec![], observed_gaps: vec![] };
        first_case.setup().unwrap();
        quoin_test_support::write_file(&first_case.repo(RECORD), b"old run").unwrap();
        fs::write(first.path().join("home/customer-secret"), CUSTOMER).unwrap();
        second_case.setup().unwrap();
        assert!(!second_case.repo(RECORD).exists());
        assert!(!second.path().join("home/customer-secret").exists());
        let tools = Tools::new("/missing", "/missing", "/missing").unwrap();
        let command = second_case.command(&tools.quire);
        assert_eq!(command.get_current_dir(), Some(second_case.repo("").as_path()));
        assert!(command.get_envs().any(|(name, value)| name == "IX_HOME" && value == Some(second.path().join("ix-home").as_os_str())));
        first.close().unwrap();
        second.close().unwrap();
    }
}
