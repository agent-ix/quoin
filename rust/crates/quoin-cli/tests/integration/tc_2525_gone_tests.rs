// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the real commands say when a recorded test loses its tag, its name or
//! its file (FR-030, "Which recorded tests still count").

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const ID: &str = "FR-001-AC-1";
const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const UNTAGGED: &str = "#[test]\nfn works() {}\n";
const RENAMED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn renamed() {}\n";
const TWO: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const TWO_WITHOUT_WORKS: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const OTHER_ONLY: &str = "#[test]\nfn unrelated() {}\n";

const TAG_REMOVED: &str = "SUITE-1:works is withdrawn: the test no longer carries";
const TEST_REMOVED: &str = "SUITE-1:works is withdrawn: the test is no longer in the source";
const LOST: &str = "SUITE-1:works is not evaluated: the test left the source before its result";
const NOT_RECORDED: &str = "SUITE-1:works is not evaluated: the store does not say";
const UNREADABLE: &str = "SUITE-1:works is not evaluated: the test was not found and";
const FAILED_WITHOUT_TAG: &str = "SUITE-1:works failed and stays until its suite is recorded";
const BOUND: &str = "bound by SUITE-1 (run 2026-12-22T00:00:01Z)";

/// One thing that happens to the repository.
enum Step {
    /// `tests/a.rs` holds this text.
    Source(&'static str),
    /// `tests/a.rs` moves to `tests/b.rs`.
    Move,
    /// `tests/a.rs` is deleted.
    Delete,
    /// `tests/a.rs` is not UTF-8.
    Garble,
    /// The suite is recorded at this second with these results, each of which
    /// names the criterion.
    Record(u32, &'static [(&'static str, &'static str)]),
    /// The same for a second suite.
    Other(u32, &'static [(&'static str, &'static str)]),
    /// The stored origins are dropped, as in a store of an earlier version.
    ForgetOrigins,
}
use Step::{Delete, ForgetOrigins, Garble, Move, Other, Record, Source};

const PASS: &[(&str, &str)] = &[("works", "pass")];
const FAIL: &[(&str, &str)] = &[("works", "fail")];

struct Story {
    name: &'static str,
    steps: &'static [Step],
    /// The evidence status of the criterion in `quoin matrix --json`.
    status: &'static str,
    /// A part of the criterion's detail in the text of `quoin matrix`.
    detail: &'static str,
}

const STORIES: &[Story] = &[
    Story {
        name: "tag kept, passing",
        steps: &[Source(TAGGED), Record(1, PASS)],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "tag removed, passing",
        steps: &[Source(TAGGED), Record(1, PASS), Source(UNTAGGED)],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "renamed with its tag, passing",
        steps: &[Source(TAGGED), Record(1, PASS), Source(RENAMED)],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "deleted, passing",
        steps: &[Source(TAGGED), Record(1, PASS), Delete],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "tag removed, failing",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Record(2, FAIL),
            Source(UNTAGGED),
        ],
        status: "stale",
        detail: FAILED_WITHOUT_TAG,
    },
    Story {
        name: "renamed with its tag, failing",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Record(2, FAIL),
            Source(RENAMED),
        ],
        status: "stale",
        detail: FAILED_WITHOUT_TAG,
    },
    Story {
        name: "deleted, failing",
        steps: &[Source(TAGGED), Record(1, PASS), Record(2, FAIL), Delete],
        status: "stale",
        detail: FAILED_WITHOUT_TAG,
    },
    Story {
        name: "never tagged in the source",
        steps: &[Source(UNTAGGED), Record(1, PASS)],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "never tagged in the source, then deleted",
        steps: &[Source(UNTAGGED), Record(1, PASS), Delete],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "named by the run only",
        steps: &[Source(OTHER_ONLY), Record(1, PASS), Delete],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "named by the run only, then the tag leaves the source",
        steps: &[Source(RENAMED), Record(1, PASS), Source(OTHER_ONLY)],
        status: "undischarged",
        detail: "SUITE-1:works is not evaluated: the test was never in the source",
    },
    Story {
        name: "moved to another file",
        steps: &[Source(TAGGED), Record(1, PASS), Move],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "old results recorded as a new run after a rename",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(RENAMED),
            Record(2, PASS),
        ],
        status: "undischarged",
        detail: LOST,
    },
    Story {
        name: "the same run recorded again after a rename",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(RENAMED),
            Record(1, PASS),
        ],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "a file that cannot be read",
        steps: &[Source(TAGGED), Record(1, PASS), Garble],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "old store, tag kept",
        steps: &[Source(TAGGED), Record(1, PASS), ForgetOrigins],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "old store, no tag in the source",
        steps: &[Source(UNTAGGED), Record(1, PASS), ForgetOrigins],
        status: "undischarged",
        detail: NOT_RECORDED,
    },
    Story {
        name: "old store, deleted",
        steps: &[Source(TAGGED), Record(1, PASS), ForgetOrigins, Delete],
        status: "undischarged",
        detail: NOT_RECORDED,
    },
    Story {
        name: "old store, recorded again",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            ForgetOrigins,
            Record(2, PASS),
        ],
        status: "bound",
        detail: "bound by SUITE-1 (run 2026-12-22T00:00:02Z)",
    },
    Story {
        name: "deleted, failing, while another suite passes",
        steps: &[
            Source(TWO),
            Record(1, PASS),
            Record(2, FAIL),
            Other(3, &[("other", "pass")]),
            Source(TWO_WITHOUT_WORKS),
        ],
        status: "stale",
        detail: FAILED_WITHOUT_TAG,
    },
    Story {
        name: "deleted, failing, until its suite is recorded again",
        steps: &[
            Source(TWO),
            Record(1, PASS),
            Record(2, FAIL),
            Other(3, &[("other", "pass")]),
            Source(TWO_WITHOUT_WORKS),
            Record(4, &[("other", "pass")]),
        ],
        status: "bound",
        detail: "bound by SUITE-1 (run 2026-12-22T00:00:04Z)",
    },
    Story {
        name: "one of two tests deleted, passing",
        steps: &[
            Source(TWO),
            Record(1, &[("works", "pass"), ("other", "pass")]),
            Source(TWO_WITHOUT_WORKS),
        ],
        status: "bound",
        detail: TEST_REMOVED,
    },
    Story {
        name: "recorded while its file could not be read, then renamed",
        steps: &[Garble, Record(1, PASS), Source(RENAMED)],
        status: "undischarged",
        detail: NOT_RECORDED,
    },
];

