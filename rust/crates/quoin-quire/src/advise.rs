// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Combined Quire inputs for one `quoin advise` invocation (PLAT-2045).

use std::path::Path;

use ix_trace_rs::implements;

use crate::coverage::{self, Request};
use crate::error::Result;
use crate::properties;

/// Coverage and property classification derived from one loaded Quire `Spec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    /// The coverage obligations and diagnostics.
    pub coverage: coverage::Outcome,
    /// Property shapes classified from the coverage snapshot.
    pub properties: properties::Outcome,
}

/// Load caller-selected documents once, then reuse them for advise's property axis.
///
/// # Errors
/// The same failures as [`coverage::compute`] and [`properties::classify`].
#[implements("NFR-011-M-2")]
pub fn compute(request: &Request) -> Result<Inputs> {
    compute_with_spec_loader(request, quire_rs::Spec::from_path)
}

#[implements("NFR-011-M-2")]
fn compute_with_spec_loader(
    request: &Request,
    load_spec: impl FnOnce(&Path) -> quire_rs::Spec,
) -> Result<Inputs> {
    let coverage = coverage::compute_with_spec_loader(request, true, load_spec)?;
    let properties = properties::classify_with_snapshot(
        &properties::Request {
            scope: request.scope.clone(),
            modules: request.modules.clone(),
            documents: Vec::new(),
            archetype: None,
        },
        &coverage.documents,
    )?;
    Ok(Inputs {
        coverage,
        properties,
    })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::*;
    use crate::ids::{ModuleRoot, ScopeRoot};
    use crate::modules::ModuleSelection;
    use ix_trace_rs::trace;

    /// Provenance: PLAT-2045.
    #[trace("NFR-011-M-2")]
    #[test]
    fn advise_reuses_the_one_loaded_spec_after_selected_source_is_removed() {
        let fixture_module = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("repo");
        let source = fixture_module.join("spec/FR-001-example.md");
        let content = std::fs::read_to_string(&source).expect("fixture source");
        let repository = tempfile::tempdir().expect("temporary scope");
        let document_root = repository.path().join("spec");
        std::fs::create_dir_all(&document_root).expect("temporary spec root");
        let selected = document_root.join("FR-001-example.md");
        std::fs::write(&selected, content).expect("write selected document");
        let request = Request {
            scope: ScopeRoot::open(repository.path()).expect("fixture scope"),
            modules: ModuleSelection::Closed(vec![
                ModuleRoot::open(fixture_module).expect("fixture module"),
            ]),
        };
        let expected_root = request.scope.document_root().expect("caller root");
        let mut calls = 0;
        let mut roots = Vec::new();

        let inputs = compute_with_spec_loader(&request, |root| {
            calls += 1;
            roots.push(root.to_path_buf());
            let spec = quire_rs::Spec::from_path(root);
            std::fs::remove_file(&selected).expect("remove source after the Spec load");
            spec
        })
        .expect("coverage and properties reuse one Spec");

        assert_eq!(calls, 1, "advise loads one Spec for the invocation");
        assert_eq!(
            roots,
            [expected_root],
            "advise uses the caller's document root"
        );
        assert_eq!(inputs.properties.report.documents.len(), 1);
        assert_eq!(
            inputs.properties.report.documents[0].document,
            "spec/FR-001-example.md"
        );
        assert_eq!(inputs.properties.report.documents[0].criteria.len(), 2);
    }
}
