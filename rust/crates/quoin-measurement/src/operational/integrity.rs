// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Whether the raw evidence behind a record is still what the record states.
//!
//! The report once made its claims from the record alone, so a claim outlived a
//! raw-evidence file that was changed or deleted (PLAT-2607). The projection
//! now takes a [`CheckedOperationalRecord`], and only the comparison here can
//! make one: no caller can project a claim without it (FR-060).
//!
//! A version-3 record holds a digest on each raw-evidence entry, and each file
//! is compared with its own. A version-2 record holds one, `source.digest`, for
//! all its files, and a version-1 record holds none (PLAT-2720). The
//! intervention report uses the same comparison (FR-057).

use std::path::Path;

use ix_trace_rs::implements;

use crate::common::recorded_evidence::{EvidenceDigest, RecordedEvidenceReference};
use crate::error::MeasurementErrorCode;
use crate::intervention::intake::InterventionIntakeError;
use crate::operational::read::read_operational_records;
use crate::operational::record::{OperationalBase, OperationalEvidenceRecord};
use crate::operational::report::single_line_text;
use crate::raw_evidence::{RawEvidencePath, file_digest};
use crate::source::MeasurementSource;

/// A record, and what the comparison with its raw evidence found.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedOperationalRecord {
    record: OperationalEvidenceRecord,
    raw_evidence_gaps: Vec<String>,
}

impl CheckedOperationalRecord {
    /// Compare each raw-evidence file that `record` names with the digest that
    /// the record states for it.
    ///
    /// A file that is absent or differs is a finding about the evidence and not
    /// a failure of the report, so this returns no error.
    #[implements("FR-060-AC-13", "FR-060-AC-14", "FR-060-AC-35", "FR-060-AC-36")]
    #[must_use]
    pub fn check<S: MeasurementSource + ?Sized>(
        source: &S,
        record: OperationalEvidenceRecord,
    ) -> Self {
        let raw_evidence_gaps = operational_gaps(source, record.base());
        Self {
            record,
            raw_evidence_gaps,
        }
    }

    /// The record.
    #[must_use]
    pub fn record(&self) -> &OperationalEvidenceRecord {
        &self.record
    }

    /// Whether every raw-evidence file has the digest in the record.
    #[must_use]
    pub fn raw_evidence_confirmed(&self) -> bool {
        self.raw_evidence_gaps.is_empty()
    }

    /// Why the raw evidence is not confirmed, and what the user can do: one line
    /// for each file, ordered by path. Empty when it is confirmed.
    #[must_use]
    pub fn raw_evidence_gaps(&self) -> &[String] {
        &self.raw_evidence_gaps
    }
}

/// Every retained operational record, compared with its raw evidence in
/// `source`.
///
/// # Errors
///
/// As [`read_operational_records`].
pub fn read_checked_operational_records<S: MeasurementSource + ?Sized>(
    source: &S,
    repo: &Path,
) -> Result<Vec<CheckedOperationalRecord>, InterventionIntakeError> {
    Ok(read_operational_records(repo)?
        .into_iter()
        .map(|valid| CheckedOperationalRecord::check(source, valid.record().clone()))
        .collect())
}

/// What a record states about the bytes of its raw-evidence files.
#[derive(Debug, Clone, Copy)]
pub(crate) enum StatedDigests<'a> {
    /// A digest on each entry: an operational record of version 3, or an
    /// intervention record of version 2.
    PerFile,
    /// One digest for every file, or none: an operational record of version 1
    /// or 2, or an intervention record of version 1.
    Shared(Option<&'a EvidenceDigest>),
}

/// The record version that holds a digest for each file, as the advice to
/// import again names it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ImportAgain(pub(crate) &'static str);

fn operational_gaps<S: MeasurementSource + ?Sized>(
    source: &S,
    base: &OperationalBase,
) -> Vec<String> {
    let stated = if base.schema_version >= 3 {
        StatedDigests::PerFile
    } else {
        StatedDigests::Shared(
            base.source
                .as_ref()
                .and_then(|source| source.digest.as_ref()),
        )
    };
    raw_evidence_gaps(
        source,
        base.record_id.as_str(),
        &base.raw_evidence,
        stated,
        ImportAgain("as a version 3 record"),
    )
}

