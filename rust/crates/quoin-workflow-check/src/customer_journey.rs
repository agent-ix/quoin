// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Regulated customer journey regression over the command interfaces of a stated
//! set of products.

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

mod onboarding;
mod sample;
mod stack;
mod version_probe;

use stack::{Tool, Tools};

const STACK: &[Product] = &[
    Product::Quire,
    Product::Quoin,
    Product::Dossier,
    Product::Ea,
];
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
const ONBOARDING: CaseSpec = CaseSpec {
    id: "REG11-ONBOARDING-01",
    fixture_revision: 2,
    fixtures: onboarding::FIXTURE,
    private_markers: &[onboarding::CUSTOMER],
    requires: &[Product::Quire, Product::Quoin],
    expected_failure: None,
    expected_gaps: &[
        "unconfirmed_scope",
        "unsupported_environment",
        "delayed_access_approval",
        "changed_scope",
    ],
    exercise: onboarding::rehearse,
};
const FIRST_VALUE: CaseSpec = CaseSpec {
    id: "REG11-FIRST-VALUE-01",
    fixture_revision: 1,
    fixtures: onboarding::pilot::FIXTURE,
    private_markers: &[onboarding::CUSTOMER],
    requires: &[Product::Quire, Product::Quoin, Product::Dossier],
    expected_failure: None,
    expected_gaps: sample::GAPS,
    exercise: onboarding::pilot::first_value,
};
const CLOSEOUT: CaseSpec = CaseSpec {
    id: "REG11-CLOSEOUT-01",
    exercise: onboarding::pilot::close_out,
    ..FIRST_VALUE
};
const CASES: &[CaseSpec] = &[SAMPLE, MISSING, ONBOARDING, FIRST_VALUE, CLOSEOUT];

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
            Self::Dossier => "Dossier",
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
            Self::Quoin | Self::Suite => "agent-ix/quoin",
            Self::Dossier => "Dossier (not public)",
            Self::Ea => "agent-ix/engineering-assurance",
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
    expected: String,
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

const REPLAY: &str =
    "make acceptance-suite ACCEPTANCE_STACK=<stack-file> ACCEPTANCE_OUT=<new-directory>";

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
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
        expected: &str,
        actual: Value,
        matched: bool,
    ) {
        self.observations.push(Observation {
            step,
            product: product.name(),
            expected: expected.to_owned(),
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
        expected: &str,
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
        let mut command = self.command(tool);
        command.arg("--version");
        self.check_version(tool, command, version_probe::TIMEOUT)
    }

    fn check_version(
        &mut self,
        tool: &Tool,
        command: Command,
        timeout: Duration,
    ) -> CaseResult<()> {
        use version_probe::Probe;
        let (reason, actual, matched) = match version_probe::run(command, self.root, timeout) {
            Probe::Completed { status, stdout } if status.success() => {
                let matched = String::from_utf8_lossy(&stdout).trim() == tool.version;
                (
                    "version_mismatch",
                    json!({"version_matches": matched}),
                    matched,
                )
            }
            Probe::Completed { status, .. } => (
                "version_probe_failed",
                json!({"exit_code": status.code()}),
                false,
            ),
            Probe::Unavailable => ("executable_unavailable", json!({"started": false}), false),
            Probe::Failed => (
                "version_probe_failed",
                json!({"probe_completed": false}),
                false,
            ),
            Probe::TimedOut => (
                "version_probe_timeout",
                json!({"timed_out": true, "timeout_ms": timeout.as_millis()}),
                false,
            ),
        };
        self.note(tool.product, "version", &tool.version, actual, matched);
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

    fn exercise(&mut self, spec: CaseSpec, tools: &Tools) -> CaseResult<()> {
        self.setup(spec.fixtures)?;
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
                self.version(tool)?;
            }
        }
        let result = (spec.exercise)(self, tools);
        if spec.matches_outcome(result.as_ref().err()) {
            self.match_gaps(spec.expected_gaps)?;
        }
        result
    }

    #[implements("IT-004-SC-01", "IT-004-SC-03")]
    fn match_gaps(&mut self, expected: &[&str]) -> CaseResult<()> {
        let expected_set: BTreeSet<_> = expected.iter().copied().collect();
        let observed_set: BTreeSet<_> = self.observed_gaps.iter().copied().collect();
        self.check(
            Product::Suite,
            "gap_set",
            "exact declared gap set",
            expected_set == observed_set,
        )
    }
}

