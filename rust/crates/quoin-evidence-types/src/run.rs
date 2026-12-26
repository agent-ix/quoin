// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The run entry: what a producer writes and the evidence store reads.
//!
//! Declared here so that a writer outside this repository depends on these
//! types and not on the store (FR-300). `quoin-evidence` re-exports them.

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use crate::SymbolId;

/// The `config` key under which an entry names the image it is a result of.
pub const IMAGE_CONFIG_KEY: &str = "image";

/// Lower-case hexadecimal digits of a SHA-256.
const SHA256_HEX_DIGITS: usize = 64;

/// The digest of a built image, `sha256:` and 64 lower-case hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ImageDigest(String);

/// A text that is not an image digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidImageDigest;

impl std::fmt::Display for InvalidImageDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("must be `sha256:` and 64 lower-case hexadecimal digits")
    }
}

impl std::error::Error for InvalidImageDigest {}

impl ImageDigest {
    /// Read an image digest.
    ///
    /// # Errors
    ///
    /// [`InvalidImageDigest`] for any other form.
    #[implements("FR-300-AC-2")]
    pub fn parse(value: &str) -> Result<Self, InvalidImageDigest> {
        let digits = value.strip_prefix("sha256:").ok_or(InvalidImageDigest)?;
        let is_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        if digits.len() != SHA256_HEX_DIGITS || !digits.bytes().all(is_hex) {
            return Err(InvalidImageDigest);
        }
        Ok(Self(value.to_owned()))
    }

    /// The digest as it is written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ImageDigest {
    type Error = InvalidImageDigest;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<ImageDigest> for String {
    fn from(value: ImageDigest) -> Self {
        value.0
    }
}

/// The `entries` payload of `quoin evidence record`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntriesDocument {
    /// One entry per result.
    pub entries: Vec<RunEntry>,
}

/// The metric name `cargo-mutants` scores are recorded under.
///
/// Named where it is recorded (agent-ix/quoin#138): a bare `score` with no
/// metric leaves the auditor guessing from the tool string what the number
/// means.
pub const MUTATION_SCORE_METRIC: &str = "mutation-score";

/// Most surviving mutants one entry keeps. A function with more survivors than
/// this has already failed any floor; the rest add bytes, not information.
pub const MAX_SURVIVORS_PER_ENTRY: usize = 25;

/// Longest description, in characters, a [`Survivor`] keeps.
///
/// cargo-mutants descriptions run `replace <function path> -> <type> with
/// <replacement> in <function>`; the replacement is the part that says what went
/// undetected, so an over-long description is cut in the middle and keeps both
/// ends.
pub const MAX_SURVIVOR_CHARS: usize = 200;

/// Characters kept from the head of an over-long description. The tail keeps the
/// rest of [`MAX_SURVIVOR_CHARS`] after the one-character ellipsis.
const SURVIVOR_HEAD_CHARS: usize = 80;

/// One mutant the tests did not kill: a demonstrated gap in the suite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Survivor {
    /// The line of the mutated code, when the tool reported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// What was changed, in the tool's words (`replace f -> bool with true`).
    pub mutation: String,
}

impl Survivor {
    /// A survivor whose description holds no control character (a newline
    /// included) and is at most [`MAX_SURVIVOR_CHARS`] long.
    #[must_use]
    pub fn new(line: Option<u64>, mutation: &str) -> Self {
        let clean: Vec<char> = mutation
            .trim()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mutation = if clean.len() > MAX_SURVIVOR_CHARS {
            let tail = MAX_SURVIVOR_CHARS - SURVIVOR_HEAD_CHARS - 1;
            let head: String = clean.iter().take(SURVIVOR_HEAD_CHARS).collect();
            let end: String = clean.iter().skip(clean.len() - tail).collect();
            format!("{head}…{end}")
        } else {
            clean.into_iter().collect()
        };
        Self { line, mutation }
    }
}

