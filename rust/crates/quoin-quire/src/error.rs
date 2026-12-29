// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The crate's one error boundary (quoin#379, EPIC #373 FR-096).
//!
//! One `thiserror` enum, one stable code per distinguishable condition. The
//! **variant set is the API**: every state a caller must tell apart — "quire
//! has no traceability model" from "this document names no archetype" from
//! "the payload outgrew its ceiling" — is its own variant with typed fields,
//! so a caller branches on a discriminant instead of matching on prose.
//!
//! This replaces three separate TypeScript failure vocabularies that the
//! subprocess boundary forced apart:
//!
//! - `src/quire/exec.ts`'s three-way termination taxonomy (non-zero exit /
//!   signal / never-spawned), which existed only because a child process can
//!   die in ways a function call cannot;
//! - `src/quire/contract.ts`'s `VersionPremiseFailure`;
//! - `src/quire/validate.ts`'s `ContractViolation`.
//!
//! The first of those three is **gone, not ported**: an in-process call has no
//! exit status, no signal, and no `ENOBUFS`. What survives from it is the
//! resource bound it carried — see [`Error::PayloadTooLarge`] and
//! [`crate::payload::PayloadLimit`].

use std::path::PathBuf;

/// Stable machine code for one [`Error`] condition.
///
/// Codes are **never renamed and never reused**. A consumer (a CLI surface, a
/// stored diagnostic, a future `quoin-core` IPC envelope) keys on these; the
/// `Display` message is prose and may be reworded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// The scope argument does not resolve to a directory.
    ScopeNotADirectory,
    /// `<scope>/spec` is missing, so there is no document root.
    DocumentRootMissing,
    /// A supplied path escaped the root it was resolved against.
    PathEscapesRoot,
    /// A filesystem read or metadata call failed.
    Io,
    /// A module root did not load.
    ModuleLoad,
    /// A module set resolved to zero modules.
    ModuleSetEmpty,
    /// No module in scope declares a `traceability:` model.
    TraceabilityModelUndeclared,
    /// Declarations of the selected modules were dropped at load.
    TraceabilityDeclarationsDropped,
    /// The linked engine has no symbol adapter for a language the tree holds.
    ExtractionUnavailable,
    /// A document's frontmatter carries no `type`.
    ArchetypeUndeclared,
    /// A document names an archetype no loaded module registers.
    ArchetypeUnknown,
    /// The named exact clause-set version is not loaded.
    ClauseSetNotLoaded,
    /// Two clause-set versions could not be compared.
    ClauseSetNotComparable,
    /// One module declares an exact clause-set or crosswalk-set version more
    /// than once.
    ClauseSetRepeated,
    /// A `KEY=VALUE` context entry is malformed.
    ContextEntryMalformed,
    /// A context dimension was supplied more than once.
    ContextKeyDuplicated,
    /// A payload exceeded its byte ceiling.
    PayloadTooLarge,
    /// A payload is not valid JSON.
    PayloadNotJson,
    /// A payload is valid JSON but not the shape the engine's type declares.
    PayloadShape,
    /// The assurance export could not be built or read.
    Assurance,
    /// A supplied document did not satisfy the published `assurance-v1` schema.
    AssuranceContract,
    /// The vendored `assurance-v1` schema did not compile.
    VendoredSchemaInvalid,
    /// A stored payload names an engine older than this build requires.
    EnginePremise,
    /// A stored payload names a different engine object id.
    EngineRevisionMismatch,
    /// The FR-032 audit of the retained runs could not be built.
    AuditFailed,
    /// The declared design relations could not be joined.
    DesignJoin,
}