impl CaseSpec {
    fn matches_outcome(self, failure: Option<&Failure>) -> bool {
        match self.expected_failure {
            None => failure.is_none(),
            Some((step, reason)) => failure.is_some_and(|failure| {
                failure.outcome == Outcome::Failed
                    && failure.step == step
                    && failure.reason == reason
            }),
        }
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
            let result = case.exercise(spec, tools);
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
    observed_gaps.sort_unstable();
    observed_gaps.dedup();
    let actual_result = failure
        .as_ref()
        .map_or(Outcome::Passed, |failure| failure.outcome);
    let matches_expected = spec.matches_outcome(failure.as_ref()) && cleanup == "removed";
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
        supported_stack: tools.identities(),
        roles: json!({"case_owner": "Delivery", "executor": "Engineering", "rehearsal_reviewer": "independent reviewer"}),
        prerequisites: &[
            "Linux",
            "stated tool executables",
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

fn create_output(output: &Path) -> Result<(), String> {
    fs::create_dir(output).map_err(|_| {
        "acceptance: output must be a new directory with an existing parent".to_owned()
    })
}

#[implements("IT-004-SC-01", "IT-004-SC-04", "IT-004-SC-05")]
fn run_once(tools: &Tools, output: &Path, cases: &[CaseSpec]) -> Result<bool, String> {
    create_output(output)?;
    let reports: Vec<_> = cases.iter().map(|spec| run_case(*spec, tools)).collect();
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
            "supported_stack": tools.identities(),
            "status": if matched { "passed" } else { "failed" },
            "cases": reports,
        }),
    )?;
    Ok(matched)
}

fn read_report(path: &Path) -> Result<Value, String> {
    let bytes =
        fs::read(path).map_err(|_| "acceptance: retained evidence unreadable".to_owned())?;
    serde_json::from_slice(&bytes).map_err(|_| "acceptance: retained evidence invalid".to_owned())
}

#[implements("IT-004-SC-02")]
fn compare_evidence(first: &Path, second: &Path, cases: &[CaseSpec]) -> Result<bool, String> {
    let files = std::iter::once("report.json".to_owned())
        .chain(cases.iter().map(|case| format!("{}.json", case.id)));
    let mut matched = true;
    for file in files {
        matched &= read_report(&first.join(&file))? == read_report(&second.join(&file))?;
    }
    Ok(matched)
}

fn run_summary(name: &str, result: &Result<bool, String>) -> Value {
    json!({
        "report": format!("{name}/report.json"),
        "status": match result {
            Ok(true) => "passed",
            Ok(false) => "failed",
            Err(_) => "error",
        },
        "error": result.as_ref().err(),
    })
}

#[implements("IT-004-SC-02", "IT-004-SC-04")]
fn replay(tools: &Tools, output: &Path, cases: &[CaseSpec]) -> Result<(), String> {
    create_output(output)?;
    let first = output.join("first");
    let second = output.join("second");
    // Run both even when the first reports a blocked or failed case.
    let first_result = run_once(tools, &first, cases);
    let second_result = run_once(tools, &second, cases);
    let comparison = if first_result.is_ok() && second_result.is_ok() {
        compare_evidence(&first, &second, cases)
    } else {
        Err("acceptance: one or both runs could not retain evidence".to_owned())
    };
    let passed = matches!(&first_result, Ok(true))
        && matches!(&second_result, Ok(true))
        && matches!(&comparison, Ok(true));
    write_report(
        &output.join("report.json"),
        &json!({
            "schema": "quoin.customer-journey-replay/v1",
            "suite": "REG11",
            "activity": "automated_regression",
            "independent_rehearsal": "not_performed",
            "client_acceptance": "not_requested",
            "supported_stack": tools.identities(),
            "status": if passed { "passed" } else { "failed" },
            "semantic_match": comparison.as_ref().ok(),
            "comparison_error": comparison.as_ref().err(),
            "runs": [run_summary("first", &first_result), run_summary("second", &second_result)],
        }),
    )?;
    if passed {
        Ok(())
    } else {
        Err("acceptance: a run failed or evidence disagreed; see report.json".to_owned())
    }
}

