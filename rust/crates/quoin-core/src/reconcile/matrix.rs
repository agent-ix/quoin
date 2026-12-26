// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Code and test traces an old matrix has and a new one does not (FR-303).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use ix_trace_rs::implements;
use quoin_assurance::matrix::MatrixOutput;
use serde::{Deserialize, Serialize};

use super::{Difference, Found, Kind, refused, value};
use crate::error::CoreError;

/// The `matrix` member of a request.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixRequest {
    /// `quoin matrix --json` of the old program.
    pub old: PathBuf,
    /// The same of the new one.
    pub new: PathBuf,
}

/// The traced requirements and criteria of one matrix.
#[derive(Debug, Default, Serialize)]
pub struct Traced {
    /// Requirements a mark on production code names.
    pub code: usize,
    /// Criteria with a test that is not ignored.
    pub tests: usize,
}

/// The counts of both matrices.
#[derive(Debug, Serialize)]
pub struct MatrixSummary {
    /// The old matrix.
    pub old: Traced,
    /// The new matrix.
    pub new: Traced,
}

#[derive(Default)]
struct Traces {
    requirements: usize,
    /// Requirement id to the marked symbols.
    code: BTreeMap<String, BTreeSet<String>>,
    /// Requirement and criterion id to the test symbols.
    tests: BTreeMap<(String, String), BTreeSet<String>>,
}

impl Traces {
    fn counts(&self) -> Traced {
        Traced {
            code: self.code.len(),
            tests: self.tests.len(),
        }
    }
}

fn traces(name: &str, bytes: &[u8]) -> Result<Traces, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|error| refused(format!("{name}: {error}")))?;
    let matrix: MatrixOutput =
        value::document(text).map_err(|error| refused(format!("{name}: {error}")))?;
    let mut out = Traces {
        requirements: matrix.requirements.len(),
        ..Traces::default()
    };
    let (mut requirements, mut criteria) = (BTreeSet::new(), BTreeSet::new());
    for requirement in matrix.requirements {
        let id = requirement.id;
        if !requirements.insert(id.clone()) {
            return Err(refused(format!(
                "{name}: the requirement `{id}` is given twice"
            )));
        }
        if !requirement.implements.is_empty() {
            let symbols = requirement
                .implements
                .iter()
                .map(|mark| format!("{} {}", mark.path, mark.symbol));
            out.code.insert(id.clone(), symbols.collect());
        }
        for criterion in requirement.criteria {
            if !criteria.insert(criterion.id.clone()) {
                return Err(refused(format!(
                    "{name}: the criterion `{}` is given twice",
                    criterion.id
                )));
            }
            let tests: BTreeSet<String> = criterion
                .binders
                .iter()
                .chain(criterion.test_case_binders.iter().flatten())
                .filter(|binder| !binder.ignored)
                .map(|binder| format!("{} {}", binder.path, binder.qualified_name))
                .collect();
            if !tests.is_empty() {
                out.tests.insert((id.clone(), criterion.id), tests);
            }
        }
    }
    Ok(out)
}

fn joined(symbols: &BTreeSet<String>) -> String {
    symbols.iter().cloned().collect::<Vec<_>>().join(", ")
}

/// Name each trace of `old` that `new` lacks.
///
/// # Errors
///
/// Refuses a file that is not a matrix in full, a repeated id and an old matrix
/// without a requirement.
#[implements("FR-303-AC-1", "FR-303-AC-2", "FR-303-AC-3")]
pub fn compare(
    stage: &str,
    (old_name, old): (&str, &[u8]),
    (new_name, new): (&str, &[u8]),
) -> Result<(Vec<Difference>, MatrixSummary), CoreError> {
    let old = traces(old_name, old)?;
    let new = traces(new_name, new)?;
    if old.requirements == 0 {
        return Err(refused(format!(
            "{old_name}: the old matrix has no requirement"
        )));
    }
    if old.code.is_empty() && old.tests.is_empty() {
        return Err(refused(format!("{old_name}: the old matrix has no trace")));
    }
    let lost = |key: &str, field: &str, symbols: &BTreeSet<String>| {
        Found {
            key: Some(key),
            field: Some(field),
            old: Some(&joined(symbols)),
            ..Found::of(Kind::Lost)
        }
        .difference(stage)
    };
    let mut differences: Vec<Difference> = old
        .code
        .iter()
        .filter(|(id, _)| !new.code.contains_key(*id))
        .map(|(id, symbols)| lost(id, "code", symbols))
        .collect();
    differences.extend(
        old.tests
            .iter()
            .filter(|(trace, _)| !new.tests.contains_key(*trace))
            .map(|((requirement, criterion), symbols)| {
                lost(requirement, &format!("test {criterion}"), symbols)
            }),
    );
    let summary = MatrixSummary {
        old: old.counts(),
        new: new.counts(),
    };
    Ok((differences, summary))
}
