// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Which tests a mock inspection answers for (FR-032-AC-35..37, 41..43). The
//! states of single results are in `tc_2526_case_table`.
//!
//! Provenance: PLAT-2526

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ix_trace_rs::trace;
use quoin_evidence::mock_inspection::{MockInspection, inspect_mocks, mock_inspection_input};
use quoin_evidence::store::{write_mock_inspection, write_run};
use quoin_evidence::types::{
    Binding, InspectedTests, MockInspectionRecord, RunRecord, UninspectedReason, UninspectedTest,
};
use quoin_evidence::{
    MemoryEvidence, ObligationId, Outcome, RunEntry, STORE_SCHEMA_VERSION, SuiteId, SymbolId,
};

const AT: &str = "2026-12-22T00:00:00Z";
const PRESS: &str = "[workspace]\n[package]\nversion = \"1.0.0\"\nname = \"press\"\n";

fn suite() -> SuiteId {
    SuiteId::new("press")
}

fn run(tool: &str, kind: Option<&str>, entries: Vec<RunEntry>) -> RunRecord {
    RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: suite(),
        tool: tool.to_owned(),
        evidence_kind: kind.map(str::to_owned),
        timestamp: AT.to_owned(),
        entries,
        source: None,
        measured_suite: None,
    }
}

fn passed(symbols: &[&str]) -> Vec<RunEntry> {
    let symbols = symbols.iter();
    symbols
        .map(|symbol| RunEntry::new(*symbol, Outcome::Pass))
        .collect()
}

fn at_path(symbol: &str, path: &str) -> RunEntry {
    RunEntry {
        path: Some(path.to_owned()),
        ..RunEntry::new(symbol, Outcome::Pass)
    }
}

fn inspect(sources: &[(&str, &str)], run: &RunRecord) -> MockInspection {
    let mut store = MemoryEvidence::new();
    for (path, text) in sources {
        store = store.with_source(*path, *text);
    }
    write_run(&mut store, run).unwrap();
    inspect_mocks(&store, &suite()).unwrap()
}

/// `symbol reason path` of every test that was not inspected.
fn missed(inspection: &MockInspection) -> Vec<(&str, UninspectedReason, Option<&str>)> {
    let tests = inspection.tests.not_inspected.iter();
    tests
        .map(|test| (test.symbol.as_str(), test.reason, test.path.as_deref()))
        .collect()
}

/// Each name a runner gives a test of this file is accepted, and `foreign`,
/// which looks like one, is not.
fn assert_names(tool: &str, path: &str, source: &str, names: &[&str], foreign: &[&str]) {
    let all: Vec<&str> = names.iter().chain(foreign).copied().collect();
    let sources = [(path, source), ("Cargo.toml", PRESS)];
    let inspection = inspect(&sources, &run(tool, None, passed(&all)));
    let not_found: Vec<&str> = missed(&inspection).iter().map(|test| test.0).collect();
    let mut expected = foreign.to_vec();
    expected.sort_unstable();
    assert_eq!(not_found, expected, "{path}");
    assert_eq!(inspection.tests.inspected.len(), names.len(), "{path}");
}

#[trace("FR-032-AC-36")]
#[test]
fn rust_names_are_found_under_every_test_attribute_and_case_form() {
    let source = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn plain() {}

    #[test]
    #[should_panic(expected = "a message with ] and \" in it that is long enough to push the function far away from its attribute, past any fixed window of characters that a pattern could allow between the two of them without also matching the next function in the file")]
    // A comment.
    pub(crate) fn far_from_its_attribute() {}

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn asynchronous() {}

    #[rstest]
    #[case::slow(1)]
    #[case(2)]
    fn parameterized(#[case] speed: u8) {}

    #[test_case(1; "one")]
    #[test_case(2; "two")]
    fn cased(speed: u8) {}

    proptest! {
        #[test]
        fn property(speed in 0..9u8) {}
    }

    #[test]
    fn r#type() {}

    #[inline]
    fn helper() {}

    #[cfg(feature = "slow")]
    fn configured() {}
}
"#;
    let names = [
        "plain",
        "press::tests::plain",
        "press::tests::far_from_its_attribute",
        "press::tests::asynchronous",
        "press::tests::parameterized::case_1_slow",
        "press::tests::parameterized::case_2",
        "press::tests::cased::one",
        "press::tests::property",
        "press::tests::type",
    ];
    let foreign = [
        "press::tests::helper",
        "press::tests::configured",
        "press::tests::plain::case_1",
        "press::tests::explain",
        "press::plain",
        "belt::tests::plain",
    ];
    assert_names(
        "cargo-nextest 0.9.100",
        "src/lib.rs",
        source,
        &names,
        &foreign,
    );
}

