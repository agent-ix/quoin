// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Streams of a ward whose numbers go on from one session to the next, and what
//! the audit says of the sessions over them.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fmt::Write as _;
use std::process::Output;

use serde_json::{Value, json};

use crate::monitoring_support::{CRITERION, HOLDS, Session, Site, WARD};

/// A time of the ward, in minutes after 08:00.
pub(crate) fn at(minute: u64) -> String {
    format!(
        "2026-03-02T{:02}:{:02}:00+01:00",
        8 + minute / 60,
        minute % 60
    )
}

/// Windows of five minutes with one audited access each, so that each window has
/// three numbers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stream {
    /// The number of the first event.
    pub(crate) first: u64,
    pub(crate) windows: u64,
    /// The minute at which the first window opens.
    pub(crate) opened: u64,
    /// The category of every access.
    pub(crate) category: &'static str,
}

impl Stream {
    pub(crate) const fn new(first: u64, windows: u64, opened: u64) -> Self {
        Self {
            first,
            windows,
            opened,
            category: "health",
        }
    }

    pub(crate) const fn about(mut self, category: &'static str) -> Self {
        self.category = category;
        self
    }

    pub(crate) fn text(self) -> String {
        let mut text = String::new();
        for window in 0..self.windows {
            let number = self.first + 3 * window;
            let opened = self.opened + 5 * window;
            let access = event(number, opened + 1, 0, self.category);
            let audit = event(number + 1, opened + 2, 1, "");
            let mut close = event(number + 2, opened + 5, 2, "");
            close["window"] = json!({ "opened": at(opened), "events": 2, "accesses": 1 });
            for line in [access, audit, close] {
                writeln!(text, "{line}").unwrap();
            }
        }
        text
    }
}

fn event(number: u64, minute: u64, kind: u8, category: &str) -> Value {
    let named = |text: &str| json!({ "kind": "string", "text": text });
    let (actor, item, action) = if kind == 2 {
        ("", "", "")
    } else {
        ("u1", "r1", "read")
    };
    json!({
        "schema": "numbered-monitor-event/v1",
        "source": "ward-records",
        "sequence": number,
        "time": at(minute),
        "observation": { "sample": {
            "kind": { "integer": kind.to_string() },
            "actor": named(actor), "item": named(item), "action": named(action),
            "classification": named(category),
        } },
    })
}

/// A site with one suite of sessions.
pub(crate) struct Ward {
    pub(crate) site: Site,
}

impl Ward {
    pub(crate) fn new() -> Self {
        Self { site: Site::new() }
    }

    /// Record a session over a stream in which the rule holds.
    pub(crate) fn watch(&self, stream: Stream, extra: &[(&str, &str)]) -> Session {
        self.told(
            stream,
            &vec![HOLDS; stream.windows.try_into().unwrap()],
            extra,
        )
    }

    /// Record a session over a stream, with what the monitor says of each window.
    pub(crate) fn told(&self, stream: Stream, steps: &[&str], extra: &[(&str, &str)]) -> Session {
        self.site.tell(steps);
        self.site.session(&stream.text(), extra)
    }

    /// Change the rule file without changing what it says. Returns the digest of
    /// the file that it replaces.
    pub(crate) fn change_rule(&self, comment: &str) -> String {
        let path = self.site.tool("access_logging.fsl");
        let before = std::fs::read(&path).unwrap();
        let mut after = before.clone();
        after.extend(format!("// {comment}\n").into_bytes());
        std::fs::write(path, after).unwrap();
        quoin_store::attachment::sha256_hex(&before)
    }

    /// Change the bytes of the request without changing what it asks. Returns the digest
    /// of the request that it replaces.
    pub(crate) fn change_request(&self) -> String {
        let path = self.site.tool("request.json");
        let before = std::fs::read(&path).unwrap();
        std::fs::write(path, [&before[..], b"\n"].concat()).unwrap();
        quoin_store::attachment::sha256_hex(&before)
    }

    /// The digest of the rule file as it is now.
    pub(crate) fn rule_digest(&self) -> String {
        let rule = std::fs::read(self.site.tool("access_logging.fsl")).unwrap();
        quoin_store::attachment::sha256_hex(&rule)
    }

    /// Nobody can find a stand-in for a source in a session, and the audit asks for
    /// the record that says so.
    fn inspect(&self) {
        let output = self
            .site
            .quoin(&["evidence", "inspect-mocks", "--suite", WARD, "--json"]);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{error}");
    }

    fn read(&self, command: &[&str]) -> Output {
        self.inspect();
        self.site.quoin(&[command, &["--module", "."]].concat())
    }

    pub(crate) fn audit(&self) -> Value {
        let output = self.read(&["evidence", "audit", "--json"]);
        serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)))
    }

    /// The text of the audit.
    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.read(&["evidence", "audit"]).stdout).unwrap()
    }

    /// The matrix, as text and as JSON.
    pub(crate) fn matrix(&self) -> (String, Value) {
        let text = String::from_utf8(self.read(&["matrix"]).stdout).unwrap();
        let json = self.read(&["matrix", "--json"]).stdout;
        (text, serde_json::from_slice(&json).unwrap())
    }

    /// The criterion is healthy, and nothing is found.
    #[track_caller]
    pub(crate) fn assert_healthy(&self) -> Value {
        let audit = self.audit();
        assert_eq!(audit["healthy"], json!([CRITERION]), "{audit}");
        audit
    }

    /// The criterion is not healthy, for one reason of this kind whose summary has
    /// these words.
    #[track_caller]
    pub(crate) fn assert_held_back(&self, kind: &str, words: &[&str]) -> Value {
        let audit = self.audit();
        assert_eq!(audit["healthy"], json!([]), "{audit}");
        let findings = audit["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1, "{audit}");
        assert_eq!(findings[0]["kind"], kind, "{audit}");
        let summary = findings[0]["summary"].as_str().unwrap();
        for word in words {
            assert!(summary.contains(word), "{word} is not in {summary}");
        }
        audit
    }
}
