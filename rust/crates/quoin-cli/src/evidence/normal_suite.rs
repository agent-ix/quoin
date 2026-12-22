// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Retain normal-suite records and their Quoin matrix for release reports (FR-030).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use clap::{Arg, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_assurance::matrix::MatrixOutput;
use quoin_core::protocol::Response;
use quoin_evidence::types::RunRecord as EvidenceRun;
use serde::{Deserialize, Serialize};

use super::{canonical_timestamp, required};
use crate::embedded_evidence::{self, AnomalySet, ValidationInputs};

/// The existing evidence-store run and computed matrix, retained together.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct NormalSuite {
    run: EvidenceRun,
    matrix: MatrixOutput,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RunRecord {
    schema_version: u32,
    tool: String,
    tool_version: Option<String>,
    os: Option<String>,
    architecture: Option<String>,
    suite: Option<String>,
    timestamp: Option<String>,
    results: Vec<CaseResult>,
    validation_inputs: Option<ValidationInputs>,
    #[serde(default)]
    anomaly_set: Option<AnomalySet>,
    #[serde(default)]
    external_tools: Vec<ExternalToolEvidence>,
    retained_location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    normal_suite: Option<NormalSuite>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_tests: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct CaseResult {
    id: String,
    status: String,
    criteria: Vec<String>,
    detail: String,
    #[serde(default)]
    stderr: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ExternalToolEvidence {
    tool_id: String,
    executable: String,
    version_invocation: Vec<String>,
    observed_version_output: String,
    observed_version_stream: String,
    index_path: String,
    index_format_version: String,
}

pub(super) fn retain_command() -> Command {
    Command::new("retain-suite")
        .about("Retain an evidence-store suite run and its Quoin matrix for a release report")
        .arg(
            Arg::new("run")
                .long("run")
                .required(true)
                .value_name("FILE"),
        )
        .arg(
            Arg::new("context")
                .long("context")
                .required(true)
                .value_name("FILE"),
        )
        .arg(
            Arg::new("matrix")
                .long("matrix")
                .required(true)
                .value_name("FILE"),
        )
        .arg(
            Arg::new("out")
                .long("out")
                .required(true)
                .value_name("FILE"),
        )
}

#[implements("FR-030-AC-44")]
pub(super) fn retain_suite(arguments: &ArgMatches) -> Result<Response, String> {
    let run_path = PathBuf::from(required(arguments, "run")?);
    let matrix_path = PathBuf::from(required(arguments, "matrix")?);
    let out = PathBuf::from(required(arguments, "out")?);
    let evidence: EvidenceRun = read(&run_path)?;
    quoin_evidence::store::validate_run_record(&evidence).map_err(|error| error.to_string())?;
    let matrix = read(&matrix_path)?;
    let saved_context = read(Path::new(&required(arguments, "context")?))?;
    // The record is published with a release: it names the file it is retained
    // as, never the directory of the machine that wrote it.
    let location = out
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("retain suite: {} names no file", out.display()))?;
    let record = retain(evidence, matrix, saved_context, location)?;
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    std::fs::write(&out, bytes).map_err(|error| format!("retain suite: {error}"))?;
    Ok(Response::ok(
        serde_json::json!({"rendered": format!("suite retained at {}", out.display())}),
    ))
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("parse {}: {error}", path.display()))
}

pub(super) fn context_command() -> Command {
    Command::new("suite-context")
        .about("Capture tested-tool context and full test inventory before a normal suite starts")
        .arg(Arg::new("suite").long("suite").required(true))
        .arg(
            Arg::new("nextest-list")
                .long("nextest-list")
                .required(true)
                .action(clap::ArgAction::Append)
                .value_name("FILE")
                .help("`cargo nextest list --message-format json` output; repeat for each separately run part of the suite"),
        )
        .arg(
            Arg::new("out")
                .long("out")
                .required(true)
                .value_name("FILE"),
        )
}

