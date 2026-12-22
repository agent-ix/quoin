// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Reading and judging the output of the selected external observation proof.

use ix_trace_rs::implements;
use quoin_store::{JsonValue, parse_strict_json};

use super::{BaselineReference, ItemChange, digest, malformed, parse_qualified_id, qualified_id};
use crate::error::{ChangeAssuranceError, Subject};
use crate::model::json::{Fields, number};
use crate::model::outcome::Reason;

const SUBJECT: Subject = Subject::ExternalObservation;

struct Observation {
    candidate: BaselineReference,
    record_digest: String,
    coverage_scope_id: String,
    item_id: String,
    presence: Presence,
}

enum Presence {
    Present {
        observed_digest: String,
    },
    Absent {
        complete: bool,
        item_ids: Vec<String>,
    },
}

impl Observation {
    fn read(value: &JsonValue) -> Result<Self, ChangeAssuranceError> {
        let fields = Fields::read(value, SUBJECT, "observation")?;
        let mut keys = vec![
            "schema_version",
            "candidate",
            "record_digest",
            "coverage_scope_id",
            "item_id",
            "presence",
        ];
        let presence = match fields.text("presence")? {
            "present" => {
                keys.push("observed_digest");
                Presence::Present {
                    observed_digest: digest(fields, "observed_digest")?,
                }
            }
            "absent" => {
                keys.extend(["coverage", "observed_item_ids"]);
                let complete = match fields.text("coverage")? {
                    "complete" => true,
                    "partial" => false,
                    _ => return Err(malformed(SUBJECT, "coverage")),
                };
                let item_ids = fields
                    .string_array("observed_item_ids", false, true)?
                    .iter()
                    .map(|id| parse_qualified_id(id, SUBJECT, "observed_item_ids"))
                    .collect::<Result<_, _>>()?;
                Presence::Absent { complete, item_ids }
            }
            _ => return Err(malformed(SUBJECT, "presence")),
        };
        fields.exact(&keys)?;
        fields.equals("schema_version", &number(1)?)?;
        Ok(Self {
            candidate: BaselineReference::read(fields.nested("candidate")?)?,
            record_digest: digest(fields, "record_digest")?,
            coverage_scope_id: qualified_id(fields, "coverage_scope_id")?,
            item_id: qualified_id(fields, "item_id")?,
            presence,
        })
    }
}

/// Check the committed observation against the sealed item and available scope.
#[implements("FR-273-AC-3", "FR-273-AC-4")]
pub(crate) fn judge(
    output: &[u8],
    item: &ItemChange,
    candidate: &BaselineReference,
    record_digest: &str,
    scope: Option<&str>,
) -> Result<(), Reason> {
    let value = parse_strict_json(output).map_err(|_| Reason::ExternalObservationInvalid)?;
    let observation = Observation::read(&value).map_err(|_| Reason::ExternalObservationInvalid)?;
    if scope.is_some_and(|scope| observation.coverage_scope_id != scope) {
        return Err(Reason::ExternalScopeMismatch);
    }
    if &observation.candidate != candidate
        || observation.record_digest != record_digest
        || observation.item_id != item.item_id()
    {
        return Err(Reason::ExternalObservationMismatch);
    }
    match (item.after_digest(), observation.presence) {
        (Some(expected), Presence::Present { observed_digest }) if expected == observed_digest => {
            Ok(())
        }
        (None, Presence::Absent { complete, item_ids }) => {
            if item_ids.iter().any(|id| id == item.item_id()) {
                Err(Reason::ExternalObservationMismatch)
            } else if complete {
                Ok(())
            } else {
                Err(Reason::ExternalCoverageIncomplete)
            }
        }
        _ => Err(Reason::ExternalObservationMismatch),
    }
}
