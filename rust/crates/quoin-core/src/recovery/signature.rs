// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The signature of a drill record (FR-306): an SSH signature (`ssh-keygen -Y
//! sign`) over everything before `## Signature`, checked against the keys that
//! the person who asks trusts.

use ix_trace_rs::implements;
use ssh_key::public::KeyData;
use ssh_key::{Algorithm, PublicKey, SshSig};

/// The namespace of a drill signature, before the address of the drilled system.
pub const NAMESPACE_PREFIX: &str = "quoin-recovery-drill:";

/// Why the file of trusted signers cannot be used.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SignersError {
    /// A line cannot be used as written.
    #[error("invalid_signers: line {line}: {reason}")]
    Line {
        /// 1-based line number.
        line: usize,
        /// What is wrong.
        reason: String,
    },
    /// The file names no key.
    #[error("invalid_signers: no key is listed")]
    Empty,
}

/// One trusted key, as a line of an OpenSSH `allowed_signers` file.
#[derive(Debug, Clone)]
pub struct Signer {
    principals: String,
    namespaces: Vec<String>,
    key: PublicKey,
}

/// Read an `allowed_signers` file. Only ed25519 keys and the `namespaces`
/// option are supported; anything else is refused and not passed over, because
/// an option such as `valid-before` narrows what a key may sign.
///
/// # Errors
/// Refuses a line that cannot be used and a file without a key.
#[implements("FR-306-AC-3")]
pub fn read_signers(text: &str) -> Result<Vec<Signer>, SignersError> {
    let mut signers = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let refuse = |reason: &str| SignersError::Line {
            line: index + 1,
            reason: reason.to_owned(),
        };
        let mut words = line.split_whitespace();
        let Some(principals) = words.next() else {
            continue;
        };
        if principals.starts_with('#') {
            continue;
        }
        let mut kind = words.next().ok_or_else(|| refuse("no key"))?;
        let mut namespaces = Vec::new();
        if let Some(value) = kind.strip_prefix("namespaces=") {
            let value = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .ok_or_else(|| refuse("namespaces is not one quoted list"))?;
            namespaces = value.split(',').map(str::to_owned).collect();
            kind = words.next().ok_or_else(|| refuse("no key"))?;
        }
        if kind != Algorithm::Ed25519.as_str() {
            return Err(refuse(
                "only ssh-ed25519 keys and the namespaces option are supported",
            ));
        }
        let data = words.next().ok_or_else(|| refuse("no key"))?;
        let key = PublicKey::from_openssh(&format!("{kind} {data}"))
            .map_err(|_| refuse("the key cannot be read"))?;
        signers.push(Signer {
            principals: principals.trim_matches('"').to_owned(),
            namespaces,
            key,
        });
    }
    if signers.is_empty() {
        return Err(SignersError::Empty);
    }
    Ok(signers)
}

impl Signer {
    fn may_sign(&self, key: &KeyData, namespace: &str) -> bool {
        self.key.key_data() == key
            && (self.namespaces.is_empty()
                || self.namespaces.iter().any(|allowed| {
                    allowed
                        .strip_suffix('*')
                        .map_or(allowed == namespace, |start| namespace.starts_with(start))
                }))
    }
}

/// Why a record does not count as signed: a code and what to tell the reader.
pub(super) type Refusal = (&'static str, String);

fn refusal(code: &'static str, detail: impl Into<String>) -> Refusal {
    (code, detail.into())
}

/// The signed bytes of a record and its signature block.
fn split(record: &str) -> Result<(String, String), Refusal> {
    let mut at = 0;
    let mut headings = Vec::new();
    for line in record.split_inclusive('\n') {
        if line.trim_end().eq_ignore_ascii_case("## Signature") {
            headings.push((at, at + line.len()));
        }
        at += line.len();
    }
    let &[(start, end)] = headings.as_slice() else {
        return Err(if headings.is_empty() {
            refusal("unsigned", "the record has no `## Signature` section")
        } else {
            refusal(
                "unreadable_signature",
                "`## Signature` is given more than once",
            )
        });
    };
    let (Some(before), Some(after)) = (record.get(..start), record.get(end..)) else {
        return Err(refusal(
            "unreadable_signature",
            "the section cannot be read",
        ));
    };
    // The blank lines that set the heading apart are not signed.
    let mut signed = before;
    while let Some(shorter) = signed
        .strip_suffix('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| line.ends_with('\n'))
    {
        signed = shorter;
    }
    let mut lines = after
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty());
    if !matches!(lines.next(), Some("```" | "```text")) {
        return Err(refusal(
            "unreadable_signature",
            "`## Signature` does not start with a code block",
        ));
    }
    let mut block = String::new();
    let mut closed = false;
    for line in lines.by_ref() {
        if line == "```" {
            closed = true;
            break;
        }
        block.push_str(line);
        block.push('\n');
    }
    if !closed || lines.any(|line| !line.is_empty()) {
        return Err(refusal(
            "unreadable_signature",
            "the signature block is not closed, or text stands after it, which nobody signed",
        ));
    }
    if !is_one_signature(&block) {
        return Err(refusal(
            "unreadable_signature",
            "the block holds more than one SSH signature, which nobody signed",
        ));
    }
    Ok((signed.to_owned(), block))
}

/// Whether `block` is a signature from its first line to its last. The PEM
/// reader passes over text before the first line, and the record reader reads
/// that text as part of the drill.
fn is_one_signature(block: &str) -> bool {
    let body = block
        .strip_prefix("-----BEGIN SSH SIGNATURE-----\n")
        .and_then(|rest| rest.strip_suffix("-----END SSH SIGNATURE-----\n"));
    body.is_some_and(|body| {
        body.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'\n'))
    })
}

/// Check that `record` is signed, for `system`, by one of `signers`, and name
/// the signer.
///
/// # Errors
/// The reason why the record does not count.
#[implements("FR-306-AC-2", "FR-306-AC-4")]
pub(super) fn verify(record: &str, system: &str, signers: &[Signer]) -> Result<String, Refusal> {
    let (signed, block) = split(record)?;
    let signature = SshSig::from_pem(&block)
        .map_err(|_| refusal("unreadable_signature", "the block is no SSH signature"))?;
    let namespace = format!("{NAMESPACE_PREFIX}{system}");
    if signature.namespace() != namespace {
        return Err(refusal(
            "signed_for_something_else",
            format!(
                "it is signed for `{}`, and this system needs `{namespace}`",
                signature.namespace()
            ),
        ));
    }
    let trusted: Vec<_> = signers
        .iter()
        .filter(|signer| signer.may_sign(signature.public_key(), &namespace))
        .collect();
    let Some(first) = trusted.first() else {
        return Err(refusal(
            "unknown_signer",
            "its key is not one of the trusted signers for this system",
        ));
    };
    first
        .key
        .verify(&namespace, signed.as_bytes(), &signature)
        .map_err(|_| {
            refusal(
                "changed_since_signed",
                "the signature does not match the record",
            )
        })?;
    Ok(trusted
        .iter()
        .map(|signer| signer.principals.as_str())
        .collect::<Vec<_>>()
        .join(","))
}
