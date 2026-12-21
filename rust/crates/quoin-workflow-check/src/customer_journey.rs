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

mod sample;

const STACK: &[Product] = &[Product::Quire, Product::Quoin, Product::Ea];
const SAMPLE: CaseSpec = CaseSpec {
    id: "REG11-SAMPLE-01",
    fixture_revision: 1,
    fixtures: sample::FIXTURE,
    private_markers: &[sample::CUSTOMER],
    requires: STACK,
    expected_failure: None,
    expected_gaps: sample::GAPS,
    exercise: sample::sample,
};
const MISSING: CaseSpec = CaseSpec {
    id: "REG11-SAMPLE-MISSING-01",
    expected_failure: Some(("retained_record_present", "record_missing")),
    expected_gaps: &["record_missing"],
    exercise: sample::missing,
    ..SAMPLE
};
const CASES: &[CaseSpec] = &[SAMPLE, MISSING];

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
    fixture_revision: u32,
    fixtures: &'static [(&'static str, &'static str)],
    private_markers: &'static [&'static str],
    requires: &'static [Product],
    expected_failure: Option<(&'static str, &'static str)>,
    expected_gaps: &'static [&'static str],
    exercise: fn(&mut Case<'_>, &Tools) -> CaseResult<()>,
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

    fn repository(self) -> &'static str {
        match self {
            Self::Quire => "agent-ix/quire-rs",
            Self::Quoin | Self::Dossier | Self::Suite => "agent-ix/quoin",
            Self::Ea => "agent-ix/engineering-assurance",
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
        let tool = |product, path: &str, version| -> Result<Tool, String> {
            Ok(Tool {
                product,
                executable: if path.is_empty() {
                    PathBuf::new()
                } else {
                    std::path::absolute(path)
                        .map_err(|_| "acceptance: cannot resolve tool path".to_owned())?
                },
                version,
            })
        };
        Ok(Self {
            quire: tool(Product::Quire, quire, "quire 0.57.0 (engine 0.69.0)")?,
            quoin: tool(Product::Quoin, quoin, "0.43.0")?,
            ea: tool(Product::Ea, ea, "engineering-assurance 0.17.2")?,
        })
    }

    fn get(&self, product: Product) -> Option<&Tool> {
        match product {
            Product::Quire => Some(&self.quire),
            Product::Quoin | Product::Dossier => Some(&self.quoin),
            Product::Ea => Some(&self.ea),
            Product::Suite => None,
        }
    }
}

#[derive(Debug, Serialize)]
struct Failure {
    outcome: Outcome,
    step: &'static str,
    reason: &'static str,
    product: &'static str,
    source_project: &'static str,
    source_repository: &'static str,
}

