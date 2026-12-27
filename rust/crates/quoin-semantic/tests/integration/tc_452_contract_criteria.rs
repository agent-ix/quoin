// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The compiled semantic contract (FR-070, FR-073, FR-075).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use crate::common;

use std::collections::BTreeMap;
use std::fs;

use agent_ix_semantic_schema::{
    COMMON, MODULE_MANIFEST, PACKAGE_MANIFEST, SEMANTIC_CORE_SCHEMAS, SEMANTIC_CORE_SCHEMAS_0_4_1,
    SEMANTIC_CORE_SCHEMAS_0_4_4, SEMANTIC_CORE_SCHEMAS_0_4_5, SEMANTIC_CORE_SCHEMAS_0_4_6,
};
use ix_trace_rs::trace;

use common::semantic_root;
use quoin_semantic::contract::{common_schema_path, module_manifest_schema_path};
use quoin_semantic::schema::{SchemaValidator, SchemaValidatorExt};
use quoin_semantic::{SEMANTIC_CONTRACT, materialize_embedded_contract};
use serde_json::{Value, json};

#[trace("FR-073-AC-6")]
#[test]
fn tc_2492_materializes_exact_contract_at_runtime_paths() {
    let directory = tempfile::tempdir().expect("create empty contract root");
    let root = directory.path();
    materialize_embedded_contract(root).expect("materialize embedded contract");

    for (path, expected) in [
        (
            "schemas/filament-core-data/common.schema.json",
            COMMON.as_bytes(),
        ),
        (
            "schemas/filament-core-data/package-manifest.schema.json",
            PACKAGE_MANIFEST.as_bytes(),
        ),
        (
            "schemas/module-manifest.schema.json",
            MODULE_MANIFEST.as_bytes(),
        ),
        (
            "sweep-report.schema.json",
            include_bytes!("../../../../../src/semantic/sweep-report.schema.json").as_slice(),
        ),
    ] {
        assert_eq!(fs::read(root.join(path)).expect(path), expected, "{path}");
    }

    let core = root.join("schemas/semantic-core");
    assert_eq!(
        fs::read_dir(&core)
            .expect("semantic-core bundle")
            .map(|entry| entry.expect("semantic-core entry"))
            .filter(|entry| entry
                .file_type()
                .expect("semantic-core entry type")
                .is_file())
            .count(),
        SEMANTIC_CORE_SCHEMAS.len()
    );
    for (name, expected) in SEMANTIC_CORE_SCHEMAS {
        assert_eq!(
            fs::read(core.join(name)).expect(name),
            expected.as_bytes(),
            "{name}"
        );
    }
    let language = core.join("ClauseLanguage.json");
    let schema = read_json(&language);
    assert_eq!(
        schema["$id"],
        "https://schemas.agent-ix.org/semantic-core/0.4.5/ClauseLanguage.json"
    );

    for (version, schemas) in [
        ("0.4.1", SEMANTIC_CORE_SCHEMAS_0_4_1),
        ("0.4.4", SEMANTIC_CORE_SCHEMAS_0_4_4),
        ("0.4.5", SEMANTIC_CORE_SCHEMAS_0_4_5),
        ("0.4.6", SEMANTIC_CORE_SCHEMAS_0_4_6),
    ] {
        let version_dir = core.join(version);
        for (name, expected) in schemas {
            let path = version_dir.join(name);
            assert_eq!(
                fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
                expected.as_bytes(),
                "{version}/{name}"
            );
            let document = read_json(&path);
            assert_eq!(
                document["$id"],
                format!("https://schemas.agent-ix.org/semantic-core/{version}/{name}")
            );
        }
    }
    let validator =
        SchemaValidator::compile(&language, &schema, &[]).expect("compile ClauseLanguage");
    assert_ne!(validator.errors(&json!("quire")), []);
    assert_eq!(validator.errors(&json!("filament")), []);
}

