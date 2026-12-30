// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-293 acceptance over synthetic approvals and logs.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_core::access_comparison::{
    ComparisonError, ComparisonReport, ComparisonRequest, CoverageState, Entry, LOG_SCHEMA, Line,
    List, LogProblem, NUMBERS_NOT_JUDGED, Problem, Reason, compare,
};
use quoin_core::error::CoreErrorCode;
use quoin_jsonschema::SchemaValidator;
use quoin_quire::paths::{
    Address, Corpus, Coverage, Dating, Observation, QueryMember, ReportStatus, SnapshotDocuments,
    UtcTime,
};
use quoin_quire::{ModuleRoot, ModuleSelection, ScopeRoot};
use serde_json::{Value, json};

use super::{access_modules, field_lineage::FAMILIES};

const REPO: &str = "example/plant";

/// The approved records: `VENDOR` can read `PUMP` as a member of `CREW` from
/// 09:00 to 11:00, and the readings go to `STORE`.
const RECORDS: &[(&str, &str)] = &[
    ("VENDOR", "type: principal\nprincipal_kind: person"),
    ("CLERK", "type: principal\nprincipal_kind: person"),
    ("CHIEF", "type: principal\nprincipal_kind: person"),
    (
        "CREW",
        "type: access_group\ntenant: cedar\nrelationships:\n  - {type: owned_by_principal, target: CHIEF}\n  - {type: has_member, target: VENDOR}",
    ),
    ("PUMP", "type: asset\ntenant: cedar\nasset_type: hardware"),
    ("VALVE", "type: asset\ntenant: cedar\nasset_type: hardware"),
    (
        "PERM-READ",
        "type: permission\ntenant: cedar\nverb: read\nrelationships:\n  - {type: acts_on, target: PUMP}",
    ),
    (
        "PERM-OPEN",
        "type: permission\ntenant: cedar\nverb: open\nrelationships:\n  - {type: acts_on, target: PUMP}",
    ),
    (
        "G-READ",
        "type: grant\ntenant: cedar\ndecision: allow\nvalidity_interval: {start: '2026-12-21T09:00:00Z', end: '2026-12-21T11:00:00Z'}\nrelationships:\n  - {type: granted_to, target: CREW}\n  - {type: confers_permission, target: PERM-READ}\n  - {type: applies_to_scope, target: PUMP}\n  - {type: approval_participant, target: 'ix://example/plant/CLERK'}\n  - {type: approval_participant, target: 'ix://example/plant/CHIEF'}",
    ),
    ("SENSOR", "type: data_schema"),
    (
        "STORE",
        "type: data_sink\nkind: datastore\nprocessor_agreement: covered",
    ),
    (
        "LAKE",
        "type: data_sink\nkind: datastore\nprocessor_agreement: covered",
    ),
    (
        "READING",
        "type: data_field\nfield_path: payload.reading\nrelationships:\n  - {type: located_in, target: SENSOR}",
    ),
    (
        "STORED",
        "type: data_field\nfield_path: payload.stored\nrelationships:\n  - {type: located_in, target: STORE}",
    ),
    (
        "MAP-STORE",
        "type: field_mapping\nkind: transform\noperation: copy\nrelationships:\n  - {type: maps_from, target: READING}\n  - {type: maps_to, target: STORED}",
    ),
];

const END: &str = "end: '2026-12-21T11:00:00Z'";
const APPROVALS: &str = "\n  - {type: approval_participant, target: 'ix://example/plant/CLERK'}\n  - {type: approval_participant, target: 'ix://example/plant/CHIEF'}";
const MEMBER: &str = "\n  - {type: has_member, target: VENDOR}";

/// The files of an approved snapshot, which a test can alter.
#[derive(Clone)]
struct Approved(Vec<(PathBuf, String)>);

impl Approved {
    fn new() -> Self {
        Self(
            (RECORDS.iter())
                .map(|(id, fields)| {
                    let kind = fields
                        .lines()
                        .next()
                        .and_then(|line| line.strip_prefix("type: "))
                        .expect("record type");
                    let text = format!(
                        "---\nid: {id}\ntitle: {id}\nobject: {kind}\n{fields}\n---\n# {id}\n"
                    );
                    (PathBuf::from(format!("spec/{id}.md")), text)
                })
                .collect(),
        )
    }

    fn file(&mut self, id: &str) -> &mut String {
        let path = PathBuf::from(format!("spec/{id}.md"));
        let found = self.0.iter_mut().find(|(file, _)| *file == path);
        &mut found.expect("record of the fixture").1
    }

    fn replace(mut self, id: &str, before: &str, after: &str) -> Self {
        let text = self.file(id);
        assert!(text.contains(before), "cannot alter {id}: {before}");
        *text = text.replacen(before, after, 1);
        self
    }

    /// Cut a record off before its relations.
    fn cut(mut self, id: &str) -> Self {
        let text = self.file(id);
        let end = text.find("relationships:").expect("relations");
        text.truncate(end);
        self
    }

    fn corpus(self) -> Corpus {
        self.dated(Dating::MadeForTheQuery)
    }

    /// The records as observed for the time from `start` to `end`.
    fn observed(self, start: &str, end: &str) -> Corpus {
        let time = |clock| UtcTime::parse(&at(clock)).expect("UTC time");
        self.dated(Dating::Observed(Observation {
            observed_at: time(start),
            fresh_until: time(end),
        }))
    }

    fn dated(self, dating: Dating) -> Corpus {
        let scratch = tempfile::tempdir().expect("scope directory");
        let modules = access_modules::roots(scratch.path(), FAMILIES)
            .iter()
            .map(ModuleRoot::open)
            .collect::<Result<Vec<_>, _>>()
            .expect("module roots");
        Corpus::from_documents(
            &ModuleSelection::Closed(modules),
            &ScopeRoot::open(scratch.path()).expect("scope"),
            vec![SnapshotDocuments {
                snapshot: QueryMember {
                    repo: REPO.to_owned(),
                    revision: "approved-1".to_owned(),
                    coverage: Coverage::Complete,
                },
                dating,
                documents: self.0,
            }],
        )
        .expect("approved corpus")
    }
}

fn at(clock: &str) -> String {
    format!("2026-12-21T{clock}Z")
}

fn period(start: &str, end: &str) -> Value {
    json!({ "start": at(start), "end": at(end) })
}

fn approved(in_force: &Value) -> Value {
    json!({
        "in_force": in_force,
        "members": [{
            "snapshot": { "repo": REPO, "revision": "approved-1", "coverage": "complete" },
            "observation": { "observed_at": in_force["start"], "fresh_until": in_force["end"] },
            "root": "approved",
        }],
    })
}

/// One source without clock tolerance over the window from 09:00 to 11:30.
fn request() -> Value {
    json!({
        "scope": "cedar",
        "window": period("09:00:00", "11:30:00"),
        "limits": { "max_depth": 12, "max_paths": 100, "max_work": 10_000 },
        "approved": [approved(&period("08:00:00", "12:00:00"))],
        "names": {
            "actors": {
                "jo": "ix://example/plant/VENDOR",
                "clerk": "ix://example/plant/CLERK",
                "ghost": "ix://example/plant/NOBODY",
            },
            "actions": {
                "Read": { "verb": "read", "sends_data": true },
                "Open": { "verb": "open", "sends_data": false },
                "Calibrate": { "verb": "calibrate", "sends_data": false },
            },
            "items": {
                "P-1": "ix://example/plant/PUMP",
                "V-2": "ix://example/plant/VALVE",
                "X-9": "ix://example/plant/MISSING",
            },
            "destinations": {
                "store": "ix://example/plant/STORE",
                "lake": "ix://example/plant/LAKE",
            },
        },
        "flows": [{
            "asset": "ix://example/plant/PUMP",
            "verb": "read",
            "field": "ix://example/plant/READING",
        }],
        "sources": [{
            "name": "gateway",
            "items": ["P-1"],
            "clock_tolerance_seconds": 0,
            "logs": ["gateway.jsonl"],
        }],
    })
}

