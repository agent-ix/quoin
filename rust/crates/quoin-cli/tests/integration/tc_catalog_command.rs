// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native command-path coverage for the retained catalog fixture.

#![allow(
    clippy::expect_used,
    reason = "test assertions deliberately panic to report a failed command contract"
)]

use ix_trace_rs::trace;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");

fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let destination = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else {
            fs::copy(entry.path(), destination)?;
        }
    }
    Ok(())
}

fn retained_home() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/retained-catalog/ix-home")
}

/// A real, on-disk semantic contract root for `QUOIN_SEMANTIC_ROOT`, so these
/// tests exercise the override path deliberately rather than always falling
/// through to the binary's own per-`IX_HOME` auto-materialization. Built once
/// per test process from the same embedded bytes `quoin-semantic`'s `build.rs`
/// compiles in (PLAT-887 de-vendoring) -- not read from a source-tree
/// `src/semantic`, which no longer exists.
fn semantic_root() -> &'static Path {
    static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!(
            "quoin-cli-tc-catalog-semantic-{}",
            std::process::id()
        ));
        quoin_semantic::materialize_embedded_contract(&root)
            .expect("the embedded semantic contract materializes");
        root
    })
}

fn invoke(home: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(arguments)
        .env("IX_HOME", home)
        .env("QUOIN_SEMANTIC_ROOT", semantic_root());
    command.output().expect("the native quoin binary runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("the native shell emits UTF-8")
}

/// The frozen catalog fixture is copied before invocation because catalog access
/// reconciles defaults. The native command must retain the old shell's JSON
/// and human listing shapes without mutating migration evidence in place. This
/// fixture is copied before invocation, so its contract is the listed modules
/// with no artifact entries.
#[trace("FR-102-AC-1")]
#[test]
fn tc_1650_catalog_list_replays_the_retained_fixture_in_json_and_human_forms() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    copy_tree(&retained_home(), &home).expect("retained fixture is copied");

    let json = invoke(&home, &["catalog", "list", "--json"]);
    assert!(json.status.success(), "stderr: {}", text(&json.stderr));
    assert_eq!(json.stderr.len(), 0);
    let catalog: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("catalog JSON is emitted");
    let modules = catalog
        .get("modules")
        .and_then(serde_json::Value::as_array)
        .expect("catalog JSON names its modules");
    assert_eq!(modules.len(), 10, "all complete fixture modules are listed");
    assert!(
        catalog
            .get("entries")
            .and_then(serde_json::Value::as_array)
            .is_some_and(Vec::is_empty),
        "minimal manifests declare no artifact or object entries"
    );

    let human = invoke(&home, &["catalog", "list"]);
    assert!(human.status.success(), "stderr: {}", text(&human.stderr));
    assert_eq!(human.stderr.len(), 0);
    assert!(
        text(&human.stdout).contains("engineering-assurance@unknown"),
        "human listing includes the complete fixture modules"
    );
}

/// Install the default set into the empty `home`, as a user does, and return
/// its `.ix`. Network: the modules come from their repositories.
pub(crate) fn install_defaults(home: &Path) -> PathBuf {
    fs::create_dir_all(home).expect("clean home is created");
    let ix_home = home.join(".ix");
    let installed = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["module", "ensure-defaults"])
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .current_dir(home)
        .output()
        .expect("the native binary installs the pinned default modules");
    assert_eq!(
        installed.status.code(),
        Some(0),
        "{}",
        text(&installed.stderr)
    );
    ix_home
}