#[trace("FR-032-AC-36")]
#[test]
fn python_names_are_found_in_modules_classes_and_parameter_sets() {
    let source = "
class TestPress:
    async def test_stops(self):
        pass

    class TestGuard:
        @pytest.mark.parametrize('kind', ['a::b[c]'])
        def test_opens(self, kind):
            pass

class PressCase(unittest.TestCase):
    def testCamelCase(self):
        pass

def test_runs(
    speed,
):
    pass

def helper():
    pass
";
    let names = [
        "test_runs",
        "tests::test_press::test_runs[fast]",
        "TestPress.test_stops",
        "tests::test_press::TestPress::test_stops",
        "TestPress.TestGuard.test_opens",
        "tests::test_press::TestPress::TestGuard::test_opens[a::b[c]]",
        "tests.test_press.PressCase.testCamelCase",
    ];
    let foreign = [
        "helper",
        "test_runs_0",
        "tests::test_press::test_run",
        "TestGuard.test_stops",
        "tests.test_belt.test_runs",
    ];
    assert_names(
        "runner 1.0.0",
        "tests/test_press.py",
        source,
        &names,
        &foreign,
    );

    let expanded = "from parameterized import parameterized\n\n\
                    @parameterized.expand([1])\ndef test_runs(speed):\n    pass\n";
    let names = [
        "test_runs",
        "test_expanded::test_runs_0",
        "tests::test_expanded::test_runs_1_fast",
    ];
    assert_names(
        "runner 1.0.0",
        "tests/test_expanded.py",
        expanded,
        &names,
        &["test_runs_fast"],
    );
}

#[trace("FR-032-AC-36")]
#[test]
fn script_titles_are_found_nested_quoted_and_filled_in() {
    let source = r#"
describe("press", () => {
  it("doesn't restart", () => expect(1).toBe(1));
  it('says "open"', () => {});
  it.each([[1, 2]])("adds %i and %i", (a, b) => {});
  test.each`a | b
    ${1} | ${2}`("sums $a with $b", ({ a, b }) => {});
  it.each<[number]>([[1]])("typed %s", (a) => {});
  for (const kind of ["x"]) {
    it(`handles ${kind} kinds`, () => {});
    it(`${kind}`, () => {});
  }
  it(NAME, () => {});
  it("joined " + NAME, () => {});
  test.concurrent("runs beside others", async () => {});
  test.skipIf(slow)("runs when fast", () => {});
  function testByFunction() {}
});
test.describe("a group", () => {});
const known = /x/.test("a pattern");
"#;
    let names = [
        "press doesn't restart",
        "tests/press::test::ts::press > doesn't restart",
        "press > says \"open\"",
        "press > adds 1 and 2",
        "press sums 1 with 2",
        "press typed 1",
        "press › handles x kinds",
        "press joined by hand",
        "runs beside others",
        "press runs when fast",
        // The source shows nothing of these two titles; the file proves them.
        "tests/press::test::ts::press > x",
        "tests/press::test::ts::press > named by a constant",
    ];
    let foreign = [
        "press > named by a constant",
        "press::test::ts::press > named by a constant",
        "belt says \"open\"",
        "other::test::ts::press > named by a constant",
        "a group",
        "a pattern",
        "press adds nothing",
        // No runner calls a function because of its name.
        "testByFunction",
    ];
    assert_names(
        "vitest 3.2.4",
        "tests/press.test.ts",
        source,
        &names,
        &foreign,
    );
}

