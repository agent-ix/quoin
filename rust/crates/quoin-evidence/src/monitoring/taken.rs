// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which lines a session took (FR-280): their SHA-256 digest and their number.
//! The result document has no member for it, so the run of the session has.

use std::collections::BTreeMap;

use ix_trace_rs::implements;
use quoin_store::attachment::{hex, is_sha256_hex};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest as _, Sha256};

use super::LARGEST;
use super::document::SessionResult;

/// The member of `config` with the digest.
const DIGEST: &str = "session_events_digest";
/// The member of `config` with the number.
const LINES: &str = "session_events_lines";

/// The lines that a session took. Two sessions with the same value judged the same
/// lines, apart from the content of a line that was too long to be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SessionEvents {
    #[serde(deserialize_with = "digest")]
    digest: String,
    #[serde(deserialize_with = "number")]
    lines: u64,
}

fn digest<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = String::deserialize(value)?;
    let refusal = "a SHA-256 digest has 64 lower-case hexadecimal digits";
    is_sha256_hex(&text)
        .then_some(text)
        .ok_or_else(|| serde::de::Error::custom(refusal))
}

fn number<'de, D: Deserializer<'de>>(value: D) -> Result<u64, D::Error> {
    let number = u64::deserialize(value)?;
    (number <= LARGEST)
        .then_some(number)
        .ok_or_else(|| serde::de::Error::custom("the number of lines is over 2^53 - 1"))
}

impl SessionEvents {
    /// The SHA-256 digest of the lines, each followed by one line feed, as 64
    /// lower-case hexadecimal digits.
    #[must_use]
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The number of the lines.
    #[must_use]
    pub const fn lines(&self) -> u64 {
        self.lines
    }

    /// Why a session with this result cannot have taken these lines. Each window
    /// close and each event that was seen in a window is a line of its own.
    #[implements("FR-280-AC-44")]
    pub(crate) fn ruled_out_by(&self, result: &SessionResult) -> Option<&'static str> {
        let least = result.windows.saturating_add(result.events.seen);
        (self.lines < least).then_some(
            "/entries/0/config/session_events_lines is less than the windows and events of the document",
        )
    }

    /// The members of the `config` of a run.
    pub(super) fn members(&self) -> [(String, String); 2] {
        [
            (DIGEST.to_owned(), self.digest.clone()),
            (LINES.to_owned(), self.lines.to_string()),
        ]
    }

    /// What the `config` of a run states, or its first member that is missing
    /// beside the other one or malformed.
    pub(crate) fn stated(
        config: Option<&BTreeMap<String, String>>,
    ) -> Result<Option<Self>, &'static str> {
        let member = |name: &str| config.and_then(|config| config.get(name));
        let (digest, lines) = (member(DIGEST), member(LINES));
        if digest.is_none() && lines.is_none() {
            return Ok(None);
        }
        let digest = digest
            .filter(|digest| is_sha256_hex(digest))
            .ok_or("/entries/0/config/session_events_digest")?;
        let lines = lines
            .and_then(|text| Some((text, text.parse::<u64>().ok()?)))
            // One spelling for each number: no sign and no leading zero.
            .filter(|(text, lines)| *lines <= LARGEST && lines.to_string() == **text)
            .ok_or("/entries/0/config/session_events_lines")?;
        Ok(Some(Self {
            digest: digest.clone(),
            lines: lines.1,
        }))
    }
}

/// The lines taken so far.
#[derive(Debug, Default)]
pub(super) struct Taken {
    hash: Sha256,
    lines: u64,
}

impl Taken {
    /// Take a line that was read.
    pub(super) fn line(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.end();
    }

    /// Take a line that is longer than `limit` and was not read: one zero byte
    /// more than any line that was read can have.
    pub(super) fn too_long(&mut self, limit: usize) {
        self.hash.update(vec![0; limit.saturating_add(1)]);
        self.end();
    }

    fn end(&mut self) {
        self.hash.update(b"\n");
        self.lines += 1;
    }

    pub(super) fn finish(self) -> SessionEvents {
        SessionEvents {
            digest: hex(&self.hash.finalize()),
            lines: self.lines,
        }
    }
}
