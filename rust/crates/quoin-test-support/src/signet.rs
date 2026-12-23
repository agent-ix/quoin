// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A signer with a throwaway software key, who answers Signet requests through
//! the real `ssh-keygen`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use ix_signet::enrollment::{PublicEnrollment, PublicKey};
use ix_signet::keys::{KeyRole, KeyType, SignerMode, default_class};
use ix_signet::openssh::OpenSsh;
use ix_signet::statement::{NAMESPACES, Request, Response, SignatureEntry};

static NEXT_PAYLOAD: AtomicU64 = AtomicU64::new(0);

/// The first `ssh-keygen` on `PATH`.
///
/// # Errors
///
/// When there is none.
pub fn ssh_keygen() -> io::Result<PathBuf> {
    let name = format!("ssh-keygen{}", std::env::consts::EXE_SUFFIX);
    std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|directory| directory.join(&name))
        .find(|file| file.is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the tests need ssh-keygen"))
}

/// A person with one software key.
pub struct SoftwareSigner {
    private: PathBuf,
    enrollment: PublicEnrollment,
    public_key: String,
}

impl SoftwareSigner {
    /// Create the key `name` of `principal` in `directory`.
    ///
    /// # Errors
    ///
    /// When `ssh-keygen` or Signet refuses.
    pub fn create(directory: &Path, name: &str, principal: &str) -> io::Result<Self> {
        let private = directory.join(name);
        run(Command::new(ssh_keygen()?)
            .args(["-q", "-t", "ed25519", "-N", "", "-C", name, "-f"])
            .arg(&private))?;
        let public = private.with_extension("pub");
        let public_key = fs::read_to_string(&public)?
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        let fingerprint = OpenSsh::new(&ssh_keygen()?)
            .and_then(|tool| tool.fingerprint(&public))
            .map_err(io::Error::other)?;
        let key = PublicKey {
            role: KeyRole::Primary,
            mode: SignerMode::Software,
            key_type: KeyType::Ed25519,
            declared_class: default_class(SignerMode::Software),
            fingerprint,
            allowed_signers_line: format!(
                "{principal} namespaces=\"{}\" {public_key}",
                NAMESPACES.join(",")
            ),
        };
        let enrollment = PublicEnrollment::new(principal, vec![key]).map_err(io::Error::other)?;
        Ok(Self {
            private,
            enrollment,
            public_key,
        })
    }

    /// What the signer gives to receivers.
    #[must_use]
    pub const fn enrollment(&self) -> &PublicEnrollment {
        &self.enrollment
    }

    /// The enrollment as a file.
    ///
    /// # Errors
    ///
    /// When it cannot be encoded.
    pub fn enrollment_file(&self) -> io::Result<Vec<u8>> {
        serde_json::to_vec(&self.enrollment).map_err(io::Error::other)
    }

    /// The fingerprint of the key.
    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.enrollment.keys().primary().fingerprint
    }

    /// The line of a trusted signers file, with `options` before the key.
    #[must_use]
    pub fn trusted_line(&self, options: &str) -> String {
        format!(
            "{} {options}{}\n",
            self.enrollment.principal(),
            self.public_key
        )
    }

    /// Sign `request` and answer it.
    ///
    /// # Errors
    ///
    /// When `ssh-keygen` or Signet refuses.
    pub fn respond(&self, request: Request) -> io::Result<Vec<u8>> {
        let number = NEXT_PAYLOAD.fetch_add(1, Ordering::Relaxed);
        let payload = self.private.with_extension(format!("payload-{number}"));
        fs::write(&payload, request.signing_bytes().map_err(io::Error::other)?)?;
        let namespace = request.statement().fields().purpose.namespace();
        run(Command::new(ssh_keygen()?)
            .args(["-q", "-Y", "sign", "-n", namespace, "-f"])
            .arg(&self.private)
            .arg(&payload))?;
        let signature =
            fs::read_to_string(self.private.with_extension(format!("payload-{number}.sig")))?;
        let entry = SignatureEntry {
            role: KeyRole::Primary,
            signature,
        };
        let response = Response::new(request, vec![entry]).map_err(io::Error::other)?;
        serde_json::to_vec(&response).map_err(io::Error::other)
    }

    /// Sign the request in a file and answer it.
    ///
    /// # Errors
    ///
    /// When it is not a request, or when signing fails.
    pub fn respond_to(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        self.respond(serde_json::from_slice(request).map_err(io::Error::other)?)
    }
}

fn run(command: &mut Command) -> io::Result<()> {
    let output = command.output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&output.stderr)))
    }
}