/// The name alone is no proof while an unread file holds it too; the file that
/// a result names is.
#[trace("FR-032-AC-35", "FR-032-AC-37")]
#[test]
fn a_name_in_an_unread_language_is_not_taken_for_the_one_that_was_read() {
    use UninspectedReason::{LanguageNotRead, NoTestFound};
    let build = Some("CMakeLists.txt");
    let c = "TEST(Press, Stops) {}\nTEST_CASE(\"motor stops at once\") {}\n\
             void test_add(void) {}\n// test_address\n";
    let sources = [
        ("native/press_test.cpp", c),
        (
            "python/test_binding.py",
            "def test_add():\n    pass\n\ndef test_address():\n    pass\n",
        ),
        ("python/test_other.py", "def test_other():\n    pass\n"),
        ("web/motor.test.ts", "it('at once', () => {});\n"),
        (
            "CMakeLists.txt",
            "add_test(NAME press.build COMMAND press)\n",
        ),
    ];
    let cases = |entries: Vec<RunEntry>| inspect(&sources, &run("runner 1.0.0", None, entries));

    let cpp = Some("native/press_test.cpp");
    let named = passed(&[
        "Press::Stops",
        "motor stops at once",
        "native::test_add",
        "press.build",
        "test_other",
        "test_address",
    ]);
    assert_eq!(
        missed(&cases(named)),
        [
            ("Press::Stops", LanguageNotRead, cpp),
            ("motor stops at once", LanguageNotRead, cpp),
            ("native::test_add", LanguageNotRead, cpp),
            ("press.build", LanguageNotRead, build),
        ]
    );
    // Parameterized GoogleTest names.
    let named = passed(&["All/Press.Stops/0", "Press::Stops/1"]);
    let found = cases(named);
    assert!(
        missed(&found).iter().all(|test| test.1 == LanguageNotRead),
        "{found:?}"
    );
    assert_eq!(found.tests.not_inspected.len(), 2);

    let found = cases(vec![at_path(
        "test_binding::test_add",
        "python/test_binding.py",
    )]);
    assert_eq!(missed(&found), []);
    // The file decides against a name too, whether or not it is in the tree.
    let found = cases(vec![
        at_path("test_add", "python/test_other.py"),
        at_path("test_other", "native/press_test.cpp"),
        at_path("tests::test_other", "generated/other_test.c"),
    ]);
    assert_eq!(
        missed(&found),
        [
            ("test_add", NoTestFound, None),
            ("test_other", LanguageNotRead, cpp),
            (
                "tests::test_other",
                LanguageNotRead,
                Some("generated/other_test.c")
            ),
        ]
    );
    // One name with two results is inspected only when both are.
    let found = cases(vec![
        at_path("test_add", "python/test_binding.py"),
        at_path("test_add", "native/press_test.cpp"),
    ]);
    assert_eq!(missed(&found), [("test_add", LanguageNotRead, cpp)]);
    assert_eq!(found.tests.inspected, []);
}

