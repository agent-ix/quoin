// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The join a passing entry binds through and a failing one is named through
//! (FR-032-AC-29).

use ix_trace_rs::trace;
use quoin_evidence::join::ObligationJoin;
use quoin_evidence::origin::SourceState;
use quoin_evidence::types::{Outcome, RunEntry};
use quoin_quire_types::{
    CoverageMatrixBinder, CoverageMatrixCriterion, CoverageMatrixRequirement, Obligation,
};

const ID: &str = "FR-9-AC-1";

fn binder((path, name): (&str, &str)) -> CoverageMatrixBinder {
    CoverageMatrixBinder {
        path: path.to_owned(),
        line: 1,
        column: 1,
        qualified_name: name.to_owned(),
        kind: "test_function".to_owned(),
        ignored: false,
        gated: false,
    }
}

/// A criterion id, a named test case, and the matrix's symbol unless its file is
/// unknown and more than one file has it.
#[trace("FR-032-AC-29")]
#[test]
fn an_entry_is_joined_by_id_test_case_or_an_unambiguous_symbol() {
    let obligations = [Obligation {
        id: ID.to_owned(),
        identity: None,
        document: None,
        statement: "the system SHALL do the thing".to_owned(),
        target_ids: Some(vec!["TC-1".to_owned()]),
        method: None,
        criticality: None,
        parameters: None,
    }];
    let binders = [
        ("a.rs", "once"),
        ("a.rs", "twice"),
        ("b.rs", "twice"),
        ("a.rs", "placed"),
        ("b.rs", "placed"),
    ];
    let matrix = [CoverageMatrixRequirement {
        document: "spec/FR-9.md".to_owned(),
        carried: None,
        criteria: vec![CoverageMatrixCriterion {
            test_case_binders: None,
            id: ID.to_owned(),
            method: None,
            binders: binders.into_iter().map(binder).collect(),
            identity: None,
            unbacked_claims: Vec::new(),
            status: "tagged".to_owned(),
        }],
    }];
    // Every file was read, and the matrix names all the tests.
    let mut source = SourceState::default();
    source.set_scanned(&[]);
    let join = ObligationJoin::new(&obligations, &matrix, &source);
    let entry = |symbol, path: Option<&str>, id: Option<&str>| RunEntry {
        path: path.map(str::to_owned),
        trace_ids: id.map(|id| vec![id.to_owned()]),
        ..RunEntry::new(symbol, Outcome::Fail)
    };
    for (entry, joined) in [
        (entry("x", None, Some(ID)), true),
        (entry("x", None, Some("TC-1")), true),
        (entry("x", None, Some("FR-404-AC-1")), false),
        (entry("once", None, None), true),
        (entry("twice", None, None), false),
        (entry("placed", Some("b.rs"), None), true),
        (entry("placed", Some("c.rs"), None), false),
    ] {
        let found = join.obligations_of(&entry);
        assert_eq!(found.contains(ID), joined, "{entry:?}");
        assert_eq!(found.len(), usize::from(joined), "{entry:?}");
    }
}
