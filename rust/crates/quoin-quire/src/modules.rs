// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Module-set resolution and the notices a run produces (quoin#379).
//!
//! Every capability in this crate needs a [`quire_rs::Registry`], and all of
//! them resolve one the same way `quire validate` does — which is why the rule
//! lives here once rather than in each module.
//!
//! ## Notices are returned, not printed
//!
//! quire writes load and extraction diagnostics to **stderr**, and
//! `src/quire/exec.ts` originally ran the child with `stdio: ["ignore",
//! "pipe", "ignore"]`, throwing away exactly the sentence the operator needed
//! (agent-ix/quoin#106). The fix there was to capture stderr and append it to
//! an exception message. That is still lossy: `src/measurement/engine-run.ts`
//! has to split stderr on newlines, skip anything not starting with `{`,
//! `JSON.parse` each line, and then **regex the document path out of the
//! message** because "the engine does not always carry `path` as a field".
//!
//! In process there is no stream to parse. A notice is a value with a typed
//! kind and an optional path, returned alongside the report, and the caller
//! decides what to show.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use aho_corasick::AhoCorasick;
use ix_trace_rs::implements;
use quire_rs::Registry;
use quoin_quire_types::{CoverageMatrixBinder, UnreadableSource};

use crate::error::{Error, Result};
use crate::ids::{ModuleRoot, ScopeRoot};

/// What produced a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum NoticeKind {
    /// A module loaded with something advisory to say (a duplicate archetype,
    /// a manifest without a name, a search path that is not a directory).
    ModuleLoad,
    /// An archetype or manifest did not load; the registry lacks it.
    ModuleFailure,
    /// The corpus walk had something to say about a document.
    Corpus,
    /// The source-symbol walk had something advisory to say about a file.
    SymbolExtraction,
    /// The source-symbol walk could not read or parse a file, or refused a
    /// declared `source_exclude` list, so a test may be missing from it.
    SourceUnreadable,
}

impl NoticeKind {
    /// The stable token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ModuleLoad => "module-load",
            Self::ModuleFailure => "module-failure",
            Self::Corpus => "corpus",
            Self::SymbolExtraction => "symbol-extraction",
            Self::SourceUnreadable => "source-unreadable",
        }
    }
}

/// One thing a run noticed.
///
/// A notice does not stop the run that returns it; anything that does is an
/// [`Error`]. [`NoticeKind::ModuleFailure`] reports a part of a module that is
/// missing from the registry, which a caller may refuse; the others are
/// advisory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Which walk produced it.
    pub kind: NoticeKind,
    /// The engine's own rendering.
    pub message: String,
    /// The file it is about, when it is about one. A field, never something to
    /// be recovered from the message with a regular expression.
    pub path: Option<String>,
}

/// How a run chooses its modules.
///
/// The three arms are `quire validate`'s own resolution order, made explicit:
/// an ambient default is a decision, and one a caller should have to write
/// down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleSelection {
    /// An exact, **closed** set of roots, used in the order given.
    ///
    /// Replaces ambient discovery rather than adding to it (quire-rs#405):
    /// neither `IX_FILAMENT_MODULES_PATH` nor `~/.ix/filament/modules` is
    /// consulted. A module materialized at a pinned revision *and* installed
    /// ambiently was otherwise loaded twice, resolved first-wins, and the
    /// report could not say which copy answered.
    Closed(Vec<ModuleRoot>),
    /// The module rooted at the scope itself, when `<scope>/manifest.yaml`
    /// exists; otherwise ambient discovery.
    ///
    /// Carries the config root as [`Self::Ambient`] does.
    ScopeOrAmbient(Option<PathBuf>),
    /// Ambient discovery only: the roots of `IX_FILAMENT_MODULES_PATH` and
    /// `IX_SCHEMA_PATH`, then the modules installed below the config root that the
    /// caller chose (FR-004), or below the engine's own default without one.
    Ambient(Option<PathBuf>),
}

