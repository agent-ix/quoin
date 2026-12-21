// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Synthetic join cases, joins over committed captured reports, and an opt-in
//! replay of an external authentic report.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::collections::BTreeMap;
use std::path::PathBuf;

use super::tests::{discharge, discharge_with, disposition, record, scan};
use super::{ScanOutcome, Tool, UnmatchedReason, join};

fn report(path: &str, id: &str) -> String {
    format!(
        r#"{{"results":[{{"source":{{"path":"synthetic.cdx.json"}},"packages":[{{"package":{{"name":"pkg","version":"1.0","purl":"{path}"}},"vulnerabilities":[{{"id":"{id}"}}],"groups":[]}}]}}]}}"#
    )
}

fn scan_osv(path: &str, id: &str) -> quoin_evidence::types::FindingRecord {
    scan(
        "osv-scanner 2.7.1",
        "osv-suite",
        "2026-08-01T00:00:00.000Z",
        &report(path, id),
    )
}

#[trace("FR-142-AC-23")]
#[test]
fn debian_os_package_purl_matches_while_a_spelling_mismatch_is_unmatched() {
    let debian = "pkg:deb/debian/libc6@2.36-9%2Bdeb12u4?arch=amd64&distro=debian-12";
    let matched = record("pkg:deb/debian/libc6@2.36-9+deb12u4?arch=arm64", None);
    let unmatched_record = record("pkg:npm/left-pad@1.3.0", None);
    let scans = [scan_osv(debian, "CVE-synthetic")];
    let joined = join(&[matched, unmatched_record], &scans, &discharge());
    assert_eq!(joined.records[0].advisories.len(), 1);
    assert_eq!(joined.records[0].advisories[0].tool, Tool::OsvScanner);
    assert_eq!(joined.records[0].advisories[0].rule_id, "CVE-synthetic");

    let spelling_mismatch = scan_osv("pkg:npm/left_pad@1.3.0", "GHSA-spelling");
    let unmatched = join(
        &[record("pkg:npm/left-pad@1.3.0", None)],
        &[spelling_mismatch],
        &discharge(),
    );
    assert_eq!(unmatched.unmatched.len(), 1);
    assert_eq!(unmatched.unmatched[0].reason, UnmatchedReason::NoRecord);
    assert_eq!(unmatched.unmatched[0].rule_id, "GHSA-spelling");
}

#[trace("FR-142-AC-23", "FR-149-AC-1")]
#[test]
fn minimal_debian_contract_fixture_keeps_reported_purl_and_id_through_the_join() {
    // The purl and vulnerability identifiers come from the TC-9005 OSV-Scanner
    // 2.7.1 output. This hand-authored envelope is a minimal synthetic contract
    // fixture, not a captured report.
    let purl = "pkg:deb/debian/libc6@2.36-9%2Bdeb12u4?arch=amd64&distro=debian-12";
    let raw = r#"{"results":[{"source":{"path":"synthetic-contract-fixture"},"packages":[{"package":{"purl":"pkg:deb/debian/libc6@2.36-9%2Bdeb12u4?arch=amd64&distro=debian-12"},"vulnerabilities":[{"id":"DSA-5497-2","upstream":["CVE-2023-4863","DEBIAN-CVE-2023-4863"]}],"groups":[]}]}]}"#;
    let scan = scan(
        "osv-scanner 2.7.1",
        "osv-suite",
        "2026-08-01T00:00:00.000Z",
        raw,
    );

    assert_eq!(scan.findings.len(), 1);
    assert_eq!(scan.findings[0].path.as_deref(), Some(purl));
    assert_eq!(scan.findings[0].rule_id, "DSA-5497-2");

    let joined = join(&[record(purl, None)], &[scan], &discharge());
    assert_eq!(joined.records[0].purl, purl);
    assert_eq!(joined.records[0].advisories.len(), 1);
    assert_eq!(joined.records[0].advisories[0].package, purl);
    assert_eq!(joined.records[0].advisories[0].rule_id, "DSA-5497-2");
    assert_eq!(joined.records[0].advisories[0].tool, Tool::OsvScanner);
}

/// Unedited captures: the four engineering-assurance FR-044 fixtures, and one
/// with a scoped npm package and an npm and a `PyPI` package both named `redis`.
const CAPTURED: [&str; 5] = [
    include_str!("../../../../../../tests/fixtures/evidence/osv-scanner/npm.json"),
    include_str!("../../../../../../tests/fixtures/evidence/osv-scanner/pypi.json"),
    include_str!("../../../../../../tests/fixtures/evidence/osv-scanner/go.json"),
    include_str!("../../../../../../tests/fixtures/evidence/osv-scanner/container.json"),
    include_str!("../../../../../../tests/fixtures/evidence/osv-scanner/names.json"),
];

