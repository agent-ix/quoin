// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Sign an exported submission package and verify it (FR-263).
//!
//! `quoin dossier export --submission` writes one bundle file. The releases
//! and approvals behind it are signed, but the bundle itself was not, so a
//! reader could not check that the file they received is the one that was
//! produced. Here a person signs a manifest of the bundle with their own
//! OpenSSH key, the same signature format approval and release tags use, and
//! anyone holding the bundle, the manifest, its signature and the signer list
//! can verify it.
//!
//! The manifest names the bundle's SHA-256, the commit it was exported from,
//! the submission profile's blob at that commit, and every client-supplied
//! item the package index left unconfirmed together with the ones the signer
//! accepted. Signing refuses while an unconfirmed item is not accepted by
//! name. Signing time is the signer's own claim; no trusted time is added.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The manifest schema and its major version.
pub const SCHEMA: &str = "quoin.submission-signature/v1";

/// The OpenSSH signature namespace, so a signature made for this purpose
/// cannot be replayed as a git or approval signature, nor one of those as
/// this.
pub const NAMESPACE: &str = "quoin-submission-package@agent-ix";

/// The largest bundle hashed, in bytes.
pub const MAX_BUNDLE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// What the signature covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Always [`SCHEMA`].
    pub schema: String,
    /// The bundle file.
    pub bundle: FileDigest,
    /// The full commit id the bundle was exported from.
    pub source_commit: String,
    /// The submission profile at that commit.
    pub profile: ProfileRevision,
    /// The client-supplied items the package index left unconfirmed.
    pub unconfirmed_items: Vec<Item>,
    /// The unconfirmed items the signer accepted by name.
    pub accepted_items: Vec<Item>,
    /// The principal the signer names, as their signer-list entry has it.
    pub signer: String,
}

/// A file's name, size and SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileDigest {
    /// The file name, without its directory.
    pub name: String,
    /// The size in bytes.
    pub bytes: u64,
    /// The SHA-256 in lowercase hex.
    pub sha256: String,
}

/// The submission profile the bundle was built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRevision {
    /// The profile's path in the repository.
    pub path: String,
    /// The git blob id at the source commit.
    pub blob: String,
    /// The SHA-256 of the profile's bytes at the source commit.
    pub sha256: String,
}

/// One client-supplied item of a section.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// The section id.
    pub section: String,
    /// The item id.
    pub item: String,
}

/// What `sign` is given.
#[derive(Debug, Clone)]
pub struct SignRequest<'a> {
    /// The checkout the bundle was exported from.
    pub repo: &'a Path,
    /// The bundle file.
    pub bundle: &'a Path,
    /// The revision the bundle was exported from.
    pub source_rev: &'a str,
    /// The profile's path in the repository.
    pub profile: &'a str,
    /// The `quoin dossier check --submission ... --json` report, as text.
    pub report: &'a str,
    /// Unconfirmed items the signer accepts, as `section:item`.
    pub accept: &'a [String],
    /// The signer's principal.
    pub signer: &'a str,
    /// The signer's private key file, or the public key of a key held by an
    /// agent or a security key.
    pub key: &'a Path,
}

/// The files `sign` wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signed {
    /// The manifest, beside the bundle.
    pub manifest: PathBuf,
    /// The OpenSSH signature of the manifest.
    pub signature: PathBuf,
    /// The manifest as written.
    pub content: Manifest,
}

/// The result of `verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verification {
    /// `verified` when the signature verifies for the signer and the bundle
    /// is unchanged; otherwise `not_verified`.
    pub status: String,
    /// The manifest read.
    pub manifest: Manifest,
    /// Whether OpenSSH accepted the signature for the manifest's signer under
    /// the signer list.
    pub signature_valid: bool,
    /// What OpenSSH reported, trimmed.
    pub signature_detail: String,
    /// Files whose digest differs from the manifest: `bundle`, and `profile`
    /// when a checkout was given and the profile blob differs at the commit.
    pub changed: Vec<String>,
}

/// Why signing or verification gave no answer.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SignError {
    /// An input could not be read or does not have the expected shape.
    #[error("{0}")]
    BadInput(String),
    /// The package index leaves client-supplied items unconfirmed that the
    /// signer did not accept.
    #[error("unconfirmed client-supplied items not accepted: {0}")]
    Unconfirmed(String),
    /// The manifest or signature already exists.
    #[error("{0} already exists")]
    Exists(String),
    /// `ssh-keygen` could not sign.
    #[error("ssh-keygen could not sign: {0}")]
    Signing(String),
}

impl SignError {
    /// The stable diagnostic code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadInput(_) => "sign.bad_input",
            Self::Unconfirmed(_) => "sign.unconfirmed_items",
            Self::Exists(_) => "sign.exists",
            Self::Signing(_) => "sign.ssh_keygen_failed",
        }
    }
}

