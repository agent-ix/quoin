// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! The one YAML reader on the quoin boundary.
//!
//! Every YAML document quoin reads — a module `manifest.yaml`, a bundle
//! document's frontmatter — is read through [`from_str`], which resolves
//! scalars under the **YAML 1.2 core schema** and yields a
//! [`serde_json::Value`].
//!
//! # Why this crate exists
//!
//! The TypeScript side reads YAML with the `yaml` npm package, which
//! implements the YAML 1.2 core schema. Every libyaml binding available to
//! Rust (`serde_yaml`, `serde_norway`, `serde_yml`) implements YAML 1.1
//! implicit typing instead. The two schemas resolve a plain scalar
//! differently, and the difference reaches the verdict:
//!
//! | scalar  | YAML 1.2 core (here, and the oracle) | YAML 1.1 (libyaml) |
//! |---------|--------------------------------------|--------------------|
//! | `017`   | integer `17`                         | integer `15` (octal) |
//! | `010`   | integer `10`                         | integer `8` (octal) |
//! | `0b101` | string `"0b101"`                     | integer `5`        |
//!
//! Frontmatter readers drop non-string members from a vocabulary field, so a
//! scalar that resolves to a number on one side and a string on the other is
//! kept as a claim on one side and dropped on the other. `quoin#378`
//! reproduced that as a `PASS`/`FAIL` split on the same bundle. Reading
//! through one YAML 1.2 reader is what closes it.
//!
//! Do not add a second YAML reader to this workspace. Depend on this crate.

mod keys;

use std::borrow::Cow;

use ix_trace_rs::implements;
use saphyr::{LoadableYamlNode, Scalar, Yaml};
use serde_json::{Map, Value};

pub use keys::repeated_keys;

/// A YAML document could not be read.
#[derive(Debug, thiserror::Error)]
pub enum YamlError {
    /// The input is not well-formed YAML.
    #[error("{0}")]
    Scan(#[from] saphyr::ScanError),
    /// The input holds more than one YAML document.
    ///
    /// Matches the oracle: the `yaml` package's `parse()` rejects a
    /// multi-document stream rather than silently taking the first document.
    #[error("expected a single YAML document, found {found}")]
    MultipleDocuments {
        /// How many documents the stream actually held.
        found: usize,
    },
    /// One mapping gives a key more than once.
    ///
    /// YAML 1.2 requires unique keys, and the oracle refuses the document too.
    #[error(
        "the key {key:?} is given twice in one mapping, on line {first} and again on line {again}"
    )]
    RepeatedKey {
        /// The key, as it would be in the result.
        key: String,
        /// The line that gives it first, from 1.
        first: usize,
        /// The line that gives it again.
        again: usize,
    },
    /// A YAML feature with no JSON counterpart appeared.
    #[error("{0}")]
    Unrepresentable(String),
}

/// Read a single YAML document as a [`serde_json::Value`].
///
/// An empty input yields [`Value::Null`], as an empty YAML stream has no
/// document.
///
/// # Errors
///
/// Returns [`YamlError::Scan`] when the input is not well-formed YAML,
/// [`YamlError::MultipleDocuments`] when it holds more than one document,
/// [`YamlError::RepeatedKey`] when a mapping gives a key twice, and
/// [`YamlError::Unrepresentable`] for a YAML construct JSON cannot hold (an
/// unresolved alias, or a sequence or mapping used as a mapping key).
#[implements(
    "FR-291-AC-1",
    "FR-291-AC-2",
    "FR-291-AC-3",
    "FR-291-AC-4",
    "FR-291-AC-6"
)]
pub fn from_str(yaml: &str) -> Result<Value, YamlError> {
    let mut documents = Yaml::load_from_str(yaml)?;
    if documents.len() > 1 {
        return Err(YamlError::MultipleDocuments {
            found: documents.len(),
        });
    }
    keys::refuse_repeated(yaml)?;
    match documents.pop() {
        None => Ok(Value::Null),
        Some(document) => convert(&document),
    }
}

