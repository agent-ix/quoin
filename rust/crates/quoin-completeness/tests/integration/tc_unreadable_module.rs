// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! A module whose declarations cannot be read is named, and the bundle does not
//! read as complete (FR-037-AC-14).
//!
//! Provenance: PLAT-2808

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report"
)]

use ix_trace_rs::trace;
use quoin_completeness::{
    AssessInput, AssessOptions, BundleAssessment, DocumentSource, ModuleSource, SchemaSource,
    UnreadableModule, Verdict, assess_bundle, assess_sources,
};

const MANIFEST: &str = "name: iso\n\
    artifact_types:\n\
    \x20 - name: NFR\n\
    \x20   frontmatter_schema_ref: nfr.json\n\
    traceability:\n\
    \x20 vocabulary_coverage:\n\
    \x20   - name: quality\n\
    \x20     from: NFR\n\
    \x20     field: quality_attribute\n";
const SCHEMA: &str = r#"{"properties":{"quality_attribute":{"enum":["security"]}}}"#;

fn module(label: &str, manifest: &str) -> ModuleSource {
    ModuleSource {
        label: label.to_owned(),
        manifest: manifest.to_owned(),
        schemas: [("nfr.json".to_owned(), SchemaSource::Text(SCHEMA.to_owned()))].into(),
    }
}

/// The good module and `others`, over one document that owns `claim`.
fn input(claim: &str, strict: bool, others: Vec<ModuleSource>) -> AssessInput {
    let mut modules = vec![module("good", MANIFEST)];
    modules.extend(others);
    AssessInput {
        bundle_root: "spec".to_owned(),
        strict,
        documents: vec![DocumentSource {
            path: "a.md".to_owned(),
            raw: format!("---\ntype: NFR\nquality_attribute: {claim}\n---\nbody\n"),
        }],
        unreadable: Vec::new(),
        modules,
        unreadable_modules: Vec::new(),
    }
}

fn assess(claim: &str, strict: bool, others: Vec<ModuleSource>) -> BundleAssessment {
    assess_sources(&input(claim, strict, others))
}

#[trace("FR-037-AC-14")]
#[test]
fn a_manifest_that_cannot_be_read_is_named_and_the_bundle_does_not_pass() {
    for (manifest, reason) in [
        ("name: [\n", "does not parse"),
        ("", "not a mapping"),
        ("- a\n", "not a mapping"),
        ("traceability: []\n", "`traceability`"),
        ("traceability:\n  vocabulary_coverage: all\n", "not a list"),
    ] {
        let assessment = assess("security", false, vec![module("other", manifest)]);
        assert_eq!(assessment.verdict, Verdict::Unchecked, "{manifest:?}");
        assert_eq!(assessment.vocabularies.len(), 1, "{manifest:?}");
        assert_eq!(assessment.unreadable_modules.len(), 1, "{manifest:?}");
        let named = &assessment.unreadable_modules[0];
        assert_eq!(named.module, "other");
        assert!(named.reason.contains(reason), "{manifest:?}: {named:?}");
    }
}

#[trace("FR-037-AC-14")]
#[test]
fn a_module_without_a_declaration_is_read_and_the_bundle_passes() {
    for manifest in [
        "name: other\n",
        "traceability:\n",
        "traceability:\n  vocabulary_coverage:\n",
    ] {
        let assessment = assess("security", true, vec![module("other", manifest)]);
        assert_eq!(assessment.verdict, Verdict::Pass, "{manifest:?}");
        assert_eq!(assessment.unreadable_modules.len(), 0, "{manifest:?}");
    }
}

