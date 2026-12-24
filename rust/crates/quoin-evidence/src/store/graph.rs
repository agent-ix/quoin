// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The binding graph and the two operations over it.

use crate::error::EvidenceError;
use crate::paths::bindings_path;
use crate::source::EvidenceSource;
use crate::store::codec::{canonical_bytes_of, decode};
use crate::types::{Binding, BindingsFile, STORE_SCHEMA_VERSION};
use ix_trace_rs::implements;

/// The binding graph. An absent file reads as an empty graph, not an error.
///
/// # Errors
///
/// [`EvidenceError::StoreRead`] when the file is present and unparseable. The
/// graph is the store's spine: silently reading an empty one because
/// `bindings.json` carries a merge conflict would report every obligation as
/// undischarged.
pub fn read_bindings<S: EvidenceSource + ?Sized>(
    source: &S,
) -> Result<BindingsFile, EvidenceError> {
    let path = bindings_path();
    match source.read(&path)? {
        None => Ok(BindingsFile {
            schema_version: STORE_SCHEMA_VERSION,
            bindings: Vec::new(),
        }),
        Some(text) => {
            refuse_unknown_form(&path, &text)?;
            decode(&path, &text)
        }
    }
}

/// Refuse, by name, a `bindings.json` of a form that this version does not know: the
/// next write would drop what it holds.
#[implements("FR-030-AC-70")]
fn refuse_unknown_form(path: &str, text: &str) -> Result<(), EvidenceError> {
    // Older versions wrote `statementHashAtBinding`, `commit` and `affirmations`. They are
    // read and dropped.
    const BINDING: [&str; 10] = [
        "obligation",
        "suite",
        "symbols",
        "origins",
        "files",
        "skipMarked",
        "lineage",
        "statementHashAtBinding",
        "commit",
        "affirmations",
    ];
    const LINEAGE: [&str; 5] = [
        "actor",
        "implementationToolchain",
        "technique",
        "dataSource",
        "reviewPath",
    ];
    // A file that is no object is refused by the reader that follows.
    let Ok(file) = serde_json::from_str::<serde_json::Value>(text) else {
        return Ok(());
    };
    let refused = |detail: String| {
        Err(EvidenceError::StoreRead {
            path: path.to_owned(),
            detail,
        })
    };
    let version = file.get("schemaVersion");
    if version.and_then(serde_json::Value::as_u64) != Some(u64::from(STORE_SCHEMA_VERSION)) {
        return refused(format!(
            "schemaVersion {} is not one that this version of quoin knows; update quoin",
            version.map_or_else(|| "(absent)".to_owned(), ToString::to_string)
        ));
    }
    let members = file.as_object().into_iter().flatten();
    let unknown = members
        .map(|(name, _)| name.as_str())
        .filter(|name| !["schemaVersion", "bindings"].contains(name));
    let bindings = file.get("bindings").and_then(serde_json::Value::as_array);
    let bindings = bindings
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_object);
    let inside = bindings
        .clone()
        .flat_map(serde_json::Map::keys)
        .map(String::as_str)
        .filter(|name| !BINDING.contains(name))
        .map(str::to_owned);
    let in_lineage = bindings
        .filter_map(|binding| binding.get("lineage")?.as_object())
        .flat_map(serde_json::Map::keys)
        .filter(|name| !LINEAGE.contains(&name.as_str()))
        .map(|name| format!("lineage.{name}"));
    let unknown = unknown.map(str::to_owned);
    match unknown.chain(inside).chain(in_lineage).next() {
        Some(name) => refused(format!(
            "member `{name}` is not one that this version of quoin knows; update quoin"
        )),
        None => Ok(()),
    }
}

/// Write the binding graph, ordered by `(obligation, suite)`.
///
/// Ordered so the checked-in diff *is* the per-PR delta, and compared with
/// Rust's own string order rather than a locale collation for the same reason
/// the retained source avoids `localeCompare`: two machines with different ICU
/// data would otherwise serialize one binding set in two orders and produce a
/// diff nobody made.
///
/// The caller supplies only the bindings. The version written is always
/// [`STORE_SCHEMA_VERSION`] and the retained `file.schemaVersion` was never
/// read.
///
/// # Errors
///
/// [`EvidenceError::Canonicalization`] or [`EvidenceError::StoreIo`].
pub fn write_bindings<S: EvidenceSource + ?Sized>(
    source: &mut S,
    bindings: &[Binding],
) -> Result<(), EvidenceError> {
    let mut sorted = bindings.to_vec();
    sorted.sort_by(|a, b| {
        a.obligation
            .as_str()
            .cmp(b.obligation.as_str())
            .then_with(|| a.suite.as_str().cmp(b.suite.as_str()))
    });
    let file = BindingsFile {
        schema_version: STORE_SCHEMA_VERSION,
        bindings: sorted,
    };
    let bytes = canonical_bytes_of("binding graph", &file)?;
    source.write(&bindings_path(), &bytes)
}

/// What [`bind`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct BindOutcome {
    /// The graph after the binding.
    pub bindings: Vec<Binding>,
    /// Whether this `(obligation, suite)` had no binding before.
    pub created: bool,
}

/// Bind an obligation to the suite that discharged it.
///
/// **Keyed on `(obligation, suite)`, not on the obligation alone.** The graph
/// is cross-suite by design — one obligation discharged by a unit suite and a
/// mutation suite is the case `bindings.json` exists to hold in one file — and
/// keying on the obligation made the second suite overwrite the first. Two
/// silent consequences: the cross-suite relationship was destroyed on write,
/// and `insufficient-multiplicity` counted distinct suites across a set that
/// could never hold more than one, so the finding could not be cleared by any
/// amount of evidence (agent-ix/quoin#102).
#[implements("FR-030-AC-11")]
#[must_use]
pub fn bind(existing: &[Binding], next: &Binding) -> BindOutcome {
    let found = existing
        .iter()
        .position(|b| b.obligation == next.obligation && b.suite == next.suite);
    let mut bindings = existing.to_vec();
    let Some(index) = found else {
        bindings.push(next.clone());
        return BindOutcome {
            bindings,
            created: true,
        };
    };
    let Some(prior) = bindings.get_mut(index) else {
        unreachable!("the index came from this same slice")
    };
    prior.symbols.extend(next.symbols.iter().cloned());
    prior
        .symbols
        .sort_by(|left, right| left.as_str().cmp(right.as_str()));
    prior.symbols.dedup();
    prior.origins.extend(next.origins.clone());
    prior.files.retain(|test, _| !next.symbols.contains(test));
    prior.files.extend(next.files.clone());
    prior
        .skip_marked
        .retain(|test| !next.symbols.contains(test));
    prior.skip_marked.extend(next.skip_marked.clone());
    // Lineage describes the CURRENT relationship. Omission on a new record
    // clears it rather than silently carrying an old independence claim into
    // evidence that did not state one.
    prior.lineage.clone_from(&next.lineage);
    BindOutcome {
        bindings,
        created: false,
    }
}
