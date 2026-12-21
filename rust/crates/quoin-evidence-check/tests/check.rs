// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Evidence check items and tracker actions (FR-265).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_evidence_check::{
    KEY_PREFIX, Kind, SCHEMA, check, items_from_impact, items_from_report, open_issues,
};

const REPORT: &str = r#"{"documents":[
  {"id":"technical-file","gaps":[
    {"gap_kind":"missing_evidence","subject":"Risk assessment","detail":"no record cites clause 4.2"},
    {"gap_kind":"client_item_unconfirmed","subject":"Supplier list","detail":"supplied by example.invalid, not confirmed"}
  ]},
  {"id":"declaration","gaps":[
    {"gap_kind":"stale_evidence","subject":"Test report","detail":"attested before the last change"}
  ]},
  {"id":"user-manual","gaps":[]}
]}"#;

const IMPACT: &str = r#"{"head":"abc123","clauses":[
  {"set":"example.invalid/std@1","clause":"C-1","evidence":"stale","mapped_by":["CTRL-1"]},
  {"set":"example.invalid/std@1","clause":"C-2","evidence":"attested_after_change","mapped_by":["CTRL-1"]},
  {"set":"example.invalid/std@1","clause":"C-3","evidence":"missing","mapped_by":[]}
]}"#;

#[test]
#[trace("FR-265-AC-1")]
fn every_gap_becomes_one_item_of_the_right_kind() {
    let items = items_from_report(REPORT).unwrap();
    let kinds = items.iter().map(|item| item.kind).collect::<Vec<_>>();
    assert_eq!(kinds, [Kind::Missing, Kind::Unconfirmed, Kind::Stale]);
    let impact = items_from_impact(IMPACT).unwrap();
    let subjects = impact
        .iter()
        .map(|item| item.subject.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        subjects,
        ["example.invalid/std@1 C-1", "example.invalid/std@1 C-3"]
    );
    assert_eq!(impact[0].kind, Kind::Stale);
    assert_eq!(impact[1].kind, Kind::Missing);
}

#[test]
#[trace("FR-265-AC-2")]
fn keys_are_stable_and_each_open_action_carries_its_key_line() {
    let first = check("eu-cra", items_from_report(REPORT).unwrap(), &[]);
    let second = check("eu-cra", items_from_report(REPORT).unwrap(), &[]);
    assert_eq!(first.schema, SCHEMA);
    assert_eq!(first.items, second.items);
    assert_eq!(first.actions.len(), 3);
    for action in &first.actions {
        assert_eq!(action.action, "open");
        let body = action.body.as_deref().unwrap();
        assert!(body.contains(&format!("{KEY_PREFIX}{}", action.key)));
        assert!(body.contains("Submission: eu-cra"));
    }
}

#[test]
#[trace("FR-265-AC-3")]
fn an_open_issue_stays_while_its_item_stands_and_closes_when_it_goes() {
    let items = items_from_report(REPORT).unwrap();
    let kept = items[0].key.clone();
    let open = open_issues(&format!(
        r#"[{{"key":"{kept}","id":"EX-1"}},{{"key":"{}","id":"EX-2"}}]"#,
        "0".repeat(64)
    ))
    .unwrap();
    let result = check("eu-cra", items, &open);
    let plan = result
        .actions
        .iter()
        .map(|action| (action.action.as_str(), action.id.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        plan,
        [("open", None), ("open", None), ("close", Some("EX-2"))]
    );
    assert!(result.actions.iter().all(|action| action.key != kept));
}

#[test]
#[trace("FR-265-AC-4")]
fn bad_input_is_refused() {
    assert_eq!(
        items_from_report("{}").unwrap_err().code(),
        "evidence_check.bad_input"
    );
    assert_eq!(
        items_from_impact("[]").unwrap_err().code(),
        "evidence_check.bad_input"
    );
    assert!(open_issues(r#"[{"key":"k","id":"EX-1","extra":1}]"#).is_err());
}