/// As [`from_str`], for the text between the `---` lines at the head of a document.
///
/// An error then has the line of the document, where the opening `---` is line 1.
///
/// # Errors
///
/// As [`from_str`].
#[implements("FR-291-AC-7")]
pub fn from_frontmatter(block: &str) -> Result<Value, YamlError> {
    from_str(&format!("\n{block}"))
}

/// As [`from_str`], for a small file a repository or user controls.
///
/// Refuses a document that uses an alias. `saphyr` expands an alias by cloning
/// the anchored node while it loads, so a few hundred bytes of nested aliases
/// ("billion laughs") cost gigabytes before any caller can bound the result.
/// The events are scanned first and nothing is expanded.
///
/// # Errors
///
/// As [`from_str`], plus [`YamlError::Unrepresentable`] when an alias appears.
pub fn from_str_without_aliases(yaml: &str) -> Result<Value, YamlError> {
    from_str_bounded(yaml, usize::MAX)
}

/// Read a YAML document without aliases or nesting beyond `max_depth`.
///
/// # Errors
///
/// Returns a parse error or refuses an alias or a nesting depth greater
/// than the supplied limit before materializing any YAML nodes.
pub fn from_str_bounded(yaml: &str, max_depth: usize) -> Result<Value, YamlError> {
    let mut depth = 0usize;
    for event in saphyr_parser::Parser::new_from_str(yaml) {
        let (event, _) = event?;
        match event {
            saphyr_parser::Event::Alias(_) => {
                return Err(YamlError::Unrepresentable(
                    "YAML aliases are not accepted in this file".to_owned(),
                ));
            }
            saphyr_parser::Event::MappingStart(..) | saphyr_parser::Event::SequenceStart(..) => {
                depth += 1;
                if depth > max_depth {
                    return Err(YamlError::Unrepresentable(format!(
                        "YAML nesting exceeds {max_depth}"
                    )));
                }
            }
            saphyr_parser::Event::MappingEnd | saphyr_parser::Event::SequenceEnd => {
                depth = depth.saturating_sub(1);
            }
            _ => (),
        }
    }
    from_str(yaml)
}

fn convert(node: &Yaml<'_>) -> Result<Value, YamlError> {
    match node {
        Yaml::Value(scalar) => Ok(scalar_to_value(scalar)),
        Yaml::Representation(text, _, _) => Ok(scalar_to_value(&Scalar::String(text.clone()))),
        Yaml::Sequence(items) => items
            .iter()
            .map(convert)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Yaml::Mapping(entries) => {
            let mut map = Map::new();
            for (key, value) in entries {
                map.insert(mapping_key(key)?, convert(value)?);
            }
            Ok(Value::Object(map))
        }
        Yaml::Tagged(_, inner) => convert(inner),
        Yaml::Alias(_) => Err(YamlError::Unrepresentable(
            "unresolved YAML alias".to_owned(),
        )),
        Yaml::BadValue => Err(YamlError::Unrepresentable(
            "a scalar whose contents could not be resolved".to_owned(),
        )),
    }
}

/// A JSON object key from a YAML mapping key.
///
/// JSON keys are strings and so are JavaScript object keys, so a non-string
/// scalar key becomes its own source spelling on both sides. A composite key
/// has no JSON counterpart at all and is refused rather than flattened.
fn mapping_key(key: &Yaml<'_>) -> Result<String, YamlError> {
    match key {
        Yaml::Value(Scalar::String(text)) | Yaml::Representation(text, _, _) => {
            Ok(text.clone().into_owned())
        }
        Yaml::Value(Scalar::Null) => Ok("null".to_owned()),
        Yaml::Value(Scalar::Boolean(flag)) => Ok(flag.to_string()),
        Yaml::Value(Scalar::Integer(number)) => Ok(number.to_string()),
        Yaml::Value(Scalar::FloatingPoint(number)) => Ok(number.into_inner().to_string()),
        Yaml::Tagged(_, inner) => mapping_key(inner),
        Yaml::Sequence(_) | Yaml::Mapping(_) => Err(YamlError::Unrepresentable(
            "a sequence or mapping used as a mapping key".to_owned(),
        )),
        Yaml::Alias(_) => Err(YamlError::Unrepresentable(
            "unresolved YAML alias used as a mapping key".to_owned(),
        )),
        Yaml::BadValue => Err(YamlError::Unrepresentable(
            "an unresolvable scalar used as a mapping key".to_owned(),
        )),
    }
}

