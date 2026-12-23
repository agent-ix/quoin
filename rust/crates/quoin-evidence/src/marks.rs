// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What the files of a test say beside its files: the results that do not tell which of
//! several tests ran (FR-030, "Which result belongs to a bound test").

use std::collections::{BTreeMap, BTreeSet};

use ix_trace_rs::implements;

use crate::ids::{SuiteId, SymbolId};
use crate::monitoring::is_bound_by_session;
use crate::origin::SourceState;
use crate::types::{Binding, RunEntry, RunRecord};

/// A pass or a skip with this path, or without one, is the test's only when it states
/// the criterion.
pub(crate) fn open_mark(path: Option<&str>) -> String {
    format!("?{}", path.unwrap_or_default())
}

pub(crate) fn is_open_mark(file: &str) -> bool {
    file.starts_with('?')
}

/// In a counted binding only: a result with this id states the criterion.
pub(crate) fn id_mark(id: &str) -> String {
    format!("#{id}")
}

/// Forget what the run of `suite` that was the newest one left open.
pub(crate) fn clear_open(bindings: &mut [Binding], suite: &SuiteId) {
    for binding in bindings.iter_mut().filter(|it| it.suite == *suite) {
        for files in binding.files.values_mut() {
            files.retain(|file| !is_open_mark(file));
        }
        binding.files.retain(|_, files| !files.is_empty());
    }
}

/// Store which results of `run`, the newest one of its suite, are ambiguous on the
/// source of today. A later change of the source does not make them clear.
#[implements("FR-030-AC-57")]
pub(crate) fn mark_open(bindings: &mut [Binding], run: &RunRecord, source: &SourceState) {
    let mut results: BTreeMap<&SymbolId, Vec<&RunEntry>> = BTreeMap::new();
    for entry in &run.entries {
        results.entry(&entry.symbol).or_default().push(entry);
    }
    let nowhere = BTreeSet::new();
    for binding in bindings.iter_mut().filter(|it| it.suite == run.suite) {
        if is_bound_by_session(binding) {
            continue;
        }
        for symbol in &binding.symbols {
            let Some(results) = results.get(symbol) else {
                continue;
            };
            if !source.tests.contains_key(symbol.as_str()) {
                continue;
            }
            let files = binding.files.get(symbol).unwrap_or(&nowhere);
            let origin = binding.origins.get(symbol).copied();
            let criterion = binding.obligation.as_str();
            let own = source.own(criterion, symbol.as_str(), results, files, origin);
            let open: BTreeSet<String> = own.open_marks().collect();
            if !open.is_empty() {
                let files = binding.files.entry(symbol.clone()).or_default();
                files.extend(open);
            }
        }
    }
}