/// An executed read of the pump that goes to the store.
fn read(id: &str, clock: &str) -> Value {
    json!({
        "id": id, "time": at(clock), "actor": "jo", "action": "Read", "item": "P-1",
        "event": "executed", "destination": "store",
    })
}

/// `row` with other or further members. `null` takes one away.
fn with(mut row: Value, members: &Value) -> Value {
    for (name, value) in members.as_object().expect("members") {
        row[name] = value.clone();
    }
    row.as_object_mut()
        .expect("row")
        .retain(|_, value| !value.is_null());
    row
}

fn open(id: &str, clock: &str, members: &Value) -> Value {
    let plain = json!({ "action": "Open", "destination": null });
    with(with(read(id, clock), &plain), members)
}

fn header() -> Value {
    json!({
        "schema": "quoin.activity-log/v1",
        "export_id": "EXPORT-1",
        "source": "gateway",
        "exported_at": at("12:00:00"),
        "items": ["P-1"],
        "coverage": { "complete": [period("08:00:00", "12:00:00")] },
    })
}

fn log_of(header: &Value, rows: &[Value]) -> String {
    let mut lines = vec![json!({ "log": header }).to_string()];
    lines.extend(rows.iter().map(|row| json!({ "row": row }).to_string()));
    lines.push(json!({ "end": { "rows": rows.len() } }).to_string());
    lines.join("\n") + "\n"
}

fn log(rows: &[Value]) -> String {
    log_of(&header(), rows)
}

fn attempt(
    request: &Value,
    approved: Vec<Approved>,
    logs: &[&[&str]],
) -> Result<ComparisonReport, ComparisonError> {
    let request = ComparisonRequest::read(&request.to_string())?;
    let corpora: Vec<_> = approved.into_iter().map(Approved::corpus).collect();
    let logs: Vec<Vec<Vec<u8>>> = (logs.iter())
        .map(|logs| logs.iter().map(|log| log.as_bytes().to_vec()).collect())
        .collect();
    compare(&request, &corpora, &logs)
}

fn run(request: &Value, approved: Vec<Approved>, log: &str) -> ComparisonReport {
    attempt(request, approved, &[&[log]]).expect("comparison report")
}

/// The report for the plain request and the plain approvals.
fn plain(rows: &[Value]) -> ComparisonReport {
    run(&request(), vec![Approved::new()], &log(rows))
}

fn entry<'a>(report: &'a ComparisonReport, id: &str) -> &'a Entry {
    let mut found = (report.entries.iter()).filter(|entry| entry.rows[0].id == id);
    let first = found.next().expect("entry of the row");
    assert!(found.next().is_none(), "{id} has two entries");
    first
}

fn lists(report: &ComparisonReport, id: &str) -> Vec<List> {
    entry(report, id).lists.iter().copied().collect()
}

fn reasons(report: &ComparisonReport, id: &str) -> Vec<Reason> {
    let entry = entry(report, id);
    assert_eq!(
        entry.lists.contains(&List::Undecided),
        !entry.reasons.is_empty(),
        "{id}"
    );
    assert!(!entry.lists.contains(&List::AllowedAndDone) || entry.reasons.is_empty());
    entry.reasons.iter().copied().collect()
}

/// Problems by line.
type Problems = Vec<(Option<usize>, LogProblem)>;

fn problems(report: &ComparisonReport) -> Problems {
    (report.problems.iter())
        .map(|found| (found.line, found.problem))
        .collect()
}

fn code(report: &ComparisonReport) -> Option<CoreErrorCode> {
    report.qualification().map(|finding| finding.code)
}

#[test]
#[trace("FR-293-AC-1")]
fn each_reported_action_is_in_the_list_that_it_belongs_to() {
    let report = plain(&[
        read("R-ALLOWED", "09:10:00"),
        with(
            read("R-OTHER-ITEM", "09:20:00"),
            &json!({ "item": "V-2", "destination": "lake" }),
        ),
        with(read("R-USB", "09:30:00"), &json!({ "destination": "usb" })),
        open(
            "R-DENIED",
            "09:40:00",
            &json!({ "event": "denied", "attempt": "A-4" }),
        ),
        open("R-OPENED", "09:41:00", &json!({ "attempt": "A-4" })),
        open(
            "R-REFUSED",
            "09:50:00",
            &json!({ "event": "denied", "attempt": "A-5" }),
        ),
    ]);
    assert_eq!(lists(&report, "R-ALLOWED"), [List::AllowedAndDone]);
    assert_eq!(
        lists(&report, "R-OTHER-ITEM"),
        [List::DoneWithoutPermission]
    );
    assert_eq!(lists(&report, "R-USB"), [List::SentToUnexpectedPlace]);
    assert_eq!(
        lists(&report, "R-OPENED"),
        [List::DoneWithoutPermission, List::DeniedButDone]
    );
    assert_eq!(lists(&report, "R-REFUSED"), [List::DeniedNotReportedDone]);
    assert_eq!(report.entries.len(), 5);

    let grants: Vec<_> = (entry(&report, "R-ALLOWED").grants.iter())
        .map(Address::as_str)
        .collect();
    assert_eq!(grants, ["ix://example/plant/G-READ"]);
    let opened: Vec<_> = (entry(&report, "R-OPENED").rows.iter())
        .map(|row| (row.id.as_str(), row.time.as_deref()))
        .collect();
    assert_eq!(
        opened,
        [
            ("R-OPENED", Some("2026-12-21T09:41:00Z")),
            ("R-DENIED", Some("2026-12-21T09:40:00Z")),
        ]
    );
    assert_eq!(report.status, ReportStatus::Complete);
    assert_eq!(code(&report), Some(CoreErrorCode::Rejected));
}

#[test]
#[trace("FR-293-AC-2")]
fn a_grant_counts_from_its_start_to_its_end_or_revocation() {
    let rows = [
        read("R-START", "09:00:00"),
        read("R-MIDDLE", "10:00:00"),
        read("R-LAST", "10:59:59"),
        read("R-END", "11:00:00"),
    ];
    let done = |report: &ComparisonReport| -> Vec<bool> {
        (["R-START", "R-MIDDLE", "R-LAST", "R-END"].iter())
            .map(|id| match lists(report, id).as_slice() {
                [List::AllowedAndDone] => true,
                other => {
                    assert_eq!(other, [List::DoneWithoutPermission], "{id}");
                    false
                }
            })
            .collect()
    };
    assert_eq!(done(&plain(&rows)), [true, true, true, false]);

    let revoked = Approved::new().replace(
        "G-READ",
        "decision: allow",
        "decision: allow\nrevoked_at: '2026-12-21T10:00:00Z'",
    );
    let report = run(&request(), vec![revoked], &log(&rows));
    assert_eq!(done(&report), [true, false, false, false]);
}

#[test]
#[trace("FR-293-AC-2")]
fn membership_comes_from_the_approved_period_that_holds_the_time() {
    let mut request = request();
    request["approved"] = json!([
        approved(&period("10:00:00", "10:30:00")),
        approved(&period("08:00:00", "10:00:00")),
    ]);
    let left = Approved::new().replace("CREW", MEMBER, "");
    let report = run(
        &request,
        vec![left, Approved::new()],
        &log(&[
            read("R-MEMBER", "09:59:59"),
            read("R-LEFT", "10:00:00"),
            read("R-NOTHING", "10:30:00"),
        ]),
    );
    assert_eq!(lists(&report, "R-MEMBER"), [List::AllowedAndDone]);
    assert_eq!(lists(&report, "R-LEFT"), [List::DoneWithoutPermission]);
    assert_eq!(reasons(&report, "R-NOTHING"), [Reason::NoAccessInForce]);
}

