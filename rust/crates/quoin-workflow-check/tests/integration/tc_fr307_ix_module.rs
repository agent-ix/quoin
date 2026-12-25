// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `ix quoin` module: its declaration and the job that packages it.

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "contract assertions panic to report the violated release obligation"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use ix_trace_rs::trace;
use semver::VersionReq;
use serde_yaml_ng::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn read(path: &str) -> String {
    fs::read_to_string(Path::new(ROOT).join(path))
        .unwrap_or_else(|error| panic!("read {path}: {error}"))
}

fn table(path: &str) -> toml::Table {
    toml::from_str(&read(path)).unwrap_or_else(|error| panic!("parse {path}: {error}"))
}

fn workflow(name: &str) -> Value {
    serde_yaml_ng::from_str(&read(&format!(".github/workflows/{name}"))).expect("workflow")
}

fn script<'a>(job: &'a Value, step: &str) -> &'a str {
    job["steps"]
        .as_sequence()
        .expect("steps")
        .iter()
        .find(|candidate| candidate["name"].as_str() == Some(step))
        .and_then(|step| step["run"].as_str())
        .unwrap_or_else(|| panic!("no script `{step}`"))
}

/// The packages and the index that a release of `version` carries.
fn module_files(version: &str) -> Vec<String> {
    table("module/ix-module.toml")["compatibility"]["platforms"]
        .as_array()
        .expect("platforms")
        .iter()
        .map(|platform| platform.as_str().expect("platform").replace('/', "-"))
        .map(|platform| format!("quoin-{version}-{platform}.tar"))
        .chain(["ix-index.json".to_owned()])
        .collect()
}

#[trace("FR-307-AC-1")]
#[test]
fn tc_fr307_the_manifest_claims_quoin_and_its_cases_cover_the_route() {
    let manifest = table("module/ix-module.toml");
    assert_eq!(manifest["id"].as_str(), Some("agent-ix/quoin"));
    let commands = manifest["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["root"].as_str(), Some("quoin"));
    let routes = commands[0]["routes"].as_array().expect("routes");
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0]["path"].as_array().map(Vec::len), Some(0));
    let executable = &routes[0]["executable"];
    assert_eq!(executable["entrypoint"].as_str(), Some("bin/quoin"));
    assert_eq!(executable["mode"].as_str(), Some("passthrough"));

    let cases = table("module/ix-module-test.toml");
    let command = cases["cases"][0]["command"].as_array().expect("command");
    assert_eq!(command.len(), 1);
    assert_eq!(command[0].as_str(), Some("quoin"));
}

#[trace("FR-307-AC-2")]
#[test]
fn tc_fr307_the_release_packages_every_platform_with_the_shared_tool() {
    let release = workflow("native-release.yml");
    let script = script(
        &release["jobs"]["ix-module"],
        "Write the module packages and their index",
    );
    let revision = script
        .split_once("--rev ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .expect("the tool has a revision");
    assert_eq!(revision.len(), 40, "{revision}");
    assert!(revision.bytes().all(|byte| byte.is_ascii_hexdigit()));

    let pairs: Vec<_> = script
        .split_once("for pair in ")
        .and_then(|(_, rest)| rest.split_once(';'))
        .expect("the job lists its platforms")
        .0
        .split_whitespace()
        .collect();
    let expected: Vec<_> = table("module/ix-module.toml")["compatibility"]["platforms"]
        .as_array()
        .expect("platforms")
        .iter()
        .map(|platform| match platform.as_str() {
            Some("linux/x86_64") => "x86_64-unknown-linux-gnu=linux/x86_64",
            Some("linux/aarch64") => "aarch64-unknown-linux-gnu=linux/aarch64",
            Some("macos/aarch64") => "aarch64-apple-darwin=macos/aarch64",
            other => panic!("no release archive for {other:?}"),
        })
        .collect();
    assert_eq!(pairs, expected);

    let requirements: serde_json::Value =
        serde_json::from_str(&read("module/dependencies.json")).expect("requirements");
    let modules: Vec<_> = requirements
        .as_array()
        .expect("list")
        .iter()
        .map(|requirement| {
            let version = requirement["version"].as_str().expect("version");
            let version = VersionReq::parse(version).expect("version requirement");
            assert_eq!(version.comparators[0].op, semver::Op::GreaterEq);
            requirement["module"].as_str().expect("module")
        })
        .collect();
    assert_eq!(modules, ["agent-ix/quire", "agent-ix/flow"]);
}

/// Run the staging script of the draft release in `temp`, which stands for the
/// runner's directory, after the module job ended with `module_result`.
fn stage(temp: &Path, module_result: &str) -> Output {
    let release = workflow("native-release.yml");
    Command::new("bash")
        .arg("-c")
        .arg(script(
            &release["jobs"]["prepare-release"],
            "Validate release archives and update manifest",
        ))
        .env("RUNNER_TEMP", temp)
        .env("TAG", "v1.2.3")
        .env("IX_MODULE", module_result)
        .output()
        .expect("run the staging script")
}

/// The files that the build of version 1.2.3 hands to the draft release.
fn built(temp: &Path) {
    let write = |directory: &str, name: &str, content: &str| {
        let directory = temp.join(directory);
        fs::create_dir_all(&directory).expect("artifact directory");
        fs::write(directory.join(name), content).expect("artifact");
    };
    let archives = [
        "quoin-v1.2.3-x86_64-unknown-linux-gnu.tar.gz",
        "quoin-v1.2.3-aarch64-unknown-linux-gnu.tar.gz",
        "quoin-v1.2.3-aarch64-apple-darwin.tar.gz",
        "quoin-v1.2.3-x86_64-pc-windows-msvc.zip",
    ];
    for name in archives {
        write("release-build-artifacts", name, name);
    }
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let runner = format!("quoin-selftest-runner-v1.2.3-{target}.tar.gz");
        write("release-build-artifacts", &runner, target);
        for name in [
            format!("quoin-evidence-kit-v1.2.3-{target}.md"),
            format!("quoin-selftest-record-v1.2.3-{target}.json"),
        ] {
            write("release-evidence-kits", &name, target);
        }
    }
    let assets = archives.map(|asset| serde_json::json!({ "asset": asset }));
    let manifest =
        serde_json::json!({ "schema_version": 2, "version": "1.2.3", "artifacts": assets });
    write(
        "release-build-artifacts",
        "quoin-update-manifest.json",
        &manifest.to_string(),
    );
}