#[trace("FR-142-AC-19")]
#[test]
fn captured_reports_attach_each_component_exactly_its_own_advisories() {
    // What each report states per purl, read from its JSON without the adapter.
    let reports: Vec<BTreeMap<String, Vec<String>>> =
        CAPTURED.iter().map(|raw| stated(raw)).collect();
    let records: Vec<_> = reports
        .iter()
        .flat_map(BTreeMap::keys)
        .map(|purl| record(purl, None))
        .collect();
    let known = [
        ("pkg:npm/lodash@4.17.20", "GHSA-35jh-r3h4-6jhm"),
        ("pkg:pypi/django@2.2.24", "PYSEC-2021-439"),
        ("pkg:golang/github.com/gin-gonic/gin@v1.7.0", "GO-2021-0052"),
        (
            "pkg:deb/debian/libwebp@0.6.1-2.1%2Bdeb11u1?arch=amd64&distro=debian-11",
            "DSA-5497-2",
        ),
        ("pkg:npm/%40hapi/hoek@8.3.2", "GHSA-22h7-7wwg-qmgg"),
        ("pkg:npm/redis@3.0.0", "GHSA-35q2-47q7-3pc3"),
        ("pkg:pypi/redis@4.4.1", "GHSA-24wv-mv5m-xv4h"),
    ];
    for (purl, id) in known {
        assert!(
            reports
                .iter()
                .filter_map(|report| report.get(purl))
                .any(|ids| ids.iter().any(|found| found == id)),
            "{purl} {id}"
        );
    }

    // The join reads only the newest scan of a tool (FR-142-AC-15), so each
    // capture is joined on its own, over the records of every capture.
    for (raw, report) in CAPTURED.iter().zip(&reports) {
        let scans = [scan(
            "osv-scanner 2.7.1",
            "osv-captured",
            "2026-11-29T00:00:00.000Z",
            raw,
        )];
        let joined = join(&records, &scans, &discharge());

        assert!(joined.unmatched.is_empty(), "{:?}", joined.unmatched);
        assert_eq!(joined.records.len(), records.len());
        for record in &joined.records {
            let mut attached: Vec<String> = record
                .advisories
                .iter()
                .map(|advisory| {
                    assert_eq!(advisory.package, record.purl);
                    advisory.rule_id.clone()
                })
                .collect();
            attached.sort();
            let own = report.get(&record.purl).cloned().unwrap_or_default();
            assert_eq!(attached, own, "{}", record.purl);
        }
    }
}

/// The sorted advisory ids a report states under each package purl.
fn stated(raw: &str) -> BTreeMap<String, Vec<String>> {
    let mut stated: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let document: serde_json::Value = serde_json::from_str(raw).unwrap();
    for source in document["results"].as_array().unwrap() {
        for package in source["packages"].as_array().unwrap() {
            let purl = package["package"]["purl"].as_str().unwrap();
            let ids = stated.entry(purl.to_owned()).or_default();
            for vulnerability in package["vulnerabilities"].as_array().into_iter().flatten() {
                ids.push(vulnerability["id"].as_str().unwrap().to_owned());
            }
            ids.sort();
        }
    }
    stated
}