/// Results that are not results of test functions need no test source.
#[trace("FR-032-AC-41")]
#[test]
fn only_results_of_test_functions_are_asked_for() {
    let count = |run: RunRecord| {
        let tests = inspect(&[], &run).tests;
        assert_eq!(tests.run.as_deref(), Some(AT));
        assert_eq!(tests.inspected, []);
        tests.not_inspected.len()
    };
    let one = || passed(&["one"]);
    for tool in [
        "fsl monitor 1.0.0",
        "cedar 4.14.1",
        "cyclonedx 1.7.0",
        "cargo-mutants 25.0.0",
        "filament-analyze 0.1.0",
        "cli-agent-evals 1.0.0",
        "contract-conformance 1.0.0",
        "kani 0.55.0",
        "cargo-kani 0.55.0",
    ] {
        assert_eq!(count(run(tool, None, one())), 0, "{tool}");
    }
    // A claim inside a longer name is a test runner's own name.
    for tool in [
        "spdx-tests 1.0.0",
        "unity 2.6.1",
        "pytest 8.3.2",
        "my cedar 1.0.0",
    ] {
        assert_eq!(count(run(tool, None, one())), 1, "{tool}");
    }
    for kind in [
        "Analysis",
        "Compile",
        "Eval",
        "Inspection",
        "Manual",
        "Static",
    ] {
        assert_eq!(count(run("runner 1.0.0", Some(kind), one())), 0, "{kind}");
        // A known test runner's results are results of tests, whatever the kind.
        assert_eq!(count(run("ctest 3.28.1", Some(kind), one())), 1, "{kind}");
    }
    for kind in ["Unit", "Integration", "Property", "Demonstration"] {
        assert_eq!(count(run("runner 1.0.0", Some(kind), one())), 1, "{kind}");
    }
    let mut score = RunEntry::new("press::stop", Outcome::Pass);
    score.metric = Some("mutation-score".to_owned());
    let mut entries = one();
    entries.push(score);
    assert_eq!(count(run("runner 1.0.0", None, entries)), 1);
}

/// A stand-in is recorded under the name the run gave its test, and under the
/// source name only for a test the run does not hold.
#[trace("FR-032-AC-43", "FR-032-AC-16")]
#[test]
fn a_stand_in_is_recorded_under_the_name_the_run_gave_the_test() {
    let sources = [
        (
            "tests/test_press.py",
            "class TestPress:\n    def test_guard(\n        self,\n    ):\n        text = \"\"\"\n\
             unindented\n\"\"\"\n        FakeGuard.open()\n",
        ),
        (
            "tests/test_idle.py",
            "def test_idle():\n    FakeGuard.open()\n",
        ),
        (
            "tests/press.test.ts",
            "describe('press', () => {\n  it('stops', () => FakeGuard.open());\n});\n",
        ),
        (
            "src/lib.rs",
            "#[rstest]\n#[case('{')]\nfn runs<'a>(#[case] kind: &'a char) {\n    \
             let text = r#\"}\"}\"#;\n    MockGuard::open();\n}\n",
        ),
    ];
    let names = ["TestPress.test_guard", "press stops", "press::runs::case_1"];
    let mut sources = sources.to_vec();
    sources.push(("Cargo.toml", PRESS));
    let found = inspect(&sources, &run("runner 1.0.0", None, passed(&names)));
    assert_eq!(missed(&found), []);
    let injections: Vec<(&str, u64)> = found
        .injections
        .iter()
        .map(|injection| (injection.symbol.as_str(), injection.line.unwrap()))
        .collect();
    assert_eq!(
        injections,
        [
            ("press::runs::case_1", 5),
            ("press stops", 2),
            ("test_idle", 2),
            ("TestPress.test_guard", 8),
        ]
    );
}

/// The record says where the stand-in is, and which one of two namesakes has it.
#[trace("FR-032-AC-50", "FR-032-AC-43", "FR-032-AC-35")]
#[test]
fn a_stand_in_in_no_test_of_the_run_is_recorded_with_its_place() {
    let sources = [(
        "test_press.py",
        "class TestPanel:\n    def test_stops(self):\n        MockPress.stops()\n\n\
         class TestPress:\n    def test_stops(self):\n        pass\n\nguard = MockGuard.open()\n\
         clock = MockClock.now()\n",
    )];
    let inspected = |names: &[&str]| inspect(&sources, &run("pytest 8.3.2", None, passed(names)));
    let line = |found: &MockInspection| found.tests.not_inspected[0].line;

    // Each class has its result, so line 9 is the first that no result places.
    let found = inspected(&["TestPanel.test_stops", "TestPress.test_stops"]);
    assert_eq!(line(&found), Some(9));

    // The bare name fits both classes and does not say that the panel's ran.
    let found = inspected(&["TestPress.test_stops", "test_stops"]);
    let injections: Vec<(&str, Option<u64>)> = found
        .injections
        .iter()
        .map(|injection| (injection.symbol.as_str(), injection.line))
        .collect();
    assert_eq!(injections, [("test_stops (test_press.py:3)", Some(3))]);
    assert_eq!(
        serde_json::to_value(&found.tests.not_inspected).unwrap(),
        serde_json::json!([
            {
                "symbol": "TestPress.test_stops",
                "reason": "unplaced-stand-in",
                "path": "test_press.py",
                "line": 3
            },
            { "symbol": "test_stops", "reason": "several-tests" }
        ])
    );
    assert_eq!(
        found.tests.not_inspected[0].to_string(),
        "TestPress.test_stops: test_press.py:3 uses a stand-in that is in no test known to have \
         run, so this test may confirm the stand-in and not the real thing"
    );
}

