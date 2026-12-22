// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Ordering the members of a document that has not been validated.
//!
//! Runs before a record is read, so it assumes no shape: every helper below
//! leaves a member it does not recognise exactly where it found it. Sorting
//! here is what makes two callers who listed the same scope in a different
//! order write the same bytes.

use ix_trace_rs::implements;
use quoin_store::JsonValue;

use crate::model::json::{compare_utf16, sort_utf16, string_values};
use crate::model::record::{JIRA_TRACKER, LINEAR_TRACKER};

/// Sort every collection a record declares, as `normalizeRecord` does.
///
/// Operates on the JSON rather than on a typed value because the oracle sorts
/// **before** validating: an input whose collections are out of order is
/// accepted by the oracle's preparing step and refused by its reading step, and a
/// port that normalized after parsing could never reproduce that.
///
/// Shapes this does not recognise are left alone; the validation pass that
/// follows is what refuses them, and it produces the better message.
#[must_use]
pub fn normalize_record(value: &JsonValue) -> JsonValue {
    let JsonValue::Object(root) = value else {
        return value.clone();
    };
    let mut normalized = root.clone();
    if let Some(JsonValue::Object(subject)) = normalized.get("subject") {
        let mut subject = subject.clone();
        sort_string_member(&mut subject, "scope");
        normalized.set("subject", JsonValue::Object(subject));
    }
    sort_object_array(&mut normalized, "source_connections", "source_id");
    sort_change_requests(&mut normalized);
    if let Some(JsonValue::Object(changes)) = normalized.get("external_configuration") {
        let mut changes = changes.clone();
        sort_object_array(&mut changes, "changes", "item_id");
        normalized.set("external_configuration", JsonValue::Object(changes));
    }
    if let Some(JsonValue::Object(impact)) = normalized.get("impact_snapshot") {
        let mut impact = impact.clone();
        sort_string_member(&mut impact, "gaps");
        normalized.set("impact_snapshot", JsonValue::Object(impact));
    }
    if let Some(JsonValue::Object(definition)) = normalized.get("definition") {
        let mut definition = definition.clone();
        sort_object_array(&mut definition, "requirements", "id");
        sort_object_array(&mut definition, "preservation_constraints", "id");
        sort_object_array(&mut definition, "proof_obligations", "proof_id");
        sort_object_array(&mut definition, "unknowns", "id");
        sort_nested_string_member(&mut definition, "requirements", "source_ids");
        sort_nested_string_member(&mut definition, "preservation_constraints", "source_ids");
        sort_nested_string_member(&mut definition, "proof_obligations", "obligation_ids");
        normalized.set("definition", JsonValue::Object(definition));
    }
    if let Some(JsonValue::Object(workflow)) = normalized.get("review_workflow")
        && let Some(JsonValue::Object(policy)) = workflow.get("signed_approval")
    {
        let mut policy = policy.clone();
        sort_string_member(&mut policy, "signature_kinds");
        sort_string_member(&mut policy, "approvers");
        let mut workflow = workflow.clone();
        workflow.set("signed_approval", JsonValue::Object(policy));
        normalized.set("review_workflow", JsonValue::Object(workflow));
    }
    JsonValue::Object(normalized)
}

/// Sort `change_requests` by issue, tracker, then workspace or site. Leave
/// the member alone if any entry lacks a sorting field or has an unknown tracker.
#[implements("FR-063-AC-19", "FR-063-AC-22")]
fn sort_change_requests(owner: &mut quoin_store::JsonObject) {
    let Some(JsonValue::Array(entries)) = owner.get("change_requests") else {
        return;
    };
    let mut sortable = Vec::with_capacity(entries.len());
    for entry in entries {
        let Ok(fields) = entry.as_object() else {
            return;
        };
        let (Some(issue), Some(tracker)) = (
            fields.get("issue").and_then(JsonValue::as_str),
            fields.get("tracker").and_then(JsonValue::as_str),
        ) else {
            return;
        };
        let location_member = match tracker {
            LINEAR_TRACKER => "workspace",
            JIRA_TRACKER => "site",
            _ => return,
        };
        let Some(location) = fields.get(location_member).and_then(JsonValue::as_str) else {
            return;
        };
        sortable.push(((issue, tracker, location), entry));
    }
    sortable.sort_by(|(left, _), (right, _)| {
        compare_utf16(left.0, right.0)
            .then_with(|| compare_utf16(left.1, right.1))
            .then_with(|| compare_utf16(left.2, right.2))
    });
    let sorted = sortable
        .into_iter()
        .map(|(_, entry)| entry.clone())
        .collect();
    owner.set("change_requests", JsonValue::Array(sorted));
}

fn sort_string_member(owner: &mut quoin_store::JsonObject, member: &str) {
    let Some(JsonValue::Array(entries)) = owner.get(member) else {
        return;
    };
    let mut texts: Vec<String> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(text) = entry.as_str() else {
            return;
        };
        texts.push(text.to_owned());
    }
    sort_utf16(&mut texts);
    owner.set(member, string_values(&texts));
}

fn sort_object_array(owner: &mut quoin_store::JsonObject, member: &str, key: &str) {
    let Some(JsonValue::Array(entries)) = owner.get(member) else {
        return;
    };
    let mut sortable: Vec<(String, JsonValue)> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(text) = entry
            .as_object()
            .ok()
            .and_then(|fields| fields.get(key))
            .and_then(JsonValue::as_str)
        else {
            return;
        };
        sortable.push((text.to_owned(), entry.clone()));
    }
    sortable.sort_by(|left, right| compare_utf16(&left.0, &right.0));
    owner.set(
        member,
        JsonValue::Array(sortable.into_iter().map(|(_, entry)| entry).collect()),
    );
}

fn sort_nested_string_member(owner: &mut quoin_store::JsonObject, member: &str, nested: &str) {
    let Some(JsonValue::Array(entries)) = owner.get(member) else {
        return;
    };
    let mut rebuilt = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            JsonValue::Object(fields) => {
                let mut fields = fields.clone();
                sort_string_member(&mut fields, nested);
                rebuilt.push(JsonValue::Object(fields));
            }
            other => rebuilt.push(other.clone()),
        }
    }
    owner.set(member, JsonValue::Array(rebuilt));
}
