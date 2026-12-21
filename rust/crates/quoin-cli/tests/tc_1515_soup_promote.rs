// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

//! The `quoin soup promote` command surface (FR-141).
//!
//! The owning module is `spec-objects-security`, read in place from
//! `SPEC_OBJECTS_SECURITY_DIR` (its `spec_objects_security` package directory)
//! or the checkout next to this repository; nothing of it is copied here. The
//! components come from the real `CycloneDX` fixture, extended in the test with
//! further components of the same shape. Validation needs `quire` on `PATH`.

mod installed_binary;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};

const PURL_A: &str =
    "pkg:npm/semver@7.6.3?download_url=http%3A%2F%2Fnpm.ix%2Fsemver%2F-%2Fsemver-7.6.3.tgz";
const PURL_B: &str = "pkg:cargo/serde@1.0.228";
const PURL_C: &str = "pkg:npm/%40scope/left-pad@1.3.0";

fn module() -> PathBuf {
    let root = std::env::var_os("SPEC_OBJECTS_SECURITY_DIR").map_or_else(
        || {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../../spec-objects-security/spec_objects_security")
        },
        |configured| quoin_test_support::module_dir(configured, "spec_objects_security"),
    );
    // Canonicalised: `quire` rejects `..` in `--module`.
    let root = std::fs::canonicalize(&root).unwrap_or_else(|error| {
        panic!(
            "the spec-objects-security module is not at {}: {error}. Check out \
             agent-ix/spec-objects-security next to this repository, or set \
             SPEC_OBJECTS_SECURITY_DIR to its spec_objects_security directory",
            root.display()
        )
    });
    assert!(
        root.join("skeletons/soup_record.md").is_file(),
        "the spec-objects-security soup_record skeleton is not at {}. These tests use the \
         module in place and keep no copy: check out agent-ix/spec-objects-security at or \
         after PLAT-1514 (#45) next to this repository, or set SPEC_OBJECTS_SECURITY_DIR to \
         its spec_objects_security directory",
        root.display()
    );
    root
}

fn fixture() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/fixtures/evidence/cyclonedx-real.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The real `CycloneDX` document with `extra` appended to
/// the real component list.
fn cyclonedx(extra: &[Value]) -> Value {
    let mut document = fixture();
    let components = document["components"].as_array_mut().unwrap();
    components.extend(extra.iter().cloned());
    document
}

fn component(name: &str, version: &str, purl: Option<&str>) -> Value {
    let mut value = json!({ "type": "library", "name": name, "version": version });
    if let Some(purl) = purl {
        value["purl"] = json!(purl);
    }
    value
}

fn write(dir: &Path, name: &str, document: &Value) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string(document).unwrap()).unwrap();
    path
}

fn promote(sbom: &Path, extra: &[&str]) -> Output {
    Command::new(installed_binary::quoin_binary())
        .args(["soup", "promote"])
        .arg(sbom)
        .args(extra)
        .output()
        .unwrap()
}

fn with_module(sbom: &Path, out: &Path, extra: &[&str]) -> Output {
    let module = module();
    let mut args = vec![
        "--out",
        out.to_str().unwrap(),
        "--module",
        module.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    promote(sbom, &args)
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_or_default(|entries| entries.flatten().map(|e| e.path()).collect());
    found.sort();
    found
}

fn snapshot(dir: &Path) -> Vec<(PathBuf, String)> {
    files(dir)
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            (path, text)
        })
        .collect()
}

fn three() -> Vec<Value> {
    vec![
        component("serde", "1.0.228", Some(PURL_B)),
        component("left-pad", "1.3.0", Some(PURL_C)),
    ]
}

fn validates(record: &Path) {
    let output = Command::new("quire")
        .args(["validate", "--module"])
        .arg(module())
        .arg(record)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        record.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn field(record: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(record).unwrap();
    let front = text
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---")
        .unwrap()
        .0;
    front
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{key}: ")))
        .map(|value| serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_owned()))
}

