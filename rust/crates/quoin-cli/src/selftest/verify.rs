// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin selftest --verify`: the independent verification of a released kit
//! (FR-237).
//!
//! Each selected case runs once against the installed binary. A case that
//! passes then runs once per output channel it declares, against a wrapper
//! that runs the same binary and changes that one output. The record states who
//! the reviewer and the case authors are as the person running the command
//! supplied them; the command cannot establish either, and it does not check
//! that the machine is clean.

use super::{
    CASE_TIMEOUT, CaseResult, Channel, SELF_TEST_CASES, SelfTestCase, absolute_path,
    cached_runner_directory, case_error, linux_target, require_runners, run_case, run_case_in,
    run_record, select_cases, version_output, write_record,
};
use clap::{Arg, ArgAction, ArgMatches};
use ix_trace_rs::implements;
use quoin_core::error::{CoreError, CoreErrorCode};
use quoin_core::protocol::Response;
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const PASS: &str = "pass";
const FAIL: &str = "fail";
const ERROR: &str = "error";
const NOT_EXECUTED: &str = "not-executed";

impl Channel {
    const ALL: [Self; 4] = [Self::Exit, Self::Stdout, Self::Stderr, Self::Files];

    const fn name(self) -> &'static str {
        match self {
            Self::Exit => "exit",
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::Files => "files",
        }
    }
}

/// The arguments that only `--verify` accepts.
pub(super) fn arguments() -> [Arg; 4] {
    let only_verify = |arg: Arg| arg.requires("verify").conflicts_with_all(["list", "run"]);
    [
        only_verify(
            Arg::new("reviewer")
                .long("reviewer")
                .value_name("NAME")
                .help("The person verifying, who authored none of the selected tests"),
        ),
        only_verify(
            Arg::new("case-authors")
                .long("case-authors")
                .value_name("PATH")
                .help("JSON object naming the authors of each test id"),
        ),
        only_verify(
            Arg::new("source-revision")
                .long("source-revision")
                .value_name("REVISION")
                .help("Source revision the released binary and kit were built from"),
        ),
        only_verify(
            Arg::new("external-tool")
                .long("external-tool")
                .value_name("NAME=VERSION")
                .help("An external tool the run used; may be repeated")
                .action(ArgAction::Append)
                .value_parser(parse_external_tool),
        ),
    ]
}

#[derive(Clone, Debug, serde::Serialize)]
struct ExternalTool {
    name: String,
    version: String,
}

fn parse_external_tool(value: &str) -> Result<ExternalTool, String> {
    match value.split_once('=') {
        Some((name, version)) if !name.trim().is_empty() && !version.trim().is_empty() => {
            Ok(ExternalTool {
                name: name.trim().to_owned(),
                version: version.trim().to_owned(),
            })
        }
        _ => Err("expected NAME=VERSION".to_owned()),
    }
}

/// What the person running the verification states about it.
#[derive(Debug, Default)]
struct Claims {
    reviewer: Option<String>,
    source_revision: Option<String>,
    authors: BTreeMap<String, Vec<String>>,
}

/// The installed kit: the binary under test and where its runners are.
struct Kit<'a> {
    binary: &'a Path,
    tool_version: &'a str,
    release: &'a semver::Version,
    /// The host target and its runner directory, or why no runner can run here.
    runners: Result<(&'static str, PathBuf), String>,
}

/// One case run against the unmodified binary and against each seeded fault.
struct Executed<'a> {
    case: &'a SelfTestCase,
    result: CaseResult,
    seeded: Vec<Seeded>,
}

struct Seeded {
    channel: Channel,
    /// Whether the wrapper changed an output during the run.
    applied: bool,
    result: CaseResult,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Passed,
    Incomplete,
    Failed,
}

