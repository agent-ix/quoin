// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! CLI for staging and cleaning semantic-module npm payloads.

use semantic_module_staging::{
    find_module_root, stage_payload, stamp_from_environment, validate_release_package,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

struct Options {
    package_root: PathBuf,
    source_root: Option<PathBuf>,
    source_prefix: Option<String>,
    payload: Vec<PathBuf>,
    clean: bool,
}

fn main() -> ExitCode {
    match run(env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("semantic-module-stage: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let options = parse_options(arguments)?;
    let package_root = options.package_root;
    let package_json = package_root.join("package.json");
    let ref_name = env::var("GITHUB_REF_NAME").ok();
    validate_release_package(&package_json, ref_name.as_deref())
        .map_err(|error| error.to_string())?;
    let source_root = if options.clean {
        None
    } else if let Some(prefix) = options.source_prefix {
        Some(find_module_root(&package_root, &prefix).map_err(|error| error.to_string())?)
    } else {
        options.source_root.map(|path| package_root.join(path))
    };
    stage_payload(
        &package_root,
        source_root.as_deref(),
        &options.payload,
        options.clean,
    )
    .map_err(|error| error.to_string())?;
    stamp_from_environment(&package_json, options.clean).map_err(|error| error.to_string())?;
    Ok(())
}

fn parse_options(arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut package_root = None;
    let mut source_root = None;
    let mut source_prefix = None;
    let mut payload = Vec::new();
    let mut clean = false;
    let mut arguments = arguments;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--root" => {
                package_root = Some(next_path(&mut arguments, "--root")?);
            }
            "--source" => {
                source_root = Some(next_path(&mut arguments, "--source")?);
            }
            "--source-prefix" => {
                source_prefix = Some(next_value(&mut arguments, "--source-prefix")?);
            }
            "--payload" => payload.push(next_path(&mut arguments, "--payload")?),
            "--clean" => clean = true,
            "--help" | "-h" => {
                return Err(
                    "usage: semantic-module-stage --root PATH --payload PATH... [--source PATH | --source-prefix PREFIX] [--clean]".to_owned(),
                );
            }
            unknown => return Err(format!("unknown option {unknown:?}")),
        }
    }
    if source_root.is_some() && source_prefix.is_some() {
        return Err("choose either --source or --source-prefix".to_owned());
    }
    if !clean && source_root.is_none() && source_prefix.is_none() {
        return Err("--source or --source-prefix is required unless --clean is set".to_owned());
    }
    let package_root = package_root.ok_or_else(|| "--root is required".to_owned())?;
    if payload.is_empty() {
        return Err("at least one --payload is required".to_owned());
    }
    Ok(Options {
        package_root,
        source_root,
        source_prefix,
        payload,
        clean,
    })
}

fn next_value(
    arguments: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<String, String> {
    arguments
        .next()
        .ok_or_else(|| format!("{option} requires a value"))
}

fn next_path(
    arguments: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<PathBuf, String> {
    next_value(arguments, option).map(PathBuf::from)
}