/// Parse one JSON file.
fn read_json(path: &std::path::Path) -> Value {
    let display = path.display();
    serde_json::from_str(&fs::read_to_string(path).unwrap_or_else(|e| panic!("{display}: {e}")))
        .unwrap_or_else(|e| panic!("{display}: {e}"))
}

/// Every `required: [..]` array in a schema document, by JSON-pointer-ish
/// path — the same walk the deleted TypeScript performed, so the two answers
/// are comparable if this ever has to be re-derived.
fn required_arrays(node: &Value, path: &str, found: &mut BTreeMap<String, Vec<String>>) {
    match node {
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                required_arrays(child, &format!("{path}/{index}"), found);
            }
        }
        Value::Object(map) => {
            if let Some(Value::Array(required)) = map.get("required")
                && required.iter().all(Value::is_string)
            {
                found.insert(
                    path.to_owned(),
                    required
                        .iter()
                        .map(|v| v.as_str().unwrap().to_owned())
                        .collect(),
                );
            }
            for (key, child) in map {
                required_arrays(child, &format!("{path}/{key}"), found);
            }
        }
        _ => {}
    }
}

/// `$defs` entries added after CR-003, each the value type of an optional
/// top-level manifest property (`plain_language_profiles`, `lint_rules`,
/// `lexicon`, `ambiguity_terms`, `property_idioms`, `verification_catalog`,
/// `traceability` and its column, obligation and relation helpers). The
/// top-level `required` stays the original three keys, so a manifest that never
/// sets such a property never evaluates the entry's `required` array.
///
/// `LintRuleEntry` is accepted upstream evolution of semantic-schema 0.4.2: its
/// root `required` is `[type, id, section]` with conditional `column`/`allowed`
/// and `pattern` fields, replacing the pre-CR-003 object-form `pattern`. A new
/// `required` array under `ObjectTypeEntry`, `ArchetypeEntry` or
/// `ArtifactTypeEntry` is not on this list and still fails.
const NEW_OPTIONAL_DEFS: &[&str] = &[
    // An optional semantic-IR construct declaration
    // attached through the optional `ObjectTypeEntry.properties.construct`.
    "ConstructDeclaration",
    "PlainLanguageProfile",
    "LintRuleEntry",
    "VocabularyTerm",
    "AmbiguityTermEntry",
    "PropertyIdiomEntry",
    "VerificationMethodEntry",
    "TraceTarget",
    "DocumentReference",
    "StatusVocabulary",
    "TraceTagGrammar",
    "TraceMarkerForm",
    "ColumnVocabularies",
    "CombinatorialColumns",
    "ObligationSource",
    "RequiredRelation",
    "VocabularyCoverage",
    "TraceImplementsForm",
    // The evidence kinds: the optional root key `evidence_kinds` and the
    // optional `provides` of a type entry (quire-rs FR-106).
    "EvidenceKindEntry",
    "FactField",
    "FactLink",
    // Attached through optional keys of `TraceabilityModel`, `TraceTarget`,
    // `TraceTagGrammar`, `RequiredRelation` and `LocatorAssert`.
    "CarriedField",
    "ChildValueWarning",
    "ColumnSource",
    "EdgeCondition",
    "EndpointTest",
    "FieldConsistency",
    "FlowAddRemediation",
    "FlowCondition",
    "FlowRemediation",
    "FlowRemoveRemediation",
    "FlowRule",
    "FlowSetRemediation",
    "FlowStep",
    "KeyProduct",
    "OrderFrom",
    "PathFamily",
    "PathPolicy",
    "PolicyDisposition",
    "RequiredField",
    "TableAssertion",
    "TraceFormalizesForm",
    "TraceIdQualifier",
    "ViaHop",
    "VocabularyRule",
    "WhereSelector",
];