impl ErrorCode {
    /// The stable wire token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ScopeNotADirectory => "QQ-1001",
            Self::DocumentRootMissing => "QQ-1002",
            Self::PathEscapesRoot => "QQ-1003",
            Self::Io => "QQ-1004",
            Self::ModuleLoad => "QQ-1010",
            Self::ModuleSetEmpty => "QQ-1011",
            Self::TraceabilityModelUndeclared => "QQ-1020",
            Self::TraceabilityDeclarationsDropped => "QQ-1022",
            Self::ExtractionUnavailable => "QQ-1021",
            Self::ArchetypeUndeclared => "QQ-1030",
            Self::ArchetypeUnknown => "QQ-1031",
            Self::ClauseSetNotLoaded => "QQ-1040",
            Self::ClauseSetNotComparable => "QQ-1041",
            Self::ContextEntryMalformed => "QQ-1042",
            Self::ContextKeyDuplicated => "QQ-1043",
            Self::ClauseSetRepeated => "QQ-1044",
            Self::PayloadTooLarge => "QQ-1050",
            Self::PayloadNotJson => "QQ-1051",
            Self::PayloadShape => "QQ-1052",
            Self::Assurance => "QQ-1060",
            Self::AssuranceContract => "QQ-1063",
            Self::VendoredSchemaInvalid => "QQ-1064",
            Self::EnginePremise => "QQ-1080",
            Self::EngineRevisionMismatch => "QQ-1081",
            Self::AuditFailed => "QQ-1090",
            Self::DesignJoin => "QQ-1110",
        }
    }

    /// Every code, in declaration order.
    ///
    /// Written out rather than derived so the catalog is reviewable, and
    /// covered by a test that every variant appears exactly once — the check a
    /// hand-written list otherwise lacks.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::ScopeNotADirectory,
            Self::DocumentRootMissing,
            Self::PathEscapesRoot,
            Self::Io,
            Self::ModuleLoad,
            Self::ModuleSetEmpty,
            Self::TraceabilityModelUndeclared,
            Self::TraceabilityDeclarationsDropped,
            Self::ExtractionUnavailable,
            Self::ArchetypeUndeclared,
            Self::ArchetypeUnknown,
            Self::ClauseSetNotLoaded,
            Self::ClauseSetNotComparable,
            Self::ClauseSetRepeated,
            Self::ContextEntryMalformed,
            Self::ContextKeyDuplicated,
            Self::PayloadTooLarge,
            Self::PayloadNotJson,
            Self::PayloadShape,
            Self::Assurance,
            Self::AssuranceContract,
            Self::VendoredSchemaInvalid,
            Self::EnginePremise,
            Self::EngineRevisionMismatch,
            Self::AuditFailed,
            Self::DesignJoin,
        ]
    }

    /// Resolve a wire token back to its code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::all().iter().copied().find(|c| c.as_str() == code)
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Everything this crate can refuse to do.
///
/// No `anyhow`, no `Box<dyn Error>`: a consumer of `quoin-quire` is the
/// TypeScript-replacing engine path, and it decides what to report from the
/// discriminant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The scope argument does not resolve to a directory.
    #[error("scope '{}' is not a directory", path.display())]
    ScopeNotADirectory {
        /// The path as resolved.
        path: PathBuf,
    },

    /// `<scope>/spec` is missing.
    ///
    /// Named rather than folded into an empty report: silently walking the
    /// whole repository instead is how a repository-wide crawl once survived
    /// unnoticed (quire-rs#113).
    #[error(
        "no document root at '{}': spec documents live in `spec/` under the scope; \
         point the scope at the repository root, or create spec/",
        path.display()
    )]
    DocumentRootMissing {
        /// The document root that was looked for.
        path: PathBuf,
    },

    /// A supplied path resolved outside the root it was taken relative to.
    #[error("path '{}' resolves outside root '{}'", path.display(), root.display())]
    PathEscapesRoot {
        /// The offending path.
        path: PathBuf,
        /// The root it had to stay within.
        root: PathBuf,
    },

    /// A filesystem operation failed.
    ///
    /// `reason` is `std::io::Error`'s rendering: `io::Error` is neither `Clone`
    /// nor `PartialEq`, and the path is the field a caller acts on.
    #[error("could not read '{}': {reason}", path.display())]
    Io {
        /// The path that could not be read.
        path: PathBuf,
        /// The operating system's reason.
        reason: String,
    },

    /// A module root did not load.
    #[error("module load failed at '{}': {reason}", path.display())]
    ModuleLoad {
        /// The module root.
        path: PathBuf,
        /// The engine's load failure reason.
        reason: String,
    },

    /// A module set resolved to zero modules.
    #[error("no module loaded from the {requested} requested module root(s)")]
    ModuleSetEmpty {
        /// How many roots were asked for.
        requested: usize,
    },

    /// No active module declares a `traceability:` model.
    ///
    /// The exact condition whose diagnostic `stdio: ["ignore", "pipe",
    /// "ignore"]` used to discard (agent-ix/quoin#106). In process it is a
    /// variant, so it cannot be thrown away by a stream configuration.
    #[error(
        "no module in scope declares a `traceability:` model, so there is nothing to \
         reconcile; run `quoin module ensure-defaults` to install the default modules, \
         install a module that declares one (e.g. spec-artifacts-process) or name one \
         explicitly"
    )]
    TraceabilityModelUndeclared,

    /// Declarations of the selected modules failed to load, so the merged
    /// traceability model is not the one the modules declared (quire-rs
    /// FR-058-AC-47).
    ///
    /// Every computation over that model refuses with this instead of
    /// answering from a model that silently lost rules: a short rule set reads
    /// as a clean result. Distinct from [`Self::TraceabilityModelUndeclared`]
    /// because the remedy is repairing the named declarations, not declaring a
    /// model. The message carries one line per dropped declaration.
    #[error(
        "{}: {} traceability declaration(s) were dropped at load, so no result is computed:\n{}",
        ErrorCode::TraceabilityDeclarationsDropped,
        dropped.len(),
        render_dropped(dropped)
    )]
    TraceabilityDeclarationsDropped {
        /// Every dropped declaration, in the engine's order.
        dropped: Vec<DroppedDeclaration>,
    },

    /// The linked engine has no symbol adapter for a language the tree holds
    /// source in (quire-rs FR-051-AC-29).
    ///
    /// Its counts and per-test relations would silently omit those files, so
    /// the engine refuses and so does quoin: a zero here would read exactly
    /// like tests that were never written. Distinct from every other refusal
    /// because the remedy is rebuilding the engine with the matching symbol
    /// feature, not changing the repository.
    #[error(
        "this build cannot extract symbols for: {}; the result would silently omit \
         those files (rebuild with the matching `*-symbols` Cargo feature)",
        languages.join(", ")
    )]
    ExtractionUnavailable {
        /// The unavailable languages, sorted, as the engine spells them.
        languages: Vec<String>,
    },

    /// A document's frontmatter carries no `type`.
    #[error("{document}: required 'type' is missing from frontmatter")]
    ArchetypeUndeclared {
        /// The document, as the caller named it.
        document: String,
    },

    /// A document names an archetype no loaded module registers.
    #[error("{document}: unknown type '{archetype}' (no archetype registered for it)")]
    ArchetypeUnknown {
        /// The document, as the caller named it.
        document: String,
        /// The archetype name that resolved to nothing.
        archetype: String,
    },

    /// The named exact clause-set version is not loaded.
    #[error("clause set {authority}/{id}/{version} is not loaded; available: {available}")]
    ClauseSetNotLoaded {
        /// Requested authority.
        authority: String,
        /// Requested set id.
        id: String,
        /// Requested exact version.
        version: String,
        /// What the registry does hold, comma separated, or `none`.
        available: String,
    },

    /// Two clause-set versions could not be compared.
    #[error("clause sets are not comparable: {reason}")]
    ClauseSetNotComparable {
        /// The engine's reason.
        reason: String,
    },

    /// One module declares an exact clause-set version more than once.
    ///
    /// The set then has no single content: the first or the last file would
    /// decide the clauses, their roles and their outputs.
    #[error(
        "module `{module}` at '{}' declares {kind} {key} more than once: in {}; \
         keep one declaration",
        root.display(),
        files.join(" and in ")
    )]
    ClauseSetRepeated {
        /// The module's declared name.
        module: String,
        /// The module root.
        root: PathBuf,
        /// `clause set` or `crosswalk set`.
        kind: &'static str,
        /// The exact key of the set, `authority/id@version`.
        key: String,
        /// The declaring files as the manifest lists them, in its order.
        files: Vec<String>,
    },

    /// A `KEY=VALUE` context entry is malformed.
    #[error("context entry '{entry}' must be a non-empty KEY=VALUE")]
    ContextEntryMalformed {
        /// The entry, verbatim.
        entry: String,
    },

    /// A context dimension was supplied more than once.
    #[error("context declares '{key}' more than once")]
    ContextKeyDuplicated {
        /// The duplicated dimension.
        key: String,
    },

    /// A payload exceeded its byte ceiling.
    ///
    /// The in-process successor to the `ENOBUFS` message in
    /// `src/quire/exec.ts`. A library call cannot be killed by Node for
    /// outgrowing a pipe buffer, but a payload read off disk or encoded into
    /// memory is still unbounded input, so the ceiling stays (rust-review §11).
    #[error(
        "{subject} is {observed} bytes, over the {limit}-byte ceiling; raise the \
         PayloadLimit deliberately if the corpus has genuinely grown"
    )]
    PayloadTooLarge {
        /// What was being read or written.
        subject: String,
        /// Bytes observed, or the ceiling plus one when the size was only
        /// known to exceed it.
        observed: u64,
        /// The ceiling in force.
        limit: u64,
    },

    /// A payload is not valid JSON.
    #[error("{subject} is not valid JSON: {reason}")]
    PayloadNotJson {
        /// What was being read.
        subject: String,
        /// `serde_json`'s reason, which names line and column.
        reason: String,
    },

    /// A payload is valid JSON but not the shape the engine's own type states.
    ///
    /// This is the whole of what `validate.ts`'s `ContractViolation` reported,
    /// minus the vendored schema: the type the payload is read into is the
    /// engine's, so "the shape quoin expects" and "the shape quire emits" are
    /// one declaration and cannot drift apart.
    #[error("{subject} does not match the {shape} the linked engine declares: {reason}")]
    PayloadShape {
        /// What was being read.
        subject: String,
        /// The engine type it was read into.
        shape: &'static str,
        /// `serde_json`'s reason, which names the failing field and position.
        reason: String,
    },

    /// The assurance export could not be built or read.
    ///
    /// Wraps the engine's own fail-closed reader verbatim
    /// (`quire_rs::AssuranceError`). quoin does not restate its refusals.
    #[error("assurance: {0}")]
    Assurance(#[from] quire_rs::AssuranceError),

    /// A supplied document did not satisfy the published `assurance-v1` schema.
    ///
    /// Distinct from [`Self::Assurance`] because the two answer different
    /// questions about different inputs. `Assurance` is the engine's reader
    /// refusing an export under the caller's **premises** — which module at
    /// which version produced it. This is the schema check
    /// `src/quire/validate.ts:99` performed for a caller that has no premises
    /// to state, and it says only that the shape is not the published one.
    ///
    /// `violations` is the port of `ContractViolation.errors`: one line per
    /// failing instance path. Its **wording, count and order are not
    /// contractual** (quoin#403) — only the refusal itself is.
    #[error(
        "the document does not satisfy the published assurance-v1 contract \
         ({} failure(s)). This is a shape drift between the producer of the \
         export and the contract quoin pins, not a defect in the reader",
        violations.len()
    )]
    AssuranceContract {
        /// One `<instance path>: <reason>` line per failure. Not contractual.
        violations: Vec<String>,
    },

    /// The vendored `assurance-v1` schema did not compile.
    ///
    /// A defect in this repository, never ordinary data: the document is a
    /// committed artifact reached through `include_str!`.
    #[error("vendored schema {} did not compile: {detail}", path.display())]
    VendoredSchemaInvalid {
        /// The committed document.
        path: PathBuf,
        /// What the compiler said. Not contractual.
        detail: String,
    },

    /// A stored payload names an engine this build will not read.
    ///
    /// The successor to `checkVersionPremise`, and narrower by construction:
    /// for a payload this process just computed the premise is a **compile-time
    /// fact** (see [`crate::engine`]). It survives only for payloads read back
    /// from disk, which were produced by some other build.
    #[error(
        "{subject} was produced by engine {found}, older than the {required} this build \
         reads; re-run the measurement rather than reinterpreting the artifact"
    )]
    EnginePremise {
        /// What was being read.
        subject: String,
        /// The engine version the artifact names, or `unknown`.
        found: String,
        /// The minimum this build accepts.
        required: String,
    },

    /// A stored payload was produced by a **different** engine object id.
    ///
    /// Separate from [`Self::EnginePremise`] because a revision is not
    /// ordered: the artifact's engine may be newer, older, or on a side
    /// branch, and only equality is knowable. Reporting that as "older" would
    /// be a claim the data does not support.
    #[error(
        "{subject} was produced by engine revision {found}; this build links {required}. \
         Revisions are comparable only by equality, so re-run the measurement rather \
         than assuming which is ahead"
    )]
    EngineRevisionMismatch {
        /// The object id the artifact names.
        found: String,
        /// The object id this build links.
        required: String,
        /// What was being read.
        subject: String,
    },

    /// The FR-032 audit the retained-evidence bridge runs could not be built.
    #[error("the retained-run audit could not be built: {code}: {reason}")]
    AuditFailed {
        /// The auditor's own stable code.
        code: quoin_auditor::AuditorErrorCode,
        /// The auditor's reason.
        reason: String,
    },

    /// The declared design relations could not be joined.
    #[error("design relation join failed: {reason}")]
    DesignJoin {
        /// The engine's reason.
        reason: String,
    },

    /// A `design_relations` entry names no required relation.
    #[error("design_relations entry '{name}' names no declared relation")]
    DesignMatrixUnknownRelation {
        /// The entry as declared.
        name: String,
    },
}

