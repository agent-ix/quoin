// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Two tests of one name: which result the real commands take for the bound test
//! (FR-030, "Which result belongs to a bound test").

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::process::Output;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const ID: &str = "FR-001-AC-1";
const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const UNTAGGED: &str = "#[test]\nfn works() {}\n";
/// One file with two tests of the name, of which the first or both carry the tag.
const TWICE: &str = "#[cfg(unix)]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[cfg(not(unix))]\n#[test]\nfn works() {}\n";
const TWICE_TAGGED: &str = "#[cfg(unix)]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n#[cfg(not(unix))]\n#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
/// Files with a syntax error, so Quire reads no test in them.
const BROKEN: &str = "#[test]\nfn works() {}\nfn broken( {{{\n";
const BROKEN_OTHER: &str = "#[test]\nfn unrelated() {}\nfn broken( {{{\n";

const A: Option<&str> = Some("tests/a.rs");
const B: Option<&str> = Some("tests/b.rs");
const NOT_SAID: &str = "SUITE-1:works is not evaluated: the results do not say which test of this name ran (tests/a.rs, tests/b.rs); record the run again with the file of each result, relative to the repository, or give each test the criterion's tag or a name of its own";
const NOT_SAID_IN_A: &str = "which test of this name ran (tests/a.rs); record the run again";
const FAILED_NOT_SAID: &str = "SUITE-1:works failed and stays until its suite is recorded again: the results do not say which test of this name ran (tests/a.rs, tests/b.rs)";
const VACUOUS: &str =
    "every symbol bound to FR-001-AC-1 was skipped or absent from its run: SUITE-1:works";
const FAILED: &str = "is bound to SUITE-1:works, which reported failed";
const BOUND: &str = "bound by SUITE-1 (run 2026-12-22T00:00:02Z)";

/// The outcome of a result of `works`, the file it names, and whether it states the
/// criterion.
type Said<'a> = (&'a str, Option<&'a str>, bool);

/// What happens to the repository between the last recording and the audit.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Nothing,
    /// The store loses its origins and files, as one of an earlier version.
    Forget,
    /// `tests/a.rs` moves to `tests/c.rs`.
    Move,
    /// Both.
    MoveAndForget,
}

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    /// `tests/a.rs` and `tests/b.rs`.
    sources: [&'static str; 2],
    first: &'static [Said<'static>],
    second: &'static [Said<'static>],
    then: Then,
    status: &'static str,
    detail: &'static str,
}

