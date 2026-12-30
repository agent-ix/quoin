// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A failure outlives the tag of its test, an unreadable run record, a move of its test
//! and a garbage collection (FR-032-AC-29, AC-61, AC-62, FR-030-AC-56, AC-69).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;
use crate::tc_2543_failed_last::{record, source};

const WORKS: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const OTHER: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const UNTAGGED: &str = "#[test]\nfn other() {}\n";
const WORKS_PASSED: (&str, &str, Option<&str>) = ("works", "pass", None);

/// Record `SUITE-1` at `second`, no result naming a criterion.
fn run(fixture: &Fixture, second: u32, results: &[(&str, &str, Option<&str>)]) {
    run_naming(fixture, second, results, &[]);
}

/// The same with every result naming the criterion.
fn run_with_id(fixture: &Fixture, second: u32, results: &[(&str, &str, Option<&str>)]) {
    run_naming(fixture, second, results, &["FR-001-AC-1"]);
}

fn run_naming(
    fixture: &Fixture,
    second: u32,
    results: &[(&str, &str, Option<&str>)],
    ids: &[&str],
) {
    let entries: Vec<Value> = results
        .iter()
        .map(|(symbol, outcome, path)| {
            let mut entry = json!({"symbol": symbol, "outcome": outcome});
            if let Some(path) = path {
                entry["path"] = json!(path);
            }
            if !ids.is_empty() {
                entry["traceIds"] = json!(ids);
            }
            entry
        })
        .collect();
    let results = json!({ "entries": entries }).to_string();
    fixture.record("SUITE-1", second, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
}

fn write(fixture: &Fixture, file: &str, text: &str) {
    fs::write(fixture.repo.path().join(file), text).unwrap();
}

fn gc(fixture: &Fixture) {
    let output = fixture.quoin(&["evidence", "gc"]);
    assert!(output.status.success(), "{output:?}");
}

fn assert_not_healthy(fixture: &Fixture) -> String {
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(1), "{text}");
    assert_eq!(fixture.json()["healthy"], json!([]), "{text}");
    text
}

fn assert_healthy(fixture: &Fixture) -> String {
    let (text, strict) = fixture.text();
    assert_eq!(strict, Some(0), "{text}");
    assert_eq!(fixture.json()["healthy"], json!(["FR-001-AC-1"]), "{text}");
    text
}

/// `works` passed and `other` failed, both tagged and neither result naming an id.
fn one_failed_without_id() -> Fixture {
    let fixture = Fixture::new();
    source(&fixture, &format!("{WORKS}{OTHER}"));
    run(&fixture, 1, &[WORKS_PASSED, ("other", "fail", None)]);
    assert_not_healthy(&fixture);
    fixture
}

#[trace("FR-032-AC-29", "FR-030-AC-53")]
#[test]
fn removing_the_tag_of_a_failed_test_does_not_end_its_failure() {
    let fixture = one_failed_without_id();
    source(&fixture, &format!("{WORKS}{UNTAGGED}"));
    let text = assert_not_healthy(&fixture);
    assert!(text.contains("Recorded failures"), "{text}");

    run(&fixture, 2, &[WORKS_PASSED, ("other", "fail", None)]);
    assert_not_healthy(&fixture);
    gc(&fixture);
    assert_not_healthy(&fixture);

    run(&fixture, 3, &[WORKS_PASSED, ("other", "pass", None)]);
    assert_healthy(&fixture);
}

#[trace("FR-032-AC-29", "FR-032-AC-61")]
#[test]
fn a_deleted_test_without_an_id_is_listed_as_gone() {
    let fixture = one_failed_without_id();
    source(&fixture, WORKS);
    let text = assert_healthy(&fixture);
    assert!(text.contains("(no longer in the source)"), "{text}");
}

#[trace("FR-032-AC-62")]
#[test]
fn a_run_record_that_cannot_be_read_leaves_nothing_healthy_and_is_named() {
    let fixture = Fixture::new();
    source(&fixture, &format!("{WORKS}{OTHER}"));
    record(&fixture, "SUITE-1", 1, &[("other", "fail")]);
    record(&fixture, "SUITE-2", 2, &[("works", "pass")]);
    assert_not_healthy(&fixture);
    let name = "runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json";
    write(&fixture, &format!("spec/evidence/{name}"), "<<<<<<< ours\n");

    let text = assert_not_healthy(&fixture);
    assert!(text.contains(name), "{text}");
    let report = fixture.json();
    assert!(report["unevaluated"].to_string().contains(name), "{report}");
}