fn record(fixture: &Fixture, suite: &str, second: u32, results: &[(&str, &str)]) {
    let entries: Vec<Value> = results
        .iter()
        .map(|(symbol, outcome)| json!({"symbol": symbol, "outcome": outcome, "traceIds": [ID]}))
        .collect();
    let results = json!({ "entries": entries }).to_string();
    fixture.record(suite, second, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
}

fn play(steps: &[Step]) -> Fixture {
    let fixture = Fixture::new();
    let tests = fixture.repo.path().join("tests");
    let file = tests.join("a.rs");
    let store = fixture.repo.path().join("spec/evidence/bindings.json");
    for step in steps {
        match step {
            Source(text) => fs::write(&file, text).unwrap(),
            Move => fs::rename(&file, tests.join("b.rs")).unwrap(),
            Delete => fs::remove_file(&file).unwrap(),
            Garble => fs::write(&file, b"fn works() {} // \xff\xfe\n").unwrap(),
            Record(second, results) => record(&fixture, "SUITE-1", *second, results),
            Other(second, results) => record(&fixture, "SUITE-2", *second, results),
            ForgetOrigins => {
                let mut stored: Value = serde_json::from_slice(&fs::read(&store).unwrap()).unwrap();
                stored["bindings"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("origins");
                fs::write(&store, stored.to_string()).unwrap();
            }
        }
    }
    fixture
}

/// The criterion of `quoin matrix --json`, and the text of `quoin matrix`.
fn matrix(fixture: &Fixture) -> (Value, String) {
    let json = fixture.quoin(&["matrix", "--module", ".", "--json"]);
    let matrix: Value = serde_json::from_slice(&json.stdout).unwrap();
    let text = fixture.quoin(&["matrix", "--module", "."]);
    (
        matrix["requirements"][0]["criteria"][0].clone(),
        String::from_utf8(text.stdout).unwrap(),
    )
}

/// `quoin matrix` and `quoin evidence audit` agree on every story, and neither
/// calls a criterion healthy because something is gone.
#[trace(
    "FR-030-AC-46",
    "FR-030-AC-47",
    "FR-032-AC-32",
    "FR-032-AC-33",
    "FR-032-AC-34",
    "FR-115-AC-26",
    "FR-115-AC-30",
    "FR-115-AC-31"
)]
#[test]
fn every_story_of_a_test_reads_as_its_evidence_does() {
    let mut wrong = Vec::new();
    for story in STORIES {
        let fixture = play(story.steps);
        let (criterion, text) = matrix(&fixture);
        let status = criterion["evidence_status"].as_str().unwrap();
        let audit = fixture.json();
        let is_healthy = audit["healthy"] == json!([ID]);
        if status != story.status
            || !text.contains(story.detail)
            || is_healthy != (status == "bound")
        {
            let line = text.lines().last().unwrap_or_default();
            wrong.push(format!(
                "{}: expected {} with {:?}, got {status}, audit healthy {is_healthy}: {line}",
                story.name, story.status, story.detail
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A run entry that no stored binding holds counts for the matrix while its test
/// carries the tag. A failing one stays, and a passing one is named, not dropped.
#[trace("FR-115-AC-26", "FR-115-AC-31", "FR-032-AC-34")]
#[test]
fn a_run_entry_without_a_binding_never_leaves_without_a_word() {
    let failing = play(&[
        Source(TAGGED),
        Record(1, PASS),
        Other(2, &[("import_case", "fail")]),
    ]);
    let (criterion, text) = matrix(&failing);
    assert_eq!(criterion["evidence_status"], "stale", "{text}");
    assert!(text.contains("SUITE-2:import_case failed"), "{text}");

    for (source, status) in [(TAGGED, "bound"), (OTHER_ONLY, "undischarged")] {
        let passing = play(&[Source(source), Record(1, PASS)]);
        let store = passing.repo.path().join("spec/evidence/bindings.json");
        fs::write(store, r#"{"schemaVersion":1,"bindings":[]}"#).unwrap();
        let (criterion, text) = matrix(&passing);
        assert_eq!(criterion["evidence_status"], status, "{text}");
        assert_eq!(text.contains(NOT_RECORDED), status != "bound", "{text}");
    }
}

/// Recording a part of the suite removes the withdrawn test from the store and
/// no other, so the criterion does not lose the evidence it still has.
#[trace("FR-030-AC-46")]
#[test]
fn a_partly_recorded_suite_keeps_the_tests_that_are_still_there() {
    let fixture = play(&[
        Source(TWO),
        Record(1, &[("works", "pass"), ("other", "pass")]),
        Source(TWO_WITHOUT_WORKS),
        Record(2, &[("unrelated", "skip")]),
    ]);
    let store = fs::read(fixture.repo.path().join("spec/evidence/bindings.json")).unwrap();
    let store: Value = serde_json::from_slice(&store).unwrap();
    assert_eq!(store["bindings"][0]["symbols"], json!(["other"]));
    assert_eq!(store["bindings"][0]["origins"], json!({"other": "tagged"}));
}

/// A file that cannot be read is named by each command that would miss its tests.
#[trace("FR-030-AC-49")]
#[test]
fn an_unreadable_file_is_named_by_matrix_audit_and_record() {
    let fixture = play(&[Source(TAGGED), Record(1, PASS), Garble]);
    let results = fixture.repo.path().join("results.json");
    fs::write(
        &results,
        r#"{"entries":[{"symbol":"works","outcome":"pass"}]}"#,
    )
    .unwrap();
    let record = [
        "evidence",
        "record",
        "--module",
        ".",
        "--suite",
        "SUITE-2",
        "--adapter",
        "entries",
        "--tool",
        "t 1.0.0",
        "--timestamp",
        "2026-12-22T00:00:03Z",
        "--results",
        "results.json",
    ];
    for command in [
        &["matrix", "--module", "."][..],
        &["evidence", "audit", "--module", "."],
        &record,
    ] {
        let output = fixture.quoin(command);
        let notice = String::from_utf8(output.stderr).unwrap();
        assert!(
            notice.contains("could not be read"),
            "{command:?}: {notice}"
        );
        assert!(notice.contains("tests/a.rs"), "{command:?}: {notice}");
    }
}

/// The audit JSON lists the test with its reason, and a store with nothing to
/// say has no such member. An undecided criterion fails `--strict`.
#[trace("FR-032-AC-32", "FR-032-AC-33")]
#[test]
fn the_audit_lists_each_test_that_does_not_count() {
    let kept = play(&[Source(TAGGED), Record(1, PASS)]);
    assert!(kept.json().get("unbackedTests").is_none());

    let gone = play(&[Source(TAGGED), Record(1, PASS), Delete]);
    assert_eq!(
        gone.json()["unbackedTests"],
        json!([{
            "obligation": ID, "suite": "SUITE-1", "symbol": "works",
            "reason": "test-removed", "failed": false
        }])
    );

    let undecided = play(&[Source(TAGGED), Record(1, PASS), ForgetOrigins, Delete]);
    let report = undecided.json();
    assert_eq!(report["findings"], json!([]));
    assert_eq!(report["unevaluated"][0]["check"], "test-origin");
    let output = undecided.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains(NOT_RECORDED), "{text}");
}