impl Error {
    /// The stable code for this condition.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::ScopeNotADirectory { .. } => ErrorCode::ScopeNotADirectory,
            Self::DocumentRootMissing { .. } => ErrorCode::DocumentRootMissing,
            Self::PathEscapesRoot { .. } => ErrorCode::PathEscapesRoot,
            Self::Io { .. } => ErrorCode::Io,
            Self::ModuleLoad { .. } => ErrorCode::ModuleLoad,
            Self::ModuleSetEmpty { .. } => ErrorCode::ModuleSetEmpty,
            Self::TraceabilityModelUndeclared => ErrorCode::TraceabilityModelUndeclared,
            Self::TraceabilityDeclarationsDropped { .. } => {
                ErrorCode::TraceabilityDeclarationsDropped
            }
            Self::ExtractionUnavailable { .. } => ErrorCode::ExtractionUnavailable,
            Self::ArchetypeUndeclared { .. } => ErrorCode::ArchetypeUndeclared,
            Self::ArchetypeUnknown { .. } => ErrorCode::ArchetypeUnknown,
            Self::ClauseSetNotLoaded { .. } => ErrorCode::ClauseSetNotLoaded,
            Self::ClauseSetNotComparable { .. } => ErrorCode::ClauseSetNotComparable,
            Self::ClauseSetRepeated { .. } => ErrorCode::ClauseSetRepeated,
            Self::ContextEntryMalformed { .. } => ErrorCode::ContextEntryMalformed,
            Self::ContextKeyDuplicated { .. } => ErrorCode::ContextKeyDuplicated,
            Self::PayloadTooLarge { .. } => ErrorCode::PayloadTooLarge,
            Self::PayloadNotJson { .. } => ErrorCode::PayloadNotJson,
            Self::PayloadShape { .. } => ErrorCode::PayloadShape,
            Self::Assurance(_) => ErrorCode::Assurance,
            Self::AssuranceContract { .. } => ErrorCode::AssuranceContract,
            Self::VendoredSchemaInvalid { .. } => ErrorCode::VendoredSchemaInvalid,
            Self::EnginePremise { .. } => ErrorCode::EnginePremise,
            Self::EngineRevisionMismatch { .. } => ErrorCode::EngineRevisionMismatch,
            Self::AuditFailed { .. } => ErrorCode::AuditFailed,
            Self::DesignJoin { .. } | Self::DesignMatrixUnknownRelation { .. } => {
                ErrorCode::DesignJoin
            }
        }
    }
}

