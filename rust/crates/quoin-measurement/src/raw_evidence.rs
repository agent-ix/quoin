// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Raw-evidence accounting, and the definition a record may claim.
//!
//! # Migration source (PLAT-143, gap PLAT-1280)
//!
//! `raw_evidence_for` and `verify_raw_evidence_references` are domain-neutral
//! and are kept here only until Engineering Assurance provides them; they are
//! the single local copy, and move out when it does. `assert_governing_definition`
//! reads quoin's measurement plans and stays.
//!
//! # Why this module is in Wave 1
//!
//! `rawEvidenceFor`, `verifyRawEvidenceReferences` and
//! `assertGoverningDefinition` live in `src/measurement/intervention.ts` today
//! (lines 115-179 plus the `resolveRawPath` helper at 179-216), and they are
//! the *only* reason the operational layer imports the intervention layer. They
//! do not belong to interventions: they are the evidence store's own file
//! accounting and the plan layer's own governance check. Lifting them here cuts
//! the `operational -> intervention` edge, which is what makes the later waves
//! of Stage 6 orderable at all.
//!
//! # The path guards, kept whole
//!
//! [`RawEvidencePath::parse`] carries the lexical half of `resolveRawPath` and
//! the filesystem half stays on [`MeasurementSource::raw_evidence_file`], where
//! the filesystem is. Splitting them that way is what lets
//! [`crate::source::MemoryMeasurement`] refuse honestly instead of pretending
//! to hold a file.
//!
//! # Two representations of a retained evidence file, and only two
//!
//! A pointer at a retained file exists here at exactly **two** trust levels,
//! and `tests/tc_472_evidence_representations.rs` fails if a third appears:
//!
//! | type | trust |
//! |---|---|
//! | [`crate::common::recorded_evidence::RecordedEvidenceReference`] | **as recorded** — read by serde off a stored record, unchecked |
//! | [`RawEvidenceReference`] | **as verified** — minted by [`raw_evidence_for`] from a path that passed the lexical guards and a file that exists |
//!
//! quoin#468 landed a third, `RawEvidenceClaim`, holding bare `String`s for
//! the same job the recorded reference does, because quoin#469's serde-read
//! type did not exist yet. This wave is where the records are actually parsed,
//! so the claim is gone and [`verify_raw_evidence_references`] takes the
//! recorded reference directly — one fewer conversion at every intake, and one
//! fewer way to spell the same thing.

use quoin_store::reader_digest::{sha256_hex_of, sha512_hex_of};

use crate::common::recorded_evidence::{
    DigestAlgorithm, EvidenceDigest, RecordedEvidenceReference,
};
use crate::error::{MeasurementError, MeasurementErrorCode};
use crate::source::MeasurementSource;
use crate::types::ids::NonEmptyText;
use crate::types::plan::{LifecycleStatus, MeasurementPlan};

/// A store-root-relative path that has passed `resolveRawPath`'s lexical
/// guards.
///
/// Non-empty, relative, `/`-separated, already normalised, with no `..`
/// segment, no backslash, no `.` and no trailing separator. Holding this type
/// is the proof; nothing downstream re-checks.
#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct RawEvidencePath(String);

impl RawEvidencePath {
    /// Read a raw-evidence path.
    ///
    /// # Errors
    ///
    /// [`MeasurementErrorCode::RawEvidencePathUnsafe`] for every spelling
    /// `resolveRawPath`'s first guard rejects.
    pub fn parse(value: &str) -> Result<Self, MeasurementError> {
        // `posix.normalize(path) !== path` rejects exactly the spellings that
        // carry an empty or `.` segment, so the segment scan below is the same
        // predicate without a second path library.
        let normalised = !value.is_empty()
            && !value.starts_with('/')
            && !value.contains('\\')
            && !value.ends_with('/')
            && value
                .split('/')
                .all(|segment| !segment.is_empty() && segment != "." && segment != "..");
        if normalised {
            Ok(Self(value.to_owned()))
        } else {
            Err(MeasurementError::new(
                MeasurementErrorCode::RawEvidencePathUnsafe,
                format!("unsafe relative path {value:?}"),
            ))
        }
    }

