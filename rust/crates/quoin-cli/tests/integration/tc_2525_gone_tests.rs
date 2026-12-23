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
/// `UNTAGGED` and `TAGGED` with a syntax error, so Quire reads no test in them.
const BROKEN: &str = "#[test]\nfn works() {}\nfn broken( {{{\n";
const BROKEN_TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\nfn broken( {{{\n";
const RENAMED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn renamed() {}\n";
const TWO: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const TWO_WITHOUT_WORKS: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const OTHER_ONLY: &str = "#[test]\nfn unrelated() {}\n";
const RENAMED_BESIDE_WORKS: &str =
    "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn renamed() {}\n#[test]\nfn works() {}\n";
/// `TAGGED` and `UNTAGGED` with the mark of a skipped test.
const TAGGED_MARKED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\n#[ignore]\nfn works() {}\n";
const UNTAGGED_MARKED: &str = "#[test]\n#[ignore]\nfn works() {}\n";
const TWO_WITH_WORKS_MARKED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\n#[ignore]\nfn works() {}\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn other() {}\n";
const CASE_TAGGED: &str = "#[trace(\"TC-001\")]\n#[test]\nfn works() {}\n";
const CASE_ON_ANOTHER: &str =
    "#[test]\nfn works() {}\n#[trace(\"TC-001\")]\n#[test]\nfn never_run() {}\n";
const CASE_ROW: &str = "(TC-001)";

const TAG_REMOVED: &str = "SUITE-1:works is withdrawn: the test no longer carries";
const TEST_REMOVED: &str = "SUITE-1:works is withdrawn: the test is no longer in the source";
const MARKED: &str =
    "SUITE-1:works is withdrawn: the source marks the test as skipped, and did not";
const MARK_NOT_RECORDED: &str = "SUITE-1:works is not evaluated: the source marks the test as skipped, and the store does not say whether it did when the result was recorded; run the suite again and record it";
const MARKED_AND_SKIPPED: &str = "whether it did when the result was recorded; the newest run skipped it, so it needs a run in which it passes";
const LOST: &str = "SUITE-1:works is not evaluated: the test left the source before its result";
const LOST_REMEDY: &str =
    "; record a run without it, or give it the tag and a name that is in the source";
const NOT_RECORDED: &str = "SUITE-1:works is not evaluated: the store does not say";
const UNREADABLE: &str = "SUITE-1:works is not evaluated: the test was not found and an unread file may hold it or the criterion's tag (tests/a.rs); make each file readable, or exclude one that holds neither";
const UNREADABLE_STRAY: &str = "SUITE-1:works is not evaluated: the test was not found and an unread file may hold it or the criterion's tag (tests/stray.rs);";
const SKIPPED: &str = "SUITE-1:works[case-1] is not evaluated: the store does not say whether the test was in the source; the newest run skipped it, so it needs a run in which it passes";
const FAILED_WITHOUT_TAG: &str = "SUITE-1:works failed and stays until its suite is recorded";
const BOUND: &str = "bound by SUITE-1 (run 2026-12-22T00:00:01Z)";
const BOUND_BY_1_AT_2: &str = "bound by SUITE-1 (run 2026-12-22T00:00:02Z)";
const BOUND_BY_3: &str = "bound by SUITE-1 (run 2026-12-22T00:00:03Z)";
/// The test counts, but the newest mock inspection does not answer for its result
/// (FR-032-AC-39), as for a name that no test function in the source has.
const OPEN_AFTER_1: &str =
    "bound by SUITE-1 (run 2026-12-22T00:00:01Z); not evaluated: mocked-confirmation";
const OPEN_AFTER_2: &str =
    "bound by SUITE-1 (run 2026-12-22T00:00:02Z); not evaluated: mocked-confirmation";
const OPEN_AFTER_3: &str =
    "bound by SUITE-1 (run 2026-12-22T00:00:03Z); not evaluated: mocked-confirmation";
const NO_EVIDENCE: &str = "undischarged: no evidence is bound to FR-001-AC-1 |";

/// One thing that happens to the repository.
#[derive(Clone, Copy)]
enum Step {
    /// `tests/a.rs` holds this text.
    Source(&'static str),
    /// The criterion's row states this verification method.
    Row(&'static str),
    /// `tests/a.rs` moves to `tests/b.rs`.
    Move,
    /// `tests/a.rs` is deleted.
    Delete,
    /// `tests/a.rs` keeps its text and is not UTF-8 any more.
    Garble,
    /// `tests/stray.rs` holds these bytes. `inspect-mocks` refuses a tree with such
    /// a file, so a story records its suite once before.
    Stray(&'static [u8]),
    /// `tests/b.rs` holds this text.
    Twin(&'static str),
    /// `works` passes in this suite at this second, with this file in its result.
    PassIn(&'static str, u32, &'static str),
    /// The suite is recorded at this second with these results, each of which
    /// names the criterion.
    Record(u32, &'static [(&'static str, &'static str)]),
    /// The same, with results that name the test case and not the criterion.
    RecordCase(u32, &'static [(&'static str, &'static str)]),
    /// The same, with results that name neither.
    RecordBare(u32, &'static [(&'static str, &'static str)]),
    /// The same for a second suite.
    Other(u32, &'static [(&'static str, &'static str)]),
    /// The stored origins, files and marks are dropped, as in a store of an earlier version.
    ForgetOrigins,
    /// The stored files are dropped, and the origins are not.
    ForgetFiles,
}
use Step::{
    Delete, ForgetFiles, ForgetOrigins, Garble, Move, Other, PassIn, Record, RecordBare,
    RecordCase, Row, Source, Stray, Twin,
};

const PASS: &[(&str, &str)] = &[("works", "pass")];
const SKIP: &[(&str, &str)] = &[("works", "skip")];
const FAIL: &[(&str, &str)] = &[("works", "fail")];
const OTHER_PASS: &[(&str, &str)] = &[("other", "pass")];
const UNRELATED: &[(&str, &str)] = &[("unrelated", "skip")];
/// A name that no test in the source has, as a parameterised test reports it.
const GENERATED: &[(&str, &str)] = &[("works[case-1]", "pass")];
const GENERATED_SKIP: &[(&str, &str)] = &[("works[case-1]", "skip")];
/// Not UTF-8, and with the id of another criterion only.
const NO_ID: &[u8] = b"#[trace(\"FR-001-AC-12\")]\nfn stray() {} // \xff\n";
/// The start of a file in UTF-16.
const UTF_16: &[u8] = b"\xff\xfef\0n\0 \0s\0";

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
        status: "undischarged",
        detail: OPEN_AFTER_1,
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
        steps: &[Source(TAGGED), Garble, Record(1, PASS), Source(RENAMED)],
        status: "undischarged",
        detail: NOT_RECORDED,
    },
    Story {
        name: "tag removed, old results recorded as a new run",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(UNTAGGED),
            Record(2, PASS),
        ],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "lost, then an untagged test takes the old name",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(RENAMED),
            Record(2, PASS),
            Source(RENAMED_BESIDE_WORKS),
            Record(3, PASS),
        ],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "never tagged, recorded without it, restored and recorded again",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            Source(OTHER_ONLY),
            Record(2, PASS),
            Source(UNTAGGED),
            Record(3, PASS),
        ],
        status: "bound",
        detail: BOUND_BY_3,
    },
    Story {
        name: "a tagged test became a generated one",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(OTHER_ONLY),
            Record(2, PASS),
            Record(3, PASS),
        ],
        status: "undischarged",
        detail: LOST_REMEDY,
    },
    Story {
        name: "old store, failing, deleted and recorded without it",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Record(2, FAIL),
            ForgetOrigins,
            Source(OTHER_ONLY),
            RecordBare(3, UNRELATED),
        ],
        status: "no run evidence",
        detail: "undischarged: FR-001-AC-1 ran and failed, and no passing run is bound",
    },
    Story {
        name: "old store, tag removed and recorded without the criterion",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            ForgetOrigins,
            Source(UNTAGGED),
            RecordBare(2, PASS),
        ],
        status: "no run evidence",
        detail: NO_EVIDENCE,
    },
    Story {
        name: "stated limit: a test that left the store is judged as new",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(RENAMED),
            Record(2, &[("renamed", "pass")]),
            Record(3, PASS),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_3,
    },
    Story {
        name: "a partial recording does not hold the only test",
        steps: &[Source(TAGGED), Record(1, PASS), Record(2, UNRELATED)],
        status: "suspect",
        detail: "vacuous-evidence",
    },
    Story {
        name: "test case tag kept",
        steps: &[Row(CASE_ROW), Source(CASE_TAGGED), RecordCase(1, PASS)],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "test case tag removed",
        steps: &[
            Row(CASE_ROW),
            Source(CASE_TAGGED),
            RecordCase(1, PASS),
            Source(UNTAGGED),
        ],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "test case tag moved to a test that never ran",
        steps: &[
            Row(CASE_ROW),
            Source(CASE_TAGGED),
            RecordCase(1, PASS),
            Source(CASE_ON_ANOTHER),
        ],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "test case tag, test deleted",
        steps: &[
            Row(CASE_ROW),
            Source(CASE_TAGGED),
            RecordCase(1, PASS),
            Delete,
        ],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "old store, test case tag kept",
        steps: &[
            Row(CASE_ROW),
            Source(CASE_TAGGED),
            RecordCase(1, PASS),
            ForgetOrigins,
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "old store, reported name is not in the source",
        steps: &[
            Source(TAGGED),
            Record(1, &[("alarm-crate::alarm::works", "pass")]),
            ForgetOrigins,
        ],
        status: "undischarged",
        detail: "SUITE-1:alarm-crate::alarm::works is not evaluated: the store does not say",
    },
    Story {
        name: "old store, reported name is not in the source, recorded once more",
        steps: &[
            Source(TAGGED),
            Record(1, &[("alarm-crate::alarm::works", "pass")]),
            ForgetOrigins,
            Record(2, &[("alarm-crate::alarm::works", "pass")]),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_2,
    },
    Story {
        name: "tag removed, old results recorded under another suite",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(UNTAGGED),
            Other(2, PASS),
        ],
        status: "undischarged",
        detail: "SUITE-2:works is withdrawn: the test no longer carries",
    },
    Story {
        name: "deleted, old results recorded under another suite",
        steps: &[Source(TAGGED), Record(1, PASS), Delete, Other(2, PASS)],
        status: "undischarged",
        detail: "SUITE-2:works is not evaluated: the test left the source before its result",
    },
    Story {
        name: "a second suite runs the same tagged test",
        steps: &[Source(TAGGED), Record(1, PASS), Other(2, PASS)],
        status: "bound",
        detail: "bound by SUITE-2 (run 2026-12-22T00:00:02Z)",
    },
    Story {
        name: "tag removed, another test of the same name in another file",
        steps: &[
            Source(TAGGED),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(UNTAGGED),
            PassIn("SUITE-2", 2, "tests/b.rs"),
        ],
        status: "bound",
        detail: "bound by SUITE-2 (run 2026-12-22T00:00:02Z)",
    },
    Story {
        name: "tag removed, two tests of the same name and no file in the results",
        steps: &[
            Source(TAGGED),
            Twin(UNTAGGED),
            Record(1, PASS),
            Source(UNTAGGED),
            Other(2, PASS),
        ],
        status: "undischarged",
        detail: "SUITE-2:works is withdrawn: the test no longer carries",
    },
    Story {
        name: "an unrelated file cannot be read, generated name",
        steps: &[
            Source(RENAMED),
            RecordBare(1, UNRELATED),
            Stray(NO_ID),
            Record(2, GENERATED),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_2,
    },
    Story {
        name: "an unrelated file cannot be read, generated name, no tag",
        steps: &[
            Source(UNTAGGED),
            RecordBare(1, UNRELATED),
            Stray(NO_ID),
            Record(2, GENERATED),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_2,
    },
    Story {
        name: "an unrelated file cannot be read, old store recorded once more",
        steps: &[
            Source(TAGGED),
            Record(1, GENERATED),
            ForgetOrigins,
            Stray(NO_ID),
            Record(2, GENERATED),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_2,
    },
    Story {
        name: "deleted, while an unrelated file cannot be read",
        steps: &[Source(TAGGED), Record(1, PASS), Stray(NO_ID), Delete],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "deleted, while a file in UTF-16 cannot be read",
        steps: &[Source(TAGGED), Record(1, PASS), Stray(UTF_16), Delete],
        status: "undischarged",
        detail: UNREADABLE_STRAY,
    },
    Story {
        name: "the file with the tag cannot be read, then it can",
        steps: &[Source(TAGGED), Record(1, PASS), Garble, Source(TAGGED)],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "the file with the test case tag cannot be read",
        steps: &[
            Row(CASE_ROW),
            Source(CASE_TAGGED),
            RecordCase(1, PASS),
            Garble,
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "tag removed, and the file cannot be read any more",
        steps: &[Source(TAGGED), Record(1, PASS), Source(UNTAGGED), Garble],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "never tagged, its file cannot be read",
        steps: &[Source(UNTAGGED), Record(1, PASS), Garble],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "never tagged, its file cannot be read, recorded again",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            Garble,
            Record(2, PASS),
            Record(3, PASS),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "never tagged, its file could not be read for a while",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            Garble,
            Record(2, PASS),
            Source(UNTAGGED),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_2,
    },
    Story {
        name: "never tagged, its file could not be read and is deleted",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            Garble,
            Record(2, PASS),
            Delete,
        ],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "never tagged, deleted instead, recorded again",
        steps: &[Source(UNTAGGED), Record(1, PASS), Delete, Record(2, PASS)],
        status: "undischarged",
        detail: LOST,
    },
    Story {
        name: "store without files, its file cannot be read",
        steps: &[Source(UNTAGGED), Record(1, PASS), ForgetFiles, Garble],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "stated limit: moved into a file that cannot be read",
        steps: &[
            Source(UNTAGGED),
            Record(1, PASS),
            Delete,
            Stray(b"#[test]\nfn works() {} // \xff\n"),
        ],
        status: "undischarged",
        detail: TEST_REMOVED,
    },
    Story {
        name: "tag removed, tagged namesake, then its file does not parse",
        steps: &[
            Source(TAGGED),
            Twin(TAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(UNTAGGED),
            Source(BROKEN),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "tag removed, tagged namesake, its file did not parse for a while",
        steps: &[
            Source(TAGGED),
            Twin(TAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(BROKEN),
            Source(UNTAGGED),
        ],
        status: "undischarged",
        detail: TAG_REMOVED,
    },
    Story {
        name: "tagged namesake, its file did not parse and is deleted",
        steps: &[
            Source(TAGGED),
            Twin(TAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(BROKEN),
            Delete,
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "tag kept, untagged namesake, then its file does not parse",
        steps: &[
            Source(TAGGED),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(BROKEN_TAGGED),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "untagged namesake, its file does not parse, the suite is recorded without it",
        steps: &[
            Source(TAGGED),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            Source(BROKEN),
            RecordBare(2, UNRELATED),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "no file in the results, a tagged namesake comes later, its file does not parse",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Twin(TAGGED),
            Source(BROKEN),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "no file in the results, two files hold the test, one does not parse",
        steps: &[
            Source(TAGGED),
            Twin(TAGGED),
            Record(1, PASS),
            Source(BROKEN),
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "first recorded while its file does not parse, untagged namesake",
        steps: &[
            Source(BROKEN),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "first recorded while its file does not parse, tagged namesake",
        steps: &[
            Source(BROKEN),
            Twin(TAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "first recorded while its file with the tag does not parse, untagged namesake",
        steps: &[
            Source(BROKEN_TAGGED),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "first recorded while its file with the tag does not parse, tagged namesake",
        steps: &[
            Source(BROKEN_TAGGED),
            Twin(TAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
        ],
        status: "undischarged",
        detail: UNREADABLE,
    },
    Story {
        name: "its file does not parse, another suite holds a tagged namesake and then skips it",
        steps: &[
            Source(BROKEN),
            Twin(TAGGED),
            PassIn("SUITE-2", 1, "tests/b.rs"),
            PassIn("SUITE-1", 2, "tests/a.rs"),
            Other(3, SKIP),
        ],
        status: "bound",
        detail: BOUND_BY_1_AT_2,
    },
    Story {
        name: "its file does not parse, the namesake of another suite is recorded first and deleted",
        steps: &[
            Source(BROKEN),
            Twin(UNTAGGED),
            PassIn("SUITE-2", 1, "tests/b.rs"),
            PassIn("SUITE-1", 2, "tests/a.rs"),
            Twin(""),
        ],
        status: "bound",
        detail: "SUITE-2:works is withdrawn: the test is no longer in the source",
    },
    Story {
        name: "its file does not parse, the namesake of another suite is recorded second and deleted",
        steps: &[
            Source(BROKEN),
            Twin(UNTAGGED),
            PassIn("SUITE-1", 1, "tests/a.rs"),
            PassIn("SUITE-2", 2, "tests/b.rs"),
            Twin(""),
        ],
        status: "bound",
        detail: "SUITE-2:works is withdrawn: the test is no longer in the source",
    },
    Story {
        name: "never tagged, the file of the tagged namesake of another suite does not parse",
        steps: &[
            Source(UNTAGGED),
            Twin(TAGGED),
            PassIn("SUITE-2", 1, "tests/b.rs"),
            Twin(BROKEN),
            PassIn("SUITE-1", 2, "tests/a.rs"),
        ],
        status: "bound",
        detail: BOUND_BY_1_AT_2,
    },
    Story {
        name: "generated name, skipped in each run",
        steps: &[
            Source(TAGGED),
            Record(1, GENERATED_SKIP),
            Record(2, GENERATED_SKIP),
        ],
        status: "undischarged",
        detail: SKIPPED,
    },
    Story {
        name: "old store, generated name, skipped in the new run",
        steps: &[
            Source(TAGGED),
            Record(1, GENERATED),
            ForgetOrigins,
            Record(2, GENERATED_SKIP),
        ],
        status: "undischarged",
        detail: SKIPPED,
    },
    Story {
        name: "old store, generated name, skipped and then passing",
        steps: &[
            Source(TAGGED),
            Record(1, GENERATED),
            ForgetOrigins,
            Record(2, GENERATED_SKIP),
            Record(3, GENERATED),
        ],
        status: "undischarged",
        detail: OPEN_AFTER_3,
    },
    Story {
        name: "marked as skipped after it passed",
        steps: &[Source(TAGGED), Record(1, PASS), Source(TAGGED_MARKED)],
        status: "undischarged",
        detail: MARKED,
    },
    Story {
        name: "never tagged, marked as skipped after it passed",
        steps: &[Source(UNTAGGED), Record(1, PASS), Source(UNTAGGED_MARKED)],
        status: "undischarged",
        detail: MARKED,
    },
    Story {
        name: "marked as skipped, and the mark is removed again",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(TAGGED_MARKED),
            Source(TAGGED),
        ],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "marked as skipped, and run in spite of it",
        steps: &[Source(TAGGED_MARKED), Record(1, PASS)],
        status: "bound",
        detail: BOUND,
    },
    Story {
        name: "marked as skipped after it passed, then run in spite of it",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(TAGGED_MARKED),
            Record(2, PASS),
        ],
        status: "bound",
        detail: BOUND_BY_1_AT_2,
    },
    Story {
        name: "marked as skipped after it passed, then skipped in the new run",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Source(TAGGED_MARKED),
            Record(2, SKIP),
        ],
        status: "undischarged",
        detail: MARKED_AND_SKIPPED,
    },
    Story {
        name: "failing, then marked as skipped",
        steps: &[
            Source(TAGGED),
            Record(1, PASS),
            Record(2, FAIL),
            Source(TAGGED_MARKED),
        ],
        status: "stale",
        detail: FAILED_WITHOUT_TAG,
    },
    Story {
        name: "one of two tests marked as skipped",
        steps: &[
            Source(TWO),
            Record(1, &[("works", "pass"), ("other", "pass")]),
            Source(TWO_WITH_WORKS_MARKED),
        ],
        status: "bound",
        detail: MARKED,
    },
    Story {
        name: "old store, marked as skipped",
        steps: &[Source(TAGGED_MARKED), Record(1, PASS), ForgetOrigins],
        status: "undischarged",
        detail: MARK_NOT_RECORDED,
    },
    Story {
        name: "old store, marked as skipped, run in spite of it and recorded",
        steps: &[
            Source(TAGGED_MARKED),
            Record(1, PASS),
            ForgetOrigins,
            Record(2, PASS),
        ],
        status: "bound",
        detail: BOUND_BY_1_AT_2,
    },
];

/// Record `results`, each of which names `ids`.
fn record(fixture: &Fixture, suite: &str, second: u32, ids: &[&str], results: &[(&str, &str)]) {
    let entries: Vec<Value> = results
        .iter()
        .map(|(symbol, outcome)| json!({"symbol": symbol, "outcome": outcome, "traceIds": ids}))
        .collect();
    let results = json!({ "entries": entries }).to_string();
    fixture.record(suite, second, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
}

fn play(steps: &[Step]) -> Fixture {
    let fixture = Fixture::new();
    let tests = fixture.repo.path().join("tests");
    let file = tests.join("a.rs");
    let spec = fixture.repo.path().join("spec/FR-001.md");
    for step in steps {
        match step {
            Source(text) => fs::write(&file, text).unwrap(),
            Move => fs::rename(&file, tests.join("b.rs")).unwrap(),
            Delete => fs::remove_file(&file).unwrap(),
            Garble => {
                let text = fs::read(&file).unwrap();
                fs::write(&file, [&text[..], b"// \xff\xfe\n"].concat()).unwrap();
            }
            Stray(bytes) => fs::write(tests.join("stray.rs"), bytes).unwrap(),
            Twin(text) => fs::write(tests.join("b.rs"), text).unwrap(),
            PassIn(suite, second, path) => {
                let entry = json!({
                    "symbol": "works", "outcome": "pass", "traceIds": [ID], "path": path
                });
                let results = json!({ "entries": [entry] }).to_string();
                fixture.record(suite, *second, ["entries", "t 1.0.0"], &results, &[]);
                fixture.quoin(&["evidence", "inspect-mocks", "--suite", suite]);
            }
            Record(second, results) => record(&fixture, "SUITE-1", *second, &[ID], results),
            RecordCase(second, results) => {
                record(&fixture, "SUITE-1", *second, &["TC-001"], results);
            }
            RecordBare(second, results) => record(&fixture, "SUITE-1", *second, &[], results),
            Other(second, results) => record(&fixture, "SUITE-2", *second, &[ID], results),
            Row(method) => {
                let text = fs::read_to_string(&spec).unwrap();
                fs::write(
                    &spec,
                    text.replace("It works. |  |", &format!("It works. | {method} |")),
                )
                .unwrap();
            }
            ForgetOrigins => forget(&fixture, &["origins", "files", "skipMarked"]),
            ForgetFiles => forget(&fixture, &["files"]),
        }
    }
    fixture
}

/// The first binding of the store loses these members.
fn forget(fixture: &Fixture, members: &[&str]) {
    let store = fixture.repo.path().join("spec/evidence/bindings.json");
    let mut stored: Value = serde_json::from_slice(&fs::read(&store).unwrap()).unwrap();
    let binding = stored["bindings"][0].as_object_mut().unwrap();
    for member in members {
        binding.remove(*member);
    }
    fs::write(&store, stored.to_string()).unwrap();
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
    "FR-030-AC-49",
    "FR-030-AC-50",
    "FR-030-AC-71",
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

/// The stored files are relative to the project root, so the store says the same in
/// another checkout, whichever way the project was named.
#[trace("FR-030-AC-47", "FR-030-AC-49")]
#[test]
fn the_stored_files_work_in_another_checkout() {
    let first = play(&[Source(UNTAGGED), Record(1, PASS)]);
    let root = first.repo.path().to_str().unwrap();
    let results = r#"{"entries":[{"symbol":"works","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
    fs::write(first.repo.path().join("results.json"), results).unwrap();
    let mut record = vec!["evidence", "record", "--module", root, "--suite", "SUITE-1"];
    record.extend(["--adapter", "entries", "--tool", "t 1.0.0"]);
    record.extend(["--timestamp", "2026-12-22T00:00:02Z"]);
    record.extend(["--results", "results.json"]);
    let store = first.repo.path().join("spec/evidence");
    for is_absolute in [false, true] {
        if is_absolute {
            let output = first.quoin(&record);
            assert!(output.status.success(), "{output:?}");
        }
        let stored = fs::read(store.join("bindings.json")).unwrap();
        let stored: Value = serde_json::from_slice(&stored).unwrap();
        let files = &stored["bindings"][0]["files"];
        assert_eq!(files, &json!({"works": ["tests/a.rs"]}), "{is_absolute}");
    }

    let second = play(&[Source(UNTAGGED), Garble]);
    fs::rename(store, second.repo.path().join("spec/evidence")).unwrap();
    let text = matrix(&second).1;
    assert!(text.contains(UNREADABLE), "{text}");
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

/// A test that left the store is not named any more, and a criterion without
/// evidence is not better than one that is not evaluated.
#[trace("FR-030-AC-46", "FR-032-AC-32", "FR-032-AC-33")]
#[test]
fn no_evidence_is_not_better_than_evidence_that_is_not_evaluated() {
    let strict = |fixture: &Fixture| {
        let output = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
        output.status.code()
    };
    for later in [UNTAGGED, RENAMED, OTHER_ONLY] {
        let old = [Source(TAGGED), Record(1, PASS), ForgetOrigins];
        let undecided = play(&[&old[..], &[Source(later)]].concat());
        assert_eq!(matrix(&undecided).0["evidence_status"], "undischarged");
        assert_eq!(strict(&undecided), Some(1));

        let left = play(&[&old[..], &[Source(later), RecordBare(2, UNRELATED)]].concat());
        let (criterion, text) = matrix(&left);
        assert_eq!(criterion["evidence_status"], "no run evidence", "{text}");
        assert!(!text.contains("works"), "{text}");
        assert_eq!(strict(&left), Some(1));
        let report = left.json();
        assert_eq!(report["healthy"], json!([]));
        assert_eq!(report["findings"][0]["kind"], "undischarged");
        assert!(report.get("unbackedTests").is_none(), "{report}");
    }

    let kept = [
        Source(TWO),
        Record(1, &[("works", "pass"), ("other", "pass")]),
    ];
    let next = [
        ForgetOrigins,
        Source(TWO_WITHOUT_WORKS),
        Record(2, OTHER_PASS),
    ];
    let (criterion, text) = matrix(&play(&[&kept[..], &next].concat()));
    assert_eq!(criterion["evidence_status"], "bound", "{text}");
    assert!(!text.contains("works"), "{text}");
}

/// Running the suite again is named only where it helps.
#[trace("FR-032-AC-32")]
#[test]
fn a_remedy_is_named_only_where_it_works() {
    let again = "run the suite again";
    let old = play(&[Source(UNTAGGED), Record(1, PASS), ForgetOrigins]);
    assert!(matrix(&old).1.contains(again));
    for steps in [
        &[
            Source(TAGGED),
            Record(1, PASS),
            Source(OTHER_ONLY),
            Record(2, PASS),
        ][..],
        &[Source(TAGGED), Record(1, PASS), Garble],
        &[Source(TAGGED), Record(1, PASS), Delete],
    ] {
        let text = matrix(&play(steps)).1;
        assert!(!text.contains(again), "{text}");
    }
}

/// The matrix names the tests that carry a test case id apart from `binders`,
/// which stays as Quire gives it, and so does the static status.
#[trace("FR-030-AC-50", "FR-115-AC-32")]
#[test]
fn the_matrix_names_the_tests_that_carry_a_test_case_id() {
    let named = matrix(&play(&[Row(CASE_ROW), Source(CASE_TAGGED)])).0;
    let tests = named["test_case_binders"].as_array().unwrap();
    assert_eq!(tests.len(), 1, "{named}");
    assert_eq!(tests[0]["qualified_name"], "works");
    assert_eq!(tests[0]["path"], "tests/a.rs");

    let without = matrix(&play(&[Row(CASE_ROW), Source(UNTAGGED)])).0;
    assert_eq!(without["test_case_binders"], json!([]));
    for member in ["binders", "static_status"] {
        assert_eq!(named[member], without[member], "{member}");
    }
    let direct = matrix(&play(&[Source(TAGGED)])).0;
    assert_eq!(direct["test_case_binders"], json!([]));
    assert_eq!(direct["binders"][0]["qualified_name"], "works");
}

/// A cargo-nextest report, as `quoin-suite-trace` annotates it, names a test by
/// its binary and module path, which the source does not. After an update one new
/// recording is enough, and the next one keeps it.
#[trace("FR-030-AC-46", "FR-030-AC-47")]
#[test]
fn a_nextest_report_in_an_old_store_needs_one_new_recording() {
    let report = r#"<testsuites name="nextest-run" tests="1" failures="0" errors="0"><testsuite name="alarm-crate" tests="1" disabled="0" errors="0" failures="0"><testcase name="alarm::works" classname="alarm-crate" time="0.004" file="src/alarm.rs"><properties><property name="trace" value="FR-001-AC-1"/></properties></testcase></testsuite></testsuites>"#;
    let fixture = play(&[]);
    let root = fixture.repo.path();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"alarm-crate\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/alarm.rs"), TAGGED).unwrap();
    let record = |second| {
        fixture.record(
            "SUITE-1",
            second,
            ["junit", "cargo-nextest 0.9.100"],
            report,
            &[],
        );
        fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
        matrix(&fixture)
    };
    assert_eq!(record(1).0["evidence_status"], "bound");
    forget(&fixture, &["origins", "files"]);
    let (criterion, text) = matrix(&fixture);
    assert_eq!(criterion["evidence_status"], "undischarged", "{text}");
    assert!(
        text.contains("alarm-crate::alarm::works is not evaluated"),
        "{text}"
    );
    for second in [2, 3] {
        let (criterion, text) = record(second);
        assert_eq!(criterion["evidence_status"], "bound", "{text}");
        assert!(!text.contains("not evaluated"), "{text}");
    }
}
