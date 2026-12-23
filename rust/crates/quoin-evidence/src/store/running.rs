// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The records of a session that has not ended (FR-280): each one that finds more
//! takes the place of the one before it, and the last one that was stored stays
//! until the session itself is.

use ix_trace_rs::implements;

use super::codec::canonical_bytes_of;
use super::write_session_with_events;
use crate::error::EvidenceError;
use crate::ids::SuiteId;
use crate::monitoring::{SessionEvents, SessionKey, SessionResult, session_run_with_events};
use crate::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use crate::source::EvidenceSource;

/// A pair that this session wrote or tried to write, with its bytes.
#[derive(Debug)]
struct Pair {
    key: SessionKey,
    document: Vec<u8>,
    run: Vec<u8>,
}

/// The two parts of a pair, in the order in which they are removed. A document
/// without its run stops the audit, so it goes first.
const FAMILIES: [&str; 2] = [ANALYSIS_REPORTS_DIR, RUNS_DIR];

impl Pair {
    fn new(
        key: SessionKey,
        result: &SessionResult,
        events: &SessionEvents,
    ) -> Result<Self, EvidenceError> {
        let document = result.bytes()?;
        let digest = quoin_store::attachment::sha256_hex(&document);
        let run = session_run_with_events(&key, result, &digest, Some(events));
        Ok(Self {
            run: canonical_bytes_of("run record", &run)?,
            document,
            key,
        })
    }

    fn parts(&self) -> impl Iterator<Item = (String, &[u8])> {
        let paths = FAMILIES.map(|it| record_path(it, &self.key.suite, &self.key.timestamp));
        let bytes = [self.document.as_slice(), self.run.as_slice()];
        paths.into_iter().zip(bytes)
    }

    /// Whether a part of it can be in the store.
    fn is_there<S: EvidenceSource + ?Sized>(&self, source: &S) -> bool {
        self.parts().any(|(path, bytes)| match source.read(&path) {
            Ok(text) => text.is_some_and(|text| text.as_bytes() == bytes),
            Err(_) => true,
        })
    }

    /// Remove what the store has of it. A file with other bytes is of another
    /// session.
    fn remove<S: EvidenceSource + ?Sized>(&self, source: &mut S) -> Result<(), EvidenceError> {
        for ((path, bytes), family) in self.parts().zip(FAMILIES) {
            match source.read(&path)? {
                Some(text) if text.as_bytes() != bytes => return Ok(()),
                Some(_) => source.remove(&path)?,
                None => {}
            }
            // Also when the file was gone: its removal may not have been synced.
            source.sync_directory(&format!("{family}/{}", self.key.suite.as_str()))?;
        }
        Ok(())
    }
}

/// What one running session has in the store.
#[derive(Debug, Default)]
pub struct RunningSession {
    /// The last pair that was stored.
    stored: Option<Pair>,
    /// Pairs, or parts of one, that another one replaces.
    replaced: Vec<Pair>,
    /// The closes of the windows with a violation that no stored pair has.
    owed: Vec<u64>,
}

impl RunningSession {
    /// Whether a violation is not stored yet, or a pair not removed.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        !self.owed.is_empty() || !self.replaced.is_empty()
    }

    /// Whether a violation is not stored yet.
    #[must_use]
    pub const fn is_owing(&self) -> bool {
        !self.owed.is_empty()
    }

    /// The timestamp of the last pair that was stored.
    #[must_use]
    pub fn stored(&self) -> Option<&str> {
        self.stored.as_ref().map(|pair| pair.key.timestamp.as_str())
    }

    /// Store the session as it stands. `violated` is the close of the window whose
    /// violation is new in it. Returns the closes of the windows that were not stored
    /// before and now are. The pairs that it replaces go with [`Self::tidy`].
    ///
    /// # Errors
    ///
    /// Those of [`write_session_with_events`]. The violation stays owed then.
    #[implements("FR-280-AC-59", "FR-280-AC-61", "FR-280-AC-62")]
    pub fn store<S: EvidenceSource + ?Sized>(
        &mut self,
        source: &mut S,
        key: SessionKey,
        result: &SessionResult,
        events: &SessionEvents,
        violated: Option<u64>,
    ) -> Result<Vec<u64>, EvidenceError> {
        let written = Pair::new(key, result, events).and_then(|pair| {
            let written = write_session_with_events(source, &pair.key, result, Some(events), None);
            if written.is_ok() {
                self.replaced.extend(self.stored.replace(pair));
            } else if pair.is_there(source) {
                self.replaced.push(pair);
            }
            written
        });
        match written {
            Ok(_) => Ok(std::mem::take(&mut self.owed)),
            Err(error) => {
                self.owed.extend(violated);
                Err(error)
            }
        }
    }

    /// Remove the pairs that another one replaces. One that cannot be removed is tried
    /// again the next time.
    #[implements("FR-280-AC-61")]
    pub fn tidy<S: EvidenceSource + ?Sized>(&mut self, source: &mut S) {
        self.replaced.retain(|pair| pair.remove(source).is_err());
    }

    /// The session itself is stored at last: remove what it replaces. Returns the
    /// closes of the windows that were not stored before, and the timestamps of the
    /// pairs that are still there.
    #[implements("FR-280-AC-61", "FR-280-AC-62")]
    pub fn end<S: EvidenceSource + ?Sized>(mut self, source: &mut S) -> (Vec<u64>, Vec<String>) {
        self.replaced.extend(self.stored.take());
        self.tidy(source);
        let left = self.replaced.into_iter().map(|pair| pair.key.timestamp);
        (self.owed, left.collect())
    }
}

/// The two directories that hold the sessions of a suite.
#[must_use]
pub fn session_directories(suite: &SuiteId) -> [String; 2] {
    FAMILIES.map(|family| format!("{family}/{}", suite.as_str()))
}