    /// The path.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RawEvidencePath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// One raw-evidence reference, as `rawEvidenceFor` mints it.
///
/// # Two types, not three
///
/// This crate describes a retained evidence file with **exactly two** types,
/// and `tests/tc_471_evidence_reference_types.rs` fails if a third appears.
/// They are the two trust levels the domain actually has:
///
/// | type | who makes it | what holding it proves |
/// | --- | --- | --- |
/// | `RawEvidenceReference` | [`raw_evidence_for`] or `read_raw_evidence`, from the file | the path is safe, the media type is non-empty, the file exists and had this digest |
/// | [`RecordedEvidenceReference`] | serde, from a stored record | nothing — it is what the record *claims* |
///
/// quoin#468 landed a third, `RawEvidenceClaim`, holding bare `String`s for the
/// same claim [`RecordedEvidenceReference`] already carried. It is gone:
/// `verify_raw_evidence_references` takes the record's own field, which is what
/// the caller has anyway, and the conversion only runs upward — a minted
/// reference becomes a recorded one through [`From`], and there is no
/// conversion back, because a claim is not evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawEvidenceReference {
    /// The store-root-relative path.
    pub path: RawEvidencePath,
    /// The producer's media type for the file.
    pub media_type: NonEmptyText,
    /// The SHA-256 of the file's bytes, read when the reference was minted.
    pub digest: EvidenceDigest,
}

impl From<RawEvidenceReference> for RecordedEvidenceReference {
    /// Widen a minted reference to the form a record stores.
    ///
    /// One direction only. Going the other way would mean minting proof from a
    /// claim, which is the whole thing `verify_raw_evidence_references` exists
    /// to refuse.
    fn from(value: RawEvidenceReference) -> Self {
        Self {
            path: crate::common::identity::EvidencePath::from_stored(value.path.as_str()),
            media_type: crate::common::identity::MediaType::from_stored(value.media_type.as_str()),
            digest: Some(value.digest),
        }
    }
}

/// The digest of the bytes of one retained file, with `algorithm`.
///
/// # Errors
///
/// As [`MeasurementSource::raw_evidence_reader`], and
/// [`MeasurementErrorCode::Io`] when the file cannot be read to its end.
pub fn file_digest<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &RawEvidencePath,
    algorithm: DigestAlgorithm,
) -> Result<String, MeasurementError> {
    let reader = source.raw_evidence_reader(path)?;
    let computed = match algorithm {
        DigestAlgorithm::Sha256 => sha256_hex_of(reader),
        DigestAlgorithm::Sha512 => sha512_hex_of(reader),
    };
    computed.map_err(|_| unreadable(path))
}

/// Mint a raw-evidence reference for a retained file.
///
/// # Errors
///
/// [`MeasurementErrorCode::RawEvidencePathUnsafe`] for an unsafe or absent
/// path, [`MeasurementErrorCode::RawEvidenceUnavailable`] from a source that
/// holds no files, and [`MeasurementErrorCode::CollectionInvalid`] for an empty
/// media type.
pub fn raw_evidence_for<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &str,
    media_type: &str,
) -> Result<RawEvidenceReference, MeasurementError> {
    let path = RawEvidencePath::parse(path)?;
    let media_type = NonEmptyText::parse(
        media_type,
        MeasurementErrorCode::CollectionInvalid,
        "media_type",
    )?;
    source.raw_evidence_file(&path)?;
    let digest = EvidenceDigest {
        algorithm: DigestAlgorithm::Sha256,
        value: file_digest(source, &path, DigestAlgorithm::Sha256)?,
    };
    Ok(RawEvidenceReference {
        path,
        media_type,
        digest,
    })
}

/// Read a retained file once: its text, and the reference for those bytes.
///
/// A producer records facts from the text, so the digest must be of that text.
/// A second read could digest a file that replaced it; intake compares the
/// digest with the file, and refuses the record if it changed.
///
/// # Errors
///
/// As [`raw_evidence_for`], and as [`MeasurementSource::raw_evidence_text`].
#[ix_trace_rs::implements("FR-252-AC-8")]
pub(crate) fn read_raw_evidence<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &str,
    media_type: &str,
) -> Result<(RawEvidenceReference, String), MeasurementError> {
    let path = RawEvidencePath::parse(path)?;
    let media_type = NonEmptyText::parse(
        media_type,
        MeasurementErrorCode::CollectionInvalid,
        "media_type",
    )?;
    let text = source.raw_evidence_text(&path)?;
    let value = sha256_hex_of(text.as_bytes()).map_err(|_| unreadable(&path))?;
    let reference = RawEvidenceReference {
        path,
        media_type,
        digest: EvidenceDigest {
            algorithm: DigestAlgorithm::Sha256,
            value,
        },
    };
    Ok((reference, text))
}

fn unreadable(path: &RawEvidencePath) -> MeasurementError {
    MeasurementError::new(
        MeasurementErrorCode::Io,
        format!("retained evidence file cannot be read: {path}"),
    )
}