#[trace("FR-141-AC-1", "FR-141-AC-4")]
#[test]
fn a_cyclonedx_and_an_spdx_inventory_promote_to_valid_records_with_no_fact_reference() {
    let work = tempfile::tempdir().unwrap();
    let cdx = write(work.path(), "bom.json", &cyclonedx(&three()));
    let spdx = write(
        work.path(),
        "spdx.json",
        &json!({"spdxVersion": "SPDX-2.3", "packages": [
            {"name": "semver", "versionInfo": "7.6.3", "externalRefs": [{"referenceType": "purl", "referenceLocator": PURL_A}]},
            {"name": "serde", "versionInfo": "1.0.228", "externalRefs": [{"referenceType": "purl", "referenceLocator": PURL_B}]},
            {"name": "left-pad", "versionInfo": "1.3.0", "externalRefs": [{"referenceType": "purl", "referenceLocator": PURL_C}]},
        ]}),
    );
    for (sbom, out) in [(&cdx, "cdx"), (&spdx, "spdx")] {
        let out = work.path().join(out);
        let run = with_module(sbom, &out, &[]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let written = files(&out);
        assert_eq!(written.len(), 3);
        for record in &written {
            validates(record);
            assert_eq!(field(record, "license_fact_ref"), None);
            assert_eq!(field(record, "disposition_clause"), None);
            assert_eq!(field(record, "type").as_deref(), Some("soup_record"));
        }
        let names: Vec<_> = written.iter().map(|p| field(p, "name").unwrap()).collect();
        assert_eq!(names, ["serde", "left-pad", "semver"]);
        let versions: Vec<_> = written
            .iter()
            .map(|p| field(p, "version").unwrap())
            .collect();
        assert_eq!(versions, ["1.0.228", "1.3.0", "7.6.3"]);
    }
}

#[trace("FR-141-AC-18", "FR-141-AC-19")]
#[test]
fn tc_2436_spdx3_json_ld_and_spdx23_promote_to_identical_soup_records() {
    let work = tempfile::tempdir().unwrap();
    let spdx23 = write(
        work.path(),
        "spdx23.json",
        &json!({"spdxVersion": "SPDX-2.3", "packages": [
            {"name": "widget", "versionInfo": "1.2.3", "supplier": "Organization: Acme Corp",
             "licenseDeclared": "MIT OR Apache-2.0",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:npm/widget@1.2.3"}]},
            {"name": "bare", "versionInfo": "4.5.6",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:cargo/bare@4.5.6"}]},
            {"name": "plain", "versionInfo": "7.8.9", "licenseDeclared": "MIT",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:npm/plain@7.8.9"}]},
            {"name": "", "versionInfo": "1"}
        ]}),
    );
    let spdx3 = write(
        work.path(),
        "spdx3.json",
        &json!({
            "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
            "@graph": [
                {"type": "Organization", "spdxId": "urn:acme", "name": "Acme Corp"},
                {"type": "simplelicensing_LicenseExpression", "spdxId": "urn:widget-license",
                 "simplelicensing_licenseExpression": "MIT OR Apache-2.0"},
                {"type": "software_Package", "spdxId": "urn:widget", "name": "widget",
                 "software_packageVersion": "1.2.3", "software_packageUrl": "pkg:npm/widget@1.2.3",
                 "suppliedBy": "urn:acme"},
                {"type": "Relationship", "spdxId": "urn:declared-license", "from": "urn:widget",
                 "relationshipType": "hasDeclaredLicense", "to": ["urn:widget-license"]},
                {"type": "simplelicensing_LicenseExpression", "spdxId": "urn:plain-license",
                 "simplelicensing_licenseExpression": "MIT"},
                {"type": "software_Package", "spdxId": "urn:plain", "name": "plain",
                 "software_packageVersion": "7.8.9", "software_packageUrl": "pkg:npm/plain@7.8.9"},
                {"type": "Relationship", "spdxId": "urn:plain-license-relation", "from": "urn:plain",
                 "relationshipType": "hasDeclaredLicense", "to": ["urn:plain-license"]},
                {"type": "software_Package", "spdxId": "urn:bare", "name": "bare",
                 "software_packageVersion": "4.5.6",
                 "externalIdentifier": [{"type": "ExternalIdentifier", "externalIdentifierType": "packageUrl",
                                          "identifier": "pkg:cargo/bare@4.5.6"}]},
                {"type": "software_Package", "spdxId": "urn:anonymous", "name": "",
                 "software_packageVersion": "1"}
            ]
        }),
    );
    let out23 = work.path().join("out-23");
    let out3 = work.path().join("out-3");
    let mut reports = Vec::new();
    for (sbom, out) in [(&spdx23, &out23), (&spdx3, &out3)] {
        let run = with_module(sbom, out, &[]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        for record in files(out) {
            validates(&record);
        }
        reports.push(stdout(&run));
    }
    let record_texts = |dir: &Path| {
        files(dir)
            .into_iter()
            .map(|path| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read_to_string(path).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(record_texts(&out3), record_texts(&out23));
    let normalize_report =
        |report: &str, out: &Path| report.replace(&out.to_string_lossy().to_string(), "<out>");
    assert_eq!(
        normalize_report(&reports[0], &out23),
        normalize_report(&reports[1], &out3)
    );
}

#[trace(
    "FR-041-AC-2",
    "FR-041-AC-10",
    "FR-041-AC-11",
    "FR-141-AC-18",
    "FR-141-AC-19"
)]
#[test]
fn tc_2436_spdx2_spdx3_promotion_parity_fixture_has_equal_six_record_projections() {
    let work = tempfile::tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/fixtures/evidence");
    let mut spdx23: Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures.join("spdx-example8-23.json")).unwrap(),
    )
    .unwrap();
    let mut spdx3: Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures.join("spdx-example8-30.json")).unwrap(),
    )
    .unwrap();
    // The upstream example8 outputs contain no PURLs. Enrich only these test
    // copies with valid PURLs of type `generic`: lowercase hyphenated package
    // names and source versions copied verbatim. Apply the same mapping to
    // both serializations of each package. This is a promotion parity fixture,
    // not a claim that the upstream build outputs themselves carried PURLs.
    let purl_for = |name: &str, version: Option<&str>| {
        let slug = name
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("-");
        version.map_or_else(
            || format!("pkg:generic/{slug}"),
            |version| format!("pkg:generic/{slug}@{version}"),
        )
    };
    for package in spdx23["packages"].as_array_mut().unwrap() {
        let name = package["name"].as_str().unwrap().to_owned();
        let version = package["versionInfo"].as_str().map(str::to_owned);
        let purl = purl_for(&name, version.as_deref());
        package["externalRefs"] = json!([{
            "referenceCategory": "PACKAGE-MANAGER",
            "referenceType": "purl",
            "referenceLocator": purl
        }]);
    }
    for package in spdx3["@graph"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .filter(|element| element["type"] == "software_Package")
    {
        let name = package["name"].as_str().unwrap().to_owned();
        let version = package["software_packageVersion"]
            .as_str()
            .map(str::to_owned);
        package["software_packageUrl"] = json!(purl_for(&name, version.as_deref()));
    }
    let spdx23 = write(work.path(), "spdx23.json", &spdx23);
    let spdx3 = write(work.path(), "spdx3.json", &spdx3);
    let out23 = work.path().join("out-23");
    let out3 = work.path().join("out-3");
    assert!(with_module(&spdx23, &out23, &[]).status.success());
    assert!(with_module(&spdx3, &out3, &[]).status.success());
    assert_eq!(files(&out23).len(), 6);
    assert_eq!(files(&out3).len(), 6);
    let record_texts = |dir: &Path| {
        files(dir)
            .into_iter()
            .map(|path| {
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    std::fs::read_to_string(path).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(record_texts(&out23), record_texts(&out3));
    let example = record_of(&out23, "pkg:generic/examplemaven@0.0.1");
    validates(&example);
    assert_eq!(field(&example, "name").as_deref(), Some("examplemaven"));
    assert_eq!(field(&example, "version").as_deref(), Some("0.0.1"));
    assert_eq!(field(&example, "supplier").as_deref(), Some("SPDX"));
    assert_eq!(field(&example, "license").as_deref(), Some("Apache-2.0"));
    let junit = record_of(&out3, "pkg:generic/junit@3.8.1");
    assert_eq!(field(&junit, "license").as_deref(), Some("CPL-1.0"));
}

#[trace("FR-041-AC-13", "FR-141-AC-9")]
#[test]
fn tc_2436_spdx3_graph_refusal_matches_cli_refusal_without_writes() {
    let work = tempfile::tempdir().unwrap();
    let duplicate_id = json!({"@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld","spdxVersion":"SPDX-2.3",
    "packages":[{"name":"fallback-must-not-be-used","versionInfo":"1"}],
    "@graph":[
        {"type":"software_Package","spdxId":"urn:duplicate","name":"one"},
        {"type":"Organization","spdxId":"urn:duplicate","name":"ambiguous"}
    ]});
    let missing_id = json!({"@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld","spdxVersion":"SPDX-2.3",
        "packages":[{"name":"fallback-must-not-be-used","versionInfo":"1"}],
        "@graph":[{"type":"software_Package","name":"missing-id"}]});
    let spdx3_duplicate = write(work.path(), "duplicate-id.json", &duplicate_id);
    let spdx3_missing = write(work.path(), "missing-id.json", &missing_id);
    let spdx23 = write(
        work.path(),
        "invalid-spdx23.json",
        &json!({"message":"not an SBOM"}),
    );
    for (input, label) in [
        (&spdx3_duplicate, "spdx3-duplicate"),
        (&spdx3_missing, "spdx3-missing"),
        (&spdx23, "spdx23"),
    ] {
        let out = work.path().join(format!("out-{label}"));
        let run = with_module(input, &out, &[]);
        assert_eq!(run.status.code(), Some(2), "{}", stdout(&run));
        assert!(!out.exists(), "{}", out.display());
    }
}

#[trace("FR-041-AC-11", "FR-141-AC-18")]
#[test]
fn tc_2436_spdx23_supplier_is_written_to_a_real_soup_record() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(
        work.path(),
        "spdx23.json",
        &json!({"spdxVersion":"SPDX-2.3","packages":[
            {"name":"supplier-check","versionInfo":"1.2.3","supplier":"Organization: Accepted Supplier",
             "licenseDeclared":"MIT","externalRefs":[{"referenceCategory":"PACKAGE-MANAGER","referenceType":"purl","referenceLocator":"pkg:generic/supplier-check@1.2.3"}]}
        ]}),
    );
    let out = work.path().join("out");
    let run = with_module(&sbom, &out, &[]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(files(&out).len(), 1);
    let record = record_of(&out, "pkg:generic/supplier-check@1.2.3");
    validates(&record);
    assert_eq!(
        field(&record, "supplier").as_deref(),
        Some("Accepted Supplier")
    );
    assert_eq!(field(&record, "license").as_deref(), Some("MIT"));
}

#[trace("FR-141-AC-3", "FR-141-AC-18")]
#[test]
fn tc_2436_spdx2_and_spdx3_components_without_purls_are_skipped_without_losing_valid_records() {
    let work = tempfile::tempdir().unwrap();
    let spdx23 = write(
        work.path(),
        "spdx23.json",
        &json!({"spdxVersion":"SPDX-2.3","packages":[
            {"name":"kept","versionInfo":"1","supplier":"Organization: Kept Supplier","licenseDeclared":"MIT",
             "externalRefs":[{"referenceType":"purl","referenceLocator":"pkg:generic/kept@1"}]},
            {"name":"skipped","versionInfo":"1"}
        ]}),
    );
    let spdx3 = write(
        work.path(),
        "spdx3.json",
        &json!({"@context":"https://spdx.org/rdf/3.0.1/spdx-context.jsonld","@graph":[
            {"type":"Organization","spdxId":"urn:supplier","name":"Kept Supplier"},
            {"type":"software_Package","spdxId":"urn:kept","name":"kept","software_packageVersion":"1",
             "software_packageUrl":"pkg:generic/kept@1","suppliedBy":"urn:supplier"},
            {"type":"Relationship","spdxId":"urn:license-rel","from":"urn:kept","relationshipType":"hasDeclaredLicense","to":["urn:mit"]},
            {"type":"simplelicensing_LicenseExpression","spdxId":"urn:mit","simplelicensing_licenseExpression":"MIT"},
            {"type":"software_Package","spdxId":"urn:skipped","name":"skipped","software_packageVersion":"1"}
        ]}),
    );
    let out23 = work.path().join("out-23");
    let out3 = work.path().join("out-3");
    for (input, out) in [(&spdx23, &out23), (&spdx3, &out3)] {
        let run = with_module(input, out, &[]);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let report = stdout(&run);
        assert!(has_line(&report, "components read: 2"), "{report}");
        assert!(has_line(&report, "records created: 1"), "{report}");
        assert!(has_line(&report, "components skipped: 1"), "{report}");
        assert!(report.lines().any(|line| line == "  skipped@1"), "{report}");
        assert_eq!(files(out).len(), 1);
        let kept = record_of(out, "pkg:generic/kept@1");
        assert_eq!(field(&kept, "supplier").as_deref(), Some("Kept Supplier"));
        assert_eq!(field(&kept, "license").as_deref(), Some("MIT"));
    }
}

#[trace("FR-141-AC-2", "FR-141-AC-3")]
#[test]
fn the_report_accounts_for_every_component_and_names_a_skipped_one() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(
        work.path(),
        "bom.json",
        &cyclonedx(&[
            component("serde", "1.0.228", Some(PURL_B)),
            component("serde", "1.0.228", Some(PURL_B)),
            component("vendored-blob", "2.0", None),
            json!({ "type": "library", "version": "9" }),
        ]),
    );
    let out = work.path().join("soup");
    let run = with_module(&sbom, &out, &[]);
    assert!(run.status.success());
    let report = stdout(&run);
    for line in [
        "components read: 4",
        "records created: 2",
        "records unchanged: 0",
        "merged duplicates: 1",
        "components skipped: 1",
        "  vendored-blob@2.0",
    ] {
        assert!(report.lines().any(|l| l == line), "{line}\n{report}");
    }
    assert_eq!(files(&out).len(), 2);
}

#[trace("FR-141-AC-4", "FR-141-AC-10")]
#[test]
fn a_new_record_carries_no_reviewer_field_and_an_unstated_discharge_is_unmatched() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let out = work.path().join("soup");
    let repo = work.path().join("repo");
    std::fs::create_dir_all(repo.join("spec")).unwrap();
    let run = with_module(
        &sbom,
        &out,
        &["--repo", repo.to_str().unwrap(), "--discharges", "OB-NOPE"],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout(&run).lines().any(|l| l == "unmatched: OB-NOPE"));
    let record = files(&out).remove(0);
    for key in [
        "serves",
        "known_anomalies",
        "support_status",
        "end_of_support",
        "supplier",
        "disposition_clause",
    ] {
        assert_eq!(field(&record, key), None, "{key}");
    }
    assert_eq!(field(&record, "version").as_deref(), Some("7.6.3"));
}

#[trace("FR-141-AC-4")]
#[test]
fn a_stated_obligation_is_written_verbatim_as_the_disposition_clause() {
    let work = tempfile::tempdir().unwrap();
    let repo = work.path().join("repo");
    let spec = repo.join("spec/functional");
    std::fs::create_dir_all(&spec).unwrap();
    let requirement = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../spec/functional/FR-141-promote-sbom-components-to-soup-records.md");
    std::fs::copy(requirement, spec.join("FR-141.md")).unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let out = work.path().join("soup");
    let run = with_module(
        &sbom,
        &out,
        &[
            "--repo",
            repo.to_str().unwrap(),
            "--discharges",
            "FR-141-AC-1",
        ],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(!stdout(&run).contains("unmatched"), "{}", stdout(&run));
    let record = files(&out).remove(0);
    assert_eq!(
        field(&record, "disposition_clause").as_deref(),
        Some("FR-141-AC-1")
    );
    validates(&record);
}

#[trace("FR-141-AC-26")]
#[test]
fn multi_component_promotion_with_discharges_refuses_before_writing() {
    let work = tempfile::tempdir().unwrap();
    let repo = work.path().join("repo");
    let spec = repo.join("spec/functional");
    std::fs::create_dir_all(&spec).unwrap();
    let requirement = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../spec/functional/FR-141-promote-sbom-components-to-soup-records.md");
    std::fs::copy(requirement, spec.join("FR-141.md")).unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&three()));
    let out = work.path().join("soup");
    let run = with_module(
        &sbom,
        &out,
        &[
            "--repo",
            repo.to_str().unwrap(),
            "--discharges",
            "FR-141-AC-1",
        ],
    );

    assert_eq!(run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("soup.multi_component_discharge"),
        "{stderr}"
    );
    assert!(stderr.contains("3 soup_records"), "{stderr}");
    assert_eq!(files(&out), [] as [std::path::PathBuf; 0]);
}

#[trace("FR-141-AC-5", "FR-141-AC-7")]
#[test]
fn promoting_again_changes_no_file_and_never_touches_a_reviewed_record() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&three()));
    let out = work.path().join("soup");
    assert!(with_module(&sbom, &out, &[]).status.success());
    let reviewed = files(&out).remove(0);
    let mut text = std::fs::read_to_string(&reviewed).unwrap();
    text = text.replacen("\n---\n", "\nsupport_status: community_supported\n---\n", 1);
    std::fs::write(&reviewed, &text).unwrap();
    let before = snapshot(&out);
    let again = with_module(&sbom, &out, &[]);
    assert!(again.status.success());
    assert_eq!(snapshot(&out), before);
    let report = stdout(&again);
    assert!(
        report.lines().any(|l| l == "records created: 0"),
        "{report}"
    );
    assert!(
        report.lines().any(|l| l == "records unchanged: 3"),
        "{report}"
    );
}