/// The files below `directory` whose name ends in `suffix`, sorted.
fn files_below(directory: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).into_iter().flatten() {
        let path = entry.expect("module directory entry").path();
        if path.is_dir() {
            found.extend(files_below(&path, suffix));
        } else if path.to_string_lossy().ends_with(suffix) {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// What Quire refuses in the document at `path`, as `quire validate` does.
pub(crate) fn document_errors(registry: &quire_rs::Registry, path: &Path) -> Vec<String> {
    let document = fs::read_to_string(path).expect("document is read");
    text_errors(registry, &document)
}

fn text_errors(registry: &quire_rs::Registry, document: &str) -> Vec<String> {
    let parsed = quire_rs::parse_document(document);
    let Some(name) = quire_rs::concept_type(&parsed) else {
        return vec!["it has no `type`".to_owned()];
    };
    let Some(archetype) = registry.archetype(name) else {
        return vec![format!("unknown type {name}")];
    };
    quire_rs::validate_document_in_registry(registry, archetype, document)
        .errors
        .into_iter()
        .map(|error| error.message)
        .collect()
}

/// Whether a frontmatter value states nothing: an empty string, or a list or
/// map that holds only such values.
fn is_blank(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::String(text) => text.is_empty(),
        Value::Array(items) => !items.is_empty() && items.iter().all(is_blank),
        Value::Object(map) => !map.is_empty() && map.values().all(is_blank),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Put a value in each empty string below `value`, which stands at `key`.
fn fill(key: &str, value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::String(text) => {
            let filled = match key {
                _ if key.ends_with("_on") || key.ends_with("_as_of") => "2026-01-01",
                "applicability" => "applicable",
                "action" => "undecided",
                _ => "ix://agent-ix/quoin/FILL-001",
            };
            filled.clone_into(text);
        }
        Value::Array(items) => items.iter_mut().for_each(|item| fill(key, item)),
        Value::Object(map) => map.iter_mut().for_each(|(key, item)| fill(key, item)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// `document` with its values filled in, when it is a blank form (FR-016-AC-7).
fn filled_blank_form(document: &str) -> Option<String> {
    let mut frontmatter = quire_rs::parse_document(document).frontmatter?;
    let mut values: Vec<_> = frontmatter
        .iter_mut()
        .filter(|(key, _)| !["id", "title", "type", "object"].contains(&key.as_str()))
        .collect();
    if values.is_empty() || !values.iter().all(|(_, value)| is_blank(value)) {
        return None;
    }
    for (key, value) in &mut values {
        fill(key, value);
    }
    let (_, body) = document.split_once("\n---\n")?;
    let frontmatter = serde_json::to_string_pretty(&frontmatter).expect("frontmatter is JSON");
    Some(format!("---\n{frontmatter}\n---\n{body}"))
}

/// What is wrong with a template or skeleton: a blank form is refused as it
/// ships and accepted once filled in; any other is accepted as it ships.
fn form_errors(registry: &quire_rs::Registry, path: &Path) -> Vec<String> {
    let document = fs::read_to_string(path).expect("form is read");
    let Some(filled) = filled_blank_form(&document) else {
        return text_errors(registry, &document);
    };
    if text_errors(registry, &document).is_empty() {
        return vec!["a blank form is accepted".to_owned()];
    }
    text_errors(registry, &filled)
        .into_iter()
        .map(|error| format!("filled in: {error}"))
        .collect()
}

/// What the data schema of its type refuses in a `<Type>.record.json`.
fn record_errors(registry: &quire_rs::Registry, path: &Path) -> Vec<String> {
    let name = path.file_name().expect("record name").to_string_lossy();
    let name = name.trim_end_matches(".record.json");
    let schema = registry
        .archetype(name)
        .and_then(|archetype| archetype.data_validator.as_ref());
    let Some(schema) = schema else {
        return vec![format!("type {name} has no data schema")];
    };
    let record = fs::read(path).expect("example record is read");
    let record = serde_json::from_slice(&record).expect("example record is JSON");
    schema
        .iter_errors(&record)
        .map(|error| error.to_string())
        .collect()
}

/// Only a form whose every value is empty is a blank form; one value filled in
/// makes it a document that has to validate.
#[trace("FR-016-AC-7")]
#[test]
fn a_form_is_blank_only_when_every_value_is_empty() {
    let form = |values: &str| {
        filled_blank_form(&format!(
            "---\nid: X-1\ntitle: T\ntype: t\nobject: t\n{values}---\n# T\n"
        ))
    };
    let filled = form("on_hold: \"\"\nassets:\n  - \"\"\nactions:\n  - due_on: \"\"\n")
        .expect("a blank form");
    let filled = quire_rs::parse_document(&filled)
        .frontmatter
        .expect("frontmatter");
    assert_eq!(
        filled.get("assets"),
        Some(&serde_json::json!(["ix://agent-ix/quoin/FILL-001"]))
    );
    assert_eq!(
        filled.get("actions"),
        Some(&serde_json::json!([{ "due_on": "2026-01-01" }]))
    );
    assert_eq!(form(""), None, "no value to fill in");
    assert_eq!(form("unit: U-1\npatch: \"\"\n"), None);
    assert_eq!(form("assets:\n  - A-1\n  - \"\"\n"), None);
    assert_eq!(form("assets: []\n"), None);
}

/// The defaults must work together: every example that a default module ships
/// is valid beside the other installed defaults, and every blank form is not.
#[trace("FR-016-AC-7")]
#[test]
fn every_default_module_accepts_its_own_examples() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let modules = install_defaults(&scratch.path().join("home")).join("filament/modules");
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(DEFAULT_MODULES)
        .expect("default manifest is read");
    let roots: Vec<PathBuf> = manifest
        .enabled_entries()
        .map(|entry| modules.join(entry.name.as_str()))
        .collect();
    let paths: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    let registry = quire_rs::Registry::load_module_set(&paths).expect("default modules load");
    assert!(registry.failures().is_empty(), "{:?}", registry.failures());

    let mut refused = Vec::new();
    for root in &roots {
        let module = root.file_name().expect("module name").to_string_lossy();
        let folders = ["templates", "skeletons", "examples"].map(|folder| root.join(folder));
        let below = |suffix| folders.iter().flat_map(move |at| files_below(at, suffix));
        let documents: Vec<_> = below(".md").collect();
        let records: Vec<_> = below(".record.json").collect();
        println!(
            "{module}: {} documents, {} records",
            documents.len(),
            records.len()
        );
        if documents.is_empty() {
            refused.push(format!("{module}: it ships no example document"));
        }
        let documents = documents.iter().map(|path| {
            let errors = if path.starts_with(root.join("examples")) {
                document_errors(&registry, path)
            } else {
                form_errors(&registry, path)
            };
            (path, errors)
        });
        let records = records
            .iter()
            .map(|path| (path, record_errors(&registry, path)));
        for (path, errors) in documents.chain(records) {
            let path = path.strip_prefix(&modules).expect("a path in the module");
            refused.extend(
                errors
                    .iter()
                    .map(|error| format!("{}: {error}", path.display())),
            );
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// A released Quoin default set must install into an empty home and validate
/// as one catalog with separate artifact and object namespaces.
#[trace("FR-099-AC-12")]
#[test]
fn tc_1822_clean_home_default_modules_pass_catalog_validation() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let home = scratch.path().join("home");
    let ix_home = install_defaults(&home);

    let validated = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["catalog", "validate", "--json", "--no-project-config"])
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("IX_HOME", &ix_home)
        .env_remove("QUOIN_MODULE_PATHS")
        .current_dir(&home)
        .output()
        .expect("the native binary validates the clean default catalog");
    assert_eq!(
        validated.status.code(),
        Some(0),
        "{}",
        text(&validated.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_slice(&validated.stdout).expect("catalog validation emits JSON");
    assert_eq!(report.get("modules"), Some(&serde_json::json!(9)));
    assert_eq!(report.get("ok"), Some(&serde_json::json!(true)));
    assert_eq!(report.get("duplicates"), Some(&serde_json::json!([])));
}

/// Write `files`, each a repository path and its text, below `repo`.
fn write_tree(repo: &Path, files: &[(&str, &str)]) {
    for (path, source) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().expect("fixture folder")).expect("folder is created");
        fs::write(path, source).expect("fixture is written");
    }
}

/// Run the binary in the repository `repo` of `scratch`, with the default modules of
/// `ix_home`.
fn invoke_in(scratch: &Path, ix_home: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(arguments)
        .env("IX_HOME", ix_home)
        .env("GIT_CEILING_DIRECTORIES", scratch)
        .env_remove("QUOIN_MODULE_PATHS")
        .current_dir(scratch.join("repo"))
        .output()
        .expect("the native binary runs")
}

/// The standard output of a run that succeeds.
fn shown(scratch: &Path, ix_home: &Path, arguments: &[&str]) -> String {
    let output = invoke_in(scratch, ix_home, arguments);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    text(&output.stdout)
}

/// Record a `JUnit` report that writes the class and the method apart: the run binds the
/// first criterion by the test's tag, so the record exits 0 without a warning, although no
/// entry states a trace id itself (FR-030-AC-33).
fn assert_junit_binds(scratch: &Path, ix_home: &Path, tool: &str, report: &str) {
    let results = scratch.join("junit.xml");
    fs::write(&results, report).expect("report is written");
    crate::suite_registry::declare_suites(&scratch.join("repo"), &["SUITE-1"]);
    let results = results.to_str().expect("a UTF-8 path");
    let recorded = invoke_in(
        scratch,
        ix_home,
        &[
            "evidence",
            "record",
            "--suite",
            "SUITE-1",
            "--adapter",
            "junit",
            "--tool",
            tool,
            "--results",
            results,
        ],
    );
    let warned = text(&recorded.stderr);
    assert_eq!(recorded.status.code(), Some(0), "{warned}");
    assert!(!warned.contains("no entry carries a trace id"), "{warned}");

    let matrix: serde_json::Value =
        serde_json::from_str(&shown(scratch, ix_home, &["matrix", "--json"]))
            .expect("the matrix is JSON");
    // The status stays `undischarged`: `inspect-mocks` cannot read these languages.
    let criterion = "/requirements/0/criteria/0";
    let passes = format!("{criterion}/evidence_detail/bindings/0/run/outcomes/pass");
    assert_eq!(
        matrix.pointer(&passes),
        Some(&serde_json::json!(1)),
        "{matrix}"
    );
    let status = matrix.pointer(&format!("{criterion}/evidence_status"));
    assert_eq!(status, Some(&serde_json::json!("undischarged")), "{matrix}");
}

/// What the guide shows works on a default install: a marked C function and C++
/// method are the code of the criterion, a marked C test and C++ test are its
/// tests, and a comment that names an id is neither.
#[trace("FR-115-AC-39", "FR-033-AC-38")]
#[test]
fn the_default_modules_name_marked_c_and_cpp_code_and_tests() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let ix_home = install_defaults(&scratch.path().join("home"));
    let repo = scratch.path().join("repo");
    write_tree(
        &repo,
        &[
            (
                "spec/functional/FR-001-pump.md",
                "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | FR-001-AC-1 | The pump stops. | Test |\n\
             | FR-001-AC-2 | The pump starts. | Test |\n",
            ),
            (
                "src/pump.c",
                "IX_IMPLEMENTS(\"FR-001-AC-1\");\nint pump_stop(void) { return 0; }\n",
            ),
            (
                "src/pump.cpp",
                "class Pump {\n public:\n  IX_IMPLEMENTS(\"FR-001-AC-1\");\n  void stop() {}\n};\n",
            ),
            (
                "tests/test_pump.c",
                "#include \"unity.h\"\n\n\
             IX_TRACE(\"FR-001-AC-1\", \"TC-1\");\n\
             void test_stops(void) { TEST_ASSERT_EQUAL(0, 0); }\n\n\
             // trace: FR-001-AC-2\n\
             void test_starts(void) { TEST_ASSERT_EQUAL(0, 0); }\n\n\
             int main(void) {\n    UNITY_BEGIN();\n    RUN_TEST(test_stops);\n    \
             RUN_TEST(test_starts);\n    return UNITY_END();\n}\n",
            ),
            (
                "tests/pump_test.cpp",
                "#include <gtest/gtest.h>\n\n\
             IX_TRACE(\"FR-001-AC-1\", \"TC-2\");\n\
             TEST(Pump, Stops) { EXPECT_EQ(1, 1); }\n\n\
             // IX_TRACE(\"FR-001-AC-2\", \"TC-3\");\n\
             TEST(Pump, Starts) { EXPECT_EQ(1, 1); }\n",
            ),
            (
                "src/note.c",
                "// implements: FR-001-AC-2\nint note(void) { return 0; }\n",
            ),
        ],
    );
    let matrix = |arguments: &[&str]| shown(scratch.path(), &ix_home, arguments);
    let shown = matrix(&["matrix"]);
    let code = "\nCode:\n\n\
        - FR-001-AC-1: src/pump.c (pump_stop)\n\
        - FR-001-AC-1: src/pump.cpp (Pump.stop)\n\n";
    assert!(shown.contains(code), "{shown}");

    let report: serde_json::Value =
        serde_json::from_str(&matrix(&["matrix", "--json"])).expect("the matrix is JSON");
    let tests: Vec<(&str, Vec<&str>)> = report
        .pointer("/requirements/0/criteria")
        .and_then(|criteria| criteria.as_array())
        .expect("criteria")
        .iter()
        .map(|criterion| {
            let mut paths: Vec<&str> = criterion["binders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|binder| binder["path"].as_str())
                .collect();
            paths.sort_unstable();
            (criterion["id"].as_str().expect("id"), paths)
        })
        .collect();
    assert_eq!(
        tests,
        [
            (
                "FR-001-AC-1",
                vec!["tests/pump_test.cpp", "tests/test_pump.c"]
            ),
            ("FR-001-AC-2", vec![]),
        ]
    );
    assert_junit_binds(
        scratch.path(),
        &ix_home,
        "googletest 1.15.2",
        r#"<testsuite><testcase classname="Pump" name="Stops"/></testsuite>"#,
    );
}

/// What the guide shows for C# works on a default install: a marked type and
/// method are the code of the criterion, a marked test is its test, and a
/// comment that names an id is neither.
#[trace("FR-115-AC-40", "FR-033-AC-38")]
#[test]
fn the_default_modules_name_marked_csharp_code_and_tests() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let ix_home = install_defaults(&scratch.path().join("home"));
    let repo = scratch.path().join("repo");
    write_tree(
        &repo,
        &[
            (
                "spec/functional/FR-001-pump.md",
                "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | FR-001-AC-1 | The pump stops. | Test |\n\
             | FR-001-AC-2 | The pump starts. | Test |\n",
            ),
            (
                "src/Pump.cs",
                "namespace Plant;\n\n\
             [Implements(\"FR-001-AC-1\")]\n\
             public sealed class Pump\n{\n    \
             [Implements(\"FR-001-AC-1\")]\n    public void Stop() { }\n\n    \
             // [Implements(\"FR-001-AC-2\")]\n    public void Start() { }\n}\n",
            ),
            (
                "tests/PumpTests.cs",
                "namespace Plant;\n\n\
             public class PumpTests\n{\n    \
             [Fact, Trace(\"FR-001-AC-1\", \"TC-1\")]\n    public void Stops() { }\n\n    \
             // [Trace(\"FR-001-AC-2\")]\n    [Fact]\n    public void Starts() { }\n}\n",
            ),
        ],
    );
    let matrix = |arguments: &[&str]| shown(scratch.path(), &ix_home, arguments);
    let shown = matrix(&["matrix"]);
    let code = "\nCode:\n\n- FR-001-AC-1: src/Pump.cs (Plant.Pump, Plant.Pump.Stop)\n\n";
    assert!(shown.contains(code), "{shown}");

    let report: serde_json::Value =
        serde_json::from_str(&matrix(&["matrix", "--json"])).expect("the matrix is JSON");
    let tests: Vec<(&str, Vec<&str>)> = report
        .pointer("/requirements/0/criteria")
        .and_then(|criteria| criteria.as_array())
        .expect("criteria")
        .iter()
        .map(|criterion| {
            let paths: Vec<&str> = criterion["binders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|binder| binder["path"].as_str())
                .collect();
            (criterion["id"].as_str().expect("id"), paths)
        })
        .collect();
    assert_eq!(
        tests,
        [
            ("FR-001-AC-1", vec!["tests/PumpTests.cs"]),
            ("FR-001-AC-2", vec![]),
        ]
    );
    assert_junit_binds(
        scratch.path(),
        &ix_home,
        "xunit 2.9.3",
        r#"<testsuite><testcase classname="Plant.PumpTests" name="Stops"/></testsuite>"#,
    );
}

/// What the guide shows for Java works on a default install: a marked type and
/// method are the code of the criterion, a marked test is its test, and a
/// comment that names an id is neither.
#[trace("FR-115-AC-41", "FR-033-AC-38")]
#[test]
fn the_default_modules_name_marked_java_code_and_tests() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let ix_home = install_defaults(&scratch.path().join("home"));
    let repo = scratch.path().join("repo");
    write_tree(
        &repo,
        &[
            (
                "spec/functional/FR-001-pump.md",
                "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | FR-001-AC-1 | The pump stops. | Test |\n\
             | FR-001-AC-2 | The pump starts. | Test |\n",
            ),
            (
                "src/main/java/plant/Pump.java",
                "package plant;\n\n\
             import io.github.agentix.trace.Implements;\n\n\
             @Implements(\"FR-001-AC-1\")\n\
             public final class Pump {\n    \
             @Implements({\"FR-001-AC-1\"})\n    public void stop() { }\n\n    \
             // @Implements(\"FR-001-AC-2\")\n    public void start() { }\n}\n",
            ),
            (
                "src/test/java/plant/PumpTest.java",
                "package plant;\n\n\
             import io.github.agentix.trace.Trace;\n\
             import org.junit.jupiter.api.Test;\n\n\
             class PumpTest {\n    \
             @Test\n    @Trace({\"FR-001-AC-1\", \"TC-1\"})\n    void stops() { }\n\n    \
             // @Trace(\"FR-001-AC-2\")\n    @Test\n    void starts() { }\n}\n",
            ),
        ],
    );
    let matrix = |arguments: &[&str]| shown(scratch.path(), &ix_home, arguments);
    let shown = matrix(&["matrix"]);
    let code = "\nCode:\n\n\
        - FR-001-AC-1: src/main/java/plant/Pump.java (plant.Pump, plant.Pump.stop)\n\n";
    assert!(shown.contains(code), "{shown}");

    let report: serde_json::Value =
        serde_json::from_str(&matrix(&["matrix", "--json"])).expect("the matrix is JSON");
    let tests: Vec<(&str, Vec<&str>)> = report
        .pointer("/requirements/0/criteria")
        .and_then(|criteria| criteria.as_array())
        .expect("criteria")
        .iter()
        .map(|criterion| {
            let paths: Vec<&str> = criterion["binders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|binder| binder["path"].as_str())
                .collect();
            (criterion["id"].as_str().expect("id"), paths)
        })
        .collect();
    assert_eq!(
        tests,
        [
            ("FR-001-AC-1", vec!["src/test/java/plant/PumpTest.java"]),
            ("FR-001-AC-2", vec![]),
        ]
    );
    assert_junit_binds(
        scratch.path(),
        &ix_home,
        "surefire 3.5.3",
        r#"<testsuite><testcase classname="plant.PumpTest" name="stops"/></testsuite>"#,
    );
}

/// What the guide shows for Go works on a default install: a marked type and
/// method are the code of the criterion, a test that names it is its test, and a
/// comment that names an id is neither.
#[trace("FR-115-AC-42", "FR-033-AC-39")]
#[test]
fn the_default_modules_name_marked_go_code_and_tests() {
    let scratch = tempfile::tempdir().expect("clean-home fixture is created");
    let ix_home = install_defaults(&scratch.path().join("home"));
    let repo = scratch.path().join("repo");
    write_tree(
        &repo,
        &[
            (
                "spec/functional/FR-001-pump.md",
                "---\nid: FR-001\ntitle: Pump\ntype: FR\n---\n\n# FR-001: Pump\n\n\
             ## Acceptance Criteria\n\n\
             | ID | Criteria | Verification |\n| --- | --- | --- |\n\
             | FR-001-AC-1 | The pump stops. | Test |\n\
             | FR-001-AC-2 | The pump starts. | Test |\n",
            ),
            (
                "pump/pump.go",
                "package pump\n\n\
             //ix:implements FR-001-AC-1\ntype Pump struct{}\n\n\
             //ix:implements FR-001-AC-1\nfunc (p *Pump) Stop() {}\n\n\
             // FR-001-AC-2\nfunc (p *Pump) Start() {}\n",
            ),
            (
                "pump/pump_test.go",
                "package pump\n\n\
             import (\n\t\"testing\"\n\n\tixtrace \"github.com/agent-ix/ix-trace-go\"\n)\n\n\
             func TestStops(t *testing.T) {\n\tixtrace.Verifies(t, \"FR-001-AC-1\")\n}\n\n\
             // ixtrace.Verifies(t, \"FR-001-AC-2\")\nfunc TestStarts(t *testing.T) {}\n",
            ),
        ],
    );
    let matrix = |arguments: &[&str]| shown(scratch.path(), &ix_home, arguments);
    let shown = matrix(&["matrix"]);
    let code = "\nCode:\n\n\
        - FR-001-AC-1: pump/pump.go (Pump, Pump.Stop)\n\n";
    assert!(shown.contains(code), "{shown}");

    let report: serde_json::Value =
        serde_json::from_str(&matrix(&["matrix", "--json"])).expect("the matrix is JSON");
    let tests: Vec<(&str, Vec<&str>)> = report
        .pointer("/requirements/0/criteria")
        .and_then(|criteria| criteria.as_array())
        .expect("criteria")
        .iter()
        .map(|criterion| {
            let paths: Vec<&str> = criterion["binders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|binder| binder["path"].as_str())
                .collect();
            (criterion["id"].as_str().expect("id"), paths)
        })
        .collect();
    assert_eq!(
        tests,
        [
            ("FR-001-AC-1", vec!["pump/pump_test.go"]),
            ("FR-001-AC-2", vec![]),
        ]
    );
    assert_junit_binds(
        scratch.path(),
        &ix_home,
        "gotestsum 1.13.0",
        r#"<testsuite><testcase classname="example.com/pump" name="TestStops"/></testsuite>"#,
    );
}

/// Bare `quoin catalog` (and `quoin catalog --json`) defaults to `list` and
/// must not panic on the group-level `--json` flag (PLAT-1167).
#[trace("FR-099", "FR-102")]
#[test]
fn plat_1167_bare_catalog_defaults_to_list_without_panicking() {
    let scratch = tempfile::tempdir().expect("scratch directory is created");
    let home = scratch.path().join("ix-home");
    copy_tree(&retained_home(), &home).expect("retained fixture is copied");

    let human = invoke(&home, &["catalog"]);
    assert!(human.status.success(), "stderr: {}", text(&human.stderr));
    assert_eq!(human.stderr.len(), 0);

    let json = invoke(&home, &["catalog", "--json"]);
    assert!(json.status.success(), "stderr: {}", text(&json.stderr));
    let catalog: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("catalog JSON is emitted");
    assert!(catalog.get("modules").is_some());
}