#[test]
#[trace("FR-293-AC-3")]
fn a_change_within_the_clock_tolerance_leaves_a_row_undecided() {
    let rows = log(&[
        read("R-FAR", "09:59:49"),
        read("R-PERIOD", "09:59:56"),
        read("R-GRANT", "10:59:56"),
    ]);
    let mut request = request();
    request["approved"] = json!([
        approved(&period("08:00:00", "10:00:00")),
        approved(&period("10:00:00", "12:00:00")),
    ]);
    // In the first period the vendor is no member, in the second one it is.
    let snapshots = || vec![Approved::new().replace("CREW", MEMBER, ""), Approved::new()];
    let exact = run(&request, snapshots(), &rows);
    assert_eq!(lists(&exact, "R-PERIOD"), [List::DoneWithoutPermission]);
    assert_eq!(lists(&exact, "R-GRANT"), [List::AllowedAndDone]);

    request["sources"][0]["clock_tolerance_seconds"] = json!(5);
    let tolerant = run(&request, snapshots(), &rows);
    assert_eq!(lists(&tolerant, "R-FAR"), [List::DoneWithoutPermission]);
    for id in ["R-PERIOD", "R-GRANT"] {
        assert_eq!(lists(&tolerant, id), [List::Undecided], "{id}");
        assert_eq!(reasons(&tolerant, id), [Reason::NearAChange], "{id}");
    }
}

#[test]
#[trace("FR-293-AC-3")]
fn a_change_inside_a_second_is_exact() {
    let halved = Approved::new().replace("G-READ", END, "end: '2026-12-21T11:00:00.500Z'");
    let report = run(
        &request(),
        vec![halved],
        &log(&[
            read("R-BEFORE", "11:00:00.499"),
            read("R-AFTER", "11:00:00.500"),
        ]),
    );
    assert_eq!(lists(&report, "R-BEFORE"), [List::AllowedAndDone]);
    assert_eq!(lists(&report, "R-AFTER"), [List::DoneWithoutPermission]);
}

#[test]
#[trace("FR-293-AC-4")]
fn an_actor_action_or_item_that_nobody_knows_is_named() {
    for (members, reason) in [
        (json!({ "actor": "stranger" }), Reason::UnknownActor),
        (json!({ "actor": "ghost" }), Reason::UnknownActor),
        (json!({ "actor": null }), Reason::UnknownActor),
        (json!({ "action": "Paint" }), Reason::UnknownAction),
        (json!({ "action": "Calibrate" }), Reason::UnknownAction),
        (json!({ "action": null }), Reason::UnknownAction),
        (json!({ "item": "Q-7" }), Reason::UnknownItem),
        (json!({ "item": "X-9" }), Reason::UnknownItem),
        (json!({ "item": null }), Reason::UnknownItem),
    ] {
        let report = plain(&[open("R-1", "09:10:00", &members)]);
        assert_eq!(lists(&report, "R-1"), [List::Undecided], "{members}");
        assert_eq!(reasons(&report, "R-1"), [reason], "{members}");
        assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
    }
}

#[test]
#[trace("FR-293-AC-4")]
fn a_name_that_nobody_knows_is_named_where_no_approval_decides() {
    let mut request = request();
    request["approved"] = json!([approved(&period("08:00:00", "11:00:00"))]);
    let judge = |members: &Value| {
        let row = open("R-1", "11:10:00", members);
        run(&request, vec![Approved::new()], &log(&[row]))
    };
    let known = judge(&json!({ "event": "denied" }));
    assert_eq!(lists(&known, "R-1"), [List::DeniedNotReportedDone]);
    assert_eq!(code(&known), None);
    for (member, word, reason) in [
        ("actor", json!("stranger"), Reason::UnknownActor),
        ("actor", json!("ghost"), Reason::UnknownActor),
        ("actor", json!(null), Reason::UnknownActor),
        ("action", json!("Calibrate"), Reason::UnknownAction),
        ("action", json!(null), Reason::UnknownAction),
        ("item", json!("X-9"), Reason::UnknownItem),
        ("item", json!(null), Reason::UnknownItem),
    ] {
        let denied = judge(&json!({ member: word, "event": "denied" }));
        assert_eq!(lists(&denied, "R-1"), [List::Undecided], "{member}: {word}");
        assert_eq!(reasons(&denied, "R-1"), [reason], "{member}: {word}");
        assert_eq!(code(&denied), Some(CoreErrorCode::Inconclusive));

        let done = judge(&json!({ member: word }));
        let expected = [reason, Reason::NoAccessInForce];
        assert_eq!(reasons(&done, "R-1"), expected, "{member}: {word}");

        let untimed = judge(&json!({ member: word, "time": "yesterday" }));
        let expected = [reason, Reason::TimeUnreadable];
        assert_eq!(reasons(&untimed, "R-1"), expected, "{member}: {word}");
    }
}

#[test]
#[trace("FR-293-AC-4")]
fn a_name_that_only_one_side_of_a_change_knows_is_named() {
    let mut request = request();
    request["approved"] = json!([
        approved(&period("08:00:00", "10:00:00")),
        approved(&period("10:00:00", "12:00:00")),
    ]);
    request["names"]["actors"]["guest"] = json!("ix://example/plant/GUEST");
    request["sources"][0]["clock_tolerance_seconds"] = json!(5);
    let mut invited = Approved::new();
    invited.0.push((
        PathBuf::from("spec/GUEST.md"),
        "---\nid: GUEST\ntitle: GUEST\nobject: principal\ntype: principal\nprincipal_kind: person\n---\n# GUEST\n".to_owned(),
    ));
    let denied = |attempt: &str| json!({ "actor": "guest", "event": "denied", "attempt": attempt });
    let report = run(
        &request,
        vec![invited, Approved::new()],
        &log(&[
            open("R-KNOWN", "09:50:00", &denied("A-1")),
            open("R-NEAR", "09:59:56", &denied("A-2")),
            open(
                "R-DONE",
                "09:59:57",
                &json!({ "actor": "guest", "attempt": "A-3" }),
            ),
        ]),
    );
    assert_eq!(lists(&report, "R-KNOWN"), [List::DeniedNotReportedDone]);
    assert_eq!(reasons(&report, "R-NEAR"), [Reason::UnknownActor]);
    assert_eq!(
        reasons(&report, "R-DONE"),
        [Reason::UnknownActor, Reason::NearAChange]
    );
}

#[test]
#[trace("FR-293-AC-5")]
fn a_time_that_cannot_be_compared_keeps_its_row_in_the_report() {
    for (time, reason) in [
        (json!(null), Reason::TimeNotStated),
        (json!("2026-12-21T09:10:00"), Reason::TimeWithoutZone),
        (json!("yesterday"), Reason::TimeUnreadable),
        (json!("2026-02-30T09:10:00Z"), Reason::TimeUnreadable),
        (json!(at("12:00:01")), Reason::TimeAfterExport),
    ] {
        let report = plain(&[with(read("R-1", "09:10:00"), &json!({ "time": time }))]);
        assert_eq!(lists(&report, "R-1"), [List::Undecided], "{time}");
        assert_eq!(reasons(&report, "R-1"), [reason], "{time}");
        assert_eq!(entry(&report, "R-1").rows[0].time.as_deref(), time.as_str());
        assert!(report.outside_window.is_empty());
    }
    let report = plain(&[read("R-EARLY", "08:59:59"), read("R-LATE", "11:30:00")]);
    assert_eq!(report.entries, []);
    let outside: Vec<_> = (report.outside_window.iter())
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(outside, ["R-EARLY", "R-LATE"]);
}

