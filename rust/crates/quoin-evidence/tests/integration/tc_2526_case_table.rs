// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a mock inspection says of one result, as a table (FR-032-AC-36, 37,
//! 41, 43..48). A new case is one more row.
//!
//! Provenance: PLAT-2526

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_evidence::mock_inspection::{MockInspection, inspect_mocks, same_test_symbol};
use quoin_evidence::store::write_run;
use quoin_evidence::types::RunRecord;
use quoin_evidence::{DiskEvidence, Outcome, RunEntry, STORE_SCHEMA_VERSION, SuiteId, SymbolId};

/// `inspected`: read, no stand-in. `mock`: read, with a stand-in reported for
/// it. `exempt`: not a result of a test function. Anything else is the reason
/// it was not inspected.
struct Case {
    what: &'static str,
    /// The run's tool, then its evidence kind when it states one.
    tool: (&'static str, Option<&'static str>),
    files: &'static [(&'static str, &'static str)],
    /// Name, file and state of each result of the run. `{root}` in a file is
    /// the repository's absolute path.
    results: &'static [(&'static str, Option<&'static str>, &'static str)],
}

const RUST_CLEAN: &str = "#[test]\nfn stops() {}\n";
const PY_CLEAN: &str = "def test_stops():\n    pass\n";
const PY_MOCK: &str = "def test_stops():\n    Guard.mock()\n";
const TS_CLEAN: &str = "it('stops', () => {});\n";
const TS_MOCK: &str = "it('stops', () => { Guard.mock(); });\n";
const DOC: &str = "//! ```\n//! press::start();\n//! ```\n\n/// Sounds.\n///\n/// ```\n/// \
                   press::alarm(Guard::mock());\n/// ```\npub fn alarm() {}\n";
const CARGO: &str = "[package]\nname = \"press-line\"\n";
const TWO_CLASSES: &str = "class TestRealPress:\n    def test_stops(self):\n        assert \
                           press.stops()\n\nclass TestPanel:\n    def test_stops(self):\n        \
                           Guard.mock()\n";