/// Check every claimed reference against the file it names.
///
/// Each claim is checked independently and every disagreement is reported, in
/// the `/raw_evidence/<index>/<member>` pointer spelling of
/// `intervention.ts:162-176`.
///
/// # Errors
///
/// [`MeasurementErrorCode::RawEvidenceMismatch`], carrying one finding per
/// disagreement, when any claim does not hold.
pub fn verify_raw_evidence_references<S: MeasurementSource + ?Sized>(
    source: &S,
    references: &[RecordedEvidenceReference],
) -> Result<(), MeasurementError> {
    let mut findings = Vec::new();
    for (index, reference) in references.iter().enumerate() {
        match check(source, reference) {
            Ok(()) => {}
            // The retained code catches around the whole read, so an unsafe
            // path, an absent file and an unreadable one all land on
            // `/path` as one finding rather than aborting the loop.
            Err(error) => findings.push(format!("/raw_evidence/{index}/path: {error}")),
        }
    }
    if findings.is_empty() {
        Ok(())
    } else {
        Err(MeasurementError::with_findings(
            MeasurementErrorCode::RawEvidenceMismatch,
            "raw evidence does not match the retained files",
            findings,
        ))
    }
}

/// The file exists, and has the digest of its entry when the entry holds one
/// (FR-252-AC-7, FR-057-AC-13).
fn check<S: MeasurementSource + ?Sized>(
    source: &S,
    reference: &RecordedEvidenceReference,
) -> Result<(), MeasurementError> {
    let path = RawEvidencePath::parse(reference.path.as_str())?;
    source.raw_evidence_file(&path)?;
    let Some(digest) = &reference.digest else {
        return Ok(());
    };
    let actual = file_digest(source, &path, digest.algorithm)?;
    if actual == digest.value {
        Ok(())
    } else {
        Err(MeasurementError::new(
            MeasurementErrorCode::RawEvidenceMismatch,
            format!(
                "retained evidence file {path} does not have the digest of its entry: \
                 {} {} in the record, {} {actual} in the file",
                digest.algorithm, digest.value, digest.algorithm
            ),
        ))
    }
}

/// Refuse a definition version no active plan governs.
///
/// # Errors
///
/// [`MeasurementErrorCode::GoverningPlanAbsent`] when no plan is active at all,
/// and [`MeasurementErrorCode::DefinitionMismatch`] when one is but none names
/// `observed`.
pub fn assert_governing_definition(
    plans: &[MeasurementPlan],
    observed: &str,
) -> Result<(), MeasurementError> {
    let active: Vec<&MeasurementPlan> = plans
        .iter()
        .filter(|plan| plan.status == LifecycleStatus::Active)
        .collect();
    if active.is_empty() {
        return Err(MeasurementError::with_findings(
            MeasurementErrorCode::GoverningPlanAbsent,
            "no active MeasurementPlan exists",
            vec![format!(
                "requested definition {observed}; no active MeasurementPlan exists"
            )],
        ));
    }
    if active
        .iter()
        .any(|plan| plan.definition_version.as_str() == observed)
    {
        return Ok(());
    }
    let mut expected: Vec<&str> = active
        .iter()
        .map(|plan| plan.definition_version.as_str())
        .collect();
    expected.sort_unstable();
    Err(MeasurementError::with_findings(
        MeasurementErrorCode::DefinitionMismatch,
        "requested definition is governed by no active MeasurementPlan",
        vec![format!(
            "requested definition {observed}; expected one of {}; observed {observed}",
            expected.join(", ")
        )],
    ))
}

#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
#[cfg(test)]
mod tests {
    use super::{RawEvidencePath, assert_governing_definition};
    use crate::error::MeasurementErrorCode;
    use crate::types::ids::NonEmptyText;
    use crate::types::plan::{LifecycleStatus, MeasurementPlan, MeasurementStage};

    fn text(value: &str) -> NonEmptyText {
        NonEmptyText::parse(value, MeasurementErrorCode::PlanInvalid, "x").unwrap()
    }

    fn plan(status: LifecycleStatus, definition_version: &str) -> MeasurementPlan {
        MeasurementPlan {
            id: text("MP-1"),
            title: text("A plan"),
            status,
            stage: MeasurementStage::Observe,
            metric: text("m"),
            definition_version: text(definition_version),
            execution_procedure: None,
            path: "spec/assurance/a.md".to_owned(),
            owner: None,
            action: None,
            ground_truth_kind: None,
            statistical_design: None,
            objective: None,
            protected_apparatus: None,
            negative_controls: None,
            cross_profile_comparison: false,
            paired_run: None,
        }
    }