#[implements("FR-030-AC-43")]
pub(super) fn context(arguments: &ArgMatches) -> Result<Response, String> {
    let suite = arguments
        .get_one::<String>("suite")
        .ok_or("suite is required")?;
    let lists = arguments
        .get_many::<String>("nextest-list")
        .ok_or("nextest-list is required")?
        .map(|path| read::<NextestList>(Path::new(path)))
        .collect::<Result<Vec<_>, _>>()?;
    let expected = expected_tests(&lists)?;
    let out = PathBuf::from(required(arguments, "out")?);
    let quoin = std::env::current_exe().map_err(|error| error.to_string())?;
    let version = std::process::Command::new(&quoin)
        .arg("--version")
        .output()
        .map_err(|error| format!("observe Quoin version: {error}"))?;
    if !version.status.success() {
        return Err("cannot observe Quoin version".to_owned());
    }
    let version = String::from_utf8(version.stdout).map_err(|error| error.to_string())?;
    let timestamp = canonical_timestamp(time::OffsetDateTime::now_utc())?;
    let saved = capture_context(suite, &expected, version.trim_end(), &timestamp)?;
    let bytes = serde_json::to_vec_pretty(&saved).map_err(|error| error.to_string())?;
    std::fs::write(&out, bytes).map_err(|error| error.to_string())?;
    Ok(Response::ok(
        serde_json::json!({"rendered":format!("suite context retained at {}",out.display())}),
    ))
}

