// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Release tooling for the `ix quoin` module (FR-305). Not part of the shipped
//! binary.
//!
//! `ix_module <version> <out-dir> <os/arch>=<quoin binary>...`, run from the
//! repository root. Writes one archive per platform and the catalog entry.

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use ix_cli_kit::module_archive::{
    ArchiveFile, ModuleManifest, PlatformArtifact, catalog_entry, write_archive,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let version = arguments.next().ok_or("missing version")?;
    let out = PathBuf::from(arguments.next().ok_or("missing output directory")?);
    let mut manifest = ModuleManifest::parse(&fs::read_to_string("module/ix-module.toml")?)?;
    manifest.version = version.parse()?;
    let dependencies = serde_json::from_slice(&fs::read("module/dependencies.json")?)?;

    fs::create_dir_all(&out)?;
    let mut artifacts = Vec::new();
    for pair in arguments {
        let (platform, binary) = pair.split_once('=').ok_or("expected os/arch=binary")?;
        let location = format!(
            "ix-module-quoin-{version}-{}.tar",
            platform.replace('/', "-")
        );
        let files = [ArchiveFile {
            path: "bin/quoin".to_owned(),
            source: PathBuf::from(binary),
            executable: true,
        }];
        let digest = write_archive(&manifest, &files, &out.join(&location))?;
        artifacts.push(PlatformArtifact {
            platform: platform.to_owned(),
            digest,
            location,
        });
    }
    if artifacts.is_empty() {
        return Err("no platform binaries given".into());
    }
    let entry = catalog_entry(&manifest, &dependencies, &artifacts);
    fs::write(
        out.join(format!("ix-module-quoin-{version}-catalog-entry.json")),
        serde_json::to_string_pretty(&entry)?,
    )?;
    Ok(())
}
