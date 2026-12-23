// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The records of a session that goes on, in stores that fail.

#![allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::time::{Duration, Instant};

use ix_trace_rs::trace;
use quoin_evidence::error::EvidenceError;
use quoin_evidence::ids::SuiteId;
use quoin_evidence::monitoring::{SessionKey, SessionResult, StoredSession};
use quoin_evidence::source::{DiskEvidence, EvidenceSource, MemoryEvidence, StoreLock};
use quoin_evidence::store::{
    RunningSession, read_sessions, session_directories, write_session_with_events,
};

use crate::monitoring_support::{document, events_of};

const WARD: &str = "WARD";

fn key(second: u8) -> SessionKey {
    SessionKey {
        suite: SuiteId::new(WARD),
        timestamp: format!("2026-03-09T12:00:{second:02}.000Z"),
        criterion: "FR-1-AC-1".to_owned(),
    }
}

/// A session with this many violations so far.
fn violated(count: u64) -> SessionResult {
    let mut result = document("violation", (1, 2));
    let first = result.violations.positions[0].clone();
    result.violations.count = count;
    result.violations.positions = (0..count)
        .map(|window| {
            let mut position = first.clone();
            position.window_sequence += 3 * window;
            position.event_sequence += 3 * window;
            position
        })
        .collect();
    result.windows = count.max(result.windows);
    result
}

/// A store in memory in which some of the changes fail.
#[derive(Debug, Clone)]
struct Failing {
    inner: MemoryEvidence,
    changes: usize,
    /// The first change that fails, and how many after it do.
    fails: (usize, usize),
}

impl Failing {
    fn new(fails: (usize, usize)) -> Self {
        Self {
            inner: MemoryEvidence::new(),
            changes: 0,
            fails,
        }
    }

    fn change(&mut self) -> Result<(), EvidenceError> {
        let change = self.changes;
        self.changes += 1;
        let (first, count) = self.fails;
        if change < first || change - first >= count {
            return Ok(());
        }
        Err(EvidenceError::StoreIo {
            operation: "change",
            path: ".".to_owned(),
            detail: "injected".to_owned(),
        })
    }
}

impl EvidenceSource for Failing {
    fn read(&self, path: &str) -> Result<Option<String>, EvidenceError> {
        self.inner.read(path)
    }
    fn list_files(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        self.inner.list_files(directory)
    }
    fn list_directories(&self, directory: &str) -> Result<Vec<String>, EvidenceError> {
        self.inner.list_directories(directory)
    }
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), EvidenceError> {
        self.change()?;
        self.inner.write(path, bytes)
    }
    fn publish(&mut self, path: &str, bytes: &[u8]) -> Result<bool, EvidenceError> {
        self.change()?;
        self.inner.publish(path, bytes)
    }
    fn remove(&mut self, path: &str) -> Result<(), EvidenceError> {
        self.change()?;
        self.inner.remove(path)
    }
    fn sync_directory(&mut self, _directory: &str) -> Result<(), EvidenceError> {
        self.change()
    }
    fn lock_store(&mut self) -> Result<StoreLock, EvidenceError> {
        self.change()?;
        self.inner.lock_store()
    }
    fn source_files(&self) -> Result<Vec<String>, EvidenceError> {
        self.inner.source_files()
    }
    fn source_text(&self, path: &str) -> Result<String, EvidenceError> {
        self.inner.source_text(path)
    }
}

fn sessions<S: EvidenceSource>(store: &S) -> Vec<StoredSession> {
    read_sessions(store).unwrap().sessions
}

/// The most violations that one stored session has.
fn most<S: EvidenceSource>(store: &S) -> u64 {
    let sessions = sessions(store);
    let results = sessions.iter().filter_map(|it| it.result.as_ref());
    results.map(|it| it.violations.count).max().unwrap_or(0)
}