impl ModuleSelection {
    /// Whether the engine finds the modules of this scope by itself.
    #[must_use]
    pub fn is_ambient(&self, scope: &ScopeRoot) -> bool {
        match self {
            Self::Closed(_) => false,
            Self::ScopeOrAmbient(_) => !scope.as_path().join("manifest.yaml").is_file(),
            Self::Ambient(_) => true,
        }
    }

    /// Load the registry this selection names, collecting its notices.
    ///
    /// # Errors
    /// [`Error::ModuleLoad`] when a named root fails to load, and
    /// [`Error::ModuleSetEmpty`] when a closed set produced no modules — the
    /// state the tolerant engine load reports as a failure while still
    /// returning an **empty** registry, which a caller that ignored
    /// `failures()` then met later as a misleading `UnknownArchetype`.
    pub fn resolve(&self, scope: &ScopeRoot, notices: &mut Vec<Notice>) -> Result<Registry> {
        let registry = match self {
            Self::Closed(roots) => {
                let paths: Vec<&Path> = roots.iter().map(ModuleRoot::as_path).collect();
                let registry =
                    Registry::load_module_set(&paths).map_err(|error| Error::ModuleLoad {
                        // The root that fails alone is the one to name; a set
                        // that fails only together names its first root.
                        path: paths
                            .iter()
                            .find(|path| Registry::load_module(path).is_err())
                            .or(paths.first())
                            .map_or_else(
                                || scope.as_path().to_path_buf(),
                                |path| (*path).to_path_buf(),
                            ),
                        reason: error.to_string(),
                    })?;
                if registry.module_names().count() == 0 {
                    if let Some(failure) = registry.failures().first() {
                        return Err(Error::ModuleLoad {
                            path: failure.path.clone(),
                            reason: failure.reason.clone(),
                        });
                    }
                    return Err(Error::ModuleSetEmpty {
                        requested: roots.len(),
                    });
                }
                registry
            }
            Self::ScopeOrAmbient(_) if !self.is_ambient(scope) => {
                let root = scope.as_path();
                let registry = Registry::load_module(root).map_err(|error| Error::ModuleLoad {
                    path: root.to_path_buf(),
                    reason: error.to_string(),
                })?;
                if registry.module_names().count() == 0 {
                    if let Some(failure) = registry.failures().first() {
                        return Err(Error::ModuleLoad {
                            path: failure.path.clone(),
                            reason: failure.reason.clone(),
                        });
                    }
                    return Err(Error::ModuleSetEmpty { requested: 1 });
                }
                registry
            }
            Self::ScopeOrAmbient(home) | Self::Ambient(home) => {
                let registry = home.as_deref().map_or_else(Registry::from_env, |home| {
                    let roots = search_roots(home);
                    Registry::load_from(&roots.iter().map(PathBuf::as_path).collect::<Vec<_>>())
                });
                registry.map_err(|error| Error::ModuleLoad {
                    path: scope.as_path().to_path_buf(),
                    reason: error.to_string(),
                })?
            }
        };
        collect(NoticeKind::ModuleLoad, registry.diagnostics(), notices);
        for failure in registry.failures() {
            notices.push(Notice {
                kind: NoticeKind::ModuleFailure,
                message: format!(
                    "archetype '{}' in module '{}' did not load: {}",
                    failure.archetype, failure.module, failure.reason
                ),
                path: Some(failure.path.display().to_string()),
            });
        }
        Ok(registry)
    }
}

/// Where [`Registry::from_env`] looks for modules, with this config root in place of
/// `IX_HOME`.
#[implements("FR-004-AC-5")]
fn search_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = ["IX_FILAMENT_MODULES_PATH", "IX_SCHEMA_PATH"]
        .into_iter()
        .filter_map(std::env::var_os)
        .flat_map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
        .filter(|root| !root.as_os_str().is_empty())
        .collect();
    roots.push(home.join("filament").join("modules"));
    roots
}

