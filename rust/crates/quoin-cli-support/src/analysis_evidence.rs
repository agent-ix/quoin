// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Host-side assembly for the read-only FR-153 analysis evidence bridge.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::process::Output;

use clap::ArgMatches;
use ix_trace_rs::implements;
use quoin_core::protocol::Diagnostic;
use quoin_evidence::is_ahead_of_clock;
use quoin_evidence::monitoring::StoredSessions;
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, TRUST_DIR, record_path, suite_dir};
use quoin_evidence::qualify::manual::{
    INSPECTION_PROTOCOL, SIGNED_INSPECTION_PROTOCOL, Signer, covers_protocol,
};
use quoin_evidence::qualify::{
    ActorAdmission, Cause, ExecutionAssociation, HostObservations, INSPECTION_USE_DECISION,
    POSITIVE_USE_DECISION, RetainedRun, RunObservation, USE_DECISIONS,
};
use quoin_evidence::source::DiskEvidence;
use quoin_evidence::store::{
    is_policy_analysis_tool, list_recorded_suites, list_runs, read_policy_analyses,
    validate_run_record,
};
use quoin_evidence::trust::validate_trust_decision;
use quoin_evidence::types::{Binding, MockInjection, RunRecord, SuiteUninspected, TrustDecision};
use quoin_quire::coverage::Request as ScopeRequest;
use quoin_quire::ids::{ModuleRoot, ScopeRoot};
use quoin_quire::modules::ModuleSelection;
use quoin_quire_types::Obligation;
use quoin_store::trusted_git::holds;

use crate::ci_collector::{Collected, Collector, NotAdmitted, Subject};
use crate::core_runtime::{Failure, settings};
use crate::run_observation::RunObservationFile;
use crate::signed_response::{SignedResponses, Trust, ssh_keygen};

/// Carry an exact native target onto a CLI obligation only where both the
/// obligation id and target are unique in the evidence-mode matrix.
///
/// # Errors
///
/// Returns an error for an invalid matrix target identity.
pub fn attach_unique_target_identities(
    obligations: &mut [Obligation],
    coverage_matrix: &[serde_json::Value],
) -> Result<(), String> {
    let mut criteria_by_id: std::collections::BTreeMap<
        String,
        Vec<quoin_quire_types::TargetLocus>,
    > = std::collections::BTreeMap::new();
    let mut criteria_counts = std::collections::BTreeMap::<String, usize>::new();
    for requirement in coverage_matrix {
        let criteria = requirement
            .get("criteria")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "analysis evidence coverage requirement omitted criteria".to_owned())?;
        for criterion in criteria {
            let id = criterion
                .get("id")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "analysis evidence criterion omitted id".to_owned())?;
            *criteria_counts.entry(id.to_owned()).or_default() += 1;
            if let Some(identity) = criterion.get("identity").filter(|value| !value.is_null()) {
                let identity = serde_json::from_value(identity.clone()).map_err(|error| {
                    format!("analysis evidence criterion identity is malformed: {error}")
                })?;
                criteria_by_id
                    .entry(id.to_owned())
                    .or_default()
                    .push(identity);
            }
        }
    }
    let mut obligation_counts = std::collections::BTreeMap::<String, usize>::new();
    for obligation in obligations.iter() {
        *obligation_counts.entry(obligation.id.clone()).or_default() += 1;
    }
    for obligation in obligations {
        if obligation_counts.get(obligation.id.as_str()) != Some(&1) {
            continue;
        }
        if criteria_counts.get(&obligation.id) != Some(&1) {
            continue;
        }
        if let Some([identity]) = criteria_by_id.get(&obligation.id).map(Vec::as_slice) {
            obligation.identity = Some(identity.clone());
        }
    }
    Ok(())
}

/// Everything the host supplies to one read: caller observations, the trust
/// inputs and the collector settings.
#[derive(Default)]
pub struct HostInputs {
    /// The `--run-observation` files.
    pub(crate) observations: Vec<RunObservationFile>,
    /// The configured signature verifier.
    pub(crate) signature_verifier: Option<SignatureVerifier>,
    /// The trust in Signet responses beside signed attestations.
    pub(crate) signed_responses: Option<SignedResponses>,
    /// The repository being qualified, as `owner/name`.
    pub(crate) github_repository: Option<String>,
    /// The protected branch whose policy the collector verifier reads.
    pub(crate) base_branch: String,
    /// The `gh` program; `gh` on `PATH` when empty.
    pub(crate) gh: std::ffi::OsString,
    /// Read no git: no HEAD, no history and so no admitted signer or decision.
    pub(crate) without_git: bool,
}

impl HostInputs {
    /// Exclude repository history and signer admission from the evidence read.
    #[must_use]
    pub fn without_git() -> Self {
        Self {
            without_git: true,
            ..Self::default()
        }
    }

    /// Read the host options shared by the evidence read commands.
    ///
    /// # Errors
    ///
    /// Returns an error if an observation or trust input cannot be loaded.
    pub fn from_arguments(arguments: &ArgMatches) -> Result<Self, String> {
        let many = |name: &str| {
            arguments
                .try_get_many::<String>(name)
                .ok()
                .flatten()
                .map_or_else(Vec::new, |values| values.cloned().collect::<Vec<_>>())
        };
        let one = |name: &str| many(name).pop();
        let signature_verifier = signature_verifier(arguments)?;
        let signed_responses = signed_responses(
            &many(SIGNET_SIGNER),
            signature_verifier.as_ref(),
            one("github-repository"),
        )?;
        Ok(Self {
            observations: crate::run_observation::read_run_observations(&many("run-observation"))?,
            signature_verifier,
            signed_responses,
            github_repository: one("github-repository"),
            base_branch: one("base-branch").unwrap_or_else(|| "main".to_owned()),
            gh: std::ffi::OsString::new(),
            without_git: false,
        })
    }

    fn collector(&self, repository: &str) -> Option<Collector> {
        let verifier = self.signature_verifier.as_ref()?;
        Some(Collector {
            engineering_assurance: verifier.executable.clone(),
            gh: if self.gh.is_empty() {
                "gh".into()
            } else {
                self.gh.clone()
            },
            repository: PathBuf::from(repository),
            github_repository: self.github_repository.clone()?,
            base_branch: self.base_branch.clone(),
        })
    }
}

/// The host options of the evidence read commands, beside the trust inputs.
#[must_use]
pub fn host_arguments() -> [clap::Arg; 3] {
    let value = |name: &'static str, value_name: &'static str, help: &'static str| {
        clap::Arg::new(name)
            .long(name)
            .num_args(1)
            .value_name(value_name)
            .help(help)
    };
    [
        value(
            "github-repository",
            "OWNER/NAME",
            "Repository whose signed execution observations are collected.",
        ),
        value(
            "base-branch",
            "BRANCH",
            "Protected branch holding the signer policy (default main).",
        ),
        clap::Arg::new(FROM_BASE_BRANCH)
            .long(FROM_BASE_BRANCH)
            .action(clap::ArgAction::SetTrue)
            .help("Read the trusted signers from the protected branch, not a supplied file."),
    ]
}

/// The option of the commands that qualify Inspection attestations, beside
/// `--allowed-signers`.
#[must_use]
pub fn signet_signer_argument() -> clap::Arg {
    clap::Arg::new(SIGNET_SIGNER)
        .long(SIGNET_SIGNER)
        .num_args(1)
        .action(clap::ArgAction::Append)
        .value_name("ABSOLUTE-PATH")
        .help("Signet public enrollment of a trusted signer (repeatable); supplied with --allowed-signers.")
}

/// Run the FR-153 qualifier over every current retained run and caller observation.
///
/// The diagnostics name each damaged policy analysis (FR-276); the caller shows
/// them.
///
/// # Errors
///
/// Returns a host failure or the engine refusal when evidence cannot be qualified.
pub fn compute(
    repo: &str,
    module_paths: &[String],
    audit_inputs: &serde_json::Value,
    obligations: &[Obligation],
    host: &HostInputs,
) -> Result<(quoin_quire::evidence::Outcome, Vec<Diagnostic>), Failure> {
    let (request, diagnostics) = request(repo, module_paths, audit_inputs, obligations, host)?;
    let is_ambient = request.scope.modules.is_ambient(&request.scope.scope);
    quoin_quire::evidence::compute(&request)
        .map(|outcome| (outcome, diagnostics))
        .map_err(|error| Failure::from_quire(&error, "evidence.compute", is_ambient))
}

/// What the matrix takes from one engine result.
pub(crate) struct MatrixAnalysis {
    pub(crate) outcome: quoin_quire::evidence::Outcome,
    /// The rendered design rows.
    pub(crate) design: serde_json::Value,
    /// Every relation the engine dropped from them.
    pub(crate) design_errors: Vec<serde_json::Value>,
    /// The retained runs used for qualification.
    pub(crate) runs: Vec<RetainedRun>,
    /// Each damaged policy analysis.
    pub(crate) diagnostics: Vec<Diagnostic>,
}

/// Render design rows and preserve dropped-relation errors from the same engine
/// result, alongside the exact native identities and retained runs used for
/// qualification.
#[implements("FR-165-AC-21")]
pub(crate) fn compute_for_matrix(
    repo: &str,
    module_paths: &[String],
    audit_inputs: &serde_json::Value,
    obligations: &[Obligation],
    host: &HostInputs,
) -> Result<MatrixAnalysis, Failure> {
    let (request, diagnostics) = request(repo, module_paths, audit_inputs, obligations, host)?;
    let is_ambient = request.scope.modules.is_ambient(&request.scope.scope);
    let (outcome, design) = quoin_quire::evidence::compute_for_matrix(&request)
        .map_err(|error| Failure::from_quire(&error, "evidence.compute_for_matrix", is_ambient))?;
    let rows = serde_json::to_value(design.entries)
        .map_err(|error| format!("analysis design matrix is malformed: {error}"))?;
    let design_errors = design
        .errors
        .into_iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("analysis design matrix errors are malformed: {error}"))?;
    Ok(MatrixAnalysis {
        outcome,
        design: rows,
        design_errors,
        runs: request.runs,
        diagnostics,
    })
}

/// What the repository states beside its retained runs. Without git no HEAD is
/// read and nobody is admitted: the records are what the files on disk say.
#[implements("FR-166-CON-1", "FR-166-AC-2")]
fn repository_observations(repo: &str, inputs: &HostInputs) -> Result<HostObservations, String> {
    let verifier = inputs.signature_verifier.as_ref();
    let mut host = if inputs.without_git {
        let (inspections, waivers) = crate::manual_acts::records_on_disk(repo)?;
        HostObservations {
            inspections,
            waivers,
            ..HostObservations::default()
        }
    } else {
        let mut host = host_observations(repo, &inputs.observations, verifier)?;
        let read = crate::manual_acts::Reader {
            repo,
            responses: inputs.signed_responses.as_ref(),
            selected_head: host.selected_head.as_deref(),
        }
        .read(verifier)?;
        host.inspections = read.admitted;
        host.held_inspections = read.held;
        host.waivers = crate::manual_acts::waivers(repo, verifier)?;
        host
    };
    host.repository.clone_from(&inputs.github_repository);
    Ok(host)
}

fn request(
    repo: &str,
    module_paths: &[String],
    audit_inputs: &serde_json::Value,
    obligations: &[Obligation],
    inputs: &HostInputs,
) -> Result<(quoin_quire::evidence::Request, Vec<Diagnostic>), String> {
    let observations = inputs.observations.as_slice();
    let signature_verifier = inputs.signature_verifier.as_ref();
    let modules = module_selection(module_paths)?;
    let scope = ScopeRoot::open(repo).map_err(|error| error.to_string())?;
    let canonical_repo = Path::new(repo)
        .canonicalize()
        .map_err(|error| format!("repository is unavailable: {error}"))?;
    let canonical_repo = canonical_repo
        .to_str()
        .ok_or_else(|| "repository path is not UTF-8".to_owned())?;
    let mut host = repository_observations(canonical_repo, inputs)?;
    let sessions = crate::monitoring::stored(audit_inputs)?;
    let known = obligations
        .iter()
        .map(|obligation| obligation.id.as_str())
        .collect();
    host.monitoring = crate::monitoring::judge(
        canonical_repo,
        audit_inputs,
        &sessions,
        &host.inspections,
        &known,
    )?;
    crate::monitoring::without_closings(&mut host.inspections, &sessions);
    let current_formal_rule_status = observations
        .iter()
        .any(|observation| observation.run_kind.as_deref() == Some("formal_rule"))
        .then(|| fresh_formal_rule_status(canonical_repo, module_paths, signature_verifier))
        .flatten();
    // An admitted owner is authorized for every obligation in the selected
    // inventory (FR-116 actor authority).
    let authorized = obligations
        .iter()
        .map(|obligation| obligation.id.clone())
        .collect::<Vec<_>>();
    let (runs, diagnostics) = retained_runs(
        canonical_repo,
        &HostRead {
            inputs,
            authorized: &authorized,
            current_formal_rule_status: current_formal_rule_status.as_ref(),
            sessions: &sessions,
        },
    )?;
    // Both members are written by the counting rule, so a caller that hands on
    // the stored bindings without it is refused.
    let mut bindings =
        decode_field::<Vec<Binding>>(audit_inputs, "stored_bindings")?.unwrap_or_default();
    // A binding to a suite of sessions is no act either (FR-116-AC-28).
    bindings.retain(|binding| {
        let mut suites = sessions.sessions.iter().map(|session| &session.suite);
        !suites.any(|suite| *suite == binding.suite)
    });
    let unbacked_tests = decode_field(audit_inputs, "unbacked_tests")?.unwrap_or_default();
    let injections = decode_field::<Vec<MockInjection>>(audit_inputs, "injections")?;
    let mock_inspection_suites =
        decode_field::<Vec<String>>(audit_inputs, "mock_inspection_suites")?;
    let uninspected_tests =
        decode_field::<Vec<SuiteUninspected>>(audit_inputs, "uninspected_tests")?;
    let doctested = doctested_obligations(&runs);
    let counted = obligations
        .iter()
        .filter(|obligation| match obligation.method.as_deref() {
            Some("Analysis") => true,
            Some("Test") => doctested.contains(obligation.id.as_str()),
            _ => false,
        })
        .collect::<Vec<_>>();
    let requested = counted
        .iter()
        .map(|obligation| obligation.id.clone())
        .collect();
    let requested_targets = counted
        .iter()
        .map(|obligation| obligation.identity.clone())
        .collect();
    let request = quoin_quire::evidence::Request {
        scope: ScopeRequest { scope, modules },
        requested,
        requested_targets,
        runs,
        bindings,
        unbacked_tests,
        injections,
        mock_inspection_suites,
        uninspected_tests: uninspected_tests.unwrap_or_default(),
        host,
    };
    Ok((request, diagnostics))
}

