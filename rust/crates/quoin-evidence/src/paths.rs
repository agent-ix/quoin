// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Where every record lives, relative to the store root.
//!
//! **This layout is a frozen compatibility surface.** Every store in the
//! ecosystem is already laid out this way and NFR-025 forbids moving a byte, so
//! these functions reproduce the retained `src/evidence/store.ts` spelling
//! exactly rather than improving on it.
//!
//! The paths are store-root-relative and `/`-separated. The root itself —
//! `<repo>/spec/evidence` — belongs to `quoin-store`
//! ([`quoin_store::store::store_root`]) because change assurance writes its own
//! family beneath the same root; reaching into evidence for it was one half of
//! the import cycle agent-ix/quoin#376 closed.

use crate::ids::{SuiteId, TrustDecisionId};

/// Whether `path` names something in a repository from its root: not empty, not
/// absolute, with `/` between its parts and without `..`.
pub(crate) fn is_repository_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && path.split('/').all(|part| part != "..")
}

/// Where a suite's run records live, relative to the store root.
pub const RUNS_DIR: &str = "runs";

/// Where allowlisted differential analysis projections live.
pub const ANALYSIS_REPORTS_DIR: &str = "analysis-reports";

/// Where a suite's finding-shaped scan records live, relative to the store root.
///
/// Separate from [`RUNS_DIR`] because the two answer different questions and a
/// reader must not have to open a file to learn which kind it is.
pub const SCANS_DIR: &str = "scans";

/// Where a suite's coverage records live (FR-290).
pub const COVERAGE_DIR: &str = "coverage";

/// Where source-level mock inspection records live.
pub const MOCK_INSPECTIONS_DIR: &str = "mock-inspections";

/// Where use-specific evidence-producer reliance decisions live.
pub const TRUST_DIR: &str = "trust";

/// Where append-only experiment records live (FR-048).
pub const EXPERIMENTS_DIR: &str = "experiments";

/// Where append-only operational evidence records live (FR-048).
pub const OPERATIONAL_EVIDENCE_DIR: &str = "operational";

/// Where Quire Protocol scenario evidence records live (FR-130).
pub const SCENARIOS_DIR: &str = "scenarios";

/// Where retained customer artifacts live (FR-030).
pub const CUSTOMER_ARTIFACTS_DIR: &str = "customer-artifacts";

/// Where immutable, producer-admitted QSL planner pairs live (FR-030).
pub const COMPOSED_PROOFS_DIR: &str = "composed-proofs";

/// One customer artifact, `customer-artifacts/<artifact-id>.json`.
///
/// The id is validated to `[A-Za-z0-9-]` before a path is formed. The file name
/// is ASCII-lowercased so a case-insensitive filesystem cannot alias two ids.
#[must_use]
pub fn customer_artifact_path(artifact_id: &str) -> String {
    format!(
        "{CUSTOMER_ARTIFACTS_DIR}/{}.json",
        artifact_id.to_ascii_lowercase()
    )
}

/// The authored suite registry.
#[must_use]
pub fn suites_path() -> String {
    "suites.md".to_owned()
}

/// The authored inspections registry.
#[must_use]
pub fn inspections_path() -> String {
    "inspections.md".to_owned()
}

/// The unified binding graph.
#[must_use]
pub fn bindings_path() -> String {
    "bindings.json".to_owned()
}

/// One trust decision, named by its id.
#[must_use]
pub fn trust_decision_path(id: &TrustDecisionId) -> String {
    format!("{TRUST_DIR}/{id}.json")
}

/// Where `gc` keeps the files that the runs it deleted named for each test.
pub const TEST_FILES_DIR: &str = "test-files";

/// The files that `gc` kept of one suite's tests, `test-files/<suite>.json`.
#[must_use]
pub fn test_files_path(suite: &SuiteId) -> String {
    format!("{TEST_FILES_DIR}/{suite}.json")
}

/// The directory holding one suite's records of one kind.
#[must_use]
pub fn suite_dir(family: &str, suite: &SuiteId) -> String {
    format!("{family}/{suite}")
}

