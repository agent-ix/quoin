// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin policy-analysis generate` and the evidence of its answers
//! (FR-275, FR-276), and the report that joins them with access (FR-279).
//!
//! The Security record types come from a fixture module, never from the modules
//! installed on the host.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures deliberately panic to report a failed command contract"
)]

mod access;
mod evidence;
mod generate;
mod kept_run;
mod real_runner;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const POLICY: &str = "spec/AUTH-POLICY-clinic.md";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/policy-analysis")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("fixture directory");
    for entry in fs::read_dir(from).expect("fixture directory reads") {
        let entry = entry.expect("fixture entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("fixture file copies");
        }
    }
}

/// Every file below `root`, by relative path.
fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).expect("directory reads") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                let name = path.strip_prefix(root).expect("below the root");
                files.insert(
                    name.to_string_lossy().replace('\\', "/"),
                    fs::read(&path).expect("file reads"),
                );
            }
        }
    }
    files
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A private copy of the clinic repository: clinicians may view patient
/// records, and billing may not.
struct Clinic {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    /// Where the module set is read from.
    modules: PathBuf,
}

impl Clinic {
    fn new() -> Self {
        let repo = tempfile::tempdir().expect("repository fixture");
        copy_tree(&fixtures().join("repository"), repo.path());
        let clinic = Self {
            repo,
            home: tempfile::tempdir().expect("isolated home"),
            modules: fixtures().join("modules"),
        };
        fs::create_dir(clinic.path(".git")).expect("git directory");
        crate::suite_registry::declare_suites(clinic.repo.path(), &["SUITE-AUTHZ", "SUITE-OTHER"]);
        clinic.write(
            ".git/config",
            "[remote \"origin\"]\n\turl = https://github.com/example-org/clinic.git\n",
        );
        clinic
    }

    fn path(&self, path: &str) -> PathBuf {
        self.repo.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.path(path), text).expect("fixture file");
    }

    fn record(&self, id: &str, kind: &str, fields: &str) {
        self.write(
            &format!("spec/{id}.md"),
            &format!(
                "---\nid: {id}\ntitle: {id}\ntype: {kind}\nobject: {kind}\n{fields}---\n\n# {id}\n"
            ),
        );
    }

    fn edit(&self, path: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.path(path)).expect("fixture file");
        assert!(text.contains(from), "{path} has no {from:?}");
        self.write(path, &text.replacen(from, to, 1));
    }

    /// Add a role to the records and to the policy mapping.
    fn role(&self, name: &str, fields: &str) {
        self.record(&format!("ROLE-{name}"), "role", fields);
        self.edit(
            POLICY,
            "  roles:\n",
            &format!("  roles:\n    ROLE-{name}: ClinicApp::Role::\"{name}\"\n"),
        );
    }

    fn quoin(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .current_dir(self.repo.path())
            .env("HOME", self.home.path())
            .env("IX_HOME", self.home.path())
            .env("IX_FILAMENT_MODULES_PATH", &self.modules)
            .env_remove("IX_SCHEMA_PATH")
            .env_remove("QUOIN_MODULE_PATHS");
        command
    }

    fn run(&self, policy: &str, output: &str, watched: &[&str]) -> Output {
        let mut command = self.quoin();
        command.args(["policy-analysis", "generate", "--policy-record", policy]);
        command.args(["--output-dir", output]);
        for category in watched {
            command.args(["--watch", category]);
        }
        command.output().expect("quoin runs")
    }

    /// Generate into `output` and return the question set.
    fn generate(&self, output: &str, watched: &[&str]) -> Value {
        let result = self.run(POLICY, output, watched);
        assert_eq!(result.status.code(), Some(0), "{}", stderr(&result));
        let set: Value = serde_json::from_slice(
            &fs::read(self.path(output).join("question-set.json")).expect("the question set"),
        )
        .expect("question set JSON");
        let count = set["questions"].as_array().expect("questions").len();
        assert_eq!(
            stdout(&result),
            format!(
                "question_set=question-set.json status={} questions={count} generated_policy_files={count}\n",
                if count == 0 { "no_work" } else { "ready" }
            )
        );
        set
    }

    /// Generate into `output` and return what stderr says was left out: the code
    /// and the asset or role.
    fn notices(&self, output: &str, watched: &[&str]) -> Vec<(String, String)> {
        self.generate(output, watched);
        let result = self.run(POLICY, &format!("{output}-again"), watched);
        let text = stderr(&result);
        if text.is_empty() {
            return Vec::new();
        }
        let diagnostics: Vec<Value> = serde_json::from_str(&text).expect("one JSON list");
        let member = |value: &Value| value.as_str().expect("text").to_owned();
        diagnostics
            .iter()
            .map(|notice| {
                let context = &notice["context"];
                let record = context.get("asset").unwrap_or(&context["role"]);
                (member(&notice["code"]), member(record))
            })
            .collect()
    }

    /// Assert that generation is refused with this code, field and value, and
    /// that it leaves nothing behind.
    fn refuses(&self, code: &str, field: &str, value: &str) {
        self.refuses_run(POLICY, "out/questions", (code, field, value));
        assert!(!self.path("out/questions").exists());
        if let Ok(mut left) = fs::read_dir(self.path("out")) {
            assert!(left.next().is_none(), "a staging directory is left");
        }
    }

    fn refuses_run(&self, policy: &str, output: &str, (code, field, value): (&str, &str, &str)) {
        self.refuses_watch(policy, output, &[], (code, field, value));
    }

    fn refuses_watch(
        &self,
        policy: &str,
        output: &str,
        watched: &[&str],
        (code, field, value): (&str, &str, &str),
    ) -> String {
        let result = self.run(policy, output, watched);
        let diagnostics = stderr(&result);
        assert_ne!(result.status.code(), Some(0), "{code}");
        assert_eq!(stdout(&result), "", "{code}");
        let parsed: Value = serde_json::from_str(&diagnostics).expect("one JSON diagnostic list");
        let context = &parsed[0]["context"];
        assert_eq!(context["refusal"], code, "{diagnostics}");
        assert_eq!(context["field"], field, "{diagnostics}");
        assert_eq!(context["value"], value, "{diagnostics}");
        diagnostics
    }
}

fn ids(set: &Value) -> Vec<&str> {
    set["questions"]
        .as_array()
        .expect("questions")
        .iter()
        .filter_map(|question| question["id"].as_str())
        .collect()
}