/// Host-configured verifier and signer trust store for actor admission.
pub(crate) struct SignatureVerifier {
    /// Engineering-assurance executable.
    pub(crate) executable: PathBuf,
    /// SSH allowed-signers file used by engineering-assurance.
    pub(crate) allowed_signers: PathBuf,
    /// Optional Sigstore identity expectations.
    pub(crate) gitsign: Option<serde_json::Value>,
    /// The staged copy of the protected branch signers, removed with the verifier.
    #[allow(
        dead_code,
        reason = "held so the staged copy lives as long as the verifier"
    )]
    pub(crate) staged: Option<tempfile::TempDir>,
}

/// Read the configured signature verifier and its trust inputs from the host CLI.
pub(crate) fn signature_verifier(
    arguments: &ArgMatches,
) -> Result<Option<SignatureVerifier>, String> {
    let executable = arguments.get_one::<String>("engineering-assurance");
    let from_branch = arguments
        .try_get_one::<bool>(FROM_BASE_BRANCH)
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false);
    let protected = if from_branch {
        let repo = arguments
            .try_get_one::<String>("repo")
            .ok()
            .flatten()
            .ok_or("--allowed-signers-from-base-branch needs --repo")?;
        let branch = arguments
            .try_get_one::<String>("base-branch")
            .ok()
            .flatten()
            .map_or("main", String::as_str);
        if arguments.get_one::<String>("allowed-signers").is_some() {
            return Err(
                "--allowed-signers and --allowed-signers-from-base-branch are exclusive".to_owned(),
            );
        }
        let github_repository = arguments
            .try_get_one::<String>("github-repository")
            .ok()
            .flatten()
            .ok_or("--allowed-signers-from-base-branch needs --github-repository")?;
        let (directory, file) = protected_allowed_signers(repo, github_repository, branch)?;
        Some((directory, file.to_string_lossy().into_owned()))
    } else {
        None
    };
    let allowed_signers = protected
        .as_ref()
        .map(|(_, file)| file)
        .or_else(|| arguments.get_one::<String>("allowed-signers"));
    let (Some(executable), Some(allowed_signers)) = (executable, allowed_signers) else {
        if executable.is_none() && allowed_signers.is_none() {
            return Ok(None);
        }
        return Err(
            "--engineering-assurance and --allowed-signers must be supplied together".to_owned(),
        );
    };
    let executable = absolute_existing_file(executable, "--engineering-assurance")?;
    let allowed_signers = absolute_existing_file(allowed_signers, "--allowed-signers")?;
    let identity = arguments.get_one::<String>("gitsign-certificate-identity");
    let issuer = arguments.get_one::<String>("gitsign-certificate-oidc-issuer");
    let principal = arguments.get_one::<String>("gitsign-principal");
    let gitsign = match (identity, issuer, principal) {
        (None, None, None) => None,
        (Some(identity), Some(issuer), Some(principal)) => Some(serde_json::json!({
            "certificate_identity": identity,
            "certificate_oidc_issuer": issuer,
            "principal": principal,
        })),
        _ => return Err("all three gitsign identity options must be supplied together".to_owned()),
    };
    Ok(Some(SignatureVerifier {
        executable,
        allowed_signers,
        gitsign,
        staged: protected.map(|(directory, _)| directory),
    }))
}

/// The flag that reads the trusted signers from the protected default branch.
const FROM_BASE_BRANCH: &str = "allowed-signers-from-base-branch";
/// The flag that names one Signet public enrollment.
const SIGNET_SIGNER: &str = "signet-signer";
/// Where the repository keeps the signers its Inspections are verified against.
const SIGNERS_PATH: &str = ".engineering-assurance/allowed_signers";
/// Where the repository keeps the Signet public enrollments of those signers.
const ENROLLMENTS_DIR: &str = ".engineering-assurance/signet";
/// Where the enrollments of the protected branch are staged, beside its signers.
const STAGED_ENROLLMENTS: &str = "signet";

/// The trust in signed responses: the trusted signers file with the enrollments
/// staged from the same protected commit, or with the files the caller names.
#[implements("FR-116-AC-29", "FR-116-AC-30")]
fn signed_responses(
    named: &[String],
    verifier: Option<&SignatureVerifier>,
    repository: Option<String>,
) -> Result<Option<SignedResponses>, String> {
    let Some(verifier) = verifier else {
        if named.is_empty() {
            return Ok(None);
        }
        return Err(format!(
            "--{SIGNET_SIGNER} needs --engineering-assurance and --allowed-signers"
        ));
    };
    let files = match &verifier.staged {
        Some(_) if !named.is_empty() => {
            return Err(format!(
                "--{SIGNET_SIGNER} and --{FROM_BASE_BRANCH} are exclusive"
            ));
        }
        Some(staged) => staged_enrollments(staged.path())?,
        None => named
            .iter()
            .map(|file| absolute_existing_file(file, &format!("--{SIGNET_SIGNER}")))
            .collect::<Result<_, _>>()?,
    };
    let read = |file: &Path| {
        std::fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))
    };
    let enrollments = files
        .into_iter()
        .map(|file| {
            let name = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            Ok((name, read(&file)?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    SignedResponses::new(Trust {
        enrollments,
        trusted_signers: read(&verifier.allowed_signers)?,
        repository,
        tool: ssh_keygen(std::env::var_os("PATH").as_deref()),
        clock: Box::new(ix_signet::acceptance::SystemClock),
    })
    .map(Some)
}

/// The enrollment files [`stage_enrollments`] wrote, in name order.
fn staged_enrollments(staged: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = std::fs::read_dir(staged.join(STAGED_ENROLLMENTS))
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|error| format!("cannot list the staged Signet enrollments: {error}"))?
        .into_iter()
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    files.sort();
    Ok(files)
}

/// Copy the Signet enrollments `commit` holds into the staged directory.
fn stage_enrollments(repo: &str, commit: &str, staged: &Path) -> Result<(), String> {
    let cannot = |error: &dyn std::fmt::Display| {
        format!("cannot stage the protected Signet enrollments: {error}")
    };
    let directory = staged.join(STAGED_ENROLLMENTS);
    std::fs::create_dir(&directory).map_err(|error| cannot(&error))?;
    let listed = git(
        repo,
        &[
            "ls-tree",
            "-z",
            "--name-only",
            commit,
            "--",
            &format!("{ENROLLMENTS_DIR}/"),
        ],
    )
    .map_err(|error| cannot(&error))?;
    if !listed.status.success() {
        return Err(cannot(&String::from_utf8_lossy(&listed.stderr).trim()));
    }
    let listed = String::from_utf8(listed.stdout).map_err(|error| cannot(&error))?;
    for file in listed.split_terminator('\0') {
        let Some(name) = file
            .strip_prefix(ENROLLMENTS_DIR)
            .and_then(|name| name.strip_prefix('/'))
            .filter(|name| Path::new(name).extension() == Some("json".as_ref()))
        else {
            continue;
        };
        let bytes =
            git_show(repo, commit, file).ok_or_else(|| cannot(&format!("cannot read {file}")))?;
        std::fs::write(directory.join(name), bytes).map_err(|error| cannot(&error))?;
    }
    Ok(())
}

/// The trusted signers file as the protected default branch holds it, copied
/// to a file the verifier can read. The commit comes from the GitHub API (the
/// repository's default branch, which must be protected), never from a local or
/// remote-tracking ref, so a stale ref, a fork `origin` or an unpushed commit
/// supplies no key. The commit must be present locally; it is not fetched.
/// The returned directory removes the copy when dropped.
#[implements("FR-116-AC-24")]
pub(crate) fn protected_allowed_signers(
    repo: &str,
    github_repository: &str,
    branch: &str,
) -> Result<(tempfile::TempDir, PathBuf), String> {
    protected_allowed_signers_with_api(repo, github_repository, branch, github_api)
}

/// One GitHub API answer, read through `gh`.
fn github_api(path: &str) -> Result<serde_json::Value, String> {
    let output = std::process::Command::new("gh")
        .args(["api", path])
        .output()
        .map_err(|error| format!("gh is unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!("gh api {path} failed"));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("gh api {path} returned invalid JSON: {error}"))
}

#[implements("FR-116-AC-24")]
fn protected_allowed_signers_with_api(
    repo: &str,
    github_repository: &str,
    branch: &str,
    api: impl Fn(&str) -> Result<serde_json::Value, String>,
) -> Result<(tempfile::TempDir, PathBuf), String> {
    let commit = &protected_commit_with_api(repo, github_repository, branch, api)?;
    let bytes = git_show(repo, commit, SIGNERS_PATH)
        .ok_or_else(|| format!("the protected branch commit {commit} holds no {SIGNERS_PATH}"))?;
    let directory = tempfile::Builder::new()
        .prefix("quoin-protected-signers")
        .tempdir()
        .map_err(|error| format!("cannot stage the protected signers: {error}"))?;
    let file = directory.path().join("allowed_signers");
    std::fs::write(&file, bytes)
        .map_err(|error| format!("cannot stage the protected signers: {error}"))?;
    stage_enrollments(repo, commit, directory.path())?;
    Ok((directory, file))
}

/// The commit GitHub reports for the protected default branch, which the
/// checkout holds.
///
/// # Errors
///
/// When `branch` is not the default branch, is not protected, or its commit is
/// not in the checkout.
#[implements("FR-116-AC-36")]
pub(crate) fn protected_commit(
    repo: &str,
    github_repository: &str,
    branch: &str,
) -> Result<String, String> {
    protected_commit_with_api(repo, github_repository, branch, github_api)
}

#[implements("FR-116-AC-24")]
fn protected_commit_with_api(
    repo: &str,
    github_repository: &str,
    branch: &str,
    api: impl Fn(&str) -> Result<serde_json::Value, String>,
) -> Result<String, String> {
    let named = |value: &str| {
        !value.is_empty()
            && !value.starts_with('-')
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/')
            })
    };
    if !named(branch) || !named(github_repository) {
        return Err("the repository or branch name is not usable".to_owned());
    }
    let repository = api(&format!("repos/{github_repository}"))?;
    if repository
        .get("default_branch")
        .and_then(serde_json::Value::as_str)
        != Some(branch)
    {
        return Err(format!(
            "{branch} is not the default branch of {github_repository}"
        ));
    }
    let tip = api(&format!("repos/{github_repository}/branches/{branch}"))?;
    if tip.get("protected").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err(format!("the default branch {branch} is not protected"));
    }
    let commit = tip
        .pointer("/commit/sha")
        .and_then(serde_json::Value::as_str)
        .filter(|sha| valid_object_id(sha))
        .ok_or("the protected branch reports no commit")?;
    let present = git(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .is_ok_and(|output| output.status.success());
    if !present {
        return Err(format!(
            "the protected branch commit {commit} is not in this checkout; fetch it first"
        ));
    }
    Ok(commit.to_owned())
}

fn absolute_existing_file(value: &str, flag: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value);
    if value.is_empty() || value.contains('\0') || !path.is_absolute() {
        return Err(format!("{flag} must be an absolute path"));
    }
    if !path.is_file() {
        return Err(format!("{flag} is not a readable file"));
    }
    Ok(path)
}

///
/// # Errors
///
/// Returns an error if a supplied module path cannot be resolved.
pub fn module_selection(paths: &[String]) -> Result<ModuleSelection, String> {
    if paths.is_empty() {
        // Match `quire.coverage`: an inline module at the repository root is
        // the selected model before ambient discovery. The matrix and release
        // snapshot pass no module flags by default, and their analysis join
        // must use the same model as the coverage walk.
        return Ok(ModuleSelection::ScopeOrAmbient(settings().ix_home));
    }
    let roots = paths
        .iter()
        .map(ModuleRoot::open)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(ModuleSelection::Closed(roots))
}

fn decode_field<T: serde::de::DeserializeOwned>(
    object: &serde_json::Value,
    field: &str,
) -> Result<Option<T>, String> {
    let value = object
        .get(field)
        .ok_or_else(|| format!("evidence.audit_inputs omitted {field}"))?;
    if value.is_null() {
        return Ok(None);
    }
    serde_json::from_value(value.clone())
        .map(Some)
        .map_err(|error| format!("evidence.audit_inputs {field} is malformed: {error}"))
}

/// What assembling every retained run reads beside the store.
struct HostRead<'a> {
    inputs: &'a HostInputs,
    authorized: &'a [String],
    current_formal_rule_status: Option<&'a serde_json::Value>,
    /// The monitoring sessions, whose runs and bindings are no act.
    sessions: &'a StoredSessions,
}