#[trace("FR-307-AC-4")]
#[test]
fn tc_fr307_the_compared_draft_holds_the_module_files() {
    let temp = tempfile::tempdir().expect("runner directory");
    built(temp.path());
    let module = temp.path().join("release-ix-module");
    fs::create_dir(&module).expect("module artifact");
    for name in module_files("1.2.3") {
        fs::write(module.join(&name), &name).expect("module file");
    }

    let output = stage(temp.path(), "success");
    assert!(output.status.success(), "{output:?}");
    for name in module_files("1.2.3") {
        let staged = fs::read_to_string(temp.path().join("release-assets").join(&name));
        assert_eq!(staged.expect("staged module file"), name);
    }

    // The draft gets every staged file, and the comparison downloads each one.
    let release = workflow("native-release.yml");
    let prepare = &release["jobs"]["prepare-release"];
    let create = script(prepare, "Create the manual GitHub Release draft");
    assert!(create.contains("\"$RUNNER_TEMP/release-assets\"/*"));
    let compare = script(prepare, "Restore and byte-compare the draft assets");
    assert!(compare.contains("--pattern 'quoin-*' --pattern ix-index.json"));
    let publish = release["jobs"]["publish"]["steps"]
        .as_sequence()
        .expect("steps");
    let uploads = |step: &Value| {
        step["run"]
            .as_str()
            .is_some_and(|run| run.contains("upload"))
    };
    assert!(
        !publish.iter().any(uploads),
        "nothing is added after the comparison"
    );

    let incomplete = tempfile::tempdir().expect("runner directory");
    built(incomplete.path());
    let output = stage(incomplete.path(), "success");
    assert!(
        !output.status.success(),
        "a missing package stops the draft"
    );
}

#[trace("FR-307-AC-5")]
#[test]
fn tc_fr307_a_failed_module_job_leaves_the_native_release_whole() {
    let temp = tempfile::tempdir().expect("runner directory");
    built(temp.path());
    let output = stage(temp.path(), "failure");
    assert!(output.status.success(), "{output:?}");
    let messages = String::from_utf8_lossy(&output.stdout);
    assert!(messages.contains("::warning::This release has no ix module"));
    let assets = temp.path().join("release-assets");
    assert_eq!(fs::read_dir(&assets).expect("release assets").count(), 11);
    for name in module_files("1.2.3") {
        assert!(!assets.join(&name).exists(), "{name}");
    }

    // Without a status function, a failed ancestor skips the job.
    let release = workflow("native-release.yml");
    for (job, needed) in [("prepare-release", "build"), ("publish", "prepare-release")] {
        let condition = release["jobs"][job]["if"].as_str().expect("condition");
        assert_eq!(
            condition,
            format!(
                "${{{{ !cancelled() && github.ref == 'refs/heads/main' && \
                 needs.{needed}.result == 'success' }}}}"
            )
        );
    }
    for shared in ["native-release-build.yml", "tag-attestation.yml"] {
        let source = read(&format!(".github/workflows/{shared}"));
        assert!(!source.contains("ix-module"), "{shared}");
    }
}
