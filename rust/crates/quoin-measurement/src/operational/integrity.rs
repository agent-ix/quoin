// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Whether the raw evidence behind a record is still what the record states.
//!
//! The report once made its claims from the record alone, so a claim outlived a
//! raw-evidence file that was changed or deleted (PLAT-2607). The projection
//! now takes a [`CheckedOperationalRecord`], and only the comparison here can
//! make one: no caller can project a claim without it (FR-060).

use std::io::Read;
use std::path::Path;

use ix_trace_rs::implements;
use quoin_store::reader_digest::{sha256_hex_of, sha512_hex_of};

use crate::error::MeasurementErrorCode;
use crate::intervention::intake::InterventionIntakeError;
use crate::operational::read::read_operational_records;
use crate::operational::record::{
    DigestAlgorithm, EvidenceDigest, OperationalBase, OperationalEvidenceRecord,
};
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
            let problem = file_problem(source, path, stated, names)?;
            Some(single_line_text(&format!(
                "record {}: raw evidence file {path} {problem}",
                base.record_id
            )))
        })
        .collect()
}

/// What keeps one file from being confirmed, and what the user can do. `None`
/// when the file has the `stated` digest. `names` is the number of files that
/// the record names.
///
/// Only a changed single file gets its present digest printed. In the other
/// cases nothing shows which bytes were recorded, and a user who copied that
/// digest into a new record would confirm a file that may have changed.
#[implements("FR-060-AC-17")]
fn file_problem<S: MeasurementSource + ?Sized>(
    source: &S,
    path: &str,
    stated: Option<&EvidenceDigest>,
    names: usize,
) -> Option<String> {
    const IMPORT_AGAIN: &str = "import the evidence again from its source system, as a version 2 \
         record with one raw evidence file";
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
    let reader = match open(source, path) {
        Ok(reader) => reader,
        Err(reason) => return Some(unchecked(&reason)),
    };
    let Some(digest) = stated else {
        return Some(format!(
            "cannot be compared, because the record holds no digest; digest in the record: \
             {in_record}; what to do: {IMPORT_AGAIN}"
        ));
    };
    let computed = match digest.algorithm {
        DigestAlgorithm::Sha256 => sha256_hex_of(reader),
        DigestAlgorithm::Sha512 => sha512_hex_of(reader),
    };
    let Ok(actual) = computed else {
        return Some(unchecked(UNREADABLE));
    };
    if actual == digest.value {
        return None;
    }
    Some(if names > 1 {
        format!(
            "does not have the digest in the record, and one digest cannot cover several files: \
             the record names {names}; digest in the record: {in_record}; what to do: \
             {IMPORT_AGAIN}"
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

const UNREADABLE: &str = "the file cannot be read";

/// A reader over one raw-evidence file, or why there is none.
///
/// The reason goes into a report that people share, so it never holds the
/// path of the repository on this host.
fn open<'a, S: MeasurementSource + ?Sized>(
    source: &'a S,
    path: &str,
) -> Result<Box<dyn Read + 'a>, String> {
    RawEvidencePath::parse(path)
        .and_then(|path| source.raw_evidence_reader(&path))
        .map_err(|error| match error.code() {
            MeasurementErrorCode::Io => UNREADABLE.to_owned(),
            _ => error.subject().to_owned(),
        })
}
