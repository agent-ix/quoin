// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin evidence request-signature`: write the Signet request for one
//! Inspection attestation, and show what the signature will cover (FR-116,
//! **Signature request**). It signs nothing and admits nobody.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgMatches, Command};
use ix_signet::acceptance::{ReceiverClock, SystemClock};
use ix_signet::enrollment::PublicEnrollment;
use ix_signet::statement::{PROTOCOL_VERSION, Profile, Request, Statement, StatementFields};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_evidence::qualify::manual::{
    INSPECTION_METHOD, SIGNED_INSPECTION_PROTOCOL, SignedInspection,
};
use quoin_store::trusted_git::holds;

use super::{repo_arg, required};
use crate::analysis_evidence::{measured_head, protected_commit};
use crate::manual_acts::{
    INSPECTIONS_DIR, held, is_ancestor, material_unchanged, relative, signed_inspection, stated,
};
use crate::signed_response::Expected;

const ABOUT: &str = "Write the Signet request to sign an inspection attestation";
const LONG_ABOUT: &str = "Write the Signet request to sign an inspection attestation.

Reads a committed quoin.inspection-attestation/v2 file, shows everything that the signature will cover and writes a request for `signet sign`. It signs nothing. Commit the response beside the attestation as <file>.signet.

It refuses an attestation that `quoin matrix` would not accept with a valid response: commit the file first, and merge the inspected material to the protected branch before that. It asks GitHub for the protected branch through `gh`.";

/// The command and its options.
#[must_use]
pub fn command() -> Command {
    let argument = |name: &'static str, value: &'static str, help: &'static str| {
        Arg::new(name)
            .long(name)
            .value_name(value)
            .help(help)
            .required(true)
    };
    Command::new("request-signature")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .arg(repo_arg().help("Repository root."))
        .arg(argument(
            "attestation",
            "FILE",
            "Path in the repository: spec/evidence/inspections/<name>.json.",
        ))
        .arg(argument(
            "github-repository",
            "OWNER/NAME",
            "Repository the attestation belongs to.",
        ))
        .arg(
            Arg::new("base-branch")
                .long("base-branch")
                .value_name("BRANCH")
                .default_value("main")
                .help("Protected default branch that holds the inspected revision."),
        )
        .arg(argument(
            "signer",
            "FILE",
            "Signet public enrollment of the person who signs, from `signet trust export`.",
        ))
        .arg(argument(
            "output",
            "FILE",
            "New file for the request. An existing file is refused.",
        ))
}

/// Check the attestation, write the request and show what it covers.
///
/// # Errors
///
/// When the attestation could not be admitted, the enrollment cannot be read or
/// the output exists.
#[implements("FR-116-AC-36")]
pub fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = canonical(&required(arguments, "repo")?)?;
    let repository = required(arguments, "github-repository")?;
    let branch = required(arguments, "base-branch")?;
    let output = PathBuf::from(required(arguments, "output")?);
    let signer = required(arguments, "signer")?;
    let signer = std::fs::read(&signer)
        .map_err(|error| format!("--signer {signer}: {error}"))
        .and_then(|bytes| {
            PublicEnrollment::decode(&bytes)
                .map_err(|error| format!("--signer {signer} is not a Signet enrollment: {error}"))
        })?;
    outside_store(&repo, &output)?;
    let protected = protected_commit(&repo, &repository, &branch)?;
    let subject = Subject::read(
        &repo,
        &required(arguments, "attestation")?,
        &repository,
        (&branch, &protected),
    )?;
    let (request, fits_helper) = subject.request(&signer, &SystemClock)?;
    let mut text = serde_json::to_vec_pretty(&request).map_err(|error| error.to_string())?;
    text.push(b'\n');
    write_new(&output, &text)?;
    let mut rendered = subject.shown();
    if !fits_helper {
        rendered.push_str(
            "warning: the obligation and the file name do not fit the 64 characters a signing helper shows; the full text is signed instead\n",
        );
    }
    let _ = write!(rendered, "wrote {}", output.display());
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}

fn canonical(repo: &str) -> Result<String, String> {
    Path::new(repo)
        .canonicalize()
        .map_err(|error| format!("repository is unavailable: {error}"))?
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "repository path is not UTF-8".to_owned())
}

/// A request among the records would be read as one of them.
fn outside_store(repo: &str, output: &Path) -> Result<(), String> {
    let parent = match output.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("--output {}: {error}", output.display()))?;
    if parent.starts_with(Path::new(repo).join("spec/evidence")) {
        return Err(format!(
            "--output {} is in the evidence store; choose a place outside it",
            output.display()
        ));
    }
    Ok(())
}

/// Create the file with its whole content, replacing nothing.
fn write_new(output: &Path, text: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!("{} already exists", output.display())
            } else {
                format!("--output {}: {error}", output.display())
            }
        })?;
    file.write_all(text)
        .map_err(|error| format!("--output {}: {error}", output.display()))
}

