// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The checked-in `ix quoin` module declaration.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_cli_kit::module_archive::{ModuleManifest, PlatformArtifact, catalog_entry};
use ix_trace_rs::trace;

const MANIFEST: &str = include_str!("../../../../module/ix-module.toml");
const DEPENDENCIES: &str = include_str!("../../../../module/dependencies.json");

#[trace("FR-305-AC-1", "FR-305-AC-2")]
#[test]
fn the_manifest_and_entry_name_quoin_and_its_requirements() {
    let manifest = ModuleManifest::parse(MANIFEST).expect("module manifest");
    let [command] = manifest.commands.as_slice() else {
        panic!("one command");
    };
    let [route] = command.routes.as_slice() else {
        panic!("one route");
    };
    assert_eq!(command.root, "quoin");
    assert!(route.path.is_empty());
    assert_eq!(route.executable.entrypoint, "bin/quoin");

    let dependencies = serde_json::from_str(DEPENDENCIES).expect("dependencies");
    let entry = catalog_entry(
        &manifest,
        &dependencies,
        &[PlatformArtifact {
            platform: "linux/x86_64".to_owned(),
            digest: "sha256:00".to_owned(),
            location: "quoin.tar".to_owned(),
        }],
    );
    let text = entry.to_string();
    for expected in ["agent-ix/quire", "agent-ix/flow", "sha256:00"] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
}
