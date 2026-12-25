// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The FR→AC→TC→code rollup (quoin#379; quire-rs FR-050).
//!
//! Replaces `runQuire(["coverage", "--scope", repo, "--json", …])` plus
//! `parseCoverage`, which is the single most-used path in `src/quire/`: six
//! quoin commands call it (`advise`, `assurance`, and the four `evidence`
//! verbs). All six passed the same three arguments and all six parsed the same
//! payload, so all six shared the same failure modes.
//!
//! **Verdict policy is not here**, exactly as it is not in `quire coverage`:
//! the report states what is backed, what is not and what does not reconcile,
//! and the consuming workflow decides whether that is acceptable
//! (quire-rs FR-050-CON-1).
//!
//! The `--severity` projection and `--strict` gating the CLI carries are
//! deliberately **not** ported: quoin never passed either flag, and porting an
//! unused surface is how a boundary grows things nobody asked for. A caller
//! that wants projection has the full report and can do it as data.

use std::collections::BTreeSet;

use crate::error::{Error, Result};
use crate::ids::{DOCUMENT_ROOT_DIR, ScopeRoot};
use crate::modules::{ModuleSelection, Notice, NoticeKind, unreadable_sources};
use ix_trace_rs::implements;
pub use quire_rs::symbols::lean_bindings::{
    LeanBinding, LeanManifest, LeanModule, LeanNameComponent, is_lean_module_name,
};
use quoin_quire_types::{CoverageMatrixBinder, Recognition, UnreadableSource};

/// One coverage run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The repository root. Two roots derive from it and are never
    /// interchanged (quire-rs CR-045): documents from `<scope>/spec`, trace
    /// tags from `<scope>` minus `spec/`.
    pub scope: ScopeRoot,
    /// Which modules supply the traceability model.
    pub modules: ModuleSelection,
}

/// What a coverage run produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The engine's report, unmodified.
    pub report: quire_rs::CoverageReport,
    /// Every id the specification declares, criterion or not (quire-rs
    /// FR-050-AC-86). A test may carry any of them.
    pub declared_ids: BTreeSet<String>,
    /// Advisory notices from the module, corpus and symbol walks.
    pub notices: Vec<Notice>,
    /// All extracted source symbols, including untagged tests.
    pub source_symbols: Vec<CoverageMatrixBinder>,
    /// Tests of projects nested below the scope, which bind nothing here.
    pub nested_tests: Vec<CoverageMatrixBinder>,
    /// Each trace id that a source test carries, beside that test.
    pub test_claims: Vec<(String, CoverageMatrixBinder)>,
    /// The source files the walk could not read.
    pub unread: Vec<UnreadableSource>,
    /// The loaded modules, and the criteria that they do not recognize.
    pub recognition: Recognition,
    /// Selected document contents when a consumer requested the snapshot.
    pub documents: Vec<DocumentRead>,
}

/// One selected-document result projected from Quire's loaded `Spec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentRead {
    /// Canonical path of the selected document.
    pub path: std::path::PathBuf,
    /// Verbatim text exposed by the loaded document, when present.
    pub content: Option<String>,
    /// Quire's load diagnostic when the document could not be loaded.
    pub error: Option<String>,
}

/// Compute the coverage report for one scope.
///
/// # Errors
/// [`Error::DocumentRootMissing`] when `<scope>/spec` does not exist,
/// [`Error::ModuleLoad`] / [`Error::ModuleSetEmpty`] when the module set does
/// not resolve, [`Error::TraceabilityDeclarationsDropped`] when a declaration
/// of the selected modules failed to load, and
/// [`Error::TraceabilityModelUndeclared`] when no active module declares a
/// `traceability:` model.
///
/// That last one is the diagnostic agent-ix/quoin#106 was filed about: the
/// subprocess printed it to stderr, the stderr was discarded, and the operator
/// got "quire exited 1". Here it is a variant of the return type.
#[implements("NFR-011-M-2")]
pub fn compute(request: &Request) -> Result<Outcome> {
    compute_with_spec_loader(request, false, quire_rs::Spec::from_path)
}