impl Failure {
    fn new(outcome: Outcome, product: Product, step: &'static str, reason: &'static str) -> Self {
        Self {
            outcome,
            step,
            reason,
            product: product.name(),
            source_project: product.project(),
            source_repository: product.repository(),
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
    schema: &'static str,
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

const REPLAY: &str = "make acceptance-suite ACCEPTANCE_QUIRE=<pinned-executable> ACCEPTANCE_QUOIN=<pinned-executable> ACCEPTANCE_EA=<pinned-executable> ACCEPTANCE_OUT=<new-directory>";

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn stack(tools: &Tools) -> Value {
    json!({
        "platform": "linux",
        "quire": tools.quire.version,
        "quoin": tools.quoin.version,
        "dossier": "quoin dossier 0.43.0",
        "engineering_assurance": tools.ea.version,
    })
}

struct Case<'a> {
    root: &'a Path,
    observations: Vec<Observation>,
    observed_gaps: Vec<&'static str>,
}

impl Case<'_> {
    fn note(
        &mut self,
        product: Product,
        step: &'static str,
        expected: &'static str,
        actual: Value,
        matched: bool,
    ) {
        self.observations.push(Observation {
            step,
            product: product.name(),
            expected,
            actual,
            matched,
        });
    }

    // Persist only fixed-label semantic projections. Tool output can contain
    // customer identifiers, arbitrary error text and absolute paths.
    #[implements("IT-004-SC-05")]
    fn check(
        &mut self,
        product: Product,
        step: &'static str,
        expected: &'static str,
        matched: bool,
    ) -> CaseResult<()> {
        self.note(product, step, expected, json!(matched), matched);
        if matched {
            Ok(())
        } else {
            Err(Failure::new(
                Outcome::Failed,
                product,
                step,
                "assertion_failed",
            ))
        }
    }

    fn command(&self, tool: &Tool) -> Command {
        let mut command = Command::new(&tool.executable);
        command
            .env_clear()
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
                (
                    "version_mismatch",
                    json!({"version_matches": matched}),
                    matched,
                )
            }
            Ok(output) => (
                "version_probe_failed",
                json!({"exit_code": output.status.code()}),
                false,
            ),
            Err(_) => ("executable_unavailable", json!({"started": false}), false),
        };
        self.note(tool.product, "version", tool.version, actual, matched);
        if matched {
            Ok(())
        } else {
            Err(Failure::new(
                Outcome::Blocked,
                tool.product,
                "version",
                reason,
            ))
        }
    }

    fn execute(
        &mut self,
        tool: &Tool,
        product: Product,
        step: &'static str,
        args: &[&str],
        expected_code: i32,
    ) -> CaseResult<Output> {
        let output =
            self.command(tool).args(args).output().map_err(|_| {
                Failure::new(Outcome::Blocked, product, step, "executable_unavailable")
            })?;
        let matched = output.status.code() == Some(expected_code);
        self.note(
            product,
            step,
            "expected command exit",
            json!({"arguments": args, "expected_exit_code": expected_code, "exit_code": output.status.code()}),
            matched,
        );
        if matched {
            Ok(output)
        } else {
            Err(Failure::new(
                Outcome::Failed,
                product,
                step,
                "unexpected_exit",
            ))
        }
    }

    fn json_output(output: &Output, product: Product, step: &'static str) -> CaseResult<Value> {
        serde_json::from_slice(&output.stdout)
            .map_err(|_| Failure::new(Outcome::Failed, product, step, "invalid_json"))
    }

    fn repo(&self, file: &str) -> PathBuf {
        self.root.join("repo").join(file)
    }

    #[implements("IT-004-SC-02")]
    fn setup(&mut self, fixtures: &[(&str, &str)]) -> CaseResult<()> {
        let io = |_| {
            Failure::new(
                Outcome::Failed,
                Product::Suite,
                "fixture_setup",
                "fixture_io",
            )
        };
        self.check(
            Product::Suite,
            "empty_case",
            "fresh working and configuration directories",
            fs::read_dir(self.root).map_err(io)?.next().is_none(),
        )?;
        fs::create_dir(self.root.join("repo")).map_err(io)?;
        fs::create_dir(self.root.join("home")).map_err(io)?;
        for (path, content) in fixtures {
            quoin_test_support::write_file(&self.repo(path), content.as_bytes()).map_err(io)?;
        }
        Ok(())
    }
}