/// A resolved YAML scalar as JSON.
///
/// `.inf` and `.nan` have no JSON form. They become `null`, which is what the
/// oracle's own `JSON.stringify` writes for JavaScript's `Infinity` and `NaN`,
/// so the two sides still agree.
fn scalar_to_value(scalar: &Scalar<'_>) -> Value {
    match scalar {
        Scalar::Null => Value::Null,
        Scalar::Boolean(flag) => Value::Bool(*flag),
        Scalar::Integer(number) => Value::Number((*number).into()),
        Scalar::FloatingPoint(number) => {
            serde_json::Number::from_f64(number.into_inner()).map_or(Value::Null, Value::Number)
        }
        Scalar::String(text) => Value::String(Cow::clone(text).into_owned()),
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::{
        YamlError, from_frontmatter, from_str, from_str_bounded, from_str_without_aliases,
        repeated_keys,
    };
    use ix_trace_rs::trace;
    use serde_json::json;

    /// Provenance: agent-ix/quoin#378
    #[trace("FR-037")]
    #[test]
    fn tc_378_310_ambiguous_scalars_resolve_under_the_yaml_1_2_core_schema() {
        // Each expectation here was measured against the `yaml` npm package
        // the TypeScript oracle uses; see DIVERGENCE.md section 6 (D4).
        let read = from_str("k: [017, 010, 0b101, 0o17, 0x1F, on, no, y, null, 1:30, 2026-09-12]")
            .expect("well-formed");
        assert_eq!(
            read,
            json!({"k": [17, 10, "0b101", 15, 31, "on", "no", "y", null, "1:30", "2026-09-12"]})
        );
    }

    /// Provenance: agent-ix/quoin#378
    #[trace("FR-037")]
    #[test]
    fn tc_378_311_an_empty_stream_is_null_and_a_multi_document_stream_is_refused() {
        assert_eq!(from_str("").expect("empty"), serde_json::Value::Null);
        let Err(YamlError::MultipleDocuments { found }) = from_str("---\na: 1\n---\nb: 2\n") else {
            panic!("a two-document stream must be refused");
        };
        assert_eq!(found, 2);
    }

    /// Provenance: agent-ix/quoin#378
    #[trace("FR-037")]
    #[test]
    fn tc_378_312_malformed_yaml_is_an_error_and_aliases_resolve() {
        assert!(matches!(from_str("id: [unclosed"), Err(YamlError::Scan(_))));
        assert_eq!(
            from_str("a: &x 1\nb: *x\n").expect("aliases resolve"),
            json!({"a": 1, "b": 1})
        );
    }

    /// Provenance: agent-ix/quoin#378
    #[trace("FR-037")]
    #[test]
    fn tc_378_313_non_string_mapping_keys_take_their_source_spelling() {
        assert_eq!(
            from_str("1: v\ntrue: w\nnull: x\n").expect("well-formed"),
            json!({"1": "v", "true": "w", "null": "x"})
        );
    }

    fn refusal(yaml: &str) -> String {
        match from_str(yaml) {
            Ok(value) => panic!("{yaml:?} was read as {value}"),
            Err(error) => error.to_string(),
        }
    }

    fn repeated(key: &str, first: usize, again: usize) -> String {
        format!(
            "the key {key:?} is given twice in one mapping, on line {first} and again on line {again}"
        )
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-1")]
    #[test]
    fn tc_2808_001_a_repeated_key_is_refused_at_every_depth() {
        for (yaml, key, first, again) in [
            ("a: 1\nb: 2\na: 3\n", "a", 1, 3),
            // The same value twice is a repeated key too.
            ("a: 1\na: 1\n", "a", 1, 2),
            ("top:\n  a: 1\n  b: {c: 1}\n  a: 3\n", "a", 2, 4),
            (
                "list:\n  - a: 1\n  - b: 1\n    c: [x, y]\n    b: 2\n",
                "b",
                3,
                5,
            ),
            ("- - a: 1\n    a: 2\n", "a", 1, 2),
            ("top: {a: 1, b: 2,\n  a: 3}\n", "a", 1, 2),
            ("top: {a: 1, a: 2}\n", "a", 1, 1),
            ("base: &b\n  a: 1\n  a: 2\nuse: *b\n", "a", 2, 3),
            // After a nested mapping the outer keys are still known.
            ("a:\n  x: 1\nb:\n  x: 2\na: 3\n", "a", 1, 5),
            ("a: []\nb: [{x: 1}]\na: 3\n", "a", 1, 3),
            // In a mapping that is itself a key.
            ("? {a: 1, a: 2}\n: v\n", "a", 1, 1),
        ] {
            assert_eq!(refusal(yaml), repeated(key, first, again), "{yaml:?}");
        }
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-2")]
    #[test]
    fn tc_2808_002_keys_that_give_one_json_key_are_the_same_key() {
        for (yaml, key) in [
            ("1: a\n\"1\": b\n", "1"),
            ("0x1: a\n1: b\n", "1"),
            ("true: a\n\"true\": b\n", "true"),
            ("~: a\nnull: b\n", "null"),
            ("a: 1\n'a': 2\n", "a"),
            ("&k a: 1\n*k : 2\n", "a"),
            ("!mine a: 1\na: 2\n", "a"),
        ] {
            assert_eq!(refusal(yaml), repeated(key, 1, 2), "{yaml:?}");
        }
        // The anchor is on a value, and its alias is the key.
        assert_eq!(refusal("x: &k a\na: 1\n*k : 2\n"), repeated("a", 2, 3));
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-3")]
    #[test]
    fn tc_2808_003_the_merge_key_is_an_ordinary_key() {
        assert_eq!(
            from_str("base: &b {a: 1}\nuse:\n  <<: *b\n  a: 2\n").expect("one merge key"),
            json!({"base": {"a": 1}, "use": {"<<": {"a": 1}, "a": 2}})
        );
        assert_eq!(
            refusal("b: &b {a: 1}\nc: &c {d: 1}\nuse:\n  <<: *b\n  <<: *c\n"),
            repeated("<<", 4, 5)
        );
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-4")]
    #[test]
    fn tc_2808_004_one_key_in_different_mappings_is_not_repeated() {
        assert_eq!(
            from_str(
                "a:\n  a: a\n  b: [a, a]\nb:\n  - a: 1\n  - a: 2\nc: &m {a: 3}\nd: *m\ne: *m\n"
            )
            .expect("every key once"),
            json!({
                "a": {"a": "a", "b": ["a", "a"]},
                "b": [{"a": 1}, {"a": 2}],
                "c": {"a": 3},
                "d": {"a": 3},
                "e": {"a": 3},
            })
        );
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-5")]
    #[test]
    fn tc_2808_005_the_bounded_readers_refuse_a_repeated_key_too() {
        let read = |result: Result<serde_json::Value, YamlError>| match result {
            Ok(value) => format!("read as {value}"),
            Err(error) => error.to_string(),
        };
        assert_eq!(
            read(from_str_without_aliases("a: 1\na: 2\n")),
            repeated("a", 1, 2)
        );
        assert_eq!(
            read(from_str_bounded("a: {b: 1, b: 2}\n", 2)),
            repeated("b", 1, 1)
        );
        assert_eq!(
            read(from_str_without_aliases("a: &x 1\na: 2\nb: *x\n")),
            "YAML aliases are not accepted in this file"
        );
        assert_eq!(
            read(from_str_bounded("a: 1\na: [[1]]\n", 2)),
            "YAML nesting exceeds 2"
        );
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-6")]
    #[test]
    fn tc_2808_006_a_key_that_does_not_fit_its_tag_is_refused() {
        for yaml in ["!!int x: 1\nb: 2\n", "a: {!!int x: 1}\n"] {
            assert_eq!(
                refusal(yaml),
                "an unresolvable scalar used as a mapping key",
                "{yaml:?}"
            );
        }
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-6")]
    #[test]
    fn tc_2808_007_an_alias_of_no_scalar_is_refused_as_a_key() {
        for yaml in ["a: &x [1]\n*x : 2\n", "a: &x {b: 1}\n*x : 2\n"] {
            assert_eq!(
                refusal(yaml),
                "an alias of something other than a scalar used as a mapping key",
                "{yaml:?}"
            );
        }
        for yaml in ["? [1]\n: 2\n", "{a: 1}: 2\n"] {
            assert_eq!(
                refusal(yaml),
                "a sequence or mapping used as a mapping key",
                "{yaml:?}"
            );
        }
    }

    /// Provenance: PLAT-2808
    #[trace("FR-291-AC-7")]
    #[test]
    fn tc_2808_008_frontmatter_errors_have_the_line_of_the_document() {
        assert_eq!(
            from_frontmatter("a: 1\nb: 2").expect("every key once"),
            json!({"a": 1, "b": 2})
        );
        assert_eq!(
            from_frontmatter("").expect("empty"),
            serde_json::Value::Null
        );
        let error = from_frontmatter("a: 1\na: 2").expect_err("a repeated key");
        assert_eq!(error.to_string(), repeated("a", 2, 3));
        let Err(YamlError::Scan(error)) = from_frontmatter("a: 1\nb: 'x") else {
            panic!("an open quote must be refused");
        };
        assert!(error.marker().line() > 1, "{error}");
    }

    #[trace("FR-268-AC-20")]
    #[test]
    fn a_repeated_key_is_found_at_its_place_and_nowhere_else() {
        let places = |yaml: &str| -> Vec<String> {
            repeated_keys(yaml)
                .expect("well-formed")
                .iter()
                .map(|path| path.join("/"))
                .collect()
        };
        assert_eq!(places("a: 1\nb: {c: 1, c: 2}\n\"a\": 2\n"), ["a", "b/c"]);
        assert_eq!(
            places("r:\n  - {type: x, target: y}\n  - type: x\n    target: y\n    type: z\n"),
            ["r/1/type"]
        );
        for single in [
            "a: 1\n# a: 2\nb: a\nc: {a: 1}\nd: [a, a]\n",
            "a: |\n  b: 1\n  b: 2\nb: >-\n  a: 1\n",
            "a: &x {b: 1}\nc: *x\n? [b, b]\n: 1\nb: 2\n",
            "{\"a\":\"a\",\"b\":[{\"a\":\"b\"},{\"a\":\"b\"}]}",
            "",
        ] {
            assert!(places(single).is_empty(), "{single}");
        }
        assert!(repeated_keys("id: [unclosed").is_err());
        // The same rule for equal keys as in the reader.
        assert_eq!(
            places("? [1]\n: 1\n1: a\nb:\n  - {\"1\": b, 1: c}\n\"1\": d\n"),
            ["1", "b/0/1"]
        );
        assert!(repeated_keys("a: &x [1]\n*x : 2\n").is_err());
    }

    /// Provenance: PLAT-1536
    #[trace("FR-180")]
    #[test]
    fn an_alias_is_refused_before_it_is_expanded() {
        assert_eq!(
            from_str_without_aliases("a: &x 1\nb: 2\n").expect("anchors alone are fine"),
            json!({"a": 1, "b": 2})
        );
        let bomb = "a: &a [x, x, x, x, x, x, x, x, x]\nb: &b [*a, *a, *a, *a, *a, *a, *a, *a, *a]\n\
                    c: &c [*b, *b, *b, *b, *b, *b, *b, *b, *b]\nd: &d [*c, *c, *c, *c, *c, *c, *c, *c, *c]\n\
                    e: &e [*d, *d, *d, *d, *d, *d, *d, *d, *d]\nf: &f [*e, *e, *e, *e, *e, *e, *e, *e, *e]\n\
                    g: &g [*f, *f, *f, *f, *f, *f, *f, *f, *f]\nh: &h [*g, *g, *g, *g, *g, *g, *g, *g, *g]\n";
        assert!(matches!(
            from_str_without_aliases(bomb),
            Err(YamlError::Unrepresentable(_))
        ));
    }
}
