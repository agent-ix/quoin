// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin reconcile`: old against new for one migration stage (FR-301 to
//! FR-303). This adapter reads the files and runs the programs; the comparison
//! is in `quoin_core::reconcile`.

mod run;

use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::error::CoreError;
use quoin_core::protocol::Response;
use quoin_core::reconcile::data::{self, DataRequest, File, SourceFiles};
use quoin_core::reconcile::matrix::{self, MatrixRequest};
use quoin_core::reconcile::replay::{self, ReplayRequest};
use quoin_core::reconcile::{Explanation, Input, Report, Summary, digest, invalid, refused, value};
use quoin_quire::{PayloadLimit, payload};
use serde::Deserialize;

pub(crate) const ABOUT: &str =
    "Compare an old system with a new one; fail unexplained differences.";

/// The bytes one run reads, all files together.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    stage: String,
    #[serde(default)]
    explanations: Vec<PathBuf>,
    data: Option<DataRequest>,
    replay: Option<ReplayRequest>,
    matrix: Option<MatrixRequest>,
}

pub(crate) fn command() -> Command {
    Command::new("reconcile")
        .about(ABOUT)
        .arg(
            Arg::new("request")
                .long("request")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .required(true)
                .help("JSON request with the stage and one of data, replay or matrix"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Write the typed report instead of tables"),
        )
        .after_long_help(concat!(
            "REQUEST\n",
            "  stage: name of the migration stage\n",
            "  explanations?: [JSON Lines file]\n",
            "    { difference, reason, recorded_by }\n",
            "    { kind, source?, key?, field?, count, covers, reason, recorded_by }\n",
            "    Run once without `covers`: the report names the digest to state.\n",
            "  and exactly one of\n",
            "  data: { sources: [{ name, files, key: [field], fields?: { from: to },\n",
            "          drop?: { field: reason }, crosswalk? }],\n",
            "          target: { files, key: [field], drop? } }\n",
            "    Record files are JSON Lines. A crosswalk line is { from, to }.\n",
            "  replay: { corpus, new: { program, args? }, old?: { program, args? },\n",
            "            timeout_seconds?, json_stdout?, masks? }\n",
            "    A mask is { in, field?, shape, prefix?, identity? }: a generated value.\n",
            "    in: stdout, stderr or file:<path>. field: /events/*/id in JSON or JSON\n",
            "    Lines. shape: uuid, timestamp or sha256. identity (true) keeps which\n",
            "    values are equal.\n",
            "    In outputs the case directory reads as {case-dir}.\n",
            "    A case is { id, args?, stdin?, files?, expect?: { exit, stdout, stderr?, files? } }.\n",
            "    Without `old`, each case states `expect`. The programs run with your rights.\n",
            "  matrix: { old, new }, two files written by `quoin matrix --json`\n",
            "  Relative paths are resolved from the request file.\n",
            "RESULT\n",
            "  Exit 0: each difference has a recorded explanation. Exit 1: the stage fails.\n",
            "  Exit 2: an input cannot be read in full. Exit 3: invalid request.",
        ))
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let path = arguments
        .get_one::<PathBuf>("request")
        .ok_or("missing request file")?;
    let answer = answer(path, arguments.get_flag("json"));
    Ok(answer.unwrap_or_else(|error| Response::refusal(&error)))
}

/// The files of one request, read under one limit and listed with digests.
struct Reader {
    directory: PathBuf,
    remaining: u64,
    inputs: Vec<Input>,
}

impl Reader {
    #[implements("FR-301-AC-5")]
    fn read(&mut self, path: &Path) -> Result<File, CoreError> {
        let name = path.display().to_string();
        let full = self.directory.join(path);
        let metadata =
            std::fs::metadata(&full).map_err(|error| refused(format!("{name}: {error}")))?;
        if !metadata.is_file() {
            return Err(refused(format!("{name}: not a file")));
        }
        let limit = PayloadLimit::bytes(self.remaining)
            .ok_or_else(|| refused(format!("{name}: the inputs exceed {MAX_INPUT_BYTES} bytes")))?;
        let bytes = payload::read_bounded(&full, limit).map_err(refused)?;
        let length = u64::try_from(bytes.len()).map_err(refused)?;
        self.remaining = self.remaining.saturating_sub(length);
        self.inputs.push(Input {
            path: name.clone(),
            sha256: digest(&bytes),
            bytes: bytes.len(),
        });
        Ok((name, bytes))
    }

    fn all(&mut self, paths: &[PathBuf]) -> Result<Vec<File>, CoreError> {
        paths.iter().map(|path| self.read(path)).collect()
    }
}

fn answer(path: &Path, json: bool) -> Result<Response, CoreError> {
    let path = path
        .canonicalize()
        .map_err(|error| invalid(format!("{}: {error}", path.display())))?;
    let mut reader = Reader {
        directory: path.parent().unwrap_or(&path).to_path_buf(),
        remaining: MAX_INPUT_BYTES,
        inputs: Vec::new(),
    };
    // The request is an input too: it decides what is compared.
    let file = path.file_name().map_or_else(PathBuf::new, PathBuf::from);
    let (_, bytes) = reader.read(&file)?;
    let request: Request =
        value::document(std::str::from_utf8(&bytes).map_err(invalid)?).map_err(invalid)?;
    if request.stage.trim().is_empty() {
        return Err(invalid("`stage` is empty"));
    }
    let mut explanations = Vec::new();
    for (name, bytes) in reader.all(&request.explanations)? {
        explanations.extend(Explanation::read(&name, &bytes)?);
    }
    let stage = request.stage;
    let (differences, summary) = match (request.data, request.replay, request.matrix) {
        (Some(data), None, None) => {
            let sources = data
                .sources
                .iter()
                .map(|source| {
                    Ok(SourceFiles {
                        records: reader.all(&source.files)?,
                        crosswalk: source
                            .crosswalk
                            .as_deref()
                            .map(|path| reader.read(path))
                            .transpose()?,
                    })
                })
                .collect::<Result<Vec<_>, CoreError>>()?;
            let target = reader.all(&data.target.files)?;
            let (differences, summary) = data::compare(&stage, &data, &sources, &target)?;
            (differences, Summary::Data(summary))
        }
        (None, Some(replay), None) => {
            let (name, bytes) = reader.read(&replay.corpus)?;
            let cases = replay::corpus(&name, &bytes, replay.old.is_some())?;
            run::replay(&stage, &reader.directory, &replay, &cases)?
        }
        (None, None, Some(request)) => {
            let (old_name, old) = reader.read(&request.old)?;
            let (new_name, new) = reader.read(&request.new)?;
            let (differences, summary) =
                matrix::compare(&stage, (&old_name, &old), (&new_name, &new))?;
            (differences, Summary::Matrix(summary))
        }
        _ => {
            return Err(invalid(
                "a request has exactly one of `data`, `replay` and `matrix`",
            ));
        }
    };
    let report = Report::new(stage, summary, reader.inputs, differences, &explanations);
    let text = if json {
        serde_json::to_string(&report).map_err(refused)?
    } else {
        report.to_markdown()
    };
    let payload = serde_json::json!({ "rendered": text });
    Ok(match report.qualification() {
        None => Response::ok(payload),
        Some(finding) => Response::partial(payload, &finding),
    })
}