/// Nobody knows how many values such a vocabulary has, or whether a document
/// claims them.
///
/// Provenance: PLAT-2576
#[trace("FR-037-AC-15")]
#[test]
fn a_vocabulary_without_known_values_is_not_a_pass_unless_its_schema_leaves_it_open() {
    let verdict = |schema: Option<&str>, strict: bool| {
        let mut other = module("other", MANIFEST);
        other.schemas = schema
            .map(|text| ("nfr.json".to_owned(), SchemaSource::Text(text.to_owned())))
            .into_iter()
            .collect();
        let assessment = assess("security", strict, vec![other]);
        assert_eq!(assessment.unresolved.len(), 1, "{schema:?}");
        (assessment.verdict, assessment.unresolved[0].open)
    };
    let field = |members: &str| format!(r#"{{"properties":{{"quality_attribute":{members}}}}}"#);
    for schema in [
        None,
        Some("not JSON".to_owned()),
        Some(r#"{"properties":{"another":{}}}"#.to_owned()),
        Some(field(r#"{"enum":"security"}"#)),
        Some(field(r##"{"$ref":"#/$defs/attribute"}"##)),
        Some(field(r#"{"const":"security"}"#)),
        Some(field(r#"{"type":"array","items":{"enum":["security"]}}"#)),
        Some(field(
            r#"{"allOf":[{"type":"string"},{"enum":["security"]}]}"#,
        )),
        Some(field(r##"{"anyOf":[{"type":"null"},{"$ref":"#/x"}]}"##)),
        Some(field(
            r#"{"oneOf":[{"const":"security"},{"const":"safety"}]}"#,
        )),
    ] {
        for strict in [false, true] {
            assert_eq!(
                verdict(schema.as_deref(), strict),
                (Verdict::Unchecked, false),
                "{schema:?}"
            );
        }
    }
    for open in [
        r#"{"type":"string"}"#,
        r#"{"type":"array","items":{"type":"string"}}"#,
        r#"{"anyOf":[{"type":"string"},{"type":"null"}]}"#,
    ] {
        assert_eq!(
            verdict(Some(&field(open)), true),
            (Verdict::Pass, true),
            "{open}"
        );
    }
}

#[trace("FR-037-AC-14")]
#[test]
fn a_gap_keeps_its_verdict_beside_an_unreadable_module() {
    let broken = || vec![module("other", "name: [\n")];
    let advisory = assess("elsewhere", false, broken());
    assert_eq!(advisory.verdict, Verdict::Conditional);
    assert_eq!(advisory.unreadable_modules.len(), 1);
    assert_eq!(assess("elsewhere", true, broken()).verdict, Verdict::Fail);
}

#[trace("FR-037-AC-14")]
#[test]
fn a_module_that_the_caller_could_not_open_is_kept_before_the_others() {
    let mut given = input("security", false, vec![module("other", "name: [\n")]);
    given.unreadable_modules = vec![UnreadableModule {
        module: "locked".to_owned(),
        reason: "EACCES".to_owned(),
    }];
    let assessment = assess_sources(&given);
    assert_eq!(assessment.verdict, Verdict::Unchecked);
    let named: Vec<&str> = assessment
        .unreadable_modules
        .iter()
        .map(|entry| entry.module.as_str())
        .collect();
    assert_eq!(named, ["locked", "other"]);
}

#[trace("FR-037-AC-14")]
#[test]
fn the_disk_reader_names_a_further_module_in_the_same_folder() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["first", "second"] {
        std::fs::create_dir(temp.path().join(name)).unwrap();
        std::fs::write(temp.path().join(name).join("manifest.yaml"), "name: m\n").unwrap();
    }
    let assessment = assess_bundle(&AssessOptions {
        bundle_root: temp.path().join("spec"),
        strict: false,
        module_roots: vec![temp.path().to_path_buf()],
    });
    let [named] = assessment.unreadable_modules.as_slice() else {
        unreachable!("one module is named: {assessment:?}");
    };
    assert!(named.module.ends_with("second"), "{named:?}");
    assert!(named.reason.contains("more than one module"), "{named:?}");
}

#[trace("FR-037-AC-14")]
#[test]
fn the_disk_reader_names_a_module_it_cannot_find_open_or_parse() {
    let temp = tempfile::tempdir().unwrap();
    let manifests: [(&str, &[u8]); 2] = [("binary", &[0xff, 0xfe]), ("broken", b"name: [\n")];
    for (name, manifest) in manifests {
        std::fs::create_dir(temp.path().join(name)).unwrap();
        std::fs::write(temp.path().join(name).join("manifest.yaml"), manifest).unwrap();
    }
    let assessment = assess_bundle(&AssessOptions {
        bundle_root: temp.path().join("spec"),
        strict: false,
        module_roots: ["broken", "absent", "binary"]
            .map(|name| temp.path().join(name))
            .to_vec(),
    });
    let named: Vec<(bool, &str)> = assessment
        .unreadable_modules
        .iter()
        .map(|entry| {
            (
                entry.module.starts_with(&*temp.path().to_string_lossy()),
                entry.reason.as_str(),
            )
        })
        .collect();
    assert_eq!(named.len(), 3);
    assert!(named.iter().all(|(in_place, _)| *in_place), "{named:?}");
    assert!(named[0].1.contains("no manifest.yaml"), "{named:?}");
    assert!(named[1].1.contains("cannot be read"), "{named:?}");
    assert!(named[2].1.contains("does not parse"), "{named:?}");
}