#[implements("NFR-011-M-2")]
pub(crate) fn compute_with_spec_loader(
    request: &Request,
    include_documents: bool,
    load_spec: impl FnOnce(&std::path::Path) -> quire_rs::Spec,
) -> Result<Outcome> {
    let Walked {
        registry,
        spec,
        graph,
        notices,
        source_symbols,
        nested_tests,
        test_claims,
        ..
    } = walk_with_dropped_relation_policy_and_spec_loader(request, false, load_spec)?;
    let (report, declared_ids) = quire_rs::compute_coverage_with_declared_ids(
        &spec,
        &registry,
        &graph,
        request.scope.as_path(),
    )
    .map_err(coverage_error)?;
    let rows = &report.obligations;
    let unread = unreadable_sources(&request.scope, &notices, rows, &source_symbols);
    let recognition = crate::recognition::of(request, &registry, &spec, rows);
    let documents = if include_documents {
        snapshot_from_spec(&spec)
    } else {
        Vec::new()
    };
    Ok(Outcome {
        report,
        declared_ids,
        notices,
        source_symbols,
        nested_tests,
        test_claims,
        unread,
        recognition,
        documents,
    })
}

/// Load the canonical document set selected by Quire's repository walker.
///
/// This is the same full-content path used by [`compute`], exposed to command
/// consumers that need to share those bytes rather than reopen selected files.
///
/// # Errors
/// [`Error::DocumentRootMissing`] when `<scope>/spec` does not exist.
#[implements("NFR-011-M-2")]
pub fn document_snapshot(scope: &ScopeRoot) -> Result<Vec<DocumentRead>> {
    let root = scope.document_root()?;
    let spec = quire_rs::Spec::from_path(&root);
    Ok(snapshot_from_spec(&spec))
}

/// The documents and directories below `root` that the engine does not read, each
/// with its reason. The paths are relative to `root`.
#[implements("FR-037-AC-16")]
#[must_use]
pub fn unread_documents(root: &std::path::Path) -> Vec<DocumentRead> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    quire_rs::Spec::from_path(&root)
        .unread_documents(None, &[&root])
        .into_iter()
        .map(|input| DocumentRead {
            path: std::path::PathBuf::from(input.path),
            content: None,
            error: Some(input.message),
        })
        .collect()
}

#[implements("NFR-011-M-2")]
fn snapshot_from_spec(spec: &quire_rs::Spec) -> Vec<DocumentRead> {
    let mut reads = spec
        .documents()
        .iter()
        .map(|document| DocumentRead {
            path: document
                .path
                .canonicalize()
                .unwrap_or_else(|_| document.path.clone()),
            content: Some(document.raw().to_owned()),
            error: None,
        })
        .collect::<Vec<_>>();
    for diagnostic in spec.diagnostics() {
        if let quire_rs::Diagnostic::DocumentUnreadable { path, reason } = diagnostic {
            reads.push(DocumentRead {
                path: path.canonicalize().unwrap_or_else(|_| path.clone()),
                content: None,
                error: Some(reason.clone()),
            });
        }
    }
    reads.sort_by(|left, right| left.path.cmp(&right.path));
    reads
}

/// What one coverage run reads before it reconciles.
pub(crate) struct Walked {
    pub(crate) registry: quire_rs::Registry,
    pub(crate) spec: quire_rs::Spec,
    pub(crate) graph: quire_rs::symbols::trace::SymbolGraph,
    pub(crate) notices: Vec<Notice>,
    pub(crate) source_symbols: Vec<CoverageMatrixBinder>,
    pub(crate) nested_tests: Vec<CoverageMatrixBinder>,
    pub(crate) test_claims: Vec<(String, CoverageMatrixBinder)>,
    marked: Vec<MarkedCode>,
    lean_source_paths: std::collections::BTreeSet<String>,
}

/// The module, corpus and symbol walks a coverage run reconciles.
pub(crate) fn walk(request: &Request) -> Result<Walked> {
    walk_with_dropped_relation_policy(request, false)
}

/// Walk the inputs for design-matrix coverage, where the engine keeps valid
/// entries when only required-relation declarations were dropped.
#[implements("FR-193-AC-10", "FR-193-AC-11")]
#[implements("NFR-011-M-2")]
pub(crate) fn walk_for_design_matrix(request: &Request) -> Result<Walked> {
    walk_with_dropped_relation_policy_and_spec_loader(request, true, |root| {
        quire_rs::Spec::from_path(root)
    })
}