/// The manifest and signature paths for a bundle.
#[must_use]
pub fn paths_for(bundle: &Path) -> (PathBuf, PathBuf) {
    let mut manifest = bundle.as_os_str().to_owned();
    manifest.push(".signature.json");
    let manifest = PathBuf::from(manifest);
    let mut signature = manifest.as_os_str().to_owned();
    signature.push(".sig");
    (manifest, PathBuf::from(signature))
}

/// The unconfirmed client-supplied items a `dossier check --json` report
/// lists: every `client_item_unconfirmed` gap of the `submission-package`
/// document (or of a document whose id starts with `DOS-PKG`), as
/// `{section: subject, item}` with the item id read from the gap's detail.
///
/// # Errors
///
/// [`SignError::BadInput`] when the report is not a JSON object with a
/// `documents` list, or holds no submission package document.
#[implements("FR-263")]
pub fn unconfirmed_items(report: &str) -> Result<Vec<Item>, SignError> {
    let bad = |detail: &str| SignError::BadInput(format!("report: {detail}"));
    let value: Value = serde_json::from_str(report).map_err(|error| bad(&error.to_string()))?;
    let documents = value
        .get("documents")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("no documents list"))?;
    let package = documents
        .iter()
        .find(|document| {
            document.get("kind").and_then(Value::as_str) == Some("submission-package")
                || document
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.starts_with("DOS-PKG"))
        })
        .ok_or_else(|| bad("no submission package document"))?;
    let mut items = package
        .get("gaps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|gap| {
            gap.get("gap_kind").and_then(Value::as_str) == Some("client_item_unconfirmed")
        })
        .map(|gap| {
            let text = |key: &str| gap.get(key).and_then(Value::as_str).unwrap_or_default();
            let item = text("detail")
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            Item {
                section: text("subject").to_owned(),
                item,
            }
        })
        .collect::<Vec<_>>();
    items.sort();
    items.dedup();
    Ok(items)
}

fn sha256_file(path: &Path) -> Result<FileDigest, SignError> {
    let bad = |detail: String| SignError::BadInput(format!("{}: {detail}", path.display()));
    let size = std::fs::metadata(path)
        .map_err(|error| bad(error.to_string()))?
        .len();
    if size > MAX_BUNDLE_BYTES {
        return Err(bad(format!("over {MAX_BUNDLE_BYTES} bytes")));
    }
    let bytes = std::fs::read(path).map_err(|error| bad(error.to_string()))?;
    Ok(FileDigest {
        name: path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
        bytes: size,
        sha256: hex(&Sha256::digest(&bytes)),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn resolve(repo: &Path, revision: &str) -> Result<String, SignError> {
    let unknown =
        || SignError::BadInput(format!("revision {revision} does not resolve to a commit"));
    if revision.starts_with('-') {
        return Err(unknown());
    }
    let output = quoin_store::trusted_git::read(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{revision}^{{commit}}"),
        ],
    )
    .ok_or_else(unknown)?;
    let id = String::from_utf8(output).map_err(|_| unknown())?;
    Ok(id.trim().to_ascii_lowercase())
}

/// The profile's blob id and SHA-256 at `commit`.
fn profile_at(repo: &Path, commit: &str, path: &str) -> Result<ProfileRevision, SignError> {
    let missing = || SignError::BadInput(format!("profile {path} is not in commit {commit}"));
    if path.starts_with('-') || path.starts_with('/') {
        return Err(missing());
    }
    let object = format!("{commit}:{path}");
    let blob = quoin_store::trusted_git::read(repo, &["rev-parse", "--verify", "--quiet", &object])
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        .filter(|id| !id.is_empty())
        .ok_or_else(missing)?;
    let bytes =
        quoin_store::trusted_git::read(repo, &["cat-file", "blob", &blob]).ok_or_else(missing)?;
    Ok(ProfileRevision {
        path: path.to_owned(),
        blob,
        sha256: hex(&Sha256::digest(&bytes)),
    })
}

/// Build the manifest for a bundle and sign it with `ssh-keygen -Y sign`
/// under [`NAMESPACE`]. Writes `<bundle>.signature.json` and
/// `<bundle>.signature.json.sig` and nothing else.
///
/// # Errors
///
/// [`SignError::Unconfirmed`] while an unconfirmed item is not accepted,
/// [`SignError::Exists`] when either output exists, [`SignError::BadInput`]
/// for an unreadable input or unresolvable revision, and
/// [`SignError::Signing`] when `ssh-keygen` fails.
#[implements("FR-263")]
pub fn sign(request: &SignRequest<'_>) -> Result<Signed, SignError> {
    let unconfirmed = unconfirmed_items(request.report)?;
    let mut accepted = Vec::new();
    for entry in request.accept {
        let (section, item) = entry
            .split_once(':')
            .ok_or_else(|| SignError::BadInput(format!("--accept {entry} is not section:item")))?;
        let item = Item {
            section: section.to_owned(),
            item: item.to_owned(),
        };
        if !unconfirmed.contains(&item) {
            return Err(SignError::BadInput(format!(
                "--accept {entry} names no unconfirmed item of the package index"
            )));
        }
        accepted.push(item);
    }
    accepted.sort();
    accepted.dedup();
    let open = unconfirmed
        .iter()
        .filter(|item| !accepted.contains(item))
        .map(|item| format!("{}:{}", item.section, item.item))
        .collect::<Vec<_>>();
    if !open.is_empty() {
        return Err(SignError::Unconfirmed(open.join(", ")));
    }
    if request.signer.trim().is_empty() || request.signer.contains(char::is_whitespace) {
        return Err(SignError::BadInput(
            "--signer must be one principal".to_owned(),
        ));
    }
    let source_commit = resolve(request.repo, request.source_rev)?;
    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        bundle: sha256_file(request.bundle)?,
        profile: profile_at(request.repo, &source_commit, request.profile)?,
        source_commit,
        unconfirmed_items: unconfirmed,
        accepted_items: accepted,
        signer: request.signer.to_owned(),
    };
    let (manifest_path, signature_path) = paths_for(request.bundle);
    for path in [&manifest_path, &signature_path] {
        if path.exists() {
            return Err(SignError::Exists(path.display().to_string()));
        }
    }
    let mut text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| SignError::BadInput(error.to_string()))?;
    text.push('\n');
    std::fs::write(&manifest_path, &text)
        .map_err(|error| SignError::BadInput(format!("{}: {error}", manifest_path.display())))?;
    let output = Command::new("ssh-keygen")
        .args(["-q", "-Y", "sign", "-n", NAMESPACE, "-f"])
        .arg(request.key)
        .arg(&manifest_path)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let failed = |detail: String| {
        let _ = std::fs::remove_file(&manifest_path);
        SignError::Signing(detail)
    };
    match output {
        Ok(output) if output.status.success() && signature_path.exists() => Ok(Signed {
            manifest: manifest_path,
            signature: signature_path,
            content: manifest,
        }),
        Ok(output) => Err(failed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        )),
        Err(error) => Err(failed(error.to_string())),
    }
}

