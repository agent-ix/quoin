// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Whether the raw evidence behind a record is still what the record states.
//!
//! The report once made its claims from the record alone, so a claim outlived a
//! raw-evidence file that was changed or deleted (PLAT-2607). The projection
//! now takes a [`CheckedOperationalRecord`], and only the comparison here can
//! make one: no caller can project a claim without it (FR-060).

use std::path::Path;

use ix_trace_rs::implements;
use quoin_store::reader_digest::{sha256_hex_of, sha512_hex_of};

use crate::error::MeasurementErrorCode;
use crate::intervention::intake::InterventionIntakeError;
use crate::operational::read::read_operational_records;
use crate::operational::record::{DigestAlgorithm, OperationalBase, OperationalEvidenceRecord};
use crate::operational::report::single_line_text;
use crate::raw_evidence::RawEvidencePath;
use crate::source::MeasurementSource;

/// A record, and what the comparison with its raw evidence found.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedOperationalRecord {
    record: OperationalEvidenceRecord,
    raw_evidence_gaps: Vec<String>,
}

impl CheckedOperationalRecord {
    /// Compare each raw-evidence file that `record` names with the digest that
    /// the record states for its source.
    ///
    /// A file that is absent or differs is a finding about the evidence and not
    /// a failure of the report, so this returns no error.
    #[implements("FR-060-AC-13", "FR-060-AC-14")]
    #[must_use]
    pub fn check<S: MeasurementSource + ?Sized>(
        source: &S,
        record: OperationalEvidenceRecord,
    ) -> Self {
        let raw_evidence_gaps = raw_evidence_gaps(source, record.base());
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

fn raw_evidence_gaps<S: MeasurementSource + ?Sized>(
    source: &S,
    base: &OperationalBase,
) -> Vec<String> {
    if base.raw_evidence.is_empty() {
        return vec![format!("record {} names no raw evidence", base.record_id)];
    }
    let stated = base.source.as_ref().map(|source| &source.digest);
    let algorithm = stated.map_or(DigestAlgorithm::Sha256, |digest| digest.algorithm);
    let in_record = stated.map_or_else(
        || "none".to_owned(),
        |digest| format!("{} {}", digest.algorithm, digest.value),
    );
    let mut paths: Vec<&str> = base
        .raw_evidence
        .iter()
        .map(|reference| reference.path.as_str())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let names = paths.len();
    paths
        .into_iter()
        .filter_map(|path| {
            let (finding, of_file, remedy) = match file_digest(source, path, algorithm) {
                Err(reason) => (
                    format!("cannot be checked ({reason})"),
                    "none".to_owned(),
                    "make the recorded file readable under spec/evidence, or import the evidence \
                     again",
                ),
                Ok(actual) => {
                    let (finding, remedy) = match stated {
                        Some(digest) if digest.value == actual => return None,
                        Some(_) if names > 1 => (
                            format!(
                                "cannot be compared, because one digest cannot cover several \
                                 files and the record names {names}"
                            ),
                            "write one record for each file",
                        ),
                        Some(_) => (
                            "does not have the digest in the record".to_owned(),
                            "restore the recorded file, or import the evidence again",
                        ),
                        None => (
                            "cannot be compared, because the record holds no digest".to_owned(),
                            "write a new version 2 record with the digest of the file",
                        ),
                    };
                    (finding, format!("{algorithm} {actual}"), remedy)
                }
            };
            Some(single_line_text(&format!(
                "record {}: raw evidence file {path} {finding}; digest in the record: \
                 {in_record}; digest of the file: {of_file}; what to do: {remedy}",
                base.record_id
            )))
        })
        .collect()
}

/// The digest of one raw-evidence file, or why there is none.
///
/// The reason goes into a report that people share, so it never holds the
/// path of the repository on this host.
fn file_digest<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &str,
    algorithm: DigestAlgorithm,
) -> Result<String, String> {
    const UNREADABLE: &str = "the file cannot be read";
    let reader = RawEvidencePath::parse(path)
        .and_then(|path| source.raw_evidence_reader(&path))
        .map_err(|error| match error.code() {
            MeasurementErrorCode::Io => UNREADABLE.to_owned(),
            _ => error.subject().to_owned(),
        })?;
    match algorithm {
        DigestAlgorithm::Sha256 => sha256_hex_of(reader),
        DigestAlgorithm::Sha512 => sha512_hex_of(reader),
    }
    .map_err(|_| UNREADABLE.to_owned())
}
