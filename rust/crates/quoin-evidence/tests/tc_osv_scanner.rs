// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Synthetic OSV-Scanner JSON exercises for the FR-149 adapter boundary.
//!
//! These inputs are hand-authored synthetic documents, not scanner captures or
//! evidence that OSV-Scanner matched an advisory.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use quoin_evidence::EvidenceError;
use quoin_evidence::adapters::{
    AdapterSelection, FindingResult, osv_advisory_artifact, parse_osv_scanner,
    select_finding_adapter,
};
use quoin_evidence::types::Finding;

const CLEAN: &str = r#"{"results":[{"source":{"path":"synthetic.cdx.json"},"packages":[{"package":{"name":"left-pad","version":"1.3.0","ecosystem":"npm","purl":"pkg:npm/left-pad@1.3.0"},"vulnerabilities":[],"groups":[]}]}]}"#;
const VULNERABLE: &str = r#"{"results":[{"source":{"path":"synthetic.cdx.json"},"packages":[{"package":{"name":"left-pad","version":"1.3.0","ecosystem":"npm","purl":"pkg:npm/left-pad@1.3.0"},"vulnerabilities":[{"id":"GHSA-synthetic","summary":"Synthetic finding"}],"groups":[{"ids":["GHSA-synthetic"],"max_severity":"HIGH"}]}]}]}"#;

// TC-9005 reported this purl and advisory identity in OSV-Scanner 2.7.1 output
// against the official Debian mirror. This minimal synthetic contract fixture
// includes only those reported fields, not the captured scanner report.
const DEBIAN_CONTRACT: &str = r#"{"results":[{"source":{"path":"synthetic-contract-fixture"},"packages":[{"package":{"purl":"pkg:deb/debian/libc6@2.36-9%2Bdeb12u4?arch=amd64&distro=debian-12"},"vulnerabilities":[{"id":"DSA-5497-2","upstream":["CVE-2023-4863","DEBIAN-CVE-2023-4863"]}],"groups":[]}]}]}"#;

/// A `producer-execute` result line naming a report of `length` bytes.
fn result_line(producer: &str, state: &str, path: &str, length: usize) -> String {
    format!(
        r#"{{"protocol":"engineering-assurance.producer-execution-result/v1","producer":{{"name":"{producer}"}},"state":{state},"artifacts":[{{"role":"advisory-report","path":"{path}","byteLength":{length}}}]}}"#
    )
}

const EXIT_0: &str = r#"{"kind":"completed","observation":{"exitCode":0}}"#;

/// Parse `report` as the artifact of a completed run that exited 0.
fn parse(report: &str) -> Result<FindingResult, EvidenceError> {
    let result = result_line("osv-scanner", EXIT_0, "out/osv-scanner.json", report.len());
    parse_osv_scanner(&result, Some(report))
}

fn adapter(tool: &str) -> &'static str {
    select_finding_adapter(AdapterSelection {
        adapter: None,
        tool: Some(tool),
    })
    .unwrap()
    .name
}

#[trace("FR-149-AC-1", "FR-149-AC-6")]
#[test]
fn synthetic_vulnerability_is_transcribed_and_tool_selection_is_registered() {
    let result = parse(VULNERABLE).unwrap();
    assert_eq!(adapter("osv-scanner 2.7.1"), "osv-scanner");
    assert_eq!(
        select_finding_adapter(AdapterSelection {
            adapter: Some("osv-scanner"),
            tool: None,
        })
        .unwrap()
        .name,
        "osv-scanner"
    );
    assert_eq!(adapter("cargo-audit 0.21"), "cargo-audit");
    assert_eq!(adapter("cargo-deny 0.19.8"), "cargo-deny");
    assert_eq!(result.tool.as_deref(), Some("osv-scanner"));
    assert_eq!(
        result.findings,
        [Finding {
            rule_id: "GHSA-synthetic".to_owned(),
            severity: Some("HIGH".to_owned()),
            message: Some("Synthetic finding".to_owned()),
            path: Some("pkg:npm/left-pad@1.3.0".to_owned()),
            line: None,
            trace_ids: None,
        }]
    );
}