/// One gap for each raw-evidence file of record `record_id` that does not have
/// its digest, ordered by path; empty when every file has it.
///
/// With a digest on each entry, an entry is one comparison, and two entries of
/// one path with the same digest are one. With a shared digest, a path that the
/// record names twice is one file.
pub(crate) fn raw_evidence_gaps<S: MeasurementSource + ?Sized>(
    source: &S,
    record_id: &str,
    references: &[RecordedEvidenceReference],
    stated: StatedDigests<'_>,
    import_again: ImportAgain,
) -> Vec<String> {
    if references.is_empty() {
        return vec![format!("record {record_id} names no raw evidence")];
    }
    let gap = |path: &str, problem: String| {
        single_line_text(&format!(
            "record {record_id}: raw evidence file {path} {problem}"
        ))
    };
    match stated {
        StatedDigests::PerFile => {
            let mut entries: Vec<(&str, Option<&EvidenceDigest>)> = references
                .iter()
                .map(|reference| (reference.path.as_str(), reference.digest.as_ref()))
                .collect();
            entries.sort_unstable_by(|left, right| {
                left.0
                    .cmp(right.0)
                    .then_with(|| digest_key(left.1).cmp(&digest_key(right.1)))
            });
            entries.dedup();
            entries
                .into_iter()
                .filter_map(|(path, digest)| {
                    file_problem(source, path, digest, 1, import_again)
                        .map(|problem| gap(path, problem))
                })
                .collect()
        }
        StatedDigests::Shared(digest) => {
            let mut paths: Vec<&str> = references
                .iter()
                .map(|reference| reference.path.as_str())
                .collect();
            paths.sort_unstable();
            paths.dedup();
            let names = paths.len();
            paths
                .into_iter()
                .filter_map(|path| {
                    file_problem(source, path, digest, names, import_again)
                        .map(|problem| gap(path, problem))
                })
                .collect()
        }
    }
}

fn digest_key(digest: Option<&EvidenceDigest>) -> (&str, &str) {
    digest.map_or(("", ""), |digest| {
        (digest.algorithm.as_str(), digest.value.as_str())
    })
}

/// What keeps one file from being confirmed, and what the user can do. `None`
/// when the file has the `stated` digest. `covers` is the number of files that
/// the stated digest has to cover: 1 for a digest of its own.
///
/// Only a changed file with a digest of its own gets its present digest
/// printed. In the other cases nothing shows which bytes were recorded, and a
/// user who copied that digest into a new record would confirm a file that may
/// have changed.
#[implements("FR-060-AC-17")]
fn file_problem<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &str,
    stated: Option<&EvidenceDigest>,
    covers: usize,
    import_again: ImportAgain,
) -> Option<String> {
    let import_again = format!(
        "import the evidence again from its source system, {}",
        import_again.0
    );
    let in_record = stated.map_or_else(
        || "none".to_owned(),
        |digest| format!("{} {}", digest.algorithm, digest.value),
    );
    let unchecked = |reason: &str| {
        format!(
            "cannot be checked ({reason}); digest in the record: {in_record}; digest of the \
             file: none; what to do: make the recorded file readable under spec/evidence, or \
             import the evidence again from its source system"
        )
    };
    let path_of = match RawEvidencePath::parse(path) {
        Ok(parsed) => parsed,
        Err(error) => return Some(unchecked(&reason(&error))),
    };
    if let Err(error) = source.raw_evidence_reader(&path_of) {
        return Some(unchecked(&reason(&error)));
    }
    let Some(digest) = stated else {
        return Some(format!(
            "cannot be compared, because the record holds no digest; digest in the record: \
             {in_record}; what to do: {import_again}"
        ));
    };
    let actual = match file_digest(source, &path_of, digest.algorithm) {
        Ok(actual) => actual,
        Err(error) => return Some(unchecked(&reason(&error))),
    };
    if actual == digest.value {
        return None;
    }
    Some(if covers > 1 {
        format!(
            "does not have the digest in the record, and one digest cannot cover several files: \
             the record names {covers}; digest in the record: {in_record}; what to do: \
             {import_again}"
        )
    } else {
        format!(
            "does not have the digest in the record; digest in the record: {in_record}; digest \
             of the file: {} {actual}; what to do: restore the recorded file, or import the \
             evidence again from its source system",
            digest.algorithm
        )
    })
}

/// Why a file cannot be checked.
///
/// The reason goes into a report that people share, so it never holds the
/// path of the repository on this host.
fn reason(error: &crate::error::MeasurementError) -> String {
    match error.code() {
        MeasurementErrorCode::Io => "the file cannot be read".to_owned(),
        _ => error.subject().to_owned(),
    }
}