fn record(tests: Option<InspectedTests>) -> MockInspectionRecord {
    MockInspectionRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: suite(),
        tool: "quoin mock-inspection 1.0.0".to_owned(),
        timestamp: AT.to_owned(),
        injections: Vec::new(),
        tests,
    }
}

fn unread(symbol: &str) -> UninspectedTest {
    let symbol = SymbolId::new(symbol);
    UninspectedTest::new(&symbol, UninspectedReason::NoTestFound, None)
}

/// A caller that reads only the list of inspected suites does not get one with
/// a bound test that was not inspected, and gets one whose unread test speaks
/// for nothing.
#[trace("FR-032-AC-42", "FR-032-AC-40")]
#[test]
fn a_suite_is_served_as_inspected_only_when_its_bound_tests_were() {
    let bound = |symbol: &str| Binding {
        obligation: ObligationId::new("FR-001-AC-1"),
        suite: suite(),
        symbols: vec![SymbolId::new(symbol)],
        origins: BTreeMap::new(),
        files: BTreeMap::new(),
        skip_marked: BTreeSet::new(),
        lineage: None,
    };
    let partial = InspectedTests {
        run: Some(AT.to_owned()),
        inspected: vec![SymbolId::new("read")],
        not_inspected: vec![unread("unread")],
    };
    let input = |tests: Option<InspectedTests>, entries: Vec<RunEntry>, binding: Binding| {
        let mut store = MemoryEvidence::new();
        write_mock_inspection(&mut store, &record(tests)).unwrap();
        let input = mock_inspection_input(&store, &[run("r 1.0.0", None, entries)], &[binding]);
        let input = input.unwrap();
        let tests = input.uninspected.into_iter().flat_map(|suite| suite.tests);
        (input.suites, tests.collect::<Vec<_>>())
    };
    let both = || passed(&["read", "unread"]);

    let served = input(Some(partial.clone()), both(), bound("read"));
    assert_eq!(served, (vec![suite()], vec![unread("unread")]));
    let served = input(Some(partial.clone()), both(), bound("unread"));
    assert_eq!(served, (vec![], vec![unread("unread")]));
    let mut traced = both();
    traced[1].trace_ids = Some(vec!["FR-001-AC-2".to_owned()]);
    assert_eq!(input(Some(partial.clone()), traced, bound("read")).0, []);

    let (suites, tests) = input(None, passed(&["read"]), bound("read"));
    assert_eq!(suites, []);
    assert_eq!(tests[0].reason, UninspectedReason::NotStated);
    let (suites, tests) = input(Some(partial.clone()), passed(&["new"]), bound("new"));
    assert_eq!(suites, []);
    assert!(tests[0].reason.is_outdated());
    // The inspection of another run answers for no test, named or not.
    let other = InspectedTests {
        run: Some("2026-12-21T00:00:00Z".to_owned()),
        ..partial
    };
    let (suites, tests) = input(Some(other), both(), bound("read"));
    assert_eq!(suites, []);
    let tests: Vec<(&str, bool)> = tests
        .iter()
        .map(|test| (test.symbol.as_str(), test.reason.is_outdated()))
        .collect();
    assert_eq!(tests, [("read", true), ("unread", true)]);
}