#[trace("FR-149-AC-1")]
#[test]
fn minimal_debian_contract_fixture_preserves_reported_purl_and_advisory_id() {
    let result = parse(DEBIAN_CONTRACT).unwrap();
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].rule_id, "DSA-5497-2");
    assert_eq!(
        result.findings[0].path.as_deref(),
        Some("pkg:deb/debian/libc6@2.36-9%2Bdeb12u4?arch=amd64&distro=debian-12")
    );
}

#[trace("FR-149-AC-2", "FR-149-AC-8", "FR-149-AC-11")]
#[test]
fn synthetic_clean_report_is_recordable_without_database_or_rule_count_claims() {
    let result = parse(CLEAN).unwrap();
    assert_eq!(result.findings, [] as [quoin_evidence::Finding; 0]);
    assert_eq!(result.ruleset, None);
    assert_eq!(result.rules_evaluated, None);
}

#[trace("FR-149-AC-3", "FR-149-AC-4")]
#[test]
fn invalid_truncated_empty_and_missing_package_reports_are_refused() {
    for raw in [
        "not JSON",
        r#"{"results":["#,
        "{}",
        r#"{"results":[]}"#,
        r#"{"results":[{"source":{}}]}"#,
        r#"{"results":[{"packages":[]}] }"#,
    ] {
        assert!(parse(raw).is_err(), "accepted {raw}");
    }
    let error = parse(r#"{"results":[{"source":{}}]}"#)
        .unwrap_err()
        .to_string();
    assert!(error.contains("packages"), "{error}");
}

#[trace("FR-149-AC-5")]
#[test]
fn synthetic_vulnerability_without_an_id_is_refused() {
    let raw = r#"{"results":[{"packages":[{"package":{"name":"left-pad","version":"1.3.0"},"vulnerabilities":[{"summary":"missing id"}],"groups":[]}]}]}"#;
    let error = parse(raw).unwrap_err().to_string();
    assert!(error.contains("vulnerability"), "{error}");
    assert!(error.contains("package"), "{error}");
}

#[trace("FR-149-AC-7")]
#[test]
fn synthetic_vulnerability_without_a_purl_uses_name_and_version() {
    let raw = r#"{"results":[{"packages":[{"package":{"name":"left-pad","version":"1.3.0"},"vulnerabilities":[{"id":"GHSA-synthetic"}],"groups":[]}]}]}"#;
    let result = parse(raw).unwrap();
    assert_eq!(result.findings[0].path.as_deref(), Some("left-pad@1.3.0"));
}

#[trace("FR-149-AC-12")]
#[test]
fn vulnerable_packages_without_a_valid_identity_are_refused() {
    let raw_reports = [
        r#"{"results":[{"packages":[{"vulnerabilities":[{"id":"CVE-x"}],"groups":[]}]}]}"#,
        r#"{"results":[{"packages":[{"package":{"name":"","version":"1"},"vulnerabilities":[{"id":"CVE-x"}],"groups":[]}]}]}"#,
        r#"{"results":[{"packages":[{"package":{"name":"a","version":""},"vulnerabilities":[{"id":"CVE-x"}],"groups":[]}]}]}"#,
        r#"{"results":[{"packages":[{"package":{"name":"a","version":"1","purl":"pkg:npm/%ZZ@1"},"vulnerabilities":[{"id":"CVE-x"}],"groups":[]}]}]}"#,
    ];
    for raw in raw_reports {
        let error = parse(raw).unwrap_err().to_string();
        assert!(error.contains("package identity"), "{error}");
    }
}

// Hand-written in the shape `osv-scanner --all-packages --format json` writes:
// a clean package carries no `vulnerabilities` or `groups` member at all.
const ALL_PACKAGES_CLEAN: &str = r#"{"results":[{"source":{"path":"synthetic.cdx.json","type":"sbom"},"packages":[{"package":{"name":"left-pad","version":"1.3.0","ecosystem":"npm","purl":"pkg:npm/left-pad@1.3.0"}}]}]}"#;

#[trace("FR-149-AC-2")]
#[test]
fn a_package_without_a_vulnerabilities_member_is_a_clean_package() {
    assert_eq!(
        parse(ALL_PACKAGES_CLEAN).unwrap().findings,
        [] as [Finding; 0]
    );

    let mixed = r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/left-pad@1.3.0"}},{"package":{"purl":"pkg:npm/lodash@4.17.15"},"vulnerabilities":[{"id":"GHSA-synthetic"}],"groups":[]}]}]}"#;
    let findings = parse(mixed).unwrap().findings;
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].path.as_deref(), Some("pkg:npm/lodash@4.17.15"));
}

