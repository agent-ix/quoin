// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Runs a reader rule over generated inputs, as the auditor's reader tests do.

#![allow(clippy::panic, reason = "a test fails by a panic")]

use std::collections::BTreeSet;

use proptest::prelude::{any, prop};
use proptest::strategy::{Strategy as _, ValueTree as _};
use proptest::test_runner::{Config, TestCaseError, TestRunner};

use crate::reader_choices::Checked;

/// The rule holds on every document, and the documents have all of these.
pub(crate) fn holds(check: fn(&[u8]) -> Checked, reached: &[&str]) {
    let documents = || prop::collection::vec(any::<u8>(), 0..160);
    let mut runner = TestRunner::new(Config {
        cases: 2_000,
        failure_persistence: None,
        ..Config::default()
    });
    let outcome = runner.run(&documents(), |bytes| {
        check(&bytes)
            .broken
            .map_or(Ok(()), |broken| Err(TestCaseError::fail(broken)))
    });
    if let Err(error) = outcome {
        panic!("{error}");
    }
    let mut runner = TestRunner::deterministic();
    let mut has = BTreeSet::new();
    for _ in 0..2_000 {
        let Ok(tree) = documents().new_tree(&mut runner) else {
            panic!("no input");
        };
        has.extend(check(&tree.current()).has);
    }
    let missing: Vec<_> = reached.iter().filter(|&what| !has.contains(what)).collect();
    assert!(missing.is_empty(), "no document has {missing:?}");
}
