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

use ix_trace_rs::trace;
use semver::VersionReq;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

fn read(path: &str) -> String {
    fs::read_to_string(Path::new(ROOT).join(path))
        .unwrap_or_else(|error| panic!("read {path}: {error}"))
}

fn table(path: &str) -> toml::Table {
    toml::from_str(&read(path)).unwrap_or_else(|error| panic!("parse {path}: {error}"))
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
    assert!(routes[0]["path"].as_array().expect("path").is_empty());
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
    let build: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&read(".github/workflows/native-release-build.yml"))
            .expect("workflow");
    let script = build["jobs"]["ix-module"]["steps"]
        .as_sequence()
        .expect("steps")
        .iter()
        .filter_map(|step| step["run"].as_str())
        .find(|script| script.contains("ix-module-release"))
        .expect("the job runs ix-module-release");
    let revision = script
        .split_once("--rev ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .expect("the tool has a revision");
    assert_eq!(revision.len(), 40, "{revision}");
    assert!(revision.bytes().all(|byte| byte.is_ascii_hexdigit()));

    let manifest = table("module/ix-module.toml");
    let platforms = manifest["compatibility"]["platforms"]
        .as_array()
        .expect("platforms");
    assert_eq!(platforms.len(), 3);
    for platform in platforms {
        let platform = platform.as_str().expect("platform");
        assert!(script.contains(&format!("={platform}")), "{platform}");
    }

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
