// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin policy-analysis generate` (FR-275): read the records and the two
//! Cedar files, and put the finished question set in place in one step.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_cli_support::core_runtime::settings;
use quoin_core::error::CoreError;
use quoin_core::policy_questions::{
    CATEGORIES, CHECKED_TYPES, CLASSIFICATION, OutputFiles, PolicyQuestionError,
    PolicyQuestionRefusal as Refusal, QuestionPlan, QuestionRequest, check_relative_path,
};
use quoin_core::protocol::{Diagnostic, Response};
use quoin_quire::{ModuleSelection, ScopeRoot, records};
use quoin_store::store::fsync_directory;
use quoin_store::{StoreError, read_regular_file_bounded};
use tempfile::Builder;

pub(crate) const ABOUT: &str = "Generate authorization-policy questions from authored records.";
const DESCRIPTION: &str = "Generate authorization-policy questions from authored records.\n\nThe current directory is the repository root. The command reads the authored\nrecords below spec/ and writes the questions for a Cedar symbolic analysis. It\nruns no analysis and parses no Cedar source.";

/// Most bytes read from one Cedar file, which is all that one analysis request
/// can stage.
pub(crate) const MAX_CEDAR_FILE_BYTES: u64 =
    engineering_assurance::policy_analysis::MAX_INPUT_BYTES;

const RECORD: &str = "policy-record";
const OUTPUT: &str = "output-dir";
const WATCH: &str = "watch";

type Result<T> = std::result::Result<T, PolicyQuestionError>;

pub(crate) fn command() -> Command {
    Command::new("policy-analysis")
        .about(ABOUT)
        .long_about(DESCRIPTION)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("generate")
                .about("Write one never-permits question for each role, asset and verb that no record grants")
                .arg(
                    Arg::new(RECORD)
                        .long(RECORD)
                        .value_name("PATH")
                        .required(true)
                        .help("Authorization-policy record, relative to the repository"),
                )
                .arg(
                    Arg::new(OUTPUT)
                        .long(OUTPUT)
                        .value_name("DIR")
                        .required(true)
                        .help("Absent or empty directory for the question set, relative to the repository"),
                )
                .arg(
                    Arg::new(WATCH)
                        .long(WATCH)
                        .value_name("CATEGORY")
                        .action(ArgAction::Append)
                        .default_value("health")
                        .help("One regulated category to ask about; repeat for more"),
                ),
        )
        .subcommand(crate::policy_access::command())
}

pub(crate) fn run(arguments: &ArgMatches) -> std::result::Result<Response, String> {
    if let Some(arguments) = arguments.subcommand_matches("access") {
        return crate::policy_access::run(arguments);
    }
    let arguments = arguments
        .subcommand_matches("generate")
        .ok_or("an unknown policy-analysis command reached dispatch")?;
    let text = |name| {
        arguments
            .get_one::<String>(name)
            .map(String::as_str)
            .ok_or_else(|| format!("missing --{name}"))
    };
    let watched: BTreeSet<String> = arguments
        .get_many::<String>(WATCH)
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let root = ScopeRoot::open(".").map_err(|error| error.to_string())?;
    Ok(
        match generate(root.as_path(), text(RECORD)?, text(OUTPUT)?, &watched) {
            Ok((summary, notices)) => {
                let mut response = Response::ok(serde_json::json!({ "rendered": summary }));
                response.diagnostics = notices;
                response
            }
            Err(error) => Response::refusal(&CoreError::from(error)),
        },
    )
}

/// Generate one question set; the summary line, and what was left out.
#[implements("FR-275-AC-4", "FR-275-AC-8")]
fn generate(
    root: &Path,
    record: &str,
    output: &str,
    watched: &BTreeSet<String>,
) -> Result<(String, Vec<Diagnostic>)> {
    check_relative_path("--policy-record", record)?;
    check_relative_path("--output-dir", output)?;
    let target = output_directory(root, output)?;
    let (record_path, _) = input(root, "--policy-record", record)?;
    let repository = quoin_config::package_from_git_config(root);
    let plan = plan(
        root,
        &ModuleSelection::ScopeOrAmbient(settings().ix_home),
        &QuestionRequest {
            record: &record_path,
            given: record,
            repository: repository.as_deref(),
            vocabulary: &[],
            watched,
        },
    )?;
    let (_, policy) = input(root, "policy_file", plan.policy_file())?;
    let (_, schema) = input(root, "schema_file", plan.schema_file())?;
    let answer = (plan.summary(), plan.notices().to_vec());
    publish(&target, output, &plan.into_files(policy, schema)?)?;
    Ok(answer)
}