/// The module-manifest schema admits exactly the contract's keys.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-070-AC-3")]
#[test]
fn tc_452_640_the_module_manifest_schema_admits_the_contract_keys() {
    let path = module_manifest_schema_path(&semantic_root());
    let schema = read_json(&path);
    assert_eq!(schema["additionalProperties"], Value::Bool(false));
    assert!(
        schema["properties"].get("core_record").is_some(),
        "the engine-pinned module contract admits core_record"
    );
    let semantic = &schema["properties"]["semantic"];
    assert_eq!(semantic["additionalProperties"], Value::Bool(false));
    let mut declared: Vec<&str> = semantic["properties"]
        .as_object()
        .expect("the semantic block declares properties")
        .keys()
        .map(String::as_str)
        .collect();
    declared.sort_unstable();
    let mut admitted: Vec<&str> = SEMANTIC_CONTRACT.semantic_keys.to_vec();
    admitted.sort_unstable();
    assert_eq!(declared, admitted);
}

/// The pinned module-manifest schema adds no required key anywhere against
/// the pre-CR-003 schema, so a manifest that validated before still validates.
///
/// The census has a floor: the pre-CR-003 baseline must itself carry required
/// arrays, or "every one of them is unchanged" is a statement about none of
/// them.
///
/// The baseline is the 13 `(path, required)` pairs `required_arrays` produced
/// over `module-manifest.schema.json` at the commit
/// before CR-003 added the `semantic`
/// block — recorded here as data rather than as a second copy of the whole
/// schema document beside the current one. The commit CR-003 landed against
/// is quoin's own git history, not this working tree; the point of this
/// constant is that nothing here needs to re-read it to keep asserting the
/// constraint.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-070-CON-1", "NFR-017-AC-4", "NFR-017-M-4")]
#[test]
fn tc_452_641_the_pinned_schema_adds_no_required_key_versus_pre_cr003() {
    const RECORD_VALIDATION_REF: &str = "#/$defs/RecordValidation";
    const PRE_CR003_REQUIRED_ARRAYS: &[(&str, &[&str])] = &[
        ("", &["manifest_version", "name", "version"]),
        ("/$defs/ArchetypeEntry", &["kind"]),
        (
            "/$defs/ArtifactTypeEntry",
            &["name", "grammar_ref", "frontmatter_schema_ref"],
        ),
        ("/$defs/BodyExtraction", &["yield_pattern"]),
        (
            "/$defs/BodyExtraction/properties/emit_edges/items",
            &["type", "target"],
        ),
        (
            "/$defs/BodyExtraction/properties/yield_pattern/properties/iterate_over",
            &["section_path", "kind"],
        ),
        ("/$defs/EdgeTypeEntry", &["description", "category"]),
        ("/$defs/GrammarEntry", &["name"]),
        ("/$defs/LocatorPrimitive", &["from"]),
        ("/$defs/ObjectTypeEntry", &["name"]),
        ("/$defs/RoleEntry", &["description"]),
        ("/properties/depends_on/items", &["name", "version_range"]),
        ("/properties/nav/properties/category", &["slug", "label"]),
    ];

    let before: BTreeMap<String, Vec<String>> = PRE_CR003_REQUIRED_ARRAYS
        .iter()
        .map(|(path, required)| {
            (
                (*path).to_owned(),
                required.iter().map(|s| (*s).to_owned()).collect(),
            )
        })
        .collect();
    let schema = read_json(&module_manifest_schema_path(&semantic_root()));
    let mut after = BTreeMap::new();
    required_arrays(&schema, "", &mut after);

    for (path, required) in &before {
        assert_eq!(after.get(path), Some(required), "{path}");
    }
    for path in after.keys().filter(|path| !before.contains_key(*path)) {
        assert!(
            path.contains("/properties/semantic")
                || path.contains("/data_schema/")
                || matches!(
                    path.as_str(),
                    "/properties/core_record"
                        | "/properties/core_record/properties/profile"
                        | "/$defs/RecordValidation"
                )
                || NEW_OPTIONAL_DEFS.iter().any(|name| {
                    *path == format!("/$defs/{name}")
                        || path.starts_with(&format!("/$defs/{name}/"))
                }),
            "new required array outside the optional nodes: {path}"
        );
    }
    // The root and these three entry types have the same required lists as the
    // baseline. Show that the new RecordValidation constraints are reachable
    // only through the optional record_validation property on those entries.
    assert_eq!(
        schema["$defs"]["RecordValidation"]["required"],
        json!(["schema", "locate_absence_at"])
    );
    let owners = ["ArchetypeEntry", "ArtifactTypeEntry", "ObjectTypeEntry"];
    for owner in owners {
        assert_eq!(
            schema["$defs"][owner]["properties"]["record_validation"]["$ref"],
            RECORD_VALIDATION_REF,
            "{owner}"
        );
    }
    assert_eq!(
        schema.to_string().matches(RECORD_VALIDATION_REF).count(),
        owners.len(),
        "every RecordValidation reference must use an optional entry property"
    );
    assert_eq!(
        schema["properties"]["core_record"]["required"],
        json!(["version", "profile"])
    );
    assert_eq!(
        schema["properties"]["core_record"]["properties"]["profile"]["required"],
        json!(["owner", "id", "version"])
    );
    // The pre-CR-003 object-form `pattern` baseline is now a plain string.
    assert_eq!(
        schema["$defs"]["LintRuleEntry"]["properties"]["pattern"]["type"],
        "string"
    );
    assert_eq!(
        after.get(""),
        Some(&vec![
            "manifest_version".to_owned(),
            "name".to_owned(),
            "version".to_owned()
        ])
    );
}