#[trace("FR-030-AC-79", "FR-032-AC-62")]
#[test]
fn a_damaged_file_of_the_tests_of_a_suite_leaves_nothing_healthy_and_is_named() {
    let fixture = Fixture::new();
    source(&fixture, WORKS);
    record(&fixture, "SUITE-1", 1, &[("works", "pass")]);
    assert_healthy(&fixture);
    let name = "test-files/SUITE-1.json";
    fs::create_dir_all(fixture.repo.path().join("spec/evidence/test-files")).unwrap();
    write(&fixture, &format!("spec/evidence/{name}"), "<<<<<<< ours\n");

    assert_not_healthy(&fixture);
    let output = fixture.quoin(&["evidence", "audit", "--module", "."]);
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(
        diagnostics.contains("run-record-unreadable") && diagnostics.contains(name),
        "{diagnostics}"
    );
}

/// Three paths that name two files with one file name, two of them one file: after
/// `gc` the failure without a path stands through a later pass, as without `gc`.
#[trace("FR-030-AC-79", "FR-032-AC-25")]
#[test]
fn gc_does_not_keep_two_spellings_of_one_file_and_forget_the_other() {
    let spellings = ["./tests/a/mod.rs", "tests/a/mod.rs", "tests/b/mod.rs"];
    let [collected, all] = [true, false].map(|is_collected| {
        let fixture = Fixture::new();
        source(&fixture, WORKS);
        for folder in ["tests/a", "tests/b"] {
            fs::create_dir_all(fixture.repo.path().join(folder)).unwrap();
            write(&fixture, &format!("{folder}/mod.rs"), OTHER);
        }
        for (second, path) in (1..).zip(spellings) {
            run(
                &fixture,
                second,
                &[WORKS_PASSED, ("other", "pass", Some(path))],
            );
        }
        run(&fixture, 4, &[WORKS_PASSED, ("other", "pass", None)]);
        if is_collected {
            gc(&fixture);
        }
        run(&fixture, 5, &[WORKS_PASSED, ("other", "fail", None)]);
        run(&fixture, 6, &[WORKS_PASSED, ("other", "pass", None)]);
        assert_not_healthy(&fixture);
        fixture.json()["recordedFailures"].clone()
    });
    assert_eq!(collected, all);
    assert_eq!(collected.as_array().map(Vec::len), Some(1), "{collected}");
}

/// `gc` keeps the pass that ends the failure of a test which moved to another file.
#[trace("FR-030-AC-56")]
#[test]
fn gc_keeps_the_pass_that_ends_the_failure_of_a_moved_test() {
    let fixture = Fixture::new();
    let (a, b) = (Some("tests/a.rs"), Some("tests/b.rs"));
    source(&fixture, &format!("{WORKS}{OTHER}"));
    let works = ("works", "pass", a);
    run(&fixture, 1, &[works, ("other", "fail", a)]);
    source(&fixture, WORKS);
    write(&fixture, "tests/b.rs", OTHER);
    run(&fixture, 2, &[works, ("other", "fail", b)]);
    run(&fixture, 3, &[works, ("other", "pass", None)]);
    run(&fixture, 4, &[works]);
    let before = assert_healthy(&fixture);

    gc(&fixture);

    assert_eq!(assert_healthy(&fixture), before);
}

/// The failed test left its file and two other files hold a test of its name.
#[trace("FR-032-AC-61")]
#[test]
fn a_later_pass_ends_the_failure_of_a_test_that_left_its_file() {
    let [a, b, c] = ["tests/a.rs", "tests/b.rs", "tests/c.rs"].map(Some);
    for passed_before_it_left in [false, true] {
        let fixture = Fixture::new();
        source(&fixture, &format!("{WORKS}{OTHER}"));
        let works = ("works", "pass", a);
        run_with_id(&fixture, 1, &[works, ("other", "fail", a)]);
        if passed_before_it_left {
            run_with_id(&fixture, 2, &[works, ("other", "pass", a)]);
        }
        source(&fixture, WORKS);
        write(&fixture, "tests/b.rs", OTHER);
        write(&fixture, "tests/c.rs", OTHER);
        run_with_id(
            &fixture,
            3,
            &[works, ("other", "pass", b), ("other", "pass", c)],
        );

        let text = assert_healthy(&fixture);
        assert!(!text.contains("Recorded failures"), "{text}");
    }
}

/// Two files hold a test of the name, both failed, only one passed and its file is
/// deleted: the other has never passed.
#[trace("FR-032-AC-25", "FR-032-AC-61")]
#[test]
fn deleting_a_file_that_passed_does_not_end_the_failure_in_another() {
    let fixture = Fixture::new();
    let (b, c) = (Some("tests/b.rs"), Some("tests/c.rs"));
    source(&fixture, WORKS);
    write(&fixture, "tests/b.rs", OTHER);
    write(&fixture, "tests/c.rs", OTHER);
    run_with_id(
        &fixture,
        1,
        &[WORKS_PASSED, ("other", "fail", b), ("other", "fail", c)],
    );
    run_with_id(&fixture, 2, &[WORKS_PASSED, ("other", "pass", b)]);
    assert_not_healthy(&fixture);

    fs::remove_file(fixture.repo.path().join("tests/b.rs")).unwrap();

    let text = assert_not_healthy(&fixture);
    assert!(text.contains("Recorded failures"), "{text}");
}