    #[test]
    fn every_spelling_the_lexical_guard_rejects_stays_rejected() {
        for unsafe_path in [
            "",
            "/etc/passwd",
            "a\\b",
            "../a",
            "a/../b",
            ".",
            "./a",
            "a/",
            "a//b",
        ] {
            let error = RawEvidencePath::parse(unsafe_path).unwrap_err();
            assert_eq!(error.code(), MeasurementErrorCode::RawEvidencePathUnsafe);
        }
        assert_eq!(
            RawEvidencePath::parse("raw/2026/run.json")
                .unwrap()
                .as_str(),
            "raw/2026/run.json"
        );
    }

    #[test]
    fn no_active_plan_and_a_wrong_definition_are_different_refusals() {
        let retired = [plan(LifecycleStatus::Retired, "v1")];
        assert_eq!(
            assert_governing_definition(&retired, "v1")
                .unwrap_err()
                .code(),
            MeasurementErrorCode::GoverningPlanAbsent
        );
        let active = [plan(LifecycleStatus::Active, "v1")];
        assert!(assert_governing_definition(&active, "v1").is_ok());
        let error = assert_governing_definition(&active, "v2").unwrap_err();
        assert_eq!(error.code(), MeasurementErrorCode::DefinitionMismatch);
        assert_eq!(
            error.findings(),
            ["requested definition v2; expected one of v1; observed v2"]
        );
    }
}

/// A source whose retained files are replaced as soon as they are read, for the
/// producers' tests that a digest is of the bytes they parsed.
#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
pub(crate) mod replaced_after_read {
    use std::path::{Path, PathBuf};

    use super::RawEvidencePath;
    use crate::error::MeasurementError;
    use crate::source::{DiskMeasurement, MeasurementSource};

    /// What each file holds after its first read.
    pub(crate) const REPLACEMENT: &str = "{\"replaced\":true}";

    pub(crate) struct ReplacedAfterRead {
        disk: DiskMeasurement,
        evidence: PathBuf,
    }

    impl ReplacedAfterRead {
        /// A repository whose store holds `text` at `path`, and its source.
        pub(crate) fn holding(path: &str, text: &str) -> (tempfile::TempDir, Self) {
            let repo = tempfile::tempdir().expect("a writable workspace");
            let source = Self::new(repo.path());
            std::fs::create_dir_all(&source.evidence).expect("the store is creatable");
            std::fs::write(source.evidence.join(path), text).expect("a retained file");
            (repo, source)
        }

        fn new(repo: &Path) -> Self {
            Self {
                disk: DiskMeasurement::new(repo),
                evidence: repo.join("spec").join("evidence"),
            }
        }

        fn replace(&self, path: &RawEvidencePath) {
            std::fs::write(self.evidence.join(path.as_str()), REPLACEMENT)
                .expect("the file can be replaced");
        }
    }

    impl MeasurementSource for ReplacedAfterRead {
        fn assurance_documents(&self) -> Result<Vec<String>, MeasurementError> {
            self.disk.assurance_documents()
        }
        fn document_text(&self, path: &str) -> Result<String, MeasurementError> {
            self.disk.document_text(path)
        }
        fn collection_names(&self) -> Result<Vec<String>, MeasurementError> {
            self.disk.collection_names()
        }
        fn collection_bytes(&self, name: &str) -> Result<Vec<u8>, MeasurementError> {
            self.disk.collection_bytes(name)
        }
        fn collection_location(&self, name: &str) -> String {
            self.disk.collection_location(name)
        }
        fn intervention_names(&self) -> Result<Vec<String>, MeasurementError> {
            self.disk.intervention_names()
        }
        fn intervention_bytes(&self, name: &str) -> Result<Vec<u8>, MeasurementError> {
            self.disk.intervention_bytes(name)
        }
        fn raw_evidence_text(&self, path: &RawEvidencePath) -> Result<String, MeasurementError> {
            let text = self.disk.raw_evidence_text(path)?;
            self.replace(path);
            Ok(text)
        }
        fn raw_evidence_file(&self, path: &RawEvidencePath) -> Result<(), MeasurementError> {
            self.disk.raw_evidence_file(path)
        }
        fn raw_evidence_reader(
            &self,
            path: &RawEvidencePath,
        ) -> Result<Box<dyn std::io::Read + '_>, MeasurementError> {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut self.disk.raw_evidence_reader(path)?, &mut bytes)
                .expect("the file can be read");
            self.replace(path);
            Ok(Box::new(std::io::Cursor::new(bytes)))
        }
    }
}