/// Replay one caller-supplied authentic report without copying or normalizing
/// its bytes into this repository. See `tests/fixtures/evidence/README.md`.
#[trace("FR-142-AC-19", "FR-149-AC-10")]
#[ignore = "requires an external authentic report at QUOIN_TEST_OSV_REPORT"]
#[test]
fn tc_osv_scanner_authentic_ecosystem_report_is_parsed_and_joined() {
    let path = std::env::var_os("QUOIN_TEST_OSV_REPORT")
        .map(PathBuf::from)
        .expect("set QUOIN_TEST_OSV_REPORT to an absolute OSV-Scanner report path");
    assert!(
        path.is_absolute(),
        "report path must be absolute: {}",
        path.display()
    );
    let bytes = std::fs::read(&path).expect("caller-supplied report must be readable");
    let raw = std::str::from_utf8(&bytes).expect("OSV-Scanner report must be UTF-8");
    let scan = scan(
        "osv-scanner 2.7.1",
        "osv-authentic-report",
        "2026-11-13T00:00:00.000Z",
        raw,
    );
    let expected = [
        ("pkg:npm/lodash@4.17.20", "GHSA-35jh-r3h4-6jhm"),
        ("pkg:pypi/django@2.2.24", "PYSEC-2021-439"),
        ("pkg:golang/github.com/gin-gonic/gin@v1.7.0", "GO-2021-0052"),
        (
            "pkg:deb/debian/libwebp@0.6.1-2.1%2Bdeb11u1?arch=amd64&distro=debian-11",
            "DSA-5497-2",
        ),
        ("pkg:npm/%40hapi/hoek@8.3.2", "GHSA-22h7-7wwg-qmgg"),
        ("pkg:npm/redis@3.0.0", "GHSA-35q2-47q7-3pc3"),
        ("pkg:pypi/redis@4.4.1", "GHSA-24wv-mv5m-xv4h"),
    ];
    for (purl, id) in expected {
        assert!(
            scan.findings
                .iter()
                .any(|finding| finding.path.as_deref() == Some(purl) && finding.rule_id == id),
            "authentic report did not yield {id} at {purl}"
        );
    }

    let records: Vec<_> = expected
        .iter()
        .map(|(purl, _)| record(purl, None))
        .collect();
    let joined = join(&records, &[scan], &discharge());
    assert!(joined.unmatched.is_empty(), "{:?}", joined.unmatched);
    for (purl, id) in expected {
        let attached: Vec<_> = joined
            .records
            .iter()
            .flat_map(|record| &record.advisories)
            .filter(|advisory| advisory.rule_id == id)
            .collect();
        assert_eq!(attached.len(), 1, "{id}");
        assert_eq!(attached[0].package, purl);
        assert_eq!(attached[0].tool, Tool::OsvScanner);
    }

    let npm_redis = joined
        .records
        .iter()
        .find(|record| record.purl == "pkg:npm/redis@3.0.0")
        .expect("npm redis record");
    assert!(
        npm_redis
            .advisories
            .iter()
            .all(|advisory| { advisory.rule_id != "GHSA-24wv-mv5m-xv4h" })
    );
    let pypi_redis = joined
        .records
        .iter()
        .find(|record| record.purl == "pkg:pypi/redis@4.4.1")
        .expect("PyPI redis record");
    assert!(
        pypi_redis
            .advisories
            .iter()
            .all(|advisory| { advisory.rule_id != "GHSA-35q2-47q7-3pc3" })
    );
}

#[trace("FR-142-AC-20")]
#[test]
fn osv_assesses_deb_and_supported_ecosystems_but_not_lean_or_other_types() {
    let records = [
        record("pkg:npm/name@1.0", None),
        record("pkg:pypi/name@1.0", None),
        record("pkg:golang/example.com/name@1.0", None),
        record("pkg:deb/debian/name@1.0?distro=debian-12", None),
        record("pkg:lake/name@1.0", None),
        record("pkg:generic/name@1.0", None),
        record("pkg:other/name@1.0", None),
        record("pkg:cargo/name@1.0", None),
    ];
    let clean = r#"{"results":[{"packages":[{"package":{"name":"name","version":"1.0","purl":"pkg:npm/name@1.0"},"vulnerabilities":[],"groups":[]}]}]}"#;
    let osv = scan(
        "osv-scanner",
        "osv-suite",
        "2026-08-01T00:00:00.000Z",
        clean,
    );
    let joined = join(&records, &[osv], &discharge());
    let free: Vec<&str> = joined
        .records
        .iter()
        .filter(|record| record.free_of.contains(&Tool::OsvScanner))
        .map(|record| record.purl.as_str())
        .collect();
    assert_eq!(
        free,
        [
            "pkg:deb/debian/name@1.0?distro=debian-12",
            "pkg:golang/example.com/name@1.0",
            "pkg:npm/name@1.0",
            "pkg:pypi/name@1.0",
        ]
    );
    for purl in [
        "pkg:lake/name@1.0",
        "pkg:generic/name@1.0",
        "pkg:other/name@1.0",
        "pkg:cargo/name@1.0",
    ] {
        let record = joined
            .records
            .iter()
            .find(|record| record.purl == purl)
            .unwrap();
        assert!(!record.free_of.contains(&Tool::OsvScanner), "{purl}");
        assert!(!Tool::OsvScanner.assesses(purl), "{purl}");
    }
    assert!(Tool::OsvScanner.assesses("pkg:deb/debian/name@1.0?distro=debian-12"));
}

#[trace("FR-142-AC-24")]
#[test]
fn osv_dispositions_resolve_only_when_attested_after_the_scan() {
    let purl = "pkg:npm/example@1.0.0";
    let record = record(purl, Some("C-DISP"));
    let scan = scan_osv(purl, "GHSA-synthetic");

    let current = join(
        std::slice::from_ref(&record),
        std::slice::from_ref(&scan),
        &discharge(),
    );
    let advisory = &current.records[0].advisories[0];
    let super::Resolution::Resolved(fact) = &advisory.resolution else {
        panic!("disposition after the OSV scan should resolve it: {advisory:?}");
    };
    assert_eq!(
        fact.decision,
        quoin_compliance::DispositionDecision::AcceptedRisk
    );
    assert_eq!(fact.rationale, "no reachable path");
    assert_eq!(fact.approval_ref, "approval://CAB-7");
    assert_eq!(fact.attested_by, "reviewer-1");

    let earlier_fact = disposition(
        "C-DISP",
        "2026-07-30T00:00:00.000Z",
        "2026-09-01T00:00:00.000Z",
    );
    let earlier = join(&[record], &[scan], &discharge_with(&earlier_fact));
    assert_eq!(
        earlier.records[0].advisories[0].resolution,
        super::Resolution::Unresolved(super::Unresolved::ScanNewerThanAttestation)
    );
}