#[trace("FR-141-AC-6")]
#[test]
fn a_bumped_version_gets_a_new_record_and_reports_the_old_one_as_superseded() {
    let work = tempfile::tempdir().unwrap();
    let out = work.path().join("soup");
    let old = write(
        work.path(),
        "old.json",
        &cyclonedx(&[component("serde", "1.0.228", Some(PURL_B))]),
    );
    assert!(with_module(&old, &out, &[]).status.success());
    let before = snapshot(&out);
    let bumped = write(
        work.path(),
        "new.json",
        &cyclonedx(&[component(
            "serde",
            "1.0.229",
            Some("pkg:cargo/serde@1.0.229"),
        )]),
    );
    let run = with_module(&bumped, &out, &[]);
    assert!(run.status.success());
    let after = snapshot(&out);
    assert_eq!(after.len(), before.len() + 1);
    for entry in &before {
        assert!(after.contains(entry), "{} was modified", entry.0.display());
    }
    let report = stdout(&run);
    assert!(
        report.lines().any(|l| l == "superseded candidates: 1"),
        "{report}"
    );
    assert!(
        report.contains(&format!("{PURL_B} superseded by pkg:cargo/serde@1.0.229")),
        "{report}"
    );
}

#[trace("FR-141-AC-8")]
#[test]
fn without_the_owning_module_the_command_names_it_and_writes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let out = work.path().join("soup");
    let empty = tempfile::tempdir().unwrap();
    let run = promote(
        &sbom,
        &[
            "--out",
            out.to_str().unwrap(),
            "--module",
            empty.path().to_str().unwrap(),
        ],
    );
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("spec-objects-security"));
    assert!(!out.exists());
}

