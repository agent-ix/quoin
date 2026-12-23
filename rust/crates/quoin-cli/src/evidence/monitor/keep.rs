// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a session has in the store while it runs: a violation is stored first and
//! said after that, so that a session that is killed does not take it away.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use ix_trace_rs::implements;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{
    Findings, Moment, Session, SessionIdentity, SessionKey, SessionResult, Violation,
};
use quoin_evidence::source::DiskEvidence;
use quoin_evidence::store::RunningSession;

use super::now;

/// How long the line about a violation waits for another command that writes in the
/// store.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Stores one running session.
pub(super) struct Keeper<'a> {
    repo: &'a str,
    suite: &'a str,
    criterion: &'a str,
    identity: &'a SessionIdentity,
    replaces: &'a BTreeSet<String>,
    running: RunningSession,
    /// The timestamp of the last record that it tried to write.
    last: Option<String>,
}

/// The session is known without this line, so nothing follows from its loss.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn say_stored(closes: &[u64]) {
    for close in closes {
        say(&format!("stored: window close {close}"));
    }
}

impl<'a> Keeper<'a> {
    pub(super) fn new(
        repo: &'a str,
        (suite, criterion): (&'a str, &'a str),
        identity: &'a SessionIdentity,
        replaces: &'a BTreeSet<String>,
    ) -> Self {
        Self {
            repo,
            suite,
            criterion,
            identity,
            replaces,
            running: RunningSession::default(),
            last: None,
        }
    }

    /// The time, and a timestamp that no record of this session has.
    pub(super) fn now(&mut self) -> Result<(Moment, String), String> {
        loop {
            let (moment, timestamp) = now()?;
            if self.last.as_ref() != Some(&timestamp) {
                self.last = Some(timestamp.clone());
                return Ok((moment, timestamp));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// After a line of the session: store and say a violation that it found, and at a
    /// window close make up for what the store refused before.
    #[implements("FR-280-AC-59", "FR-280-AC-61", "FR-280-AC-62")]
    pub(super) fn after_line(&mut self, session: &Session<'_>, violation: Option<Violation>) {
        if violation.is_none() && !self.running.is_pending() {
            return;
        }
        let findings = session.unfinished();
        let mut store = DiskEvidence::new(PathBuf::from(self.repo));
        if let Some(violation) = violation {
            let stored = findings
                .ok_or_else(|| "the session does not have it".to_owned())
                .and_then(|findings| self.store(findings, Some(violation.window_sequence)));
            let mut line = format!(
                "violation: window close {}, event {}",
                violation.window_sequence, violation.event_sequence
            );
            if let Err(reason) = &stored {
                line.push_str("; not stored: ");
                line.push_str(&reason.replace(['\n', '\r'], " "));
            }
            say(&line);
            say_stored(&stored.unwrap_or_default());
        } else if let Some(findings) = findings {
            if self.running.is_owing() {
                // The store may still refuse it, and the next window close tries again.
                say_stored(&self.store(findings, None).unwrap_or_default());
            }
        } else {
            return;
        }
        self.running.tidy(&mut store);
    }

    fn store(&mut self, findings: Findings, violated: Option<u64>) -> Result<Vec<u64>, String> {
        let (_, timestamp) = self.now()?;
        let events = findings.taken.replacing(self.replaces);
        let result = SessionResult::new(self.identity.clone(), findings);
        let wait = if violated.is_some() {
            LOCK_WAIT
        } else {
            Duration::ZERO
        };
        let mut store = DiskEvidence::new(PathBuf::from(self.repo)).waiting_at_most(wait);
        let key = SessionKey {
            suite: SuiteId::new(self.suite),
            timestamp,
            criterion: self.criterion.to_owned(),
        };
        self.running
            .store(&mut store, key, &result, &events, violated)
            .map_err(|error| error.to_string())
    }

    /// The timestamp of the record that stands for the session until it is stored
    /// itself.
    pub(super) fn stored(&self) -> Option<&str> {
        self.running.stored()
    }

    /// The session itself is stored. Returns the timestamps of its earlier records that
    /// could not be removed.
    #[implements("FR-280-AC-61", "FR-280-AC-62")]
    pub(super) fn end(self) -> Vec<String> {
        let mut store = DiskEvidence::new(PathBuf::from(self.repo));
        let (stored, left) = self.running.end(&mut store);
        say_stored(&stored);
        left
    }
}