#[trace("FR-142-AC-25")]
#[test]
fn only_a_read_osv_scan_can_mark_an_assessed_record_free() {
    let purl = "pkg:npm/example@1.0.0";
    let raw = format!(
        r#"{{"results":[{{"packages":[{{"package":{{"purl":"{purl}"}},"vulnerabilities":[],"groups":[]}}]}}]}}"#
    );
    let clean = scan("osv-scanner", "osv-suite", "2026-08-01T00:00:00.000Z", &raw);
    let joined = join(&[record(purl, None)], &[clean], &discharge());
    let record = &joined.records[0];

    assert!(record.free_of.contains(&Tool::OsvScanner));
    assert!(!record.free_of.contains(&Tool::CargoAudit));
    assert!(!record.free_of.contains(&Tool::CargoDeny));
}

#[trace("FR-142-AC-27")]
#[test]
fn clean_osv_coverage_tracks_each_purl_type_and_missing_cargo_scan() {
    let raw = r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/example@1.0.0"},"vulnerabilities":[],"groups":[]},{"package":{"purl":"pkg:pypi/example@1.0.0"},"vulnerabilities":[],"groups":[]}]}]}"#;
    let osv = scan("osv-scanner", "osv-suite", "2026-08-01T00:00:00.000Z", raw);
    let joined = join(
        &[
            record("pkg:npm/example@1.0.0", None),
            record("pkg:pypi/example@1.0.0", None),
            record("pkg:lake/example@1.0.0", None),
            record("pkg:cargo/example@1.0.0", None),
        ],
        &[osv],
        &discharge(),
    );

    for purl in ["pkg:npm/example@1.0.0", "pkg:pypi/example@1.0.0"] {
        let record = joined
            .records
            .iter()
            .find(|record| record.purl == purl)
            .unwrap();
        assert!(record.free_of.contains(&Tool::OsvScanner), "{purl}");
    }
    let lake = joined
        .records
        .iter()
        .find(|record| record.purl == "pkg:lake/example@1.0.0")
        .unwrap();
    assert!(!lake.free_of.contains(&Tool::OsvScanner));
    assert!(!Tool::OsvScanner.assesses(&lake.purl));

    let cargo = joined
        .records
        .iter()
        .find(|record| record.purl == "pkg:cargo/example@1.0.0")
        .unwrap();
    assert!(!cargo.free_of.contains(&Tool::CargoAudit));
    assert!(!cargo.free_of.contains(&Tool::CargoDeny));
}

#[trace("FR-142-AC-26")]
#[test]
fn name_version_fallback_is_unmatched_and_blocks_supported_records_from_clean_claims() {
    let raw = r#"{"results":[{"packages":[{"package":{"name":"name","version":"1.0"},"vulnerabilities":[{"id":"CVE-fallback"}],"groups":[]}]}]}"#;
    let osv = scan("osv-scanner", "osv-suite", "2026-08-01T00:00:00.000Z", raw);
    let records = [
        record("pkg:npm/name@1.0", None),
        record("pkg:deb/debian/name@1.0", None),
        record("pkg:cargo/name@1.0", None),
    ];
    let joined = join(&records, &[osv], &discharge());
    assert_eq!(joined.unmatched.len(), 1);
    assert_eq!(joined.unmatched[0].reason, UnmatchedReason::NoPurl);
    assert_eq!(joined.unmatched[0].package.as_deref(), Some("name@1.0"));
    assert!(
        joined
            .records
            .iter()
            .all(|record| { !record.free_of.contains(&Tool::OsvScanner) })
    );
    let read = joined
        .scans
        .iter()
        .find(|state| state.tool == Tool::OsvScanner)
        .unwrap();
    assert!(matches!(
        read.outcome,
        ScanOutcome::Read { advisories: 1, .. }
    ));
}

#[trace("FR-142-AC-38")]
#[test]
fn an_osv_finding_attaches_to_the_cargo_record_of_its_purl() {
    let purl = "pkg:cargo/time@0.1.43";
    let scans = [scan_osv(purl, "RUSTSEC-synthetic")];
    let joined = join(&[record(purl, None)], &scans, &discharge());

    assert_eq!(joined.unmatched, []);
    assert_eq!(joined.records[0].advisories.len(), 1);
    assert_eq!(joined.records[0].advisories[0].tool, Tool::OsvScanner);
    assert_eq!(joined.records[0].advisories[0].rule_id, "RUSTSEC-synthetic");
}