#[trace("FR-141-AC-9")]
#[test]
fn a_document_that_is_not_an_sbom_is_refused_and_writes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &json!({ "hello": "world" }));
    let out = work.path().join("soup");
    let run = with_module(&sbom, &out, &[]);
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("neither a CycloneDX"));
    assert!(!out.exists());
}

#[trace("FR-141-AC-11")]
#[test]
fn a_record_in_another_records_directory_stops_a_second_one_being_written() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let records = work.path().join("records");
    assert!(with_module(&sbom, &records, &[]).status.success());
    let out = work.path().join("out");
    let run = with_module(&sbom, &out, &["--records", records.to_str().unwrap()]);
    assert!(run.status.success());
    assert_eq!(files(&out), [] as [std::path::PathBuf; 0]);
    assert!(stdout(&run).lines().any(|l| l == "records unchanged: 1"));
}

#[trace("FR-141-AC-12")]
#[test]
fn two_records_with_one_purl_stop_the_command_naming_both_files() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let records = work.path().join("records");
    assert!(with_module(&sbom, &records, &[]).status.success());
    let first = files(&records).remove(0);
    let second = records.join("copy.md");
    std::fs::copy(&first, &second).unwrap();
    let out = work.path().join("out");
    let run = with_module(&sbom, &out, &["--records", records.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("copy.md"), "{stderr}");
    assert!(
        stderr.contains(first.file_name().unwrap().to_str().unwrap()),
        "{stderr}"
    );
    assert!(!out.exists());
}

#[trace("FR-141-AC-13")]
#[test]
fn with_no_out_records_land_in_spec_soup_under_separator_free_names() {
    let work = tempfile::tempdir().unwrap();
    let repo = work.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&three()));
    let module = module();
    let run = promote(
        &sbom,
        &[
            "--repo",
            repo.to_str().unwrap(),
            "--module",
            module.to_str().unwrap(),
        ],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let written = files(&repo.join("spec/soup"));
    assert_eq!(written.len(), 3);
    let names: std::collections::BTreeSet<String> = written
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 3);
    assert!(
        names
            .iter()
            .all(|n| Path::new(n).extension().is_some_and(|e| e == "md"))
    );
    assert!(names.contains("pkg%3Acargo%2Fserde%401.0.228.md"));
}