#[implements("FR-193-AC-10", "FR-193-AC-11")]
fn walk_with_dropped_relation_policy(
    request: &Request,
    allow_dropped_required_relations: bool,
) -> Result<Walked> {
    walk_with_dropped_relation_policy_and_spec_loader(
        request,
        allow_dropped_required_relations,
        quire_rs::Spec::from_path,
    )
}

#[implements("NFR-011-M-2")]
pub(crate) fn walk_with_dropped_relation_policy_and_spec_loader(
    request: &Request,
    allow_dropped_required_relations: bool,
    load_spec: impl FnOnce(&std::path::Path) -> quire_rs::Spec,
) -> Result<Walked> {
    let mut notices = Vec::new();
    let registry = request.modules.resolve(&request.scope, &mut notices)?;

    // Dropped declarations first, and before the absent-model check: when every
    // declaration was dropped the merged model is empty and reads as absent,
    // which must be reported as the drop, not as QQ-1020 (FR-029-AC-20).
    if allow_dropped_required_relations {
        crate::modules::require_design_matrix_compatible_model(&registry)?;
    } else {
        crate::modules::require_complete_model(&registry)?;
    }

    // Checked before any walk: without a model there is nothing to reconcile
    // against, and guessing would be exactly the agent-grep behaviour this
    // replaces (quire-rs FR-050-AC-9).
    let Some(model) = registry.traceability() else {
        return Err(Error::TraceabilityModelUndeclared);
    };

    let document_root = request.scope.document_root()?;
    let spec = load_spec(&document_root);
    crate::modules::collect(NoticeKind::Corpus, spec.diagnostics(), &mut notices);

    // The code walk covers the scope minus the document root, and the
    // module-declared `source_exclude` globs subtract within it (quire-rs
    // CR-085). Both filters are passed here rather than defaulted, because an
    // engine that ships the key and a caller that never passes it is how a
    // declared exclusion stays inert for a release.
    let mut extraction = quire_rs::symbols::extract_tree_scoped(
        request.scope.as_path(),
        &[std::path::Path::new(DOCUMENT_ROOT_DIR)],
        &model.source_exclude,
    );
    crate::modules::collect_symbol_walk(&extraction.diagnostics, &mut notices);
    let nested_tests = crate::nested::split_off(request.scope.as_path(), &mut extraction);

    let graph = quire_rs::symbols::trace::bind(&extraction, model);
    let marked = marked_code(&extraction, &graph);
    let source_symbols = extraction
        .symbols
        .iter()
        .filter(|symbol| symbol.kind.binds_trace_ids())
        .map(crate::nested::binder)
        .collect();
    let test_claims = graph
        .verifies
        .iter()
        .map(|claim| {
            let test = CoverageMatrixBinder {
                path: claim.path.clone(),
                line: u64::try_from(claim.line).unwrap_or(u64::MAX),
                column: u64::try_from(claim.column).unwrap_or(u64::MAX),
                qualified_name: claim.symbol.clone(),
                kind: claim.kind.as_str().to_owned(),
                ignored: claim.ignored,
                gated: claim.gated,
            };
            (claim.trace_id.clone(), test)
        })
        .collect();
    Ok(Walked {
        registry,
        spec,
        graph,
        notices,
        source_symbols,
        nested_tests,
        marked,
        test_claims,
        lean_source_paths: extraction.lean_source_paths,
    })
}

pub use quoin_evidence::mcdc::report::MarkedCode;

/// Each marked piece of code of the scope with its lines, and each source file
/// that could not be read for its marks.
///
/// # Errors
/// As [`compute`].
#[implements("FR-298-AC-5")]
pub fn marked(request: &Request) -> Result<(Vec<MarkedCode>, Vec<String>)> {
    let walked = walk(request)?;
    let not_read = walked
        .notices
        .into_iter()
        .filter(|notice| notice.kind == NoticeKind::SourceUnreadable)
        .map(|notice| notice.path.unwrap_or(notice.message))
        .collect();
    Ok((walked.marked, not_read))
}