/// Three windows with a violation, each a record that takes the place of the one
/// before it, and then the session itself. Wherever the store fails, it holds every
/// violation that was said to be stored.
#[trace("FR-280-AC-61", "FR-280-AC-62")]
#[test]
fn tc_2566_040_a_store_that_fails_anywhere_keeps_what_was_said_to_be_stored() {
    let mut is_reached = true;
    let mut first = 0;
    while is_reached {
        for count in [1, 2, 5, usize::MAX] {
            let mut store = Failing::new((first, count));
            let mut running = RunningSession::default();
            let (mut said, mut owed) = (0, Vec::new());
            for close in 1..=3_u64 {
                let result = violated(close);
                let second = u8::try_from(close).unwrap();
                let events = events_of(&result);
                match running.store(&mut store, key(second), &result, &events, Some(close)) {
                    Ok(before) => {
                        assert_eq!(before, owed, "from {first}, {count} times");
                        owed.clear();
                        said = close;
                    }
                    Err(_) => owed.push(close),
                }
                assert!(most(&store) >= said, "from {first}, {count} times");
                running.tidy(&mut store);
                assert!(most(&store) >= said, "from {first}, {count} times");
                assert_eq!(running.stored().is_some(), said > 0);
                if !running.is_pending() {
                    let stored = read_sessions(&store).unwrap();
                    assert!(stored.without_run.is_empty());
                    assert_eq!(stored.sessions.len(), 1);
                }
            }
            let end = document("violation", (1, 9));
            let events = events_of(&end);
            let written = write_session_with_events(&mut store, &key(9), &end, Some(&events), None);
            if written.is_ok() {
                let (now_stored, left) = running.end(&mut store);
                assert_eq!(now_stored, owed);
                let other = sessions(&store).len() - 1;
                assert!(other <= left.len(), "from {first}, {count} times");
                if left.is_empty() {
                    assert_eq!(store.inner, only_the_end(&end));
                }
            }
            is_reached = store.changes > first;
        }
        first += 1;
    }
    assert!(first > 15, "{first} changes were tried");
}

/// The store that a session leaves which had no trouble.
fn only_the_end(end: &SessionResult) -> MemoryEvidence {
    let mut store = MemoryEvidence::new();
    let events = events_of(end);
    write_session_with_events(&mut store, &key(9), end, Some(&events), None).unwrap();
    store
}

/// A pair of another session under the same key is left alone.
#[trace("FR-280-AC-61")]
#[test]
fn tc_2566_041_the_files_of_another_session_are_left_alone() {
    let other = violated(2);
    let mut store = MemoryEvidence::new();
    write_session_with_events(&mut store, &key(1), &other, Some(&events_of(&other)), None).unwrap();
    let before = store.clone();
    let own = violated(1);
    let mut running = RunningSession::default();
    let refused = running.store(&mut store, key(1), &own, &events_of(&own), Some(3));
    assert!(refused.is_err());
    running.tidy(&mut store);
    assert_eq!(store, before);
    let stored = running.store(&mut store, key(2), &own, &events_of(&own), None);
    assert_eq!(stored.unwrap(), [3]);
    let (_, left) = running.end(&mut store);
    assert_eq!(left, Vec::<String>::new());
    assert_eq!(store, before);
}

/// A trial makes the directories, leaves no file, and one that a crash left is read
/// as no session.
#[trace("FR-280-AC-63")]
#[test]
fn tc_2566_042_the_directories_of_a_suite_are_made_and_tried() {
    let repo = tempfile::tempdir().unwrap();
    let mut store = DiskEvidence::new(repo.path());
    for _ in 0..2 {
        for directory in session_directories(&SuiteId::new(WARD)) {
            store.prepare_directory(&directory).unwrap();
            let resolved = store.root().join(&directory);
            assert_eq!(std::fs::read_dir(&resolved).unwrap().count(), 0);
        }
    }
    assert_eq!(sessions(&store).len(), 0);
    std::fs::write(store.root().join("runs/WARD/.trial-1"), b"trial").unwrap();
    assert_eq!(sessions(&store).len(), 0);
    let taken = store.root().join("runs/LAB");
    std::fs::write(taken, b"a file").unwrap();
    assert!(store.prepare_directory("runs/LAB").is_err());
}

/// The lock is refused after the wait and not before it.
#[trace("FR-280-AC-62")]
#[test]
fn tc_2566_043_a_store_that_another_one_holds_is_refused_after_the_wait() {
    let repo = tempfile::tempdir().unwrap();
    let held = DiskEvidence::new(repo.path()).lock_store().unwrap();
    for wait in [Duration::ZERO, Duration::from_millis(300)] {
        let mut waiting = DiskEvidence::new(repo.path()).waiting_at_most(wait);
        let begun = Instant::now();
        let refused = waiting.lock_store().unwrap_err().to_string();
        assert!(refused.contains("another command writes"), "{refused}");
        assert!(begun.elapsed() >= wait);
    }
    drop(held);
    let mut waiting = DiskEvidence::new(repo.path()).waiting_at_most(Duration::ZERO);
    waiting.lock_store().unwrap();
}