#[trace("FR-141-AC-15")]
#[test]
fn an_occupied_destination_stops_the_command_before_any_record_is_written() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(
        work.path(),
        "bom.json",
        &cyclonedx(&[component("serde", "1.0.228", Some(PURL_B))]),
    );
    let out = work.path().join("soup");
    std::fs::create_dir_all(&out).unwrap();
    let squatter = out.join("pkg%3Acargo%2Fserde%401.0.228.md");
    std::fs::write(&squatter, "# notes, not a record\n").unwrap();
    let before = snapshot(&out);
    let run = with_module(&sbom, &out, &[]);
    assert_eq!(run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("pkg%3Acargo%2Fserde%401.0.228.md"),
        "{stderr}"
    );
    assert_eq!(snapshot(&out), before);
}

#[trace("FR-141-AC-16")]
#[test]
fn a_component_with_a_control_character_in_its_name_is_skipped_and_listed() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(
        work.path(),
        "bom.json",
        &cyclonedx(&[component("evil", "1", Some("pkg:npm/ev%0A%23%23il@1"))]),
    );
    let out = work.path().join("soup");
    let run = with_module(&sbom, &out, &[]);
    assert!(run.status.success());
    let report = stdout(&run);
    assert!(
        report.lines().any(|l| l == "components skipped: 1"),
        "{report}"
    );
    assert!(report.contains("pkg:npm/ev%0A%23%23il@1"), "{report}");
    assert_eq!(files(&out).len(), 1);
}

#[trace("FR-141-AC-17")]
#[test]
fn a_qualified_purl_is_named_without_its_qualifiers() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let out = work.path().join("soup");
    assert!(with_module(&sbom, &out, &[]).status.success());
    let written = files(&out);
    assert_eq!(
        written[0].file_name().unwrap().to_str().unwrap(),
        "pkg%3Anpm%2Fsemver%407.6.3.md"
    );
}

#[trace("FR-141-AC-17")]
#[test]
fn a_record_file_that_cannot_be_read_in_full_is_refused_by_name() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&[]));
    let records = work.path().join("records");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join("huge.md"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    let out = work.path().join("out");
    let run = with_module(&sbom, &out, &["--records", records.to_str().unwrap()]);
    assert_eq!(run.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run.stderr).contains("huge.md"));
    assert!(!out.exists());
}

#[trace("FR-141-AC-5", "FR-141-AC-14")]
#[test]
fn a_record_with_crlf_line_endings_is_still_found_and_ids_continue_after_it() {
    let work = tempfile::tempdir().unwrap();
    let out = work.path().join("soup");
    std::fs::create_dir_all(&out).unwrap();
    let crlf = format!(
        "---\r\nid: SOUP-007\r\ntitle: \"semver\"\r\ntype: soup_record\r\nobject: soup_record\r\npurl: \"{PURL_A}\"\r\n---\r\n# [SOUP-007] semver\r\n"
    );
    let reviewed = out.join("reviewed.md");
    std::fs::write(&reviewed, &crlf).unwrap();
    let sbom = write(work.path(), "bom.json", &cyclonedx(&three()));
    let run = with_module(&sbom, &out, &[]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(stdout(&run).lines().any(|l| l == "records unchanged: 1"));
    assert_eq!(std::fs::read_to_string(&reviewed).unwrap(), crlf);
    let ids: Vec<_> = files(&out)
        .iter()
        .filter(|p| *p != &reviewed)
        .map(|p| field(p, "id").unwrap())
        .collect();
    assert_eq!(ids, ["SOUP-008", "SOUP-009"]);
}

/// A minimal `CycloneDX` document of exactly these components.
fn bom(components: &[Value]) -> Value {
    json!({ "bomFormat": "CycloneDX", "specVersion": "1.6", "components": components })
}

/// A purl-bearing `CycloneDX` component carrying the given extra members.
fn with(purl: &str, name: &str, extra: &Value) -> Value {
    let mut value = component(name, "1", Some(purl));
    for (key, member) in extra.as_object().unwrap() {
        value[key] = member.clone();
    }
    value
}

fn promoted(sbom: &Value) -> (tempfile::TempDir, PathBuf, Output) {
    let work = tempfile::tempdir().unwrap();
    let path = write(work.path(), "bom.json", sbom);
    let out = work.path().join("soup");
    let run = with_module(&path, &out, &[]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    (work, out, run)
}

#[trace("FR-141-AC-1", "NFR-030-AC-1")]
#[test]
fn optional_values_absent_from_the_sbom_stay_absent_in_the_promoted_record() {
    let purl = "pkg:npm/bare@1";
    let (_work, out, _) = promoted(&bom(&[with(purl, "bare", &json!({}))]));
    let record = record_of(&out, purl);
    let text = std::fs::read_to_string(&record).unwrap();

    assert_eq!(field(&record, "purl").as_deref(), Some(purl));
    assert_eq!(field(&record, "version").as_deref(), Some("1"));
    for absent in [
        "supplier:",
        "license:",
        "end_of_support:",
        "support_status:",
        "serves:",
        "known_anomalies:",
    ] {
        assert!(!text.contains(absent), "{absent} in {text}");
    }
    assert!(!text.contains("unknown"), "{text}");
}

fn record_of(out: &Path, purl: &str) -> PathBuf {
    out.join(format!(
        "{}.md",
        purl.replace(':', "%3A")
            .replace('/', "%2F")
            .replace('@', "%40")
    ))
}

/// The declared texts listed for `symbol` under the multiple-licence heading,
/// one per line.
fn listed_texts<'a>(report: &'a str, symbol: &str) -> Vec<&'a str> {
    report
        .lines()
        .skip_while(|line| *line != format!("  {symbol}"))
        .skip(1)
        .take_while(|line| line.starts_with("    "))
        .map(|line| &line[4..])
        .collect()
}

fn has_line(report: &str, wanted: &str) -> bool {
    report.lines().any(|line| line == wanted)
}