#[test]
#[trace("FR-293-AC-6")]
fn a_place_is_unexpected_only_beside_a_complete_flow() {
    let rows = [
        with(read("R-USB", "09:10:00"), &json!({ "destination": "usb" })),
        with(
            read("R-LAKE", "09:11:00"),
            &json!({ "destination": "lake" }),
        ),
        with(read("R-NONE", "09:12:00"), &json!({ "destination": null })),
        open("R-OPEN", "09:13:00", &json!({ "destination": "store" })),
    ];
    let whole = plain(&rows);
    assert_eq!(lists(&whole, "R-USB"), [List::SentToUnexpectedPlace]);
    assert_eq!(lists(&whole, "R-LAKE"), [List::SentToUnexpectedPlace]);
    assert_eq!(reasons(&whole, "R-NONE"), [Reason::DestinationNotStated]);
    assert!(lists(&whole, "R-OPEN").contains(&List::SentToUnexpectedPlace));

    let cut = run(
        &request(),
        vec![Approved::new().cut("MAP-STORE")],
        &log(&rows),
    );
    for id in ["R-USB", "R-LAKE"] {
        assert!(reasons(&cut, id).contains(&Reason::FlowUnknown), "{id}");
        assert_eq!(lists(&cut, id), [List::Undecided], "{id}");
    }

    let mut request = request();
    request["flows"] = json!([]);
    let unnamed = run(&request, vec![Approved::new()], &log(&rows));
    assert_eq!(reasons(&unnamed, "R-USB"), [Reason::FlowNotNamed]);
}

#[test]
#[trace("FR-293-AC-6", "FR-293-AC-8")]
fn a_destination_that_only_another_row_states_is_not_lost() {
    let judge = |sends_data: bool, asked: Value, done: Value| {
        let mut request = request();
        request["names"]["actions"]["Read"]["sends_data"] = json!(sends_data);
        let asked = json!({ "event": "attempted", "attempt": "A-1", "destination": asked });
        let done = json!({ "attempt": "A-1", "destination": done });
        let rows = [
            with(read("R-ASKED", "09:10:00"), &asked),
            with(read("R-DONE", "09:10:01"), &done),
        ];
        run(&request, vec![Approved::new()], &log(&rows))
    };
    let same = judge(true, json!("store"), json!("store"));
    assert_eq!(lists(&same, "R-DONE"), [List::AllowedAndDone]);
    assert_eq!(code(&same), None);
    assert!(same.to_markdown().contains("`R-ASKED` attempted |"));

    let hidden = judge(false, json!("usb"), json!(null));
    assert_eq!(lists(&hidden, "R-DONE"), [List::SentToUnexpectedPlace]);
    assert_eq!(entry(&hidden, "R-DONE").destination.as_deref(), Some("usb"));
    assert_eq!(code(&hidden), Some(CoreErrorCode::Rejected));

    for (asked, done, reason) in [
        ("usb", json!("store"), Reason::RowsDisagree),
        ("store", json!(null), Reason::DestinationNotStated),
        ("usb", json!(null), Reason::DestinationNotStated),
    ] {
        let report = judge(true, json!(asked), done);
        assert_eq!(reasons(&report, "R-DONE"), [reason], "{asked}");
        assert_eq!(lists(&report, "R-DONE"), [List::Undecided], "{asked}");
        assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive), "{asked}");
        let rows = &entry(&report, "R-DONE").rows;
        assert_eq!(rows[1].destination.as_deref(), Some(asked));
        let shown = format!("`R-ASKED` attempted to `{asked}` |");
        assert!(report.to_markdown().contains(&shown), "{shown}");
    }

    // Two executions of one attempt have a place each and do not disagree.
    let once = json!({ "attempt": "A-1" });
    let usb = json!({ "attempt": "A-1", "destination": "usb" });
    let report = plain(&[
        with(read("R-STORE", "09:10:00"), &once),
        with(read("R-USB", "09:10:01"), &usb),
    ]);
    assert_eq!(lists(&report, "R-STORE"), [List::AllowedAndDone]);
    assert_eq!(lists(&report, "R-USB"), [List::SentToUnexpectedPlace]);
}

#[test]
#[trace("FR-293-AC-15")]
fn a_condition_counts_in_its_approved_period_and_is_shown() {
    let stated = |start: &str, end: &str, satisfied: bool| {
        let mut entry = approved(&period(start, end));
        entry["conditions"] = json!([{
            "grant": "ix://example/plant/G-READ",
            "condition": "escort present",
            "satisfied": satisfied,
        }]);
        entry
    };
    let mut request = request();
    request["approved"] = json!([
        approved(&period("10:00:00", "12:00:00")),
        stated("08:00:00", "09:30:00", true),
        stated("09:30:00", "10:00:00", false),
    ]);
    let escorted = Approved::new().replace(
        "G-READ",
        "decision: allow",
        "decision: allow\ncondition: escort present",
    );
    let rows = [
        read("R-HELD", "09:10:00"),
        read("R-FAILED", "09:40:00"),
        read("R-SILENT", "10:10:00"),
    ];
    let report = run(&request, vec![escorted; 3], &log(&rows));
    assert_eq!(lists(&report, "R-HELD"), [List::AllowedAndDone]);
    assert_eq!(lists(&report, "R-FAILED"), [List::DoneWithoutPermission]);
    assert_eq!(reasons(&report, "R-SILENT"), [Reason::AccessUnknown]);

    let held = entry(&report, "R-HELD");
    assert_eq!(held.grants.len(), 1);
    assert_eq!(held.conditional_grants, held.grants);
    let answers: Vec<Vec<bool>> = (report.approved.iter())
        .map(|entry| {
            entry
                .conditions
                .iter()
                .map(|input| input.satisfied)
                .collect()
        })
        .collect();
    assert_eq!(answers, [vec![], vec![true], vec![false]]);
    let text = report.to_markdown();
    for line in [
        "allowed by `ix://example/plant/G-READ` on a stated condition |",
        "### Conditions that Quoin did not check",
        "| 2026-12-21T08:00:00Z | 2026-12-21T09:30:00Z | `ix://example/plant/G-READ` | `escort present` | yes |",
        "| 2026-12-21T09:30:00Z | 2026-12-21T10:00:00Z | `ix://example/plant/G-READ` | `escort present` | no |",
        "whether the condition of a grant held",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }

    let plain = plain(&[read("R-1", "09:10:00")]);
    assert_eq!(entry(&plain, "R-1").conditional_grants, BTreeSet::new());
    let text = plain.to_markdown();
    assert!(!text.contains("on a stated condition") && !text.contains("### Conditions"));
}

#[test]
#[trace("FR-293-AC-7")]
fn an_incomplete_or_unapproved_answer_does_not_allow() {
    let rows = log(&[read("R-1", "09:10:00")]);
    let cut = run(&request(), vec![Approved::new().cut("PERM-OPEN")], &rows);
    assert_eq!(reasons(&cut, "R-1"), [Reason::AccessUnknown]);
    assert!(
        (cut.approved[0].gaps.iter())
            .any(|gap| gap.reference.as_deref() == Some("spec/PERM-OPEN.md")),
        "{:#?}",
        cut.approved[0].gaps
    );
    assert!(cut.to_markdown().contains("`spec/PERM-OPEN.md`"));

    let nobody = Approved::new().replace("G-READ", APPROVALS, "");
    let report = run(&request(), vec![nobody], &rows);
    assert_eq!(reasons(&report, "R-1"), [Reason::AccessNotApproved]);
}