fn marked_code(
    extraction: &quire_rs::symbols::SymbolExtraction,
    graph: &quire_rs::symbols::trace::SymbolGraph,
) -> Vec<MarkedCode> {
    let line = |line: usize| u64::try_from(line).unwrap_or(u64::MAX);
    graph
        .implements
        .iter()
        .filter_map(|relation| {
            let symbol = extraction.symbols.iter().find(|symbol| {
                symbol.id == relation.symbol_id
                    && symbol.line == relation.line
                    && symbol.column == relation.column
            })?;
            Some(MarkedCode {
                requirement: relation.trace_id.clone(),
                path: symbol.path.clone(),
                symbol: symbol.qualified_name.clone(),
                line: line(symbol.line),
                end_line: line(symbol.end_line),
            })
        })
        .collect()
}

/// The engine's coverage errors, each mapped onto this crate's variant rather
/// than stringified. An exhaustive match, so a new engine variant fails the
/// build instead of collapsing into a catch-all that reports the wrong
/// condition.
pub(crate) fn coverage_error(error: quire_rs::CoverageError) -> Error {
    match error {
        quire_rs::CoverageError::ModelUndeclared => Error::TraceabilityModelUndeclared,
        quire_rs::CoverageError::DeclarationsDropped(dropped) => dropped.into(),
        quire_rs::CoverageError::ExtractionUnavailable(unavailable) => unavailable.into(),
    }
}

/// A resolved Lean theorem relation and its exact Quire criterion identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct LeanProofLink {
    /// Defining source file, relative to the repository root.
    pub path: String,
    /// Qualified Lean name.
    pub name: String,
    /// Exact component identity from Lean's compiled environment.
    pub theorem: Vec<LeanNameComponent>,
    /// The Lake module that defined the theorem.
    pub module: String,
    /// The criterion spelling published in the native binding.
    pub authored_id: String,
    /// Stable Quire identity of the theorem.
    pub symbol_id: String,
    /// Resolved authored criterion row.
    pub criterion: quoin_quire_types::FormalizationIdentity,
}

