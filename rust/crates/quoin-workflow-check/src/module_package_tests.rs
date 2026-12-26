// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Native producer checks for FR-307.

use std::fs::File;

use ix_trace_rs::trace;
use tar::{Builder, Header};

use crate::module_package::{reported_version, verify};

#[trace("FR-307-AC-7")]
#[test]
fn before_packaging_the_native_prerelease_must_match_exactly() {
    let actual = b"0.53.0-138-g603f0d612\n";
    assert!(reported_version(actual, "0.54.0").is_err());
    assert!(reported_version(actual, "0.53.0").is_err());
    assert!(reported_version(b"0.54.0\nextra\n", "0.54.0").is_err());
    assert!(reported_version(actual, "0.53.0-138-g603f0d612").is_ok());
}

#[trace("FR-307-AC-7")]
#[test]
fn the_named_package_has_the_native_version_and_bytes() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let version = semver::Version::parse("0.53.0-138-g603f0d612")?;
    let archive = directory
        .path()
        .join("quoin-0.53.0-138-g603f0d612-linux-x86_64.tar");
    let manifest =
        include_str!("../../../../module/ix-module.toml").replace("0.0.0", &version.to_string());
    let write = |manifest: &str| -> Result<(), Box<dyn std::error::Error>> {
        let mut writer = Builder::new(File::create(&archive)?);
        for (path, content) in [("ix-module.toml", manifest), ("bin/quoin", "native bytes")] {
            let mut header = Header::new_gnu();
            header.set_size(content.len().try_into()?);
            writer.append_data(&mut header, path, content.as_bytes())?;
        }
        writer.finish()?;
        Ok(())
    };
    // The pinned writer emits all route defaults and expands the executable table.
    let written = format!(
        r#"
manifest_version = 1
id = "agent-ix/quoin"
version = "{version}"

[compatibility]
host = ">=0.1.0"
platforms = ["linux/x86_64", "linux/aarch64", "macos/aarch64"]

[[commands]]
root = "quoin"

[[commands.routes]]
path = []
help = "Specify, review and assure with Quoin"
arguments = []
requires_config = []
requires_secrets = []

[commands.routes.executable]
entrypoint = "bin/quoin"
mode = "passthrough"
"#
    );
    write(&written)?;
    assert!(verify(directory.path(), "linux/aarch64", &version, b"native bytes").is_err());
    verify(directory.path(), "linux/x86_64", &version, b"native bytes")?;
    assert!(verify(directory.path(), "linux/x86_64", &version, b"swapped data").is_err());
    for changed in [
        written.replace("agent-ix/quoin", "someone/quoin"),
        written.replace("bin/quoin", "bin/swapped"),
        written.replace("path = []", "path = [\"other\"]"),
        written.replace("requires_config = []", "requires_config = [\"cluster\"]"),
        written.replace("requires_secrets = []", "requires_secrets = [\"token\"]"),
        written.replace("arguments = []", "arguments = [{ name = \"arg\" }]"),
        written.replace("requires_config = []", "requires_config = {}"),
    ] {
        write(&changed)?;
        assert!(verify(directory.path(), "linux/x86_64", &version, b"native bytes").is_err());
    }
    write(&manifest)?;
    std::fs::rename(
        &archive,
        directory.path().join("quoin-0.54.0-linux-x86_64.tar"),
    )?;
    assert!(
        verify(
            directory.path(),
            "linux/x86_64",
            &semver::Version::new(0, 54, 0),
            b"native bytes"
        )
        .is_err()
    );
    Ok(())
}
