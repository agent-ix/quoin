// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Read-only, git-derived formal-rule approval status (VER-101).

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;

use crate::core_runtime::Failure;
use quoin_quire::ScopeRoot;
use serde_json::{Value, json};

const REQUEST_PROTOCOL: &str = "engineering-assurance.signature-verify-request/v1";
const RESULT_PROTOCOL: &str = "engineering-assurance.signature-verify-result/v1";

/// Define the status subcommand and its trust arguments.
#[implements("FR-190-AC-7")]
#[must_use]
pub fn status_command() -> Command {
    Command::new("status")
        .about("Report the current approval state of formalized QSL declarations")
        .arg(
            Arg::new("repo")
                .long("repo")
                .value_name("DIR")
                .default_value("."),
        )
        .arg(
            Arg::new("select-out")
                .long("select-out")
                .value_name("ABSOLUTE-PATH"),
        )
        .arg(Arg::new("json").long("json").action(ArgAction::SetTrue))
        .args(trust_arguments())
}

/// Trust flags used by formal-rule and evidence reads.
#[must_use]
pub fn trust_arguments() -> [Arg; 5] {
    [
        Arg::new("engineering-assurance")
            .long("engineering-assurance")
            .value_name("ABSOLUTE-PATH")
            .help("Engineering Assurance executable that verifies approval tags."),
        Arg::new("allowed-signers")
            .long("allowed-signers")
            .value_name("ABSOLUTE-PATH")
            .help("SSH allowed-signers file; supplied with --engineering-assurance."),
        Arg::new("gitsign-certificate-identity")
            .long("gitsign-certificate-identity")
            .value_name("IDENTITY")
            .help("Expected certificate identity of a gitsign-signed approval tag."),
        Arg::new("gitsign-certificate-oidc-issuer")
            .long("gitsign-certificate-oidc-issuer")
            .value_name("ISSUER")
            .help("Expected OIDC issuer of a gitsign-signed approval tag."),
        Arg::new("gitsign-principal")
            .long("gitsign-principal")
            .value_name("PRINCIPAL")
            .help("Principal a verified gitsign identity stands for."),
    ]
}

/// Read and render formal-rule status, optionally writing the approved selection.
///
/// # Errors
///
/// Returns a status error if the trust input, verifier or selection output fails.
#[implements(
    "FR-190-AC-2",
    "FR-190-AC-3",
    "FR-190-AC-4",
    "FR-190-AC-5",
    "FR-190-AC-6",
    "FR-190-AC-7",
    "FR-190-AC-8",
    "FR-190-AC-9",
    "FR-190-AC-10",
    "FR-190-AC-11"
)]
pub fn run_status(args: &ArgMatches) -> Result<Response, StatusError> {
    let select_out = select_out_path(args)?;
    let report = match status_report_shell(args) {
        Ok(report) => report,
        Err(error) => {
            if let Some(path) = &select_out {
                remove_select_out(path).map_err(|cleanup| {
                    StatusError::Invalid(format!(
                        "cannot remove stale --select-out {}: {cleanup}",
                        path.display()
                    ))
                })?;
            }
            return match error {
                StatusStop::Failed(error) => Err(error),
                StatusStop::Refused(response) => Ok(response),
            };
        }
    };
    if let Some(path) = select_out {
        let bytes = quoin_evidence::adapters::build_approved_claim_selection(&report, "quoin")
            .map_err(|error| error.to_string())
            .and_then(|selection| {
                serde_json::to_vec(&selection).map_err(|error| error.to_string())
            });
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(error) => {
                remove_select_out(&path).map_err(|cleanup| {
                    StatusError::Invalid(format!(
                        "cannot remove stale --select-out {}: {cleanup}",
                        path.display()
                    ))
                })?;
                return Err(StatusError::Invalid(error));
            }
        };
        if let Err(error) = write_selection_atomic(&path, &bytes) {
            remove_select_out(&path).map_err(|cleanup| {
                StatusError::Invalid(format!(
                    "cannot remove incomplete --select-out {} after write failure: {cleanup}",
                    path.display()
                ))
            })?;
            return Err(StatusError::Invalid(format!(
                "cannot write --select-out {}: {error}",
                path.display()
            )));
        }
    }
    let rendered = if args.get_flag("json") {
        serde_json::to_string(&report).map_err(|error| StatusError::Invalid(error.to_string()))?
    } else {
        let mut lines = Vec::new();
        for rule in report
            .get("rules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let state = rule.get("state").and_then(Value::as_str).unwrap_or("draft");
            let symbol = rule.get("symbol").and_then(Value::as_str).unwrap_or("");
            let reason = rule
                .get("reason")
                .and_then(Value::as_str)
                .map_or_default(|reason| format!(" ({reason})"));
            lines.push(format!("{state} {symbol}{reason}"));
        }
        lines.join("\n")
    };
    Ok(Response::ok(json!({"rendered": rendered})))
}

#[implements("FR-190-AC-7")]
fn select_out_path(args: &ArgMatches) -> Result<Option<PathBuf>, StatusError> {
    let Some(value) = args.get_one::<String>("select-out") else {
        return Ok(None);
    };
    if value.is_empty() || value.contains('\0') || !Path::new(value).is_absolute() {
        return Err(StatusError::Invalid(
            "--select-out must be a non-empty absolute path".to_owned(),
        ));
    }
    Ok(Some(PathBuf::from(value)))
}

#[implements("FR-190-AC-8", "FR-190-AC-9")]
fn remove_select_out(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[implements("FR-190-AC-10")]
fn write_selection_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "output path has no parent",
        )
    })?;
    let name = path.file_name().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "output path has no file name",
        )
    })?;

    for _ in 0..16 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp_path = parent.join(format!(
            ".{}.quoin-selection.{}.{}.tmp",
            name.to_string_lossy(),
            std::process::id(),
            sequence
        ));
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }
        if let Err(error) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(error);
        }
        return Ok(());
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate a unique temporary selection path",
    ))
}

/// Read the verified rule status for the selected repository modules.
///
/// # Errors
///
/// Returns a host failure or the engine refusal when status cannot be read.
pub fn status_report_with_modules(
    args: &ArgMatches,
    module_paths: &[String],
) -> Result<Value, Failure> {
    validate_status_arguments(args)
        .map_err(|error| Failure::Message(status_error_message(error)))?;
    status(args, module_paths).map_err(status_failure)
}

/// Read the current QSL formalizes relations for assurance's FR-204 state
/// alignment without invoking signature verification or enabling signed
/// approvals on the selected repository.
///
/// # Errors
///
/// Returns a host failure or model refusal if the declarations cannot be read.
pub fn assurance_declarations(repo: &Path, module_paths: &[String]) -> Result<Vec<Value>, Failure> {
    let repo = repo
        .canonicalize()
        .map_err(|error| format!("repository is unavailable: {error}"))?;
    let scope = ScopeRoot::open(&repo).map_err(|error| error.to_string())?;
    let mut notices = Vec::new();
    let selection = crate::analysis_evidence::module_selection(module_paths)?;
    let registry = selection
        .resolve(&scope, &mut notices)
        .map_err(|error| error.to_string())?;
    // Before the model is read and before the absent-model answer below: a
    // model that lost every declaration reads as absent (FR-029).
    quoin_quire::modules::require_complete_model(&registry).map_err(|error| {
        Failure::from_quire(
            &error,
            "formal_rules.assurance_declarations",
            selection.is_ambient(&scope),
        )
    })?;
    let model = registry
        .traceability()
        .ok_or_else(|| "no active module declares a traceability model".to_owned())?;
    let current = revision_rules(&repo, "HEAD", model)?;
    Ok(current
        .into_iter()
        .map(|rule| {
            json!({
                "symbol": rule.symbol,
                "formalizes": rule.formalizes,
                "state": "draft",
                "reason": "approval state is not consulted by quoin assurance"
            })
        })
        .collect())
}

fn status_report_shell(args: &ArgMatches) -> Result<Value, StatusStop> {
    validate_status_arguments(args)?;
    status(args, &[])
}

fn validate_status_arguments(args: &ArgMatches) -> Result<(), StatusError> {
    for name in ["engineering-assurance", "allowed-signers"] {
        let Some(value) = args.get_one::<String>(name) else {
            return Err(StatusError::Invalid(format!("--{name} is required")));
        };
        if value.is_empty() || value.contains('\0') || !Path::new(value).is_absolute() {
            return Err(StatusError::Invalid(format!(
                "--{name} must be an absolute path"
            )));
        }
    }
    let gitsign_values = [
        args.get_one::<String>("gitsign-certificate-identity"),
        args.get_one::<String>("gitsign-certificate-oidc-issuer"),
        args.get_one::<String>("gitsign-principal"),
    ];
    if !matches!(
        gitsign_values,
        [None, None, None] | [Some(_), Some(_), Some(_)]
    ) {
        return Err(StatusError::Invalid(
            "all three gitsign identity options must be supplied together".to_owned(),
        ));
    }
    if gitsign_values
        .iter()
        .flatten()
        .any(|value| !valid_gitsign_value(value))
        || gitsign_values[0].is_some_and(|value| value.starts_with('-'))
        || gitsign_values[1].is_some_and(|value| value.starts_with('-'))
    {
        return Err(StatusError::Invalid(
            "gitsign identity values violate FR-040 validation".to_owned(),
        ));
    }
    Ok(())
}