/// Why a committed Lean trace graph could not be projected.
#[derive(Debug, thiserror::Error)]
pub enum LeanProofLinksError {
    /// Quire could not walk the selected scope or its trace model.
    #[error(transparent)]
    Walk(#[from] Error),
    /// Quire could not identify the selected corpus.
    #[error(transparent)]
    Corpus(#[from] quire_rs::corpus::CorpusError),
    /// The compiler export failed scope or graph validation.
    #[error(transparent)]
    Import(#[from] quire_rs::symbols::lean_bindings::LeanBindingError),
}

/// Resolve the Lean-only proof links in the selected committed scope.
///
/// # Errors
///
/// Returns the walk or corpus error if the trace model or scope is unavailable.
#[implements("FR-241-AC-3")]
pub fn lean_proof_links(
    request: &Request,
    authority: &str,
    manifest: &LeanManifest,
) -> std::result::Result<Vec<LeanProofLink>, LeanProofLinksError> {
    let spec = quire_rs::Spec::from_members(vec![quire_rs::corpus::CorpusMember {
        identity: Some(authority.to_owned()),
        load: quire_rs::load_repo(&request.scope.document_root()?),
    }])?;
    let Walked {
        registry,
        spec,
        mut graph,
        lean_source_paths,
        ..
    } = walk_with_dropped_relation_policy_and_spec_loader(request, false, |_| spec)?;
    manifest.import(
        &quire_rs::symbols::SymbolExtraction {
            lean_source_paths,
            ..Default::default()
        },
        &mut graph,
    )?;
    quire_rs::coverage::resolve_formalizes(&mut graph, &spec, &registry, request.scope.as_path());
    Ok(graph
        .resolved_lean_formalizations()
        .filter_map(|(relation, criterion)| {
            let declaration = graph.lean_declarations.get(&relation.symbol_id)?;
            Some(LeanProofLink {
                path: relation.path.clone(),
                name: relation.symbol.clone(),
                theorem: declaration.theorem.clone(),
                module: declaration.module.clone(),
                authored_id: relation.trace_id.clone(),
                symbol_id: relation.symbol_id.clone(),
                criterion: quoin_quire_types::FormalizationIdentity {
                    source: criterion.source.clone(),
                    document: criterion.document.clone(),
                    id: criterion.id.clone(),
                },
            })
        })
        .collect())
}

/// One test symbol and one trace id it verifies.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TestTrace {
    /// Repo-relative, `/`-separated path of the file declaring the test.
    pub path: String,
    /// Qualified name of the test within that file (`outer::inner::name`).
    pub symbol: String,
    /// The trace id the declared tag form yields, exactly as written.
    pub trace_id: String,
}

/// Every `verifies` relation the engine binds for one scope.
///
/// This is the same symbol walk and trace binding [`compute`] runs, returned
/// as the per-test relation rather than reduced to row counts. It exists so a
/// caller that needs to know which test carries which trace tag asks the engine
/// that defines the tag grammar instead of re-parsing source comments.
///
/// # Errors
/// [`Error::ModuleLoad`] / [`Error::ModuleSetEmpty`] when the module set does
/// not resolve, [`Error::TraceabilityDeclarationsDropped`] when a declaration
/// of the selected modules failed to load, and
/// [`Error::TraceabilityModelUndeclared`] when no active
/// module declares a `traceability:` model, and
/// [`Error::ExtractionUnavailable`] when the build cannot extract a language
/// the tree holds.
pub fn test_traces(request: &Request) -> Result<(Vec<TestTrace>, Vec<Notice>)> {
    let mut notices = Vec::new();
    let registry = request.modules.resolve(&request.scope, &mut notices)?;
    crate::modules::require_complete_model(&registry)?;
    let Some(model) = registry.traceability() else {
        return Err(Error::TraceabilityModelUndeclared);
    };
    let mut extraction = quire_rs::symbols::extract_tree_scoped(
        request.scope.as_path(),
        &[std::path::Path::new(DOCUMENT_ROOT_DIR)],
        &model.source_exclude,
    );
    crate::modules::collect_symbol_walk(&extraction.diagnostics, &mut notices);
    crate::nested::split_off(request.scope.as_path(), &mut extraction);
    // FR-051-AC-29: a consumer that reads counts refuses when the build has no
    // adapter for a language in the tree. The relation below is read the same
    // way `compute` reads it, and would omit those files' tests silently.
    extraction.require_available()?;
    let graph = quire_rs::symbols::trace::bind(&extraction, model);
    let mut traces: Vec<TestTrace> = graph
        .verifies
        .iter()
        .map(|relation| TestTrace {
            path: relation.path.clone(),
            symbol: relation.symbol.clone(),
            trace_id: relation.trace_id.clone(),
        })
        .collect();
    traces.sort();
    traces.dedup();
    Ok((traces, notices))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use crate::ids::ModuleRoot;
    use ix_trace_rs::trace;
    use tempfile::tempdir;

    /// Provenance: PLAT-2045.
    #[trace("NFR-011-M-2")]
    #[test]
    fn coverage_snapshot_uses_one_loader_call_for_the_caller_document_root() {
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
        let expected_root = request.scope.document_root().expect("caller document root");
        let mut calls = 0;
        let mut roots = Vec::new();
        let outcome = compute_with_spec_loader(&request, true, |root| {
            calls += 1;
            roots.push(root.to_path_buf());
            quire_rs::Spec::from_path(root)
        })
        .expect("coverage computation");

        assert_eq!(calls, 1, "coverage calls the selected-document loader once");
        assert_eq!(roots, [expected_root], "coverage uses the caller's root");
        assert!(
            !outcome.documents.is_empty(),
            "requested snapshot is retained"
        );
        assert!(
            outcome
                .documents
                .iter()
                .all(|document| { document.content.is_some() ^ document.error.is_some() })
        );
    }

    #[trace("NFR-011-M-2")]
    #[test]
    fn document_snapshot_matches_the_quire_selected_path_set_once() {
        let repository = tempdir().expect("temporary repository");
        let spec = repository.path().join("spec");
        std::fs::create_dir_all(&spec).expect("spec root");
        let selected_a = spec.join("FR-001.md");
        let selected_b = spec.join("FR-002.md");
        let unreadable = spec.join("FR-003.md");
        let ignored = spec.join("ignored.md");
        let hidden = spec.join(".hidden.md");
        let doc_a = "---\nid: FR-001\ntype: FR\n---\n# First\n";
        let doc_b = "---\nid: FR-002\ntype: FR\n---\n# Second\n";
        std::fs::write(&selected_a, doc_a).expect("write first selected doc");
        std::fs::write(&selected_b, doc_b).expect("write second selected doc");
        std::fs::write(&unreadable, [0xff]).expect("write invalid UTF-8 doc");
        std::fs::write(&ignored, "---\nid: FR-004\ntype: FR\n---\n").expect("write ignored doc");
        std::fs::write(&hidden, "---\nid: FR-005\ntype: FR\n---\n").expect("write hidden doc");
        std::fs::write(spec.join(".gitignore"), "ignored.md\n").expect("write ignore rule");

        let reads = document_snapshot(&ScopeRoot::open(repository.path()).expect("scope root"))
            .expect("document snapshot");
        let paths = reads
            .iter()
            .map(|read| read.path.clone())
            .collect::<Vec<_>>();
        let mut expected = vec![selected_a, selected_b, unreadable];
        for path in &mut expected {
            *path = path.canonicalize().expect("canonical selected path");
        }
        expected.sort();

        assert_eq!(paths, expected, "the snapshot must match Quire's exact set");
        assert_eq!(reads.len(), 3, "each selected path has one read result");
        assert!(
            reads
                .iter()
                .all(|read| { read.content.is_some() ^ read.error.is_some() })
        );
        assert_eq!(reads[0].content.as_deref(), Some(doc_a));
        assert_eq!(reads[1].content.as_deref(), Some(doc_b));
        assert!(reads[2].content.is_none());
        assert!(
            reads[2]
                .error
                .as_deref()
                .is_some_and(|error| !error.is_empty())
        );
    }

    /// FR-029-AC-15: the engine's coverage drop error is the typed `QQ-1022`
    /// refusal carrying the engine's records, in the engine's kind tokens.
    #[trace("FR-029-AC-15")]
    #[test]
    fn a_coverage_drop_error_maps_to_the_typed_qq_1022_refusal() {
        use quire_rs::traceability::{DeclarationKind, DroppedDeclarationRef, DroppedDeclarations};
        let error = coverage_error(quire_rs::CoverageError::DeclarationsDropped(
            DroppedDeclarations(vec![
                DroppedDeclarationRef {
                    module: "m1".to_owned(),
                    kind: DeclarationKind::TraceabilitySection,
                    item: "traceability".to_owned(),
                    required_relation_cause: None,
                },
                DroppedDeclarationRef {
                    module: "m2".to_owned(),
                    kind: DeclarationKind::FlowRule,
                    item: "bad".to_owned(),
                    required_relation_cause: None,
                },
            ]),
        ));
        assert_eq!(error.code().as_str(), "QQ-1022");
        assert_eq!(
            error.dropped_declarations_lines().as_deref(),
            Some(
                "module=m1 kind=traceability_section item=traceability\n\
                 module=m2 kind=flow_rule item=bad"
            )
        );
    }

    #[trace("FR-099")]
    #[test]
    fn tc_379_050_a_scope_without_a_document_root_is_named_not_walked() {
        let scratch = crate::testing::Scratch::new("coverage-no-spec");
        // A CLOSED module set naming the checked-in fixture, never `Ambient`.
        // `compute` resolves the module set first and the document root last,
        // so an ambient selection makes the error depend on which modules the
        // machine running the suite happens to have installed: no modules
        // installed yields `ModuleLoad`, an installed set without a model
        // yields `TraceabilityModelUndeclared`, and only a machine with a
        // model installed reaches the condition under test. The fixture module
        // declares a traceability model, so every earlier gate passes and the
        // oracle is a single outcome on every machine.
        let request = Request {
            scope: ScopeRoot::open(scratch.path()).expect("scratch dir"),
            modules: ModuleSelection::Closed(vec![
                crate::ids::ModuleRoot::open(
                    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("tests")
                        .join("fixtures")
                        .join("repo"),
                )
                .expect("the fixture module is checked in"),
            ]),
        };
        let error = compute(&request).expect_err("a scope with no spec/ cannot be reconciled");
        assert_eq!(
            error.code(),
            crate::ErrorCode::DocumentRootMissing,
            "the missing document root must be named, not walked around: {error:?}"
        );
    }
}