/// Two files hold a test of the name, both failed, the later pass names no file and
/// one of the files is deleted: nothing shows that the other has passed.
#[trace("FR-032-AC-25", "FR-032-AC-61")]
#[test]
fn a_pass_without_a_file_does_not_end_the_failure_beside_a_deleted_file() {
    let fixture = Fixture::new();
    let (b, c) = (Some("tests/b.rs"), Some("tests/c.rs"));
    source(&fixture, WORKS);
    write(&fixture, "tests/b.rs", OTHER);
    write(&fixture, "tests/c.rs", OTHER);
    run_with_id(
        &fixture,
        1,
        &[WORKS_PASSED, ("other", "fail", b), ("other", "fail", c)],
    );
    run_with_id(&fixture, 2, &[WORKS_PASSED, ("other", "pass", None)]);
    assert_not_healthy(&fixture);

    fs::remove_file(fixture.repo.path().join("tests/b.rs")).unwrap();

    let before = assert_not_healthy(&fixture);
    assert!(before.contains("Recorded failures"), "{before}");

    gc(&fixture);

    assert_eq!(assert_not_healthy(&fixture), before);
}

/// The same with the file kept and only its test removed.
#[trace("FR-032-AC-25", "FR-032-AC-61")]
#[test]
fn a_pass_without_a_file_does_not_end_the_failure_beside_a_removed_test() {
    let fixture = Fixture::new();
    let (b, c) = (Some("tests/b.rs"), Some("tests/c.rs"));
    source(&fixture, WORKS);
    write(&fixture, "tests/b.rs", OTHER);
    write(&fixture, "tests/c.rs", OTHER);
    run_with_id(
        &fixture,
        1,
        &[WORKS_PASSED, ("other", "fail", b), ("other", "fail", c)],
    );
    run_with_id(&fixture, 2, &[WORKS_PASSED, ("other", "pass", None)]);
    assert_not_healthy(&fixture);

    write(&fixture, "tests/b.rs", "");

    let before = assert_not_healthy(&fixture);
    assert!(before.contains("Recorded failures"), "{before}");

    gc(&fixture);

    assert_eq!(assert_not_healthy(&fixture), before);
}

/// `b.rs` and `c.rs` shared a run, so failures of one of them alone since then do not
/// make the other one a test that moved, also when no retained failure shares a run.
#[trace("FR-032-AC-25", "FR-032-AC-61", "FR-030-AC-53")]
#[test]
fn a_later_failure_alone_does_not_hide_that_two_files_shared_a_run() {
    let (b, c) = (Some("tests/b.rs"), Some("tests/c.rs"));
    for alone in [&[b][..], &[c], &[b, c]] {
        let fixture = Fixture::new();
        source(&fixture, WORKS);
        write(&fixture, "tests/b.rs", OTHER);
        write(&fixture, "tests/c.rs", OTHER);
        run_with_id(
            &fixture,
            1,
            &[WORKS_PASSED, ("other", "fail", b), ("other", "fail", c)],
        );
        let mut second = 1;
        for file in alone {
            second += 1;
            run_with_id(&fixture, second, &[WORKS_PASSED, ("other", "fail", *file)]);
        }
        run_with_id(
            &fixture,
            second + 1,
            &[WORKS_PASSED, ("other", "pass", None)],
        );
        assert_not_healthy(&fixture);

        write(&fixture, "tests/b.rs", "");

        let before = assert_not_healthy(&fixture);
        assert!(before.contains("Recorded failures"), "{alone:?} {before}");

        gc(&fixture);

        assert_eq!(assert_not_healthy(&fixture), before, "{alone:?}");
    }
}