#[trace("FR-141-AC-18")]
#[test]
fn a_stated_supplier_and_one_licence_are_written_as_stated_for_each_licence_kind() {
    let work = tempfile::tempdir().unwrap();
    let cdx = write(
        work.path(),
        "bom.json",
        &bom(&[
            with(
                "pkg:npm/a@1",
                "a",
                &json!({"supplier": {"name": "Acme, Inc."}, "licenses": [{"license": {"id": "MIT"}}]}),
            ),
            with(
                "pkg:npm/b@1",
                "b",
                &json!({"supplier": {"name": "Beta"}, "licenses": [{"license": {"name": "Custom Terms 2"}}]}),
            ),
            with(
                "pkg:npm/c@1",
                "c",
                &json!({"supplier": {"name": "Gamma"}, "licenses": [{"expression": "MIT OR Apache-2.0"}]}),
            ),
        ]),
    );
    let spdx = write(
        work.path(),
        "spdx.json",
        &json!({"spdxVersion": "SPDX-2.3", "packages": [
            {"name": "a", "versionInfo": "1", "supplier": "Organization: Acme, Inc.", "licenseDeclared": "MIT",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:npm/a@1"}]},
            {"name": "c", "versionInfo": "1", "supplier": "Person: Gamma (gamma@example.com)", "licenseDeclared": "MIT OR Apache-2.0",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:npm/c@1"}]},
        ]}),
    );
    let out = work.path().join("cdx");
    assert!(with_module(&cdx, &out, &[]).status.success());
    let expected = [
        ("pkg:npm/a@1", "Acme, Inc.", "MIT"),
        ("pkg:npm/b@1", "Beta", "Custom Terms 2"),
        ("pkg:npm/c@1", "Gamma", "MIT OR Apache-2.0"),
    ];
    for (purl, supplier, license) in expected {
        let record = record_of(&out, purl);
        validates(&record);
        assert_eq!(field(&record, "supplier").as_deref(), Some(supplier));
        assert_eq!(field(&record, "license").as_deref(), Some(license));
    }
    let out = work.path().join("spdx");
    assert!(with_module(&spdx, &out, &[]).status.success());
    let record = record_of(&out, "pkg:npm/a@1");
    validates(&record);
    assert_eq!(field(&record, "supplier").as_deref(), Some("Acme, Inc."));
    assert_eq!(field(&record, "license").as_deref(), Some("MIT"));
    let record = record_of(&out, "pkg:npm/c@1");
    validates(&record);
    assert_eq!(field(&record, "supplier").as_deref(), Some("Gamma"));
    assert_eq!(
        field(&record, "license").as_deref(),
        Some("MIT OR Apache-2.0")
    );
}

#[trace("FR-141-AC-20")]
#[test]
fn a_declared_text_is_listed_as_written_on_its_own_line() {
    let odd = "Terms, \"v2\" \\ ISC";
    let (_work, _out, run) = promoted(&bom(&[with(
        "pkg:npm/odd@1",
        "odd",
        &json!({"licenses": [{"license": {"name": odd}}, {"license": {"id": "MIT"}}, {"license": {"name": "line\nbreak"}}]}),
    )]));
    let report = stdout(&run);
    assert_eq!(
        listed_texts(&report, "pkg:npm/odd@1"),
        [odd, "MIT", "line\\nbreak"]
    );
}

#[trace("FR-141-AC-21", "FR-141-AC-23")]
#[test]
fn a_supplier_with_a_control_character_is_omitted_but_still_compared() {
    let sbom = bom(&[with(
        "pkg:npm/ctrl@1",
        "ctrl",
        &json!({"supplier": {"name": "Acme\u{7}Corp"}}),
    )]);
    let (work, out, _) = promoted(&sbom);
    let record = record_of(&out, "pkg:npm/ctrl@1");
    assert_eq!(field(&record, "supplier"), None);
    let before = snapshot(&out);
    let again = with_module(&work.path().join("bom.json"), &out, &[]);
    assert_eq!(snapshot(&out), before);
    let report = stdout(&again);
    assert!(has_line(&report, "field differences: 1"), "{report}");
    assert!(
        difference_lines(&report)[0].ends_with("pkg:npm/ctrl@1 supplier"),
        "{report}"
    );
}

#[trace("FR-141-AC-22")]
#[test]
fn a_record_already_at_the_destination_is_compared_when_records_names_another_directory() {
    let sbom = bom(&[with(
        "pkg:npm/here@1",
        "here",
        &json!({"supplier": {"name": "Acme"}}),
    )]);
    let (work, out, _) = promoted(&sbom);
    set_field(
        &record_of(&out, "pkg:npm/here@1"),
        "supplier",
        Some("Person"),
    );
    let before = snapshot(&out);
    let elsewhere = work.path().join("elsewhere");
    let again = with_module(
        &work.path().join("bom.json"),
        &out,
        &["--records", elsewhere.to_str().unwrap()],
    );
    assert!(again.status.success());
    assert_eq!(snapshot(&out), before);
    let report = stdout(&again);
    assert!(has_line(&report, "records unchanged: 1"), "{report}");
    assert!(has_line(&report, "field differences: 1"), "{report}");
    assert!(
        difference_lines(&report)[0].ends_with("pkg:npm/here@1 supplier"),
        "{report}"
    );
}

#[trace("FR-141-AC-19")]
#[test]
fn an_unstated_supplier_or_licence_is_absent_and_never_the_word_unknown() {
    let (_work, out, _) = promoted(&bom(&[
        with("pkg:npm/none@1", "none", &json!({})),
        with(
            "pkg:npm/empty@1",
            "empty",
            &json!({"supplier": {"name": ""}}),
        ),
        with(
            "pkg:npm/stated@1",
            "stated",
            &json!({"supplier": {"name": "unknown"}}),
        ),
    ]));
    for purl in ["pkg:npm/none@1", "pkg:npm/empty@1"] {
        let text = std::fs::read_to_string(record_of(&out, purl)).unwrap();
        assert!(!text.contains("supplier:"), "{text}");
        assert!(!text.contains("license:"), "{text}");
        assert!(!text.contains("unknown"), "{text}");
    }
    assert_eq!(
        field(&record_of(&out, "pkg:npm/stated@1"), "supplier").as_deref(),
        Some("unknown")
    );

    let work = tempfile::tempdir().unwrap();
    let spdx = write(
        work.path(),
        "spdx.json",
        &json!({"spdxVersion": "SPDX-2.3", "packages": [
            {"name": "a", "versionInfo": "1", "supplier": "NOASSERTION", "licenseDeclared": "NOASSERTION",
             "externalRefs": [{"referenceType": "purl", "referenceLocator": "pkg:npm/a@1"}]},
        ]}),
    );
    let out = work.path().join("soup");
    assert!(with_module(&spdx, &out, &[]).status.success());
    let text = std::fs::read_to_string(record_of(&out, "pkg:npm/a@1")).unwrap();
    assert!(
        !text.contains("supplier:") && !text.contains("license:"),
        "{text}"
    );
    assert!(!text.contains("unknown"), "{text}");
}

/// `CycloneDX` `author`, `authors`, `publisher` and `manufacturer` name who made
/// or published a component, not who supplied it.
#[trace("FR-141-AC-27")]
#[test]
fn a_component_author_publisher_or_manufacturer_is_not_written_as_the_supplier() {
    let (_work, out, _) = promoted(&bom(&[with(
        "pkg:npm/authored@1",
        "authored",
        &json!({
            "author": "Ada Author",
            "authors": [{"name": "Ben Author"}],
            "publisher": "Pat Publisher",
            "manufacturer": {"name": "Maker Corp"}
        }),
    )]));
    let text = std::fs::read_to_string(record_of(&out, "pkg:npm/authored@1")).unwrap();
    assert!(!text.contains("supplier:"), "{text}");
}

#[trace("FR-141-AC-20")]
#[test]
fn several_licences_leave_the_licence_absent_and_are_listed_with_their_texts() {
    let (_work, out, run) = promoted(&bom(&[
        with(
            "pkg:npm/two@1",
            "two",
            &json!({"supplier": {"name": "Two Corp"}, "licenses": [{"license": {"id": "MIT"}}, {"license": {"id": "ISC"}}]}),
        ),
        with(
            "pkg:npm/mixed@1",
            "mixed",
            &json!({"supplier": {"name": "Mixed Corp"}, "licenses": [{"license": {"id": "MIT"}}, {"license": {"url": "https://x"}}]}),
        ),
    ]));
    for (purl, supplier) in [
        ("pkg:npm/two@1", "Two Corp"),
        ("pkg:npm/mixed@1", "Mixed Corp"),
    ] {
        let record = record_of(&out, purl);
        assert_eq!(field(&record, "license"), None);
        assert_eq!(field(&record, "supplier").as_deref(), Some(supplier));
    }
    let report = stdout(&run);
    assert!(
        has_line(&report, "multiple or unreadable licences: 2"),
        "{report}"
    );
    assert_eq!(
        listed_texts(&report, "pkg:npm/mixed@1"),
        ["MIT", "unreadable"]
    );
    assert_eq!(listed_texts(&report, "pkg:npm/two@1"), ["MIT", "ISC"]);
}

#[trace("FR-141-AC-21", "FR-141-AC-24")]
#[test]
fn control_characters_and_unreadable_licences_omit_the_field_and_are_listed() {
    let (_work, out, run) = promoted(&bom(&[
        with(
            "pkg:npm/sup@1",
            "sup",
            &json!({"supplier": {"name": "Acme\u{7}Corp"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
        with(
            "pkg:npm/both@1",
            "both",
            &json!({"supplier": {"name": "Acme\nCorp"}, "licenses": [{"license": {"name": "Own\u{1b}Terms"}}]}),
        ),
        with(
            "pkg:npm/unreadable@1",
            "unreadable",
            &json!({"licenses": [{"license": {"url": "https://example.org/l"}}]}),
        ),
    ]));
    let sup = std::fs::read_to_string(record_of(&out, "pkg:npm/sup@1")).unwrap();
    assert!(!sup.contains("supplier:"), "{sup}");
    assert_eq!(
        field(&record_of(&out, "pkg:npm/sup@1"), "license").as_deref(),
        Some("MIT")
    );
    let both = std::fs::read_to_string(record_of(&out, "pkg:npm/both@1")).unwrap();
    assert!(
        !both.contains("supplier:") && !both.contains("license:"),
        "{both}"
    );
    let unreadable = std::fs::read_to_string(record_of(&out, "pkg:npm/unreadable@1")).unwrap();
    assert!(!unreadable.contains("license:"), "{unreadable}");
    assert!(!unreadable.contains("example.org"), "{unreadable}");
    let report = stdout(&run);
    assert!(has_line(&report, "omitted fields: 3"), "{report}");
    for line in [
        "  pkg:npm/sup@1 supplier",
        "  pkg:npm/both@1 license",
        "  pkg:npm/both@1 supplier",
    ] {
        assert!(has_line(&report, line), "{line}\n{report}");
    }
    assert!(
        has_line(&report, "multiple or unreadable licences: 1"),
        "{report}"
    );
    assert_eq!(
        listed_texts(&report, "pkg:npm/unreadable@1"),
        ["unreadable"]
    );
}

/// Replace `key` in the frontmatter of `record` with `value`, or drop it.
fn set_field(record: &Path, key: &str, value: Option<&str>) {
    let text = std::fs::read_to_string(record).unwrap();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| !line.starts_with(&format!("{key}: ")))
        .map(str::to_owned)
        .collect();
    if let Some(value) = value {
        let at = lines.iter().position(|l| l.starts_with("purl: ")).unwrap() + 1;
        lines.insert(at, format!("{key}: {}", json!(value)));
    }
    std::fs::write(record, lines.join("\n") + "\n").unwrap();
}

fn difference_lines(report: &str) -> Vec<&str> {
    report
        .lines()
        .skip_while(|line| !line.starts_with("field differences:"))
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .collect()
}

#[trace("FR-141-AC-22", "FR-141-CON-4")]
#[test]
fn an_existing_record_is_never_rewritten_and_its_differing_fields_are_reported() {
    let sbom = bom(&[
        with(
            "pkg:npm/edited@1",
            "edited",
            &json!({"supplier": {"name": "Acme"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
        with(
            "pkg:npm/equal@1",
            "equal",
            &json!({"supplier": {"name": "Acme"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
        with(
            "pkg:npm/ref@1",
            "ref",
            &json!({"supplier": {"name": "Acme"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
    ]);
    let (work, out, _) = promoted(&sbom);
    set_field(
        &record_of(&out, "pkg:npm/edited@1"),
        "supplier",
        Some("Person Edited"),
    );
    set_field(
        &record_of(&out, "pkg:npm/edited@1"),
        "license",
        Some("Apache-2.0"),
    );
    set_field(&record_of(&out, "pkg:npm/ref@1"), "license", None);
    set_field(
        &record_of(&out, "pkg:npm/ref@1"),
        "license_fact_ref",
        Some("LF-1"),
    );
    let before = snapshot(&out);
    let again = with_module(&work.path().join("bom.json"), &out, &[]);
    assert!(again.status.success());
    assert_eq!(snapshot(&out), before);
    let report = stdout(&again);
    let lines = difference_lines(&report);
    assert!(has_line(&report, "field differences: 2"), "{report}");
    assert_eq!(lines.len(), 2, "{report}");
    assert!(
        lines.iter().all(|l| l.contains("pkg:npm/edited@1")),
        "{report}"
    );
    assert!(lines.iter().any(|l| l.ends_with(" supplier")), "{report}");
    assert!(lines.iter().any(|l| l.ends_with(" license")), "{report}");
}

#[trace("FR-141-AC-23")]
#[test]
fn a_field_set_where_the_sbom_states_none_and_the_reverse_are_differences() {
    let sbom = bom(&[
        with("pkg:npm/bare@1", "bare", &json!({})),
        with(
            "pkg:npm/two@1",
            "two",
            &json!({"licenses": [{"license": {"id": "MIT"}}, {"license": {"id": "ISC"}}]}),
        ),
        with(
            "pkg:npm/unreadable@1",
            "unreadable",
            &json!({"licenses": [{"license": {"url": "https://x"}}]}),
        ),
        with(
            "pkg:npm/ctrl@1",
            "ctrl",
            &json!({"licenses": [{"license": {"name": "A\u{7}B"}}]}),
        ),
        with(
            "pkg:npm/stated@1",
            "stated",
            &json!({"supplier": {"name": "Acme"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
    ]);
    let (work, out, _) = promoted(&sbom);
    set_field(
        &record_of(&out, "pkg:npm/bare@1"),
        "supplier",
        Some("Set By Person"),
    );
    for purl in [
        "pkg:npm/bare@1",
        "pkg:npm/two@1",
        "pkg:npm/unreadable@1",
        "pkg:npm/ctrl@1",
    ] {
        set_field(&record_of(&out, purl), "license", Some("MIT"));
    }
    set_field(&record_of(&out, "pkg:npm/stated@1"), "supplier", None);
    set_field(&record_of(&out, "pkg:npm/stated@1"), "license", None);
    let before = snapshot(&out);
    let again = with_module(&work.path().join("bom.json"), &out, &[]);
    assert!(again.status.success());
    assert_eq!(snapshot(&out), before);
    let report = stdout(&again);
    assert!(has_line(&report, "field differences: 7"), "{report}");
    let lines = difference_lines(&report);
    let named =
        |purl: &str, field: &str| lines.iter().any(|l| l.contains(&format!("{purl} {field}")));
    assert!(named("pkg:npm/bare@1", "supplier"), "{report}");
    assert!(named("pkg:npm/bare@1", "license"), "{report}");
    assert!(named("pkg:npm/two@1", "license"), "{report}");
    assert!(named("pkg:npm/unreadable@1", "license"), "{report}");
    assert!(named("pkg:npm/ctrl@1", "license"), "{report}");
    assert!(named("pkg:npm/stated@1", "supplier"), "{report}");
    assert!(named("pkg:npm/stated@1", "license"), "{report}");
}

#[trace("FR-141-AC-25")]
#[test]
fn a_repeated_purl_carries_the_first_occurrences_values_and_lists_the_conflict() {
    let (_work, out, run) = promoted(&bom(&[
        with(
            "pkg:npm/dup@1",
            "dup",
            &json!({"supplier": {"name": "First"}, "licenses": [{"license": {"id": "MIT"}}]}),
        ),
        with(
            "pkg:npm/dup@1",
            "dup",
            &json!({"supplier": {"name": "Second"}, "licenses": [{"license": {"id": "ISC"}}]}),
        ),
    ]));
    assert_eq!(files(&out).len(), 1);
    let record = record_of(&out, "pkg:npm/dup@1");
    assert_eq!(field(&record, "supplier").as_deref(), Some("First"));
    assert_eq!(field(&record, "license").as_deref(), Some("MIT"));
    let report = stdout(&run);
    assert!(has_line(&report, "duplicate conflicts: 2"), "{report}");
    assert!(has_line(&report, "  pkg:npm/dup@1 license"), "{report}");
    assert!(has_line(&report, "  pkg:npm/dup@1 supplier"), "{report}");
}

/// A module the test writes that declares the `soup_record` type and its
/// skeleton, which is all promotion reads. It needs no module checkout and no
/// `quire`, so the self-test runner can create it (FR-235).
fn written_module(dir: &Path) -> PathBuf {
    let module = dir.join("module");
    std::fs::create_dir_all(module.join("skeletons")).unwrap();
    std::fs::write(
        module.join("manifest.yaml"),
        "name: spec-objects-security\nversion: 0.0.0\nobject_types:\n  - name: soup_record\n    data_schema: {type: object}\n",
    )
    .unwrap();
    std::fs::write(
        module.join("skeletons/soup_record.md"),
        "---\nid: SOUP-000\n---\n# [SOUP-000] Component\n\n## Known Anomalies\n",
    )
    .unwrap();
    module
}

#[trace("FR-141-AC-2", "FR-141-AC-3")]
#[test]
fn promote_writes_one_record_per_component_from_a_test_written_module() {
    let work = tempfile::tempdir().unwrap();
    let sbom = write(
        work.path(),
        "bom.json",
        &json!({"bomFormat": "CycloneDX", "specVersion": "1.5", "components": [
            component("serde", "1.0.228", Some(PURL_B)),
            component("left-pad", "1.3.0", Some(PURL_C)),
            component("vendored-blob", "2.0", None),
        ]}),
    );
    let module = written_module(work.path());
    let out = work.path().join("soup");
    let run = promote(
        &sbom,
        &[
            "--out",
            out.to_str().unwrap(),
            "--module",
            module.to_str().unwrap(),
        ],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report = stdout(&run);
    for line in [
        "components read: 3",
        "records created: 2",
        "components skipped: 1",
    ] {
        assert!(report.lines().any(|l| l == line), "{line}\n{report}");
    }
    let written = files(&out);
    let stated: Vec<_> = written
        .iter()
        .map(|record| {
            (
                field(record, "name").unwrap(),
                field(record, "version").unwrap(),
                field(record, "purl").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        stated,
        [
            ("serde".into(), "1.0.228".into(), PURL_B.into()),
            ("left-pad".into(), "1.3.0".into(), PURL_C.into()),
        ]
    );
}