/// One traceability declaration the engine dropped at load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedDeclaration {
    /// The module that declared it.
    pub module: String,
    /// The engine's kind token (`flow_rule`, `trace_target`, ...). A section
    /// that could not be read at all is `traceability_section`.
    pub kind: String,
    /// The declaration's name, value or position, as the engine records it.
    pub item: String,
}

impl DroppedDeclaration {
    /// The one-line form: `module=<module> kind=<kind> item=<item>`.
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "module={} kind={} item={}",
            self.module, self.kind, self.item
        )
    }
}

fn render_dropped(dropped: &[DroppedDeclaration]) -> String {
    dropped
        .iter()
        .map(DroppedDeclaration::line)
        .collect::<Vec<_>>()
        .join("\n")
}

impl Error {
    /// The `dropped_declarations` envelope value for a
    /// [`Self::TraceabilityDeclarationsDropped`]: one line per drop, engine
    /// order. `None` for every other condition.
    #[must_use]
    pub fn dropped_declarations_lines(&self) -> Option<String> {
        match self {
            Self::TraceabilityDeclarationsDropped { dropped } => Some(render_dropped(dropped)),
            _ => None,
        }
    }
}

impl From<quire_rs::traceability::DroppedDeclarations> for Error {
    fn from(error: quire_rs::traceability::DroppedDeclarations) -> Self {
        Self::TraceabilityDeclarationsDropped {
            dropped: error
                .0
                .into_iter()
                .map(|drop| DroppedDeclaration {
                    module: drop.module,
                    kind: drop.kind.as_str().to_owned(),
                    item: drop.item,
                })
                .collect(),
        }
    }
}

