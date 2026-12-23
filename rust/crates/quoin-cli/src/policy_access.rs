// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin policy-analysis access` (FR-279): read the recorded answers, the
//! exports and the records that one report joins.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::effective_access::{
    AccessQuery, AccessRequest, ConditionInput, read_address, read_limits,
};
use quoin_core::entitlement_snapshots::{Comparison, DriftReport, Source};
use quoin_core::policy_access::{Inputs, RecordedRun, RunKey, TextObservation, report};
use quoin_core::policy_questions::{
    OutputFiles, QUESTION_SET_FILE, QuestionRequest, STAGED_POLICY,
};
use quoin_core::protocol::Response;
use quoin_evidence::DiskEvidence;
use quoin_quire::paths::{Address, QueryLimits, SnapshotRoot};
use quoin_quire::{PayloadLimit, payload};
use serde::Deserialize;

use crate::entitlement_snapshots::{Evidence, Previous, open, rendered, time, within};
use crate::policy_analysis::{MAX_CEDAR_FILE_BYTES, plan};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    scope: String,
    as_of: String,
    known_at: String,
    #[serde(deserialize_with = "read_limits")]
    limits: QueryLimits,
    #[serde(default)]
    conditions: Vec<ConditionInput>,
    sources: Vec<Source>,
    exports: Vec<PathBuf>,
    approved_members: Vec<SnapshotRoot>,
    previous: Option<Previous>,
    #[serde(deserialize_with = "read_address")]
    policy_record: Address,
    watched: BTreeSet<String>,
    question_set: String,
    evidence: PathBuf,
    analysis: RunKey,
    comparison: Option<RunKey>,
    deployed: Option<TextObservation>,
    previously_deployed: Option<TextObservation>,
}

pub(crate) fn command() -> Command {
    let path = |name: &'static str, value: &'static str| {
        Arg::new(name)
            .long(name)
            .value_name(value)
            .value_parser(value_parser!(PathBuf))
            .required(true)
    };
    Command::new("access")
        .about("Report recorded answers beside approved and configured access")
        .arg(path("request", "FILE").help("Local JSON request naming the recorded runs and the dated evidence"))
        .arg(
            path("module", "DIR")
                .action(ArgAction::Append)
                .help("Exact module root. Repeat for Governance, Security and their dependencies"),
        )
        .after_long_help(concat!(
            "REQUEST\n",
            "  scope, as_of, known_at, limits, conditions?, sources, exports, approved_members, previous?:\n",
            "    as in entitlement-snapshots, without a query\n",
            "  policy_record: address of the authorization policy; watched: [category]\n",
            "  question_set: directory of policy-analysis generate; evidence: repository directory\n",
            "  analysis, comparison?: { suite, timestamp } of a recorded run\n",
            "  deployed?, previously_deployed?: { file, source, observed_at, fresh_until }\n",
            "  Relative paths use the request directory. Inputs must stay within that directory.",
        ))
}

#[implements("FR-279-AC-5", "FR-279-AC-10", "FR-279-AC-12", "FR-279-AC-13")]
pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let (scope, modules, request) = open::<Request>(arguments, "policy access request")?;
    let directory = scope.as_path();
    let record = request.policy_record;
    let mut members = request.approved_members.iter();
    let root = members
        .find(|member| member.snapshot.repo == record.repo())
        .and_then(|member| member.root.clone())
        .ok_or_else(|| format!("{record}: its repository is no approved member with a root"))?;
    let evidence = Evidence::read(
        (&scope, &modules),
        &request.exports,
        request.approved_members,
        &request.known_at,
        request.previous,
    )?;
    let policy = evidence.approved.record(&record);
    let policy = policy.ok_or_else(|| format!("{record}: it is not one approved record"))?;
    let root = within(directory, &root)?;
    let plan = plan(
        &root,
        &modules,
        &QuestionRequest {
            record: &root.join(&policy.path),
            given: record.as_str(),
            repository: Some(record.repo()),
            vocabulary: &[],
            watched: &request.watched,
        },
    )
    .map_err(|error| error.to_string())?;
    let store = DiskEvidence::new(within(directory, &request.evidence)?);
    let run = |key| RecordedRun::read(&store, key).map_err(|error| error.to_string());
    let analysis = run(request.analysis)?;
    let comparison = request.comparison.map(run).transpose()?;
    let text = |seen: TextObservation| {
        let bytes = file(directory, Path::new(&seen.file))?;
        Ok::<_, String>((seen, bytes))
    };
    let deployed = request.deployed.map(text).transpose()?;
    let previously_deployed = request.previously_deployed.map(text).transpose()?;
    let evaluation = AccessRequest {
        scope: request.scope,
        as_of: time(&request.as_of)?,
        query: AccessQuery::ToResource {
            resource: record.clone(),
        },
        limits: request.limits,
        conditions: request.conditions,
    };
    let inputs = Inputs {
        history: &evidence.history,
        entitlements: Comparison {
            modules: &modules,
            scope: &scope,
            sources: &request.sources,
            evaluation: &evaluation,
            known_at: &evidence.known_at,
            approved: &evidence.approved,
            previous: evidence.previous(),
        },
        policy_record: &record,
        question_set: &request.question_set,
        files: &question_files(directory, Path::new(&request.question_set))?,
        analysis: &analysis,
        comparison: comparison.as_ref(),
        deployed: deployed.as_ref(),
        previously_deployed: previously_deployed.as_ref(),
    };
    let report = report(&inputs, plan).map_err(|error| error.to_string())?;
    let json = payload::encode("policy access report", &report, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(Response {
        diagnostics: report
            .access
            .values()
            .flat_map(DriftReport::advice)
            .collect(),
        ..rendered(&json)
    })
}

/// The question set, its policies and the staged application policy.
fn question_files(directory: &Path, set: &Path) -> Result<OutputFiles, String> {
    let mut files = OutputFiles::new();
    for name in [QUESTION_SET_FILE, STAGED_POLICY] {
        files.insert(name.to_owned(), file(directory, &set.join(name))?);
    }
    let policies = set.join("policies");
    let failed = |error: std::io::Error| format!("{}: {error}", policies.display());
    let entries = match fs::read_dir(directory.join(&policies)) {
        Ok(entries) => entries,
        // A set without questions has no policies.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(files),
        Err(error) => return Err(failed(error)),
    };
    for entry in entries {
        let name = entry.map_err(failed)?.file_name();
        let bytes = file(directory, &policies.join(&name))?;
        files.insert(format!("policies/{}", name.to_string_lossy()), bytes);
    }
    Ok(files)
}

fn file(directory: &Path, input: &Path) -> Result<Vec<u8>, String> {
    let limit = PayloadLimit::bytes(MAX_CEDAR_FILE_BYTES).ok_or("the file limit is zero")?;
    payload::read_bounded(within(directory, input)?, limit).map_err(|error| error.to_string())
}