/// Both tests pass, each with its file.
const BOTH: &[Said<'_>] = &[("pass", A, false), ("pass", B, false)];
const ONE: &[Said<'_>] = &[("pass", A, false)];
const NO_FILE: &[Said<'_>] = &[("pass", None, false)];
/// The bound test skipped and its namesake passed, and the other way round.
const SKIPPED: &[Said<'_>] = &[("skip", A, false), ("pass", B, false)];
const PASSED: &[Said<'_>] = &[("pass", A, false), ("skip", B, false)];

const fn case(
    name: &'static str,
    second: &'static [Said<'static>],
    status: &'static str,
    detail: &'static str,
) -> Case {
    Case {
        name,
        sources: [TAGGED, UNTAGGED],
        first: BOTH,
        second,
        then: Then::Nothing,
        status,
        detail,
    }
}

const fn then(then: Then, case: Case) -> Case {
    Case { then, ..case }
}

/// The case with other sources and another first run.
const fn with(sources: [&'static str; 2], first: &'static [Said<'static>], case: Case) -> Case {
    Case {
        sources,
        first,
        ..case
    }
}

const CASES: &[Case] = &[
    case("bound test skipped", SKIPPED, "suspect", VACUOUS),
    case(
        "bound test failed",
        &[("fail", A, false), ("pass", B, false)],
        "stale",
        FAILED,
    ),
    case(
        "bound test errored and failed",
        &[("fail", A, false), ("error", A, false), ("pass", B, false)],
        "stale",
        "which reported error",
    ),
    case(
        "bound test missing",
        &[("pass", B, false)],
        "suspect",
        VACUOUS,
    ),
    case("namesake skipped", PASSED, "bound", BOUND),
    case(
        "namesake failed",
        &[("pass", A, false), ("fail", B, false)],
        "bound",
        BOUND,
    ),
    case(
        "the result in the other file states the criterion",
        &[("skip", A, false), ("pass", B, true)],
        "bound",
        BOUND,
    ),
    case("no file, one passed", NO_FILE, "undischarged", NOT_SAID),
    case(
        "no file, one passed and one was skipped",
        &[("pass", None, false), ("skip", None, false)],
        "undischarged",
        NOT_SAID,
    ),
    case(
        "no file, both passed",
        &[("pass", None, false), ("pass", None, false)],
        "undischarged",
        NOT_SAID,
    ),
    case(
        "own pass beside a skip without a file",
        &[("pass", A, false), ("skip", None, false)],
        "bound",
        BOUND,
    ),
    case(
        "own pass beside a failure without a file",
        &[("pass", A, false), ("fail", None, false)],
        "stale",
        FAILED_NOT_SAID,
    ),
    case(
        "own skip beside a pass without a file",
        &[("skip", A, false), ("pass", None, false)],
        "undischarged",
        NOT_SAID,
    ),
    case(
        "no file, one passed and one failed",
        &[("pass", None, false), ("fail", None, false)],
        "stale",
        FAILED_NOT_SAID,
    ),
    case(
        "no file, both skipped",
        &[("skip", None, false), ("skip", None, false)],
        "suspect",
        VACUOUS,
    ),
    case(
        "no file, the result states the criterion",
        &[("pass", None, true), ("skip", None, false)],
        "bound",
        BOUND,
    ),
    case(
        "files relative to a subfolder",
        &[("pass", Some("a.rs"), false), ("skip", Some("b.rs"), false)],
        "undischarged",
        NOT_SAID,
    ),
    then(
        Then::Forget,
        case("old store, skipped", SKIPPED, "suspect", VACUOUS),
    ),
    then(
        Then::Forget,
        case("old store, passed", PASSED, "bound", BOUND),
    ),
    then(
        Then::Forget,
        case(
            "old store, no file",
            &[("pass", None, false), ("skip", None, false)],
            "undischarged",
            NOT_SAID,
        ),
    ),
    then(
        Then::Move,
        case("skipped, then moved", SKIPPED, "suspect", VACUOUS),
    ),
    then(
        Then::Move,
        case("passed, then moved", PASSED, "bound", BOUND),
    ),
    then(
        Then::MoveAndForget,
        case(
            "old store, skipped, then moved",
            SKIPPED,
            "suspect",
            VACUOUS,
        ),
    ),
    then(
        Then::MoveAndForget,
        case("old store, passed, then moved", PASSED, "bound", BOUND),
    ),
    with(
        [TAGGED, TAGGED],
        BOTH,
        case("both carry the criterion", SKIPPED, "bound", BOUND),
    ),
    with(
        [UNTAGGED, UNTAGGED],
        &[("pass", A, true)],
        case("never tagged, skipped", SKIPPED, "suspect", VACUOUS),
    ),
    with(
        [UNTAGGED, UNTAGGED],
        &[("pass", A, true)],
        case(
            "never tagged, missing",
            &[("pass", B, false)],
            "suspect",
            VACUOUS,
        ),
    ),
    // The first run binds nothing here, and the second one passes without a file.
    with(
        [TAGGED, UNTAGGED],
        &[("skip", None, false)],
        case("never bound, no file", NO_FILE, "undischarged", NOT_SAID),
    ),
    with(
        [TAGGED, TAGGED],
        &[("skip", None, false)],
        case(
            "never bound, no file, both carry the criterion",
            NO_FILE,
            "undischarged",
            NOT_SAID,
        ),
    ),
    with(
        [TWICE, ""],
        &[("pass", A, true)],
        case(
            "twice in one file, one was skipped",
            &[("pass", A, false), ("skip", A, false)],
            "undischarged",
            NOT_SAID_IN_A,
        ),
    ),
    with(
        [TWICE, ""],
        &[("pass", A, true)],
        case(
            "twice in one file, one is missing",
            ONE,
            "undischarged",
            NOT_SAID_IN_A,
        ),
    ),
    with(
        [TWICE, ""],
        &[("pass", A, true)],
        case(
            "twice in one file, one failed",
            &[("pass", A, false), ("fail", A, false)],
            "stale",
            FAILED,
        ),
    ),
    with(
        [TWICE_TAGGED, ""],
        ONE,
        case("twice in one file, both with the tag", ONE, "bound", BOUND),
    ),
    with(
        [TWICE_TAGGED, ""],
        ONE,
        case(
            "twice in one file, both with the tag, no file in the result",
            NO_FILE,
            "bound",
            BOUND,
        ),
    ),
    with(
        [TAGGED, ""],
        ONE,
        case(
            "no namesake, two results",
            &[("pass", A, false), ("skip", A, false)],
            "bound",
            BOUND,
        ),
    ),
    with(
        [TAGGED, ""],
        ONE,
        case("no namesake, no file", NO_FILE, "bound", BOUND),
    ),
    with(
        [TAGGED, BROKEN],
        ONE,
        case(
            "an unread file holds the name",
            NO_FILE,
            "undischarged",
            "ran (tests/a.rs, tests/b.rs (unread));",
        ),
    ),
    with(
        [TAGGED, BROKEN],
        ONE,
        case(
            "an unread file, own pass with its file",
            ONE,
            "bound",
            BOUND,
        ),
    ),
    with(
        [TAGGED, BROKEN_OTHER],
        ONE,
        case("an unread file without the name", NO_FILE, "bound", BOUND),
    ),
];

/// Record these entries as run `second` of the suite, and inspect it for mocks.
fn record_entries(fixture: &Fixture, second: u32, entries: &[Value]) {
    let results = json!({ "entries": entries }).to_string();
    fixture.record("SUITE-1", second, ["entries", "t 1.0.0"], &results, &[]);
    fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
}

/// Record results of `works`.
fn record(fixture: &Fixture, second: u32, said: &[Said<'_>]) {
    let entries: Vec<Value> = said
        .iter()
        .map(|(outcome, path, states)| {
            let mut entry = json!({"symbol": "works", "outcome": outcome});
            if let Some(path) = path {
                entry["path"] = json!(path);
            }
            if *states {
                entry["traceIds"] = json!([ID]);
            }
            entry
        })
        .collect();
    record_entries(fixture, second, &entries);
}

fn play(case: &Case, second: &[Said<'_>]) -> Fixture {
    let fixture = Fixture::new();
    let tests = fixture.repo.path().join("tests");
    for (file, text) in ["a.rs", "b.rs"].iter().zip(case.sources) {
        fs::write(tests.join(file), text).unwrap();
    }
    record(&fixture, 1, case.first);
    record(&fixture, 2, second);
    if matches!(case.then, Then::Move | Then::MoveAndForget) {
        fs::rename(tests.join("a.rs"), tests.join("c.rs")).unwrap();
    }
    if matches!(case.then, Then::Forget | Then::MoveAndForget) {
        let path = fixture.repo.path().join("spec/evidence/bindings.json");
        let mut stored: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let binding = stored["bindings"][0].as_object_mut().unwrap();
        binding.remove("origins").unwrap();
        binding.remove("files");
        fs::write(&path, stored.to_string()).unwrap();
    }
    fixture
}

/// The audit report, the exit code of `--strict`, the criterion of `quoin matrix
/// --json` and the text of `quoin matrix`.
fn read(fixture: &Fixture) -> (Value, Option<i32>, Value, String) {
    let strict = fixture.quoin(&["evidence", "audit", "--module", ".", "--strict"]);
    let json = fixture.quoin(&["matrix", "--module", ".", "--json"]);
    let matrix: Value = serde_json::from_slice(&json.stdout).unwrap();
    let text = fixture.quoin(&["matrix", "--module", "."]);
    (
        fixture.json(),
        strict.status.code(),
        matrix["requirements"][0]["criteria"][0].clone(),
        String::from_utf8(text.stdout).unwrap(),
    )
}

/// `quoin evidence audit --strict` and `quoin matrix` give the bound test its own
/// result, in both orders of the results.
#[trace(
    "FR-029-AC-25",
    "FR-030-AC-18",
    "FR-030-AC-57",
    "FR-030-AC-59",
    "FR-030-AC-61",
    "FR-030-AC-62",
    "FR-030-AC-63",
    "FR-032-AC-4",
    "FR-032-AC-54",
    "FR-032-AC-55",
    "FR-115-AC-33"
)]
#[test]
fn the_bound_test_has_its_own_result_in_every_order() {
    let mut wrong = Vec::new();
    for case in CASES {
        let mut reversed = case.second.to_vec();
        reversed.reverse();
        let forward = read(&play(case, case.second));
        let backward = read(&play(case, &reversed));
        if forward != backward {
            wrong.push(format!("{}: the order decides", case.name));
        }
        // A source file that cannot be parsed fails a strict audit (FR-029-AC-37).
        let all_read = !case.sources.iter().any(|source| source.contains("{{{"));
        for (audit, strict, criterion, text) in [forward, backward] {
            let is_healthy = audit["healthy"] == json!([ID]);
            let status = criterion["evidence_status"].as_str().unwrap();
            if status != case.status
                || !text.contains(case.detail)
                || is_healthy != (case.status == "bound")
                || (strict == Some(0)) != (is_healthy && all_read)
            {
                let line = text.lines().last().unwrap_or_default();
                wrong.push(format!(
                    "{}: expected {} with {:?}, got {status}, healthy {is_healthy}, strict {strict:?}: {line}",
                    case.name, case.status, case.detail
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A failure of a test that moved, or that lost its tag, is not lost behind another
/// passing test of the criterion, with and without a tagged namesake elsewhere.
#[trace("FR-030-AC-61", "FR-032-AC-34")]
#[test]
fn a_failure_in_a_file_of_the_test_stays_beside_another_passing_test() {
    let entry = |symbol: &str, outcome: &str, path: &str| json!({"symbol": symbol, "outcome": outcome, "path": path});
    // `tests/a.rs` and `tests/b.rs` after the first run, and the file that fails.
    for (sources, failing) in [
        (["", TAGGED], "tests/b.rs"),
        ([UNTAGGED, ""], "tests/a.rs"),
        ([UNTAGGED, TAGGED], "tests/a.rs"),
    ] {
        for is_reversed in [false, true] {
            let fixture = Fixture::new();
            let tests = fixture.repo.path().join("tests");
            fs::write(tests.join("a.rs"), TAGGED).unwrap();
            fs::write(tests.join("u.rs"), TAGGED.replace("works", "other")).unwrap();
            let other = entry("other", "pass", "tests/u.rs");
            record_entries(
                &fixture,
                1,
                &[entry("works", "pass", "tests/a.rs"), other.clone()],
            );
            for (file, text) in ["a.rs", "b.rs"].iter().zip(sources) {
                fs::write(tests.join(file), text).unwrap();
            }
            let mut second = vec![entry("works", "fail", failing), other];
            if sources[1] == TAGGED && failing == "tests/a.rs" {
                second.push(entry("works", "pass", "tests/b.rs"));
            }
            if is_reversed {
                second.reverse();
            }
            record_entries(&fixture, 2, &second);
            let (audit, strict, criterion, _) = read(&fixture);
            let label = format!("{sources:?}, {is_reversed}: {criterion}");
            assert_eq!(audit["findings"][0]["kind"], "stale-evidence", "{label}");
            assert_eq!(
                (&audit["healthy"], strict),
                (&json!([]), Some(1)),
                "{label}"
            );
        }
    }
}

/// The matrix counts the outcomes of the bound test only.
#[trace("FR-115-AC-33")]
#[test]
fn the_matrix_counts_no_outcome_of_a_namesake() {
    let case = CASES.iter().find(|case| case.name == "namesake failed");
    let case = case.unwrap();
    let (_, _, criterion, text) = read(&play(case, case.second));
    let bound = &criterion["evidence_detail"]["bindings"][0];
    let expected = json!({"pass": 1, "fail": 0, "skip": 0, "error": 0});
    assert_eq!(bound["run"]["outcomes"], expected, "{text}");
}

/// A recording of the namesake alone, or one that leaves the bound test undecided,
/// does not remove the bound test, so a later full run decides again.
#[trace("FR-030-AC-57")]
#[test]
fn a_recording_without_a_result_of_the_bound_test_removes_nothing() {
    for (between, files) in [
        (&[("pass", B, false)][..], json!(["tests/a.rs"])),
        (NO_FILE, json!(["?", "tests/a.rs"])),
    ] {
        let fixture = play(&case("", &[], "", ""), between);
        let path = fixture.repo.path().join("spec/evidence/bindings.json");
        let stored: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(stored["bindings"][0]["symbols"], json!(["works"]));
        assert_eq!(stored["bindings"][0]["files"], json!({"works": files}));
        record(&fixture, 3, BOTH);
        let (audit, strict, ..) = read(&fixture);
        assert_eq!((&audit["healthy"], strict), (&json!([ID]), Some(0)));
    }
}

/// Run `quoin evidence record` on one passing `works` that states no criterion.
fn record_pass(fixture: &Fixture, path: Option<&str>) -> Output {
    let results = fixture.repo.path().join("results.json");
    let mut entry = json!({"symbol": "works", "outcome": "pass"});
    if let Some(path) = path {
        entry["path"] = json!(path);
    }
    fs::write(&results, json!({ "entries": [entry] }).to_string()).unwrap();
    let mut record = "evidence record --module . --suite SUITE-1 --adapter entries"
        .split(' ')
        .collect::<Vec<_>>();
    record.extend(["--tool", "t 1.0.0"]);
    record.extend(["--results", results.to_str().unwrap()]);
    fixture.quoin(&record)
}

/// The text that `quoin evidence record` gives for one passing `works`, which binds
/// nothing.
fn recorded(fixture: &Fixture, path: Option<&str>) -> String {
    let output = record_pass(fixture, path);
    assert_eq!(output.status.code(), Some(1));
    let bindings = fixture.repo.path().join("spec/evidence/bindings.json");
    let stored: Value = serde_json::from_slice(&fs::read(bindings).unwrap()).unwrap();
    assert_eq!(stored["bindings"], json!([]));
    String::from_utf8(output.stderr).unwrap()
}

/// A result that does not say which test ran binds nothing, and the recording names
/// the files that hold, or may hold, the name.
#[trace("FR-030-AC-18", "FR-030-AC-62")]
#[test]
fn a_recording_names_the_candidates_of_an_ambiguous_result() {
    for (twin, expected) in [
        (
            UNTAGGED,
            "ambiguous run symbols: works (tests/a.rs, tests/b.rs)",
        ),
        (
            BROKEN,
            "ambiguous run symbols: works (tests/a.rs, tests/b.rs (unread))",
        ),
    ] {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), TAGGED).unwrap();
        fs::write(tests.join("b.rs"), twin).unwrap();
        let said = recorded(&fixture, None);
        assert!(said.contains(expected), "{said}");
    }
}

/// A test with only the id of a test case is not joined by its name, and the
/// recording says what it needs.
#[trace("FR-030-AC-60")]
#[test]
fn a_test_with_only_a_test_case_id_needs_the_tag_of_the_criterion() {
    let fixture = Fixture::new();
    let repo = fixture.repo.path();
    let spec = fs::read_to_string(repo.join("spec/FR-001.md")).unwrap();
    let row = spec.replace("| It works. |  |", "| It works. | (TC-001) |");
    assert_ne!(row, spec);
    fs::write(repo.join("spec/FR-001.md"), row).unwrap();
    fs::write(repo.join("tests/a.rs"), TAGGED.replace(ID, "TC-001")).unwrap();
    let expected =
        "works carries only a test case id of FR-001-AC-1: give the test the criterion's tag";
    // A path that fits no file of the test leaves the file unknown.
    for path in [None, A, Some("**/a.rs"), Some("/ci/other/a.rs")] {
        let said = recorded(&fixture, path);
        assert!(said.contains(expected), "{path:?}: {said}");
    }
    let (audit, strict, ..) = read(&fixture);
    assert_eq!((&audit["healthy"], strict), (&json!([]), Some(1)));
}

/// An absolute path means the file below the repository root, or the one file whose
/// full repository path it ends with.
#[trace("FR-030-AC-59")]
#[test]
fn an_absolute_path_names_the_file_that_it_ends_with() {
    // The folder of each path, whether a third test lies in `app/tests/a.rs`, and
    // whether the paths tell the tests apart.
    for (root, is_nested, is_known) in [
        ("inside", false, true),
        ("inside", true, true),
        ("/ci/checkout", false, true),
        ("/ci/app", true, false),
    ] {
        for (outcomes, is_healthy) in [(["pass", "skip"], true), (["skip", "pass"], false)] {
            let fixture = Fixture::new();
            let repo = fixture.repo.path();
            fs::write(repo.join("tests/a.rs"), TAGGED).unwrap();
            fs::write(repo.join("tests/b.rs"), UNTAGGED).unwrap();
            if is_nested {
                fs::create_dir_all(repo.join("app/tests")).unwrap();
                fs::write(repo.join("app/tests/a.rs"), UNTAGGED).unwrap();
            }
            let folder = if root == "inside" {
                repo.to_str().unwrap()
            } else {
                root
            };
            let paths = ["tests/a.rs", "tests/b.rs"].map(|path| format!("{folder}/{path}"));
            let said = [
                (outcomes[0], Some(paths[0].as_str()), false),
                (outcomes[1], Some(paths[1].as_str()), false),
            ];
            for said in [said, [said[1], said[0]]] {
                record(&fixture, 1, &said);
                let (audit, strict, criterion, _) = read(&fixture);
                let label = format!("{root}, nested {is_nested}, {said:?}: {criterion}");
                let is_healthy = is_known && is_healthy;
                let expected = if is_healthy { json!([ID]) } else { json!([]) };
                assert_eq!(audit["healthy"], expected, "{label}");
                assert_eq!(strict == Some(0), is_healthy, "{label}");
                fs::remove_dir_all(repo.join("spec/evidence")).unwrap();
                crate::suite_registry::declare_suites(repo, &["SUITE-1"]);
            }
        }
    }
}

/// What the first run knew and what the second one meets: the text of `tests/a.rs`,
/// `tests/b.rs` and `tests/c.rs` and the results of each run.
struct Later<'a> {
    name: &'a str,
    before: [&'a str; 3],
    first: &'a [Said<'a>],
    after: [&'a str; 3],
    second: &'a [Said<'a>],
    status: &'a str,
    detail: &'a str,
}

fn check_later(cases: &[Later<'_>]) {
    let mut wrong = Vec::new();
    for case in cases {
        let mut reversed = case.second.to_vec();
        reversed.reverse();
        for second in [case.second, &reversed] {
            let fixture = Fixture::new();
            let tests = fixture.repo.path().join("tests");
            let write = |texts: [&str; 3]| {
                for (file, text) in ["a.rs", "b.rs", "c.rs"].iter().zip(texts) {
                    fs::write(tests.join(file), text).unwrap();
                }
            };
            write(case.before);
            record(&fixture, 1, case.first);
            write(case.after);
            record(&fixture, 2, second);
            let (audit, strict, criterion, text) = read(&fixture);
            let is_healthy = case.status == "bound";
            let is_listed = audit["healthy"] == json!([ID]);
            if criterion["evidence_status"] != case.status
                || !text.contains(case.detail)
                || (is_listed, strict == Some(0)) != (is_healthy, is_healthy)
            {
                let line = text.lines().last().unwrap_or_default();
                wrong.push(format!("{}, {second:?}: {line}", case.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What was not read is never taken for absent, whichever file a result names.
#[trace("FR-030-AC-58")]
#[test]
fn an_unread_file_of_the_test_leaves_it_undecided() {
    const UNREAD_A: &str =
        "may hold it or the criterion's tag (tests/a.rs); make each file readable";
    const UNREAD_B: &str =
        "may hold it or the criterion's tag (tests/b.rs); make each file readable";
    check_later(&[
        Later {
            name: "the result names the unread file, and another stored file holds the test",
            before: [TAGGED, TAGGED, ""],
            first: BOTH,
            after: [TAGGED, BROKEN, ""],
            second: &[("pass", B, false)],
            status: "undischarged",
            detail: UNREAD_B,
        },
        Later {
            name: "the result names a file without the test, and the stored file is unread",
            before: [TAGGED, "", ""],
            first: ONE,
            after: [BROKEN, "", TAGGED],
            second: &[("pass", B, false)],
            status: "undischarged",
            detail: UNREAD_A,
        },
        Later {
            name: "the same with an untagged test of the name",
            before: [TAGGED, "", ""],
            first: ONE,
            after: [BROKEN, "", UNTAGGED],
            second: &[("pass", B, false)],
            status: "undischarged",
            detail: UNREAD_A,
        },
    ]);
}

/// A tag that did not move with the test: the bound test is gone, and the namesake
/// neither supports it nor is blamed on it. The next recording removes it.
#[trace("FR-030-AC-64")]
#[test]
fn a_bound_test_that_is_gone_does_not_live_on_in_a_namesake() {
    const GONE: &str = "SUITE-1:works is withdrawn: the test is no longer in the source";
    for outcome in ["pass", "fail", "skip"] {
        let namesake = [(outcome, B, false)];
        let fixture = play(&case("", &[], "", ""), &namesake);
        fs::remove_file(fixture.repo.path().join("tests/a.rs")).unwrap();
        for (is_recorded, detail) in [(false, GONE), (true, "no evidence is bound")] {
            if is_recorded {
                record(&fixture, 3, &namesake);
            }
            let (audit, strict, _, text) = read(&fixture);
            assert!(text.contains(detail), "{outcome}: {text}");
            assert_eq!(text.contains(GONE), !is_recorded, "{outcome}: {text}");
            assert_eq!(audit["findings"][0]["kind"], "undischarged", "{audit}");
            assert_eq!((&audit["healthy"], strict), (&json!([]), Some(1)));
        }
    }
    check_later(&[Later {
        name: "the test and its tag moved",
        before: [TAGGED, UNTAGGED, ""],
        first: BOTH,
        after: ["", UNTAGGED, TAGGED],
        second: &[("pass", Some("tests/c.rs"), false), ("fail", B, false)],
        status: "bound",
        detail: BOUND,
    }]);
}

/// Every way to write a path means the same file, and none turns the result of the
/// namesake into one of the bound test.
#[trace("FR-030-AC-65")]
#[test]
fn a_spelling_of_a_path_does_not_change_whose_result_it_is() {
    let sources = [TAGGED, UNTAGGED, ""];
    for [bound, namesake] in [
        ["./tests/a.rs", "./tests/b.rs"],
        ["tests\\a.rs", "tests\\b.rs"],
        ["tests/x/../a.rs", "tests/x/../b.rs"],
        ["tests//a.rs", "tests/./b.rs"],
    ] {
        let (bound, namesake) = (Some(bound), Some(namesake));
        let later = |name, second, status, detail| Later {
            name,
            before: sources,
            first: BOTH,
            after: sources,
            second,
            status,
            detail,
        };
        check_later(&[
            later(
                "bound test passed",
                &[("pass", bound, false), ("skip", namesake, false)],
                "bound",
                BOUND,
            ),
            later(
                "bound test skipped",
                &[("skip", bound, false), ("pass", namesake, false)],
                "suspect",
                VACUOUS,
            ),
            later(
                "only the namesake ran",
                &[("pass", namesake, false)],
                "suspect",
                VACUOUS,
            ),
        ]);
    }
    check_later(&[Later {
        name: "a path above the repository",
        before: sources,
        first: BOTH,
        after: sources,
        second: &[("pass", Some("../tests/b.rs"), false)],
        status: "undischarged",
        detail: NOT_SAID,
    }]);
}

/// The run of another suite that names no file carries the criterion for none of
/// several tagged tests of the name.
#[trace("FR-030-AC-57")]
#[test]
fn a_run_of_another_suite_without_files_carries_no_test_of_several() {
    for (path, is_healthy) in [(None, false), (A, true)] {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), TAGGED).unwrap();
        fs::write(tests.join("b.rs"), TAGGED).unwrap();
        record(&fixture, 1, BOTH);
        record(&fixture, 2, &[("skip", A, false), ("skip", B, false)]);
        let mut entry = json!({"symbol": "works", "outcome": "pass"});
        if let Some(path) = path {
            entry["path"] = json!(path);
        }
        let results = json!({ "entries": [entry] }).to_string();
        fixture.record("SUITE-2", 3, ["entries", "t 1.0.0"], &results, &[]);
        fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-2"]);
        let (audit, strict, criterion, _) = read(&fixture);
        let expected = if is_healthy { json!([ID]) } else { json!([]) };
        assert_eq!(audit["healthy"], expected, "{path:?}: {criterion}");
        assert_eq!(strict == Some(0), is_healthy, "{path:?}: {criterion}");
    }
}

/// Only a passed result of the bound test reaches a combination: a skip, a failure, a
/// test without the tag and a namesake in another file leave it open.
#[trace("FR-035-AC-6", "FR-035-AC-10", "FR-035-AC-13")]
#[test]
fn only_a_pass_of_the_bound_test_reaches_a_combination() {
    const GAPS: [&str; 3] = [
        "features=a & target=y",
        "features=b & target=x",
        "features=b & target=y",
    ];
    let entry = |symbol: &str, outcome: &str, path: &str, features: &str, target: &str| {
        json!({
            "symbol": symbol, "outcome": outcome, "path": path,
            "config": {"features": features, "target": target}
        })
    };
    // The test, its outcome and its file for the three combinations after the first.
    for (symbol, outcome, path, kind) in [
        ("works", "pass", "tests/a.rs", None),
        ("works", "skip", "tests/a.rs", Some("combinatorial-gap")),
        ("works", "fail", "tests/a.rs", Some("stale-evidence")),
        ("other", "pass", "tests/a.rs", Some("combinatorial-gap")),
        ("works", "pass", "tests/b.rs", Some("combinatorial-gap")),
    ] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let spec = fs::read_to_string(repo.join("spec/FR-001.md")).unwrap();
        let space = "2-way over features(a\\|b) target(x\\|y)";
        fs::write(
            repo.join("spec/FR-001.md"),
            spec.replace("It works.", space),
        )
        .unwrap();
        let other = UNTAGGED.replace("works", "other");
        fs::write(repo.join("tests/a.rs"), format!("{TAGGED}{other}")).unwrap();
        fs::write(repo.join("tests/b.rs"), UNTAGGED).unwrap();
        let mut entries = vec![entry("works", "pass", "tests/a.rs", "a", "x")];
        for (features, target) in [("a", "y"), ("b", "x"), ("b", "y")] {
            entries.push(entry(symbol, outcome, path, features, target));
        }
        let reversed = entries.iter().rev().cloned().collect::<Vec<_>>();
        for (second, entries) in [(1, entries), (2, reversed)] {
            record_entries(&fixture, second, &entries);
            let (audit, strict, ..) = read(&fixture);
            let label = format!("{symbol} {outcome} {path}: {audit}");
            assert_eq!(strict == Some(0), kind.is_none(), "{label}");
            assert_eq!(audit["healthy"] == json!([ID]), kind.is_none(), "{label}");
            let found = audit["findings"][0]["kind"].as_str();
            assert_eq!(found, kind, "{label}");
            if kind == Some("combinatorial-gap") {
                let summary = audit["findings"][0]["summary"].as_str().unwrap();
                assert!(GAPS.iter().all(|gap| summary.contains(gap)), "{label}");
                assert!(!summary.contains("features=a & target=x"), "{label}");
            }
        }
    }
}

const PYTEST: &str = "      - name: python-trace\n        language: python\n        pattern: '@pytest\\.mark\\.trace\\(([^)]*)\\)'\n        template: \"@pytest.mark.trace({ids})\"\n";

/// A pytest report as it is written by default: no `file`, and the module of the test
/// in `classname`. Each case is a module and the outcome of its `test_limit`.
fn junit(cases: &[(&str, &str)]) -> String {
    let cases: Vec<String> = cases
        .iter()
        .map(|(module, outcome)| {
            let body = match *outcome {
                "skip" => "<skipped type=\"pytest.skip\" message=\"no device\">no device</skipped>",
                "fail" => "<failure message=\"assert False\">test_limit</failure>",
                _ => "",
            };
            format!("<testcase classname=\"{module}\" name=\"test_limit\">{body}</testcase>")
        })
        .collect();
    let cases = cases.concat();
    format!("<testsuites><testsuite name=\"pytest\">{cases}</testsuite></testsuites>")
}

/// The module in a pytest report tells two tests of one name apart, so an ordinary
/// project keeps its evidence and a namesake gives none.
#[trace("FR-030-AC-18", "FR-030-AC-57", "FR-033-AC-22")]
#[test]
fn the_module_of_a_pytest_case_tells_namesakes_apart() {
    const TEST: &str = "def test_limit():\n    assert True\n";
    let tagged = format!("import pytest\n\n@pytest.mark.trace(\"{ID}\")\n{TEST}");
    // pytest ran in the repository, in a folder of it, and in the folder above it.
    for (folder, root) in [
        ("tests", "tests"),
        ("py/tests", "tests"),
        ("tests", "repo.tests"),
    ] {
        let (plain, bound) = (format!("{root}.test_a"), format!("{root}.test_b"));
        // The outcomes of the tagged test and of its namesake. `None` has no result.
        for (own, other, is_healthy) in [
            (Some("pass"), Some("pass"), true),
            (Some("pass"), Some("skip"), true),
            (Some("pass"), Some("fail"), true),
            (Some("pass"), None, true),
            (Some("skip"), Some("pass"), false),
            (Some("fail"), Some("pass"), false),
            (None, Some("pass"), false),
        ] {
            let own = own.map(|outcome| (bound.as_str(), outcome));
            let other = other.map(|outcome| (plain.as_str(), outcome));
            let cases: Vec<(&str, &str)> = own.into_iter().chain(other).collect();
            let reversed = cases.iter().rev().copied().collect();
            for cases in [cases, reversed] {
                let fixture = Fixture::new();
                let manifest = fixture.repo.path().join("manifest.yaml");
                let module = fs::read_to_string(&manifest).unwrap();
                fs::write(manifest, module + PYTEST).unwrap();
                let tests = fixture.repo.path().join(folder);
                fs::create_dir_all(&tests).unwrap();
                fs::write(tests.join("test_a.py"), TEST).unwrap();
                fs::write(tests.join("test_b.py"), &tagged).unwrap();
                fixture.record("PY", 1, ["junit", "pytest 8.3.4"], &junit(&cases), &[]);
                fixture.quoin(&["evidence", "inspect-mocks", "--suite", "PY"]);
                let (audit, strict, criterion, _) = read(&fixture);
                let label = format!("{folder}, {cases:?}: {criterion}");
                let expected = if is_healthy { json!([ID]) } else { json!([]) };
                assert_eq!(audit["healthy"], expected, "{label}");
                assert_eq!(strict == Some(0), is_healthy, "{label}");
            }
        }
    }
}

/// A pass that does not say which of several tests ran reaches no combination, also
/// beside a clear pass, and the matrix does not count it.
#[trace("FR-030-AC-57", "FR-035-AC-13", "FR-115-AC-33")]
#[test]
fn an_open_pass_beside_a_clear_one_reaches_no_combination() {
    // The texts of `tests/a.rs` and `tests/b.rs`, the file of each result, and the id
    // that the first result states.
    for (sources, path, id, is_healthy) in [
        ([TWICE, ""], A, ID, false),
        ([TAGGED, UNTAGGED], None, "TC-001", false),
        ([TAGGED, UNTAGGED], None, ID, false),
        ([TAGGED, UNTAGGED], A, ID, true),
        ([TAGGED, ""], None, ID, true),
        ([TWICE_TAGGED, ""], A, "TC-001", true),
    ] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let spec = fs::read_to_string(repo.join("spec/FR-001.md")).unwrap();
        let row = "2-way over features(a\\|b) target(x\\|y) | (TC-001) |";
        let spec = spec.replace("It works. |  |", row);
        assert!(spec.contains("TC-001"), "{spec}");
        fs::write(repo.join("spec/FR-001.md"), spec).unwrap();
        for (file, text) in ["tests/a.rs", "tests/b.rs"].iter().zip(sources) {
            fs::write(repo.join(file), text).unwrap();
        }
        let mut entries = Vec::new();
        for (features, target) in [("a", "x"), ("a", "y"), ("b", "x"), ("b", "y")] {
            let config = json!({"features": features, "target": target});
            let mut entry = json!({"symbol": "works", "outcome": "pass", "config": config});
            if let Some(path) = path {
                entry["path"] = json!(path);
            }
            if entries.is_empty() {
                entry["traceIds"] = json!([id]);
            }
            entries.push(entry);
        }
        let reversed = entries.iter().rev().cloned().collect::<Vec<_>>();
        for (second, entries) in [(1, entries), (2, reversed)] {
            record_entries(&fixture, second, &entries);
            let (audit, strict, criterion, _) = read(&fixture);
            let label = format!("{sources:?}, {path:?}, {id}: {criterion}");
            assert_eq!(strict == Some(0), is_healthy, "{label}");
            assert_eq!(audit["healthy"] == json!([ID]), is_healthy, "{label}");
            let bound = &criterion["evidence_detail"]["bindings"][0];
            let passed = if is_healthy { 4 } else { 1 };
            assert_eq!(bound["run"]["outcomes"]["pass"], passed, "{label}");
            if !is_healthy {
                assert_eq!(audit["findings"][0]["kind"], "combinatorial-gap", "{label}");
            }
        }
    }
}

/// A test that never had the tag is gone with its file, too: no result of a namesake,
/// with or without a path, keeps it alive.
#[trace("FR-030-AC-57", "FR-030-AC-64")]
#[test]
fn a_test_bound_by_a_trace_id_does_not_live_on_in_a_namesake() {
    const GONE: &str = "SUITE-1:works is withdrawn: the test is no longer in the source";
    let first: &[Said<'_>] = &[("pass", A, true), ("pass", B, false)];
    // The results after the file is gone. The first run stays the newest one for `None`.
    for second in [
        Some(&[("pass", B, false)][..]),
        Some(NO_FILE),
        Some(&[("pass", B, false), ("pass", None, false)]),
        Some(&[("fail", B, false)]),
        // Its old result once more, recorded as a new run.
        Some(first),
        None,
    ] {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), UNTAGGED).unwrap();
        fs::write(tests.join("b.rs"), UNTAGGED).unwrap();
        record(&fixture, 1, first);
        assert_eq!(read(&fixture).0["healthy"], json!([ID]));
        if let Some(second) = second {
            record(&fixture, 2, second);
        }
        fs::remove_file(tests.join("a.rs")).unwrap();
        let (audit, strict, _, text) = read(&fixture);
        assert_eq!((&audit["healthy"], strict), (&json!([]), Some(1)), "{text}");
        assert!(text.contains(GONE), "{second:?}: {text}");
        if let Some(second) = second {
            record(&fixture, 3, second);
            let (audit, strict, criterion, text) = read(&fixture);
            assert_eq!((&audit["healthy"], strict), (&json!([]), Some(1)), "{text}");
            assert_ne!(criterion["evidence_status"], "bound", "{text}");
        }
    }
    check_later(&[Later {
        name: "the test moved, and its result states the criterion",
        before: [UNTAGGED, "", ""],
        first: &[("pass", A, true)],
        after: ["", "", UNTAGGED],
        second: &[("pass", Some("tests/c.rs"), true)],
        status: "bound",
        detail: BOUND,
    }]);
    // The file moved after the last recording.
    let fixture = Fixture::new();
    let tests = fixture.repo.path().join("tests");
    fs::write(tests.join("a.rs"), UNTAGGED).unwrap();
    record(&fixture, 1, &[("pass", A, true)]);
    fs::rename(tests.join("a.rs"), tests.join("c.rs")).unwrap();
    let (audit, strict, _, text) = read(&fixture);
    assert_eq!(
        (&audit["healthy"], strict),
        (&json!([ID]), Some(0)),
        "{text}"
    );
}

/// A file of the repository that a result names is that file, also when Quire lists no
/// test of the name in it.
#[trace("FR-030-AC-59", "FR-030-AC-66")]
#[test]
fn a_named_file_of_the_repository_is_not_the_file_of_the_bound_test() {
    const UNLISTED: &str = "#[rstest]\nfn works() {}\n";
    let sources = [TAGGED, "", UNLISTED];
    let later = |name, path, status, detail| Later {
        name,
        before: sources,
        first: ONE,
        after: sources,
        second: path,
        status,
        detail,
    };
    check_later(&[
        later(
            "a test that Quire does not list",
            &[("pass", Some("tests/c.rs"), false)],
            "suspect",
            VACUOUS,
        ),
        later(
            "the same in another checkout",
            &[("pass", Some("/ci/x/tests/c.rs"), false)],
            "suspect",
            VACUOUS,
        ),
        later(
            "its failure",
            &[("pass", A, false), ("fail", Some("tests/c.rs"), false)],
            "bound",
            BOUND,
        ),
        Later {
            name: "a path that names no file of the repository",
            before: [TAGGED, "", ""],
            first: ONE,
            after: [TAGGED, "", ""],
            second: &[("pass", Some("generated/works.rs"), false)],
            status: "undischarged",
            detail: NOT_SAID_IN_A,
        },
    ]);
    // `svc/tests/a.rs` holds the unlisted test, and the path ends with both files.
    let fixture = Fixture::new();
    let repo = fixture.repo.path();
    fs::write(repo.join("tests/a.rs"), TAGGED).unwrap();
    fs::create_dir_all(repo.join("svc/tests")).unwrap();
    fs::write(repo.join("svc/tests/a.rs"), UNLISTED).unwrap();
    record(
        &fixture,
        1,
        &[("pass", Some("/ci/x/svc/tests/a.rs"), false)],
    );
    let (audit, strict, criterion, _) = read(&fixture);
    assert_eq!(
        (&audit["healthy"], strict),
        (&json!([]), Some(1)),
        "{criterion}"
    );
}

/// The same results at the same timestamp are the stored run, wherever the test is now.
/// Results that name another file are not.
#[trace("FR-030-AC-3", "FR-030-AC-67")]
#[test]
fn recording_a_run_again_after_the_test_moved_changes_nothing() {
    let entries = |path: &str| {
        json!({"entries": [{"symbol": "works", "outcome": "pass", "path": path}]}).to_string()
    };
    let python =
        format!("import pytest\n\n@pytest.mark.trace(\"{ID}\")\ndef test_limit():\n    pass\n");
    let report = junit(&[("tests.test_a", "pass")]);
    let (rust, ci) = (["entries", "t 1.0.0"], entries("/ci/x/tests/a.rs"));
    for (adapter, results, from, text) in [
        (rust, &ci, "a.rs", TAGGED),
        (rust, &entries("tests/a.rs"), "a.rs", TAGGED),
        (
            ["junit", "pytest 8.3.4"],
            &report,
            "test_a.py",
            python.as_str(),
        ),
    ] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let manifest = repo.join("manifest.yaml");
        let module = fs::read_to_string(&manifest).unwrap();
        fs::write(manifest, module + PYTEST).unwrap();
        fs::write(repo.join("tests").join(from), text).unwrap();
        fixture.record("SUITE-1", 1, adapter, results, &[]);
        let run = repo.join("spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json");
        let bindings = repo.join("spec/evidence/bindings.json");
        let stored = (fs::read(&run).unwrap(), fs::read(&bindings).unwrap());
        fs::create_dir_all(repo.join("it")).unwrap();
        fs::rename(repo.join("tests").join(from), repo.join("it").join(from)).unwrap();
        let path = repo.join("results.json");
        let again = |results: &str| {
            fs::write(&path, results).unwrap();
            let mut record = "evidence record --module . --suite SUITE-1 --adapter"
                .split(' ')
                .collect::<Vec<_>>();
            record.extend([adapter[0], "--tool", adapter[1]]);
            record.extend(["--timestamp", "2026-12-22T00:00:01Z"]);
            record.extend(["--results", path.to_str().unwrap()]);
            fixture.quoin(&record)
        };
        let output = again(results);
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(!said.contains("immutable record"), "{from}: {said}");
        let after = (fs::read(&run).unwrap(), fs::read(&bindings).unwrap());
        assert_eq!(after, stored, "{from}");
        if adapter == rust {
            let output = again(&entries("tests/other.rs"));
            let said = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(said.contains("immutable record"), "{said}");
            assert_eq!(fs::read(&run).unwrap(), stored.0);
        }
    }
}

/// The audit, too, lists a pass that no recording bound because it does not say which
/// test of the name ran.
#[trace("FR-030-AC-57", "FR-032-AC-33", "FR-032-AC-55")]
#[test]
fn the_audit_lists_an_open_pass_that_was_never_bound() {
    let fixture = Fixture::new();
    let tests = fixture.repo.path().join("tests");
    fs::write(tests.join("a.rs"), TAGGED).unwrap();
    fs::write(tests.join("b.rs"), UNTAGGED).unwrap();
    record(&fixture, 1, NO_FILE);
    let (audit, strict, ..) = read(&fixture);
    assert_eq!((&audit["healthy"], strict), (&json!([]), Some(1)));
    assert_eq!(audit["findings"], json!([]), "{audit}");
    let check = &audit["unevaluated"][0];
    assert_eq!(check["check"], "test-origin", "{audit}");
    assert!(
        check["reason"].as_str().unwrap().contains(NOT_SAID),
        "{check}"
    );
    let listed = &audit["unbackedTests"][0];
    assert_eq!(listed["reason"], "several-tests", "{audit}");
    assert_eq!(listed["candidates"], "tests/a.rs, tests/b.rs", "{audit}");
}

/// Two folders hold a module of the same path, and the report does not say in which of
/// them pytest ran. The other modules of the report can tell.
#[trace("FR-030-AC-18", "FR-030-AC-57", "FR-033-AC-22")]
#[test]
fn a_module_that_two_folders_hold_needs_the_root_of_the_report() {
    const TEST: &str = "def test_limit():\n    assert True\n";
    let suite = |modules: &[&str]| {
        let cases: Vec<_> = modules.iter().map(|module| (*module, "pass")).collect();
        junit(&cases)
    };
    // The same report as `xunit1`, whose `file` counts from the same root.
    let with_files = |report: &str| {
        let modules = ["tests.test_api", "tests.test_svc", "tests.test_root"];
        modules.iter().fold(report.to_owned(), |report, module| {
            let path = module.replace('.', "/");
            let report = report.replace(
                &format!("classname=\"{module}\""),
                &format!("classname=\"{module}\" file=\"{path}.py\""),
            );
            report.replace(
                &format!("classname=\"svc.{module}\""),
                &format!("classname=\"svc.{module}\" file=\"svc/{path}.py\""),
            )
        })
    };
    let contradicting = suite(&["tests.test_api", "tests.test_svc", "tests.test_root"]);
    let one = suite(&["tests.test_api"]);
    let in_svc = suite(&["tests.test_api", "tests.test_svc"]);
    let at_root = suite(&["tests.test_api", "svc.tests.test_api"]);
    let below = suite(&["svc.tests.test_api"]);
    // A run in `svc/` merged with one at the root that did not reach `test_api`.
    let merged =
        one.replace("</testsuites>", "") + &suite(&["tests.test_root"]).replace("<testsuites>", "");
    // The report, whether the tagged test at the root and the one in `svc/` count, and
    // whether the recording says that the result is ambiguous.
    for (name, report, counts, is_ambiguous) in [
        ("one module", &one, [false, false], true),
        ("a module of svc", &in_svc, [false, true], false),
        ("both folders", &at_root, [true, true], false),
        ("svc from the root", &below, [false, true], false),
        ("two runs in one file", &merged, [false, false], true),
        ("no common root", &contradicting, [false, false], true),
    ] {
        let reports = [report.clone(), with_files(report)];
        assert_ne!(reports[0], reports[1]);
        let tags = ["", "svc/"].iter().zip(counts);
        for ((tagged, counts), report) in
            tags.flat_map(|tag| reports.iter().map(move |report| (tag, report)))
        {
            let fixture = Fixture::new();
            let repo = fixture.repo.path();
            let manifest = repo.join("manifest.yaml");
            let module = fs::read_to_string(&manifest).unwrap();
            fs::write(manifest, module + PYTEST).unwrap();
            fs::create_dir_all(repo.join("svc/tests")).unwrap();
            for file in [
                "tests/test_api.py",
                "tests/test_root.py",
                "svc/tests/test_api.py",
                "svc/tests/test_svc.py",
            ] {
                fs::write(repo.join(file), TEST).unwrap();
            }
            let bound = format!("import pytest\n\n@pytest.mark.trace(\"{ID}\")\n{TEST}");
            fs::write(repo.join(format!("{tagged}tests/test_api.py")), bound).unwrap();
            fixture.record("PY", 1, ["junit", "pytest 8.3.4"], report, &[]);
            fixture.quoin(&["evidence", "inspect-mocks", "--suite", "PY"]);
            let (audit, strict, criterion, _) = read(&fixture);
            let label = format!("{name}, tag in '{tagged}', {report}: {criterion}");
            assert_eq!(audit["healthy"] == json!([ID]), counts, "{label}");
            assert_eq!(strict == Some(0), counts, "{label}");
            if is_ambiguous {
                let check = &audit["unevaluated"][0];
                assert_eq!(check["check"], "test-origin", "{label}: {audit}");
            }
        }
    }
}

/// A failure of a module whose folder the report does not tell is not lost when a later
/// run passes the namesake in one folder, also after a pass at the same unclear path,
/// with or without `gc`.
#[trace("FR-030-AC-68", "FR-032-AC-25")]
#[test]
fn a_failure_of_a_module_in_an_unknown_folder_stays_listed() {
    const TEST: &str = "def test_limit():\n    assert True\n";
    const FAIL: (&str, &str) = ("tests.test_api", "fail");
    // The report of the run in `svc/` has the same text as that of the root.
    const SAME: (&str, &str) = ("tests.test_api", "pass");
    const SVC: (&str, &str) = ("svc.tests.test_api", "pass");
    for (runs, gc) in [&[FAIL, SVC][..], &[FAIL, SAME, SVC][..]]
        .into_iter()
        .flat_map(|runs| [false, true].map(|gc| (runs, gc)))
    {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let manifest = repo.join("manifest.yaml");
        let module = fs::read_to_string(&manifest).unwrap();
        fs::write(manifest, module + PYTEST).unwrap();
        fs::create_dir_all(repo.join("svc/tests")).unwrap();
        let tagged = format!("import pytest\n\n@pytest.mark.trace(\"{ID}\")\n{TEST}");
        for file in ["tests/test_api.py", "svc/tests/test_api.py"] {
            fs::write(repo.join(file), &tagged).unwrap();
        }
        for (second, case) in (1..).zip(runs) {
            let report = junit(&[*case]);
            fixture.record("PY", second, ["junit", "pytest 8.3.4"], &report, &[]);
            fixture.quoin(&["evidence", "inspect-mocks", "--suite", "PY"]);
            if gc {
                let output = fixture.quoin(&["evidence", "gc"]);
                assert!(output.status.success(), "{output:?}");
            }
        }
        let (audit, strict, criterion, _) = read(&fixture);
        let label = format!("{runs:?}, gc {gc}: {criterion}: {audit}");
        assert_eq!(audit["healthy"], json!([]), "{label}");
        assert_eq!(strict, Some(1), "{label}");
        assert_eq!(audit["recordedFailures"][0]["obligation"], ID, "{label}");
    }
}

/// A module that is there is that file, also when Quire lists no such test in it: here
/// `svc/tests/test_api.py` takes the test over from another module.
#[trace("FR-030-AC-66", "FR-033-AC-22")]
#[test]
fn a_module_in_which_quire_lists_no_test_is_not_the_module_of_a_namesake() {
    const TEST: &str = "def test_limit():\n    assert True\n";
    let from_root = |own, other| junit(&[("tests.test_api", own), ("svc.tests.test_api", other)]);
    let in_svc = junit(&[("tests.test_api", "pass"), ("tests.test_svc", "pass")]);
    for (name, report, passed) in [
        ("from the root, skipped", from_root("skip", "pass"), false),
        ("from the root, passed", from_root("pass", "skip"), true),
        ("in svc", in_svc, false),
        // Both folders hold the file, and only one of them a test that Quire lists.
        ("one module", junit(&[("tests.test_api", "pass")]), false),
    ] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let manifest = repo.join("manifest.yaml");
        let module = fs::read_to_string(&manifest).unwrap();
        fs::write(manifest, module + PYTEST).unwrap();
        fs::create_dir_all(repo.join("svc/tests")).unwrap();
        let tagged = format!("import pytest\n\n@pytest.mark.trace(\"{ID}\")\n{TEST}");
        fs::write(repo.join("tests/test_api.py"), tagged).unwrap();
        fs::write(
            repo.join("svc/tests/test_api.py"),
            "from shared import test_limit\n",
        )
        .unwrap();
        let other = "def test_other():\n    assert True\n";
        fs::write(repo.join("svc/tests/test_svc.py"), other).unwrap();
        fixture.record("PY", 1, ["junit", "pytest 8.3.4"], &report, &[]);
        fixture.quoin(&["evidence", "inspect-mocks", "--suite", "PY"]);
        let (audit, strict, criterion, _) = read(&fixture);
        let label = format!("{name}: {criterion}");
        // No inspection finds the test that Quire does not list, so the check for mocks
        // stays open also beside the pass of the tagged test.
        assert_eq!(audit["healthy"], json!([]), "{label}");
        assert_eq!(strict, Some(1), "{label}");
        let open: Vec<&Value> = audit["unevaluated"].as_array().unwrap().iter().collect();
        let has_only_mocks = audit["findings"] == json!([])
            && !open.is_empty()
            && open.iter().all(|it| it["check"] == "mocked-confirmation");
        assert_eq!(has_only_mocks, passed, "{label}: {audit}");
    }
}

/// Two crates write the same relative path. A result that states the criterion does not
/// make this path a file of the test for the results that state nothing.
#[trace("FR-030-AC-57")]
#[test]
fn a_path_that_only_a_stating_result_names_does_not_lend_its_test_to_others() {
    for (second, is_healthy) in [
        ([("skip", A, true), ("pass", A, false)], false),
        ([("pass", A, false), ("skip", A, true)], false),
        (
            [
                ("pass", Some("crates/a/tests/a.rs"), false),
                ("skip", Some("crates/b/tests/a.rs"), false),
            ],
            true,
        ),
    ] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        for (folder, text) in [("a", TAGGED), ("b", UNTAGGED)] {
            let tests = repo.join("crates").join(folder).join("tests");
            fs::create_dir_all(&tests).unwrap();
            fs::write(tests.join("a.rs"), text).unwrap();
        }
        record(&fixture, 1, &[("pass", Some("crates/a/tests/a.rs"), false)]);
        record(&fixture, 2, &second);
        let (audit, strict, criterion, _) = read(&fixture);
        let label = format!("{second:?}: {criterion}");
        assert_eq!(audit["healthy"] == json!([ID]), is_healthy, "{label}");
        assert_eq!(strict == Some(0), is_healthy, "{label}");
        if !is_healthy {
            assert_eq!(audit["unevaluated"][0]["check"], "test-origin", "{audit}");
        }
    }
}

/// That the namesake is deleted after the run does not say whose pass the run holds.
#[trace("FR-030-AC-57", "FR-030-AC-66")]
#[test]
fn deleting_the_namesake_later_does_not_give_its_pass_to_the_bound_test() {
    let mixed: &[Said<'_>] = &[("pass", None, false), ("skip", None, false)];
    for (sources, second, after, is_healthy) in [
        ([TAGGED, UNTAGGED], &[("pass", B, false)][..], TAGGED, false),
        ([TAGGED, UNTAGGED], NO_FILE, TAGGED, false),
        ([TAGGED, UNTAGGED], mixed, TAGGED, false),
        ([TWICE, ""], ONE, TAGGED, false),
        ([TAGGED, UNTAGGED], ONE, TAGGED, true),
        ([TAGGED, ""], NO_FILE, TAGGED, true),
    ] {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        for (file, text) in ["a.rs", "b.rs"].iter().zip(sources) {
            fs::write(tests.join(file), text).unwrap();
        }
        record(&fixture, 1, &[("pass", A, true)]);
        record(&fixture, 2, second);
        fs::write(tests.join("a.rs"), after).unwrap();
        fs::remove_file(tests.join("b.rs")).unwrap();
        let (audit, strict, criterion, _) = read(&fixture);
        let label = format!("{sources:?}, {second:?}: {criterion}");
        assert_eq!(audit["healthy"] == json!([ID]), is_healthy, "{label}");
        assert_eq!(strict == Some(0), is_healthy, "{label}");
        // The next recording decides again.
        fs::write(tests.join("a.rs"), TAGGED).unwrap();
        record(&fixture, 3, NO_FILE);
        let (audit, strict, criterion, _) = read(&fixture);
        assert_eq!(audit["healthy"], json!([ID]), "{label}, {criterion}");
        assert_eq!(strict, Some(0), "{label}");
    }
}

/// The relative `file` of a `JUnit` report counts from the folder in which the tool ran,
/// whatever the tool is.
#[trace("FR-030-AC-57", "FR-033-AC-22")]
#[test]
fn a_relative_file_of_a_junit_report_counts_from_the_root_of_the_run() {
    let case = |name: &str, file: &str| {
        format!("<testsuite><testcase name=\"{name}\" file=\"{file}\"/></testsuite>")
    };
    let report = |cases: &[String]| format!("<testsuites>{}</testsuites>", cases.concat());
    let works = case("works", "tests/a.rs");
    let in_package = report(&[works.clone(), case("other", "tests/only_b.rs")]);
    let at_root = report(&[works.clone(), case("other", "tests/only_root.rs")]);
    let from_root = report(&[works.clone(), case("works", "packages/b/tests/a.rs")]);
    let alone = report(std::slice::from_ref(&works));
    let skipped = from_root.replacen("rs\"/>", "rs\"><skipped/></testcase>", 1);
    // The report, and whether the tagged test at the root and the one in `packages/b`
    // count.
    for (name, report, counts) in [
        ("a file of the package", &in_package, [false, true]),
        ("a file of the root", &at_root, [true, false]),
        ("both from the root", &from_root, [true, true]),
        ("the one at the root is skipped", &skipped, [false, true]),
        ("no other file", &alone, [false, false]),
    ] {
        for (tagged, counts) in ["", "packages/b/"].iter().zip(counts) {
            let fixture = Fixture::new();
            let repo = fixture.repo.path();
            fs::create_dir_all(repo.join("packages/b/tests")).unwrap();
            for folder in ["", "packages/b/"] {
                let text = if folder == *tagged { TAGGED } else { UNTAGGED };
                fs::write(repo.join(format!("{folder}tests/a.rs")), text).unwrap();
            }
            for file in ["packages/b/tests/only_b.rs", "tests/only_root.rs"] {
                fs::write(repo.join(file), "#[test]\nfn other() {}\n").unwrap();
            }
            fixture.record("SUITE-1", 1, ["junit", "t 1.0.0"], report, &[]);
            fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
            let (audit, strict, criterion, _) = read(&fixture);
            let label = format!("{name}, tag in '{tagged}': {criterion}");
            assert_eq!(audit["healthy"] == json!([ID]), counts, "{label}");
            assert_eq!(strict == Some(0), counts, "{label}");
        }
    }
}

/// Recordings of `works`, each with its second.
type Recorded<'a> = &'a [(u32, &'a [Said<'a>])];

/// What the newest run left open stays open, whatever is recorded after it: the same run
/// again, or an older one.
#[trace("FR-030-AC-57", "FR-030-AC-67")]
#[test]
fn a_recording_after_the_namesake_is_deleted_does_not_settle_an_open_pass() {
    let own: &[Said<'_>] = &[("pass", A, false)];
    let stated: &[Said<'_>] = &[("pass", None, true)];
    // The recordings before `tests/b.rs` is deleted and those after it.
    let cases: [(Recorded<'_>, Recorded<'_>, bool); 6] = [
        (&[(1, NO_FILE)], &[(1, NO_FILE)], false),
        (&[(2, NO_FILE), (1, own)], &[], false),
        (&[(2, NO_FILE)], &[(1, own)], false),
        (&[(1, stated)], &[(1, stated)], true),
        (&[(2, own), (1, NO_FILE)], &[(2, own)], true),
        (&[(1, NO_FILE)], &[(2, NO_FILE)], true),
    ];
    for (before, after, is_healthy) in cases {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), TAGGED).unwrap();
        fs::write(tests.join("b.rs"), UNTAGGED).unwrap();
        for (at, said) in before {
            record(&fixture, *at, said);
        }
        fs::remove_file(tests.join("b.rs")).unwrap();
        for (at, said) in after {
            record(&fixture, *at, said);
        }
        let (audit, strict, criterion, _) = read(&fixture);
        let label = format!("{before:?}, {after:?}: {criterion}");
        assert_eq!(audit["healthy"] == json!([ID]), is_healthy, "{label}");
        assert_eq!(strict == Some(0), is_healthy, "{label}");
    }
}

/// A skip that states the criterion does not lend it to a pass that no recording bound:
/// the matrix and the audit agree.
#[trace("FR-115-AC-33")]
#[test]
fn matrix_and_audit_agree_on_a_pass_beside_a_skip_that_states_the_criterion() {
    for (outcome, is_bound) in [("skip", false), ("pass", true)] {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), TAGGED).unwrap();
        fs::write(tests.join("b.rs"), UNTAGGED).unwrap();
        record(&fixture, 1, &[(outcome, None, true), ("pass", None, false)]);
        fs::remove_file(tests.join("b.rs")).unwrap();
        let (audit, strict, criterion, _) = read(&fixture);
        let status = if is_bound { "bound" } else { "undischarged" };
        assert_eq!(criterion["evidence_status"], status, "{criterion}");
        assert_eq!(audit["healthy"] == json!([ID]), is_bound, "{audit}");
        assert_eq!(strict == Some(0), is_bound, "{audit}");
    }
}

/// A pass that does not say which test ran stays open when the source does not hold the
/// name at the recording, also beside a result without a file that states the criterion.
/// Adding the tagged test later does not give it that pass.
#[trace("FR-030-AC-57")]
#[test]
fn a_test_added_later_is_not_given_an_open_pass() {
    let other = TAGGED.replace("works", "other");
    let cases: [(&str, &[Said<'_>]); 2] = [
        (
            "passed and skipped in one file",
            &[("pass", A, false), ("skip", A, false)],
        ),
        (
            "a pass with a file beside a stated skip without one",
            &[("pass", A, false), ("skip", None, true)],
        ),
    ];
    let mut wrong = Vec::new();
    for (name, second) in cases {
        let fixture = Fixture::new();
        let tests = fixture.repo.path().join("tests");
        fs::write(tests.join("a.rs"), &other).unwrap();
        record(&fixture, 1, &[("pass", None, true)]);
        record(&fixture, 2, second);
        fs::write(tests.join("a.rs"), format!("{other}{TAGGED}")).unwrap();
        // The mock inspection of the test that is there now.
        fixture.quoin(&["evidence", "inspect-mocks", "--suite", "SUITE-1"]);
        let (audit, strict, criterion, _) = read(&fixture);
        if (&audit["healthy"], strict) != (&json!([]), Some(1)) {
            wrong.push(format!("{name}: {criterion}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A test that carries only the id of a test case of the row does not discharge the
/// criterion by its name, although a test of the same name carries the criterion's tag.
#[trace("FR-030-AC-60")]
#[test]
fn a_namesake_of_the_tagged_test_with_a_test_case_id_binds_nothing() {
    for (path, is_healthy) in [(B, false), (A, true)] {
        let fixture = Fixture::new();
        let repo = fixture.repo.path();
        let spec = fs::read_to_string(repo.join("spec/FR-001.md")).unwrap();
        let row = spec.replace("| It works. |  |", "| It works. | (TC-001) |");
        assert_ne!(row, spec);
        fs::write(repo.join("spec/FR-001.md"), row).unwrap();
        fs::write(repo.join("tests/a.rs"), TAGGED).unwrap();
        fs::write(repo.join("tests/b.rs"), TAGGED.replace(ID, "TC-001")).unwrap();
        record(&fixture, 1, &[("pass", path, false)]);
        let (audit, strict, criterion, _) = read(&fixture);
        let expected = if is_healthy { json!([ID]) } else { json!([]) };
        assert_eq!(audit["healthy"], expected, "{path:?}: {criterion}");
        assert_eq!(strict == Some(0), is_healthy, "{path:?}: {criterion}");
        let said = String::from_utf8(record_pass(&fixture, path).stderr).unwrap();
        let needs_tag =
            "works carries only a test case id of FR-001-AC-1: give the test the criterion's tag";
        assert_eq!(said.contains(needs_tag), !is_healthy, "{path:?}: {said}");
    }
}