/// What a producer said about one symbol.
///
/// A closed enum here and not a `String`, unlike
/// `quoin_finding_types::Finding::kind`: the retained TypeScript's union is
/// enforced at every construction site inside `src/evidence/`, every adapter
/// picks from these four, and the store's readers branch on all four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Outcome {
    /// The producer reported success.
    Pass,
    /// The producer reported a failure.
    Fail,
    /// The producer chose not to run this symbol.
    Skip,
    /// The producer could not run this symbol.
    Error,
}

impl Outcome {
    /// The spelling written to disk.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Skip => "skip",
            Self::Error => "error",
        }
    }
}

/// One producer result, transcribed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[implements("FR-100-CON-1", "FR-300-AC-1")]
pub struct RunEntry {
    /// The producer's own identity for the result.
    pub symbol: SymbolId,
    /// What the producer said.
    pub outcome: Outcome,
    /// Repo-relative source location for the symbol when the producer reports one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// A native numeric result, where the format has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    /// What [`RunEntry::score`] measures. See [`MUTATION_SCORE_METRIC`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<String>,
    /// Obligation or criterion ids the producer named for this result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_ids: Option<Vec<String>>,
    /// The configuration dimension values this entry was executed under.
    ///
    /// `Record<string, string>` in the retained source, and a `BTreeMap` here
    /// rather than a `Value`: the auditor reads the dimension names to say
    /// which t-way combinations a run reached, and an opaque `Value` would put
    /// that cast at every read site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<BTreeMap<String, String>>,
    /// The mutants of this symbol the tests did not kill, bounded by
    /// [`MAX_SURVIVORS_PER_ENTRY`] and [`MAX_SURVIVOR_CHARS`] by
    /// [`RunEntry::bound_survivors`], which every adapter result passes through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survivors: Option<Vec<Survivor>>,
    /// Present when the run states its source and that source held a test of this
    /// result, in the file that it names: the criteria whose tag the test carried
    /// (FR-030-AC-68). Only such a test can later be seen to be gone (FR-032-AC-61).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_in_source: Option<BTreeSet<String>>,
}

impl RunEntry {
    /// Enforce the survivor bounds on whatever a producer wrote: at most
    /// [`MAX_SURVIVORS_PER_ENTRY`] survivors, each through [`Survivor::new`]. An
    /// empty list becomes absent. Returns how many survivors were left out.
    #[must_use]
    pub fn bound_survivors(&mut self) -> usize {
        let Some(kept) = self.survivors.take() else {
            return 0;
        };
        let bounded: Vec<Survivor> = kept
            .iter()
            .take(MAX_SURVIVORS_PER_ENTRY)
            .map(|survivor| Survivor::new(survivor.line, &survivor.mutation))
            .collect();
        let left_out = kept.len().saturating_sub(bounded.len());
        self.survivors = (!bounded.is_empty()).then_some(bounded);
        left_out
    }

    /// This entry, as a result of `image` (FR-300).
    #[must_use]
    pub fn with_image(mut self, image: &ImageDigest) -> Self {
        self.config
            .get_or_insert_default()
            .insert(IMAGE_CONFIG_KEY.to_owned(), image.as_str().to_owned());
        self
    }

    /// The image this entry names, when it names one of the stated form.
    #[must_use]
    pub fn image(&self) -> Option<ImageDigest> {
        let stated = self.config.as_ref()?.get(IMAGE_CONFIG_KEY)?;
        ImageDigest::parse(stated).ok()
    }

    /// Whether this is a result of a built image and of no test in the source:
    /// it names an image and no file (FR-300).
    #[must_use]
    pub fn is_image_result(&self) -> bool {
        self.path.is_none() && self.image().is_some()
    }

    /// A minimal entry: the two fields every adapter fills.
    #[must_use]
    pub fn new(symbol: impl Into<String>, outcome: Outcome) -> Self {
        Self {
            symbol: SymbolId::new(symbol),
            outcome,
            path: None,
            score: None,
            metric: None,
            trace_ids: None,
            config: None,
            survivors: None,
            found_in_source: None,
        }
    }
}