impl HostRead<'_> {
    fn observed(&self, record: &str) -> Option<&RunObservationFile> {
        self.inputs
            .observations
            .iter()
            .find(|observation| observation.record == record)
    }
}

/// Every retained run, and a diagnostic for each damaged policy analysis.
#[implements("FR-116-AC-28")]
fn retained_runs(
    repo: &str,
    read: &HostRead<'_>,
) -> Result<(Vec<RetainedRun>, Vec<Diagnostic>), String> {
    let source = DiskEvidence::new(repo);
    let as_stored = |path: &str, bytes: Vec<u8>| {
        if read.inputs.without_git {
            bytes
        } else {
            as_committed(repo, path, bytes)
        }
    };
    let mut snapshots = Vec::new();
    for suite in list_recorded_suites(&source).map_err(|error| error.to_string())? {
        let directory = suite_dir(RUNS_DIR, &suite);
        for name in list_runs(&source, &suite).map_err(|error| error.to_string())? {
            let path = format!("{directory}/{name}");
            // A session is judged by its own rule and qualifies nothing.
            if read
                .sessions
                .sessions
                .iter()
                .any(|session| session.run == path)
            {
                continue;
            }
            let snapshot = RunSnapshot::read(&source, path, as_stored)?;
            // It would stand for the newest run of its suite (FR-030-AC-77).
            if !is_ahead_of_clock(&snapshot.run.value.timestamp) {
                snapshots.push(snapshot);
            }
        }
    }
    let diagnostics = damaged_policy_analyses(&source, &snapshots)?;
    for observation in &read.inputs.observations {
        if !snapshots
            .iter()
            .any(|snapshot| snapshot.run.path == observation.record)
        {
            return Err(format!(
                "run observation names no readable selected record: {}",
                observation.record
            ));
        }
    }
    let collections = collect_bundles(repo, &snapshots, read);
    let runs = snapshots
        .into_iter()
        .map(|snapshot| {
            let observed = read.observed(&snapshot.run.path);
            let collection = observed
                .and_then(|observation| observation.ci_observation.as_deref())
                .and_then(|bundle| collections.get(bundle))
                .cloned();
            let mut run = snapshot.into_run(
                repo,
                observed,
                read.inputs.signature_verifier.as_ref(),
                read.current_formal_rule_status,
                read.authorized,
            );
            match collection {
                Some(Ok(collected)) => {
                    run.observation.performed_revision = Some(collected.commit);
                    run.observation.execution =
                        Some(ExecutionAssociation::Ci(Box::new(collected.execution)));
                }
                Some(Err(refusal)) => run.observation.execution_refusal = Some(refusal),
                None => {}
            }
            run
        })
        .collect();
    Ok((runs, diagnostics))
}

/// One diagnostic for each damaged policy analysis whose run was read, with its
/// suite, timestamp and refusal.
///
/// # Errors
///
/// An analysis without its run could have failed, and nothing else says so.
#[implements("FR-276-AC-22", "FR-276-AC-24")]
fn damaged_policy_analyses(
    source: &DiskEvidence,
    snapshots: &[RunSnapshot],
) -> Result<Vec<Diagnostic>, String> {
    let entries = read_policy_analyses(source).map_err(|error| error.to_string())?;
    let mut damaged = Vec::new();
    for entry in entries {
        let Err(refusal) = entry.record else {
            continue;
        };
        let (suite, timestamp) = (entry.suite.to_string(), entry.timestamp);
        let run = record_path(RUNS_DIR, &entry.suite, &timestamp);
        if !snapshots.iter().any(|snapshot| snapshot.run.path == run) {
            return Err(format!(
                "{suite} at {timestamp}: the run {run} of a recorded analysis is missing: {refusal}"
            ));
        }
        damaged.push(Diagnostic {
            code: "damaged-policy-analysis".to_owned(),
            message: format!("{suite} at {timestamp}: {refusal}"),
            context: BTreeMap::from([
                ("refusal".to_owned(), refusal.to_string()),
                ("suite".to_owned(), suite),
                ("timestamp".to_owned(), timestamp),
            ]),
        });
    }
    Ok(damaged)
}

type Collection = Result<Collected, NotAdmitted>;

/// Admit each signed bundle once, for exactly the records and report
/// projections whose observation files name it: those are the subjects the job
/// attested.
fn collect_bundles(
    repo: &str,
    snapshots: &[RunSnapshot],
    read: &HostRead<'_>,
) -> std::collections::BTreeMap<String, Collection> {
    let mut bundles = std::collections::BTreeMap::<String, (Vec<Subject>, usize)>::new();
    for snapshot in snapshots {
        let Some(bundle) = read
            .observed(&snapshot.run.path)
            .and_then(|observation| observation.ci_observation.clone())
        else {
            continue;
        };
        let (subjects, reports) = bundles.entry(bundle).or_default();
        let mut subject = |path: &str, bytes: &[u8]| {
            subjects.push(Subject {
                name: path.to_owned(),
                sha256: quoin_store::attachment::sha256_hex(bytes),
            });
        };
        subject(&snapshot.run.path, &snapshot.run.bytes);
        if let Some(projection) = &snapshot.projection {
            subject(&projection.path, &projection.bytes);
            *reports += 1;
        }
    }
    let collector = read.inputs.collector(repo);
    bundles
        .into_iter()
        .map(|(bundle, (subjects, reports))| {
            let collection = match &collector {
                None => Err((
                    Cause::Unevaluated,
                    "no evidence collector is configured; supply --engineering-assurance and --github-repository"
                        .to_owned(),
                )),
                // One run-package invocation produces one report (FR-184).
                Some(_) if reports > 1 => Err((
                    Cause::RecordConflict,
                    "one observation names more than one analysis report".to_owned(),
                )),
                Some(collector) => collector.collect(&bundle, &subjects),
            };
            (bundle, collection)
        })
        .collect()
}

struct ParsedFile<T> {
    path: String,
    bytes: Vec<u8>,
    value: T,
}

struct RunSnapshot {
    run: ParsedFile<RunRecord>,
    projection: Option<ParsedFile<serde_json::Value>>,
}

impl RunSnapshot {
    /// `as_stored` maps the bytes read at a store path to the bytes the file
    /// is retained and parsed as, so a value always comes from its retained
    /// bytes.
    #[implements("FR-276-AC-23")]
    fn read(
        source: &DiskEvidence,
        path: String,
        as_stored: impl Fn(&str, Vec<u8>) -> Vec<u8>,
    ) -> Result<Self, String> {
        let Some(bytes) = source
            .read_bytes(&path)
            .map_err(|error| error.to_string())?
        else {
            return Err(format!("listed evidence record disappeared: {path}"));
        };
        let bytes = as_stored(&path, bytes);
        let record = serde_json::from_slice::<RunRecord>(&bytes)
            .map_err(|error| format!("{path} is unreadable: {error}"))?;
        validate_run_record(&record).map_err(|error| format!("{path} is invalid: {error}"))?;
        if record_path(RUNS_DIR, &record.suite, &record.timestamp) != path {
            return Err(format!(
                "{path} does not match its record suite and timestamp"
            ));
        }
        let projection_path = record_path(ANALYSIS_REPORTS_DIR, &record.suite, &record.timestamp);
        // The companion of a policy analysis is no projection of a differential
        // report. The analysis reader checks it and names what is wrong with it.
        let companion = if is_policy_analysis_tool(&record.tool) {
            None
        } else {
            source
                .read_bytes(&projection_path)
                .map_err(|error| error.to_string())?
        };
        let projection = if let Some(bytes) = companion {
            let bytes = as_stored(&projection_path, bytes);
            let value = serde_json::from_slice(&bytes)
                .map_err(|error| format!("{projection_path} is malformed: {error}"))?;
            Some(ParsedFile {
                path: projection_path,
                bytes,
                value,
            })
        } else {
            None
        };
        Ok(Self {
            run: ParsedFile {
                path,
                bytes,
                value: record,
            },
            projection,
        })
    }

    fn pair(&self) -> Option<EvidencePair<'_>> {
        self.projection.as_ref().map(|projection| EvidencePair {
            run_path: &self.run.path,
            run_bytes: &self.run.bytes,
            projection_path: &projection.path,
            projection_bytes: &projection.bytes,
        })
    }

    fn into_run(
        self,
        repo: &str,
        input: Option<&RunObservationFile>,
        signature_verifier: Option<&SignatureVerifier>,
        current_formal_rule_status: Option<&serde_json::Value>,
        authorized: &[String],
    ) -> RetainedRun {
        let observation = input.map_or_else(RunObservation::default, |input| {
            let execution_refusal =
                (input.protocol != crate::run_observation::PROTOCOL).then(|| {
                    (
                        Cause::Unevaluated,
                        format!(
                            "the run observation protocol {:?} is not read",
                            input.protocol
                        ),
                    )
                });
            let (actor, actor_rejection) = self.pair().map_or((None, None), |pair| {
                actor_observation(repo, input, pair, signature_verifier, authorized)
            });
            RunObservation {
                run_kind: input.run_kind.clone(),
                performed_revision: None,
                execution: None,
                execution_refusal,
                actor,
                actor_rejection,
                current_formal_rule_status: current_formal_rule_status.cloned(),
                selected_target: input.selected_target.clone(),
            }
        });
        RetainedRun {
            file: self.run.path,
            record: self.run.value,
            report: self.projection.map(|projection| projection.value),
            observation,
        }
    }
}

/// The bytes HEAD holds at the store path `path` when the file on disk differs
/// from them only by the checkout's line-ending conversion: those are the bytes
/// its introducing commit added and the observation attested. An uncommitted or
/// edited file keeps `bytes`, as read from disk.
#[implements("FR-153-AC-16")]
fn as_committed(repo: &str, path: &str, bytes: Vec<u8>) -> Vec<u8> {
    // The conversion only adds carriage returns.
    if !bytes.contains(&b'\r') {
        return bytes;
    }
    let file = format!("spec/evidence/{path}");
    git_show(repo, "HEAD", &format!("./{file}"))
        .filter(|committed| holds(Path::new(repo), &file, committed))
        .unwrap_or(bytes)
}

#[derive(Clone, Copy)]
struct EvidencePair<'a> {
    run_path: &'a str,
    run_bytes: &'a [u8],
    projection_path: &'a str,
    projection_bytes: &'a [u8],
}

/// The Test obligations stated by a run whose signed observation reports
/// documentation examples: the only Test obligations this path counts.
fn doctested_obligations(runs: &[RetainedRun]) -> std::collections::BTreeSet<&str> {
    runs.iter()
        .filter(|run| {
            matches!(
                &run.observation.execution,
                Some(ExecutionAssociation::Ci(ci)) if !ci.observation.doctests.is_empty()
            )
        })
        .flat_map(|run| &run.record.entries)
        .flat_map(|entry| entry.trace_ids.iter().flatten())
        .map(String::as_str)
        .collect()
}

fn fresh_formal_rule_status(
    repo: &str,
    module_paths: &[String],
    signature_verifier: Option<&SignatureVerifier>,
) -> Option<serde_json::Value> {
    let verifier = signature_verifier?;
    let mut argv = vec![
        "status".to_owned(),
        "--json".to_owned(),
        "--repo".to_owned(),
        repo.to_owned(),
        "--engineering-assurance".to_owned(),
        verifier.executable.display().to_string(),
        "--allowed-signers".to_owned(),
        verifier.allowed_signers.display().to_string(),
    ];
    if let Some(gitsign) = &verifier.gitsign {
        for (field, flag) in [
            ("certificate_identity", "--gitsign-certificate-identity"),
            (
                "certificate_oidc_issuer",
                "--gitsign-certificate-oidc-issuer",
            ),
            ("principal", "--gitsign-principal"),
        ] {
            argv.push(flag.to_owned());
            argv.push(gitsign.get(field)?.as_str()?.to_owned());
        }
    }
    let status_arguments = crate::formal_rules::status_command()
        .try_get_matches_from(argv)
        .ok()?;
    crate::formal_rules::status_report_with_modules(&status_arguments, module_paths).ok()
}

