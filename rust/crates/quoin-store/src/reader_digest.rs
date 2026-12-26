// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The digest of everything that a reader returns.
//!
//! The operational report compares a raw-evidence file with the digest in its
//! record (FR-060). The file can be large, so it is hashed as it is read and is
//! never held in memory. The digest is computed for the comparison and is not
//! stored.

use std::io::{self, Read};

use sha2::{Digest as _, Sha256, Sha512};

/// The lowercase hex SHA-256 of the bytes that `reader` returns.
///
/// # Errors
///
/// The first read that fails.
pub fn sha256_hex_of(mut reader: impl Read) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut reader, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// The lowercase hex SHA-512 of the bytes that `reader` returns.
///
/// # Errors
///
/// The first read that fails.
pub fn sha512_hex_of(mut reader: impl Read) -> io::Result<String> {
    let mut hasher = Sha512::new();
    io::copy(&mut reader, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{sha256_hex_of, sha512_hex_of};

    #[test]
    fn the_digests_are_those_of_the_published_vector() {
        // FIPS 180-4 example: the message "abc".
        assert_eq!(
            sha256_hex_of(&b"abc"[..]).expect("a slice reads"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha512_hex_of(&b"abc"[..]).expect("a slice reads"),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
    }
}
