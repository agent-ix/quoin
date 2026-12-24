// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The design-bearing coverage matrix, delegated to quire-rs FR-092.

use crate::coverage::{self, Request};
use crate::error::{Error, Result};
use ix_trace_rs::implements;

pub use quire_rs::corpus::{DesignMatrix, DesignMatrixEntry, DroppedRelation};

/// One design-matrix run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The engine's coverage report, unmodified.
    pub report: quire_rs::CoverageReport,
    /// The engine's design matrix, including errors for dropped relations.
    pub design_matrix: DesignMatrix,
    /// Advisory notices from the module, corpus and symbol walks.
    pub notices: Vec<crate::Notice>,
    /// All extracted source symbols, including untagged tests.
    pub source_symbols: Vec<quoin_quire_types::CoverageMatrixBinder>,
    /// Each trace id that a source test carries, beside that test.
    pub test_claims: Vec<(String, quoin_quire_types::CoverageMatrixBinder)>,
    /// The source files the walk could not read.
    pub unread: Vec<quoin_quire_types::UnreadableSource>,
    /// The loaded modules, and the criteria that they do not recognize.
    pub recognition: quoin_quire_types::Recognition,
}

/// Compute the coverage and design matrices from one corpus walk.
///
/// # Errors
/// The same scope, module, and extraction failures as [`coverage::compute`],
/// or [`Error::DesignMatrixUnknownRelation`] when a declared design relation
/// names no required relation.
#[implements("FR-193-AC-10")]
#[implements("FR-193-AC-11")]
#[implements("NFR-011-M-2")]
pub fn compute(request: &Request) -> Result<Outcome> {
    compute_with_spec_loader(request, quire_rs::Spec::from_path)
}

fn compute_with_spec_loader(
    request: &Request,
    load_spec: impl FnOnce(&std::path::Path) -> quire_rs::Spec,
) -> Result<Outcome> {
    let walked =
        coverage::walk_with_dropped_relation_policy_and_spec_loader(request, true, load_spec)?;
    let report = quire_rs::coverage::compute_coverage_for_design_matrix(
        &walked.spec,
        &walked.registry,
        &walked.graph,
        request.scope.as_path(),
    )
    .map_err(coverage::coverage_error)?;
    let design_matrix = for_coverage(
        request.scope.as_path(),
        &walked.spec,
        &walked.registry,
        &report,
    )?;
    let (scope, rows) = (&request.scope, &report.obligations);
    let tests = &walked.source_symbols;
    Ok(Outcome {
        unread: crate::modules::unreadable_sources(scope, &walked.notices, rows, tests),
        recognition: crate::recognition::of(request, &walked.registry, &walked.spec, rows),
        report,
        design_matrix,
        notices: walked.notices,
        source_symbols: walked.source_symbols,
        test_claims: walked.test_claims,
    })
}

#[implements("FR-193-AC-10")]
#[implements("FR-193-AC-11")]
pub(crate) fn for_coverage(
    root: &std::path::Path,
    spec: &quire_rs::Spec,
    registry: &quire_rs::Registry,
    report: &quire_rs::CoverageReport,
) -> Result<DesignMatrix> {
    quire_rs::design_matrix(
        spec,
        registry,
        &[quire_rs::RelationReportMember {
            root,
            matrix: &report.coverage_matrix,
            unread_sources: &report.unread_sources,
        }],
    )
    .map_err(|error| match error {
        quire_rs::RelationReportError::UnknownDesignRelation { name } => {
            Error::DesignMatrixUnknownRelation { name }
        }
        other => crate::design_join::relation_error(other),
    })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test assertions report failures"
)]
mod tests {
    use super::*;
    use crate::coverage::Request;
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;
    use ix_trace_rs::trace;

    #[trace("NFR-011-M-2")]
    #[test]
    fn matrix_invokes_spec_loader_once_for_caller_document_root() {
        let repository = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("repo");
        let request = Request {
            scope: ScopeRoot::open(&repository).expect("fixture scope"),
            modules: ModuleSelection::Closed(vec![
                ModuleRoot::open(repository).expect("fixture module"),
            ]),
        };
        let expected_document_root = request
            .scope
            .document_root()
            .expect("caller-provided document root");
        let mut loader_invocations = 0;
        let mut loaded_roots = Vec::new();
        let _outcome = compute_with_spec_loader(&request, |root| {
            loader_invocations += 1;
            loaded_roots.push(root.to_path_buf());
            quire_rs::Spec::from_path(root)
        })
        .expect("matrix computation");

        assert_eq!(
            loader_invocations, 1,
            "matrix invokes the selected-document loader once"
        );
        assert_eq!(
            loaded_roots,
            [expected_document_root],
            "matrix loads the caller-provided document root"
        );
    }
}