/// One attestation that a valid response would admit.
struct Subject {
    record: SignedInspection,
    expected: Expected,
}

impl Subject {
    /// Read the committed attestation and refuse what the store reader would not
    /// admit, before anybody signs. `protected` is the default branch and its
    /// commit.
    #[implements("FR-116-AC-36")]
    fn read(
        repo: &str,
        file: &str,
        repository: &str,
        protected: (&str, &str),
    ) -> Result<Self, String> {
        let named = file
            .strip_prefix(INSPECTIONS_DIR)
            .and_then(|name| name.strip_prefix('/'))
            .and_then(|name| name.strip_suffix(".json"))
            .is_some_and(|name| !name.is_empty() && !name.contains('/'));
        if !named || !relative(file) {
            return Err(format!(
                "--attestation is not {INSPECTIONS_DIR}/<name>.json"
            ));
        }
        let head = measured_head(repo).ok_or("the repository has no checked-out commit")?;
        let bytes = held(repo, &head, file)?
            .filter(|bytes| holds(Path::new(repo), file, bytes))
            .ok_or_else(|| {
                format!("{file} is not committed at HEAD with these bytes; commit it first")
            })?;
        let (protocol, value) = stated(file, &bytes)?;
        if protocol != SIGNED_INSPECTION_PROTOCOL {
            return Err(format!("{file} is not a {SIGNED_INSPECTION_PROTOCOL} file"));
        }
        let record = signed_inspection(file, value)?;
        let target = record
            .target()
            .filter(|target| !target.questions.is_empty() && !target.material.is_empty())
            .ok_or_else(|| format!("{file} records no question or no examined material"))?;
        let expected = Expected::of(file, &bytes, target, repository)?;
        let revision = &record.performed_revision;
        let (branch, protected) = protected;
        if !is_ancestor(repo, revision, protected) {
            return Err(format!(
                "the performed revision {revision:?} is not in the history of the protected branch {branch}; merge the material first and state that commit"
            ));
        }
        if !is_ancestor(repo, revision, &head) {
            return Err(format!(
                "the performed revision {revision:?} is not in the history of HEAD"
            ));
        }
        if material_unchanged(repo, revision, &head, &target.material) != Some(true) {
            return Err(format!(
                "the material of {file} is not the same at {revision}, at HEAD and in the checkout"
            ));
        }
        Ok(Self { record, expected })
    }

    /// The request, and whether its text fits what a signing helper shows.
    #[implements("FR-116-AC-36")]
    fn request(
        &self,
        signer: &PublicEnrollment,
        clock: &dyn ReceiverClock,
    ) -> Result<(Request, bool), String> {
        let cannot =
            |error: ix_signet::Error| format!("cannot form the signature request: {error}");
        let digits = self
            .expected
            .subject_digest
            .trim_start_matches("sha256:")
            .chars()
            .take(16)
            .collect::<String>();
        let statement = Statement::try_from(StatementFields {
            version: PROTOCOL_VERSION,
            purpose: self.expected.purpose.clone(),
            audience: self.expected.audience.clone(),
            subject_digest: self.expected.subject_digest.clone(),
            principal: signer.principal().to_owned(),
            signers: signer.signers(),
            request_id: format!("quoin-{digits}"),
            nonce: None,
            issued_at: clock.now().map_err(cannot)?,
            expires_at: None,
        })
        .map_err(cannot)?;
        // Signet refuses the short text when it does not fit.
        if let Ok(request) = Request::new(statement.clone(), Profile::Summary64V2) {
            return Ok((request, true));
        }
        Request::new(statement, Profile::FullV2)
            .map(|request| (request, false))
            .map_err(cannot)
    }

    /// What the signature covers, one fact a line. The attestation is a file that
    /// anybody could write, so each text is quoted and its control and invisible
    /// characters are escaped: none can hide or forge a line on a terminal.
    #[implements("FR-116-AC-36")]
    fn shown(&self) -> String {
        let record = &self.record;
        let mut lines = String::new();
        if let Some(target) = record.target() {
            let _ = writeln!(lines, "obligation: {:?}", target.target.id);
            let _ = writeln!(lines, "document: {:?}", target.target.document);
            let _ = writeln!(lines, "method: {INSPECTION_METHOD}");
            let _ = writeln!(lines, "result: {}", target.result().as_str());
            let _ = writeln!(lines, "performed revision: {}", record.performed_revision);
            let _ = writeln!(lines, "procedure: {:?}", record.procedure);
            for path in &target.material {
                let _ = writeln!(lines, "material: {path:?}");
            }
            for question in &target.questions {
                let _ = writeln!(
                    lines,
                    "question {:?}: {:?}\n  finding: {}\n  note: {:?}",
                    question.id,
                    question.text,
                    question.finding.as_str(),
                    question.note
                );
            }
        }
        let _ = writeln!(lines, "digest: {}", self.expected.subject_digest);
        lines
    }
}