/// Verify a signed bundle: the signature over its manifest for the
/// manifest's signer under `allowed_signers`, the bundle's digest, and, with
/// a checkout, the profile blob at the source commit.
///
/// # Errors
///
/// [`SignError::BadInput`] when the manifest or signature cannot be read.
#[implements("FR-263")]
pub fn verify(
    bundle: &Path,
    allowed_signers: &Path,
    repo: Option<&Path>,
) -> Result<Verification, SignError> {
    let (manifest_path, signature_path) = paths_for(bundle);
    let bad =
        |path: &Path, detail: String| SignError::BadInput(format!("{}: {detail}", path.display()));
    let text =
        std::fs::read(&manifest_path).map_err(|error| bad(&manifest_path, error.to_string()))?;
    let manifest: Manifest =
        serde_json::from_slice(&text).map_err(|error| bad(&manifest_path, error.to_string()))?;
    if manifest.schema != SCHEMA {
        return Err(bad(&manifest_path, format!("schema is not {SCHEMA}")));
    }
    if !signature_path.exists() {
        return Err(bad(&signature_path, "missing".to_owned()));
    }
    let child = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-n", NAMESPACE, "-f"])
        .arg(allowed_signers)
        .arg("-I")
        .arg(&manifest.signer)
        .arg("-s")
        .arg(&signature_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let (signature_valid, signature_detail) = match child {
        Ok(mut child) => {
            let wrote = child
                .stdin
                .take()
                .is_some_and(|mut stdin| std::io::Write::write_all(&mut stdin, &text).is_ok());
            match child.wait_with_output() {
                Ok(output) => {
                    let detail = format!(
                        "{} {}",
                        String::from_utf8_lossy(&output.stdout).trim(),
                        String::from_utf8_lossy(&output.stderr).trim()
                    );
                    (wrote && output.status.success(), detail.trim().to_owned())
                }
                Err(error) => (false, error.to_string()),
            }
        }
        Err(error) => (false, format!("ssh-keygen could not run: {error}")),
    };
    let mut changed = Vec::new();
    match sha256_file(bundle) {
        Ok(digest)
            if digest.sha256 == manifest.bundle.sha256 && digest.bytes == manifest.bundle.bytes => {
        }
        _ => changed.push("bundle".to_owned()),
    }
    if let Some(repo) = repo {
        let same = profile_at(repo, &manifest.source_commit, &manifest.profile.path)
            .is_ok_and(|profile| profile == manifest.profile);
        if !same {
            changed.push("profile".to_owned());
        }
    }
    Ok(Verification {
        status: if signature_valid && changed.is_empty() {
            "verified"
        } else {
            "not_verified"
        }
        .to_owned(),
        manifest,
        signature_valid,
        signature_detail,
        changed,
    })
}