/// The checked-out commit, as `git` measures it.
pub(crate) fn measured_head(repo: &str) -> Option<String> {
    if !quoin_store::trusted_git::is_work_tree_root(Path::new(repo)) {
        return None;
    }
    let output = git(repo, &["rev-parse", "--verify", "HEAD"]).ok()?;
    let head = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && valid_object_id(&head)).then_some(head)
}

/// The trust decisions of the store that an admitted owner's signed commit
/// introduced. Any other file relies on nothing.
#[implements("FR-093-AC-10")]
fn admitted_trust_decisions(
    repo: &str,
    verifier: Option<&SignatureVerifier>,
) -> Result<Vec<TrustDecision>, String> {
    let directory = format!("spec/evidence/{TRUST_DIR}");
    let mut admitted = Vec::new();
    let verifier = verifier.filter(|_| crate::manual_acts::complete_history(repo));
    for (file, bytes) in crate::manual_acts::discover(repo, &directory, verifier)? {
        // One malformed decision does not hide the others (FR-093).
        let Ok(decision) = serde_json::from_slice::<TrustDecision>(&bytes) else {
            continue;
        };
        if validate_trust_decision(&decision).is_err() {
            continue;
        }
        let Some(verifier) = verifier else {
            continue;
        };
        let signer = introducing_commit(repo, &[(file, &bytes)])
            .map(|commit| admitted_signer(repo, &commit, verifier));
        if matches!(signer, Some(Signer::Admitted { .. })) {
            admitted.push(decision);
        }
    }
    Ok(admitted)
}