const CASES: &[Case] = &[
    // --- The titles and classes in the name must match (AC-43, 45, 46).
    Case {
        what: "FND-001 pytest: the same method in two classes",
        tool: ("pytest 8.3.2", None),
        files: &[("tests/test_press.py", TWO_CLASSES)],
        results: &[
            ("TestRealPress.test_stops", None, "inspected"),
            ("TestPanel.test_stops", None, "mock"),
        ],
    },
    Case {
        what: "FND-001 jest: the same title in two files",
        tool: ("jest 29.7.0", None),
        files: &[
            (
                "a.test.js",
                "describe('real press', () => { it('stops', () => {}); });\n",
            ),
            (
                "b.test.js",
                "describe('panel', () => { it('stops', () => { Guard.mock(); }); });\n",
            ),
        ],
        results: &[
            ("real press stops::real press stops", None, "inspected"),
            ("panel stops::panel stops", None, "mock"),
        ],
    },
    Case {
        what: "FND-001 vitest: the same title in two groups of one file",
        tool: ("vitest 3.2.4", None),
        files: &[(
            "src/a.test.ts",
            "describe('real press', () => { it('stops', () => {}); });\n\
             describe('panel', () => { it('stops', () => { Guard.mock(); }); });\n",
        )],
        results: &[
            ("src/a::test::ts::real press > stops", None, "inspected"),
            ("src/a::test::ts::panel > stops", None, "mock"),
        ],
    },
    Case {
        what: "nextest: the same function in two modules and two packages",
        tool: ("cargo-nextest 0.9.100", None),
        files: &[
            ("a/Cargo.toml", "[package]\nname = \"press-a\"\n"),
            ("b/Cargo.toml", "[package]\nname = \"press-b\"\n"),
            (
                "a/src/lib.rs",
                "mod real { #[test] fn stops() {} }\nmod panel { #[test] fn stops() { Guard::mock(); } }\n",
            ),
            ("b/src/lib.rs", "mod panel { #[test] fn stops() {} }\n"),
            ("b/tests/line/main.rs", "mod belt;\n"),
            ("b/tests/line/belt.rs", RUST_CLEAN),
        ],
        results: &[
            ("press-a::real::stops", None, "inspected"),
            ("press-a::panel::stops", None, "mock"),
            ("press-b::panel::stops", None, "inspected"),
            ("press-b::line::belt::stops", None, "inspected"),
            ("press-b::real::stops", None, "no-test-found"),
            ("panel::stops", None, "several-tests"),
        ],
    },
    Case {
        what: "nextest: a module declared with a path",
        tool: ("cargo-nextest 0.9.100", None),
        files: &[
            ("Cargo.toml", CARGO),
            ("tests/line/main.rs", "mod belt;\n"),
            (
                "tests/line/belt.rs",
                "#[path = \"../common/mod.rs\"]\n#[allow(dead_code)]\nmod shared;\n",
            ),
            (
                "tests/common/mod.rs",
                "mod guard;\n#[test]\nfn stops() {}\n",
            ),
            (
                "tests/common/guard.rs",
                "mod tests { #[test] fn opens() { Guard::mock(); } }\n",
            ),
        ],
        results: &[
            ("press-line::line::belt::shared::stops", None, "inspected"),
            (
                "press-line::line::belt::shared::guard::tests::opens",
                None,
                "mock",
            ),
            (
                "press-line::line::other::shared::stops",
                None,
                "no-test-found",
            ),
        ],
    },
    Case {
        what: "nextest: an included file, and modules below a file with a path",
        tool: ("cargo-nextest 0.9.100", None),
        files: &[
            ("Cargo.toml", CARGO),
            ("src/lib.rs", "mod belt;\n"),
            (
                "src/belt.rs",
                "mod tests {\n    include!(\"belt/open.rs\");\n}\n\
                 mod whole {\n    include!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/parts/whole.rs\"));\n}\n\
                 #[path = \"parts/drive_all.rs\"]\nmod drive;\n",
            ),
            ("src/belt/open.rs", RUST_CLEAN),
            ("parts/whole.rs", "#[test]\nfn fits() {}\n"),
            ("src/parts/drive_all.rs", "mod gear;\n"),
            (
                "src/parts/gear.rs",
                "#[test]\nfn turns() { Gear::mock(); }\n",
            ),
        ],
        results: &[
            ("press-line::belt::tests::stops", None, "inspected"),
            ("press-line::belt::drive::gear::turns", None, "mock"),
            ("press-line::belt::whole::fits", None, "inspected"),
            ("press-line::belt::other::stops", None, "no-test-found"),
        ],
    },
    Case {
        what: "several tests fit and one has a mock",
        tool: ("pytest 8.3.2", None),
        files: &[
            ("a/test_press.py", PY_CLEAN),
            ("b/test_press.py", PY_MOCK),
            ("c/test_belt.py", "def test_runs():\n    pass\n"),
            ("d/test_belt.py", "def test_runs():\n    pass\n"),
        ],
        results: &[
            ("test_stops", None, "several-tests"),
            ("test_runs", None, "inspected"),
        ],
    },
    Case {
        what: "a file tells two tests of one name apart",
        tool: ("pytest 8.3.2", None),
        files: &[("a/test_press.py", PY_CLEAN), ("b/test_press.py", PY_MOCK)],
        results: &[("test_stops", Some("a/test_press.py"), "inspected")],
    },
    // --- A test's end (AC-47).
    Case {
        what: "FND-002 a bracket in a JavaScript regular expression",
        tool: ("jest 29.7.0", None),
        files: &[(
            "a.test.js",
            "it('stops', () => { expect(label()).toMatch(/\\)$/); expect(panel(Guard.mock())).toBe(1); });\n\
             it('runs', () => { const half = total / 2; if (half) /[/)]/.test(half); Guard.mock(); });\n",
        )],
        results: &[("stops", None, "mock"), ("runs", None, "mock")],
    },
    Case {
        what: "a bracket in a template string and in JSX text",
        tool: ("vitest 3.2.4", None),
        files: &[(
            "a.test.tsx",
            "it('stops', () => { log(`a ) ${one({ b: `}` })} )`); Guard.mock(); });\n\
             it('runs', () => { render(<p title=\")\">Don't :) {go()}</p>); Guard.mock(); });\n",
        )],
        results: &[
            ("a::test::tsx::stops", None, "mock"),
            ("a::test::tsx::runs", None, "mock"),
        ],
    },
    Case {
        what: "every form of Python string",
        tool: ("pytest 8.3.2", None),
        files: &[(
            "test_press.py",
            "def test_stops():\n    a = '''it's\nat column 0 \\''' '''\n    b = rb\"\\\"(\" \\\n\
             \"(\"\n    c = f\"{names[\"(\"]:>{width}} {{\"\n    d = (\n1)\n    Guard.mock()\n",
        )],
        results: &[("test_stops", None, "mock")],
    },
    Case {
        what: "every form of Rust string",
        tool: ("cargo-nextest 0.9.100", None),
        files: &[(
            "src/lib.rs",
            "#[test]\nfn stops<'a>() {\n    let _ = ('}', '\\'', b'}', \"\\\"}\", b\"}\", br##\"}\"#}\"##, c\"}\");\n    \
             /* } /* } */ } */\n    Guard::mock();\n}\n",
        )],
        results: &[("stops", None, "mock")],
    },
    Case {
        what: "an end that cannot be determined",
        tool: ("runner 1.0.0", None),
        files: &[
            (
                "a.test.js",
                "it('starts', () => {});\nit('stops', () => { a('); });\n",
            ),
            ("test_press.py", "def test_runs():\n    text = \"\"\"open\n"),
            (
                "src/lib.rs",
                "#[test]\nfn reports() {\n    let text = \"open;\n}\n",
            ),
        ],
        results: &[
            ("starts", None, "inspected"),
            ("stops", None, "end-not-found"),
            ("test_runs", None, "end-not-found"),
            ("reports", None, "end-not-found"),
        ],
    },
    Case {
        what: "a test in a comment is none",
        tool: ("jest 29.7.0", None),
        files: &[(
            "a.test.js",
            "// it('stops', () => {});\n/* it('runs', () => {}); */\n",
        )],
        results: &[
            ("stops", None, "no-test-found"),
            ("runs", None, "no-test-found"),
        ],
    },
    // --- Documentation examples (AC-48).
    Case {
        what: "FND-003 a documentation example",
        tool: ("cargo 1.93.0", Some("Unit")),
        files: &[("Cargo.toml", CARGO), ("src/lib.rs", DOC)],
        results: &[
            ("src/lib.rs - (line 1)", None, "inspected"),
            ("src/lib.rs - alarm (line 7)", None, "mock"),
            ("src/lib.rs - alarm (line 6)", None, "no-test-found"),
            // The line that closes the first example.
            ("src/lib.rs - (line 3)", None, "no-test-found"),
            ("src/lib.rs - alarm (line 70)", None, "no-test-found"),
            ("src/belt.rs - alarm (line 7)", None, "file-not-read"),
        ],
    },
    Case {
        what: "a documentation example of a workspace below the repository",
        tool: ("cargo test 1.93.0", None),
        files: &[
            ("rust/Cargo.toml", "[workspace]\n"),
            ("rust/crates/press/Cargo.toml", CARGO),
            ("rust/crates/press/src/lib.rs", DOC),
        ],
        results: &[
            ("crates/press/src/lib.rs - (line 1)", None, "inspected"),
            ("crates/press/src/lib.rs - alarm (line 7)", None, "mock"),
        ],
    },
    // --- A named file binds (AC-44).
    Case {
        what: "FND-004 a named file in an unread language, by its exact extension",
        tool: ("runner 1.0.0", None),
        files: &[
            ("tests/press_test.py", PY_CLEAN),
            (
                "tests/press_test.C",
                "void test_stops() { Guard.mock(); }\n",
            ),
        ],
        results: &[
            (
                "a::test_stops",
                Some("tests/press_test.C"),
                "language-not-read",
            ),
            (
                "b::test_stops",
                Some("tests/press_test.CPP"),
                "language-not-read",
            ),
            (
                "c::test_stops",
                Some("tests/press_test.c++"),
                "language-not-read",
            ),
            (
                "d::test_stops",
                Some("tests/press_test.cu"),
                "language-not-read",
            ),
            (
                "e::test_stops",
                Some("tests/press_test.pyx"),
                "language-not-read",
            ),
            (
                "f::test_stops",
                Some("tests/press_test.PY"),
                "language-not-read",
            ),
        ],
    },
    Case {
        what: "FND-004 a named file in a folder that is not read",
        tool: ("vitest 3.2.4", None),
        files: &[
            ("spec/js/press.spec.ts", TS_MOCK),
            ("src/other.test.ts", TS_CLEAN),
        ],
        results: &[
            ("stops", Some("spec/js/press.spec.ts"), "file-not-read"),
            ("spec/js/press::spec::ts::stops", None, "file-not-read"),
        ],
    },
    Case {
        what: "a path is never matched by its ending",
        tool: ("vitest 3.2.4", None),
        files: &[
            ("web/package.json", "{}\n"),
            ("web/src/a.test.ts", TS_CLEAN),
            ("tools/src/b.test.ts", TS_CLEAN),
        ],
        results: &[
            ("one::stops", Some("web/src/a.test.ts"), "no-test-found"),
            ("stops", Some("./src/a.test.ts"), "inspected"),
            ("src/a::test::ts::stops", None, "inspected"),
            ("src/b::test::ts::stops", None, "file-not-read"),
            ("tools/src/b::test::ts::stops", None, "inspected"),
        ],
    },
    Case {
        what: "the same path in two packages",
        tool: ("vitest 3.2.4", None),
        files: &[
            ("a/package.json", "{}\n"),
            ("b/package.json", "{}\n"),
            (
                "a/src/x.test.ts",
                "it('stops', () => {});\nit('runs', () => {});\n",
            ),
            (
                "b/src/x.test.ts",
                "it('stops', () => { Guard.mock(); });\nit('runs', () => {});\n",
            ),
        ],
        results: &[
            ("src/x::test::ts::stops", None, "several-tests"),
            ("src/x::test::ts::runs", None, "inspected"),
        ],
    },
    Case {
        what: "the same path in a package in a folder that is not read",
        tool: ("vitest 3.2.4", None),
        files: &[
            ("a/package.json", "{}\n"),
            ("a/src/x.test.ts", TS_CLEAN),
            ("vendor/b/package.json", "{}\n"),
            ("vendor/b/src/x.test.ts", TS_MOCK),
            ("vendor/b/src/y.test.ts", TS_MOCK),
            ("a/node_modules/c/package.json", "{}\n"),
            ("a/node_modules/c/src/z.test.ts", TS_MOCK),
            ("a/src/z.test.ts", TS_CLEAN),
        ],
        results: &[
            ("src/x::test::ts::stops", None, "several-tests"),
            ("src/y::test::ts::stops", None, "file-not-read"),
            ("src/z::test::ts::stops", None, "inspected"),
        ],
    },
    Case {
        what: "an absolute path",
        tool: ("pytest 8.3.2", None),
        files: &[("tests/test_press.py", PY_CLEAN)],
        results: &[
            (
                "test_stops",
                Some("{root}/tests/test_press.py"),
                "inspected",
            ),
            (
                "test_stops[1]",
                Some("{root}/lib/test_press.py"),
                "file-not-read",
            ),
            (
                "test_stops[2]",
                Some("/ci/work/tests/test_press.py"),
                "path-outside-repository",
            ),
            (
                "test_stops[3]",
                Some("C:\\work\\tests\\test_press.py"),
                "path-outside-repository",
            ),
        ],
    },
    Case {
        what: "Playwright: a testDir that is a plain string",
        tool: ("playwright 1.49.0", None),
        files: &[
            (
                "web/playwright.config.ts",
                "export default defineConfig({ testDir: './e2e' });\n",
            ),
            ("web/e2e/a.spec.ts", TS_CLEAN),
            ("web/b.spec.ts", TS_CLEAN),
        ],
        results: &[
            ("a::spec::ts::stops", None, "inspected"),
            ("b::spec::ts::stops", None, "file-not-read"),
        ],
    },
    Case {
        what: "Playwright: a config without testDir",
        tool: ("@playwright/test 1.49.0", None),
        files: &[
            (
                "web/playwright.config.ts",
                "// testDir: './e2e'\nexport default {};\n",
            ),
            ("web/a.spec.ts", TS_CLEAN),
        ],
        results: &[("a::spec::ts::stops", None, "inspected")],
    },
    Case {
        what: "limit, Playwright: a computed testDir is not read",
        tool: ("playwright 1.49.0", None),
        files: &[
            (
                "web/playwright.config.ts",
                "export default { testDir: path.join(__dirname, 'e2e') };\n",
            ),
            ("web/e2e/a.spec.ts", TS_CLEAN),
        ],
        results: &[("a::spec::ts::stops", None, "file-not-read")],
    },
    Case {
        what: "limit, Jest: rootDir is not read",
        tool: ("jest 29.7.0", None),
        files: &[
            ("package.json", "{ \"jest\": { \"rootDir\": \"web\" } }\n"),
            ("web/a.test.js", TS_CLEAN),
        ],
        results: &[("stops", Some("a.test.js"), "file-not-read")],
    },
    // --- The tool decides the languages (AC-37).
    Case {
        what: "FND-005 a CTest name that a web title fits",
        tool: ("ctest 3.28.1", None),
        files: &[
            (
                "CMakeLists.txt",
                "add_test(NAME press.stops COMMAND press)\n",
            ),
            ("a.test.ts", TS_CLEAN),
            ("b.test.ts", "it(`${kind}1`, () => {});\n"),
        ],
        results: &[
            ("press.stops", None, "language-not-read"),
            ("press.guard_opens_1", None, "language-not-read"),
            ("stops", Some("a.test.ts"), "language-not-read"),
        ],
    },
    Case {
        what: "FND-005 the same names under a tool that is not known",
        tool: ("line-runner 1.0.0", None),
        files: &[
            (
                "CMakeLists.txt",
                "add_test(NAME press.stops COMMAND press)\n",
            ),
            ("a.test.ts", TS_CLEAN),
            ("b.test.ts", "it(`${kind}1`, () => {});\n"),
        ],
        results: &[
            ("press.stops", None, "language-not-read"),
            ("press.guard_opens_1", None, "no-test-found"),
            ("b::test::ts::guard 1", None, "inspected"),
        ],
    },
    Case {
        what: "C test tools and their spellings",
        tool: ("/usr/bin/ctest 3.28.1", None),
        files: &[("src/lib.rs", RUST_CLEAN)],
        results: &[("stops", None, "language-not-read")],
    },
    Case {
        what: "GoogleTest",
        tool: ("GoogleTest 1.15.2", None),
        files: &[("src/lib.rs", RUST_CLEAN)],
        results: &[("stops", None, "language-not-read")],
    },
    Case {
        what: "Unity",
        tool: ("Unity 2.6.1", None),
        files: &[("src/lib.rs", RUST_CLEAN)],
        results: &[("stops", None, "language-not-read")],
    },
    Case {
        what: "CppUTest",
        tool: ("CppUTest 4.0", None),
        files: &[("src/lib.rs", RUST_CLEAN)],
        results: &[("stops", None, "language-not-read")],
    },
    Case {
        what: "a known tool matches its own language only",
        tool: ("python3 -m pytest 8.3.2", None),
        files: &[
            ("src/lib.rs", "#[test]\nfn test_stops() {}\n"),
            ("native/press.c", "void test_runs(void) {}\n"),
            ("tests/test_press.py", "def test_runs():\n    pass\n"),
        ],
        results: &[
            ("test_stops", None, "no-test-found"),
            ("test_runs", None, "inspected"),
        ],
    },
    Case {
        what: "FND-006 jest: a Java comment holds the title",
        tool: ("npx jest 29.7.0", None),
        files: &[
            (
                "parse.test.js",
                "describe('parse', () => { it('returns null', () => {}); });\n",
            ),
            (
                "api/Cache.java",
                "/** The cache returns null when empty. */\nclass Cache {}\n",
            ),
        ],
        results: &[("parse returns null", None, "inspected")],
    },
    Case {
        what: "FND-006 the same under a tool that is not known",
        tool: ("web-runner 1.0.0", None),
        files: &[
            (
                "parse.test.js",
                "describe('parse', () => { it('returns null', () => {}); });\n",
            ),
            (
                "api/Cache.java",
                "/** The cache returns null when empty. */\nclass Cache { /* returns null */ }\n",
            ),
            (
                "src/lib.rs",
                "#[test]\nfn stops_at_once() {}\n#[test]\nfn runs_slowly() {}\n",
            ),
            (
                "scripts/ci.sh",
                "cargo test stops_at_once\ncheck \"stops_at_once\"\n",
            ),
            ("docs/notes.txt", "stops_at_once()\n"),
            ("native/press.cpp", "TEST(Press, runs_slowly) {}\n"),
        ],
        results: &[
            ("parse returns null", None, "inspected"),
            ("stops_at_once", None, "inspected"),
            ("runs_slowly", None, "language-not-read"),
        ],
    },
    // --- How a test is registered (AC-36).
    Case {
        what: "FND-007 extended test functions and chained calls",
        tool: ("vitest 3.2.4", None),
        files: &[
            (
                "src/a.test.ts",
                "const myTest = test.extend({ press: 1 });\nconst it = base.extend<Line>({});\n\
                 myTest('uses a fixture', () => {});\nit('has a line', () => {});\n\
                 it.skipIf(slow).each([1])('skips then each %i', () => { Guard.mock(); });\n",
            ),
            (
                "src/b.test.ts",
                "import { lineTest } from './line';\nlineTest('is shared', () => {});\n",
            ),
            ("src/line.ts", "export const lineTest = test.extend({});\n"),
        ],
        results: &[
            ("src/a::test::ts::uses a fixture", None, "inspected"),
            ("src/a::test::ts::has a line", None, "inspected"),
            ("src/a::test::ts::skips then each 1", None, "mock"),
            ("src/b::test::ts::is shared", None, "inspected"),
        ],
    },
    Case {
        what: "a title that the source does not show",
        tool: ("vitest 3.2.4", None),
        files: &[(
            "src/a.test.ts",
            "it.each(rows)('%s', () => {});\nit(NAME, () => {});\n",
        )],
        results: &[
            ("src/a::test::ts::guard opens", None, "inspected"),
            ("guard opens", None, "no-test-found"),
        ],
    },
    Case {
        what: "limit, pytest: a method that a class inherits",
        tool: ("pytest 8.3.2", None),
        files: &[(
            "test_press.py",
            "class Common:\n    def test_stops(self):\n        pass\n\n\
             class TestPress(Common):\n    pass\n",
        )],
        results: &[("TestPress.test_stops", None, "no-test-found")],
    },
    Case {
        what: "limit, cargo: a test that a macro names",
        tool: ("cargo-nextest 0.9.100", None),
        files: &[
            ("Cargo.toml", CARGO),
            (
                "src/lib.rs",
                "macro_rules! t { ($n:ident) => { #[test] fn $n() {} } }\nt!(stops);\n",
            ),
        ],
        results: &[("press-line::stops", None, "no-test-found")],
    },
    // --- Results that are not results of test functions (AC-41).
    Case {
        what: "SR-005 FND-001 static analysis",
        tool: ("cargo 1.93.0", Some("Static")),
        files: &[],
        results: &[("make lint", None, "exempt")],
    },
    Case {
        what: "SR-005 FND-001 a compile check",
        tool: ("cargo 1.93.0", Some("Compile")),
        files: &[],
        results: &[("make build", None, "exempt")],
    },
    Case {
        what: "SR-005 FND-001 a proof harness, by its tool",
        tool: ("cargo-kani 0.55.0", Some("Property")),
        files: &[("src/proofs.rs", "#[kani::proof]\nfn never_overflows() {}\n")],
        results: &[("proofs::never_overflows", None, "exempt")],
    },
    Case {
        what: "a C test run is not exempt by its kind",
        tool: ("ctest 3.28.1", Some("Static")),
        files: &[],
        results: &[("press.stops", None, "language-not-read")],
    },
    Case {
        what: "a Python test run is not exempt by its kind",
        tool: ("pytest 8.3.2", Some("Eval")),
        files: &[("test_press.py", PY_MOCK)],
        results: &[("test_stops", None, "mock")],
    },
];