#[test]
#[trace("FR-293-AC-8")]
fn an_open_or_contradictory_attempt_is_undecided() {
    let denied = json!({ "event": "denied", "destination": null });
    let report = plain(&[
        with(
            read("R-ASKED", "09:05:00"),
            &json!({ "event": "attempted", "attempt": "A-1", "destination": null }),
        ),
        with(read("R-DENIED", "09:10:00"), &denied),
        with(read("R-DONE", "09:11:00"), &json!({ "attempt": "A-2" })),
    ]);
    assert_eq!(reasons(&report, "R-ASKED"), [Reason::NoOutcomeReported]);
    assert_eq!(reasons(&report, "R-DENIED"), [Reason::DenialNotLinked]);
    assert_eq!(reasons(&report, "R-DONE"), [Reason::DenialNotLinked]);

    // An earlier execution and one of another attempt are not the denied one.
    let report = plain(&[
        with(read("R-BEFORE", "09:09:00"), &json!({ "attempt": "A-0" })),
        with(read("R-DENIED", "09:10:00"), &denied),
    ]);
    assert_eq!(lists(&report, "R-BEFORE"), [List::AllowedAndDone]);
    assert_eq!(lists(&report, "R-DENIED"), [List::DeniedNotReportedDone]);
    let other = with(denied, &json!({ "attempt": "A-1" }));
    let report = plain(&[
        with(read("R-DENIED", "09:10:00"), &other),
        with(read("R-DONE", "09:11:00"), &json!({ "attempt": "A-2" })),
    ]);
    assert_eq!(lists(&report, "R-DENIED"), [List::DeniedNotReportedDone]);
    assert_eq!(lists(&report, "R-DONE"), [List::AllowedAndDone]);

    let report = plain(&[
        with(
            read("R-ASKED", "09:20:00"),
            &json!({ "event": "attempted", "attempt": "A-3", "actor": "clerk" }),
        ),
        with(read("R-DONE", "09:21:00"), &json!({ "attempt": "A-3" })),
        read("R-TWICE", "09:30:00"),
        read("R-TWICE", "09:31:00"),
    ]);
    assert_eq!(reasons(&report, "R-DONE"), [Reason::RowsDisagree]);
    let twice: Vec<_> = (report.entries.iter())
        .filter(|entry| entry.rows[0].id == "R-TWICE")
        .collect();
    assert_eq!(twice.len(), 2);
    assert!(
        (twice.iter()).all(|entry| entry.reasons == BTreeSet::from([Reason::RowsDisagree])),
        "{twice:#?}"
    );
}

#[test]
#[trace("FR-293-AC-8")]
fn each_denial_of_an_attempt_can_belong_to_a_later_execution() {
    let denied = json!({ "event": "denied", "attempt": "A-1", "destination": null });
    let report = plain(&[
        read("R-BEFORE", "09:59:00"),
        with(read("R-FIRST", "10:00:00"), &denied),
        read("R-BETWEEN", "10:05:00"),
        with(read("R-LAST", "10:10:00"), &denied),
    ]);
    assert_eq!(lists(&report, "R-BEFORE"), [List::AllowedAndDone]);
    assert_eq!(reasons(&report, "R-BETWEEN"), [Reason::DenialNotLinked]);
    assert_eq!(reasons(&report, "R-LAST"), [Reason::DenialNotLinked]);
    assert_eq!(report.entries.len(), 3);
    assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
}

#[test]
#[trace("FR-293-AC-8")]
fn a_denial_and_an_execution_from_two_sources_stay_open() {
    let mut request = request();
    let mut second = request["sources"][0].clone();
    second["name"] = json!("historian");
    second["logs"] = json!(["historian.jsonl"]);
    request["sources"]
        .as_array_mut()
        .expect("sources")
        .push(second);
    let denied = json!({ "event": "denied", "attempt": "A-1", "destination": null });
    let gateway = log(&[with(read("R-DENIED", "10:00:00"), &denied)]);
    let historian = with(header(), &json!({ "source": "historian" }));
    let judge = |attempt_id: &str, clock: &str| {
        let row = with(read("R-DONE", clock), &json!({ "attempt": attempt_id }));
        let done = log_of(&historian, &[row]);
        let logs: [&[&str]; 2] = [&[gateway.as_str()], &[done.as_str()]];
        attempt(&request, vec![Approved::new()], &logs).expect("report over two sources")
    };
    // Each source numbers its attempts itself, so the same id says nothing.
    for attempt_id in ["A-1", "A-2"] {
        let later = judge(attempt_id, "10:05:00");
        assert_eq!(later.entries.len(), 2, "{attempt_id}");
        for id in ["R-DENIED", "R-DONE"] {
            assert_eq!(reasons(&later, id), [Reason::DenialNotLinked], "{id}");
            assert_eq!(lists(&later, id), [List::Undecided], "{id}");
            assert_eq!(entry(&later, id).rows.len(), 1, "{id}");
        }
        assert_eq!(code(&later), Some(CoreErrorCode::Inconclusive));

        let earlier = judge(attempt_id, "09:55:00");
        assert_eq!(lists(&earlier, "R-DONE"), [List::AllowedAndDone]);
        assert_eq!(lists(&earlier, "R-DENIED"), [List::DeniedNotReportedDone]);
        assert_eq!(code(&earlier), None, "{attempt_id}");
    }
}

fn covered(report: &ComparisonReport, item: usize) -> Vec<(&str, &str, CoverageState)> {
    (report.coverage[item].periods.iter())
        .map(|period| (&period.start[11..19], &period.end[11..19], period.state))
        .collect()
}

#[test]
#[trace("FR-293-AC-9")]
fn a_period_without_log_data_is_named() {
    use CoverageState::{ClockUncertain, Covered, NotCovered, Partial};

    let mut request = request();
    request["sources"][0]["clock_tolerance_seconds"] = json!(60);
    let stated = json!({
        "complete": [period("09:30:00", "10:00:00"), period("09:00:00", "09:30:00")],
        "partial": [period("10:00:00", "10:30:00")],
    });
    let header = with(header(), &json!({ "coverage": stated }));
    let report = run(&request, vec![Approved::new()], &log_of(&header, &[]));
    assert_eq!(
        covered(&report, 0),
        [
            ("09:00:00", "09:01:00", ClockUncertain),
            ("09:01:00", "09:59:00", Covered),
            ("09:59:00", "10:00:00", ClockUncertain),
            ("10:00:00", "10:30:00", Partial),
            ("10:30:00", "11:30:00", NotCovered),
        ]
    );
    assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));

    let silent = with(self::header(), &json!({ "coverage": null }));
    let unstated = run(
        &self::request(),
        vec![Approved::new()],
        &log_of(&silent, &[read("R-1", "09:10:00")]),
    );
    assert_eq!(problems(&unstated), [(None, LogProblem::NoCoverageStated)]);

    let mut absent = self::request();
    absent["sources"][0]["logs"] = json!([]);
    let absent = attempt(&absent, vec![Approved::new()], &[&[]]).expect("report without a log");
    for report in [unstated, absent] {
        assert_eq!(covered(&report, 0), [("09:00:00", "11:30:00", NotCovered)]);
        assert_eq!(report.status, ReportStatus::Partial);
        assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
        let text = report.to_markdown();
        assert!(text.contains(
            "| `gateway` | `P-1` | 2026-12-21T09:00:00Z | 2026-12-21T11:30:00Z | `not_covered` |"
        ));
        assert!(text.contains("A missing row does not mean that nothing happened"));
    }
}

#[test]
#[trace("FR-293-AC-9", "FR-293-AC-12")]
fn a_period_that_is_also_stated_as_incomplete_is_not_covered() {
    use CoverageState::{ClockUncertain, Covered, Damaged, Partial};

    let whole = period("08:00:00", "12:00:00");
    let gap = period("10:00:00", "10:30:00");
    let mut request = request();
    request["sources"][0]["logs"] = json!(["first.jsonl", "second.jsonl"]);
    let run = |request: &Value, first: &str, second: &str| {
        attempt(request, vec![Approved::new()], &[&[first, second]]).expect("report over two logs")
    };
    let stating = |coverage: &Value, id: &str| {
        let header = with(header(), &json!({ "coverage": coverage }));
        log_of(&header, &[read(id, "09:10:00")])
    };
    let complete = stating(&json!({ "complete": [whole] }), "R-1");
    let clean = run(&request, &complete, &complete.replace("R-1", "R-2"));
    assert_eq!(code(&clean), None);

    let except = stating(&json!({ "complete": [whole], "partial": [gap] }), "R-2");
    let correction = stating(&json!({ "partial": [gap] }), "R-2");
    for (first, second) in [
        (&complete, &except),
        (&complete, &correction),
        (&correction, &complete),
    ] {
        let report = run(&request, first, second);
        assert_eq!(
            covered(&report, 0),
            [
                ("09:00:00", "10:00:00", Covered),
                ("10:00:00", "10:30:00", Partial),
                ("10:30:00", "11:30:00", Covered),
            ]
        );
        assert_eq!(problems(&report), []);
        assert_eq!(report.status, ReportStatus::Partial);
        assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
    }

    // A damaged log still says that rows are missing.
    let (cut, _) = correction.rsplit_once("{\"end\"").expect("end line");
    let report = run(&request, &complete, cut);
    assert_eq!(
        covered(&report, 0),
        [
            ("09:00:00", "10:00:00", Covered),
            ("10:00:00", "10:30:00", Damaged),
            ("10:30:00", "11:30:00", Covered),
        ]
    );

    let mut alone = self::request();
    alone["sources"][0]["clock_tolerance_seconds"] = json!(60);
    let report = self::run(&alone, vec![Approved::new()], &except);
    assert_eq!(
        covered(&report, 0),
        [
            ("09:00:00", "09:59:00", Covered),
            ("09:59:00", "10:00:00", ClockUncertain),
            ("10:00:00", "10:30:00", Partial),
            ("10:30:00", "10:31:00", ClockUncertain),
            ("10:31:00", "11:30:00", Covered),
        ]
    );
    assert_eq!(problems(&report), []);
    assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
}