/// The source HEAD is measured in the checkout; a caller value that differs from
/// it is refused.
fn host_observations(
    repo: &str,
    observations: &[RunObservationFile],
    verifier: Option<&SignatureVerifier>,
) -> Result<HostObservations, String> {
    let selected_head = measured_head(repo);
    if let Some(head) = &selected_head
        && let Some(differing) = observations
            .iter()
            .filter_map(|observation| observation.selected_head.as_deref())
            .find(|value| !value.is_empty() && !value.eq_ignore_ascii_case(head))
    {
        return Err(format!(
            "run observation selected_head {differing:?} differs from the checked-out HEAD {head}"
        ));
    }
    let decisions = admitted_trust_decisions(repo, verifier)?;
    // Trust decisions are append-only, so a revalidation is a new decision: the
    // one with the latest `decided_at` governs the use. Two distinct decisions
    // sharing that instant are ambiguous, and an ambiguous reliance is no
    // reliance (FR-093-AC-9). An inspection decision may cover one attestation
    // protocol and not the other, so each protocol has its own governing one.
    let governing_protocol = |use_decision: &str, protocol: &str| {
        let mut matches = decisions
            .iter()
            .filter(|decision| decision.r#use.id == use_decision)
            .filter(|decision| {
                use_decision != INSPECTION_USE_DECISION || covers_protocol(decision, protocol)
            })
            .collect::<Vec<_>>();
        matches.sort_by(|a, b| a.decided_at.cmp(&b.decided_at));
        let latest = matches.pop()?;
        let tied = matches
            .last()
            .is_some_and(|previous| previous.decided_at == latest.decided_at);
        (!tied).then(|| latest.clone())
    };
    let governing = |use_decision: &str| governing_protocol(use_decision, INSPECTION_PROTOCOL);
    let workspace_members = selected_head
        .as_deref()
        .filter(|_| {
            observations
                .iter()
                .any(|observation| observation.ci_observation.is_some())
        })
        .and_then(|head| workspace_members_at(repo, head));
    let reliance = governing(POSITIVE_USE_DECISION);
    let act_reliance = USE_DECISIONS
        .iter()
        .filter(|use_decision| **use_decision != POSITIVE_USE_DECISION)
        .filter_map(|use_decision| governing(use_decision))
        .collect();
    Ok(HostObservations {
        reliance,
        act_reliance,
        signed_inspection_reliance: governing_protocol(
            INSPECTION_USE_DECISION,
            SIGNED_INSPECTION_PROTOCOL,
        ),
        selected_head,
        workspace_members,
        ..HostObservations::default()
    })
}
/// Write the Rust sources and manifests of the tree `commit` holds into
/// `target`, read as raw blobs with `git ls-tree` and `git cat-file`. Unlike
/// `git archive`, no `.gitattributes` export rule can leave a member out.
fn materialize_manifests(repo: &str, commit: &str, target: &Path) -> Option<()> {
    use std::io::{BufRead as _, Read as _, Write as _};
    let listing = git(
        repo,
        &[
            "ls-tree",
            "-r",
            "-z",
            "--full-tree",
            "--end-of-options",
            commit,
        ],
    )
    .ok()?;
    if !listing.status.success() {
        return None;
    }
    let mut wanted = Vec::new();
    for entry in listing
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let text = std::str::from_utf8(entry).ok()?;
        let (meta, path) = text.split_once('\t')?;
        let mut fields = meta.split(' ');
        let (mode, kind, object) = (fields.next()?, fields.next()?, fields.next()?);
        let extension = Path::new(path)
            .extension()
            .and_then(std::ffi::OsStr::to_str);
        let source = matches!(extension, Some("rs" | "toml")) || path.ends_with("Cargo.lock");
        if kind == "blob" && mode != "120000" && source && valid_object_id(object) {
            let relative = Path::new(path);
            if relative
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
            {
                wanted.push((object.to_owned(), relative.to_path_buf()));
            }
        }
    }
    let mut child = quoin_store::trusted_git::command(repo, &["cat-file", "--batch"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let objects = wanted.iter().fold(String::new(), |mut all, (object, _)| {
        all.push_str(object);
        all.push('\n');
        all
    });
    let writer = std::thread::spawn(move || input.write_all(objects.as_bytes()));
    let mut output = std::io::BufReader::new(child.stdout.take()?);
    for (_, relative) in &wanted {
        let mut header = String::new();
        output.read_line(&mut header).ok()?;
        let size = header.split(' ').nth(2)?.trim().parse::<usize>().ok()?;
        let mut bytes = vec![0; size + 1];
        output.read_exact(&mut bytes).ok()?;
        bytes.pop();
        let file = target.join(relative);
        std::fs::create_dir_all(file.parent()?).ok()?;
        std::fs::write(file, bytes).ok()?;
    }
    writer.join().ok()?.ok()?;
    child.wait().ok()?.success().then_some(())
}

/// The workspace members `cargo metadata` lists for the tree `commit` holds,
/// not for the checkout, which may differ from it.
#[implements("FR-116-AC-26")]
fn workspace_members_at(repo: &str, commit: &str) -> Option<std::collections::BTreeSet<String>> {
    let directory = tempfile::tempdir().ok()?;
    materialize_manifests(repo, commit, directory.path())?;
    let manifest = ["Cargo.toml", "rust/Cargo.toml"]
        .into_iter()
        .map(|path| directory.path().join(path))
        .find(|path| path.is_file())?;
    let output = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(&manifest)
        .output()
        .ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let members = metadata.get("workspace_members")?.as_array()?;
    let listed = metadata
        .get("packages")?
        .as_array()?
        .iter()
        .filter(|package| package.get("id").is_some_and(|id| members.contains(id)))
        .filter_map(|package| package.get("name")?.as_str().map(ToOwned::to_owned))
        .collect::<std::collections::BTreeSet<_>>();
    (!listed.is_empty()).then_some(listed)
}

fn actor_observation(
    repo: &str,
    input: &RunObservationFile,
    pair: EvidencePair<'_>,
    signature_verifier: Option<&SignatureVerifier>,
    authorized: &[String],
) -> (Option<ActorAdmission>, Option<String>) {
    let Some(authority) = input.actor_authority.as_ref() else {
        return (None, None);
    };
    let Some(signature) = input.signature_result.as_ref() else {
        return (None, None);
    };
    if signature
        .get("protocol")
        .and_then(serde_json::Value::as_str)
        != Some("engineering-assurance.signature-verify-result/v1")
        || signature.get("kind").and_then(serde_json::Value::as_str) != Some("commit")
    {
        return (None, None);
    }
    let Some(commit_id) = first_pair_introduction(repo, pair) else {
        return (None, None);
    };
    let Some(verified_commit_id) = signature
        .get("verified_commit_id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| valid_object_id(id))
    else {
        return (None, None);
    };
    if verified_commit_id != commit_id {
        return (None, None);
    }
    if authority.actor.is_empty() || authority.admission_ref.is_empty() {
        return (None, None);
    }
    let Some(signature_verifier) = signature_verifier else {
        return (None, None);
    };
    let Ok(actual_signature) = crate::formal_rules::verify_for_evidence(
        &signature_verifier.executable,
        &signature_verifier.allowed_signers,
        Path::new(repo),
        &commit_id,
        signature_verifier.gitsign.as_ref(),
    ) else {
        return (None, None);
    };
    if !same_signature_claim(signature, &actual_signature) {
        return (
            None,
            Some("the supplied signature result does not match host verification".to_owned()),
        );
    }
    let principal = match signature_signer(&actual_signature) {
        SignatureSigner::Admitted(principal) => principal,
        SignatureSigner::Rejected(reason) => return (None, Some(reason)),
        SignatureSigner::Unavailable => return (None, None),
    };
    if authority.actor != principal {
        return (
            None,
            Some("actor authority does not match the mapped signer principal".to_owned()),
        );
    }
    (
        Some(ActorAdmission {
            actor: principal,
            admission_ref: authority.admission_ref.clone(),
            authorized: authorized.to_vec(),
        }),
        None,
    )
}

/// The manual-record signer of one introducing commit, as the verifier
/// establishes it.
pub(crate) fn admitted_signer(repo: &str, commit: &str, verifier: &SignatureVerifier) -> Signer {
    let signature = match crate::formal_rules::verify_for_evidence(
        &verifier.executable,
        &verifier.allowed_signers,
        Path::new(repo),
        commit,
        verifier.gitsign.as_ref(),
    ) {
        Ok(signature) => signature,
        Err(reason) => return Signer::Unavailable(reason),
    };
    if signature
        .get("verified_commit_id")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|verified| verified != commit)
    {
        return Signer::Unavailable("the verifier checked another commit".to_owned());
    }
    match signature_signer(&signature) {
        SignatureSigner::Admitted(actor) => Signer::Admitted {
            actor,
            admission_ref: format!("signed-commit:{commit}"),
        },
        // An unsigned record asserts nothing: it is unevaluated rather than a
        // rejected actor.
        SignatureSigner::Rejected(reason)
            if signature.get("status").and_then(serde_json::Value::as_str) == Some("unsigned") =>
        {
            Signer::Unavailable(reason)
        }
        SignatureSigner::Rejected(reason) => Signer::Rejected(reason),
        SignatureSigner::Unavailable => {
            Signer::Unavailable("the commit signature could not be evaluated".to_owned())
        }
    }
}

fn same_signature_claim(supplied: &serde_json::Value, verified: &serde_json::Value) -> bool {
    ["protocol", "kind", "status", "verified_commit_id", "signer"]
        .into_iter()
        .all(|field| supplied.get(field) == verified.get(field))
}

enum SignatureSigner {
    Admitted(String),
    Rejected(String),
    Unavailable,
}

fn signature_signer(signature: &serde_json::Value) -> SignatureSigner {
    let Some(status) = signature.get("status").and_then(serde_json::Value::as_str) else {
        return SignatureSigner::Unavailable;
    };
    match status {
        "signed_valid" => {}
        "signed_untrusted" | "signed_bad" | "unsigned" => {
            return SignatureSigner::Rejected(format!(
                "the introducing commit signature status is {status}"
            ));
        }
        _ => return SignatureSigner::Unavailable,
    }
    let Some(signer) = signature
        .get("signer")
        .and_then(serde_json::Value::as_object)
    else {
        return SignatureSigner::Unavailable;
    };
    let Some(mapping) = signer.get("mapping").and_then(serde_json::Value::as_str) else {
        return SignatureSigner::Unavailable;
    };
    match mapping {
        "mapped" => {}
        "unmapped" => {
            return SignatureSigner::Rejected(
                "the introducing commit signature has no mapped signer principal".to_owned(),
            );
        }
        _ => return SignatureSigner::Unavailable,
    }
    let Some(principal_value) = signer.get("principal") else {
        return SignatureSigner::Rejected(
            "the introducing commit signature has no signer principal".to_owned(),
        );
    };
    let Some(principal) = principal_value.as_str() else {
        return if principal_value.is_null() {
            SignatureSigner::Rejected(
                "the introducing commit signature has no signer principal".to_owned(),
            )
        } else {
            SignatureSigner::Unavailable
        };
    };
    if principal.is_empty() {
        return SignatureSigner::Rejected(
            "the introducing commit signature has no signer principal".to_owned(),
        );
    }
    SignatureSigner::Admitted(principal.to_owned())
}

fn first_pair_introduction(repo: &str, pair: EvidencePair<'_>) -> Option<String> {
    introducing_commit(
        repo,
        &[
            (format!("spec/evidence/{}", pair.run_path), pair.run_bytes),
            (
                format!("spec/evidence/{}", pair.projection_path),
                pair.projection_bytes,
            ),
        ],
    )
}

/// The first first-parent commit that added all of `files` together, when it
/// added them with exactly these bytes.
pub(crate) fn introducing_commit(repo: &str, files: &[(String, &[u8])]) -> Option<String> {
    if files.is_empty() || !quoin_store::trusted_git::is_work_tree_root(Path::new(repo)) {
        return None;
    }
    let mut arguments = vec![
        "log",
        "--first-parent",
        "--reverse",
        "--format=commit %H",
        "--name-status",
        "--no-renames",
        "--diff-filter=A",
        "--",
    ];
    arguments.extend(files.iter().map(|(path, _)| path.as_str()));
    let output = git(repo, &arguments).ok()?;
    if !output.status.success() {
        return None;
    }
    let all_added = |additions: &std::collections::BTreeSet<String>| {
        files.iter().all(|(path, _)| additions.contains(path))
    };
    let mut commit = None::<String>;
    let mut additions = std::collections::BTreeSet::new();
    for line in String::from_utf8(output.stdout).ok()?.lines() {
        if let Some(id) = line.strip_prefix("commit ") {
            if all_added(&additions) {
                break;
            }
            commit = Some(id.to_owned());
            additions.clear();
        } else if let Some((status, path)) = line.split_once('\t')
            && status == "A"
        {
            additions.insert(path.to_owned());
        }
    }
    let id = commit?;
    (all_added(&additions)
        && files
            .iter()
            .all(|(path, bytes)| git_show(repo, &id, path).as_deref() == Some(*bytes)))
    .then_some(id)
}

fn git_show(repo: &str, commit: &str, path: &str) -> Option<Vec<u8>> {
    let output = git(
        repo,
        &["show", "--end-of-options", &format!("{commit}:{path}")],
    )
    .ok()?;
    output.status.success().then_some(output.stdout)
}

pub(crate) fn git(repo: &str, arguments: &[&str]) -> Result<Output, std::io::Error> {
    quoin_store::trusted_git::command(repo, arguments).output()
}

pub(crate) fn valid_object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(all(test, unix))]
mod signed_tests;

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{
        RunSnapshot, SignatureVerifier, first_pair_introduction, host_observations, request,
    };
    use crate::run_observation::RunObservationFile;
    use ix_trace_rs::trace;
    use quoin_evidence::qualify::{Cause, RetainedRun};
    use quoin_evidence::source::DiskEvidence;
    use quoin_quire_types::Obligation;
    use std::fs;
    use std::process::Command;

    const RUN: &str = "runs/unit/2026-11-13T00~3A00~3A00Z.json";
    const PROJECTION: &str = "analysis-reports/unit/2026-11-13T00~3A00~3A00Z.json";
    const RUN_BYTES: &[u8] = br#"{"schemaVersion":1,"suite":"unit","tool":"fixture","timestamp":"2026-11-13T00:00:00Z","entries":[{"symbol":"analysis-result","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
    const PROJECTION_BYTES: &[u8] = br#"{"protocol":"quoin.analysis-report-projection/v1"}"#;

    fn git(repo: &std::path::Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-C", repo.to_str().expect("UTF-8 temp path")])
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("git output is UTF-8")
            .trim()
            .to_owned()
    }

    #[cfg(unix)]
    fn executable(directory: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = directory.join(name);
        quoin_test_support::write_script(
            &path,
            format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'engineering-assurance 0.10.1'; exit 0; fi\n{body}\n").as_bytes(),
        )
        .expect("publish verifier atomically");
        path
    }

    struct FormalRuleStatusFixture {
        repo: tempfile::TempDir,
        verifier: SignatureVerifier,
        verifier_marker: std::path::PathBuf,
        obligation: Obligation,
    }

    #[cfg(unix)]
    fn formal_rule_status_fixture() -> FormalRuleStatusFixture {
        let repo = tempfile::tempdir().expect("temporary repository");
        fs::write(
            repo.path().join("manifest.yaml"),
            "name: status-refresh-fixture\nversion: 0.1.0\ndescription: Status refresh fixture\nartifact_types:\n  - name: FR\ntraceability:\n  trace_tags:\n    formalizes:\n      - name: formalizes\n        language: qsl\n        syntax: comment\n        pattern: '^// formalizes: (.+)$'\n",
        )
        .expect("module manifest");
        fs::write(
            repo.path().join("a.native"),
            "language qsl\nprofile core\n// formalizes: FR-001-AC-1\nrule P1 { check x }\n",
        )
        .expect("formalized rule");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "Quoin status test"]);
        git(
            repo.path(),
            &["config", "user.email", "quoin-status@example.invalid"],
        );
        git(repo.path(), &["add", "manifest.yaml", "a.native"]);
        git(repo.path(), &["commit", "-q", "-m", "draft formal rule"]);
        git(
            repo.path(),
            &[
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "Formal rule approval",
                "-m",
                "Formal-rule: qsl:a.native::P1",
            ],
        );
        let run_file = repo.path().join("spec/evidence").join(RUN);
        let projection_file = repo.path().join("spec/evidence").join(PROJECTION);
        fs::create_dir_all(run_file.parent().expect("run parent")).expect("run directory");
        fs::create_dir_all(projection_file.parent().expect("projection parent"))
            .expect("projection directory");
        fs::write(
            &run_file,
            br#"{"schemaVersion":1,"suite":"unit","tool":"fixture","timestamp":"2026-11-13T00:00:00Z","entries":[{"symbol":"analysis-result","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#,
        )
        .expect("run record");
        fs::write(&projection_file, PROJECTION_BYTES).expect("analysis projection");
        let allowed_signers = repo.path().join("allowed-signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        let verifier_marker = repo.path().join("verifier-called");
        let verifier = executable(
            repo.path(),
            "controlled-ea",
            &format!(
                "touch '{}'\ncat >/dev/null\nprintf '%s\\n' '{{\"protocol\":\"engineering-assurance.signature-verify-result/v1\",\"kind\":\"commit\",\"status\":\"unsigned\",\"verified_commit_id\":\"stale-id\",\"trailers\":{{\"Formal-rule\":[\"qsl:a.native::P1\"]}}}}'",
                verifier_marker.display()
            ),
        );
        let verifier = SignatureVerifier {
            executable: verifier,
            allowed_signers: allowed_signers.clone(),
            gitsign: None,
            staged: None,
        };
        let obligation = Obligation {
            id: "FR-001-AC-1".to_owned(),
            identity: None,
            document: None,
            statement: "A formal rule is current.".to_owned(),
            target_ids: None,
            method: Some("Analysis".to_owned()),
            criticality: None,
            parameters: None,
        };
        FormalRuleStatusFixture {
            repo,
            verifier,
            verifier_marker,
            obligation,
        }
    }

    #[cfg(unix)]
    fn formal_rule_inputs(run_kind: &str, verifier: &SignatureVerifier) -> super::HostInputs {
        super::HostInputs {
            observations: vec![
                serde_json::from_value(serde_json::json!({
                    "protocol": crate::run_observation::PROTOCOL,
                    "record": RUN,
                    "run_kind": run_kind,
                }))
                .expect("run observation"),
            ],
            signature_verifier: Some(SignatureVerifier {
                executable: verifier.executable.clone(),
                allowed_signers: verifier.allowed_signers.clone(),
                gitsign: None,
                staged: None,
            }),
            ..super::HostInputs::default()
        }
    }

    /// The qualification reads the stored bindings that count, and none for a test
    /// that the count left out.
    #[cfg(unix)]
    #[trace("FR-204-AC-10")]
    #[test]
    fn the_qualification_reads_the_counted_bindings() {
        let fixture = formal_rule_status_fixture();
        let binding = |symbols: serde_json::Value| serde_json::json!([{"obligation": "FR-001-AC-1", "suite": "unit", "symbols": symbols}]);
        let kept = binding(serde_json::json!(["analysis-result"]));
        let gone = serde_json::json!([{
            "obligation": "FR-001-AC-1", "suite": "unit", "symbol": "gone",
            "reason": "test-removed", "failed": false
        }]);
        for (counted, expected) in [(&kept, 1), (&serde_json::json!([]), 0)] {
            let (built, _) = request(
                fixture.repo.path().to_str().expect("repository path"),
                &[],
                &serde_json::json!({
                    "stored_bindings": counted, "unbacked_tests": gone,
                    "bindings": [],
                    "injections": null, "mock_inspection_suites": null,
                    "uninspected_tests": null
                }),
                std::slice::from_ref(&fixture.obligation),
                &formal_rule_inputs("analysis", &fixture.verifier),
            )
            .expect("the request is built");
            assert_eq!(built.bindings.len(), expected);
            assert!(
                built
                    .bindings
                    .iter()
                    .all(|binding| binding.symbols.len() == 1)
            );
            assert_eq!(built.unbacked_tests.len(), 1);
        }
    }

    #[cfg(unix)]
    #[trace("FR-184-AC-25")]
    #[test]
    fn the_host_refreshes_formal_rule_status_and_fails_closed_when_verification_is_unavailable() {
        let fixture = formal_rule_status_fixture();
        let repo_path = fixture.repo.path().to_str().expect("repository path");
        let verifier_marker = fixture.verifier_marker.clone();
        let audit_inputs = serde_json::json!({
            "bindings": [], "stored_bindings": [], "unbacked_tests": [], "injections": null, "mock_inspection_suites": null,
            "uninspected_tests": null
        });
        let (formal_request, _) = request(
            repo_path,
            &[],
            &audit_inputs,
            std::slice::from_ref(&fixture.obligation),
            &formal_rule_inputs("formal_rule", &fixture.verifier),
        )
        .expect("production request succeeds with a controlled verifier");
        assert!(
            verifier_marker.is_file(),
            "formal_rule request invokes the verifier"
        );
        let refreshed = &formal_request
            .runs
            .first()
            .expect("formal run")
            .observation
            .current_formal_rule_status
            .as_ref()
            .expect("request attached freshly derived status");
        assert_eq!(
            refreshed
                .get("protocol")
                .and_then(serde_json::Value::as_str),
            Some("quoin.formal-rule-status/v1")
        );
        let rule = refreshed
            .get("rules")
            .and_then(serde_json::Value::as_array)
            .and_then(|rules| rules.first())
            .expect("one refreshed rule");
        assert_eq!(
            rule.get("state").and_then(serde_json::Value::as_str),
            Some("draft")
        );
        assert_eq!(
            rule.get("reason").and_then(serde_json::Value::as_str),
            Some("approval_unverifiable")
        );

        fs::remove_file(&verifier_marker).expect("reset verifier marker");
        let (analysis_request, _) = request(
            repo_path,
            &[],
            &audit_inputs,
            std::slice::from_ref(&fixture.obligation),
            &formal_rule_inputs("analysis", &fixture.verifier),
        )
        .expect("ordinary analysis request");
        assert!(
            !verifier_marker.exists(),
            "ordinary analysis does not require status refresh"
        );
        assert!(
            analysis_request
                .runs
                .first()
                .expect("analysis run")
                .observation
                .current_formal_rule_status
                .is_none()
        );

        let unavailable = SignatureVerifier {
            executable: executable(fixture.repo.path(), "unavailable-ea", "exit 9"),
            allowed_signers: fixture.verifier.allowed_signers.clone(),
            gitsign: None,
            staged: None,
        };
        let (unavailable_request, _) = request(
            repo_path,
            &[],
            &audit_inputs,
            std::slice::from_ref(&fixture.obligation),
            &formal_rule_inputs("formal_rule", &unavailable),
        )
        .expect("unavailable current verifier leaves request unevaluated");
        assert!(
            unavailable_request
                .runs
                .first()
                .expect("unavailable run")
                .observation
                .current_formal_rule_status
                .is_none()
        );
    }

    fn pair_repo() -> (tempfile::TempDir, String) {
        let repo = tempfile::tempdir().expect("temporary git repository");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "VER-97 test"]);
        git(
            repo.path(),
            &["config", "user.email", "ver97@example.invalid"],
        );
        let run = repo.path().join("spec/evidence").join(RUN);
        let projection = repo.path().join("spec/evidence").join(PROJECTION);
        fs::create_dir_all(run.parent().expect("run parent")).expect("run directory");
        fs::create_dir_all(projection.parent().expect("projection parent"))
            .expect("projection directory");
        fs::write(&run, RUN_BYTES).expect("run bytes");
        fs::write(&projection, PROJECTION_BYTES).expect("projection bytes");
        git(repo.path(), &["add", "spec/evidence"]);
        git(repo.path(), &["commit", "-q", "-m", "add paired evidence"]);
        let commit = git(repo.path(), &["rev-parse", "HEAD"]);
        (repo, commit)
    }

    fn snapshot(repo: &std::path::Path) -> RunSnapshot {
        RunSnapshot::read(&DiskEvidence::new(repo), RUN.to_owned(), |_, bytes| bytes)
            .expect("retained run is readable")
    }

    /// A store with one suite of policy analyses beside the `unit` run.
    struct Store {
        repo: tempfile::TempDir,
    }

    impl Store {
        fn write(&self, path: &str, text: &str) {
            let path = self.repo.path().join("spec/evidence").join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            fs::write(path, text).expect("record");
        }

        fn run(&self, day: u8, tool: &str) {
            self.write(
                &file("runs", day),
                &format!(
                    r#"{{"schemaVersion":1,"suite":"SUITE-AUTHZ","tool":"{tool}","timestamp":"2026-12-{day}T00:00:00Z","entries":[]}}"#
                ),
            );
        }

        /// The retained records of the suite, and the message of each diagnostic.
        fn retained(&self) -> Result<(Vec<String>, Vec<String>), String> {
            let inputs = super::HostInputs::default();
            let read = super::HostRead {
                inputs: &inputs,
                authorized: &[],
                current_formal_rule_status: None,
                sessions: &super::StoredSessions::default(),
            };
            let root = self.repo.path().to_str().expect("UTF-8 temp path");
            super::retained_runs(root, &read).map(|(runs, diagnostics)| {
                let files: Vec<String> = runs.into_iter().map(|run| run.file).collect();
                assert!(files.iter().any(|path| path == RUN), "another suite counts");
                (
                    files.into_iter().filter(|path| path != RUN).collect(),
                    diagnostics
                        .into_iter()
                        .map(|diagnostic| diagnostic.message)
                        .collect(),
                )
            })
        }
    }

    fn file(family: &str, day: u8) -> String {
        format!("{family}/SUITE-AUTHZ/2026-12-{day}T00~3A00~3A00Z.json")
    }

    fn analyses_on(days: &[u8]) -> Store {
        let (repo, _) = pair_repo();
        let store = Store { repo };
        for day in days {
            store.run(*day, "cedar 4.14.1");
        }
        store
    }

    const CEDAR_RESULT: &str = r#"{"schema":"authorization-policy-analysis-result/v1"}"#;

    /// A run that can be read always counts: without it, an earlier pass would
    /// be the latest word of the suite.
    #[trace("FR-276-AC-22", "FR-276-AC-24")]
    #[test]
    fn a_readable_run_counts_whatever_its_companion_is() {
        let store = analyses_on(&[21, 22]);
        let both = [file("runs", 21), file("runs", 22)];
        for companion in ["<<<<<<< HEAD", "{}", CEDAR_RESULT] {
            store.write(&file("analysis-reports", 22), companion);
            let (files, messages) = store.retained().expect("the runs read");
            assert_eq!(files, both, "{companion}");
            assert_eq!(messages.len(), 2, "{messages:?}");
            assert!(
                messages
                    .iter()
                    .all(|message| message.starts_with("SUITE-AUTHZ at 2026-12-2")),
                "{messages:?}"
            );
        }

        // Its own tool says that this is no policy analysis.
        store.run(21, "filament-analyze 0.3.0");
        store.run(22, "filament-analyze 0.3.0");
        let (files, messages) = store.retained().expect("the runs read");
        assert_eq!(files, both);
        assert_eq!(messages.len(), 1, "{messages:?}");

        // Its damaged companion still stops the reading.
        store.write(&file("analysis-reports", 22), "<<<<<<< HEAD");
        let error = store.retained().expect_err("a damaged projection");
        assert!(error.contains(&file("analysis-reports", 22)), "{error}");
    }

    /// A lost run could have failed, so nothing is answered without it.
    #[trace("FR-276-AC-22")]
    #[test]
    fn a_missing_or_unreadable_run_stops_the_reading() {
        let store = analyses_on(&[21, 23]);
        let companion = file("analysis-reports", 22);
        for text in [CEDAR_RESULT, "<<<<<<< HEAD"] {
            store.write(&companion, text);
            let error = store.retained().expect_err("the run is missing");
            assert!(
                error.starts_with("SUITE-AUTHZ at 2026-12-22T00:00:00Z: "),
                "{error}"
            );
            assert!(error.contains(&file("runs", 22)), "{error}");
        }

        // The companion of another kind says nothing about a run.
        store.write(&companion, "{}");
        let (files, _) = store.retained().expect("the runs read");
        assert_eq!(files, [file("runs", 21), file("runs", 23)]);

        store.write(&file("runs", 22), "<<<<<<< HEAD");
        for text in [CEDAR_RESULT, "<<<<<<< HEAD", "{}"] {
            store.write(&companion, text);
            let error = store.retained().expect_err("the run is unreadable");
            assert!(error.contains(&file("runs", 22)), "{error}");
        }
    }

    /// A committed pair in a checkout that converted its line endings.
    struct ConvertedPair {
        repo: tempfile::TempDir,
        commit: String,
        run_bytes: Vec<u8>,
        projection_bytes: Vec<u8>,
        /// The run record as the checkout wrote it.
        converted: String,
    }

    fn converted_pair() -> ConvertedPair {
        let pretty = |bytes: &[u8]| {
            let value: serde_json::Value = serde_json::from_slice(bytes).expect("fixture JSON");
            let mut text = serde_json::to_vec_pretty(&value).expect("JSON encoding");
            text.push(b'\n');
            text
        };
        let (run_bytes, projection_bytes) = (pretty(RUN_BYTES), pretty(PROJECTION_BYTES));
        let (repo, _) = pair_repo();
        let root = repo.path();
        let run = root.join("spec/evidence").join(RUN);
        fs::write(&run, &run_bytes).expect("run record");
        fs::write(
            root.join("spec/evidence").join(PROJECTION),
            &projection_bytes,
        )
        .expect("projection");
        git(root, &["add", "spec/evidence"]);
        git(root, &["commit", "-q", "--amend", "--no-edit"]);
        let commit = git(root, &["rev-parse", "HEAD"]);
        git(root, &["config", "core.autocrlf", "true"]);
        fs::remove_dir_all(root.join("spec")).expect("remove the checkout");
        git(root, &["checkout", "--", "spec"]);
        let converted = fs::read_to_string(&run).expect("converted run record");
        assert!(converted.contains("\r\n"), "the checkout converted nothing");
        ConvertedPair {
            repo,
            commit,
            run_bytes,
            projection_bytes,
            converted,
        }
    }

    /// A checkout that converts line endings still names the commit that added
    /// the pair and hands the collector the digests of the committed bytes; an
    /// edit in that checkout does neither.
    #[cfg(unix)]
    #[trace("FR-153-AC-16")]
    #[test]
    fn a_checkout_with_converted_line_endings_reads_the_committed_pair() {
        let ConvertedPair {
            repo,
            commit,
            run_bytes,
            projection_bytes,
            converted,
        } = converted_pair();
        let root = repo.path();
        let run = root.join("spec/evidence").join(RUN);

        let tools = tempfile::tempdir().expect("tools");
        let subjects = tools.path().join("subjects.json");
        let allowed_signers = tools.path().join("allowed_signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        // Signs every commit as the actor, and keeps the subjects it is asked
        // to verify a bundle for.
        let body = format!(
            r#"input=$(cat)
if [ "$1" = execution-observation-verify ]; then
cp "$(printf '%s' "$input" | sed -n 's/.*"subject_path":"\([^"]*\)".*/\1/p')" '{}'
exit 1
fi
rev=$(printf '%s' "$input" | sed -n 's/.*"revision":"\([0-9a-f]*\)".*/\1/p')
printf '{{"protocol":"engineering-assurance.signature-verify-result/v1","status":"signed_valid","kind":"commit","verified_commit_id":"%s","signer":{{"mapping":"mapped","principal":"alice@example.invalid"}}}}\n' "$rev""#,
            subjects.display()
        );
        let mut observed = observation(&signature(&commit));
        observed.ci_observation = Some("bundle.json".to_owned());
        let inputs = super::HostInputs {
            observations: vec![observed],
            signature_verifier: Some(SignatureVerifier {
                executable: executable(tools.path(), "engineering-assurance", &body),
                allowed_signers,
                gitsign: None,
                staged: None,
            }),
            github_repository: Some("agent-ix/quoin".to_owned()),
            ..super::HostInputs::default()
        };
        let audit_inputs = serde_json::json!({
            "bindings": [], "stored_bindings": [], "unbacked_tests": [], "injections": null, "mock_inspection_suites": null,
            "uninspected_tests": null
        });
        let read = || {
            let (mut built, _) = request(
                root.to_str().expect("repo path"),
                &[],
                &audit_inputs,
                &[],
                &inputs,
            )
            .expect("host request");
            let digests: serde_json::Value =
                serde_json::from_slice(&fs::read(&subjects).expect("subjects"))
                    .expect("subject list");
            (built.runs.remove(0).observation, digests)
        };
        let subject = |path: &str, bytes: &[u8]| {
            serde_json::json!({
                "name": path,
                "digest": {"sha256": quoin_store::attachment::sha256_hex(bytes)},
            })
        };

        let (observation, digests) = read();
        assert_eq!(
            observation.actor.expect("the signed pair admits").actor,
            "alice@example.invalid"
        );
        assert_eq!(
            digests,
            serde_json::json!([
                subject(RUN, &run_bytes),
                subject(PROJECTION, &projection_bytes)
            ])
        );

        let edited = converted.replace("\"fixture\"", "\"edited\"");
        assert_ne!(edited, converted);
        fs::write(&run, &edited).expect("edit");
        let (observation, digests) = read();
        assert!(observation.actor.is_none(), "an edited record has no actor");
        assert_eq!(
            digests.get(0),
            Some(&subject(RUN, edited.as_bytes())),
            "an edited record is attested as it is on disk"
        );
    }

    /// A write between the first read and the comparison with HEAD: the read
    /// sees an edit, the file is then the committed one again, and the record
    /// retained with the committed bytes is the committed record.
    #[trace("FR-153-AC-16")]
    #[test]
    fn a_record_is_parsed_from_the_bytes_it_is_retained_as() {
        let ConvertedPair {
            repo,
            run_bytes,
            converted,
            ..
        } = converted_pair();
        let root = repo.path();
        let run = root.join("spec/evidence").join(RUN);
        let edited = converted.replace("\"fixture\"", "\"edited\"");
        assert_ne!(edited, converted);
        fs::write(&run, &edited).expect("edit");

        let snapshot =
            RunSnapshot::read(&DiskEvidence::new(root), RUN.to_owned(), |path, bytes| {
                if path == RUN {
                    fs::write(&run, &converted).expect("concurrent restore");
                }
                super::as_committed(root.to_str().expect("repo path"), path, bytes)
            })
            .expect("retained run is readable");
        assert_eq!(snapshot.run.bytes, run_bytes);
        assert_eq!(
            serde_json::to_value(&snapshot.run.value).expect("parsed record"),
            serde_json::to_value(
                serde_json::from_slice::<quoin_evidence::types::RunRecord>(&run_bytes)
                    .expect("committed record")
            )
            .expect("committed record"),
            "the value is parsed from the retained bytes, not the first read"
        );
    }

    #[trace("FR-030-AC-29")]
    #[test]
    fn tc_plat_1794_run_snapshot_refuses_invalid_utf8_instead_of_dropping_record() {
        let repo = tempfile::tempdir().expect("temporary repository");
        let path = repo.path().join("spec/evidence").join(RUN);
        fs::create_dir_all(path.parent().expect("run parent")).expect("run directory");
        fs::write(&path, [b'{', 0xff, b'}']).expect("invalid UTF-8 record bytes");

        let source = DiskEvidence::new(repo.path());
        let result = RunSnapshot::read(&source, RUN.to_owned(), |_, bytes| bytes);
        let error = result
            .err()
            .expect("invalid UTF-8 evidence must not be dropped");
        assert!(error.contains("unreadable"), "{error}");
    }

    #[trace("FR-030-AC-13", "FR-030-AC-29")]
    #[test]
    fn tc_plat_1794_run_snapshot_reports_a_listed_record_that_disappeared() {
        let repo = tempfile::tempdir().expect("temporary repository");
        let path = repo.path().join("spec/evidence").join(RUN);
        fs::create_dir_all(path.parent().expect("run parent")).expect("run directory");
        fs::write(&path, RUN_BYTES).expect("valid run bytes");
        let source = DiskEvidence::new(repo.path());
        fs::remove_file(path).expect("record disappeared after listing");

        let result = RunSnapshot::read(&source, RUN.to_owned(), |_, bytes| bytes);
        let error = result
            .err()
            .expect("missing retained evidence must not be dropped");
        assert!(error.contains("disappeared"), "{error}");
    }

    fn observed_run(
        repo: &std::path::Path,
        input: &RunObservationFile,
        verifier: Option<&SignatureVerifier>,
    ) -> RetainedRun {
        snapshot(repo).into_run(
            repo.to_str().expect("repo path"),
            Some(input),
            verifier,
            None,
            &["FR-001-AC-1".to_owned()],
        )
    }

    fn observe_actor(
        repo: &std::path::Path,
        input: &RunObservationFile,
        verifier: Option<&SignatureVerifier>,
    ) -> (Option<super::ActorAdmission>, Option<String>) {
        let observation = observed_run(repo, input, verifier).observation;
        (observation.actor, observation.actor_rejection)
    }

    fn explicit_supported_ea() -> std::path::PathBuf {
        let executable = std::env::var_os("QUOIN_TEST_ENGINEERING_ASSURANCE")
            .map(std::path::PathBuf::from)
            .expect("set QUOIN_TEST_ENGINEERING_ASSURANCE to run ignored real-verifier tests");
        assert!(
            executable.is_absolute() && executable.is_file(),
            "QUOIN_TEST_ENGINEERING_ASSURANCE must name an existing absolute executable"
        );
        let capability = Command::new(&executable)
            .args(["signature-verify", "--help"])
            .output()
            .expect("the supplied Engineering Assurance executable runs");
        assert!(
            capability.status.success(),
            "the supplied EA executable does not support signature-verify: {}",
            String::from_utf8_lossy(&capability.stderr)
        );
        executable
    }

    fn signed_pair_repo() -> (
        tempfile::TempDir,
        String,
        tempfile::TempDir,
        SignatureVerifier,
    ) {
        let key_dir = tempfile::tempdir().expect("temporary SSH keys");
        let private_key = key_dir.path().join("signing_key");
        let generated = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&private_key)
            .output()
            .expect("ssh-keygen runs");
        assert!(generated.status.success());
        let public = Command::new("ssh-keygen")
            .args(["-y", "-f"])
            .arg(&private_key)
            .output()
            .expect("public key derives");
        assert!(public.status.success());
        let public = String::from_utf8(public.stdout).expect("UTF-8 public key");
        let allowed_signers = key_dir.path().join("allowed_signers");
        fs::write(
            &allowed_signers,
            format!("alice@example.invalid namespaces=\"git\" {public}"),
        )
        .expect("allowed signers file");

        let repo = tempfile::tempdir().expect("temporary git repository");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "VER-97 test"]);
        git(
            repo.path(),
            &["config", "user.email", "ver97@example.invalid"],
        );
        git(repo.path(), &["config", "gpg.format", "ssh"]);
        git(
            repo.path(),
            &[
                "config",
                "user.signingkey",
                private_key.to_str().expect("key path"),
            ],
        );
        git(repo.path(), &["config", "commit.gpgsign", "true"]);
        let run = repo.path().join("spec/evidence").join(RUN);
        let projection = repo.path().join("spec/evidence").join(PROJECTION);
        fs::create_dir_all(run.parent().expect("run parent")).expect("run directory");
        fs::create_dir_all(projection.parent().expect("projection parent"))
            .expect("projection directory");
        fs::write(&run, RUN_BYTES).expect("run bytes");
        fs::write(&projection, PROJECTION_BYTES).expect("projection bytes");
        git(repo.path(), &["add", "spec/evidence"]);
        git(repo.path(), &["commit", "-q", "-m", "add paired evidence"]);
        let commit = git(repo.path(), &["rev-parse", "HEAD"]);
        let executable = explicit_supported_ea();
        let verifier = SignatureVerifier {
            executable,
            allowed_signers,
            gitsign: None,
            staged: None,
        };
        (repo, commit, key_dir, verifier)
    }

    fn observation(signature_result: &serde_json::Value) -> RunObservationFile {
        serde_json::from_value(serde_json::json!({
            "protocol": crate::run_observation::PROTOCOL,
            "record": RUN,
            "signature_result": signature_result,
            "actor_authority": {
                "actor": "alice@example.invalid",
                "admission_ref": "policy-7",
            }
        }))
        .expect("typed observation")
    }

    fn signature(commit_id: &str) -> serde_json::Value {
        serde_json::json!({
            "protocol": "engineering-assurance.signature-verify-result/v1",
            "status": "signed_valid",
            "kind": "commit",
            "verified_commit_id": commit_id,
            "signer": {"mapping": "mapped", "principal": "alice@example.invalid"},
        })
    }

    /// The admission rule over a stand-in verifier that finds every commit
    /// signed by the actor: only the pair's introducing commit counts.
    #[cfg(unix)]
    #[trace("FR-153-AC-16")]
    #[test]
    fn only_the_pair_introduction_commit_admits_the_mapped_actor() {
        let (repo, commit) = pair_repo();
        let tools = tempfile::tempdir().expect("tools");
        let allowed_signers = tools.path().join("allowed_signers");
        fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
        let verifier = SignatureVerifier {
            executable: executable(
                tools.path(),
                "engineering-assurance",
                r#"rev=$(sed -n 's/.*"revision":"\([0-9a-f]*\)".*/\1/p')
printf '{"protocol":"engineering-assurance.signature-verify-result/v1","status":"signed_valid","kind":"commit","verified_commit_id":"%s","signer":{"mapping":"mapped","principal":"alice@example.invalid"}}\n' "$rev""#,
            ),
            allowed_signers,
            gitsign: None,
            staged: None,
        };
        let observe = |signature: &serde_json::Value| {
            observe_actor(repo.path(), &observation(signature), Some(&verifier))
        };

        let (actor, rejection) = observe(&signature(&commit));
        assert_eq!(
            actor.expect("introducing commit is admitted").actor,
            "alice@example.invalid"
        );
        assert_eq!(rejection, None);

        let mut claimed = signature(&commit);
        claimed
            .as_object_mut()
            .expect("signature object")
            .insert("status".to_owned(), "signed_untrusted".into());
        let (actor, rejection) = observe(&claimed);
        assert!(actor.is_none());
        assert!(rejection.is_some());

        git(
            repo.path(),
            &["commit", "--allow-empty", "-q", "-m", "later"],
        );
        let later = git(repo.path(), &["rev-parse", "HEAD"]);
        assert!(observe(&signature(&later)).0.is_none());
    }

    /// FR-153-AC-16: actor evidence is admitted only for the commit adding the
    /// exact run/projection pair and matching both currently read byte strings.
    #[trace("FR-153-AC-16")]
    #[ignore = "real verifier integration; set QUOIN_TEST_ENGINEERING_ASSURANCE and pass --ignored"]
    #[test]
    fn exact_pair_introduction_commit_admits_mapped_actor() {
        let (repo, commit, _keys, verifier) = signed_pair_repo();
        let actual_signature = crate::formal_rules::verify_for_evidence(
            &verifier.executable,
            &verifier.allowed_signers,
            repo.path(),
            &commit,
            None,
        )
        .expect("the actual commit signature verifies");
        assert_eq!(
            first_pair_introduction(
                repo.path().to_str().expect("repo path"),
                snapshot(repo.path()).pair().expect("projection present"),
            ),
            Some(commit.clone())
        );
        let (actor, rejection) = observe_actor(
            repo.path(),
            &observation(&actual_signature),
            Some(&verifier),
        );
        assert_eq!(
            actor.expect("verified signature is admitted").actor,
            "alice@example.invalid"
        );
        assert_eq!(rejection, None);

        let untrusted = serde_json::json!({
            "protocol": "engineering-assurance.signature-verify-result/v1",
            "status": "signed_untrusted",
            "kind": "commit",
            "verified_commit_id": commit,
            "signer": {"mapping": "unmapped"},
        });
        let (actor, rejection) =
            observe_actor(repo.path(), &observation(&untrusted), Some(&verifier));
        assert!(actor.is_none());
        assert!(rejection.is_some());

        git(
            repo.path(),
            &["commit", "--allow-empty", "-S", "-q", "-m", "later commit"],
        );
        let later = git(repo.path(), &["rev-parse", "HEAD"]);
        assert_ne!(later, commit);
        let later_signature = crate::formal_rules::verify_for_evidence(
            &verifier.executable,
            &verifier.allowed_signers,
            repo.path(),
            &later,
            None,
        )
        .expect("later signature verifies");
        let (actor, _) =
            observe_actor(repo.path(), &observation(&later_signature), Some(&verifier));
        assert!(
            actor.is_none(),
            "later tree-equivalent signature is not pair-bound"
        );
    }

    #[trace("FR-153-AC-16")]
    #[ignore = "real verifier integration; set QUOIN_TEST_ENGINEERING_ASSURANCE and pass --ignored"]
    #[test]
    fn actor_admission_uses_the_parsed_pair_and_mapped_actor() {
        use quoin_evidence::qualify::{
            self, Cause, HostObservations, Premise, Qualification, Request,
        };

        let (repo, commit, _keys, verifier) = signed_pair_repo();
        let signature = crate::formal_rules::verify_for_evidence(
            &verifier.executable,
            &verifier.allowed_signers,
            repo.path(),
            &commit,
            None,
        )
        .expect("the actual signature verifies");
        let observed = observation(&signature);
        let control = observed_run(repo.path(), &observed, Some(&verifier));
        let admitted = control
            .observation
            .actor
            .expect("healthy signed pair is admitted");
        assert_eq!(admitted.actor, "alice@example.invalid");
        assert_eq!(control.observation.actor_rejection, None);

        let mut other_actor = observed.clone();
        other_actor
            .actor_authority
            .as_mut()
            .expect("actor authority")
            .actor = "another@example.invalid".to_owned();
        let (actor, rejection) = observe_actor(repo.path(), &other_actor, Some(&verifier));
        assert!(actor.is_none());
        assert_eq!(
            rejection.as_deref(),
            Some("actor authority does not match the mapped signer principal"),
        );

        let captured = snapshot(repo.path());
        fs::write(
            repo.path().join("spec/evidence").join(PROJECTION),
            [PROJECTION_BYTES, b"\n"].concat(),
        )
        .expect("store a byte-distinct projection with the same parsed value");
        let replay = captured.into_run(
            repo.path().to_str().expect("repo path"),
            Some(&observed),
            Some(&verifier),
            None,
            &["FR-001-AC-1".to_owned()],
        );
        assert_eq!(replay.report, control.report);
        assert_eq!(replay.observation.actor, Some(admitted));
        assert_eq!(replay.observation.actor_rejection, None);

        let current = observed_run(repo.path(), &observed, Some(&verifier));
        assert_eq!(current.report, control.report);
        assert!(current.observation.actor.is_none());
        assert_eq!(current.observation.actor_rejection, None);
        let answer = qualify::qualify(&Request {
            obligation: "FR-001-AC-1",
            declared_method: Some("Analysis"),
            runs: &[current],
            target: None,
            audit: None,
            host: &HostObservations::default(),
        });
        assert!(
            matches!(&answer, Qualification::NotQualified(refusals) if refusals.iter().any(|refusal| {
                refusal.cause == Cause::Unevaluated
                    && refusal.premise == Some(Premise::ActorAuthority)
                    && refusal.detail == "actor authority premise: no signer admitted for the record"
            })),
            "{answer:?}"
        );
    }

    /// FR-116-AC-18: copied success fields cannot substitute for host verification.
    #[trace("FR-116-AC-18")]
    #[test]
    fn self_asserted_signed_valid_result_remains_unevaluated() {
        let (repo, commit) = pair_repo();
        let (actor, rejection) =
            observe_actor(repo.path(), &observation(&signature(&commit)), None);
        assert!(actor.is_none());
        assert!(rejection.is_none());
    }

    /// FR-116-AC-18: an unsigned introducing commit is rejected even when the
    /// host receives a result produced by the real verifier.
    #[trace("FR-116-AC-18")]
    #[ignore = "real verifier integration; set QUOIN_TEST_ENGINEERING_ASSURANCE and pass --ignored"]
    #[test]
    fn actual_verifier_refuses_an_unsigned_pair_introduction() {
        let (repo, commit) = pair_repo();
        let (_signed_repo, _signed_commit, _keys, verifier) = signed_pair_repo();
        let actual_signature = crate::formal_rules::verify_for_evidence(
            &verifier.executable,
            &verifier.allowed_signers,
            repo.path(),
            &commit,
            None,
        )
        .expect("the verifier returns an explicit unsigned result");
        assert_eq!(
            actual_signature
                .get("status")
                .and_then(serde_json::Value::as_str),
            Some("unsigned"),
        );

        let (actor, rejection) = observe_actor(
            repo.path(),
            &observation(&actual_signature),
            Some(&verifier),
        );
        assert!(actor.is_none());
        assert!(rejection.unwrap().contains("status is unsigned"));
    }

    /// FR-153-AC-18: every missing or wrong revision binding and every tag
    /// result leaves actor authority unavailable.
    #[trace("FR-153-AC-18")]
    #[ignore = "real verifier integration; set QUOIN_TEST_ENGINEERING_ASSURANCE and pass --ignored"]
    #[test]
    fn absent_null_malformed_mismatched_tag_and_unresolved_ids_fail_closed() {
        let (repo, _, _keys, verifier) = signed_pair_repo();
        let cases = vec![
            serde_json::json!({"protocol":"engineering-assurance.signature-verify-result/v1", "kind":"commit", "status":"signed_valid"}),
            serde_json::json!({"protocol":"engineering-assurance.signature-verify-result/v1", "kind":"commit", "status":"signed_valid", "verified_commit_id":null}),
            serde_json::json!({"protocol":"engineering-assurance.signature-verify-result/v1", "kind":"commit", "status":"signed_valid", "verified_commit_id":"not-an-object-id"}),
            signature("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            serde_json::json!({"protocol":"engineering-assurance.signature-verify-result/v1", "kind":"tag", "status":"signed_valid", "verified_commit_id":null}),
            serde_json::json!({"protocol":"engineering-assurance.signature-verify-result/v1", "kind":"commit", "status":"unverifiable", "reason":"revision_unresolved", "verified_commit_id":null}),
        ];
        for signature_result in cases {
            let (actor, rejection) = observe_actor(
                repo.path(),
                &observation(&signature_result),
                Some(&verifier),
            );
            assert!(actor.is_none(), "invalid identity must not admit an actor");
            assert!(
                rejection.is_none(),
                "invalid identity binding remains unevaluated"
            );
        }
    }

    /// FR-153-AC-18: a signature cannot bind actor authority when there is no
    /// history-derived commit introducing both selected files.
    #[trace("FR-153-AC-18")]
    #[test]
    fn unresolved_pair_introduction_leaves_actor_unavailable() {
        let repo = tempfile::tempdir().expect("temporary git repository");
        git(repo.path(), &["init", "-q"]);
        let run = repo.path().join("spec/evidence").join(RUN);
        let projection = repo.path().join("spec/evidence").join(PROJECTION);
        fs::create_dir_all(run.parent().expect("run parent")).expect("run directory");
        fs::create_dir_all(projection.parent().expect("projection parent"))
            .expect("projection directory");
        fs::write(run, RUN_BYTES).expect("uncommitted run bytes");
        fs::write(projection, PROJECTION_BYTES).expect("uncommitted projection bytes");
        let (actor, rejection) = observe_actor(
            repo.path(),
            &observation(&signature("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
            None,
        );
        assert!(actor.is_none());
        assert!(rejection.is_none());
    }

    /// FR-184-AC-22: one observation naming two analysis reports admits neither.
    #[trace("FR-184-AC-22")]
    #[test]
    fn one_bundle_naming_two_reports_is_a_record_conflict() {
        let snapshot = |path: &str| RunSnapshot {
            run: super::ParsedFile {
                path: path.to_owned(),
                bytes: RUN_BYTES.to_vec(),
                value: serde_json::from_slice(RUN_BYTES).expect("run record"),
            },
            projection: Some(super::ParsedFile {
                path: format!("analysis-reports/{path}"),
                bytes: PROJECTION_BYTES.to_vec(),
                value: serde_json::from_slice(PROJECTION_BYTES).expect("projection"),
            }),
        };
        let snapshots = [snapshot("runs/unit/a.json"), snapshot("runs/unit/b.json")];
        let inputs = super::HostInputs {
            observations: snapshots
                .iter()
                .map(|snapshot| {
                    serde_json::from_value(serde_json::json!({
                        "protocol": crate::run_observation::PROTOCOL,
                        "record": snapshot.run.path,
                        "ci_observation": "bundle.json",
                    }))
                    .expect("observation")
                })
                .collect(),
            signature_verifier: Some(SignatureVerifier {
                executable: "engineering-assurance".into(),
                allowed_signers: "allowed_signers".into(),
                gitsign: None,
                staged: None,
            }),
            github_repository: Some("agent-ix/quoin".to_owned()),
            ..super::HostInputs::default()
        };
        let read = super::HostRead {
            inputs: &inputs,
            authorized: &[],
            current_formal_rule_status: None,
            sessions: &super::StoredSessions::default(),
        };
        let collected = super::collect_bundles(".", &snapshots, &read);
        assert!(matches!(
            collected.get("bundle.json"),
            Some(Err((Cause::RecordConflict, _)))
        ));
    }

    /// FR-153-AC-14: the selected HEAD is the one git reports for the checkout,
    /// and a caller value that differs is refused.
    #[trace("FR-153-AC-14")]
    #[test]
    fn the_selected_head_is_measured_and_a_differing_caller_value_is_refused() {
        let (repo, _) = pair_repo();
        let path = repo.path().to_str().expect("repo path");
        let head = git(repo.path(), &["rev-parse", "HEAD"]);
        let supplied = |value: &str| -> Vec<RunObservationFile> {
            vec![
                serde_json::from_value(serde_json::json!({
                    "protocol": crate::run_observation::PROTOCOL,
                    "record": RUN,
                    "selected_head": value,
                }))
                .expect("observation"),
            ]
        };
        for accepted in [Vec::new(), supplied(&head), supplied(&head.to_uppercase())] {
            let host = host_observations(path, &accepted, None).expect("measured");
            assert_eq!(host.selected_head.as_deref(), Some(head.as_str()));
        }
        for refused in ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "HEAD"] {
            let error = host_observations(path, &supplied(refused), None).expect_err("refused");
            assert!(error.contains("differs"), "{error}");
        }

        // Without a measurable HEAD a caller value selects nothing.
        let bare = tempfile::tempdir().expect("no repository");
        let host = host_observations(bare.path().to_str().expect("path"), &supplied(&head), None)
            .expect("no head");
        assert!(host.selected_head.is_none());
    }

    fn trust_decision(
        id: &str,
        decided_at: &str,
        relied: bool,
    ) -> quoin_evidence::types::TrustDecision {
        let context = serde_json::json!({
            "name": "quire", "version": "1.0", "configuration": "c",
            "validationCorpus": "v", "inputContract": "i", "environment": "e",
        });
        serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "id": id,
            "use": {
                "id": quoin_evidence::qualify::POSITIVE_USE_DECISION,
                "intendedFunction": "qualify an analysis act",
                "permittedDecisions": [quoin_evidence::qualify::POSITIVE_USE_DECISION],
            },
            "decision": if relied { "relied-upon" } else { "not-relied-upon" },
            "acceptedContext": context,
            "observedContext": context,
            "revalidateOn": [
                "producer-version", "configuration", "validation-corpus",
                "input-contract", "environment",
            ],
            "validationEvidence": [{"id": "V-1", "reference": "evidence/v-1"}],
            "limitations": [],
            "owner": "owner",
            "decidedAt": decided_at,
        }))
        .expect("typed trust decision")
    }

    /// The decision with the latest `decidedAt` governs; a tie is no reliance.
    /// Only a decision a signed owner commit introduced is considered.
    #[cfg(unix)]
    #[trace("FR-093-AC-9", "FR-093-AC-10")]
    #[test]
    fn the_latest_trust_decision_for_the_use_governs() {
        let repo = tempfile::tempdir().expect("repository");
        let path = repo.path().to_str().expect("repo path");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "trust test"]);
        git(repo.path(), &["config", "user.email", "t@example.invalid"]);
        git(repo.path(), &["config", "commit.gpgsign", "false"]);
        let tools = tempfile::tempdir().expect("tools");
        let verifier = |status: &str| {
            let allowed_signers = tools.path().join("allowed_signers");
            fs::write(&allowed_signers, "fixture\n").expect("allowed signers");
            SignatureVerifier {
                executable: executable(
                    tools.path(),
                    &format!("ea-{status}"),
                    &format!(
                        "cat >/dev/null\nprintf '%s\\n' '{{\"protocol\":\"engineering-assurance.signature-verify-result/v1\",\"kind\":\"commit\",\"status\":\"{status}\",\"signer\":{{\"mapping\":\"mapped\",\"principal\":\"owner@example.invalid\"}}}}'"
                    ),
                ),
                allowed_signers,
                gitsign: None,
                staged: None,
            }
        };
        let signed = verifier("signed_valid");
        let unsigned = verifier("unsigned");
        let write = |id: &str, decided_at: &str, relied: bool| {
            let mut store = quoin_evidence::DiskEvidence::new(repo.path());
            quoin_evidence::store::write_trust_decision(
                &mut store,
                &trust_decision(id, decided_at, relied),
            )
            .expect("decision");
        };
        let commit = || {
            git(repo.path(), &["add", "spec"]);
            git(repo.path(), &["commit", "-q", "-m", "trust decision"]);
        };
        let relied = |verifier: Option<&SignatureVerifier>| {
            host_observations(path, &[], verifier)
                .expect("host")
                .reliance
                .map(|decision| decision.id.as_str().to_owned())
        };

        // Written and not committed: nobody signed it.
        write("ETD-1", "2026-01-01T00:00:00Z", true);
        assert_eq!(relied(Some(&signed)), None);
        commit();
        assert_eq!(relied(Some(&signed)).as_deref(), Some("ETD-1"));
        assert_eq!(relied(Some(&unsigned)), None);
        assert_eq!(relied(None), None);

        // A revocation is a new decision, and it governs.
        write("ETD-2", "2026-02-01T00:00:00Z", false);
        commit();
        assert_eq!(relied(Some(&signed)).as_deref(), Some("ETD-2"));

        // Two distinct decisions at the latest instant are ambiguous.
        write("ETD-3", "2026-02-01T00:00:00Z", true);
        commit();
        assert_eq!(relied(Some(&signed)), None);

        // A committed decision cannot be removed to change what governs.
        fs::remove_file(repo.path().join("spec/evidence/trust/ETD-3.json")).expect("remove");
        let error = host_observations(path, &[], Some(&signed)).expect_err("removed");
        assert!(error.contains("missing or edited"), "{error}");
    }

    fn signers_repo(path: &std::path::Path) -> std::path::PathBuf {
        let file = path.join(".engineering-assurance/allowed_signers");
        git(path, &["init", "--quiet", "--initial-branch=main"]);
        git(path, &["config", "user.email", "t@example.test"]);
        git(path, &["config", "user.name", "t"]);
        git(path, &["config", "commit.gpgsign", "false"]);
        fs::create_dir_all(file.parent().expect("parent")).expect("directory");
        file
    }

    #[cfg(unix)]
    #[trace("FR-116-AC-24")]
    #[test]
    fn the_trusted_signers_are_the_api_reported_protected_commit_never_a_ref_or_the_checkout() {
        let repo = tempfile::tempdir().expect("repo");
        let path = repo.path();
        let file = signers_repo(path);
        let read = |default_branch: &str, protected: bool, tip: &str, branch: &str| {
            let (directory, staged) = super::protected_allowed_signers_with_api(
                path.to_str().expect("UTF-8"),
                "agent-ix/quoin",
                branch,
                |endpoint| {
                    if endpoint == "repos/agent-ix/quoin" {
                        return Ok(serde_json::json!({"default_branch":default_branch}));
                    }
                    Ok(serde_json::json!({
                        "protected":protected,
                        "commit":{"sha":tip}
                    }))
                },
            )?;
            let text = fs::read_to_string(&staged).expect("staged");
            drop(directory);
            assert!(!staged.exists(), "the staged copy is removed");
            Ok::<_, String>(text)
        };

        fs::write(&file, "owner ssh-ed25519 AAAA-owner\n").expect("signers");
        git(path, &["add", "."]);
        git(path, &["commit", "--quiet", "-m", "signers"]);
        let protected = git(path, &["rev-parse", "HEAD"]);

        // A key added on a pull request branch, an uncommitted edit and an
        // unpushed local commit on main are not read.
        git(path, &["checkout", "--quiet", "-b", "pr"]);
        fs::write(
            &file,
            "owner ssh-ed25519 AAAA-owner\nmallory ssh-ed25519 AAAA-mallory\n",
        )
        .expect("signers");
        git(path, &["commit", "--quiet", "-am", "add a key on the pr"]);
        git(path, &["checkout", "--quiet", "main"]);
        fs::write(&file, "mallory ssh-ed25519 AAAA-mallory\n").expect("signers");
        git(path, &["commit", "--quiet", "-am", "unpushed local commit"]);
        fs::write(&file, "mallory ssh-ed25519 AAAA-mallory\n").expect("edit");
        assert_eq!(
            read("main", true, &protected, "main").expect("protected commit"),
            "owner ssh-ed25519 AAAA-owner\n"
        );

        // A stale tracking ref or a fork `origin` leaves the reported commit
        // absent locally: refused, never read from a ref.
        let stale = git(path, &["rev-parse", "HEAD"]);
        git(path, &["update-ref", "refs/remotes/origin/main", &stale]);
        assert!(
            read("main", true, &"1".repeat(40), "main")
                .expect_err("absent")
                .contains("not in this checkout")
        );

        // Not the default branch, not protected, no usable name, no tip.
        assert!(read("trunk", true, &protected, "main").is_err());
        assert!(read("main", false, &protected, "main").is_err());
        assert!(read("main", true, &protected, "--output=x").is_err());
        assert!(read("main", true, "main", "main").is_err());
    }

    #[trace("FR-116-AC-26")]
    #[test]
    fn the_members_are_read_from_the_commit_tree_whatever_export_rules_say() {
        let repo = tempfile::tempdir().expect("repo");
        let path = repo.path();
        git(path, &["init", "--quiet", "--initial-branch=main"]);
        git(path, &["config", "user.email", "t@example.test"]);
        git(path, &["config", "user.name", "t"]);
        git(path, &["config", "commit.gpgsign", "false"]);
        fs::write(
            path.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/*\"]\n",
        )
        .expect("manifest");
        for name in ["a", "b"] {
            let member = path.join("crates").join(name);
            fs::create_dir_all(member.join("src")).expect("member");
            fs::write(
                member.join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            )
            .expect("manifest");
            fs::write(member.join("src/lib.rs"), "").expect("source");
        }
        fs::write(path.join(".gitattributes"), "crates/b export-ignore\n").expect("attributes");
        git(path, &["add", "."]);
        git(path, &["commit", "--quiet", "-m", "workspace"]);
        let head = git(path, &["rev-parse", "HEAD"]);
        let members =
            super::workspace_members_at(path.to_str().expect("UTF-8"), &head).expect("members");
        assert_eq!(members.into_iter().collect::<Vec<_>>(), ["a", "b"]);
    }
}
