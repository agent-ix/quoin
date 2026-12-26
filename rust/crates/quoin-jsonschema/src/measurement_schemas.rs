// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The committed measurement schema documents, and parsing against them.
//!
//! # The documents
//!
//! | schema | document |
//! |---|---|
//! | [`MeasurementSchema::OperationalEvidenceV1`] | `schemas/operational-evidence-v1.schema.json` |
//! | [`MeasurementSchema::OperationalEvidenceV2`] | `schemas/operational-evidence-v2.schema.json` |
//! | [`MeasurementSchema::OperationalEvidenceV3`] | `schemas/operational-evidence-v3.schema.json` |
//! | [`MeasurementSchema::InterventionExperimentV1`] | `schemas/intervention-experiment-v1.schema.json` |
//! | [`MeasurementSchema::InterventionExperimentV2`] | `schemas/intervention-experiment-v2.schema.json` |
//!
//! # Nothing here reads the filesystem
//!
//! Both documents arrive through `include_str!`. A schema read with `std::fs`
//! at run time is a schema that can differ from the one the tests measured.

use std::path::Path;

use serde_json::Value;

use crate::error::JsonSchemaError;
use crate::validator::{FormatCheck, SchemaError, SchemaValidator};

/// The committed schema documents this crate ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum MeasurementSchema {
    /// FR-100 intervention-experiment records.
    InterventionExperimentV1,
    /// FR-056 intervention-experiment records with a digest for each
    /// raw-evidence file.
    InterventionExperimentV2,
    /// FR-059 operational-evidence records.
    OperationalEvidenceV1,
    /// FR-252 operational-evidence records: FR-059 with general control kinds,
    /// a system-of-record source and the records the evidence supports.
    OperationalEvidenceV2,
    /// FR-252 version 3: version 2 with a digest for each raw-evidence file.
    OperationalEvidenceV3,
}

impl MeasurementSchema {
    /// Every committed schema, for the censuses that must not measure nothing.
    pub const ALL: &'static [Self] = &[
        Self::InterventionExperimentV1,
        Self::InterventionExperimentV2,
        Self::OperationalEvidenceV1,
        Self::OperationalEvidenceV2,
        Self::OperationalEvidenceV3,
    ];

    /// The schema's `$id`, which is also how it names itself in a refusal.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::InterventionExperimentV1 => {
                "https://agent-ix.github.io/quoin/schemas/intervention-experiment-v1.schema.json"
            }
            Self::InterventionExperimentV2 => {
                "https://agent-ix.github.io/quoin/schemas/intervention-experiment-v2.schema.json"
            }
            Self::OperationalEvidenceV1 => {
                "https://agent-ix.github.io/quoin/schemas/operational-evidence-v1.schema.json"
            }
            Self::OperationalEvidenceV2 => {
                "https://agent-ix.github.io/quoin/schemas/operational-evidence-v2.schema.json"
            }
            Self::OperationalEvidenceV3 => {
                "https://agent-ix.github.io/quoin/schemas/operational-evidence-v3.schema.json"
            }
        }
    }

    /// The committed document's path, relative to the repository root.
    #[must_use]
    pub const fn vendored_path(self) -> &'static str {
        match self {
            Self::InterventionExperimentV1 => {
                "rust/crates/quoin-jsonschema/schemas/intervention-experiment-v1.schema.json"
            }
            Self::InterventionExperimentV2 => {
                "rust/crates/quoin-jsonschema/schemas/intervention-experiment-v2.schema.json"
            }
            Self::OperationalEvidenceV1 => {
                "rust/crates/quoin-jsonschema/schemas/operational-evidence-v1.schema.json"
            }
            Self::OperationalEvidenceV2 => {
                "rust/crates/quoin-jsonschema/schemas/operational-evidence-v2.schema.json"
            }
            Self::OperationalEvidenceV3 => {
                "rust/crates/quoin-jsonschema/schemas/operational-evidence-v3.schema.json"
            }
        }
    }

    /// The committed document's bytes.
    #[must_use]
    pub const fn source(self) -> &'static str {
        match self {
            Self::InterventionExperimentV1 => {
                include_str!("../schemas/intervention-experiment-v1.schema.json")
            }
            Self::InterventionExperimentV2 => {
                include_str!("../schemas/intervention-experiment-v2.schema.json")
            }
            Self::OperationalEvidenceV1 => {
                include_str!("../schemas/operational-evidence-v1.schema.json")
            }
            Self::OperationalEvidenceV2 => {
                include_str!("../schemas/operational-evidence-v2.schema.json")
            }
            Self::OperationalEvidenceV3 => {
                include_str!("../schemas/operational-evidence-v3.schema.json")
            }
        }
    }

    /// The committed document, parsed.
    ///
    /// # Errors
    ///
    /// [`JsonSchemaError::VendoredSchemaInvalid`] when the committed bytes are
    /// not JSON — a defect in this repository, never ordinary data.
    pub fn document(self) -> Result<Value, JsonSchemaError> {
        serde_json::from_str(self.source()).map_err(|source| {
            JsonSchemaError::VendoredSchemaInvalid {
                path: Path::new(self.vendored_path()).to_path_buf(),
                detail: source.to_string(),
            }
        })
    }

    /// Compile this schema, with `date_time` registered as `format: "date-time"`.
    ///
    /// Both documents carry `format: "date-time"`, and the retained ajv
    /// instances both registered a check for it, so both are asserted rather
    /// than annotated. The check is a parameter because the one RFC 3339
    /// grammar in this domain lives in `quoin-measurement`, and a crate the
    /// measurement crate depends on cannot depend back on it. Passing a second
    /// grammar in here would be the defect this arrangement exists to prevent:
    /// pass `quoin_measurement::date_time::Rfc3339DateTime::parse(..).is_ok()`.
    ///
    /// # Errors
    ///
    /// [`JsonSchemaError::VendoredSchemaInvalid`] when the committed document
    /// does not compile.
    pub fn compile(
        self,
        date_time: fn(&str) -> bool,
    ) -> Result<MeasurementValidator, JsonSchemaError> {
        let document = self.document()?;
        let validator = SchemaValidator::compile_with_formats(
            Path::new(self.vendored_path()),
            &document,
            &[],
            &[FormatCheck {
                name: "date-time",
                check: date_time,
            }],
        )?;
        Ok(MeasurementValidator {
            schema: self,
            validator,
        })
    }
}

