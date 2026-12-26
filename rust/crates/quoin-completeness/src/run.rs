// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Assessing one bundle against every declared vocabulary (FR-037).
//!
//! One function so the command is a thin shell over it, and so the criteria
//! stated over `quoin completeness` and the unit assertions exercise the same
//! path rather than two that agree by inspection.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use crate::assess::{
    CompletenessFinding, Verdict, VocabularyRollup, assess_vocabulary, verdict_for,
};
use crate::bundle::{UnreadableDocument, claims_for, read_bundle_frontmatter};
use crate::declarations::{UnreadableModule, UnresolvedDeclaration, load_vocabulary_coverage};
use crate::ids::VocabularyName;

/// What to assess, and how strictly.
#[derive(Debug, Clone)]
pub struct AssessOptions {
    /// Bundle root — the directory whose documents are read.
    pub bundle_root: PathBuf,
    /// Promote an admitted gap to a failing verdict.
    pub strict: bool,
    /// Module roots to read declarations from.
    ///
    /// The TypeScript defaults this to `defaultModuleRoots()`, which reads
    /// `QUOIN_MODULE_PATHS` and the installed module directory. That resolution
    /// belongs to the catalog (EPIC #373 Stage 7) and is **not** ported here:
    /// this crate would otherwise carry a second answer to "where are the
    /// modules", which is exactly the duplication FR-037 exists to avoid. The
    /// caller supplies the set.
    pub module_roots: Vec<PathBuf>,
}

/// What to assess, as content the CALLER read.
///
/// The wire form of [`AssessOptions`] (quoin#445). `bundle_root` is a LABEL
/// here, echoed into the report so the user reads the root the command looked
/// in; nothing in the library half turns it back into a path.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AssessInput {
    /// The root the caller walked, echoed into the report unchanged.
    pub bundle_root: String,
    /// Promote an admitted gap to a failing verdict.
    pub strict: bool,
    /// Every document the caller read.
    pub documents: Vec<crate::bundle::DocumentSource>,
    /// Documents the caller could not read, and why. Reported alongside the
    /// ones whose frontmatter does not parse: a file the walk found and could
    /// not open is the same kind of gap as one whose YAML is broken, and
    /// dropping it here would turn a broken bundle into a clean one.
    #[serde(default)]
    pub unreadable: Vec<UnreadableDocument>,
    /// Every module the caller located, with its manifest and schemas.
    pub modules: Vec<crate::declarations::ModuleSource>,
    /// Modules the caller could not find or open, and why (FR-037-AC-14).
    #[serde(default)]
    pub unreadable_modules: Vec<UnreadableModule>,
}

/// The report the command prints.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BundleAssessment {
    /// The root that was read.
    #[serde(rename = "bundleRoot")]
    pub bundle_root: PathBuf,
    /// Declarations found, so a report of zero findings can be told from zero
    /// checks.
    pub vocabularies: Vec<VocabularyName>,
    /// Declarations whose vocabulary could not be resolved.
    pub unresolved: Vec<UnresolvedDeclaration>,
    /// Documents whose frontmatter could not be parsed.
    pub unreadable: Vec<UnreadableDocument>,
    /// Modules whose declarations could not be read. While there is one, the
    /// verdict is not `PASS`.
    #[serde(rename = "unreadableModules")]
    pub unreadable_modules: Vec<UnreadableModule>,
    /// One tally per declaration.
    pub rollups: Vec<VocabularyRollup>,
    /// Every gap found, sorted.
    pub findings: Vec<CompletenessFinding>,
    /// The verdict.
    pub verdict: Verdict,
}

/// Assess a bundle and return the report the command prints.
///
/// **Zero declarations is reported, not passed.** A repository whose module set
/// declares no vocabulary coverage has not been checked, and printing `PASS`
/// over it would be the "green matrix over dead links" result this program was
/// created to stop. `vocabularies: []` makes the difference visible in both the
/// human and JSON output.
#[must_use]
pub fn assess_bundle(options: &AssessOptions) -> BundleAssessment {
    // ONE walk, whatever the declaration count. `read_bundle_claims` re-reads
    // the whole bundle per declaration, so N declarations would mean N full
    // passes — and NFR-011-M-2 states the budget as one pass per invocation.
    let bundle = read_bundle_frontmatter(&options.bundle_root);
    let loaded = load_vocabulary_coverage(&options.module_roots);
    assess(&options.bundle_root, options.strict, &bundle, &loaded)
}

/// Assess a bundle from content the CALLER read.
///
/// The decidable half of [`assess_bundle`], split out so it can cross the
/// `quoin-core` boundary without the library half acquiring a filesystem
/// (quoin#445). Both entry points reach the same [`assess`], so there is one
/// policy and not two.
#[must_use]
pub fn assess_sources(input: &AssessInput) -> BundleAssessment {
    let bundle = crate::bundle::frontmatter_from_sources(&input.documents, &input.unreadable);
    let mut loaded = crate::declarations::declarations_from_sources(&input.modules);
    let mut unreadable_modules = input.unreadable_modules.clone();
    unreadable_modules.append(&mut loaded.unreadable_modules);
    loaded.unreadable_modules = unreadable_modules;
    assess(
        Path::new(&input.bundle_root),
        input.strict,
        &bundle,
        &loaded,
    )
}

