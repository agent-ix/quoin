// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The `Cargo.lock` that an advisory scan read, and what that scan covered
//! (FR-034). cargo-audit and cargo-deny name only packages with a finding, so
//! nothing in their output says that another package was looked at.

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::Deserialize;

use super::FindingResult;
use crate::error::EvidenceError;

/// The newest lock file format this reader knows.
const NEWEST_VERSION: u32 = 4;

/// The sources that mean crates.io, which `RustSec` advisories are about.
const CRATES_IO: [&str; 2] = [
    "registry+https://github.com/rust-lang/crates.io-index",
    "sparse+https://index.crates.io/",
];

/// The members read from a `Cargo.lock`. Cargo owns the format and adds members
/// to it, so others are passed over; a new `version` is refused.
#[derive(Debug, Deserialize)]
struct Lockfile {
    version: Option<u32>,
    package: Vec<Package>,
}

#[derive(Debug, Deserialize)]
struct Package {
    name: String,
    version: String,
    source: Option<String>,
}

/// List in `result.evaluated` the packages of the given lock file, or say in a
/// note why the list is left out.
///
/// `reported` is the number of packages that the report counts, where it counts
/// them, and `withheld` a reason of the report itself against the list.
///
/// # Errors
///
/// Refuses a file that is no `Cargo.lock` of a known version.
#[implements("FR-034-AC-36", "FR-034-AC-37")]
pub(super) fn cover(
    adapter: &'static str,
    result: &mut FindingResult,
    lockfile: Option<&str>,
    reported: Option<u64>,
    withheld: Option<&str>,
) -> Result<(), EvidenceError> {
    let Some(raw) = lockfile else {
        return Ok(());
    };
    let refuse = |message: String| {
        EvidenceError::adapter(adapter, format!("--lockfile is no Cargo.lock: {message}"))
    };
    let lockfile: Lockfile = toml::from_str(raw).map_err(|error| refuse(error.to_string()))?;
    if let Some(version) = lockfile.version.filter(|version| *version > NEWEST_VERSION) {
        return Err(refuse(format!("version {version} is not known")));
    }
    if let Some(reason) = withheld {
        result.notes.push(format!(
            "no package is listed as covered by this scan: {reason}"
        ));
        return Ok(());
    }
    let held = u64::try_from(lockfile.package.len()).unwrap_or(u64::MAX);
    if let Some(reported) = reported.filter(|reported| *reported != held) {
        result.notes.push(format!(
            "no package is listed as covered by this scan: the lock file holds {held} packages and the report counts {reported}, so the scan read another one"
        ));
        return Ok(());
    }
    let mut evaluated = BTreeSet::new();
    let mut elsewhere: usize = 0;
    for package in lockfile.package {
        if package
            .source
            .is_some_and(|source| CRATES_IO.contains(&source.as_str()))
        {
            evaluated.insert(format!("{}@{}", package.name, package.version));
        } else {
            elsewhere = elsewhere.saturating_add(1);
        }
    }
    if elsewhere > 0 {
        result.notes.push(format!(
            "packages of the lock file that do not come from crates.io, for which RustSec has no advisories: {elsewhere}; they are not listed as covered"
        ));
    }
    result.evaluated = Some(evaluated.into_iter().collect());
    Ok(())
}