impl Outcome {
    const fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Incomplete => "incomplete",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Independence {
    Established,
    Incomplete,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct VerificationRecord<'a> {
    schema_version: u32,
    outcome: Outcome,
    independence: Independence,
    timestamp: &'a str,
    os: &'static str,
    architecture: &'static str,
    kit: KitIdentity<'a>,
    tools: [ToolIdentity<'a>; 1],
    external_tools: &'a [ExternalTool],
    reviewer: Option<&'a str>,
    cases: Vec<VerifiedCase>,
    /// Tests of the kit that `--case` left out.
    unselected_cases: Vec<&'static str>,
    findings: Vec<Finding>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct KitIdentity<'a> {
    release: String,
    target: Option<&'static str>,
    source_revision: Option<&'a str>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ToolIdentity<'a> {
    name: &'static str,
    version: String,
    source_revision: Option<&'a str>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct VerifiedCase {
    id: &'static str,
    criteria: &'static [&'static str],
    authors: Vec<String>,
    status: &'static str,
    detail: String,
    /// File name, beside this record, of the FR-236 run record holding the
    /// unmodified run; absent when the case was not executed.
    run_record: Option<String>,
    mismatches: Vec<Mismatch>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Mismatch {
    channel: Channel,
    status: &'static str,
    applied: bool,
    detected: bool,
    run_record: Option<String>,
    detail: String,
}

#[derive(Debug, serde::Serialize)]
struct Finding {
    case: Option<&'static str>,
    channel: Option<Channel>,
    message: String,
}

/// Run the selected cases and their seeded faults, and write the verification
/// record with its run records.
pub(super) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let selected = select_cases(arguments)?;
    let claims = claims(arguments)?;
    let external_tools = arguments
        .get_many::<ExternalTool>("external-tool")
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>();
    let working_directory =
        std::env::current_dir().map_err(|error| format!("resolve current directory: {error}"))?;
    let out = arguments
        .get_one::<String>("out")
        .map(|path| absolute_path(&working_directory, Path::new(path)))
        .ok_or_else(|| "--verify requires --out".to_owned())?;

    let binary = std::env::current_exe()
        .map_err(|error| format!("resolve running quoin binary: {error}"))?;
    let tool_version = version_output(&binary)?;
    let release = semver::Version::parse(tool_version.trim())
        .map_err(|error| format!("installed quoin version is not a release version: {error}"))?;
    let runners = match linux_target(std::env::consts::OS, std::env::consts::ARCH) {
        Ok(target) => Ok((target, cached_runner_directory(&release, target)?)),
        Err(unsupported) => Err(unsupported),
    };
    let kit = Kit {
        binary: &binary,
        tool_version: &tool_version,
        release: &release,
        runners,
    };

    let executed = selected
        .iter()
        .map(|case| verify_case(case, &kit, CASE_TIMEOUT))
        .collect::<Vec<_>>();
    let timestamp = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| format!("format verification timestamp: {error}"))?;
    let outcome = retain(&out, &kit, &claims, &external_tools, &timestamp, &executed)?;

    let payload = serde_json::json!({
        "rendered": format!("verification: {}", outcome.name()),
        "renderedStream": "stdout",
    });
    if outcome == Outcome::Passed {
        Ok(Response::ok(payload))
    } else {
        Ok(Response::partial(
            payload,
            &CoreError::new(
                CoreErrorCode::Rejected,
                format!("the verification is {}", outcome.name()),
            ),
        ))
    }
}

fn claims(arguments: &ArgMatches) -> Result<Claims, String> {
    let stated = |name: &str| {
        arguments
            .get_one::<String>(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let authors = match arguments.get_one::<String>("case-authors") {
        Some(path) => read_case_authors(Path::new(path))?,
        None => BTreeMap::new(),
    };
    Ok(Claims {
        reviewer: stated("reviewer"),
        source_revision: stated("source-revision"),
        authors,
    })
}

fn read_case_authors(path: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("read case authors {}: {error}", path.display()))?;
    let authors: BTreeMap<String, Vec<String>> =
        serde_json::from_slice(&bytes).map_err(|error| {
            format!(
                "case authors {} is not a JSON object of test id to author names: {error}",
                path.display()
            )
        })?;
    if let Some(unknown) = authors
        .keys()
        .find(|id| !SELF_TEST_CASES.iter().any(|case| case.id == id.as_str()))
    {
        return Err(format!(
            "case authors names unknown self-test case id {unknown:?}"
        ));
    }
    Ok(authors)
}

#[implements("FR-237-AC-2", "FR-237-AC-3")]
fn verify_case<'a>(case: &'a SelfTestCase, kit: &Kit<'_>, timeout: Duration) -> Executed<'a> {
    let runner = match &kit.runners {
        Ok((target, directory)) => require_runners(&[case], kit.release, target, directory)
            .map(|()| directory.join(case.target)),
        Err(unsupported) => Err(unsupported.clone()),
    };
    let (result, runner) = match runner {
        Ok(runner) => (
            run_case(case, &runner, kit.binary, kit.tool_version, timeout),
            Some(runner),
        ),
        Err(reason) => (not_executed(case, reason), None),
    };
    // A fault can only be shown to be detected by a case that passes without it.
    let runner = runner.filter(|_| result.status == PASS);
    let seeded = case
        .channels
        .iter()
        .map(|&channel| {
            let (result, applied) = match &runner {
                Some(runner) => run_seeded(case, channel, runner, kit, timeout)
                    .unwrap_or_else(|error| (case_error(case, error, ""), false)),
                None => (
                    not_executed(case, "the unmodified case did not pass".to_owned()),
                    false,
                ),
            };
            Seeded {
                channel,
                applied,
                result,
            }
        })
        .collect();
    Executed {
        case,
        result,
        seeded,
    }
}

fn not_executed(case: &SelfTestCase, detail: String) -> CaseResult {
    CaseResult {
        status: NOT_EXECUTED,
        ..case_error(case, detail, "")
    }
}

/// Run the case against a wrapper of the binary that changes `channel`.
#[implements("FR-237-AC-3")]
fn run_seeded(
    case: &SelfTestCase,
    channel: Channel,
    runner: &Path,
    kit: &Kit<'_>,
    timeout: Duration,
) -> Result<(CaseResult, bool), String> {
    let case_dir =
        tempfile::tempdir().map_err(|error| format!("create case directory: {error}"))?;
    let state =
        tempfile::tempdir().map_err(|error| format!("create fault state directory: {error}"))?;
    let wrapper = state.path().join("quoin");
    let script = fault_script(channel, kit.binary, case_dir.path(), state.path())?;
    write_executable(&wrapper, &script)?;
    let result = run_case_in(
        case_dir.path(),
        case,
        runner,
        &wrapper,
        kit.tool_version,
        timeout,
    );
    Ok((result, state.path().join("applied").exists()))
}

/// A `/bin/sh` program that runs `binary` with its own arguments and changes
/// one output. It creates `<state>/applied` when it has changed something.
/// Tests may clear `PATH`, so every program is named by its absolute path.
#[implements("FR-237-AC-3")]
fn fault_script(
    channel: Channel,
    binary: &Path,
    case_dir: &Path,
    state: &Path,
) -> Result<String, String> {
    let binary = shell_quoted(binary)?;
    let applied = shell_quoted(&state.join("applied"))?;
    let marker = "printf 'quoin-seeded-mismatch\\nquoin-seeded-mismatch\\n'";
    let body = match channel {
        Channel::Exit => format!(
            "{binary} \"$@\"\nstatus=$?\n: > {applied}\n[ \"$status\" -eq 0 ] && exit 1\nexit 0\n"
        ),
        Channel::Stdout => format!(
            "{binary} \"$@\" > /dev/null\nstatus=$?\n{marker}\n: > {applied}\nexit \"$status\"\n"
        ),
        Channel::Stderr => format!(
            "{binary} \"$@\" 2> /dev/null\nstatus=$?\n{marker} >&2\n: > {applied}\nexit \"$status\"\n"
        ),
        // Overwrite every file the command created or changed in the case
        // directory, found by comparing checksum listings around the run.
        Channel::Files => {
            let case_dir = shell_quoted(case_dir)?;
            let state = shell_quoted(state)?;
            format!(
                "list() {{ /usr/bin/find {case_dir} -type f -exec /usr/bin/cksum {{}} + | LC_ALL=C /usr/bin/sort; }}\n\
                 list > {state}/before.$$\n\
                 {binary} \"$@\"\n\
                 status=$?\n\
                 list > {state}/after.$$\n\
                 LC_ALL=C /usr/bin/comm -13 {state}/before.$$ {state}/after.$$ |\n\
                 while read -r _ _ path; do {marker} > \"$path\"; : > {applied}; done\n\
                 exit \"$status\"\n"
            )
        }
    };
    Ok(format!("#!/bin/sh\n{body}"))
}

fn shell_quoted(path: &Path) -> Result<String, String> {
    let text = path
        .to_str()
        .ok_or_else(|| format!("path is not valid UTF-8: {}", path.display()))?;
    Ok(format!("'{}'", text.replace('\'', "'\\''")))
}

/// Write an executable script. A child shell writes the file, so this process
/// never holds it open for writing while another thread starts a process.
fn write_executable(path: &Path, script: &str) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("write {}: {error}", path.display());
    let mut writer = ProcessCommand::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 700 \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let written = writer
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(script.as_bytes()));
    let status = writer.wait().map_err(failed)?;
    written
        .ok_or_else(|| format!("write {}: no pipe to the writer", path.display()))?
        .map_err(failed)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("write {}: writer {status}", path.display()))
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Write one FR-236 run record for `results` under `suite`.
fn write_run_record(
    path: &Path,
    suite: &str,
    tool_version: &str,
    timestamp: &str,
    results: &[CaseResult],
) -> Result<(), String> {
    let location = path
        .to_str()
        .ok_or_else(|| "run record destination is not valid UTF-8".to_owned())?;
    let mut record = run_record(tool_version, timestamp, results, location);
    if let Some(members) = record.as_object_mut() {
        members.insert("suite".to_owned(), serde_json::Value::from(suite));
    }
    write_json(path, &record)
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("serialize {}: {error}", path.display()))?;
    bytes.push(b'\n');
    write_record(path, &bytes)
}