/// The common schema includes the current compiler's registered targets.
///
/// Provenance: agent-ix/quoin#452
#[trace("FR-075-AC-1")]
#[test]
fn tc_452_643_the_common_schema_declares_the_published_targets() {
    let common_path = common_schema_path(&semantic_root());
    let common = read_json(&common_path);
    assert_eq!(
        common["$defs"]["target"]["enum"],
        json!([
            "json-schema",
            "rust",
            "typescript",
            "python-pydantic-v2",
            "python-dataclass",
            "sysml-v2-textual",
            "java",
            "csharp",
            "c99"
        ])
    );
}

/// A manifest carrying all nine registry keys validates against the pinned
/// module-manifest schema, and an unknown root key is still refused, so the
/// pass is the schema admitting the keys rather than admitting everything.
#[trace("FR-070-AC-14")]
#[test]
fn tc_452_644_a_manifest_with_all_nine_registry_keys_validates() {
    let path = module_manifest_schema_path(&semantic_root());
    let validator = SchemaValidator::compile(&path, &read_json(&path), &[])
        .expect("the pinned module-manifest schema compiles");

    let term = json!({ "definition": "a documented term" });
    let manifest = json!({
        "manifest_version": "1.0.0",
        "name": "registry-keys",
        "version": "0.1.0",
        "lexicon": { "latency": term },
        "observable_verbs": { "emit": term },
        "ambiguity_terms": { "fast": term },
        "vacuous_predicates": { "works": term },
        "grammar_severity": { "ears:vague-response": "warning" },
        "property_idioms": {
            "round trip": { "definition": "decode inverts encode", "shape": "round-trip" }
        },
        "traceability": {
            "trace_targets": [
                { "name": "fr", "archetype": "FR", "section": "Requirements", "id_column": "ID" }
            ]
        },
        "verification_catalog": {
            "unit": { "name": "Unit test", "class": "test", "definition": "an executable test" }
        },
        "evidence_kinds": {
            "completed-training": {
                "description": "a finished training",
                "facts": { "person": "who was trained", "date": "when they finished" }
            }
        },
    });
    assert_eq!(
        validator.errors(&manifest),
        Vec::new(),
        "a manifest with the nine registry keys validates"
    );

    let mut unknown = manifest;
    unknown["not_a_registry"] = json!({});
    assert!(
        !validator.is_valid(&unknown),
        "an unknown root key is refused"
    );
}