/// Refuse when any traceability declaration of the selected modules was
/// dropped at load (FR-029, quire-rs FR-058-AC-47).
///
/// Every code path that reads the merged traceability model asks this first,
/// before it reads the model and before any absent-model check: a model that
/// lost declarations, or lost all of them and so reads as absent, must not be
/// computed over.
///
/// # Errors
/// [`Error::TraceabilityDeclarationsDropped`] naming every dropped declaration.
pub fn require_complete_model(registry: &Registry) -> Result<()> {
    registry.require_complete_model().map_err(Error::from)
}

/// Permit the design matrix to keep valid rows when required relations are
/// dropped only for undeclared endpoint record keys. Invalid or conflicting
/// required relations, and every other dropped declaration, remain fatal.
///
/// # Errors
/// Returns [`Error::TraceabilityDeclarationsDropped`] when a dropped declaration
/// is not a relation dropped for an undeclared endpoint record key.
#[implements("FR-193-AC-10")]
#[implements("FR-193-AC-11")]
#[implements("FR-165-AC-21")]
#[implements("FR-206-AC-2")]
pub fn require_design_matrix_compatible_model(registry: &Registry) -> Result<()> {
    let has_non_partial_relation_drop = registry.dropped_declarations().any(|(_, declaration)| {
        declaration.kind != quire_rs::traceability::DeclarationKind::RequiredRelation
            || declaration.required_relation_cause
                != Some(quire_rs::traceability::RequiredRelationDropCause::UndeclaredRecordKey)
    });
    if has_non_partial_relation_drop {
        require_complete_model(registry)?;
    }
    Ok(())
}

/// The source files that the symbol walk could not read or parse, each with the
/// criteria whose own id, or that of a test case in their row, its bytes hold, and the
/// names of the tests in `tests` that they contain.
///
/// A trace tag binds the exact id that it writes out, and a range binds none, so a
/// file without the id holds no tag for it.
#[implements("FR-030-AC-49", "FR-030-AC-62")]
pub(crate) fn unreadable_sources(
    scope: &ScopeRoot,
    notices: &[Notice],
    obligations: &[quire_rs::Obligation],
    tests: &[CoverageMatrixBinder],
) -> Vec<UnreadableSource> {
    let is_unread = |notice: &&Notice| notice.kind == NoticeKind::SourceUnreadable;
    let unread: Vec<&Notice> = notices.iter().filter(is_unread).collect();
    if unread.is_empty() {
        return Vec::new();
    }
    let rows = obligations.iter().flat_map(|row| {
        let ids = row.target_ids.iter().chain([&row.id]);
        ids.map(|id| (id, &row.id))
    });
    let (ids, criteria): (Vec<&String>, Vec<&String>) = rows.unzip();
    // Without a search every file may hold every tag, which is the stricter answer.
    let search = AhoCorasick::new(ids).ok();
    let names: BTreeSet<&str> = tests.iter().map(|it| it.qualified_name.as_str()).collect();
    let names: Vec<&str> = names.into_iter().collect();
    let words = AhoCorasick::new(names.iter().map(|name| last_word(name))).ok();
    let named_in = |bytes: &[u8]| -> BTreeSet<String> {
        let is_word =
            |at: Option<&u8>| at.is_some_and(|it| it.is_ascii_alphanumeric() || *it == b'_');
        let found = words
            .iter()
            .flat_map(|words| words.find_overlapping_iter(bytes));
        let found = found.filter(|at| {
            let before = at.start().checked_sub(1).and_then(|it| bytes.get(it));
            !is_word(before) && !is_word(bytes.get(at.end()))
        });
        let words = found.filter_map(|at| names.get(at.pattern().as_usize()));
        words.map(|name| (*name).to_owned()).collect()
    };
    let held_by = |bytes: &[u8]| {
        let search = search.as_ref().filter(|_| !bytes.contains(&0))?;
        // `FR-1-AC-1` is not in `FR-1-AC-12`.
        let is_whole = |end: usize| !bytes.get(end).is_some_and(u8::is_ascii_digit);
        let found = search.find_overlapping_iter(bytes);
        let found = found.filter(|at| is_whole(at.end()));
        let tagged = found.filter_map(|at| criteria.get(at.pattern().as_usize()));
        Some(tagged.map(|criterion| (*criterion).clone()).collect())
    };
    let paths = unread.iter().filter_map(|notice| notice.path.as_ref());
    let files = paths.map(|path| {
        let bytes = std::fs::read(scope.as_path().join(path)).ok();
        UnreadableSource {
            path: path.clone(),
            criteria: bytes.as_deref().and_then(held_by),
            names: bytes.as_deref().map_or_default(named_in),
        }
    });
    files.collect()
}