#[trace("FR-032-AC-35", "FR-030-AC-26")]
#[test]
fn a_record_with_a_malformed_statement_is_refused() {
    let write = |tests: InspectedTests| {
        let mut store = MemoryEvidence::new();
        let written = write_mock_inspection(&mut store, &record(Some(tests)));
        assert_eq!(written.is_err(), store.paths().is_empty());
        written.map_err(|error| error.to_string())
    };
    let symbols = |names: &[&str]| names.iter().map(|name| SymbolId::new(*name)).collect();
    let healthy = InspectedTests {
        run: Some(AT.to_owned()),
        inspected: symbols(&["a", "b"]),
        not_inspected: vec![unread("c"), unread("d")],
    };
    write(healthy.clone()).unwrap();

    let with = |change: fn(&mut InspectedTests)| {
        let mut tests = healthy.clone();
        change(&mut tests);
        write(tests).unwrap_err()
    };
    assert!(with(|tests| tests.inspected.reverse()).contains("sorted"));
    assert!(with(|tests| tests.not_inspected.reverse()).contains("sorted"));
    assert!(with(|tests| tests.not_inspected[0] = unread("b")).contains("also in tests.inspected"));
    let outdated = with(|tests| tests.not_inspected[0].reason = UninspectedReason::NotStated);
    assert!(outdated.contains("only a reader"), "{outdated}");
    let absolute = with(|tests| tests.not_inspected[0].path = Some("/etc/a.c".to_owned()));
    assert!(absolute.contains("repository-relative"), "{absolute}");
}

/// One test for each form of a Python stand-in, and what each records.
const PYTHON_FORMS: &[(&str, &str, &str)] = &[
    ("test_mock", "    press = Mock()\n", "Mock"),
    ("test_magic", "    press = MagicMock()\n", "MagicMock"),
    ("test_async", "    press = AsyncMock()\n", "AsyncMock"),
    (
        "test_property",
        "    press = PropertyMock()\n",
        "PropertyMock",
    ),
    (
        "test_plain",
        "    press = NonCallableMock()\n",
        "NonCallableMock",
    ),
    (
        "test_plain_magic",
        "    press = NonCallableMagicMock()\n",
        "NonCallableMagicMock",
    ),
    (
        "test_spec",
        "    press = mock.MagicMock(spec=Press)\n",
        "MagicMock.Press",
    ),
    (
        "test_module",
        "    press = unittest.mock.Mock(\n        spec_set=press.Press)\n",
        "Mock.press.Press",
    ),
    (
        "test_autospec",
        "    press = create_autospec(Press)\n",
        "create_autospec.Press",
    ),
    (
        "test_patch",
        "    with patch(\"press.stop\"):\n        pass\n",
        "press.stop",
    ),
    (
        "test_object",
        "    with patch.object(Press, 'stop'):\n        pass\n",
        "Press.stop",
    ),
    (
        "test_dict",
        "    with mock.patch.dict(\"os.environ\", {}):\n        pass\n",
        "os.environ",
    ),
    (
        "test_multiple",
        "    with patch.multiple(\n        \"press.guard\", open=1):\n        pass\n",
        "press.guard",
    ),
    (
        "test_mocker",
        "    mocker.patch(\"press.run\")\n",
        "press.run",
    ),
    (
        "test_mocker_object",
        "    mocker.patch.object(press, \"run\")\n",
        "press.run",
    ),
    ("test_mocker_mock", "    mocker.MagicMock()\n", "MagicMock"),
    (
        "test_stub",
        "    mocker.stub(name=\"done\")\n",
        "mocker.stub",
    ),
    (
        "test_setattr",
        "    monkeypatch.setattr(press, \"stop\", None)\n",
        "press.stop",
    ),
    (
        "test_setattr_text",
        "    monkeypatch.setattr(\"press.run\", None)\n",
        "press.run",
    ),
    (
        "test_setitem",
        "    monkeypatch.setitem(press.LIMITS, \"speed\", 1)\n",
        "press.LIMITS",
    ),
    (
        "test_delattr",
        "    monkeypatch.delattr(press, \"guard\")\n",
        "press.guard",
    ),
    (
        "test_delitem",
        "    monkeypatch.delitem(press.LIMITS, \"speed\")\n",
        "press.LIMITS",
    ),
    (
        "test_context",
        "    with monkeypatch.context() as patched:\n        patched.setattr(press, \"run\", None)\n",
        "press.run",
    ),
];