impl From<quire_rs::symbols::ExtractionUnavailable> for Error {
    fn from(error: quire_rs::symbols::ExtractionUnavailable) -> Self {
        Self::ExtractionUnavailable {
            languages: error
                .languages
                .iter()
                .map(|language| language.as_str().to_owned())
                .collect(),
        }
    }
}

/// This crate's result alias.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;
    use std::collections::BTreeSet;

    #[trace("FR-096")]
    #[test]
    fn tc_379_001_every_code_is_unique_and_round_trips() {
        let codes: BTreeSet<&str> = ErrorCode::all().iter().map(|c| c.as_str()).collect();
        assert_eq!(
            codes.len(),
            ErrorCode::all().len(),
            "two ErrorCode variants share a wire token"
        );
        for code in ErrorCode::all() {
            assert_eq!(ErrorCode::from_code(code.as_str()), Some(*code));
        }
        assert_eq!(ErrorCode::from_code("QQ-9999"), None);
    }

    #[trace("FR-096")]
    #[test]
    fn tc_379_003_engine_extraction_unavailable_keeps_its_code_and_language_order() {
        let engine = quire_rs::symbols::ExtractionUnavailable {
            languages: vec![
                quire_rs::traceability::SourceLanguage::Python,
                quire_rs::traceability::SourceLanguage::Typescript,
                quire_rs::traceability::SourceLanguage::Shell,
            ],
        };
        let error = Error::from(engine);
        assert_eq!(error.code().as_str(), "QQ-1021");
        assert!(matches!(
            &error,
            Error::ExtractionUnavailable { languages }
                if languages == &["python", "typescript", "shell"]
        ));
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one sample per error variant, so the list grows with the catalogue"
    )]
    #[trace("FR-096")]
    #[test]
    fn tc_379_002_each_variant_reports_its_own_code() {
        // One representative per code, so a copy-paste in `Error::code` that
        // maps two variants to one token fails here. The set built from the
        // samples must be as large as the sample list.
        let samples = [
            Error::ScopeNotADirectory {
                path: PathBuf::from("/x"),
            },
            Error::DocumentRootMissing {
                path: PathBuf::from("/x/spec"),
            },
            Error::PathEscapesRoot {
                path: PathBuf::from("/x/../y"),
                root: PathBuf::from("/x"),
            },
            Error::Io {
                path: PathBuf::from("/x"),
                reason: "denied".into(),
            },
            Error::ModuleLoad {
                path: PathBuf::from("/m"),
                reason: "bad manifest".into(),
            },
            Error::ModuleSetEmpty { requested: 2 },
            Error::TraceabilityModelUndeclared,
            Error::TraceabilityDeclarationsDropped {
                dropped: vec![DroppedDeclaration {
                    module: "m".into(),
                    kind: "flow_rule".into(),
                    item: "r".into(),
                }],
            },
            Error::ExtractionUnavailable {
                languages: vec!["rust".into()],
            },
            Error::ArchetypeUndeclared {
                document: "a.md".into(),
            },
            Error::ArchetypeUnknown {
                document: "a.md".into(),
                archetype: "Nope".into(),
            },
            Error::ClauseSetNotLoaded {
                authority: "a".into(),
                id: "i".into(),
                version: "1".into(),
                available: "none".into(),
            },
            Error::ClauseSetNotComparable {
                reason: "differing ids".into(),
            },
            Error::ClauseSetRepeated {
                module: "m".into(),
                root: "m".into(),
                kind: "clause set",
                key: "a/i@1".into(),
                files: vec!["one.yaml".into(), "two.yaml".into()],
            },
            Error::ContextEntryMalformed {
                entry: "nope".into(),
            },
            Error::ContextKeyDuplicated { key: "k".into() },
            Error::PayloadTooLarge {
                subject: "coverage".into(),
                observed: 2,
                limit: 1,
            },
            Error::PayloadNotJson {
                subject: "coverage".into(),
                reason: "eof".into(),
            },
            Error::PayloadShape {
                subject: "coverage".into(),
                shape: "CoverageReport",
                reason: "missing field".into(),
            },
            Error::Assurance(quire_rs::AssuranceError::MissingModuleName {
                path: "module.yaml".into(),
            }),
            Error::AssuranceContract {
                violations: vec!["<root>: must have required property 'format'".into()],
            },
            Error::VendoredSchemaInvalid {
                path: PathBuf::from(crate::schema::SOURCE_PATH),
                detail: "unknown keyword".into(),
            },
            Error::EnginePremise {
                subject: "coverage".into(),
                found: "0.20.0".into(),
                required: "0.46.0".into(),
            },
            Error::EngineRevisionMismatch {
                subject: "coverage".into(),
                found: "a".repeat(40),
                required: "b".repeat(40),
            },
            Error::AuditFailed {
                code: quoin_auditor::AuditorErrorCode::DemandTooLarge,
                reason: "demand too large".into(),
            },
            Error::DesignJoin {
                reason: "relation catalog is incomplete".into(),
            },
        ];
        let seen: BTreeSet<ErrorCode> = samples.iter().map(Error::code).collect();
        assert_eq!(
            seen.len(),
            samples.len(),
            "two Error variants report the same ErrorCode"
        );
        assert_eq!(
            seen.len(),
            ErrorCode::all().len(),
            "a code has no sampled variant, or a variant has no code"
        );
        // The message is prose, but it must never be empty: an empty
        // `Display` is how a typed error degrades into "something failed".
        for sample in &samples {
            assert_ne!(sample.to_string().len(), 0);
        }
    }
}