/// An assurance record's file, `<stem>.json`.
///
/// The stem is the record id (a UUID); see
/// [`crate::assurance_records::record_file_stem`].
#[must_use]
pub fn assurance_record_path(family: &str, stem: &str) -> String {
    format!("{family}/{stem}.json")
}

/// One scenario record, `scenarios/<integration>/<scenario>.json`.
///
/// Both components are validated to `[A-Za-z0-9-]` by the scenario intake
/// before a path is formed, so neither can escape its directory. The file name
/// is ASCII-lowercased so a case-insensitive filesystem cannot alias two ids.
#[must_use]
pub fn scenario_path(integration: &str, scenario: &str) -> String {
    format!(
        "{SCENARIOS_DIR}/{integration}/{}.json",
        scenario.to_ascii_lowercase()
    )
}

/// A record's file stem: its caller-supplied timestamp, with every byte outside
/// ASCII alphanumerics and `-` encoded as `~HH`. The encoding is injective and
/// the stem can never escape the suite directory.
#[must_use]
pub fn record_stem(timestamp: &str) -> String {
    if timestamp.is_empty() {
        return "~E".to_owned();
    }

    let mut stem = String::with_capacity(timestamp.len());
    for byte in timestamp.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' {
            stem.push(char::from(byte));
        } else {
            stem.push('~');
            stem.push(
                char::from_digit(u32::from(byte >> 4), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
            stem.push(
                char::from_digit(u32::from(byte & 0x0f), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
        }
    }
    stem
}

/// The timestamp that [`record_stem`] spells as `stem`, or `None` when it spells
/// none that way.
#[must_use]
pub fn stem_timestamp(stem: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(stem.len());
    let mut rest = stem.as_bytes().iter().copied();
    while let Some(byte) = rest.next() {
        if byte == b'~' {
            let mut digit = || char::from(rest.next()?).to_digit(16);
            // `~E` is the empty timestamp.
            let Some((high, low)) = digit().zip(digit()) else {
                return (stem == record_stem("")).then(String::new);
            };
            bytes.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|timestamp| record_stem(timestamp) == stem)
}

/// `<family>/<suite>/<stem>.json` — one file is one record of one suite.
#[must_use]
pub fn record_path(family: &str, suite: &SuiteId, timestamp: &str) -> String {
    format!("{family}/{suite}/{}.json", record_stem(timestamp))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{
        assurance_record_path, record_path, record_stem, stem_timestamp, trust_decision_path,
    };
    use crate::ids::{SuiteId, TrustDecisionId};

    #[test]
    fn record_path_contains_suite_and_json_record() {
        let suite = SuiteId::new("SUITE-1");
        let path = record_path("runs", &suite, "2026-09-27T00:00:00Z");
        assert!(path.starts_with("runs/SUITE-1/"));
        assert!(
            std::path::Path::new(&path)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        );
        assert_eq!(
            trust_decision_path(&TrustDecisionId::parse("ETD-12").unwrap()),
            "trust/ETD-12.json"
        );
        assert_eq!(
            assurance_record_path("experiments", "0b9a7a52-8f0c-4d0e-9d57-3f1b2c6a1e44"),
            "experiments/0b9a7a52-8f0c-4d0e-9d57-3f1b2c6a1e44.json"
        );
    }

    #[test]
    fn a_stem_gives_its_timestamp_back() {
        for timestamp in ["2026-12-22T00:00:00Z", "", "x~3Ay", "\u{e9}"] {
            assert_eq!(
                stem_timestamp(&record_stem(timestamp)).as_deref(),
                Some(timestamp)
            );
        }
        for other in ["2026-12-22T00:00:00Z", "x~", "x~3", "x~3a", "~E~E", "~FF"] {
            assert_eq!(stem_timestamp(other), None, "{other}");
        }
    }

    #[test]
    fn distinct_timestamps_never_alias_a_record_stem() {
        assert_ne!(
            record_stem("x:y"),
            record_stem("x~3Ay"),
            "reserved characters and escape-looking text must encode distinctly"
        );
    }
}