/// What the record of one Python test file holds: `(symbol, injects)`.
fn python_injections(source: &str, names: &[&str]) -> (BTreeMap<String, Vec<String>>, usize) {
    let sources = [("tests/test_press.py", source)];
    let inspection = inspect(&sources, &run("pytest 8.3.2", None, passed(names)));
    let found = inspection.injections.into_iter();
    let found = found.map(|one| (one.symbol.as_str().to_owned(), one.injects));
    (found.collect(), inspection.tests.inspected.len())
}

#[trace("FR-032-AC-64")]
#[test]
fn each_python_stand_in_form_is_recorded_for_its_test() {
    let mut source = String::from("from unittest.mock import MagicMock, patch\n");
    for (name, body, _) in PYTHON_FORMS {
        write!(source, "\n\ndef {name}(mocker, monkeypatch):\n{body}").unwrap();
    }
    source.push_str("\n\n@patch(\"press.stop\")\ndef test_decorated(stop):\n    pass\n");
    let mut expected: BTreeMap<String, Vec<String>> = PYTHON_FORMS
        .iter()
        .map(|(name, _, injects)| ((*name).to_owned(), vec![(*injects).to_owned()]))
        .collect();
    expected.insert("test_decorated".to_owned(), vec!["press.stop".to_owned()]);
    let names: Vec<&str> = expected.keys().map(String::as_str).collect();
    let (found, inspected) = python_injections(&source, &names);
    assert_eq!(found, expected);
    assert_eq!(inspected, names.len());
}

#[trace("FR-032-AC-64")]
#[test]
fn a_bare_patch_is_known_from_an_import_over_several_lines() {
    // One stand-in a test: the helper keeps one record for each name.
    let tests = "\n\n@patch(\"press.stop\")\ndef test_decorated(stop):\n    pass\n\n\
                 def test_object():\n    patch.object(Press, \"run\")\n\n\
                 def test_call():\n    patch(\"press.open\")\n";
    let names = ["test_decorated", "test_object", "test_call"];
    let expected: BTreeMap<String, Vec<String>> = [
        ("test_decorated", "press.stop"),
        ("test_object", "Press.run"),
        ("test_call", "press.open"),
    ]
    .map(|(name, injects)| (name.to_owned(), vec![injects.to_owned()]))
    .into();
    for import in [
        "from unittest.mock import (\n    MagicMock,\n    patch,\n)",
        "from mock import (  # (the stand-ins)\r\n    patch,\r\n)",
        "from unittest.mock import MagicMock, \\\n    patch",
        "from unittest.mock import \\\r\n    patch",
    ] {
        let (found, _) = python_injections(&format!("{import}{tests}"), &names);
        assert_eq!(found, expected, "{import}");
    }
    // The parentheses end the import.
    let other =
        "from unittest.mock import (\n    MagicMock,\n)\nfrom press import (\n    patch,\n)";
    let (found, inspected) = python_injections(&format!("{other}{tests}"), &names);
    assert_eq!((found, inspected), (BTreeMap::new(), 3));
}

#[trace("FR-032-AC-64")]
#[test]
fn a_python_file_without_a_stand_in_form_records_none() {
    let source = r#"
import press


def patch(url):
    return url


def test_clean(client, monkeypatch):
    # MagicMock() and mocker.patch("press.stop") are not called here.
    note = "Mock() patch('press.stop')"
    client.patch("/press")
    client().patch("/press")
    patch("/press")
    monkeypatch.setenv("PRESS", "1")
    mocker_like = press.Mocked()
    assert press.stop(note)
"#;
    let (found, inspected) = python_injections(source, &["test_clean"]);
    assert_eq!(found, BTreeMap::new());
    assert_eq!(inspected, 1);
}