#[implements("FR-037-AC-14", "FR-037-AC-15", "FR-037-AC-16")]
fn assess(
    bundle_root: &Path,
    strict: bool,
    bundle: &crate::bundle::FrontmatterRead,
    loaded: &crate::declarations::VocabularyDeclarations,
) -> BundleAssessment {
    let mut findings: Vec<CompletenessFinding> = Vec::new();
    let mut rollups: Vec<VocabularyRollup> = Vec::new();
    let mut unreadable: Vec<UnreadableDocument> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for entry in &bundle.unreadable {
        if seen.insert(entry.path.clone()) {
            unreadable.push(entry.clone());
        }
    }

    for declaration in &loaded.declarations {
        let assessed = assess_vocabulary(declaration, &claims_for(&bundle.documents, declaration));
        rollups.push(assessed.rollup);
        findings.extend(assessed.findings);
    }

    // `localeCompare` on the ASCII identifiers these fields carry agrees with
    // byte order. `sort` in JavaScript is stable, and `sort_by` here is too, so
    // two findings identical on all three keys keep their discovery order.
    findings.sort_by(|a, b| {
        a.vocabulary
            .as_str()
            .cmp(b.vocabulary.as_str())
            .then_with(|| a.kind.as_str().cmp(b.kind.as_str()))
            .then_with(|| a.value.as_str().cmp(b.value.as_str()))
    });

    // Nobody knows what a document that was not read claims, which vocabularies an unreadable module declares, or which
    // values a vocabulary without a readable schema has, so a bundle with
    // nothing else against it was not fully checked.
    let unknown = !unreadable.is_empty()
        || !loaded.unreadable_modules.is_empty()
        || loaded.unresolved.iter().any(|declared| !declared.open);
    let verdict = match verdict_for(&findings, strict, loaded.declarations.len()) {
        Verdict::Pass if unknown => Verdict::Unchecked,
        verdict => verdict,
    };

    BundleAssessment {
        // `to_path_buf`, never `PathBuf::from(to_string_lossy())`: a bundle
        // root holding a non-UTF-8 byte — a latin-1 filename out of an imported
        // archive — would otherwise print back with U+FFFD replacement
        // characters, and "the command prints the root it looked in, so an
        // absent bundle stays legible" fails exactly where legibility matters.
        bundle_root: bundle_root.to_path_buf(),
        vocabularies: loaded.declarations.iter().map(|d| d.name.clone()).collect(),
        unresolved: loaded.unresolved.clone(),
        unreadable,
        unreadable_modules: loaded.unreadable_modules.clone(),
        rollups,
        findings,
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    #[trace("FR-037-AC-12")]
    #[test]
    fn tc_378_240_a_bundle_with_no_declarations_is_unchecked_not_passed() {
        let Ok(temp) = tempfile::tempdir() else {
            unreachable!("tempdir");
        };
        let assessment = assess_bundle(&AssessOptions {
            bundle_root: temp.path().to_path_buf(),
            strict: false,
            module_roots: Vec::new(),
        });
        assert_eq!(assessment.verdict, Verdict::Unchecked);
        assert_eq!(assessment.vocabularies.len(), 0);
    }

    #[trace("FR-037")]
    #[test]
    fn tc_378_241_an_absent_bundle_root_reads_as_empty_not_as_a_panic() {
        let assessment = assess_bundle(&AssessOptions {
            bundle_root: PathBuf::from("/definitely/not/here"),
            strict: false,
            module_roots: Vec::new(),
        });
        assert_eq!(assessment.unreadable.len(), 0);
        assert_eq!(assessment.verdict, Verdict::Unchecked);
    }

    /// The root is echoed BYTE-EXACT, never through `to_string_lossy`.
    ///
    /// A latin-1 filename out of an imported archive is a perfectly good path
    /// on Linux and is not valid UTF-8. A lossy round trip prints U+FFFD where
    /// the user's path was, which breaks "the command prints the root it looked
    /// in, so an absent bundle stays legible" at the one moment it matters —
    /// the bundle is absent and the printed root is all the user has.
    ///
    /// Provenance: quoin#445
    #[trace("FR-037")]
    #[cfg(unix)]
    #[test]
    fn tc_378_242_a_non_utf8_bundle_root_is_echoed_byte_for_byte() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        const RAW: &[u8] = b"/definitely/not/here/caf\xe9";
        let root = PathBuf::from(OsStr::from_bytes(RAW));

        let assessment = assess_bundle(&AssessOptions {
            bundle_root: root.clone(),
            strict: false,
            module_roots: Vec::new(),
        });

        assert_eq!(assessment.bundle_root, root);
        assert_eq!(assessment.bundle_root.as_os_str().as_bytes(), RAW);
    }
}