fn status_error_message(error: StatusError) -> String {
    match error {
        StatusError::Invalid(message) | StatusError::Unavailable(message) => message,
    }
}

/// Why the verifier or status reader could not produce a report.
#[derive(Debug, thiserror::Error)]
pub enum StatusError {
    /// The operation refused its input.
    #[error("{0}")]
    Invalid(String),
    /// Verification or a required host resource was unavailable.
    #[error("{0}")]
    Unavailable(String),
}

impl StatusError {
    /// The formal-rule status command's documented outcome for this error.
    #[must_use]
    pub const fn outcome(&self) -> ix_cli_kit::exit::Outcome {
        use ix_cli_kit::exit::Outcome;
        match self {
            Self::Invalid(_) => Outcome::Refused,
            Self::Unavailable(_) => Outcome::Invalid,
        }
    }
}

impl From<String> for StatusError {
    fn from(message: String) -> Self {
        Self::Unavailable(message)
    }
}

/// Why a status read stopped: a failure the shell reports, or the `QQ-1022`
/// refusal (FR-029), which is the command's own answer.
enum StatusStop {
    Failed(StatusError),
    Refused(Response),
}

impl From<StatusError> for StatusStop {
    fn from(error: StatusError) -> Self {
        Self::Failed(error)
    }
}

impl From<String> for StatusStop {
    fn from(message: String) -> Self {
        Self::Failed(StatusError::Unavailable(message))
    }
}

fn status_failure(stop: StatusStop) -> Failure {
    match stop {
        StatusStop::Failed(error) => Failure::Message(status_error_message(error)),
        StatusStop::Refused(response) => Failure::Refused(response),
    }
}

/// The stop for an engine error raised while asking whether the model is
/// complete: the `QQ-1022` refusal, or a failure to report.
fn model_incomplete(error: &quoin_quire::Error, is_ambient: bool) -> StatusStop {
    match Failure::from_quire(error, "formal_rules.status", is_ambient) {
        Failure::Refused(response) => StatusStop::Refused(response),
        Failure::Message(message) => StatusStop::from(message),
    }
}

/// The canonical `--repo`, which must be the root of its git work tree.
fn repository(args: &ArgMatches) -> Result<PathBuf, StatusStop> {
    let repo = PathBuf::from(
        args.get_one::<String>("repo")
            .ok_or_else(|| "--repo default is unavailable".to_owned())?,
    );
    let repo = repo
        .canonicalize()
        .map_err(|error| format!("repository is unavailable: {error}"))?;
    if !quoin_store::trusted_git::is_work_tree_root(&repo) {
        return Err(StatusError::Unavailable(
            "--repo is not the root of its git work tree".to_owned(),
        )
        .into());
    }
    Ok(repo)
}

fn status(args: &ArgMatches, module_paths: &[String]) -> Result<Value, StatusStop> {
    let repo = repository(args)?;
    let ea = absolute_file(args, "engineering-assurance")?;
    let allowed_source = absolute_file(args, "allowed-signers")?;
    let (_trust_dir, allowed, trust_digest) = capture_trust_bytes(&allowed_source)?;
    let verification = json!({
        "quoin_version": crate::build_version(),
        "engineering_assurance_version": tool_version(&ea)?,
        "allowed_signers_sha256": trust_digest,
    });
    let gitsign_values = [
        args.get_one::<String>("gitsign-certificate-identity"),
        args.get_one::<String>("gitsign-certificate-oidc-issuer"),
        args.get_one::<String>("gitsign-principal"),
    ];
    let gitsign = match gitsign_values {
        [None, None, None] => None,
        [Some(identity), Some(issuer), Some(principal)] => Some(json!({
            "certificate_identity": identity,
            "certificate_oidc_issuer": issuer,
            "principal": principal,
        })),
        _ => {
            return Err(StatusError::Invalid(
                "all three gitsign identity options must be supplied together".to_owned(),
            )
            .into());
        }
    };

    let scope = ScopeRoot::open(&repo).map_err(|error| error.to_string())?;
    let selection = crate::analysis_evidence::module_selection(module_paths)
        .map_err(StatusError::Unavailable)?;
    let registry = selection
        .resolve(&scope, &mut Vec::new())
        .map_err(|error| error.to_string())?;
    // Before the absent-model answer: an all-dropped model reads as absent.
    quoin_quire::modules::require_complete_model(&registry)
        .map_err(|error| model_incomplete(&error, selection.is_ambient(&scope)))?;
    let model = registry
        .traceability()
        .ok_or_else(|| "no active module declares a traceability model".to_owned())?;
    let current = revision_rules(&repo, "HEAD", model)?;
    let candidates = git_output(
        &repo,
        &[
            OsStr::new("log"),
            OsStr::new("--format=%H"),
            OsStr::new("-E"),
            OsStr::new("--grep=^Formal-rule: "),
            OsStr::new("HEAD"),
        ],
    )?;
    let commits = String::from_utf8(candidates)
        .map_err(|_| "git returned non-UTF-8 commit ids".to_owned())?;
    let mut verdicts = Vec::new();
    for commit in commits.lines().filter(|line| !line.is_empty()) {
        let result = verify_with_trailers(&ea, &allowed, &repo, commit, gitsign.as_ref())?;
        verdicts.push((commit.to_owned(), result));
    }
    let mut rules = Vec::with_capacity(current.len());
    for rule in current {
        let decision = decide(&rule, &verdicts, &DecisionContext { repo: &repo, model })?;
        let mut fields = serde_json::Map::from_iter([
            ("symbol".to_owned(), json!(rule.symbol)),
            ("path".to_owned(), json!(rule.path)),
            ("label".to_owned(), json!(rule.label)),
            (
                "declaration_range".to_owned(),
                json!({"start":rule.declaration_range.start,"end":rule.declaration_range.end}),
            ),
            ("formalizes".to_owned(), json!(rule.formalizes)),
            ("state".to_owned(), json!(decision.state)),
        ]);
        if let Some(reason) = decision.reason {
            fields.insert("reason".to_owned(), json!(reason));
        }
        if let Some((commit, principal)) = decision.approval {
            fields.insert(
                "approval".to_owned(),
                json!({"commit": commit, "principal": principal}),
            );
        }
        rules.push(Value::Object(fields));
    }
    rules.sort_by(|a, b| {
        (
            a.get("path").and_then(Value::as_str),
            a.get("label").and_then(Value::as_str),
        )
            .cmp(&(
                b.get("path").and_then(Value::as_str),
                b.get("label").and_then(Value::as_str),
            ))
    });
    Ok(
        json!({"protocol":"quoin.formal-rule-status/v1", "verification": verification, "rules":rules}),
    )
}

struct Decision {
    state: &'static str,
    reason: Option<&'static str>,
    approval: Option<(String, String)>,
}

struct DecisionContext<'a> {
    repo: &'a Path,
    model: &'a quoin_quire::formal_rules::TraceabilityModel,
}

#[allow(
    clippy::too_many_lines,
    reason = "keep the closed approval decision order auditable"
)]
fn decide(
    rule: &quoin_quire::formal_rules::FormalRule,
    verdicts: &[(String, Value)],
    context: &DecisionContext<'_>,
) -> Result<Decision, String> {
    let mut matching = Vec::new();
    for (commit, result) in verdicts {
        let values = result
            .pointer("/trailers/Formal-rule")
            .and_then(Value::as_array);
        if values.is_some_and(|values| {
            values
                .iter()
                .any(|value| value.as_str() == Some(&rule.symbol))
        }) {
            matching.push((commit, result));
        }
    }
    if matching.is_empty() {
        return Ok(draft("no_approval"));
    }
    let mut most_recent_reason = None;
    for (commit, result) in matching {
        if result.get("verified_commit_id").and_then(Value::as_str) != Some(commit.as_str()) {
            most_recent_reason.get_or_insert("approval_unverifiable");
            continue;
        }
        match result["status"].as_str().unwrap_or("") {
            "unsigned" => {
                most_recent_reason.get_or_insert("approval_unsigned");
                continue;
            }
            "signed_bad" => {
                most_recent_reason.get_or_insert("approval_bad_signature");
                continue;
            }
            "signed_untrusted" => {
                most_recent_reason.get_or_insert("approval_untrusted");
                continue;
            }
            "signed_valid" => {}
            _ => {
                most_recent_reason.get_or_insert("approval_unverifiable");
                continue;
            }
        }
        let signer = result.get("signer").unwrap_or(&Value::Null);
        if signer.get("mapping").and_then(Value::as_str) != Some("mapped")
            || signer.get("principal").and_then(Value::as_str).is_none()
        {
            most_recent_reason.get_or_insert("approval_unverifiable");
            continue;
        }
        let meaning = result.get("signed_off_meaning").unwrap_or(&Value::Null);
        if meaning.get("presence").and_then(Value::as_str) != Some("present") {
            most_recent_reason.get_or_insert("meaning_missing");
            continue;
        }
        let values = meaning
            .get("values")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if values.as_slice() != [json!("formal-rule-approved")] {
            most_recent_reason.get_or_insert("meaning_mismatch");
            continue;
        }
        let old = revision_rules(context.repo, commit, context.model)?;
        if let Some(candidate) = old.iter().find(|candidate| candidate.symbol == rule.symbol) {
            if candidate.source == rule.source {
                return Ok(Decision {
                    state: "approved",
                    reason: None,
                    approval: Some((
                        commit.clone(),
                        signer
                            .get("principal")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    )),
                });
            }
            most_recent_reason.get_or_insert("changed_since_approval");
        } else {
            most_recent_reason.get_or_insert("changed_since_approval");
        }
    }
    Ok(draft(most_recent_reason.unwrap_or("approval_unverifiable")))
}