fn inspected(case: &Case) -> (tempfile::TempDir, MockInspection) {
    let repo = tempfile::tempdir().unwrap();
    for (path, text) in case.files {
        let path = repo.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let root = repo.path().canonicalize().unwrap();
    let entries = case.results.iter().map(|(symbol, path, _)| RunEntry {
        path: path.map(|path| path.replace("{root}", root.to_str().unwrap())),
        ..RunEntry::new(*symbol, Outcome::Pass)
    });
    let run = RunRecord {
        schema_version: STORE_SCHEMA_VERSION,
        suite: SuiteId::new("press"),
        tool: case.tool.0.to_owned(),
        evidence_kind: case.tool.1.map(str::to_owned),
        timestamp: "2026-12-22T00:00:00Z".to_owned(),
        entries: entries.collect(),
    };
    let mut store = DiskEvidence::new(repo.path());
    write_run(&mut store, &run).unwrap();
    let found = inspect_mocks(&store, &SuiteId::new("press")).unwrap();
    (repo, found)
}

/// The state of one result. A stand-in that the auditor would report for a test
/// that was not inspected is an error, and reads as one.
fn state(case: &Case, found: &MockInspection, symbol: &str) -> String {
    let is_result = |symbol: &SymbolId| {
        case.results
            .iter()
            .any(|(name, ..)| symbol.as_str() == *name)
    };
    let accuses = found.injections.iter().any(|injection| {
        injection.symbol.as_str() == symbol
            || (!is_result(&injection.symbol)
                && same_test_symbol(symbol, injection.symbol.as_str()))
    });
    let missed = found.tests.not_inspected.iter();
    let reason = missed
        .filter(|test| test.symbol.as_str() == symbol)
        .map(|test| serde_json::to_value(test.reason).unwrap())
        .find_map(|reason| reason.as_str().map(str::to_owned));
    let is_inspected = found
        .tests
        .inspected
        .iter()
        .any(|test| test.as_str() == symbol);
    match (reason, is_inspected, accuses) {
        (Some(reason), false, false) => reason,
        (None, true, true) => "mock".to_owned(),
        (None, true, false) => "inspected".to_owned(),
        (None, false, false) => "exempt".to_owned(),
        other => format!("{other:?}"),
    }
}

#[trace(
    "FR-032-AC-36",
    "FR-032-AC-37",
    "FR-032-AC-41",
    "FR-032-AC-43",
    "FR-032-AC-44",
    "FR-032-AC-45",
    "FR-032-AC-46",
    "FR-032-AC-47",
    "FR-032-AC-48"
)]
#[test]
fn each_result_has_the_state_the_table_gives_it() {
    let mut wrong = Vec::new();
    for case in CASES {
        let (_repo, found) = inspected(case);
        for (symbol, path, expected) in case.results {
            let actual = state(case, &found, symbol);
            let row = format!(
                "{} | {} | {symbol} | {} | {expected} | {actual}",
                case.what,
                case.tool.0,
                path.unwrap_or("-")
            );
            println!("{row}");
            if actual != *expected {
                wrong.push(row);
            }
        }
    }
    assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
}