/// The members of `cargo nextest list --message-format json` the inventory
/// reads. Other members are accepted: the list is the runner's own output, and
/// its build metadata varies between nextest releases without changing which
/// tests a run selects.
#[derive(Debug, Deserialize)]
struct NextestList {
    #[serde(rename = "rust-suites")]
    rust_suites: BTreeMap<String, NextestBinary>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct NextestBinary {
    binary_id: String,
    testcases: BTreeMap<String, NextestCase>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct NextestCase {
    ignored: bool,
    filter_match: NextestFilterMatch,
}

#[derive(Debug, Deserialize)]
struct NextestFilterMatch {
    status: String,
}

/// The identity each test a run will execute is recorded under.
///
/// A test is expected when nextest selects it (not ignored, filter matched).
/// Its identity is the one the `JUnit` adapter stores for nextest's
/// `classname` (the binary id) and `name`, so a test whose name repeats its
/// binary's last segment is expected under the same identity it is recorded
/// under. Two tests that would share one recorded identity are refused: the
/// record could not tell their results apart. A list that selects no test is
/// refused too.
#[implements("FR-030-AC-43")]
fn expected_tests(lists: &[NextestList]) -> Result<Vec<String>, String> {
    let mut identities = BTreeMap::<String, String>::new();
    for (part, list) in lists.iter().enumerate() {
        let before = identities.len();
        for binary in list.rust_suites.values() {
            for (name, case) in &binary.testcases {
                if case.ignored || case.filter_match.status != "matches" {
                    continue;
                }
                let identity = quoin_evidence::adapters::qualified_name(&binary.binary_id, name);
                let test = format!("{} {name}", binary.binary_id);
                if let Some(first) = identities.insert(identity.clone(), test.clone()) {
                    return Err(format!(
                        "tests `{first}` and `{test}` would be recorded under one identity `{identity}`"
                    ));
                }
            }
        }
        // A part that selects nothing would leave its tests out of the
        // inventory unnoticed (a wrong package or filter).
        if identities.len() == before {
            return Err(format!("nextest list {} selects no test", part + 1));
        }
    }
    Ok(identities.into_keys().collect())
}

#[implements("FR-030-AC-43")]
fn capture_context(
    suite: &str,
    expected: &[String],
    version: &str,
    timestamp: &str,
) -> Result<RunRecord, String> {
    if expected.is_empty()
        || expected.iter().any(|name| name.trim().is_empty())
        || expected.iter().collect::<BTreeSet<_>>().len() != expected.len()
    {
        return Err(
            "full expected-test inventory must be nonempty, unique test identities".to_owned(),
        );
    }
    Ok(RunRecord {
        schema_version: 1,
        tool: "quoin".to_owned(),
        tool_version: Some(version.to_owned()),
        os: Some(std::env::consts::OS.to_owned()),
        architecture: Some(std::env::consts::ARCH.to_owned()),
        suite: Some(suite.to_owned()),
        timestamp: Some(timestamp.to_owned()),
        results: Vec::new(),
        validation_inputs: Some(embedded_evidence::validation_inputs()),
        anomaly_set: Some(embedded_evidence::anomaly_set(
            version,
            embedded_evidence::EMBEDDED_ANOMALIES,
        )),
        external_tools: Vec::new(),
        retained_location: None,
        normal_suite: None,
        expected_tests: Some(expected.to_vec()),
    })
}

#[implements("FR-030-AC-44")]
fn retain(
    run: EvidenceRun,
    matrix: MatrixOutput,
    mut context: RunRecord,
    location: &str,
) -> Result<RunRecord, String> {
    if context.tool != "quoin"
        || context.schema_version != 1
        || context.suite.as_deref() != Some(run.suite.as_str())
        || context.timestamp.as_deref() != Some(run.timestamp.as_str())
        || context
            .tool_version
            .as_ref()
            .is_none_or(|version| version.trim().is_empty())
        || context.os.as_ref().is_none_or(|os| os.trim().is_empty())
        || context
            .architecture
            .as_ref()
            .is_none_or(|arch| arch.trim().is_empty())
        || context.expected_tests.as_ref().is_none_or(Vec::is_empty)
        || !context.results.is_empty()
        || context.normal_suite.is_some()
    {
        return Err(
            "normal-suite context is missing or does not match the run's suite and timestamp"
                .to_owned(),
        );
    }
    context.results = cases(&run)?;
    context.retained_location = Some(location.to_owned());
    context.normal_suite = Some(NormalSuite { run, matrix });
    Ok(context)
}

#[implements("FR-030-AC-44")]
fn cases(run: &EvidenceRun) -> Result<Vec<CaseResult>, String> {
    run.entries
        .iter()
        .map(|entry| {
            Ok(CaseResult {
                id: entry.symbol.to_string(),
                status: entry.outcome.as_str().to_owned(),
                criteria: entry.trace_ids.clone().unwrap_or_default(),
                // Keep the entire typed entry, including producer artifact references.
                detail: serde_json::to_string(entry).map_err(|error| error.to_string())?,
                stderr: String::new(),
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test assertions report retained-suite contract failures"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use serde_json::json;

    fn inputs() -> (EvidenceRun, MatrixOutput) {
        let run = serde_json::from_value(json!({
            "schemaVersion": 1, "suite": "SUITE-001", "tool": "cargo-nextest 0.9.100",
            "timestamp": "2026-11-29T12:00:00Z", "evidenceKind": "Unit",
            "entries": [
                {"symbol":"binary::tests::passes", "outcome":"pass", "path":"tests.rs", "traceIds":["FR-001-AC-1"], "config":{"producer_result":"retained/result.json"}},
                {"symbol":"binary::tests::fails", "outcome":"fail", "path":"tests.rs", "traceIds":["FR-001-AC-2"]},
                {"symbol":"binary::tests::skips", "outcome":"skip"},
                {"symbol":"binary::tests::errors", "outcome":"error"}
            ]
        })).expect("typed evidence run");
        let matrix = serde_json::from_value(json!({"requirements":[{"id":"FR-001", "criteria":[
            {"id":"FR-001-AC-1", "static_status":"tagged", "binders":[{"path":"tests.rs", "line":1, "column":1, "qualified_name":"tests::passes", "kind":"function"}], "evidence_status":"bound", "evidence_detail":{"bindings":[],"findings":[],"unevaluated":[]}},
            {"id":"FR-001-AC-2", "static_status":"tagged", "binders":[{"path":"tests.rs", "line":2, "column":1, "qualified_name":"tests::fails", "kind":"function"}], "evidence_status":"stale", "evidence_detail":{"bindings":[],"findings":[],"unevaluated":[]}},
            {"id":"FR-001-AC-3", "static_status":"untagged", "binders":[], "evidence_status":"no run evidence", "evidence_detail":{"bindings":[],"findings":[],"unevaluated":[]}}
        ]}]})).expect("typed Quoin matrix");
        (run, matrix)
    }

    #[trace("FR-030-AC-44")]
    #[test]
    fn retained_normal_suite_preserves_outcomes_details_and_all_matrix_criteria() {
        let (run, matrix) = inputs();
        let context = test_context(&run);
        let record = retain(run, matrix, context, "normal-suite.json").expect("retained record");
        assert_eq!(
            record
                .results
                .iter()
                .map(|row| row.status.as_str())
                .collect::<Vec<_>>(),
            ["pass", "fail", "skip", "error"]
        );
        assert!(record.results[0].detail.contains("retained/result.json"));
        let normal_suite = record
            .normal_suite
            .expect("source run and matrix are retained");
        assert_eq!(
            normal_suite.matrix.requirements[0]
                .criteria
                .iter()
                .map(|criterion| criterion.id.as_str())
                .collect::<Vec<_>>(),
            ["FR-001-AC-1", "FR-001-AC-2", "FR-001-AC-3"]
        );
    }

    fn test_context(run: &EvidenceRun) -> RunRecord {
        capture_context(
            run.suite.as_str(),
            &run.entries
                .iter()
                .map(|entry| entry.symbol.to_string())
                .collect::<Vec<_>>(),
            "0.39.3",
            &run.timestamp,
        )
        .expect("pre-run context")
    }

    #[trace("FR-030-AC-44")]
    #[test]
    fn retention_preserves_pre_run_provenance_and_refuses_unmatched_context() {
        let (run, matrix) = inputs();
        let mut context = test_context(&run);
        context.tool_version = Some("recorded 0.1.2".to_owned());
        context.os = Some("recorded-os".to_owned());
        context.architecture = Some("recorded-arch".to_owned());
        context.anomaly_set = Some(AnomalySet {
            provided: true,
            producer_version: "recorded 0.1.2".to_owned(),
            documents: Vec::new(),
        });
        context.validation_inputs = Some(ValidationInputs {
            provided: false,
            documents: Vec::new(),
        });
        let expected_tests = context.expected_tests.as_mut().expect("test inventory");
        expected_tests.push("missing-test".to_owned());
        let retained = retain(run.clone(), matrix.clone(), context.clone(), "record.json")
            .expect("matching context");
        assert_eq!(retained.tool_version.as_deref(), Some("recorded 0.1.2"));
        assert_eq!(retained.os.as_deref(), Some("recorded-os"));
        assert_eq!(retained.architecture.as_deref(), Some("recorded-arch"));
        assert_eq!(retained.expected_tests, context.expected_tests);
        assert!(
            retained
                .results
                .iter()
                .all(|case| case.id != "missing-test")
        );
        assert_eq!(
            retained
                .anomaly_set
                .expect("saved anomalies")
                .documents
                .len(),
            0
        );
        assert!(!retained.validation_inputs.expect("saved inputs").provided);
        context.suite = Some("SUITE-002".to_owned());
        assert!(retain(run.clone(), matrix.clone(), context.clone(), "record.json").is_err());
        context.suite = Some(run.suite.to_string());
        context.timestamp = Some("2020-01-01T00:00:00Z".to_owned());
        assert!(retain(run, matrix, context, "record.json").is_err());
    }

    fn nextest_list(binaries: &[(&str, &[(&str, bool)])]) -> NextestList {
        let suites = binaries
            .iter()
            .map(|(binary, cases)| {
                let testcases = cases
                    .iter()
                    .map(|(name, ignored)| {
                        let status = if *ignored { "mismatch" } else { "matches" };
                        (
                            (*name).to_owned(),
                            json!({"ignored": ignored, "filter-match": {"status": status}}),
                        )
                    })
                    .collect::<serde_json::Map<_, _>>();
                (
                    (*binary).to_owned(),
                    json!({"binary-id": binary, "kind": "test", "testcases": testcases}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        serde_json::from_value(json!({"rust-build-meta": {}, "rust-suites": suites}))
            .expect("nextest list")
    }

    #[trace("FR-030-AC-43")]
    #[test]
    fn a_test_named_like_its_file_is_expected_under_its_recorded_identity() {
        let workspace = nextest_list(&[(
            "quoin-workflow-check::tc_013_paths",
            &[("tc_013_paths", false), ("ignored_case", true)],
        )]);
        let separate = nextest_list(&[("quoin-jev", &[("cassette::tests::replays", false)])]);
        let expected = expected_tests(&[workspace, separate]).expect("inventory");
        let junit = concat!(
            r#"<testsuites><testsuite><testcase classname="quoin-jev" name="cassette::tests::replays"/></testsuite>"#,
            r#"<testsuite><testcase classname="quoin-workflow-check::tc_013_paths" name="tc_013_paths"/></testsuite></testsuites>"#
        );
        let recorded = quoin_evidence::adapters::parse_junit(junit)
            .expect("JUnit entries")
            .entries
            .into_iter()
            .map(|entry| entry.symbol.to_string())
            .collect::<Vec<_>>();
        assert_eq!(expected, recorded);

        let aliased = nextest_list(&[("crate", &[("t", false)]), ("crate::t", &[("t", false)])]);
        let refused = expected_tests(&[aliased]).expect_err("one identity for two tests");
        assert!(refused.contains("`crate::t`"), "{refused}");
    }

    #[trace("FR-030-AC-43")]
    #[test]
    fn a_list_part_that_selects_no_test_is_refused() {
        let workspace = nextest_list(&[("quoin-cli", &[("selected", false)])]);
        let filtered = nextest_list(&[("quoin-jev", &[("ignored_only", true)])]);
        let refused = expected_tests(&[workspace, filtered]).expect_err("an empty part");
        assert_eq!(refused, "nextest list 2 selects no test");
        let empty = nextest_list(&[]);
        assert!(expected_tests(&[empty]).is_err());
    }
}