/// Read the trust bytes once, hash exactly those bytes, and write a private
/// copy of exactly those bytes for engineering-assurance, so the digest in the
/// report names the file every verification used and not a file that changed
/// in between (FR-188-AC-24). The directory guard must outlive the verifications.
fn capture_trust_bytes(source: &Path) -> Result<(tempfile::TempDir, PathBuf, String), StatusError> {
    let bytes = std::fs::read(source)
        .map_err(|error| format!("--allowed-signers is not readable: {error}"))?;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let copy = directory.path().join("allowed-signers");
    std::fs::write(&copy, &bytes).map_err(|error| error.to_string())?;
    let digest = format!("sha256:{}", quoin_store::attachment::sha256_hex(&bytes));
    Ok((directory, copy, digest))
}

/// The version engineering-assurance reports for itself: the verifier whose
/// verdicts the report relies on (21 CFR 11.50, 11.70).
fn tool_version(ea: &Path) -> Result<String, StatusError> {
    let output = quoin_core::runtime::engineering_assurance_version(ea)?;
    let text = String::from_utf8_lossy(&output.stdout);
    // Exactly one line, `engineering-assurance <version>`: anything else is
    // not a verifier that identifies itself.
    let version = text
        .trim_end()
        .strip_prefix("engineering-assurance ")
        .filter(|version| {
            !version.is_empty()
                && version.len() <= 64
                && version
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
        });
    match version {
        Some(version) if output.status.success() => Ok(version.to_owned()),
        _ => Err(StatusError::Unavailable(
            "engineering-assurance did not report a version".to_owned(),
        )),
    }
}

fn draft(reason: &'static str) -> Decision {
    Decision {
        state: "draft",
        reason: Some(reason),
        approval: None,
    }
}

fn verify(
    ea: &Path,
    allowed: &Path,
    repo: &Path,
    revision: &str,
    gitsign: Option<&Value>,
) -> Result<Value, StatusError> {
    verify_requesting(ea, allowed, repo, revision, gitsign, false)
}

/// `verify`, also asking engineering-assurance for the `Formal-rule` trailers
/// the status decision reads. Only the status path asks: a verifier that
/// predates `trailer_keys` refuses the member outright.
fn verify_with_trailers(
    ea: &Path,
    allowed: &Path,
    repo: &Path,
    revision: &str,
    gitsign: Option<&Value>,
) -> Result<Value, StatusError> {
    verify_requesting(ea, allowed, repo, revision, gitsign, true)
}