/// Write the run records beside `out`, then the verification record at `out`.
#[implements("FR-237-AC-1", "FR-237-AC-2")]
fn retain(
    out: &Path,
    kit: &Kit<'_>,
    claims: &Claims,
    external_tools: &[ExternalTool],
    timestamp: &str,
    executed: &[Executed<'_>],
) -> Result<Outcome, String> {
    let baseline = out.with_extension("run.json");
    let results = executed
        .iter()
        .map(|one| one.result.clone())
        .collect::<Vec<_>>();
    write_run_record(&baseline, "SELFTEST", kit.tool_version, timestamp, &results)?;

    // Faulted runs get their own files and suite names, so none can be read as
    // a run of the released binary.
    let mut seeded_records = Vec::new();
    for channel in Channel::ALL {
        let results = executed
            .iter()
            .flat_map(|one| &one.seeded)
            .filter(|seeded| seeded.channel == channel)
            .map(|seeded| seeded.result.clone())
            .collect::<Vec<_>>();
        if results.iter().all(|result| result.status == NOT_EXECUTED) {
            continue;
        }
        let name = channel.name();
        let path = out.with_extension(format!("seeded-{name}.run.json"));
        write_run_record(
            &path,
            &format!("SELFTEST-SEEDED-{}", name.to_ascii_uppercase()),
            kit.tool_version,
            timestamp,
            &results,
        )?;
        seeded_records.push((channel, file_name(&path)));
    }

    let cases = executed
        .iter()
        .map(|one| verified_case(one, claims, &file_name(&baseline), &seeded_records))
        .collect::<Vec<_>>();
    let released = kit.release.pre.is_empty() && kit.release.build.is_empty();
    let (outcome, independence, findings) = assess(claims, released, &cases);
    let revision = claims.source_revision.as_deref();
    let record = VerificationRecord {
        schema_version: 1,
        outcome,
        independence,
        timestamp,
        os: std::env::consts::OS,
        architecture: std::env::consts::ARCH,
        kit: KitIdentity {
            release: kit.release.to_string(),
            target: kit.runners.as_ref().ok().map(|(target, _)| *target),
            source_revision: revision,
        },
        tools: [ToolIdentity {
            name: "quoin",
            version: kit.release.to_string(),
            source_revision: revision,
        }],
        external_tools,
        reviewer: claims.reviewer.as_deref(),
        cases,
        unselected_cases: SELF_TEST_CASES
            .iter()
            .filter(|case| !executed.iter().any(|one| one.case.id == case.id))
            .map(|case| case.id)
            .collect(),
        findings,
    };
    write_json(out, &record)?;
    Ok(outcome)
}

#[implements("FR-237-AC-2", "FR-237-AC-3")]
fn verified_case(
    executed: &Executed<'_>,
    claims: &Claims,
    baseline: &str,
    seeded_records: &[(Channel, String)],
) -> VerifiedCase {
    let passed_unmodified = executed.result.status == PASS;
    let mismatches = executed
        .seeded
        .iter()
        .map(|seeded| Mismatch {
            channel: seeded.channel,
            status: seeded.result.status,
            applied: seeded.applied,
            detected: passed_unmodified && seeded.applied && seeded.result.status == FAIL,
            run_record: seeded_records
                .iter()
                .find(|(channel, _)| {
                    *channel == seeded.channel && seeded.result.status != NOT_EXECUTED
                })
                .map(|(_, name)| name.clone()),
            detail: seeded.result.detail.clone(),
        })
        .collect();
    VerifiedCase {
        id: executed.case.id,
        criteria: executed.case.criteria,
        authors: claims
            .authors
            .get(executed.case.id)
            .cloned()
            .unwrap_or_default(),
        status: executed.result.status,
        detail: executed.result.detail.clone(),
        run_record: (executed.result.status != NOT_EXECUTED).then(|| baseline.to_owned()),
        mismatches,
    }
}

/// A name as compared between reviewer and author: case and spacing ignored.
fn comparable(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The overall outcome, the independence state and every finding.
///
/// `failed` means a case or a seeded mismatch ran and did not do what it must.
/// Otherwise any finding makes the verification `incomplete`, so it is `passed`
/// only with no finding at all.
#[implements("FR-237-AC-4", "FR-237-AC-6", "FR-237-CON-4")]
fn assess(
    claims: &Claims,
    released: bool,
    cases: &[VerifiedCase],
) -> (Outcome, Independence, Vec<Finding>) {
    let mut findings = Vec::new();
    let mut find = |case: Option<&'static str>, channel: Option<Channel>, message: &str| {
        findings.push(Finding {
            case,
            channel,
            message: message.to_owned(),
        });
    };

    let mut independence = Independence::Established;
    let reviewer = claims.reviewer.as_deref().map(comparable);
    if reviewer.is_none() {
        independence = Independence::Incomplete;
        find(None, None, "the reviewer is not identified");
    }
    for case in cases {
        let authors = case
            .authors
            .iter()
            .map(|name| comparable(name))
            .collect::<Vec<_>>();
        if authors.is_empty() || authors.iter().any(String::is_empty) {
            independence = Independence::Incomplete;
            find(Some(case.id), None, "the case authors are not identified");
        }
        if reviewer
            .as_ref()
            .is_some_and(|reviewer| authors.contains(reviewer))
        {
            independence = Independence::Incomplete;
            find(Some(case.id), None, "the reviewer authored this case");
        }
    }

    if claims.source_revision.is_none() {
        find(None, None, "the source revision is not identified");
    }
    if !released {
        find(
            None,
            None,
            "the binary under test is not a released version",
        );
    }
    if cases.is_empty() {
        find(None, None, "no case was selected");
    }

    let mut failed = false;
    for case in cases {
        if case.status != PASS {
            failed |= matches!(case.status, FAIL | ERROR);
            find(
                Some(case.id),
                None,
                &format!("the unmodified case is {}", case.status),
            );
        }
        for mismatch in case.mismatches.iter().filter(|mismatch| !mismatch.detected) {
            let message = if mismatch.status == NOT_EXECUTED {
                "the seeded mismatch was not executed".to_owned()
            } else {
                failed = true;
                if mismatch.applied {
                    format!(
                        "the seeded mismatch was not detected: the case is {}",
                        mismatch.status
                    )
                } else {
                    "the seeded mismatch was never applied to an output".to_owned()
                }
            };
            find(Some(case.id), Some(mismatch.channel), &message);
        }
    }

    let outcome = if failed {
        Outcome::Failed
    } else if findings.is_empty() {
        Outcome::Passed
    } else {
        Outcome::Incomplete
    };
    (outcome, independence, findings)
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::unwrap_used,
    reason = "in a test, a panic is the failure report"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    const CASE: SelfTestCase = SelfTestCase {
        target: "runner",
        id: "compares_every_channel",
        criteria: &["FR-237-AC-3"],
        channels: &Channel::ALL,
    };

    /// A stand-in binary writing every channel, and a runner whose one test
    /// runs it and then evaluates `checks`, a shell condition over `$status`,
    /// `out`, `err` and `report.txt`.
    fn installation(root: &Path, runner_body: &str) -> PathBuf {
        let binary = root.join("binary");
        write_executable(
            &binary,
            "#!/bin/sh\necho written > report.txt\necho out-line\necho err-line >&2\n",
        )
        .expect("binary");
        write_executable(
            &root.join("runner"),
            &format!(
                "#!/bin/sh\nif [ \"$1\" = --list ]; then echo '{}: test'; exit 0; fi\n{runner_body}\n",
                CASE.id
            ),
        )
        .expect("runner");
        binary
    }

    fn comparing(checks: &str) -> String {
        format!(
            "\"$QUOIN_SELFTEST_BINARY\" > out 2> err\nstatus=$?\n\
             if {checks}; then echo \"test $2 ... ok\"; else echo \"test $2 ... FAILED\"; exit 101; fi"
        )
    }

    const ALL_CHECKS: &str = "[ $status -eq 0 ] && [ \"$(cat out)\" = out-line ] \
         && [ \"$(cat err)\" = err-line ] && [ \"$(cat report.txt)\" = written ]";

    fn execute(root: &Path, runner_body: &str) -> VerifiedCase {
        let binary = installation(root, runner_body);
        let release = semver::Version::new(1, 2, 3);
        let kit = Kit {
            binary: &binary,
            tool_version: "1.2.3\n",
            release: &release,
            runners: Ok(("test-target", root.to_owned())),
        };
        let executed = verify_case(&CASE, &kit, Duration::from_secs(20));
        verified_case(&executed, &independent(), "run.json", &[])
    }

    fn independent() -> Claims {
        Claims {
            reviewer: Some("Rhea Viewer".to_owned()),
            source_revision: Some("revision-1".to_owned()),
            authors: BTreeMap::from([(CASE.id.to_owned(), vec!["Ada Author".to_owned()])]),
        }
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-237-AC-3", "FR-237-AC-6")]
    #[test]
    fn tc_237_every_seeded_channel_fails_a_case_that_compares_it() {
        let root = tempfile::tempdir().expect("root");
        let case = execute(root.path(), &comparing(ALL_CHECKS));
        assert_eq!(case.status, PASS, "{}", case.detail);
        let seen = case
            .mismatches
            .iter()
            .map(|one| (one.channel, one.status, one.applied, one.detected))
            .collect::<Vec<_>>();
        assert_eq!(
            seen,
            Channel::ALL.map(|channel| (channel, FAIL, true, true))
        );
        let (outcome, independence, findings) = assess(&independent(), true, &[case]);
        assert_eq!(outcome, Outcome::Passed, "{findings:?}");
        assert_eq!(independence, Independence::Established);
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-237-AC-3", "FR-237-AC-6")]
    #[test]
    fn tc_237_an_undetected_seeded_mismatch_fails_the_verification() {
        let root = tempfile::tempdir().expect("root");
        // The test compares everything but standard error.
        let checks = "[ $status -eq 0 ] && [ \"$(cat out)\" = out-line ] \
             && [ \"$(cat report.txt)\" = written ]";
        let case = execute(root.path(), &comparing(checks));
        assert_eq!(case.status, PASS, "{}", case.detail);
        let (outcome, _, findings) = assess(&independent(), true, &[case]);
        assert_eq!(outcome, Outcome::Failed);
        let named = findings
            .iter()
            .map(|finding| (finding.case, finding.channel))
            .collect::<Vec<_>>();
        assert_eq!(named, [(Some(CASE.id), Some(Channel::Stderr))]);
    }

    #[cfg(target_os = "linux")]
    #[trace("FR-237-AC-2", "FR-237-CON-4")]
    #[test]
    fn tc_237_a_failed_skipped_or_missing_case_is_visible_and_never_passes() {
        let scenarios = [
            (
                "echo \"test $2 ... FAILED\"; exit 101",
                FAIL,
                Outcome::Failed,
            ),
            ("echo \"test $2 ... ignored\"", ERROR, Outcome::Failed),
        ];
        for (body, status, expected) in scenarios {
            let root = tempfile::tempdir().expect("root");
            let case = execute(root.path(), body);
            assert_eq!(case.status, status, "{body}");
            assert!(case.mismatches.iter().all(|one| !one.detected));
            let (outcome, _, findings) = assess(&independent(), true, &[case]);
            assert_eq!(outcome, expected, "{body}");
            assert!(
                findings
                    .iter()
                    .any(|finding| finding.channel.is_none() && finding.case == Some(CASE.id)),
                "{findings:?}"
            );
        }

        // No runner installed, and a host no runner supports.
        let root = tempfile::tempdir().expect("root");
        let release = semver::Version::new(1, 2, 3);
        for runners in [
            Ok(("test-target", root.path().to_owned())),
            Err("unsupported-platform".to_owned()),
        ] {
            let kit = Kit {
                binary: Path::new("/bin/true"),
                tool_version: "1.2.3\n",
                release: &release,
                runners,
            };
            let executed = verify_case(&CASE, &kit, Duration::from_secs(5));
            let case = verified_case(&executed, &independent(), "run.json", &[]);
            assert_eq!(case.status, NOT_EXECUTED);
            assert_eq!(case.run_record, None);
            assert_ne!(case.detail, "");
            let (outcome, _, _) = assess(&independent(), true, &[case]);
            assert_eq!(outcome, Outcome::Incomplete);
        }
    }

    fn passed_case() -> VerifiedCase {
        VerifiedCase {
            id: CASE.id,
            criteria: CASE.criteria,
            authors: vec!["Ada Author".to_owned()],
            status: PASS,
            detail: String::new(),
            run_record: Some("run.json".to_owned()),
            mismatches: vec![Mismatch {
                channel: Channel::Exit,
                status: FAIL,
                applied: true,
                detected: true,
                run_record: Some("seeded.json".to_owned()),
                detail: String::new(),
            }],
        }
    }

    #[trace("FR-237-AC-4", "FR-237-AC-6")]
    #[test]
    fn tc_237_a_reviewer_who_is_an_author_or_an_unnamed_identity_is_not_independent() {
        let claims = |reviewer: Option<&str>| Claims {
            reviewer: reviewer.map(str::to_owned),
            source_revision: Some("revision-1".to_owned()),
            authors: BTreeMap::new(),
        };
        let authored = |authors: &[&str]| VerifiedCase {
            authors: authors.iter().map(|&name| name.to_owned()).collect(),
            ..passed_case()
        };
        let (outcome, independence, _) =
            assess(&claims(Some("Rhea Viewer")), true, &[authored(&["Ada"])]);
        assert_eq!(
            (outcome, independence),
            (Outcome::Passed, Independence::Established)
        );

        for (reviewer, authors) in [
            (Some("ada  AUTHOR"), &["Grace", "Ada Author"][..]),
            (None, &["Ada Author"][..]),
            (Some("Rhea Viewer"), &[][..]),
            (Some("Rhea Viewer"), &["Ada Author", " "][..]),
        ] {
            let (outcome, independence, findings) =
                assess(&claims(reviewer), true, &[authored(authors)]);
            assert_eq!(
                (outcome, independence),
                (Outcome::Incomplete, Independence::Incomplete),
                "{reviewer:?} {authors:?} {findings:?}"
            );
        }
    }

    #[trace("FR-237-AC-6", "FR-237-CON-4")]
    #[test]
    fn tc_237_a_development_build_or_an_unnamed_revision_does_not_pass() {
        let mut unrevised = independent();
        unrevised.source_revision = None;
        for (claims, released, cases) in [
            (independent(), false, vec![passed_case()]),
            (unrevised, true, vec![passed_case()]),
            (independent(), true, Vec::new()),
        ] {
            let (outcome, _, findings) = assess(&claims, released, &cases);
            assert_eq!(outcome, Outcome::Incomplete, "{findings:?}");
            assert_eq!(findings.len(), 1, "{findings:?}");
        }
    }
}