impl std::fmt::Display for MeasurementSchema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}

/// A compiled validator over one committed schema.
#[derive(Debug)]
pub struct MeasurementValidator {
    schema: MeasurementSchema,
    validator: SchemaValidator,
}

impl MeasurementValidator {
    /// Which schema this validator carries.
    #[must_use]
    pub const fn schema(&self) -> MeasurementSchema {
        self.schema
    }

    /// Parse `document` against the schema.
    ///
    /// Parse, don't validate: what comes back on success is a
    /// [`ValidDocument`], so a caller holding one cannot have skipped the
    /// check and no caller re-validates what it was handed.
    ///
    /// # Errors
    ///
    /// [`JsonSchemaError::DocumentRefused`], carrying every failure in
    /// `(instance location, keyword)` order.
    pub fn parse(&self, document: Value) -> Result<ValidDocument, JsonSchemaError> {
        let errors = self.validator.errors(&document);
        if errors.is_empty() {
            Ok(ValidDocument {
                schema: self.schema,
                value: document,
            })
        } else {
            Err(JsonSchemaError::DocumentRefused {
                schema: self.schema,
                errors,
            })
        }
    }

    /// The verdict alone, for parity measurement against ajv.
    ///
    /// The verdict is the contractual half; error text is not.
    #[must_use]
    pub fn is_valid(&self, document: &Value) -> bool {
        self.validator.is_valid(document)
    }

    /// Every failure, for diagnostic-shape measurement.
    #[must_use]
    pub fn errors(&self, document: &Value) -> Vec<SchemaError> {
        self.validator.errors(document)
    }
}

/// A document that satisfied the schema named inside it.
///
/// Parse, don't validate: holding the
/// value *is* the proof, so it is constructed here and nowhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidDocument {
    schema: MeasurementSchema,
    value: Value,
}

impl ValidDocument {
    /// The schema that accepted it.
    #[must_use]
    pub const fn schema(&self) -> MeasurementSchema {
        self.schema
    }

    /// The document.
    #[must_use]
    pub const fn value(&self) -> &Value {
        &self.value
    }

    /// The document, by value.
    #[must_use]
    pub fn into_value(self) -> Value {
        self.value
    }
}
