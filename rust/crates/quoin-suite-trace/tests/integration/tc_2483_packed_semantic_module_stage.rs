// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! The published tarball excludes build output and its installed launcher
//! discovers, stages, stamps and cleans a configured module payload (PLAT-2483).

use std::fs;
use std::path::Path;
use std::process::Command;

use ix_trace_rs::trace;
use tempfile::TempDir;

fn run(command: &mut Command) -> std::process::Output {
    command.output().expect("command should start")
}

fn launcher(consumer: &Path) -> std::path::PathBuf {
    consumer.join("node_modules/.bin/semantic-module-stage")
}

#[test]
#[trace(
    "FR-249-AC-1",
    "FR-249-AC-2",
    "FR-249-AC-3",
    "FR-249-AC-4",
    "FR-249-AC-5"
)]
#[allow(
    clippy::too_many_lines,
    reason = "one packed launcher is installed once and followed through its whole lifecycle"
)]
fn packed_launcher_lifecycle_and_packlist_are_safe() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let package = repository.join("packages/semantic-module-tools");
    let temp = TempDir::new().expect("temporary directory");
    let output = temp.path().join("tarballs");
    fs::create_dir_all(&output).expect("tarball output directory");

    let build_marker = package.join("rust/target/debug/plat2483-local-build-marker");
    fs::create_dir_all(build_marker.parent().expect("marker parent"))
        .expect("Rust target directory");
    fs::write(&build_marker, "must not ship\n").expect("write build marker");
    let pack = run(Command::new("npm")
        .args(["pack", "--json", "--pack-destination"])
        .arg(&output)
        .arg(&package));
    fs::remove_file(&build_marker).expect("remove local build marker");
    assert!(
        pack.status.success(),
        "npm pack failed: {}",
        String::from_utf8_lossy(&pack.stderr)
    );
    let pack_json: serde_json::Value = serde_json::from_slice(&pack.stdout).expect("pack JSON");
    let files = pack_json[0]["files"].as_array().expect("pack file list");
    assert!(
        !files.iter().any(|file| {
            file["path"]
                .as_str()
                .is_some_and(|path| path.starts_with("rust/target/"))
        }),
        "Rust build output was included in the npm tarball"
    );
    let tarball = output.join(format!("agent-ix-semantic-module-tools-{}.tgz", "0.2.0"));

    let consumer = temp.path().join("consumer");
    fs::create_dir_all(&consumer).expect("consumer directory");
    let install = run(Command::new("npm")
        .args(["install", "--ignore-scripts", "--prefix"])
        .arg(&consumer)
        .arg(&tarball));
    assert!(
        install.status.success(),
        "npm install failed: {}",
        String::from_utf8_lossy(&install.stderr)
    );

    let root = consumer.join("package");
    let module = root.join("spec_objects_quality");
    fs::create_dir_all(module.join("schemas")).expect("module directory");
    fs::write(module.join("manifest.yaml"), "module: quality\n").expect("module manifest");
    fs::write(module.join("schemas/New.json"), "{}\n").expect("new schema");
    fs::create_dir_all(root.join("schemas")).expect("package schema directory");
    fs::write(
        root.join("package.json"),
        "{\"name\":\"consumer\",\"exports\":{\".\":{\"node\":\"./node.js\",\"default\":\"./fallback.js\"}},\"version\":\"0.0.0\"}\n",
    )
    .expect("package metadata");
    fs::write(root.join("manifest.yaml"), "preserve on refusal\n").expect("existing manifest");
    fs::write(root.join("schemas/Obsolete.json"), "{}\n").expect("stale schema");
    fs::write(root.join("optional.json"), "stale optional payload\n").expect("optional stale file");

    let missing_root = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            root.to_str().expect("root path"),
            "--source",
            "missing-module",
            "--payload",
            "manifest.yaml",
        ])
        .env("CARGO_BUILD_JOBS", "4"));
    assert!(
        !missing_root.status.success(),
        "missing source root was accepted"
    );
    assert_eq!(
        fs::read_to_string(root.join("manifest.yaml")).expect("preserved manifest"),
        "preserve on refusal\n"
    );

    let overlapping = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            root.to_str().expect("root path"),
            "--source",
            ".",
            "--payload",
            "manifest.yaml",
        ])
        .env("CARGO_BUILD_JOBS", "4"));
    assert!(
        !overlapping.status.success(),
        "overlapping source and destination were accepted"
    );
    assert_eq!(
        fs::read_to_string(root.join("manifest.yaml")).expect("preserved manifest"),
        "preserve on refusal\n"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        symlink(&module, root.join("module-link")).expect("module symlink");
        let linked_root = run(Command::new(launcher(&consumer))
            .args([
                "--root",
                root.to_str().expect("root path"),
                "--source",
                "module-link",
                "--payload",
                "manifest.yaml",
            ])
            .env("CARGO_BUILD_JOBS", "4"));
        assert!(
            !linked_root.status.success(),
            "symlinked source root was accepted"
        );
        assert_eq!(
            fs::read_to_string(root.join("manifest.yaml")).expect("preserved manifest"),
            "preserve on refusal\n"
        );
    }

    fs::write(
        root.join("package.json"),
        "{\"version\":\"0.0.0\"} trailing\n",
    )
    .expect("malformed release metadata");
    let malformed_release = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            root.to_str().expect("root path"),
            "--source-prefix",
            "spec_objects_",
            "--payload",
            "manifest.yaml",
        ])
        .env("CARGO_BUILD_JOBS", "4")
        .env("GITHUB_REF_NAME", "v1.2.3"));
    assert!(
        !malformed_release.status.success(),
        "malformed release package JSON was accepted"
    );
    assert_eq!(
        fs::read_to_string(root.join("manifest.yaml")).expect("preserved manifest"),
        "preserve on refusal\n"
    );
    fs::write(
        root.join("package.json"),
        "{\"name\":\"consumer\",\"exports\":{\".\":{\"node\":\"./node.js\",\"default\":\"./fallback.js\"}},\"version\":\"0.0.0\"}\n",
    )
    .expect("restore package metadata");

    let stage = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            root.to_str().expect("root path"),
            "--source-prefix",
            "spec_objects_",
        ])
        .args([
            "--payload",
            "manifest.yaml",
            "--payload",
            "schemas",
            "--payload",
            "optional.json",
        ])
        .env("CARGO_BUILD_JOBS", "4")
        .env("GITHUB_REF_NAME", "v1.2.3"));
    assert!(
        stage.status.success(),
        "stage failed: {}",
        String::from_utf8_lossy(&stage.stderr)
    );
    assert_eq!(
        fs::read_to_string(root.join("manifest.yaml")).expect("staged manifest"),
        "module: quality\n"
    );
    assert!(root.join("schemas/New.json").is_file());
    assert!(!root.join("schemas/Obsolete.json").exists());
    assert!(!root.join("optional.json").exists());
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("package.json")).expect("metadata"))
            .expect("valid stamped metadata");
    assert_eq!(metadata["version"], "1.2.3");
    let stamped_metadata = fs::read_to_string(root.join("package.json")).expect("stamped metadata");
    assert!(
        stamped_metadata.find("\"node\"").expect("node export")
            < stamped_metadata
                .find("\"default\"")
                .expect("default export"),
        "conditional export order changed during version stamping"
    );

    let clean = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            root.to_str().expect("root path"),
            "--payload",
            "manifest.yaml",
            "--payload",
            "schemas",
            "--payload",
            "optional.json",
            "--clean",
        ])
        .env("CARGO_BUILD_JOBS", "4"));
    assert!(
        clean.status.success(),
        "clean failed: {}",
        String::from_utf8_lossy(&clean.stderr)
    );
    assert!(!root.join("manifest.yaml").exists());
    assert!(!root.join("schemas").exists());
    assert!(root.join("package.json").is_file());

    let clean_root = consumer.join("clean-without-package-json");
    fs::create_dir(&clean_root).expect("clean fixture root");
    fs::write(clean_root.join("manifest.yaml"), "staged\n").expect("clean fixture payload");
    let release_clean = run(Command::new(launcher(&consumer))
        .args([
            "--root",
            clean_root.to_str().expect("clean root path"),
            "--payload",
            "manifest.yaml",
            "--clean",
        ])
        .env("CARGO_BUILD_JOBS", "4")
        .env("GITHUB_REF_NAME", "v1.2.3"));
    assert!(
        release_clean.status.success(),
        "release clean failed without package.json: {}",
        String::from_utf8_lossy(&release_clean.stderr)
    );
    assert!(!clean_root.join("manifest.yaml").exists());
}