#[implements(
    "IT-004-SC-01",
    "IT-004-SC-02",
    "IT-004-SC-03",
    "IT-004-SC-04",
    "IT-004-SC-05"
)]
fn run_case(spec: CaseSpec, tools: &Tools) -> CaseReport {
    let mut observations = Vec::new();
    let mut observed_gaps = Vec::new();
    let (failure, cleanup) = match tempfile::tempdir() {
        Ok(root) => {
            let mut case = Case {
                root: root.path(),
                observations,
                observed_gaps,
            };
            let result = (|| {
                case.setup(spec.fixtures)?;
                if env::consts::OS != "linux" {
                    return Err(Failure::new(
                        Outcome::Blocked,
                        Product::Suite,
                        "platform",
                        "unsupported_platform",
                    ));
                }
                for product in spec.requires {
                    if let Some(tool) = tools.get(*product) {
                        case.version(tool)?;
                    }
                }
                (spec.exercise)(&mut case, tools)
            })();
            observations = case.observations;
            observed_gaps = case.observed_gaps;
            let failure = result.err();
            if root.close().is_ok() {
                (failure, "removed")
            } else {
                (
                    failure.or(Some(Failure::new(
                        Outcome::Failed,
                        Product::Suite,
                        "cleanup",
                        "cleanup_failed",
                    ))),
                    "failed",
                )
            }
        }
        Err(_) => (
            Some(Failure::new(
                Outcome::Failed,
                Product::Suite,
                "fixture_setup",
                "temporary_directory_unavailable",
            )),
            "not_created",
        ),
    };
    let actual_result = failure
        .as_ref()
        .map_or(Outcome::Passed, |failure| failure.outcome);
    let matches_expected = match spec.expected_failure {
        None => actual_result == Outcome::Passed && cleanup == "removed",
        Some((step, reason)) => {
            failure.as_ref().is_some_and(|failure| {
                failure.outcome == Outcome::Failed
                    && failure.step == step
                    && failure.reason == reason
            }) && cleanup == "removed"
        }
    };
    CaseReport {
        schema: "quoin.customer-journey-case/v1",
        case_id: spec.id,
        activity: "automated_regression",
        independent_rehearsal: "not_performed",
        client_acceptance: "not_requested",
        fixture_revision: spec.fixture_revision,
        input_sha256: spec
            .fixtures
            .iter()
            .map(|(path, text)| (*path, sha256(text.as_bytes())))
            .collect(),
        supported_stack: stack(tools),
        roles: json!({"case_owner": "Delivery", "executor": "Engineering", "rehearsal_reviewer": "independent reviewer"}),
        prerequisites: &[
            "Linux",
            "pinned tool executables",
            "synthetic versioned fixture",
            "fresh isolated case directory",
        ],
        expected_result: if spec.expected_failure.is_some() {
            Outcome::Failed
        } else {
            Outcome::Passed
        },
        expected_gaps: spec.expected_gaps,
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
    let bytes = serde_json::to_vec_pretty(report)
        .map_err(|_| "acceptance: cannot serialize report".to_owned())?;
    // The report is built from fixed labels, boolean assertions and digests.
    // Guard the specific redaction sentinel before publishing any evidence.
    if CASES
        .iter()
        .flat_map(|case| case.private_markers)
        .copied()
        .any(|marker| String::from_utf8_lossy(&bytes).contains(marker))
    {
        return Err("acceptance: customer identifier in report".to_owned());
    }
    quoin_test_support::write_file(path, &bytes)
        .map_err(|_| "acceptance: cannot retain report".to_owned())
}

#[implements("IT-004-SC-01", "IT-004-SC-04", "IT-004-SC-05")]
pub(crate) fn run(quire: &str, quoin: &str, ea: &str, output: &str) -> Result<(), String> {
    let tools = Tools::new(quire, quoin, ea)?;
    let output = Path::new(output);
    fs::create_dir(output).map_err(|_| {
        "acceptance: output must be a new directory with an existing parent".to_owned()
    })?;
    let reports: Vec<_> = CASES.iter().map(|spec| run_case(*spec, &tools)).collect();
    for report in &reports {
        write_report(&output.join(&report.evidence), report)?;
    }
    let matched = reports.iter().all(|report| report.matches_expected);
    write_report(
        &output.join("report.json"),
        &json!({
            "schema": "quoin.customer-journey-acceptance/v1",
            "suite": "REG11",
            "activity": "automated_regression",
            "independent_rehearsal": "not_performed",
            "client_acceptance": "not_requested",
            "status": if matched { "passed" } else { "failed" },
            "cases": reports,
        }),
    )?;
    if matched {
        Ok(())
    } else {
        Err("acceptance: unexpected case result; see report.json".to_owned())
    }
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
    use sample::{CUSTOMER, FIXTURE, RECORD};

    #[trace("IT-004-SC-03")]
    #[test]
    fn missing_record_fails_the_same_assertion_as_a_real_case() {
        let root = tempfile::tempdir().unwrap();
        let mut case = Case {
            root: root.path(),
            observations: vec![],
            observed_gaps: vec![],
        };
        case.setup(FIXTURE).unwrap();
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

    #[cfg(target_os = "linux")]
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
        assert_eq!(
            fs::read(first.join("report.json")).unwrap(),
            fs::read(second.join("report.json")).unwrap()
        );
        assert!(run(missing, missing, missing, first.to_str().unwrap()).is_err());
    }

    #[trace("IT-004-SC-02")]
    #[test]
    fn case_state_and_configuration_are_isolated() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let mut first_case = Case {
            root: first.path(),
            observations: vec![],
            observed_gaps: vec![],
        };
        let mut second_case = Case {
            root: second.path(),
            observations: vec![],
            observed_gaps: vec![],
        };
        first_case.setup(FIXTURE).unwrap();
        quoin_test_support::write_file(&first_case.repo(RECORD), b"old run").unwrap();
        fs::write(first.path().join("home/customer-secret"), CUSTOMER).unwrap();
        second_case.setup(FIXTURE).unwrap();
        assert!(!second_case.repo(RECORD).exists());
        assert!(!second.path().join("home/customer-secret").exists());
        let tools = Tools::new("/missing", "/missing", "/missing").unwrap();
        let command = second_case.command(&tools.quire);
        assert_eq!(
            command.get_current_dir(),
            Some(second_case.repo("").as_path())
        );
        assert!(command.get_envs().any(|(name, value)| name == "IX_HOME"
            && value == Some(second.path().join("ix-home").as_os_str())));
        first.close().unwrap();
        second.close().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[trace("IT-004-SC-04")]
    #[test]
    fn wrong_version_blocks_before_using_a_tool() {
        let tools = Tools::new("/usr/bin/git", "/missing", "/missing").unwrap();
        let report = run_case(SAMPLE, &tools);
        assert_eq!(report.actual_result, Outcome::Blocked);
        assert_eq!(report.failure.unwrap().reason, "version_mismatch");
        assert_eq!(report.observations.len(), 2);
        assert_eq!(report.cleanup, "removed");
    }

    #[cfg(target_os = "linux")]
    #[trace("IT-004-SC-01", "IT-004-SC-02", "IT-004-SC-03", "IT-004-SC-05")]
    #[test]
    #[ignore = "requires explicit paths to the three pinned released executables"]
    fn published_reference_journey_reproduces_on_two_fresh_runs() {
        let quire = env::var("ACCEPTANCE_QUIRE").expect("pinned Quire executable");
        let quoin = env::var("ACCEPTANCE_QUOIN").expect("pinned Quoin executable");
        let ea = env::var("ACCEPTANCE_EA").expect("pinned Engineering Assurance executable");
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        for output in [&first, &second] {
            run(&quire, &quoin, &ea, output.to_str().unwrap()).unwrap_or_else(|error| {
                panic!(
                    "{error}: {}",
                    fs::read_to_string(output.join("report.json")).unwrap_or_default()
                )
            });
            let bytes = fs::read(output.join("report.json")).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            let report: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(report["status"], "passed");
            let positive = &report["cases"][0];
            assert_eq!(positive["actual_result"], "passed");
            assert_eq!(
                positive["observed_gaps"],
                json!(["criticality_unassigned", "safety_class_unassigned"])
            );
            assert_eq!(positive["cleanup"], "removed");
            let observations = positive["observations"].as_array().unwrap();
            assert!(
                observations
                    .iter()
                    .any(|item| item["step"] == "artifact_identity" && item["matched"] == true)
            );
            let negative = &report["cases"][1];
            assert_eq!(negative["actual_result"], "failed");
            assert_eq!(negative["failure"]["step"], "retained_record_present");
            assert_eq!(negative["failure"]["reason"], "record_missing");
            assert_eq!(negative["matches_expected"], true);
            assert_eq!(negative["cleanup"], "removed");
        }
        for file in [
            "report.json",
            "REG11-SAMPLE-01.json",
            "REG11-SAMPLE-MISSING-01.json",
        ] {
            let bytes = fs::read(first.join(file)).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            assert_eq!(bytes, fs::read(second.join(file)).unwrap());
        }
    }
}