#[test]
#[trace("FR-293-AC-9")]
fn coverage_does_not_reach_beyond_the_export() {
    let early = with(header(), &json!({ "exported_at": at("10:00:00") }));
    let report = run(&request(), vec![Approved::new()], &log_of(&early, &[]));
    assert_eq!(
        covered(&report, 0),
        [
            ("09:00:00", "10:00:00", CoverageState::Covered),
            ("10:00:00", "11:30:00", CoverageState::NotCovered),
        ]
    );
    assert!(problems(&report).contains(&(None, LogProblem::CoverageAfterExport)));
}

#[test]
#[trace("FR-293-AC-10")]
fn a_damaged_log_covers_nothing_and_keeps_its_readable_rows() {
    let whole = log(&[read("R-1", "09:10:00"), read("R-2", "09:20:00")]);
    let lines: Vec<&str> = whole.lines().collect();
    let secret = with(
        read("R-2", "09:20:00"),
        &json!({ "value": "SECRET-READING" }),
    );
    let secret = log(&[read("R-1", "09:10:00"), secret]);
    let inside = whole.find("R-2").expect("second row");
    let more = json!({ "row": read("R-3", "09:30:00") });
    let cases: [(&str, String, Problems, &[&str]); 6] = [
        (
            "cut inside a line",
            whole[..inside].to_owned(),
            vec![
                (None, LogProblem::NoEnd),
                (Some(3), LogProblem::UnreadableLine),
            ],
            &["R-1"],
        ),
        (
            "cut between two lines",
            lines[..2].join("\n"),
            vec![(None, LogProblem::NoEnd)],
            &["R-1"],
        ),
        (
            "a measured value in a row",
            secret,
            vec![(Some(3), LogProblem::UnreadableLine)],
            &["R-1"],
        ),
        (
            "no header",
            lines[1..].join("\n"),
            vec![(Some(1), LogProblem::NoHeader)],
            &["R-1", "R-2"],
        ),
        (
            "wrong row count",
            [lines[0], lines[1], lines[3]].join("\n"),
            vec![(None, LogProblem::RowCountDiffers)],
            &["R-1"],
        ),
        (
            "lines after the end",
            format!("{whole}{more}\n"),
            vec![(Some(5), LogProblem::LinesAfterEnd)],
            &["R-1", "R-2", "R-3"],
        ),
    ];
    for (name, log, expected, rows) in cases {
        let report = run(&request(), vec![Approved::new()], &log);
        assert_eq!(problems(&report), expected, "{name}");
        let judged: Vec<_> = (report.entries.iter())
            .map(|entry| entry.rows[0].id.as_str())
            .collect();
        assert_eq!(judged, rows, "{name}");
        for id in rows {
            assert_eq!(lists(&report, id), [List::AllowedAndDone], "{name}");
        }
        let state = if name == "no header" {
            CoverageState::NotCovered
        } else {
            CoverageState::Damaged
        };
        assert_eq!(covered(&report, 0), [("09:00:00", "11:30:00", state)]);
        assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive), "{name}");
        let json = serde_json::to_string(&report).expect("report JSON");
        assert!(!json.contains("SECRET-READING"), "{name}");
        assert!(!report.to_markdown().contains("SECRET-READING"), "{name}");
    }
}

#[test]
#[trace("FR-293-AC-11")]
fn empty_repeated_and_reordered_logs_are_named_and_change_no_entry() {
    let empty = plain(&[]);
    assert_eq!(problems(&empty), [(None, LogProblem::NoRows)]);
    assert_eq!(code(&empty), Some(CoreErrorCode::Inconclusive));
    let nothing = run(&request(), vec![Approved::new()], "");
    assert_eq!(
        problems(&nothing),
        [(None, LogProblem::NoEnd), (None, LogProblem::NoRows)]
    );
    assert_eq!(nothing.logs[0].export_id, None);
    assert_eq!(
        covered(&nothing, 0),
        [("09:00:00", "11:30:00", CoverageState::NotCovered)]
    );

    let rows = [
        open(
            "R-1",
            "09:10:00",
            &json!({ "event": "denied", "attempt": "A-1" }),
        ),
        open("R-2", "09:11:00", &json!({ "attempt": "A-1" })),
        read("R-3", "09:12:00"),
        read("R-4", "09:12:00"),
    ];
    let whole = plain(&rows);
    assert_eq!(problems(&whole), []);
    let [first, second, third, fourth] = rows;
    let mixed = plain(&[fourth, second.clone(), third, first, second]);
    assert_eq!(mixed.entries, whole.entries);
    assert_eq!(
        problems(&mixed),
        [
            (Some(3), LogProblem::RowsOutOfOrder),
            (Some(5), LogProblem::RowsOutOfOrder),
            (Some(6), LogProblem::RepeatedRow),
        ]
    );
    assert_eq!(mixed.status, ReportStatus::Partial);
}

/// The line of a problem, the problem and the first and last missing number.
type Missing = (Option<usize>, LogProblem, Option<(u64, u64)>);

/// The problems with their missing numbers.
fn missing(report: &ComparisonReport) -> Vec<Missing> {
    (report.problems.iter())
        .map(|found| {
            let numbers = found.missing.map(|numbers| (numbers.first, numbers.last));
            (found.line, found.problem, numbers)
        })
        .collect()
}

/// Tracked by PLAT-3571: rows 138 to 141 were gone, and the answer was complete.
#[test]
#[trace("FR-293-AC-16")]
fn a_hole_in_the_numbers_of_a_source_is_named() {
    let row = |number: u32| read(&number.to_string(), &format!("09:{:02}:00", number % 60));
    let rows = [row(9), row(10), row(12), row(16)];
    let mut numbered = request();
    numbered["sources"][0]["numbers_every_row"] = json!(true);
    let ask = |request: &Value, log: &str| run(request, vec![Approved::new()], log);

    let report = ask(&numbered, &log(&rows));
    assert_eq!(
        missing(&report),
        [
            (Some(4), LogProblem::RowsMissing, Some((11, 11))),
            (Some(5), LogProblem::RowsMissing, Some((13, 15))),
        ]
    );
    assert_eq!(code(&report), Some(CoreErrorCode::Inconclusive));
    assert_eq!(
        covered(&report, 0),
        [("09:00:00", "11:30:00", CoverageState::Damaged)]
    );
    let page = report.to_markdown();
    assert!(page.contains("`rows_missing`: 11 |"), "{page}");
    assert!(page.contains("`rows_missing`: 13 to 15 |"), "{page}");

    // Nobody said what a hole means: the answer stays, and says that it is open.
    let report = ask(&request(), &log(&rows));
    assert_eq!(missing(&report), []);
    assert_eq!(report.status, ReportStatus::Complete);
    let open = |report: &ComparisonReport| report.not_established.contains(&NUMBERS_NOT_JUDGED);
    assert!(open(&report));
    assert!(!open(&ask(&request(), &log(&rows[..2]))), "no hole");
    let words = [rows[0].clone(), rows[2].clone(), read("R-1", "09:20:00")];
    assert!(!open(&ask(&request(), &log(&words))), "no numbers");
    let report = ask(&numbered, &log(&words));
    assert_eq!(
        missing(&report),
        [
            (Some(3), LogProblem::RowsMissing, Some((10, 11))),
            (Some(4), LogProblem::RowWithoutNumber, None),
        ]
    );

    // The numbers of two exports count together, and an order is no hole.
    numbered["sources"][0]["logs"] = json!(["first.jsonl", "second.jsonl"]);
    let two = |first: &[Value], second: &[Value]| {
        let (first, second) = (log(first), log(second));
        attempt(&numbered, vec![Approved::new()], &[&[&first, &second]]).expect("report")
    };
    let report = two(&[row(11), row(9)], &[row(9), row(10), row(12)]);
    let holes = |report: &ComparisonReport| {
        let is_hole = |found: &&Problem| found.problem == LogProblem::RowsMissing;
        (report.problems.iter().filter(is_hole))
            .map(|found| (found.log.clone(), found.line))
            .collect::<Vec<_>>()
    };
    assert_eq!(holes(&report), []);
    let report = two(&[row(9)], &[row(11)]);
    assert_eq!(holes(&report), [("second.jsonl".to_owned(), Some(2))]);
}

