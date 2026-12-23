// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! A stored monitoring session of which bytes were changed: it is not accepted,
//! unless its two files still say the same, and its violation stays
//! (FR-280-AC-16).

use std::sync::LazyLock;

use quoin_evidence::monitoring::{Contracts, SessionKey, read_result, session_run};
use quoin_evidence::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR, record_path};
use quoin_evidence::store::{read_sessions, write_session};
use quoin_evidence::{EvidenceSource as _, MemoryEvidence, SuiteId};
use serde_json::{Value, json};

use super::choices::{Checked, Choices};

static CONTRACTS: LazyLock<Contracts> =
    LazyLock::new(|| Contracts::load().expect("the schemas compile"));

const AT: &str = "2026-03-02T09:00:00Z";

/// A session with a violation, which a changed byte must not make better.
fn document() -> Value {
    json!({
        "schema": "monitoring-session-result/v1",
        "source": "ward-records",
        "period": { "start": "2026-03-02T08:00:00Z", "end": "2026-03-02T08:20:00Z" },
        "covered_until": "2026-03-02T08:20:00Z",
        "windows": 1,
        "events": { "expected": 2, "seen": 2 },
        "subjects": { "expected": 1, "seen": 1 },
        "gaps": { "count": 0, "ranges": [] },
        "violations": {
            "count": 1,
            "positions": [{ "window_sequence": 3, "event_sequence": 1 }],
        },
        "rule": {
            "authority": "agent-ix",
            "identity": "access-logging",
            "clause": "AccessIsAudited",
            "digest": format!("sha256:{}", "1".repeat(64)),
            "request_digest": format!("sha256:{}", "2".repeat(64)),
        },
        "fsl_version": "0.3.1",
        "outcome": "violation",
        "reasons": ["rule_violated"],
    })
}

struct Stored {
    store: MemoryEvidence,
    /// The run and the document, with their paths.
    files: [(String, String); 2],
}

static STORED: LazyLock<Stored> = LazyLock::new(|| {
    let suite = SuiteId::new("SUITE-1");
    let result = read_result(&CONTRACTS, document().to_string().as_bytes()).expect("a document");
    let key = SessionKey {
        suite: suite.clone(),
        timestamp: AT.to_owned(),
        criterion: "FR-1-AC-1".to_owned(),
    };
    let mut store = MemoryEvidence::new();
    write_session(&mut store, &key, &result, None).expect("a memory store");
    let files = [RUNS_DIR, ANALYSIS_REPORTS_DIR].map(|family| {
        let path = record_path(family, &suite, AT);
        let text = store
            .read(&path)
            .expect("a memory store")
            .expect("just written");
        (path, text)
    });
    // The run is the one that the document gives.
    let digest = quoin_store::attachment::sha256_hex(files[1].1.as_bytes());
    let run = serde_json::to_value(session_run(&key, &result, &digest)).expect("a run is JSON");
    assert_eq!(
        serde_json::from_str::<Value>(&files[0].1).expect("a run"),
        run
    );
    Stored { store, files }
});

pub(crate) fn check(bytes: &[u8]) -> Checked {
    let mut choices = Choices::new(bytes);
    let mut checked = Checked::default();
    let mut store = STORED.store.clone();
    let which = choices.below(2);
    checked.has(["the run", "the document"][which]);
    let (path, before) = &STORED.files[which];
    let mut after = before.clone().into_bytes();
    for _ in 0..=choices.below(3) {
        let at = choices.place(after.len());
        match choices.below(4) {
            0 => after[at] = choices.pick(b"0123456789"),
            1 => after[at] = choices.pick(b" \"{}[],:abcdefs"),
            2 => {
                after.remove(at);
            }
            _ => after.insert(at, choices.pick(b" 0123456789\",")),
        }
    }
    // Every byte that is written here is ASCII, and so is the store.
    let after = String::from_utf8(after).expect("ASCII");
    store.write(path, after.as_bytes()).expect("a memory store");

    // White space in the run changes nothing. The run holds a digest of the
    // document's bytes, so there every change counts.
    let mut run = [&after, before].map(|text| serde_json::from_str::<Value>(text).ok());
    let is_same = after == *before || (which == 0 && run[0] == run[1]);
    // The document does not name the criterion, and FR-280-AC-16 does not say
    // that a run which names another one is refused.
    for run in run.iter_mut().flatten() {
        if let Some(criterion) = run.pointer_mut("/entries/0/traceIds/0") {
            *criterion = Value::Null;
        }
    }
    let names_another = which == 0 && !is_same && run[0] == run[1];
    checked.has(if is_same { "unchanged" } else { "changed" });
    let sessions = read_sessions(&store).map_err(|error| error.to_string());
    let broken = match &sessions {
        Err(error) => Some(format!("the store cannot be read: {error}")),
        Ok(found) => match found.sessions.as_slice() {
            // The other file still says that the rule was violated.
            [session] if !session.violation => Some("the violation is gone".to_owned()),
            [_] if names_another => None,
            [session] => {
                let is_accepted = session.error.is_none();
                (is_accepted != is_same)
                    .then(|| format!("accepted is {is_accepted}, the same is {is_same}"))
            }
            _ => Some("the session is not listed".to_owned()),
        },
    };
    checked.broken = broken.map(|broken| format!("{broken}, with {path}:\n{after}"));
    checked
}