/// Decide the questions from the records below `root`. The vocabulary of the
/// request is read from the modules.
pub(crate) fn plan(
    root: &Path,
    modules: &ModuleSelection,
    request: &QuestionRequest<'_>,
) -> Result<QuestionPlan> {
    let unavailable = |error: quoin_quire::Error| {
        PolicyQuestionError::new(
            Refusal::RecordsUnavailable,
            "--policy-record",
            request.given,
            error.to_string(),
        )
    };
    let vocabulary = records::declared_choices(root, modules, CLASSIFICATION, CATEGORIES)
        .map_err(unavailable)?;
    let corpus = records::read_documents(root, modules, CHECKED_TYPES).map_err(unavailable)?;
    let vocabulary = &vocabulary;
    QuestionPlan::new(
        &corpus,
        &QuestionRequest {
            vocabulary,
            ..*request
        },
    )
}

/// Read one regular file of the repository, with its canonical path.
#[implements("FR-275-AC-8")]
fn input(root: &Path, field: &str, given: &str) -> Result<(PathBuf, Vec<u8>)> {
    let refuse = |refusal, detail: String| PolicyQuestionError::new(refusal, field, given, detail);
    let path = root.join(given);
    let bytes =
        read_regular_file_bounded(&path, MAX_CEDAR_FILE_BYTES).map_err(|error| match error {
            StoreError::ReadSourceIsSymlink { .. }
            | StoreError::ReadSourceNotRegularFile { .. } => {
                refuse(Refusal::InputNotRegular, error.to_string())
            }
            _ => refuse(Refusal::InputUnavailable, error.to_string()),
        })?;
    let path = path
        .canonicalize()
        .map_err(|error| refuse(Refusal::InputUnavailable, error.to_string()))?;
    if !path.starts_with(root) {
        return Err(refuse(
            Refusal::InvalidPath,
            "a link leads out of the repository".to_owned(),
        ));
    }
    Ok((path, bytes))
}

/// The output directory, when it is inside the repository and holds nothing.
fn output_directory(root: &Path, given: &str) -> Result<PathBuf> {
    let refuse =
        |refusal, detail: String| PolicyQuestionError::new(refusal, "--output-dir", given, detail);
    let target = root.join(given);
    let existing = target
        .ancestors()
        .find(|path| path.symlink_metadata().is_ok())
        .unwrap_or(root);
    let canonical = existing
        .canonicalize()
        .map_err(|error| refuse(Refusal::OutputFailed, error.to_string()))?;
    if !canonical.starts_with(root) {
        return Err(refuse(
            Refusal::InvalidPath,
            "a link leads out of the repository".to_owned(),
        ));
    }
    let first = match fs::read_dir(&target) {
        Ok(mut entries) => entries.next(),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(refuse(Refusal::OutputFailed, error.to_string())),
    };
    if first.is_some() {
        return Err(refuse(
            Refusal::OutputDirectoryNotEmpty,
            "it holds files; nothing was changed".to_owned(),
        ));
    }
    Ok(target)
}

/// Write every file beside the target, then rename the whole directory into
/// place, so a failure leaves none of them there.
#[implements("FR-275-AC-4", "FR-275-AC-10")]
fn publish(target: &Path, given: &str, files: &OutputFiles) -> Result<()> {
    let failed = |error: &dyn std::fmt::Display| {
        PolicyQuestionError::new(
            Refusal::OutputFailed,
            "--output-dir",
            given,
            error.to_string(),
        )
    };
    let parent = target.parent().ok_or_else(|| failed(&"no parent"))?;
    fs::create_dir_all(parent).map_err(|error| failed(&error))?;
    let staging = Builder::new()
        .prefix(".policy-analysis-")
        .tempdir_in(parent)
        .map_err(|error| failed(&error))?;
    // A child of the private temporary directory, so the published directory
    // has the usual permissions.
    let staged = staging.path().join("new");
    for (path, bytes) in files {
        let path = staged.join(path);
        let directory = path.parent().unwrap_or(&staged);
        fs::create_dir_all(directory).map_err(|error| failed(&error))?;
        fs::write(&path, bytes).map_err(|error| failed(&error))?;
    }
    match fs::remove_dir(target) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(failed(&error)),
    }
    fs::rename(&staged, target).map_err(|error| failed(&error))?;
    fsync_directory(parent).map_err(|error| failed(&error))
}