/// Tracked by PLAT-3571: numbers that began again hid three missing rows, a log
/// that starts at 7 and a logout alone went without a word.
#[test]
#[trace("FR-293-AC-18")]
fn numbers_that_repeat_begin_late_or_have_letters_are_said() {
    let row = |id: &str, minute: u32| read(id, &format!("09:{minute:02}:00"));
    let mut numbered = request();
    numbered["sources"][0]["numbers_every_row"] = json!(true);
    let ask = |request: &Value, rows: &[Value]| run(request, vec![Approved::new()], &log(rows));
    let again = [
        row("7", 1),
        row("8", 2),
        row("9", 3),
        row("7", 4),
        row("9", 5),
    ];
    let report = ask(&numbered, &again);
    let twice = (Some(5), LogProblem::NumberOfTwoRows, None);
    assert_eq!(missing(&report), [twice]);
    assert_eq!(
        covered(&report, 0),
        [("09:00:00", "11:30:00", CoverageState::Damaged)]
    );
    // The same row in two logs is one row.
    let report = ask(&numbered, &[row("7", 1), row("7", 1), row("8", 2)]);
    assert_eq!(problems(&report), [(Some(3), LogProblem::RepeatedRow)]);
    let numbers = json!([{ "source": report.logs[0].source, "first": 7, "last": 8 }]);
    let value = serde_json::to_value(&report).expect("report");
    assert_eq!(value["row_numbers"], numbers);
    let page = report.to_markdown();
    assert!(page.contains("go from 7 to 8. Rows before"), "{page}");

    let rows = [row("E-009", 1), row("E-010", 2), row("E-012", 3)];
    let report = ask(&numbered, &rows);
    let hole = (Some(4), LogProblem::RowsMissing, Some((11, 11)));
    assert_eq!(missing(&report), [hole]);
    let open = |report: &ComparisonReport| report.not_established.contains(&NUMBERS_NOT_JUDGED);
    let report = ask(&request(), &rows);
    assert!(open(&report) && report.row_numbers.is_empty());
    assert!(!open(&ask(&request(), &rows[..2])));
    let other = [row("E-009", 1), row("F-012", 2)];
    assert!(!open(&ask(&request(), &other)), "two kinds of ids");
}

/// Tracked by PLAT-3571: one login of the log had no logout.
#[test]
#[trace("FR-293-AC-17", "FR-293-AC-18")]
fn a_session_that_no_row_ends_is_named() {
    let mut request = request();
    let action =
        |id: &str, clock: &str, action: &str| open(id, clock, &json!({ "action": action }));
    for word in ["login", "logout"] {
        request["names"]["actions"][word] = json!({ "verb": "open", "sends_data": false });
    }
    let rows = [
        action("R-1", "09:10:00", "login"),
        action("R-2", "09:20:00", "logout"),
        action("R-3", "09:30:00", "login"),
        action("R-4", "09:40:00", "login"),
        action("R-5", "09:50:00", "logout"),
        action("R-6", "09:50:00", "login"),
        with(
            action("R-7", "10:00:00", "logout"),
            &json!({ "actor": "clerk" }),
        ),
    ];
    let ask = |request: &Value| run(request, vec![Approved::new()], &log(&rows));
    assert_eq!(problems(&ask(&request)), []);
    request["sources"][0]["sessions"] = json!([{ "start": "login", "end": "logout" }]);
    let report = ask(&request);
    assert_eq!(
        problems(&report),
        [
            (Some(4), LogProblem::SessionWithoutEnd),
            (Some(7), LogProblem::SessionWithoutEnd),
            // The logout of somebody who never logged in.
            (Some(8), LogProblem::SessionWithoutStart),
        ]
    );
    assert_eq!(report.status, ReportStatus::Partial);
    for (start, end) in [("login", "login"), ("login", "leave"), ("enter", "logout")] {
        request["sources"][0]["sessions"] = json!([{ "start": start, "end": end }]);
        let error = ComparisonRequest::read(&request.to_string()).expect_err("refused");
        assert!(error.to_string().contains("a session needs"), "{error}");
    }
}

#[test]
#[trace("FR-293-AC-12")]
fn a_request_or_a_log_that_contradicts_itself_gives_no_report() {
    type Change = fn(&mut Value);
    fn check(request: &Value, log: &str) -> CoreErrorCode {
        let error = attempt(request, vec![Approved::new()], &[&[log]]).expect_err("refusal");
        quoin_core::error::CoreError::from(error).code
    }
    let good = log(&[read("R-1", "09:10:00")]);

    let foreign = log_of(&with(header(), &json!({ "source": "historian" })), &[]);
    assert_eq!(check(&request(), &foreign), CoreErrorCode::Refused);
    let long = format!("{good}{}", "\n".repeat(10_000));
    assert_eq!(check(&request(), &long), CoreErrorCode::Refused);

    let changes: [(&str, Change); 8] = [
        ("unknown field", |request| request["note"] = json!("x")),
        ("empty window", |request| {
            request["window"] = period("09:00:00", "09:00:00");
        }),
        ("no approved period", |request| {
            request["approved"] = json!([]);
        }),
        ("overlapping periods", |request| {
            request["approved"] = json!([
                approved(&period("08:00:00", "10:00:01")),
                approved(&period("10:00:00", "12:00:00")),
            ]);
        }),
        ("no source", |request| request["sources"] = json!([])),
        ("an item without a name", |request| {
            request["sources"][0]["items"] = json!(["P-2"]);
        }),
        ("a log listed twice", |request| {
            request["sources"][0]["logs"] = json!(["a.jsonl", "a.jsonl"]);
        }),
        ("tolerance over a day", |request| {
            request["sources"][0]["clock_tolerance_seconds"] = json!(86_401);
        }),
    ];
    for (name, change) in changes {
        let mut request = request();
        change(&mut request);
        assert_eq!(check(&request, &good), CoreErrorCode::BadRequest, "{name}");
    }
    let repeated = request()
        .to_string()
        .replacen('{', "{\"scope\":\"birch\",", 1);
    let error = ComparisonRequest::read(&repeated).expect_err("repeated key");
    assert!(matches!(error, ComparisonError::InvalidRequest(_)));
}

/// Run the binary over files on disk.
fn run_cli(request: &str, log: &str, flags: &[&str]) -> Output {
    let scratch = tempfile::tempdir().expect("evidence directory");
    fs::create_dir_all(scratch.path().join("approved/spec")).expect("approved directory");
    for (path, text) in Approved::new().0 {
        fs::write(scratch.path().join("approved").join(path), text).expect("approved record");
    }
    fs::write(scratch.path().join("gateway.jsonl"), log).expect("log");
    let path = scratch.path().join("request.json");
    fs::write(&path, request).expect("request");
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command.args(["access-comparison", "--request"]).arg(path);
    let modules = scratch.path().join("modules");
    for root in access_modules::roots(&modules, FAMILIES) {
        command.arg("--module").arg(root);
    }
    command.args(flags).output().expect("run Quoin")
}