/// Two files that never had a result in one run leave the records of a moved test, so
/// the pass without a file ends the failure for the criterion once the file is kept
/// without its test. The failure stays listed.
#[trace("FR-032-AC-25", "FR-032-AC-61")]
#[test]
fn a_pass_without_a_file_ends_the_failure_of_files_that_never_shared_a_run() {
    let (b, c) = (Some("tests/b.rs"), Some("tests/c.rs"));
    for [first, second] in [[b, c], [c, b]] {
        let fixture = Fixture::new();
        source(&fixture, WORKS);
        write(&fixture, "tests/b.rs", OTHER);
        write(&fixture, "tests/c.rs", OTHER);
        run_with_id(&fixture, 1, &[WORKS_PASSED, ("other", "fail", first)]);
        run_with_id(&fixture, 2, &[WORKS_PASSED, ("other", "fail", second)]);
        run_with_id(&fixture, 3, &[WORKS_PASSED, ("other", "pass", None)]);
        assert_not_healthy(&fixture);

        write(&fixture, "tests/b.rs", "");

        let before = assert_healthy(&fixture);
        assert!(before.contains("Recorded failures"), "{before}");
        assert!(before.contains("SUITE-1:other failed"), "{before}");

        gc(&fixture);

        assert_eq!(assert_healthy(&fixture), before);
    }
}

/// A failure that says nothing about its source takes no criterion from an earlier
/// failure that a pass has ended, so `gc` cannot change the answer.
#[trace("FR-030-AC-56", "FR-032-AC-29")]
#[test]
fn a_failure_takes_no_criterion_from_an_ended_one() {
    let fixture = Fixture::new();
    let b = Some("tests/b.rs");
    source(&fixture, WORKS);
    write(&fixture, "tests/b.rs", OTHER);
    run(&fixture, 1, &[WORKS_PASSED, ("other", "fail", b)]);
    run(&fixture, 2, &[WORKS_PASSED, ("other", "pass", b)]);
    fs::remove_file(fixture.repo.path().join("tests/b.rs")).unwrap();
    source(&fixture, &format!("{WORKS}{UNTAGGED}"));
    run(&fixture, 3, &[WORKS_PASSED, ("other", "fail", b)]);
    run(&fixture, 4, &[WORKS_PASSED]);
    let before = assert_healthy(&fixture);

    gc(&fixture);

    assert_eq!(assert_healthy(&fixture), before);
}

/// Tracked by PLAT-3550: the tagged test never ran, and another one's result named the id.
#[trace("FR-032-AC-69", "FR-032-AC-70")]
#[test]
fn a_criterion_that_only_another_test_backs_is_named() {
    let fixture = Fixture::new();
    source(&fixture, &format!("{WORKS}{UNTAGGED}"));
    run_with_id(&fixture, 1, &[("other", "pass", None)]);
    let text = assert_healthy(&fixture);
    let named = "FR-001-AC-1: the result comes from other, which carries no tag of the \
                 criterion, and there is no result of works, which does";
    assert!(text.contains(named), "{text}");
    assert!(!text.contains("nothing to report"), "{text}");
    assert_eq!(fixture.json()["resultsOfOtherTests"], json!([named]));
    let matrix = fixture.quoin(&["matrix"]);
    let said = String::from_utf8_lossy(&matrix.stderr).into_owned();
    assert!(said.contains(named), "{said}");

    // The tagged test ran as well, or it is the only one: nothing to name.
    run_with_id(&fixture, 2, &[("other", "pass", None), WORKS_PASSED]);
    assert!(!assert_healthy(&fixture).contains("carries no tag"));
    assert_eq!(fixture.json().get("resultsOfOtherTests"), None);

    // It was skipped: that is no result either, and the sentence says so.
    let skipped = [("other", "pass", None), ("works", "skip", None)];
    run_with_id(&fixture, 3, &skipped);
    let text = assert_healthy(&fixture);
    let named = "FR-001-AC-1: the result comes from other, which carries no tag of the \
                 criterion, and works, which does, was skipped";
    assert!(text.contains(named), "{text}");
    assert!(!text.contains("nothing to report"), "{text}");
    assert_eq!(fixture.json()["resultsOfOtherTests"], json!([named]));
}

/// Tracked by PLAT-3589: one of two tagged tests passed and the other one was skipped.
#[trace("FR-032-AC-71")]
#[test]
fn a_tagged_test_that_was_skipped_beside_a_result_is_named() {
    let fixture = Fixture::new();
    source(&fixture, &format!("{WORKS}{OTHER}"));
    run_with_id(&fixture, 1, &[WORKS_PASSED, ("other", "pass", None)]);
    assert!(assert_healthy(&fixture).contains("nothing to report"));

    run_with_id(&fixture, 2, &[WORKS_PASSED, ("other", "skip", None)]);
    let text = assert_healthy(&fixture);
    let named = "FR-001-AC-1: the result comes from works alone. The tag is also on other, which \
                 was skipped";
    assert!(text.contains(named), "{text}");
    assert!(!text.contains("nothing to report"), "{text}");
    assert_eq!(fixture.json()["taggedTestsSkipped"], json!([named]));
    let matrix = fixture.quoin(&["matrix"]);
    let said = String::from_utf8_lossy(&matrix.stderr).into_owned();
    assert!(said.contains(named), "{said}");
}