fn verify_requesting(
    ea: &Path,
    allowed: &Path,
    repo: &Path,
    revision: &str,
    gitsign: Option<&Value>,
    trailers: bool,
) -> Result<Value, StatusError> {
    let request = signature_request(repo, revision, allowed, gitsign, trailers);
    let output = quoin_core::runtime::engineering_assurance_call(ea, "signature-verify", &request)
        .map_err(StatusError::Unavailable)?;
    if !output.status.success() {
        let refusal: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        if refusal.get("protocol").and_then(Value::as_str) == Some("engineering-assurance.error/v1")
        {
            let code = refusal.get("code").and_then(Value::as_str).unwrap_or("");
            let message = refusal.get("message").and_then(Value::as_str).unwrap_or("");
            if code == "signature_verify_allowed_signers_invalid" {
                return Err(StatusError::Invalid(format!(
                    "{code}: {message}; {}",
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
            return Err(StatusError::Unavailable(format!(
                "{code}: {message}; {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        return Err(StatusError::Unavailable(format!(
            "engineering-assurance signature-verify failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let value: Value = serde_json::from_slice(&output.stdout).map_err(|error| {
        StatusError::Unavailable(format!("invalid engineering-assurance result: {error}"))
    })?;
    if value.get("protocol").and_then(Value::as_str) != Some(RESULT_PROTOCOL)
        || value.get("kind").and_then(Value::as_str) != Some("commit")
    {
        return Err(StatusError::Unavailable(
            "engineering-assurance returned an unsupported signature result".to_owned(),
        ));
    }
    Ok(value)
}

/// Verify one commit signature for the retained-evidence host boundary.
pub(crate) fn verify_for_evidence(
    ea: &Path,
    allowed: &Path,
    repo: &Path,
    revision: &str,
    gitsign: Option<&Value>,
) -> Result<Value, String> {
    verify(ea, allowed, repo, revision, gitsign).map_err(status_error_message)
}

/// Verify one risk-decision commit through engineering-assurance without
/// adding a second signature implementation to Quoin.
/// Verify a revision with the supplied risk-assessment trust inputs.
///
/// # Errors
///
/// Returns an error if the signature verifier refuses the inputs or a required host operation fails.
pub fn verify_for_risk(
    ea: &Path,
    allowed: &Path,
    repo: &Path,
    revision: &str,
) -> Result<Value, StatusError> {
    verify(ea, allowed, repo, revision, None)
}

fn signature_request(
    repo: &Path,
    revision: &str,
    allowed: &Path,
    gitsign: Option<&Value>,
    trailers: bool,
) -> Value {
    let mut request = serde_json::Map::from_iter([
        ("protocol".to_owned(), json!(REQUEST_PROTOCOL)),
        ("repository".to_owned(), json!(repo)),
        ("revision".to_owned(), json!(revision)),
        ("kind".to_owned(), json!("commit")),
        ("allowed_signers".to_owned(), json!(allowed)),
    ]);
    if trailers {
        // The trailers come from engineering-assurance and only from it
        // (FR-188). Without this member the result carries none, and every
        // rule reads as `no_approval` (PLAT-1789).
        request.insert("trailer_keys".to_owned(), json!(["Formal-rule"]));
    }
    if let Some(gitsign) = gitsign {
        request.insert("gitsign".to_owned(), gitsign.clone());
    }
    Value::Object(request)
}

fn revision_rules(
    repo: &Path,
    commit: &str,
    model: &quoin_quire::formal_rules::TraceabilityModel,
) -> Result<Vec<quoin_quire::formal_rules::FormalRule>, String> {
    let names = git_output(
        repo,
        &[
            OsStr::new("ls-tree"),
            OsStr::new("-r"),
            OsStr::new("--name-only"),
            OsStr::new("-z"),
            OsStr::new(commit),
        ],
    )?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let paths = names
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(|raw| {
            std::str::from_utf8(raw).map_err(|_| "git tree contains a non-UTF-8 path".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Each folder above a QSL file, which may be a project of its own.
    let folders: BTreeSet<&Path> = paths
        .iter()
        .filter(|path| path.ends_with(".native"))
        .flat_map(|path| Path::new(path).ancestors().skip(1))
        .filter(|folder| !folder.as_os_str().is_empty())
        .collect();
    for path in &paths {
        // The documents of such a folder say whether it is a nested project.
        let document = Path::new(path)
            .extension()
            .is_some_and(|extension| extension == "md")
            && Path::new(path).ancestors().any(|folder| {
                folder.ends_with("spec")
                    && folder
                        .parent()
                        .is_some_and(|project| folders.contains(project))
            });
        if !path.ends_with(".native") && !document {
            continue;
        }
        let relative = Path::new(path);
        if relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err("git tree contains an unsafe QSL path".to_owned());
        }
        let spec = format!("{commit}:{path}");
        let bytes = git_output(
            repo,
            &[
                OsStr::new("show"),
                OsStr::new("--end-of-options"),
                OsStr::new(&spec),
            ],
        )?;
        let target = temp.path().join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(target, bytes).map_err(|error| error.to_string())?;
    }
    quoin_quire::formal_rules::extract(temp.path(), model).map_err(|error| error.to_string())
}

fn absolute_file(args: &ArgMatches, name: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(
        args.get_one::<String>(name)
            .ok_or_else(|| format!("--{name} is required"))?,
    );
    if !path.is_absolute() {
        return Err(format!("--{name} must be an absolute path"));
    }
    if !path.is_file() {
        return Err(format!("--{name} is not a readable file"));
    }
    Ok(path)
}

fn valid_gitsign_value(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

fn git_output(repo: &Path, args: &[&OsStr]) -> Result<Vec<u8>, String> {
    let output = quoin_store::trusted_git::command(repo, args)
        .output()
        .map_err(|error| format!("git is unavailable: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(output.stdout)
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "fixture assertions are test failures"
)]
mod tests {
    use super::{
        DecisionContext, RESULT_PROTOCOL, decide, revision_rules, signature_request, verify,
    };
    use ix_trace_rs::trace;
    use quoin_quire::formal_rules::FormalRule;
    use serde_json::{Value, json};
    use std::{fs, path::Path, process::Command};

    fn command() -> clap::Command {
        clap::Command::new("formal-rules").subcommand(super::status_command())
    }

    fn run(
        matches: &clap::ArgMatches,
    ) -> Result<quoin_core::protocol::Response, super::StatusError> {
        super::run_status(
            matches
                .subcommand_matches("status")
                .expect("status arguments"),
        )
    }

    #[cfg(unix)]
    fn executable(directory: &Path, name: &str, body: &str) -> std::path::PathBuf {
        let path = directory.join(name);
        // A stand-in verifier still answers `--version`: the report names it.
        quoin_test_support::write_script(&path, executable_contents(body).as_bytes())
            .expect("publish script fixture through the shared interpreter");
        path
    }

    fn executable_contents(body: &str) -> String {
        let version =
            "if [ \"$1\" = --version ]; then echo 'engineering-assurance 0.0.0-test'; exit 0; fi";
        format!("#!/bin/sh\n{version}\n{body}\n")
    }

    fn model() -> quoin_quire::formal_rules::TraceabilityModel {
        serde_json::from_value(serde_json::json!({
            "trace_tags": {
                "formalizes": [{
                    "name": "formalizes",
                    "language": "qsl",
                    "syntax": "comment",
                    "pattern": "^// formalizes: (.+)$"
                }]
            }
        }))
        .expect("traceability model")
    }

    fn git(repo: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(repo)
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

    fn commit_repo(native: &str) -> (tempfile::TempDir, String) {
        let repo = tempfile::tempdir().expect("temporary git repository");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "VER-101 test"]);
        git(
            repo.path(),
            &["config", "user.email", "ver101@example.invalid"],
        );
        fs::write(repo.path().join("a.native"), native).expect("QSL file");
        git(repo.path(), &["add", "a.native"]);
        git(repo.path(), &["commit", "-q", "-m", "formal rule"]);
        let commit = git(repo.path(), &["rev-parse", "HEAD"]);
        (repo, commit)
    }

    #[cfg(unix)]
    fn command_fixture() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let repo = tempfile::tempdir().expect("temporary status repository");
        fs::write(
            repo.path().join("manifest.yaml"),
            "name: formal-rule-status-fixture\nversion: 0.1.0\ndescription: Status command fixture\nartifact_types:\n  - name: FR\ntraceability:\n  trace_tags:\n    formalizes:\n      - name: formalizes\n        language: qsl\n        syntax: comment\n        pattern: '^// formalizes: (.+)$'\n",
        )
        .expect("module manifest");
        fs::write(
            repo.path().join("a.native"),
            "language qsl\nprofile core\n// formalizes: FR-001-AC-1\nrule P1 { check x }\n",
        )
        .expect("formalized QSL rule");
        git(repo.path(), &["init", "-q"]);
        git(repo.path(), &["config", "user.name", "VER-101 test"]);
        git(
            repo.path(),
            &["config", "user.email", "ver101@example.invalid"],
        );
        git(repo.path(), &["add", "manifest.yaml", "a.native"]);
        git(repo.path(), &["commit", "-q", "-m", "draft formal rule"]);
        let allowed = repo.path().join("allowed-signers");
        fs::write(&allowed, "fixture\n").expect("allowed signers");
        let ea = executable(repo.path(), "engineering-assurance", "exit 99");
        (repo, ea, allowed)
    }

    #[cfg(unix)]
    #[trace("NFR-046-AC-6")]
    #[test]
    fn a_flooding_version_call_refuses_the_status_report() {
        let (repo, ea, allowed) = command_fixture();
        quoin_test_support::write_script(&ea, b"#!/bin/sh\nexec cat /dev/zero\n")
            .expect("publish flooding verifier");
        let refusal = run(&status_matches(repo.path(), &ea, &allowed)).expect_err("flooded status");
        assert!(
            matches!(&refusal, super::StatusError::Unavailable(message)
                if message.contains("stdout exceeded the output limit")),
            "{refusal}"
        );
    }

    #[cfg(unix)]
    fn status_matches(repo: &Path, ea: &Path, allowed: &Path) -> clap::ArgMatches {
        status_matches_with_select_out(repo, ea, allowed, None)
    }

    #[cfg(unix)]
    fn status_matches_with_select_out(
        repo: &Path,
        ea: &Path,
        allowed: &Path,
        select_out: Option<&Path>,
    ) -> clap::ArgMatches {
        let mut arguments = vec![
            "formal-rules".to_owned(),
            "status".to_owned(),
            "--repo".to_owned(),
            repo.to_str().expect("repo path is UTF-8").to_owned(),
            "--engineering-assurance".to_owned(),
            ea.to_str().expect("EA path is UTF-8").to_owned(),
            "--allowed-signers".to_owned(),
            allowed
                .to_str()
                .expect("allowed signers path is UTF-8")
                .to_owned(),
            "--json".to_owned(),
        ];
        if let Some(path) = select_out {
            arguments.push("--select-out".to_owned());
            arguments.push(path.to_str().expect("selection path is UTF-8").to_owned());
        }
        command()
            .try_get_matches_from(arguments)
            .expect("status arguments")
    }

    #[cfg(unix)]
    fn approve_symbols(repo: &Path, ea: &Path, symbols: &[String]) -> String {
        let trailers = symbols
            .iter()
            .map(|symbol| format!("Formal-rule: {symbol}"))
            .collect::<Vec<_>>()
            .join("\n");
        git(
            repo,
            &[
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "approval",
                "-m",
                &trailers,
            ],
        );
        let commit = git(repo, &["rev-parse", "HEAD"]);
        let result = json!({
            "protocol": RESULT_PROTOCOL,
            "kind": "commit",
            "status": "signed_valid",
            "verified_commit_id": commit,
            "signer": {"mapping":"mapped", "principal":"alice@example.invalid"},
            "signed_off_meaning": {"presence":"present", "values":["formal-rule-approved"]},
            "trailers": {"Formal-rule": symbols},
        });
        quoin_test_support::replace_script(
            ea,
            executable_contents(&format!(
                "cat >/dev/null\nprintf '%s\\n' '{result}'; exit 0"
            ))
            .as_bytes(),
        )
        .expect("replace approval verifier script");
        commit
    }

    #[cfg(unix)]
    fn formal_rule_symbol(path: &str, label: &str) -> String {
        format!("qsl:{path}::{label}")
    }

    #[cfg(unix)]
    fn committed_sources(repo: &Path, sources: &[(&str, &str)]) {
        let existing = repo.join("a.native");
        if existing.exists() {
            fs::remove_file(existing).expect("remove default QSL fixture");
        }
        for (path, source) in sources {
            let target = repo.join(path);
            fs::create_dir_all(target.parent().expect("QSL parent")).expect("QSL directory");
            fs::write(target, source).expect("QSL source");
        }
        git(repo, &["add", "--all"]);
        git(
            repo,
            &["commit", "-q", "-m", "set formal-rule fixture sources"],
        );
    }

    #[cfg(unix)]
    fn read_selection(path: &Path) -> Value {
        let bytes = fs::read(path).expect("selection file bytes");
        let selection: Value = serde_json::from_slice(&bytes).expect("selection JSON");
        assert_eq!(selection["protocol"], "filament-analyze.claim-selection/v1");
        selection
    }

    #[cfg(unix)]
    fn run_with_selection(
        repo: &Path,
        ea: &Path,
        allowed: &Path,
        select_out: &Path,
    ) -> (Value, Value) {
        let response = run(&status_matches_with_select_out(
            repo,
            ea,
            allowed,
            Some(select_out),
        ))
        .expect("status command writes selection");
        let rendered = response.payload["rendered"]
            .as_str()
            .expect("rendered status report");
        let report: Value = serde_json::from_str(rendered).expect("status JSON");
        (report, read_selection(select_out))
    }

    fn signature(commit: &str, symbol: &str) -> serde_json::Value {
        json!({
            "protocol": RESULT_PROTOCOL,
            "kind": "commit",
            "status": "signed_valid",
            "verified_commit_id": commit,
            "signer": {"mapping":"mapped", "principal":"alice@example.invalid"},
            "signed_off_meaning": {"presence":"present", "values":["formal-rule-approved"]},
            "trailers": {"Formal-rule":[symbol]},
        })
    }

    fn rule() -> FormalRule {
        FormalRule {
            symbol: "qsl:a.native::P1".to_owned(),
            path: "a.native".to_owned(),
            label: "P1".to_owned(),
            formalizes: vec!["FR-001".to_owned()],
            declaration_range: 0..8,
            source: b"// formalizes: FR-001\nrule P1 {}\n".to_vec(),
        }
    }

    #[trace("FR-188-AC-2")]
    #[test]
    fn absent_candidates_report_no_approval() {
        let repository = tempfile::tempdir().expect("temporary repository");
        let model = quoin_quire::formal_rules::TraceabilityModel::default();
        let result = decide(
            &rule(),
            &[],
            &DecisionContext {
                repo: repository.path(),
                model: &model,
            },
        )
        .expect("status decision");
        assert_eq!(result.state, "draft");
        assert_eq!(result.reason, Some("no_approval"));
    }

    #[test]
    fn draft_reason_comes_from_the_most_recent_naming_commit() {
        let repository = tempfile::tempdir().expect("temporary repository");
        let model = quoin_quire::formal_rules::TraceabilityModel::default();
        let with_status = |status: &str| {
            json!({
                "status": status,
                "kind": "commit",
                "verified_commit_id": "commit-id",
                "trailers": {"Formal-rule": ["qsl:a.native::P1"]}
            })
        };
        let candidates = vec![
            ("commit-id".to_owned(), with_status("signed_bad")),
            ("commit-id".to_owned(), with_status("unsigned")),
        ];
        let result = decide(
            &rule(),
            &candidates,
            &DecisionContext {
                repo: repository.path(),
                model: &model,
            },
        )
        .expect("status decision");
        assert_eq!(result.reason, Some("approval_bad_signature"));
    }

    #[trace(
        "FR-188-AC-3",
        "FR-188-AC-4",
        "FR-188-AC-5",
        "FR-188-AC-6",
        "FR-188-AC-7",
        "FR-188-AC-8",
        "FR-188-AC-9",
        "FR-188-AC-15"
    )]
    #[test]
    fn each_signature_and_meaning_failure_maps_to_its_closed_draft_reason() {
        let repository = tempfile::tempdir().expect("temporary repository");
        let model = model();
        let cases = [
            ("unsigned", json!({}), "approval_unsigned"),
            ("signed_bad", json!({}), "approval_bad_signature"),
            ("signed_untrusted", json!({}), "approval_untrusted"),
            ("unverifiable", json!({}), "approval_unverifiable"),
            (
                "signed_valid",
                json!({"signer":{"mapping":"unmapped"}}),
                "approval_unverifiable",
            ),
            (
                "signed_valid",
                json!({
                    "signer":{"mapping":"unmapped"},
                    "signed_off_meaning":{"presence":"missing","values":[]}
                }),
                "approval_unverifiable",
            ),
            (
                "signed_valid",
                json!({"signer":{"mapping":"mapped","principal":"alice"},"signed_off_meaning":{"presence":"missing","values":[]}}),
                "meaning_missing",
            ),
            (
                "signed_valid",
                json!({"signer":{"mapping":"mapped","principal":"alice"},"signed_off_meaning":{"presence":"present","values":["release-approved"]}}),
                "meaning_mismatch",
            ),
            (
                "signed_valid",
                json!({"signer":{"mapping":"mapped","principal":"alice"},"signed_off_meaning":{"presence":"present","values":["formal-rule-approved", "release-approved"]}}),
                "meaning_mismatch",
            ),
        ];
        for (status, extra, expected) in cases {
            let mut result = json!({
                "protocol": RESULT_PROTOCOL,
                "kind":"commit",
                "status":status,
                "verified_commit_id":"commit-id",
                "trailers":{"Formal-rule":["qsl:a.native::P1"]},
            });
            for (key, value) in extra.as_object().expect("object") {
                result[key] = value.clone();
            }
            let result = decide(
                &rule(),
                &[("commit-id".to_owned(), result)],
                &DecisionContext {
                    repo: repository.path(),
                    model: &model,
                },
            )
            .expect("status decision");
            assert_eq!(result.reason, Some(expected), "{status} => {expected}");
        }
    }

    #[trace("FR-188-AC-1", "FR-188-AC-13")]
    #[test]
    fn approved_state_uses_exact_symbol_and_marker_declaration_bytes() {
        let model = model();
        let native = "language qsl\nprofile core\n// formalizes: FR-001\nrule P1 {\n  check x\n}\n";
        let (repo, commit) = commit_repo(native);
        let rule = quoin_quire::formal_rules::extract(repo.path(), &model)
            .expect("extract rule")
            .remove(0);
        let approval = signature(&commit, &rule.symbol);
        let approved = decide(
            &rule,
            &[(commit.clone(), approval.clone())],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("approved status");
        assert_eq!(approved.state, "approved");
        assert_eq!(
            approved.approval,
            Some((commit.clone(), "alice@example.invalid".to_owned()))
        );

        fs::write(
            repo.path().join("a.native"),
            format!("// unrelated\n{native}"),
        )
        .expect("edit unrelated line");
        let current = revision_rules(repo.path(), "HEAD", &model)
            .expect("extract after unrelated edit")
            .remove(0);
        let still_approved = decide(
            &current,
            &[(commit.clone(), approval)],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("unrelated line leaves approval valid");
        assert_eq!(still_approved.state, "approved");
    }

    #[trace("FR-188-AC-10", "FR-188-AC-11", "FR-188-AC-12")]
    #[test]
    fn changed_body_renamed_label_and_other_symbol_do_not_inherit_approval() {
        let model = model();
        let native = "language qsl\nprofile core\n// formalizes: FR-001\nrule P1 {\n  check x\n}\n";
        let (repo, commit) = commit_repo(native);
        let original = quoin_quire::formal_rules::extract(repo.path(), &model)
            .expect("extract original")
            .remove(0);
        let approval = signature(&commit, &original.symbol);

        fs::write(
            repo.path().join("a.native"),
            native.replace("check x", "check y"),
        )
        .expect("edit declaration body");
        let changed = quoin_quire::formal_rules::extract(repo.path(), &model)
            .expect("extract changed")
            .remove(0);
        let changed_status = decide(
            &changed,
            &[(commit.clone(), approval.clone())],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("changed status");
        assert_eq!(changed_status.reason, Some("changed_since_approval"));

        fs::write(
            repo.path().join("a.native"),
            native.replace("rule P1", "rule Pre1"),
        )
        .expect("rename declaration");
        let renamed = quoin_quire::formal_rules::extract(repo.path(), &model)
            .expect("extract renamed")
            .remove(0);
        let renamed_status = decide(
            &renamed,
            &[(commit.clone(), approval.clone())],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("renamed status");
        assert_eq!(renamed_status.reason, Some("no_approval"));

        let both = "language qsl\nprofile core\n// formalizes: FR-001\nrule P1 {}\n// formalizes: FR-001\nrule P2 {}\n";
        fs::write(repo.path().join("a.native"), both).expect("two rules");
        let rules =
            quoin_quire::formal_rules::extract(repo.path(), &model).expect("extract two rules");
        let p2 = rules
            .iter()
            .find(|candidate| candidate.label == "P2")
            .expect("P2 rule");
        let p2_status = decide(
            p2,
            &[(commit.clone(), approval)],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("P1 approval does not transfer to P2");
        assert_eq!(p2_status.reason, Some("no_approval"));
    }

    #[trace("FR-030-AC-81")]
    #[test]
    fn a_rule_of_a_nested_project_is_not_a_rule_of_the_outer_project() {
        let model = model();
        let native = "language qsl\nprofile core\n// formalizes: FR-001\nrule P1 { check x }\n";
        let (repo, _) = commit_repo(native);
        for (path, content) in [
            (
                "example/spec/functional/FR-001.md",
                "---\nid: FR-001\n---\n",
            ),
            ("example/rules/b.native", native),
        ] {
            let target = repo.path().join(path);
            fs::create_dir_all(target.parent().expect("a parent")).expect("a folder");
            fs::write(target, content).expect("a fixture file");
        }
        git(repo.path(), &["add", "--all"]);
        git(repo.path(), &["commit", "-q", "-m", "nested project"]);

        for rules in [
            quoin_quire::formal_rules::extract(repo.path(), &model).expect("working tree"),
            revision_rules(repo.path(), "HEAD", &model).expect("revision"),
        ] {
            let symbols: Vec<&str> = rules.iter().map(|rule| rule.symbol.as_str()).collect();
            assert_eq!(symbols, ["qsl:a.native::P1"]);
        }
    }

    #[trace("FR-188-AC-14")]
    #[test]
    fn most_recent_valid_naming_commit_is_the_approval_of_record() {
        let model = model();
        let native = "language qsl\nprofile core\n// formalizes: FR-001\nrule P1 { check x }\n";
        let (repo, first) = commit_repo(native);
        let original = revision_rules(repo.path(), "HEAD", &model)
            .expect("extract initial HEAD")
            .remove(0);
        let first_approval = signature(&first, &original.symbol);
        fs::write(repo.path().join("unrelated.txt"), "new commit\n").expect("unrelated file");
        git(repo.path(), &["add", "unrelated.txt"]);
        git(
            repo.path(),
            &[
                "commit",
                "-q",
                "-m",
                "second approval",
                "-m",
                "Formal-rule: qsl:a.native::P1",
            ],
        );
        let second = git(repo.path(), &["rev-parse", "HEAD"]);
        let second_approval = signature(&second, &original.symbol);
        let current = revision_rules(repo.path(), "HEAD", &model)
            .expect("extract latest HEAD")
            .remove(0);

        let result = decide(
            &current,
            &[
                (second.clone(), second_approval),
                (first.clone(), first_approval),
            ],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("status decision");
        assert_eq!(
            result.approval,
            Some((second, "alice@example.invalid".to_owned()))
        );
    }

    #[trace("FR-188-AC-21", "FR-188-AC-22")]
    #[test]
    fn dirty_worktree_does_not_change_fixed_head_rule_bytes_or_repository_state() {
        let model = model();
        let native = "language qsl\nprofile core\n// formalizes: FR-001\n// é before declaration\nrule P1 { check x }\n";
        let (repo, commit) = commit_repo(native);
        let before_head = git(repo.path(), &["rev-parse", "HEAD"]);
        let before_status = git(repo.path(), &["status", "--porcelain"]);
        let original = revision_rules(repo.path(), "HEAD", &model)
            .expect("extract committed rule")
            .remove(0);
        assert!(original.declaration_range.start < original.declaration_range.end);
        assert_eq!(
            &original.source[original.source.len() - b"rule P1 { check x }\n".len()..],
            b"rule P1 { check x }\n"
        );

        fs::write(
            repo.path().join("a.native"),
            native.replace("check x", "check dirty"),
        )
        .expect("dirty the declaration in the worktree");
        let current = revision_rules(repo.path(), "HEAD", &model)
            .expect("extract fixed HEAD after worktree edit")
            .remove(0);
        assert_eq!(current, original);
        let result = decide(
            &current,
            &[(commit.clone(), signature(&commit, &current.symbol))],
            &DecisionContext {
                repo: repo.path(),
                model: &model,
            },
        )
        .expect("fixed HEAD remains approved");
        assert_eq!(result.state, "approved");
        assert_eq!(git(repo.path(), &["rev-parse", "HEAD"]), before_head);
        assert_ne!(git(repo.path(), &["status", "--porcelain"]), before_status);
    }

    /// FR-029-AC-22 and AC-20: the formal-rules declaration read behind
    /// `quoin assurance` refuses with `QQ-1022` before the absent-model check,
    /// including when every declaration was dropped and the model is empty.
    #[trace("FR-029-AC-22", "FR-029-AC-20")]
    #[test]
    fn the_assurance_declaration_read_refuses_a_dropped_declaration() {
        let manifests = [
            (
                "one",
                "name: drop-one\nversion: 0.1.0\ndescription: x\nartifact_types:\n  - name: FR\n\
                 traceability:\n  flow_rules:\n    - name: bad\n      subject: [nowhere]\n      \
                 match: [{path: [], field: id, present: true}]\n      check: c\n      rationale: r\n",
                "module=drop-one kind=flow_rule item=bad",
            ),
            (
                "all",
                "name: drop-all\nversion: 0.1.0\ndescription: x\nartifact_types:\n  - name: FR\n\
                 traceability:\n  required_relations: 5\n",
                "module=drop-all kind=traceability_section item=traceability",
            ),
        ];
        for (label, manifest, line) in manifests {
            let repo = tempfile::tempdir().expect("scope");
            fs::create_dir_all(repo.path().join("spec")).expect("spec");
            fs::write(repo.path().join("manifest.yaml"), manifest).expect("manifest");
            let refused = super::assurance_declarations(repo.path(), &[]).expect_err(label);
            let super::Failure::Refused(response) = refused else {
                panic!("{label}: expected the QQ-1022 refusal");
            };
            assert_eq!(response.outcome.code(), 2, "{label}");
            assert!(response.payload.is_null(), "{label}");
            let diagnostic = &response.diagnostics[0];
            assert_eq!(diagnostic.context["quire_code"], "QQ-1022", "{label}");
            assert_eq!(diagnostic.context["dropped_declarations"], line, "{label}");
        }
    }

    #[cfg(unix)]
    #[trace("FR-188-AC-18", "FR-188-AC-20")]
    #[test]
    fn verifier_refusals_keep_usage_and_unavailable_exit_classes_without_report() {
        let directory = tempfile::tempdir().expect("temporary verifier directory");
        let allowed = directory.path().join("allowed-signers");
        fs::write(&allowed, "fixture\n").expect("allowed signers");
        let repo = directory.path();
        let refusal = executable(
            directory.path(),
            "ea-invalid-allowed",
            "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_allowed_signers_invalid\",\"message\":\"bad allowed signers\"}'; printf '%s\\n' diagnostic >&2; exit 2",
        );
        let error = verify(&refusal, &allowed, repo, "HEAD", None)
            .expect_err("allowed-signers refusal is not a report");
        assert!(
            matches!(&error, super::StatusError::Invalid(_)),
            "allowed-signers refusal must retain its dedicated error class; got {}",
            match &error {
                super::StatusError::Invalid(message) | super::StatusError::Unavailable(message) => {
                    message
                }
            }
        );
        assert_eq!(error.outcome().code(), 2);
        assert!(
            error
                .to_string()
                .contains("signature_verify_allowed_signers_invalid")
        );
        let refusal = executable(
            directory.path(),
            "ea-other-refusal",
            "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_request_invalid\",\"message\":\"bad request\"}'; printf '%s\\n' diagnostic >&2; exit 2",
        );
        let error = verify(&refusal, &allowed, repo, "HEAD", None)
            .expect_err("other refusal is not a report");
        assert_eq!(error.outcome().code(), 3);
        assert!(
            error
                .to_string()
                .contains("signature_verify_request_invalid")
        );

        let missing = directory.path().join("missing-ea");
        let error = verify(&missing, &allowed, repo, "HEAD", None)
            .expect_err("missing executable is unavailable");
        assert_eq!(error.outcome().code(), 3);
    }

    #[trace("FR-188-AC-18", "FR-188-AC-23")]
    #[test]
    fn signature_request_omits_or_forwards_exact_gitsign_values() {
        let repo = Path::new("/repo");
        let allowed = Path::new("/allowed-signers");
        let without = signature_request(repo, "HEAD", allowed, None, false);
        assert!(without.get("gitsign").is_none());
        let gitsign = json!({
            "certificate_identity":"identity",
            "certificate_oidc_issuer":"issuer",
            "principal":"alice"
        });
        let with = signature_request(repo, "HEAD", allowed, Some(&gitsign), false);
        assert_eq!(with["gitsign"], gitsign);

        let partial = command()
            .try_get_matches_from([
                "formal-rules",
                "status",
                "--engineering-assurance",
                "/ea",
                "--allowed-signers",
                "/allowed",
                "--gitsign-certificate-identity",
                "identity",
            ])
            .expect("parser accepts individual optional flags for cross-validation");
        let error = run(&partial).expect_err("partial gitsign set is rejected");
        assert_eq!(error.outcome().code(), 2);

        let missing = command()
            .try_get_matches_from(["formal-rules", "status"])
            .expect("command parses before its own FR-188 validation");
        let error = run(&missing).expect_err("required trust flags are rejected");
        assert_eq!(error.outcome().code(), 2);
    }

    #[cfg(unix)]
    #[trace("FR-188-AC-17", "FR-188-AC-19", "FR-188-CON-2")]
    #[test]
    fn status_command_is_read_only_and_gate_ack_without_signature_is_not_approval() {
        let (repo, ea, allowed) = command_fixture();
        git(
            repo.path(),
            &[
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "Workflow gate acknowledged",
                "-m",
                "Gate-Acknowledged: formalize-requirement",
            ],
        );
        let head_before = git(repo.path(), &["log", "--format=%H"]);
        let status_before = git(repo.path(), &["status", "--porcelain"]);

        let response = run(&status_matches(repo.path(), &ea, &allowed)).expect("status report");
        let rendered = response.payload["rendered"].as_str().expect("JSON report");
        let report: Value = serde_json::from_str(rendered).expect("status JSON");
        assert_eq!(report["rules"][0]["state"], "draft");
        assert_eq!(report["rules"][0]["reason"], "no_approval");
        assert_eq!(git(repo.path(), &["log", "--format=%H"]), head_before);
        assert_eq!(git(repo.path(), &["status", "--porcelain"]), status_before);
    }

    #[cfg(unix)]
    #[trace("FR-188-CON-3")]
    #[test]
    fn status_verifies_only_commits_with_a_formal_rule_trailer() {
        let (repo, ea, allowed) = command_fixture();
        let symbol = formal_rule_symbol("a.native", "P1");
        git(
            repo.path(),
            &[
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "Formal rule approval",
                "-m",
                &format!("Formal-rule: {symbol}"),
            ],
        );
        let candidate = git(repo.path(), &["rev-parse", "HEAD"]);

        let capture = tempfile::tempdir().expect("verifier call capture");
        let calls = capture.path().join("calls");
        let result = signature(&candidate, &symbol);
        quoin_test_support::replace_script(
            &ea,
            executable_contents(&format!(
                "printf '%s\\n' invoked >> '{}'; cat >/dev/null; printf '%s\\n' '{}'; exit 0",
                calls.display(),
                result
            ))
            .as_bytes(),
        )
        .expect("replace verifier response script");
        git(
            repo.path(),
            &[
                "commit",
                "--allow-empty",
                "-q",
                "-m",
                "Workflow gate acknowledged",
                "-m",
                "Gate-Acknowledged: formalize-requirement",
            ],
        );

        let response = run(&status_matches(repo.path(), &ea, &allowed)).expect("status report");
        let rendered = response.payload["rendered"].as_str().expect("status JSON");
        let report: Value = serde_json::from_str(rendered).expect("status report JSON");

        assert_eq!(report["rules"][0]["state"], "approved");
        assert_eq!(
            report["rules"][0]["approval"]["commit"], candidate,
            "the candidate selected from the formal-rule trailer is verified"
        );
        assert_eq!(
            fs::read_to_string(calls)
                .expect("verifier invocation log")
                .lines()
                .count(),
            1,
            "the unrelated gate-acknowledgment commit is not sent to the verifier"
        );
    }

    /// Two candidate commits naming three rules, one of them twice.
    #[cfg(unix)]
    #[trace("NFR-039-M-1")]
    #[test]
    fn status_verifies_each_candidate_commit_once_however_many_rules_it_names() {
        let (repo, ea, allowed) = command_fixture();
        committed_sources(
            repo.path(),
            &[(
                "a.native",
                "language qsl\nprofile core\n// formalizes: FR-001-AC-1\nrule P1 { check x }\nrule P2 { check x }\nrule P3 { check x }\n",
            )],
        );
        let symbol = |label| formal_rule_symbol("a.native", label);
        let first = approve_symbols(
            repo.path(),
            &ea,
            &[symbol("P1"), symbol("P2"), symbol("P3")],
        );
        let second = approve_symbols(repo.path(), &ea, &[symbol("P1"), symbol("P2")]);
        let capture = tempfile::tempdir().expect("verifier call capture");
        let calls = capture.path().join("calls");
        let result = signature(&second, &symbol("P1"));
        quoin_test_support::replace_script(
            &ea,
            executable_contents(&format!(
                "cat >> '{}'; printf '\\n' >> '{}'; printf '%s\\n' '{result}'; exit 0",
                calls.display(),
                calls.display()
            ))
            .as_bytes(),
        )
        .expect("replace verifier script with a counting stand-in");

        run(&status_matches(repo.path(), &ea, &allowed)).expect("status report");

        let requests = fs::read_to_string(calls).expect("verifier requests");
        assert_eq!(
            requests.matches(super::REQUEST_PROTOCOL).count(),
            2,
            "{requests}"
        );
        for commit in [first, second] {
            assert_eq!(requests.matches(&commit).count(), 1, "{requests}");
        }
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-2")]
    #[test]
    fn select_out_writes_an_empty_selection_when_no_rule_is_approved() {
        let (repo, ea, allowed) = command_fixture();
        let output = repo.path().join("selection.json");

        let (report, selection) = run_with_selection(repo.path(), &ea, &allowed, &output);

        assert_eq!(report["rules"][0]["state"], "draft");
        assert_eq!(selection["spans"], json!([]));
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-3")]
    #[test]
    fn select_out_excludes_a_declaration_changed_after_approval() {
        let (repo, ea, allowed) = command_fixture();
        let symbol = formal_rule_symbol("a.native", "P1");
        let approval = approve_symbols(repo.path(), &ea, &[symbol]);
        fs::write(
            repo.path().join("a.native"),
            "language qsl\nprofile core\n// formalizes: FR-001-AC-1\nrule P1 { check y }\n",
        )
        .expect("edit the approved declaration");
        git(repo.path(), &["add", "a.native"]);
        git(
            repo.path(),
            &["commit", "-q", "-m", "edit approved declaration"],
        );
        assert_ne!(git(repo.path(), &["rev-parse", "HEAD"]), approval);
        let output = repo.path().join("selection.json");

        let (report, selection) = run_with_selection(repo.path(), &ea, &allowed, &output);

        assert_eq!(report["rules"][0]["state"], "draft");
        assert_eq!(report["rules"][0]["reason"], "changed_since_approval");
        assert_eq!(selection["spans"], json!([]));
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-4")]
    #[test]
    fn select_out_offsets_are_utf8_bytes_after_multibyte_source() {
        let (repo, ea, allowed) = command_fixture();
        let source = "language qsl\nprofile core\n// café before declaration\n// formalizes: FR-001-AC-4\nrule P1 { check x }\n";
        committed_sources(repo.path(), &[("rules/é.native", source)]);
        let symbol = formal_rule_symbol("rules/é.native", "P1");
        approve_symbols(repo.path(), &ea, &[symbol]);
        let output = repo.path().join("selection.json");

        let (report, selection) = run_with_selection(repo.path(), &ea, &allowed, &output);

        let span = &selection["spans"][0];
        let start = usize::try_from(span["start"].as_u64().expect("start offset"))
            .expect("start fits usize");
        let end =
            usize::try_from(span["end"].as_u64().expect("end offset")).expect("end fits usize");
        let rule = report["rules"]
            .as_array()
            .expect("status rules")
            .iter()
            .find(|rule| rule["state"] == "approved")
            .expect("approved status row");
        assert_eq!(span["identity"], "rules/é.native");
        assert_eq!(span["start"], rule["declaration_range"]["start"]);
        assert_eq!(span["end"], rule["declaration_range"]["end"]);
        assert_eq!(&source.as_bytes()[start..end], b"rule P1 { check x }");
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-5")]
    #[test]
    fn select_out_orders_paths_by_utf8_bytes() {
        let (repo, ea, allowed) = command_fixture();
        let source = |id: &str, label: &str| {
            format!("language qsl\nprofile core\n// formalizes: {id}\nrule {label} {{ check x }}\n")
        };
        let e_source = source("FR-003-AC-1", "E");
        let z_source = source("FR-002-AC-1", "Z");
        let b_source = source("FR-001-AC-1", "B");
        committed_sources(
            repo.path(),
            &[
                ("rules/é.native", &e_source),
                ("rules/z.native", &z_source),
                ("rules/b.native", &b_source),
            ],
        );
        let symbols = [
            formal_rule_symbol("rules/é.native", "E"),
            formal_rule_symbol("rules/z.native", "Z"),
            formal_rule_symbol("rules/b.native", "B"),
        ];
        approve_symbols(repo.path(), &ea, &symbols);
        let output = repo.path().join("selection.json");

        let (_, selection) = run_with_selection(repo.path(), &ea, &allowed, &output);

        let identities = selection["spans"]
            .as_array()
            .expect("selection spans")
            .iter()
            .map(|span| span["identity"].as_str().expect("span identity"))
            .collect::<Vec<_>>();
        assert_eq!(
            identities,
            ["rules/b.native", "rules/z.native", "rules/é.native"]
        );
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-6")]
    #[test]
    fn select_out_orders_declarations_in_one_file_by_start_offset() {
        let (repo, ea, allowed) = command_fixture();
        let source = "language qsl\nprofile core\n// formalizes: FR-001-AC-6\nrule Zed { check x }\n// formalizes: FR-002-AC-6\nrule Alpha { check y }\n";
        committed_sources(repo.path(), &[("rules/same.native", source)]);
        let symbols = [
            formal_rule_symbol("rules/same.native", "Zed"),
            formal_rule_symbol("rules/same.native", "Alpha"),
        ];
        approve_symbols(repo.path(), &ea, &symbols);
        let output = repo.path().join("selection.json");

        let (_, selection) = run_with_selection(repo.path(), &ea, &allowed, &output);

        let spans = selection["spans"].as_array().expect("selection spans");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0]["identity"], "rules/same.native");
        assert_eq!(spans[1]["identity"], "rules/same.native");
        assert!(
            spans[0]["start"].as_u64().expect("first offset")
                < spans[1]["start"].as_u64().expect("second offset")
        );
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-7")]
    #[test]
    fn relative_select_out_is_refused_before_repository_access() {
        let (repo, ea, allowed) = command_fixture();
        let relative = format!("relative-selection-{}.json", std::process::id());
        let missing_repo = repo.path().join("does-not-exist");
        let matches = status_matches_with_select_out(
            &missing_repo,
            &ea,
            &allowed,
            Some(Path::new(&relative)),
        );

        let error = run(&matches).expect_err("relative selection path is refused");

        assert_eq!(error.outcome().code(), 2);
        assert!(error.to_string().contains("--select-out must be"));
        assert!(!Path::new(&relative).exists());
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-8")]
    #[test]
    fn select_out_removes_existing_file_when_status_exits_two() {
        let (repo, ea, allowed) = command_fixture();
        let symbol = formal_rule_symbol("a.native", "P1");
        approve_symbols(repo.path(), &ea, &[symbol]);
        quoin_test_support::replace_script(
            &ea,
            executable_contents(
                "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_allowed_signers_invalid\",\"message\":\"bad signers\"}'; exit 2",
            )
            .as_bytes(),
        )
        .expect("replace refusal verifier script");
        let output = repo.path().join("selection.json");
        fs::write(&output, b"stale selection").expect("stale selection file");

        let error = run(&status_matches_with_select_out(
            repo.path(),
            &ea,
            &allowed,
            Some(&output),
        ))
        .expect_err("FR-188 invalid refusal must not leave a stale selection");

        assert_eq!(error.outcome().code(), 2, "{error}");
        assert!(!output.exists());
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-9")]
    #[test]
    fn select_out_removes_existing_file_when_status_exits_three() {
        let (repo, ea, allowed) = command_fixture();
        let symbol = formal_rule_symbol("a.native", "P1");
        approve_symbols(repo.path(), &ea, &[symbol]);
        quoin_test_support::replace_script(
            &ea,
            executable_contents(
                "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_request_invalid\",\"message\":\"bad request\"}'; exit 2",
            )
            .as_bytes(),
        )
        .expect("replace refusal verifier script");
        let output = repo.path().join("selection.json");
        fs::write(&output, b"stale selection").expect("stale selection file");

        let error = run(&status_matches_with_select_out(
            repo.path(),
            &ea,
            &allowed,
            Some(&output),
        ))
        .expect_err("FR-188 unavailable refusal must not leave a stale selection");

        assert_eq!(error.outcome().code(), 3);
        assert!(!output.exists());
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-10")]
    #[test]
    fn select_out_missing_directory_fails_without_partial_files() {
        let (repo, ea, allowed) = command_fixture();
        let parent = repo.path().join("missing-directory");
        let output = parent.join("selection.json");

        let error = run(&status_matches_with_select_out(
            repo.path(),
            &ea,
            &allowed,
            Some(&output),
        ))
        .expect_err("missing output directory must fail");

        assert_eq!(error.outcome().code(), 2);
        assert!(!output.exists());
        assert!(!parent.exists());
    }

    /// A lowering budget that no fixture reaches.
    fn unbounded_lowering() -> (filament_exact::Bounds, filament_exact::StorageBudget) {
        let limits = filament_exact::ValueLimits {
            integer_bits: u64::MAX,
            decimal_digits: u64::MAX,
            scale_expansion: u64::MAX,
            text_input_bytes: u64::MAX,
            text_scalars: u64::MAX,
            normalized_scalars: u64::MAX,
            unit_edges: u64::MAX,
            value_occurrences: u64::MAX,
        };
        (
            filament_exact::Bounds::new(limits, filament_exact::Cancel::new()),
            filament_exact::StorageBudget::new(filament_exact::StorageClass::Workspace, u64::MAX),
        )
    }

    /// The pinned consumer fixture has the same semantic graph. Bind its selected claim and
    /// reached expression to the exact source span Quoin just emitted, and write the
    /// lowered package to `package_path`.
    #[cfg(unix)]
    fn write_consumer_package(package_path: &std::path::Path, start: u64, end: u64) {
        let mut package: Value = serde_json::from_slice(include_bytes!(
            "../../quoin-cli/tests/fixtures/formal-rules/checked-package-v2-success.json"
        ))
        .expect("checked package fixture");
        let mut approved_claim_region = None;
        for entry in package["source_map"].as_array_mut().expect("source map") {
            let path = entry["node_id"]["path"][0]
                .as_str()
                .expect("source map node path")
                .to_owned();
            if path == "claim/approved" || path == "value/literal" {
                for region in entry["regions"].as_array_mut().expect("source regions") {
                    region["source"]["authority"] = json!("quoin");
                    region["source"]["identity"] = json!("approved/rule.native");
                    if path == "value/literal" {
                        region["start"] = json!(start);
                        region["end"] = json!(start + 1);
                    } else {
                        region["start"] = json!(start + 1);
                        region["end"] = json!(end);
                        approved_claim_region = Some(region.clone());
                    }
                }
            }
        }
        let approved_claim_name = package["claim_names"]
            .as_array_mut()
            .expect("claim names")
            .iter_mut()
            .find(|row| row["declaration"]["path"][0] == "claim/approved")
            .expect("approved claim name");
        approved_claim_name["declaration_region"] =
            approved_claim_region.expect("approved claim source region");
        for source in package["lock"]["sources"]
            .as_array_mut()
            .expect("locked sources")
        {
            if source["identity"] == "approved/rule.native" {
                source["authority"] = json!("quoin");
            }
        }
        let package_bytes = serde_json::to_vec(&package).expect("serialize checked package");
        let mut evidence = filament_contract_model::CheckedPackageEvidence::default();
        evidence.support_feature("filament.value.complete/v1");
        let checked = match filament_contract_model::CheckedPackageV2::read(
            &package_bytes,
            filament_contract_model::CheckedPackageReadLimits::bounded(),
            &evidence,
        ) {
            filament_contract_model::CheckedPackageV2ReadResult::Admitted(package) => *package,
            other => panic!("checked package fixture refused: {other:?}"),
        };
        let selected_claim: filament_contract_model::CheckedNodeId =
            serde_json::from_value(json!({
                "package": "test/formal-rules",
                "path": ["claim/approved"],
                "ordinal": 0
            }))
            .expect("selected claim id");
        let (bounds, storage) = unbounded_lowering();
        let lowered = checked
            .lower(
                &[selected_claim],
                &filament_contract_model::CompleteLoweringProfileV2 {
                    reference: filament_contract_model::LoweringProfileRef {
                        authority: "filament-analyze".into(),
                        identity: "fr190-consumer-test".into(),
                    },
                    required_source_selections: Vec::new(),
                    supported_tags: filament_contract_model::CheckedNodeTag::ALL
                        .iter()
                        .copied()
                        .collect(),
                    require_bounds: true,
                },
                &bounds,
                &storage,
            )
            .expect("claim lowers");
        fs::write(
            package_path,
            lowered
                .package
                .canonical_bytes()
                .expect("lowered package bytes"),
        )
        .expect("write checked package");
    }

    #[cfg(unix)]
    #[trace("FR-190-AC-11")]
    #[test]
    fn select_out_document_is_accepted_by_run_package_consumer() {
        let (repo, ea, allowed) = command_fixture();
        let source =
            "language qsl\nprofile core\n// formalizes: FR-001-AC-1\nrule P1 { check x }\n";
        committed_sources(repo.path(), &[("approved/rule.native", source)]);
        let symbol = formal_rule_symbol("approved/rule.native", "P1");
        approve_symbols(repo.path(), &ea, &[symbol]);
        let selection_path = repo.path().join("selection.json");

        let (report, selection) = run_with_selection(repo.path(), &ea, &allowed, &selection_path);
        let approved = report["rules"]
            .as_array()
            .expect("status rules")
            .iter()
            .find(|rule| rule["state"] == "approved")
            .expect("approved rule");
        let start = approved["declaration_range"]["start"]
            .as_u64()
            .expect("declaration start");
        let end = approved["declaration_range"]["end"]
            .as_u64()
            .expect("declaration end");
        assert_eq!(selection["spans"].as_array().expect("spans").len(), 1);
        assert_eq!(selection["spans"][0]["identity"], "approved/rule.native");
        assert_eq!(selection["spans"][0]["start"], start);
        assert_eq!(selection["spans"][0]["end"], end);

        let package_path = repo.path().join("checked-package.json");
        write_consumer_package(&package_path, start, end);
        let output_path = repo.path().join("consumer-report.json");
        let false_path = fs::canonicalize("/usr/bin/false").expect("system false executable");
        let false_path = false_path.to_str().expect("system false path is UTF-8");
        let arguments = [
            "--package",
            package_path.to_str().expect("package path"),
            "--output",
            output_path.to_str().expect("output path"),
            "--z3",
            false_path,
            "--cvc5",
            false_path,
            "--producer-execute",
            false_path,
            "--select",
            selection_path.to_str().expect("selection path"),
        ]
        .into_iter()
        .map(std::ffi::OsString::from);
        let command = filament_analyze::parse_run_package_arguments(arguments)
            .expect("run-package arguments accept the selection option");
        let filament_analyze::RunPackageCommand::Run(arguments) = command else {
            panic!("expected run-package command");
        };

        let error = filament_analyze::run_package(&arguments)
            .expect_err("stub solvers stop after the consumer accepts the selection");
        assert_eq!(error.class(), filament_analyze::EXIT_FAILURE, "{error}");
        assert!(!error.message().contains("--select"), "{error}");
    }

    #[cfg(unix)]
    #[trace("FR-188-AC-20")]
    #[test]
    fn signature_verify_refusals_return_no_report_with_the_contract_exit_code() {
        const CHILD: &str = "QUOIN_FORMAL_RULE_REFUSAL_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let ix_home = tempfile::tempdir().expect("isolated IX_HOME");
            let output = Command::new(std::env::current_exe().expect("test binary path"))
                .args([
                    "--exact",
                    "formal_rules::tests::signature_verify_refusals_return_no_report_with_the_contract_exit_code",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("IX_HOME", ix_home.path())
                .env("HOME", ix_home.path())
                .output()
                .expect("run refusal test with isolated home");
            assert!(
                output.status.success(),
                "isolated refusal test failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }

        let (repo, ea, allowed) = command_fixture();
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

        quoin_test_support::replace_script(
            &ea,
            executable_contents(
                "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_allowed_signers_invalid\",\"message\":\"bad allowed signers\"}'; printf '%s\\n' diagnostic >&2; exit 2",
            )
            .as_bytes(),
        )
        .expect("replace allowed-signers refusal script");
        let error = run(&status_matches(repo.path(), &ea, &allowed))
            .expect_err("allowed-signers refusal must not produce a report");
        assert_eq!(error.outcome().code(), 2);
        assert!(
            error
                .to_string()
                .contains("signature_verify_allowed_signers_invalid")
        );

        quoin_test_support::replace_script(
            &ea,
            executable_contents(
                "printf '%s\\n' '{\"protocol\":\"engineering-assurance.error/v1\",\"code\":\"signature_verify_request_invalid\",\"message\":\"bad request\"}'; printf '%s\\n' diagnostic >&2; exit 2",
            )
            .as_bytes(),
        )
        .expect("replace request refusal script");
        let error = run(&status_matches(repo.path(), &ea, &allowed))
            .expect_err("other refusal must not produce a report");
        assert_eq!(error.outcome().code(), 3);
        assert!(
            error
                .to_string()
                .contains("signature_verify_request_invalid")
        );
    }

    /// A verifier that reports no version yields no report: the version in the
    /// report is the evidence of what verified it.
    #[trace("FR-188-AC-24")]
    #[test]
    fn a_verifier_that_reports_no_version_is_unavailable() {
        let dir = tempfile::tempdir().expect("directory");
        for (index, line) in [
            "",
            "engineering-assurance",
            "something-else 1.0.0",
            "engineering-assurance 1.0.0 extra",
        ]
        .into_iter()
        .enumerate()
        {
            let ea = dir.path().join(format!("ea-{index}"));
            quoin_test_support::write_script(&ea, format!("#!/bin/sh\necho '{line}'\n").as_bytes())
                .expect("publish version script fixture");
            assert!(
                matches!(
                    super::tool_version(&ea),
                    Err(super::StatusError::Unavailable(_))
                ),
                "{line:?} was accepted as a version"
            );
        }
        let healthy = executable(dir.path(), "healthy", "exit 0");
        assert_eq!(
            super::tool_version(&healthy).ok().as_deref(),
            Some("0.0.0-test")
        );
    }

    /// Only the status path asks for trailers; the evidence path's request is
    /// unchanged so a verifier that predates `trailer_keys` still serves it.
    #[trace("FR-188-AC-25")]
    #[test]
    fn only_the_status_request_carries_trailer_keys() {
        let (repo, allowed) = (Path::new("/repo"), Path::new("/allowed"));
        let with = signature_request(repo, "HEAD", allowed, None, true);
        assert_eq!(with["trailer_keys"], json!(["Formal-rule"]));
        assert!(
            signature_request(repo, "HEAD", allowed, None, false)
                .get("trailer_keys")
                .is_none()
        );
    }
}