fn diagnostic(output: &Output) -> String {
    let diagnostics: Value = serde_json::from_slice(&output.stderr).expect("diagnostics JSON");
    diagnostics[0]["code"].as_str().expect("code").to_owned()
}

/// The reasons of each row over records that were observed from 09:30 to 10:30.
fn observed(tolerance: u32, rows: &[Value]) -> Vec<(String, Vec<Reason>)> {
    let mut request = request();
    request["sources"][0]["clock_tolerance_seconds"] = json!(tolerance);
    let request = ComparisonRequest::read(&request.to_string()).expect("request");
    let corpus = Approved::new().observed("09:30:00", "10:30:00");
    let logs = vec![vec![log(rows).into_bytes()]];
    let report = compare(&request, &[corpus], &logs).expect("comparison report");
    (rows.iter())
        .map(|row| {
            let id = row["id"].as_str().expect("row id");
            (id.to_owned(), reasons(&report, id))
        })
        .collect()
}

fn expected(rows: &[(&str, &[Reason])]) -> Vec<(String, Vec<Reason>)> {
    (rows.iter())
        .map(|(id, reasons)| ((*id).to_owned(), reasons.to_vec()))
        .collect()
}

#[test]
#[trace("FR-293-AC-7")]
fn records_answer_only_inside_their_observation_for_every_row_of_a_log() {
    let lake = json!({ "destination": "lake" });
    let rows = [
        read("R-BEFORE", "09:29:59"),
        read("R-FIRST", "09:30:00"),
        with(read("R-LAKE", "10:00:00"), &lake),
        read("R-LAST", "10:29:59"),
        read("R-END", "10:30:00"),
        with(read("R-LATE-LAKE", "10:45:00"), &lake),
    ];
    assert_eq!(
        observed(0, &rows),
        expected(&[
            ("R-BEFORE", &[Reason::AccessUnknown]),
            ("R-FIRST", &[]),
            ("R-LAKE", &[]),
            ("R-LAST", &[]),
            ("R-END", &[Reason::AccessUnknown]),
            ("R-LATE-LAKE", &[Reason::AccessUnknown, Reason::FlowUnknown]),
        ])
    );
}

#[test]
#[trace("FR-293-AC-3", "FR-293-AC-7")]
fn a_row_near_an_end_of_an_observation_is_near_a_change() {
    let rows = [
        read("R-BEFORE", "09:27:00"),
        read("R-NEAR-START", "09:31:00"),
        read("R-INSIDE", "09:33:00"),
        read("R-NEAR-END", "10:29:00"),
        read("R-NEAR-AFTER", "10:31:00"),
        read("R-AFTER", "10:33:00"),
    ];
    assert_eq!(
        observed(120, &rows),
        expected(&[
            ("R-BEFORE", &[Reason::AccessUnknown]),
            ("R-NEAR-START", &[Reason::NearAChange]),
            ("R-INSIDE", &[]),
            ("R-NEAR-END", &[Reason::NearAChange]),
            ("R-NEAR-AFTER", &[Reason::NearAChange]),
            ("R-AFTER", &[Reason::AccessUnknown]),
        ])
    );
}

#[test]
#[trace("FR-293-AC-7", "FR-293-AC-12")]
fn the_exit_code_is_zero_only_for_a_clean_and_covered_window() {
    let request = request();
    let clean = log(&[read("R-1", "09:10:00")]);
    let output = run_cli(&request.to_string(), &clean, &["--json"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
    assert_eq!(report["schema"], "quoin.access-comparison/v1");
    assert_eq!(report["status"], "complete");
    assert_eq!(report["entries"][0]["lists"], json!(["allowed_and_done"]));

    // Records of unstated age, or too old for the row, decide nothing.
    let stale = period("08:00:00", "09:00:00");
    let observation = json!({ "observed_at": stale["start"], "fresh_until": stale["end"] });
    for observation in [Value::Null, observation] {
        let mut undated = request.clone();
        undated["approved"][0]["members"][0]["observation"] = observation;
        let output = run_cli(&undated.to_string(), &clean, &["--json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(diagnostic(&output), "CORE_INCONCLUSIVE");
        let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
        assert_eq!(report["entries"][0]["reasons"], json!(["access_unknown"]));
    }

    let late = log(&[read("R-1", "11:00:00")]);
    let output = run_cli(&request.to_string(), &late, &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(diagnostic(&output), "CORE_REJECTED");
    let text = String::from_utf8(output.stdout).expect("UTF-8 report");
    assert!(
        text.contains("### Done without permission\n\n| Time |"),
        "{text}"
    );
    assert!(text.contains("Quoin did not observe the action, and this comparison is no monitor."));

    let empty = log_of(&with(header(), &json!({ "coverage": null })), &[]);
    let output = run_cli(&request.to_string(), &empty, &[]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(diagnostic(&output), "CORE_INCONCLUSIVE");
    assert_ne!(output.stdout, b"");

    let foreign = log_of(&with(header(), &json!({ "source": "historian" })), &[]);
    let output = run_cli(&request.to_string(), &foreign, &[]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert_eq!(diagnostic(&output), "CORE_REFUSED");
    assert_eq!(output.stdout, b"");

    let twice = request
        .to_string()
        .replacen('{', "{\"scope\":\"birch\",", 1);
    let output = run_cli(&twice, &clean, &[]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert_eq!(diagnostic(&output), "CORE_BAD_REQUEST");
    assert_eq!(output.stdout, b"");
}

#[test]
#[trace("FR-293-AC-13")]
fn the_published_schema_and_the_reader_agree() {
    let printed = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["access-comparison", "--schema"])
        .output()
        .expect("schema command");
    assert!(printed.status.success(), "{printed:?}");
    let schema: Value = serde_json::from_slice(&printed.stdout).expect("printed schema");
    assert_eq!(
        schema,
        serde_json::from_str::<Value>(LOG_SCHEMA).expect("schema JSON")
    );
    let path = Path::new("activity-log-v1.schema.json");
    let validator = SchemaValidator::compile_vendored(path, &schema, &[]).expect("schema");

    let replay = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/examples/wind-farm-maintenance-window/replay");
    let mut accepted = Vec::new();
    for name in [
        "audit-t7-open.jsonl",
        "audit-t7-expired.jsonl",
        "synthetic-local-audit.jsonl",
    ] {
        let text = fs::read_to_string(replay.join(name)).expect("example log");
        accepted.extend(
            text.lines()
                .map(|line| serde_json::from_str::<Value>(line).expect("example line")),
        );
    }
    accepted.push(json!({ "row": { "id": "R-1", "event": "denied", "actor": null } }));
    let row = read("R-1", "09:10:00");
    let refused = [
        json!({ "row": with(row.clone(), &json!({ "value": 41 })) }),
        json!({ "row": with(row.clone(), &json!({ "event": "done" })) }),
        json!({ "row": with(row.clone(), &json!({ "id": "" })) }),
        json!({ "row": with(row.clone(), &json!({ "actor": "jo " })) }),
        json!({ "row": with(row.clone(), &json!({ "actor": "j\no" })) }),
        json!({ "row": row, "end": { "rows": 1 } }),
        json!({ "log": with(header(), &json!({ "schema": "quoin.activity-log/v2" })) }),
        json!({ "end": {} }),
    ];
    for (lines, is_accepted) in [(accepted.as_slice(), true), (refused.as_slice(), false)] {
        for line in lines {
            assert_eq!(validator.is_valid(line), is_accepted, "schema: {line}");
            let read = Line::read(line.to_string().as_bytes());
            assert_eq!(read.is_some(), is_accepted, "reader: {line}");
        }
    }
}