pub(crate) fn run(stack: &str, output: &str) -> Result<(), String> {
    let tools = Tools::read(Path::new(stack))?;
    replay(&tools, Path::new(output), CASES)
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
        let stack_file = root.path().join("stack.json");
        let content = stack::tests::stack_file([missing; 4]).to_string();
        fs::write(&stack_file, content).unwrap();
        let stack_file = stack_file.to_str().unwrap();
        let replay_output = root.path().join("replay");
        assert!(run(stack_file, replay_output.to_str().unwrap()).is_err());
        let summary = read_report(&replay_output.join("report.json")).unwrap();
        assert_eq!(summary["status"], "failed");
        assert_eq!(summary["semantic_match"], true);
        assert_eq!(summary["supported_stack"]["basis"], "current-main");
        assert_eq!(summary["runs"][0]["status"], "failed");
        assert_eq!(summary["runs"][1]["status"], "failed");
        let first = replay_output.join("first");
        let second = replay_output.join("second");
        for output in [&first, &second] {
            let bytes = fs::read(output.join("report.json")).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            let report: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(report["status"], "failed");
            assert_eq!(report["activity"], "automated_regression");
            assert_eq!(report["independent_rehearsal"], "not_performed");
            assert_eq!(report["client_acceptance"], "not_requested");
            let cases = report["cases"].as_array().unwrap();
            assert_eq!(cases.len(), CASES.len());
            for case in cases {
                assert_eq!(case["actual_result"], "blocked");
                assert_eq!(case["failure"]["reason"], "executable_unavailable");
                assert_eq!(case["cleanup"], "removed");
                assert_eq!(case["supported_stack"]["basis"], "current-main");
                assert_eq!(
                    case["supported_stack"]["dossier"]["version"],
                    "dossier 9.9.9-1-g012345678"
                );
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
        assert!(run(stack_file, replay_output.to_str().unwrap()).is_err());
    }

    #[cfg(target_os = "linux")]
    #[trace("IT-004-SC-01", "IT-004-SC-03")]
    #[test]
    fn a_matching_outcome_requires_the_exact_declared_gap_set() {
        let tools = stack::tests::tools(["/missing"; 4]);
        let spec = CaseSpec {
            requires: &[],
            expected_gaps: &["a", "b"],
            exercise: |case, _| {
                case.observed_gaps.extend(["b", "a"]);
                Ok(())
            },
            ..SAMPLE
        };
        let matched = run_case(spec, &tools);
        assert!(matched.matches_expected);
        assert_eq!(matched.observed_gaps, ["a", "b"]);

        for exercise in [
            (|case: &mut Case<'_>, _: &Tools| {
                case.observed_gaps.push("a");
                Ok(())
            }) as fn(&mut Case<'_>, &Tools) -> CaseResult<()>,
            |case, _| {
                case.observed_gaps.extend(["a", "b", "extra"]);
                Ok(())
            },
        ] {
            let report = run_case(CaseSpec { exercise, ..spec }, &tools);
            assert!(!report.matches_expected);
            assert_eq!(report.actual_result, Outcome::Failed);
            assert_eq!(report.failure.unwrap().step, "gap_set");
            assert!(!report.observations.last().unwrap().matched);
        }
        let negative = run_case(
            CaseSpec {
                requires: &[],
                exercise: |_, _| {
                    Err(Failure::new(
                        Outcome::Failed,
                        Product::Quoin,
                        "retained_record_present",
                        "record_missing",
                    ))
                },
                ..MISSING
            },
            &tools,
        );
        assert!(!negative.matches_expected);
        assert_eq!(negative.failure.unwrap().step, "gap_set");
    }

    #[cfg(target_os = "linux")]
    #[trace("IT-004-SC-04")]
    #[test]
    fn timed_out_probe_is_blocked_and_both_cases_are_cleaned() {
        let tools = stack::tests::tools(["/usr/bin/sleep", "/missing", "/missing", "/missing"]);
        let spec = CaseSpec {
            requires: &[],
            exercise: |case, tools| {
                let mut command = case.command(&tools.quire);
                command.arg("10");
                case.check_version(&tools.quire, command, Duration::from_millis(50))
            },
            ..SAMPLE
        };
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("replay");
        let start = std::time::Instant::now();
        assert!(replay(&tools, &output, &[spec]).is_err());
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "probe waited for sleep to finish"
        );
        let summary = read_report(&output.join("report.json")).unwrap();
        assert_eq!(summary["status"], "failed");
        assert_eq!(summary["semantic_match"], true);
        for name in ["first", "second"] {
            let report = read_report(&output.join(name).join("REG11-SAMPLE-01.json")).unwrap();
            assert_eq!(report["actual_result"], "blocked");
            assert_eq!(report["failure"]["reason"], "version_probe_timeout");
            assert_eq!(report["failure"]["step"], "version");
            assert_eq!(report["failure"]["source_repository"], "agent-ix/quire-rs");
            assert_eq!(report["cleanup"], "removed");
            assert_eq!(
                report["observations"][1]["actual"],
                json!({"timed_out": true, "timeout_ms": 50})
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[trace("IT-004-SC-02")]
    #[test]
    fn replay_rejects_two_passing_runs_with_different_evidence() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static RUN: AtomicUsize = AtomicUsize::new(0);
        let tools = stack::tests::tools(["/missing"; 4]);
        let spec = CaseSpec {
            requires: &[],
            expected_gaps: &[],
            exercise: |case, _| {
                let number = RUN.fetch_add(1, Ordering::Relaxed);
                case.note(
                    Product::Suite,
                    "nondeterministic",
                    "test perturbation",
                    json!(number),
                    true,
                );
                Ok(())
            },
            ..SAMPLE
        };
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("replay");
        assert!(replay(&tools, &output, &[spec]).is_err());
        let summary = read_report(&output.join("report.json")).unwrap();
        assert_eq!(summary["status"], "failed");
        assert_eq!(summary["semantic_match"], false);
        assert_eq!(summary["runs"][0]["status"], "passed");
        assert_eq!(summary["runs"][1]["status"], "passed");
        let first = read_report(&output.join("first/REG11-SAMPLE-01.json")).unwrap();
        let second = read_report(&output.join("second/REG11-SAMPLE-01.json")).unwrap();
        assert_ne!(first, second);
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
        let tools = stack::tests::tools(["/missing"; 4]);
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
        let tools = stack::tests::tools(["/usr/bin/git", "/missing", "/missing", "/missing"]);
        let report = run_case(SAMPLE, &tools);
        assert_eq!(report.actual_result, Outcome::Blocked);
        assert_eq!(report.failure.unwrap().reason, "version_mismatch");
        assert_eq!(report.observations.len(), 2);
        assert_eq!(report.cleanup, "removed");
    }

    #[cfg(target_os = "linux")]
    fn reference_expectations() -> Vec<(&'static str, &'static str, Value)> {
        vec![
            ("empty_case", "Acceptance suite", json!(true)),
            ("version", "Quire", json!({"version_matches": true})),
            ("version", "Quoin", json!({"version_matches": true})),
            ("version", "Dossier", json!({"version_matches": true})),
            (
                "version",
                "Engineering Assurance",
                json!({"version_matches": true}),
            ),
            (
                "quire_parse",
                "Quire",
                json!({"exit_code": 0, "expected_exit_code": 0, "arguments": ["parse", "spec/FR-001.md"]}),
            ),
            ("requirement_identity", "Quire", json!(true)),
            (
                "quoin_evidence_record",
                "Quoin",
                json!({"exit_code": 0, "expected_exit_code": 0}),
            ),
            ("bound_criterion", "Quoin", json!(true)),
            (
                "retained_record_present",
                "Quoin",
                json!({"readable": true, "missing": false}),
            ),
            ("retained_record_content", "Quoin", json!(true)),
            (
                "dossier_generate",
                "Dossier",
                json!({"exit_code": 1, "expected_exit_code": 1}),
            ),
            ("dossier_gaps", "Dossier", json!(true)),
            ("dossier_content", "Dossier", json!(true)),
            (
                "artifact_subjects",
                "Engineering Assurance",
                json!({"exit_code": 0, "expected_exit_code": 0}),
            ),
            ("artifact_identity", "Engineering Assurance", json!(true)),
            (
                "verified_subject",
                "Engineering Assurance",
                json!({"name": "DOS-SRS.md"}),
            ),
            ("gap_set", "Acceptance suite", json!(true)),
        ]
    }

    #[cfg(target_os = "linux")]
    fn reference_observations_match(observations: &[Value]) -> Result<(), String> {
        for (step, product, expected) in reference_expectations() {
            let mut matches = observations
                .iter()
                .filter(|item| item["step"] == step && item["product"] == product);
            let item = matches
                .next()
                .ok_or_else(|| format!("missing {product} observation {step}"))?;
            let actual = &item["actual"];
            let actual_matches = expected.as_object().map_or_else(
                || actual == &expected,
                |fields| {
                    fields
                        .iter()
                        .all(|(key, value)| actual.get(key) == Some(value))
                },
            );
            if matches.next().is_some() || item["matched"] != true || !actual_matches {
                return Err(format!("incorrect {product} observation {step}"));
            }
        }
        Ok(())
    }

    /// The bytes of the document depend on the Dossier version, so only the form of
    /// the digest is fixed. The case compares it with the file, and the replay
    /// compares the two runs.
    #[cfg(target_os = "linux")]
    fn assert_subject_digest(observations: &[Value]) {
        let subject = observations
            .iter()
            .find(|item| item["step"] == "verified_subject")
            .unwrap();
        let digest = subject["actual"]["sha256"].as_str().unwrap();
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    #[cfg(target_os = "linux")]
    fn assert_observation_oracle_detects_omission(observations: &[Value]) {
        for (step, product, _) in reference_expectations() {
            // The actual successful report must fail the same oracle once a
            // required public-interface call or its assertion is omitted.
            let without: Vec<_> = observations
                .iter()
                .filter(|item| item["step"] != step || item["product"] != product)
                .cloned()
                .collect();
            assert_eq!(
                reference_observations_match(&without).unwrap_err(),
                format!("missing {product} observation {step}")
            );
            let mut mismatch = observations.to_vec();
            let item = mismatch
                .iter_mut()
                .find(|item| item["step"] == step && item["product"] == product)
                .unwrap();
            item["matched"] = json!(false);
            assert_eq!(
                reference_observations_match(&mismatch).unwrap_err(),
                format!("incorrect {product} observation {step}")
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[trace(
        "IT-004-SC-01",
        "IT-004-SC-02",
        "IT-004-SC-03",
        "IT-004-SC-05",
        "IT-005-SC-01",
        "IT-005-SC-02",
        "IT-005-SC-03",
        "IT-005-SC-04",
        "IT-005-SC-05",
        "IT-007-SC-01",
        "IT-007-SC-02",
        "IT-007-SC-03",
        "IT-007-SC-04",
        "IT-007-SC-05",
        "IT-007-SC-06",
        "IT-007-SC-07"
    )]
    #[test]
    #[ignore = "requires ACCEPTANCE_STACK, the stack file of the four products under test"]
    fn customer_journeys_reproduce_on_two_fresh_runs() {
        let stack = env::var("ACCEPTANCE_STACK").expect("the path of a stack file");
        let root = tempfile::tempdir().unwrap();
        let replay_output = root.path().join("replay");
        run(&stack, replay_output.to_str().unwrap()).unwrap_or_else(|error| {
            panic!(
                "{error}: {}",
                fs::read_to_string(replay_output.join("report.json")).unwrap_or_default()
            )
        });
        let summary = read_report(&replay_output.join("report.json")).unwrap();
        assert_eq!(summary["status"], "passed");
        assert_eq!(summary["semantic_match"], true);
        assert_eq!(summary["runs"][0]["report"], "first/report.json");
        assert_eq!(summary["runs"][1]["report"], "second/report.json");
        let first = replay_output.join("first");
        let second = replay_output.join("second");
        for output in [&first, &second] {
            let bytes = fs::read(output.join("report.json")).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            let report: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(report["status"], "passed");
            assert_eq!(report["cases"].as_array().unwrap().len(), 5);
            let positive = &report["cases"][0];
            assert_eq!(positive["actual_result"], "passed");
            assert_eq!(
                positive["observed_gaps"],
                json!(["criticality_unassigned", "safety_class_unassigned"])
            );
            assert_eq!(positive["cleanup"], "removed");
            let observations = positive["observations"].as_array().unwrap();
            reference_observations_match(observations).unwrap();
            assert_subject_digest(observations);
            assert_observation_oracle_detects_omission(observations);
            let negative = &report["cases"][1];
            assert_eq!(negative["actual_result"], "failed");
            assert_eq!(negative["failure"]["step"], "retained_record_present");
            assert_eq!(negative["failure"]["reason"], "record_missing");
            assert_eq!(negative["matches_expected"], true);
            assert_eq!(negative["cleanup"], "removed");
            onboarding::tests::assert_rehearsal(&report["cases"][2]);
            onboarding::pilot::tests::assert_first_value(&report["cases"][3]);
            onboarding::pilot::tests::assert_closeout(&report["cases"][4]);
        }
        for file in [
            "report.json",
            "REG11-SAMPLE-01.json",
            "REG11-SAMPLE-MISSING-01.json",
            "REG11-ONBOARDING-01.json",
            "REG11-FIRST-VALUE-01.json",
            "REG11-CLOSEOUT-01.json",
        ] {
            let bytes = fs::read(first.join(file)).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(CUSTOMER));
            assert_eq!(bytes, fs::read(second.join(file)).unwrap());
        }
    }
}