#[trace("FR-149-AC-3")]
#[test]
fn an_empty_results_array_is_refused_and_names_all_packages() {
    let error = parse(r#"{"results":[]}"#).unwrap_err().to_string();
    assert!(error.contains("--all-packages"), "{error}");
}

#[trace("FR-149-AC-14")]
#[test]
fn a_package_entry_that_is_not_a_package_result_is_refused() {
    for raw in [
        r#"{"results":[{"packages":[{}]}]}"#,
        r#"{"results":[{"packages":[{"package":{}}]}]}"#,
        r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/a@1"},"vulnerabilities":{}}]}]}"#,
        r#"{"results":[{"packages":[{"package":{"purl":"pkg:npm/a@1"},"vulnerabilities":null}]}]}"#,
    ] {
        assert!(parse(raw).is_err(), "accepted {raw}");
    }
}

#[trace("FR-149-AC-15")]
#[test]
fn only_a_completed_producer_result_with_exit_0_or_1_makes_its_report_readable() {
    let report = ALL_PACKAGES_CLEAN;
    let line = |producer: &str, state: &str| {
        result_line(producer, state, "out/osv-scanner.json", report.len())
    };
    let exit_1 = r#"{"kind":"completed","observation":{"exitCode":1}}"#;
    for state in [EXIT_0, exit_1] {
        assert!(parse_osv_scanner(&line("osv-scanner", state), Some(report)).is_ok());
    }

    for refused in [
        // A bare report, as a hand run writes it.
        report.to_owned(),
        line("syft", EXIT_0),
        line(
            "osv-scanner",
            r#"{"kind":"failed","reason":{"kind":"exit_code","value":127}}"#,
        ),
        line("osv-scanner", r#"{"kind":"timed_out"}"#),
        line(
            "osv-scanner",
            r#"{"kind":"completed","observation":{"exitCode":127}}"#,
        ),
        line("osv-scanner", r#"{"kind":"completed","observation":{}}"#),
        line("osv-scanner", EXIT_0).replace("advisory-report", "sbom"),
        result_line("osv-scanner", EXIT_0, "../osv-scanner.json", report.len()),
        result_line("osv-scanner", EXIT_0, "/tmp/osv-scanner.json", report.len()),
    ] {
        assert!(
            osv_advisory_artifact(&refused).is_err(),
            "accepted {refused}"
        );
        assert!(
            parse_osv_scanner(&refused, Some(report)).is_err(),
            "accepted {refused}"
        );
    }
    let bare = parse_osv_scanner(report, None).unwrap_err().to_string();
    assert!(bare.contains("producer-execute"), "{bare}");

    // A completed result whose report is absent, or is not the file it observed.
    let completed = line("osv-scanner", EXIT_0);
    assert!(parse_osv_scanner(&completed, None).is_err());
    let other = format!("{report}\n");
    assert!(parse_osv_scanner(&completed, Some(&other)).is_err());
}