/// The name a test has in its own file: `works` of `tests::works` and `Pump.works`. A
/// title with spaces is taken whole.
fn last_word(name: &str) -> &str {
    if name.contains(char::is_whitespace) {
        return name;
    }
    name.rsplit([':', '.']).next().unwrap_or(name)
}

/// Collect what the source-symbol walk said, keeping the files it could not
/// read apart from the advisory rest.
#[implements("FR-030-AC-49")]
pub(crate) fn collect_symbol_walk(
    diagnostics: &[quire_rs::symbols::SymbolDiagnostic],
    notices: &mut Vec<Notice>,
) {
    use quire_rs::symbols::DiagnosticSeverity;
    notices.extend(diagnostics.iter().map(|diagnostic| Notice {
        kind: match diagnostic.severity {
            DiagnosticSeverity::Error => NoticeKind::SourceUnreadable,
            DiagnosticSeverity::Warning => NoticeKind::SymbolExtraction,
        },
        message: diagnostic.reason.clone(),
        path: Some(diagnostic.path.clone()),
    }));
}

/// Fold engine diagnostics into notices.
pub(crate) fn collect(
    kind: NoticeKind,
    diagnostics: &[quire_rs::Diagnostic],
    notices: &mut Vec<Notice>,
) {
    for diagnostic in diagnostics {
        notices.push(Notice {
            kind,
            message: diagnostic.to_string(),
            path: None,
        });
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[trace("FR-096")]
    #[test]
    fn tc_379_040_notice_kinds_have_distinct_stable_tokens() {
        let kinds = [
            NoticeKind::ModuleLoad,
            NoticeKind::ModuleFailure,
            NoticeKind::Corpus,
            NoticeKind::SymbolExtraction,
            NoticeKind::SourceUnreadable,
        ];
        let mut tokens: Vec<&str> = kinds.iter().map(|k| k.as_str()).collect();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), kinds.len());
    }

    /// The bytes of an unread file say which criteria it may hold a tag for: by the
    /// criterion's own id or a test case of its row, not by a longer id, a range or
    /// a file without text.
    #[trace("FR-030-AC-49")]
    #[test]
    fn an_unread_file_holds_the_criteria_whose_ids_its_bytes_hold() {
        // The file, its bytes unless it is gone, and the criteria it may hold.
        type Case = (
            &'static str,
            Option<&'static [u8]>,
            Option<&'static [&'static str]>,
        );
        let root = tempdir();
        let row = |id: &str, cases: &[&str]| quire_rs::Obligation {
            source: "criteria".to_owned(),
            id: id.to_owned(),
            document: "spec/FR-001.md".to_owned(),
            statement: "it works".to_owned(),
            method: None,
            parameters: std::collections::BTreeMap::new(),
            criticality: None,
            target_ids: cases.iter().map(|case| (*case).to_owned()).collect(),
        };
        let rows = [
            row("FR-001-AC-1", &["TC-001"]),
            row("FR-001-AC-12", &["TC-001", "TC-002"]),
            row("FR-001-AC-3", &[]),
        ];
        let files: [Case; 9] = [
            (
                "own.rs",
                Some(b"trace(\"FR-001-AC-1\") \xff"),
                Some(&["FR-001-AC-1"]),
            ),
            ("end.rs", Some(b"\xffFR-001-AC-1"), Some(&["FR-001-AC-1"])),
            (
                "long.rs",
                Some(b"\xffFR-001-AC-12."),
                Some(&["FR-001-AC-12"]),
            ),
            (
                "case.rs",
                Some(b"\xffTC-001,TC-0021"),
                Some(&["FR-001-AC-1", "FR-001-AC-12"]),
            ),
            (
                "list.rs",
                Some(b"\xff\"FR-001-AC-3\", \"TC-002\""),
                Some(&["FR-001-AC-12", "FR-001-AC-3"]),
            ),
            ("range.rs", Some(b"\xffFR-001-AC-2..FR-001-AC-4"), Some(&[])),
            ("none.rs", Some(b"\xff"), Some(&[])),
            ("utf16.rs", Some(b"\xff\xfeF\0R\0-\0"), None),
            ("gone.rs", None, None),
        ];
        let mut notices = vec![Notice {
            kind: NoticeKind::SymbolExtraction,
            message: "advisory".to_owned(),
            path: Some("own.rs".to_owned()),
        }];
        for (name, bytes, _) in files {
            if let Some(bytes) = bytes {
                std::fs::write(root.join(name), bytes).expect("fixture file");
            }
            notices.push(Notice {
                kind: NoticeKind::SourceUnreadable,
                message: "unreadable".to_owned(),
                path: Some(name.to_owned()),
            });
        }
        let scope = ScopeRoot::open(&root).expect("directory exists");
        let expected: Vec<UnreadableSource> = files
            .iter()
            .map(|(name, _, ids)| UnreadableSource {
                names: BTreeSet::new(),
                path: (*name).to_owned(),
                criteria: ids.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
            })
            .collect();
        assert_eq!(unreadable_sources(&scope, &notices, &rows, &[]), expected);
    }

    /// An unread file may hold a second test of each name that its bytes hold as a
    /// whole word, whatever the module or class before it.
    #[trace("FR-030-AC-62")]
    #[test]
    fn an_unread_file_holds_the_test_names_that_its_bytes_hold() {
        let root = tempdir();
        let test = |name: &str| CoverageMatrixBinder {
            path: "tests/a.rs".to_owned(),
            line: 1,
            column: 1,
            qualified_name: name.to_owned(),
            kind: "function".to_owned(),
            ignored: false,
            gated: false,
        };
        let tests = ["works", "tests::runs", "Pump.stops", "opens the valve"].map(test);
        let scope = ScopeRoot::open(&root).expect("directory exists");
        for (bytes, expected) in [
            ("fn works() {", &["works"][..]),
            ("fn works_well() { it_works(); }", &[]),
            (
                "fn runs() {} def stops(self):",
                &["Pump.stops", "tests::runs"],
            ),
            ("it('opens the valve', () => {", &["opens the valve"]),
            ("it('opens it')", &[]),
        ] {
            std::fs::write(root.join("b.rs"), bytes).expect("fixture file");
            let notices = [Notice {
                kind: NoticeKind::SourceUnreadable,
                message: "unreadable".to_owned(),
                path: Some("b.rs".to_owned()),
            }];
            let found = unreadable_sources(&scope, &notices, &[], &tests);
            let names: Vec<&String> = found.iter().flat_map(|it| &it.names).collect();
            assert_eq!(names, expected, "{bytes}");
        }
    }

    #[trace("FR-096")]
    #[test]
    fn tc_379_041_a_closed_set_naming_nothing_loadable_is_refused_by_name() {
        let scope = tempdir();
        let empty = scope.join("empty-module");
        std::fs::create_dir_all(&empty).expect("fixture dir");
        let selection =
            ModuleSelection::Closed(vec![ModuleRoot::open(&empty).expect("directory exists")]);
        let scope = ScopeRoot::open(&scope).expect("directory exists");
        let mut notices = Vec::new();
        let error = selection
            .resolve(&scope, &mut notices)
            .expect_err("an empty module directory declares nothing");
        assert!(
            matches!(
                error.code(),
                crate::ErrorCode::ModuleSetEmpty | crate::ErrorCode::ModuleLoad
            ),
            "got {error:?}"
        );
    }

    /// A scratch directory removed by the process that made it. Deliberately
    /// local rather than a `tempfile` dependency: two tests need it.
    fn tempdir() -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!(
            "quoin-quire-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch dir");
        base
    }
}
