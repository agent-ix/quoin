// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The seventeen predicates: `parse_assurance_argument` (quoin#384).
//!
//! The validator proper. The shape it admits is in [`super::types`], the
//! readers it reads through are in [`super::read`], and the two host-language
//! grammars it defers to are in [`super::instant`].

use ix_trace_rs::implements;

use super::instant::is_instant;
use super::read::{
    array_at, exact_keys, is_argument_id, literal, optional_string_at, record, string_array,
    string_at, unique_ids,
};
use super::types::{
    ArgumentKind, ArgumentStatus, Assumption, AssumptionStatus, AssuranceArgument, Challenge,
    ChallengeStatus, Checked, ClaimStatus, Participant, Reasoning, Relationship, RelationshipType,
    TopClaim, reject,
};

/// The twelve keys the retained implementation admits at the top level.
const ALLOWED: [&str; 12] = [
    "id",
    "title",
    "type",
    "status",
    "owner",
    "profile",
    "top_claim",
    "reasoning",
    "assumptions",
    "participants",
    "challenges",
    "relationships",
];

/// Validate the module-owned `AssuranceArgument` frontmatter contract.
///
/// # Errors
///
/// [`crate::ArgumentError`] for any of the seventeen predicates in the module
/// documentation. The message reproduces the retained implementation's;
/// the acceptance decision is what is contractual.
#[expect(
    clippy::too_many_lines,
    reason = "the retained parseAssuranceArgument is one function and splitting \
              it here would put the reading order somewhere other than the \
              order the oracle validates in, which is what a reader compares"
)]
#[implements("FR-047-AC-11", "FR-047-AC-13", "FR-047-AC-14")]
pub fn parse_assurance_argument(value: &serde_json::Value) -> Checked<AssuranceArgument> {
    let object = record("argument", Some(value))?;
    for key in object.keys() {
        if !ALLOWED.contains(&key.as_str()) {
            return reject(format!("argument has unknown field {key}"));
        }
    }

    let id = string_at(object, "id")?;
    if !is_argument_id(&id) {
        return reject("argument id must match AA-<number>");
    }
    literal(
        object.get("type"),
        "type",
        &[("AssuranceArgument", ArgumentKind::AssuranceArgument)],
    )?;
    let status = literal(
        object.get("status"),
        "status",
        &[
            ("proposed", ArgumentStatus::Proposed),
            ("active", ArgumentStatus::Active),
            ("retired", ArgumentStatus::Retired),
        ],
    )?;
    let profile = string_at(object, "profile")?;
    if !profile.starts_with("ix://") {
        return reject("profile must be an ix:// reference");
    }

    let top = record("top_claim", object.get("top_claim"))?;
    exact_keys(
        top,
        "top_claim",
        &["id", "statement", "subject", "status", "evidence_refs"],
        &["evidence_refs"],
    )?;
    let top_status = literal(
        top.get("status"),
        "top_claim.status",
        &[
            ("open", ClaimStatus::Open),
            ("supported", ClaimStatus::Supported),
            ("challenged", ClaimStatus::Challenged),
            ("rejected", ClaimStatus::Rejected),
        ],
    )?;
    // Optional (PLAT-965, PLAT-966) unless the claim is recorded `supported`.
    // When present it is a non-empty list of unique references.
    let top_evidence_refs = match top.get("evidence_refs") {
        None => Vec::new(),
        present => string_array("top_claim.evidence_refs", present, true)?,
    };
    if top_status == ClaimStatus::Supported && top_evidence_refs.is_empty() {
        return reject("top_claim.evidence_refs is required when top_claim.status is supported");
    }

    let mut reasoning = Vec::new();
    for (index, item) in array_at(object, "reasoning")?.iter().enumerate() {
        let name = format!("reasoning[{index}]");
        let row = record(&name, Some(item))?;
        exact_keys(
            row,
            &name,
            &["id", "statement", "supports", "sufficiency_criteria"],
            &[],
        )?;
        reasoning.push(Reasoning {
            id: string_at(row, "id")?,
            statement: string_at(row, "statement")?,
            supports: string_at(row, "supports")?,
            sufficiency_criteria: string_array(
                &format!("{name}.sufficiency_criteria"),
                row.get("sufficiency_criteria"),
                true,
            )?,
        });
    }
    if reasoning.is_empty() {
        return reject("reasoning must not be empty");
    }

    let mut assumptions = Vec::new();
    for (index, item) in array_at(object, "assumptions")?.iter().enumerate() {
        let name = format!("assumptions[{index}]");
        let row = record(&name, Some(item))?;
        exact_keys(
            row,
            &name,
            &["id", "statement", "owner", "status", "review_by"],
            &[],
        )?;
        let review_by = string_at(row, "review_by")?;
        if !is_instant(&review_by) {
            return reject("review_by must be an ISO-8601 instant");
        }
        assumptions.push(Assumption {
            id: string_at(row, "id")?,
            statement: string_at(row, "statement")?,
            owner: string_at(row, "owner")?,
            status: literal(
                row.get("status"),
                "assumption status",
                &[
                    ("open", AssumptionStatus::Open),
                    ("confirmed", AssumptionStatus::Confirmed),
                    ("invalid", AssumptionStatus::Invalid),
                ],
            )?,
            review_by,
        });
    }

    let mut participants = Vec::new();
    for (index, item) in array_at(object, "participants")?.iter().enumerate() {
        let name = format!("participants[{index}]");
        let row = record(&name, Some(item))?;
        exact_keys(
            row,
            &name,
            &["id", "role", "authority", "independence"],
            &[],
        )?;
        participants.push(Participant {
            id: string_at(row, "id")?,
            role: string_at(row, "role")?,
            authority: string_at(row, "authority")?,
            independence: string_at(row, "independence")?,
        });
    }
    if participants.is_empty() {
        return reject("participants must not be empty");
    }

    let mut challenges = Vec::new();
    for (index, item) in array_at(object, "challenges")?.iter().enumerate() {
        let name = format!("challenges[{index}]");
        let row = record(&name, Some(item))?;
        exact_keys(
            row,
            &name,
            &[
                "id",
                "target",
                "statement",
                "status",
                "owner",
                "resolution_ref",
            ],
            &["resolution_ref"],
        )?;
        let resolution_ref = optional_string_at(row, "resolution_ref")?;
        if resolution_ref
            .as_deref()
            .is_some_and(|reference| !reference.starts_with("ix://"))
        {
            return reject(format!("{name}.resolution_ref must be an ix:// reference"));
        }
        challenges.push(Challenge {
            id: string_at(row, "id")?,
            target: string_at(row, "target")?,
            statement: string_at(row, "statement")?,
            status: literal(
                row.get("status"),
                "challenge status",
                &[
                    ("open", ChallengeStatus::Open),
                    ("resolved", ChallengeStatus::Resolved),
                    ("accepted", ChallengeStatus::Accepted),
                ],
            )?,
            owner: string_at(row, "owner")?,
            resolution_ref,
        });
    }

    let mut relationships = Vec::new();
    for (index, item) in array_at(object, "relationships")?.iter().enumerate() {
        let name = format!("relationships[{index}]");
        let row = record(&name, Some(item))?;
        exact_keys(row, &name, &["target", "type"], &[])?;
        let target = string_at(row, "target")?;
        if !target.starts_with("ix://") {
            return reject(format!("{name}.target must be an ix:// reference"));
        }
        relationships.push(Relationship {
            target,
            kind: literal(
                row.get("type"),
                "relationship type",
                &[
                    ("supports", RelationshipType::Supports),
                    ("references", RelationshipType::References),
                ],
            )?,
        });
    }

    unique_ids(
        "reasoning",
        &reasoning.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
    )?;
    unique_ids(
        "assumptions",
        &assumptions
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
    )?;
    unique_ids(
        "participants",
        &participants
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
    )?;
    unique_ids(
        "challenges",
        &challenges.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
    )?;

    let top_claim_id = string_at(top, "id")?;
    let mut node_ids: Vec<&str> = vec![top_claim_id.as_str()];
    node_ids.extend(reasoning.iter().map(|r| r.id.as_str()));
    node_ids.extend(assumptions.iter().map(|a| a.id.as_str()));
    {
        let mut seen: Vec<&str> = Vec::with_capacity(node_ids.len());
        for id in &node_ids {
            if seen.contains(id) {
                return reject("top claim, reasoning, and assumption ids must be unique");
            }
            seen.push(id);
        }
    }

    // Every chain of `supports` reaches the top claim. Cycle detection is per
    // START NODE, matching the retained `visited` set: a node reachable from
    // two starts is walked twice, which is correct — being visited on another
    // node's walk is not evidence that THIS node reaches the claim. Same
    // distinction FR-040 records for shared sub-claims (SR-007 FND-001).
    for start in &reasoning {
        let mut cursor = start;
        let mut visited: Vec<&str> = Vec::new();
        while cursor.supports != top_claim_id {
            if visited.contains(&cursor.id.as_str()) {
                return reject(format!(
                    "reasoning cycle does not reach top claim from {}",
                    start.id
                ));
            }
            visited.push(cursor.id.as_str());
            let Some(parent) = reasoning.iter().find(|r| r.id == cursor.supports) else {
                return reject(format!(
                    "reasoning {} supports unknown target {}",
                    start.id, cursor.supports
                ));
            };
            cursor = parent;
        }
    }

    for challenge in &challenges {
        if !node_ids.contains(&challenge.target.as_str()) {
            return reject(format!(
                "challenge {} targets unknown argument node {}",
                challenge.id, challenge.target
            ));
        }
    }

    Ok(AssuranceArgument {
        id,
        title: string_at(object, "title")?,
        kind: ArgumentKind::AssuranceArgument,
        status,
        owner: string_at(object, "owner")?,
        profile,
        top_claim: TopClaim {
            id: top_claim_id,
            statement: string_at(top, "statement")?,
            subject: string_at(top, "subject")?,
            evidence_refs: top_evidence_refs,
            status: top_status,
        },
        reasoning,
        assumptions,
        participants,
        challenges,
        relationships,
    })
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::parse_assurance_argument;
    use ix_trace_rs::trace;

    fn base() -> serde_json::Value {
        serde_json::json!({
            "id": "AA-900",
            "title": "Synthetic widget release decision",
            "type": "AssuranceArgument",
            "status": "active",
            "owner": "release-owner",
            "profile": "ix://example.invalid/widget/AP-900",
            "top_claim": {
                "id": "CLAIM-900",
                "statement": "The bounded synthetic widget change is acceptable.",
                "subject": "widget revision 0123456789abcdef",
                "status": "open"
            },
            "reasoning": [{
                "id": "ARG-900",
                "statement": "Argue from the explicitly reviewed clause disposition.",
                "supports": "CLAIM-900",
                "sufficiency_criteria": ["Every binding clause has a disposition."]
            }],
            "assumptions": [],
            "participants": [{
                "id": "reviewer-900",
                "role": "decision reviewer",
                "authority": "may accept or reject this synthetic release",
                "independence": "did not produce the implementation evidence"
            }],
            "challenges": [],
            "relationships": []
        })
    }

    #[test]
    fn accepts_the_minimal_authored_argument() {
        let parsed = parse_assurance_argument(&base()).expect("the minimal argument is valid");
        assert_eq!(parsed.id, "AA-900");
        assert_eq!(parsed.reasoning.len(), 1);
    }

    #[test]
    fn an_owner_of_one_byte_order_mark_is_refused() {
        let mut argument = base();
        argument["owner"] = serde_json::json!("\u{FEFF}");
        assert!(parse_assurance_argument(&argument).is_err());
    }

    #[test]
    fn an_owner_of_one_next_line_is_accepted() {
        let mut argument = base();
        argument["owner"] = serde_json::json!("\u{0085}");
        assert!(
            parse_assurance_argument(&argument).is_ok(),
            "U+0085 is not whitespace to JavaScript, so the oracle accepts it"
        );
    }

    #[test]
    fn a_cycle_is_detected_per_start_node_rather_than_globally() {
        let mut argument = base();
        argument["reasoning"] = serde_json::json!([
            {"id": "A", "statement": "a", "supports": "B", "sufficiency_criteria": ["c"]},
            {"id": "B", "statement": "b", "supports": "A", "sufficiency_criteria": ["c"]}
        ]);
        assert!(parse_assurance_argument(&argument).is_err());
    }

    #[test]
    fn a_shared_intermediate_step_is_walked_from_both_starts() {
        // Neither start is a cycle, and a GLOBAL visited set would have made
        // the second walk look like one.
        let mut argument = base();
        argument["reasoning"] = serde_json::json!([
            {"id": "A", "statement": "a", "supports": "M", "sufficiency_criteria": ["c"]},
            {"id": "B", "statement": "b", "supports": "M", "sufficiency_criteria": ["c"]},
            {"id": "M", "statement": "m", "supports": "CLAIM-900", "sufficiency_criteria": ["c"]}
        ]);
        assert!(parse_assurance_argument(&argument).is_ok());
    }

    /// PLAT-965/PLAT-966: `top_claim.evidence_refs` is optional and refused
    /// when it is the wrong shape.
    #[test]
    fn top_claim_evidence_refs_is_optional_and_typed() {
        let mut argument = base();
        assert_eq!(
            parse_assurance_argument(&argument)
                .expect("absent evidence_refs is admitted")
                .top_claim
                .evidence_refs,
            Vec::<String>::new()
        );

        argument["top_claim"]["evidence_refs"] = serde_json::json!(["ix://widget/evidence-1"]);
        assert_eq!(
            parse_assurance_argument(&argument)
                .expect("a populated evidence_refs is admitted")
                .top_claim
                .evidence_refs,
            vec!["ix://widget/evidence-1".to_owned()]
        );

        argument["top_claim"]["evidence_refs"] = serde_json::json!("not-an-array");
        assert!(
            parse_assurance_argument(&argument).is_err(),
            "a non-array evidence_refs must be refused"
        );

        argument["top_claim"]["evidence_refs"] = serde_json::Value::Null;
        assert!(
            parse_assurance_argument(&argument).is_err(),
            "an explicit null evidence_refs must be refused, not read as empty"
        );
    }

    /// The module schema's claim: `status` is required and closed, and a
    /// `supported` claim lists its evidence.
    #[trace("FR-047-AC-11")]
    #[test]
    fn top_claim_status_is_required_closed_and_needs_evidence_when_supported() {
        let with_claim = |status: Option<&str>, refs: Option<serde_json::Value>| {
            let mut argument = base();
            let claim = argument["top_claim"].as_object_mut().unwrap();
            claim.remove("status");
            if let Some(status) = status {
                claim.insert("status".to_owned(), serde_json::json!(status));
            }
            if let Some(refs) = refs {
                claim.insert("evidence_refs".to_owned(), refs);
            }
            parse_assurance_argument(&argument)
        };
        let evidence = serde_json::json!(["ix://widget/evidence-1"]);

        for (authored, refs) in [
            ("open", None),
            ("challenged", None),
            ("rejected", None),
            ("supported", Some(evidence)),
        ] {
            let parsed = with_claim(Some(authored), refs).expect(authored);
            assert_eq!(
                serde_json::to_value(&parsed).unwrap()["top_claim"]["status"],
                authored
            );
        }

        for refs in [None, Some(serde_json::json!([]))] {
            assert!(
                with_claim(Some("supported"), refs).is_err(),
                "a supported claim without evidence is refused"
            );
        }
        assert!(with_claim(None, None).is_err(), "status is required");
        assert!(with_claim(Some("accepted"), None).is_err());
    }

    /// The closed vocabularies and challenge fields of the module schema.
    #[trace("FR-047-AC-13")]
    #[test]
    fn assumption_challenge_and_relationship_shapes_are_the_module_schema_s() {
        let assumption = |status: &str| {
            let mut argument = base();
            argument["assumptions"] = serde_json::json!([{
                "id": "ASM-900", "statement": "s", "owner": "o", "status": status,
                "review_by": "2028-01-01T00:00:00Z"
            }]);
            parse_assurance_argument(&argument)
        };
        for status in ["open", "confirmed", "invalid"] {
            assert!(assumption(status).is_ok(), "{status}");
        }
        for status in ["accepted", "invalidated"] {
            assert!(assumption(status).is_err(), "{status}");
        }

        let challenge = |status: &str, extra: serde_json::Value| {
            let mut argument = base();
            let mut row = serde_json::json!({
                "id": "CH-900", "target": "CLAIM-900", "statement": "s",
                "status": status, "owner": "o"
            });
            for (key, value) in extra.as_object().unwrap() {
                row[key] = value.clone();
            }
            argument["challenges"] = serde_json::json!([row]);
            parse_assurance_argument(&argument)
        };
        for status in ["open", "resolved", "accepted"] {
            assert!(challenge(status, serde_json::json!({})).is_ok(), "{status}");
        }
        assert!(challenge("accepted-risk", serde_json::json!({})).is_err());
        let parsed = challenge(
            "resolved",
            serde_json::json!({"resolution_ref": "ix://widget/recovery-1"}),
        )
        .expect("an ix:// resolution reference is admitted");
        assert_eq!(
            serde_json::to_value(&parsed).unwrap()["challenges"][0]["resolution_ref"],
            "ix://widget/recovery-1"
        );
        for extra in [
            serde_json::json!({"resolution_ref": null}),
            serde_json::json!({"resolution_ref": ""}),
            serde_json::json!({"resolution_ref": "evidence://widget/recovery-1"}),
            serde_json::json!({"resolution_ref": ["ix://widget/recovery-1"]}),
            serde_json::json!({"resolution_refs": ["ix://widget/recovery-1"]}),
            serde_json::json!({"expires_at": "2028-01-01T00:00:00Z"}),
        ] {
            assert!(challenge("resolved", extra.clone()).is_err(), "{extra}");
        }

        let relationship = |kind: &str| {
            let mut argument = base();
            argument["relationships"] =
                serde_json::json!([{"target": "ix://widget/AA-800", "type": kind}]);
            parse_assurance_argument(&argument)
        };
        assert!(relationship("supports").is_ok());
        assert!(relationship("references").is_ok());
        assert!(relationship("challenges").is_err());
    }

    /// `evidence_refs`, when present, is a non-empty list of unique references.
    #[trace("FR-047-AC-14")]
    #[test]
    fn top_claim_evidence_refs_are_non_empty_and_unique() {
        let refs = |value: serde_json::Value| {
            let mut argument = base();
            argument["top_claim"]["evidence_refs"] = value;
            parse_assurance_argument(&argument)
        };
        assert!(refs(serde_json::json!(["ix://widget/e-1", "ix://widget/e-2"])).is_ok());
        for bad in [
            serde_json::json!([]),
            serde_json::json!(["ix://widget/e-1", "ix://widget/e-1"]),
        ] {
            assert!(refs(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_unlisted_status_is_refused_because_the_retained_code_checks() {
        // The other half of quoin#425. `Finding::kind` stays a String because
        // the renderer interpolates; this is checked, so it is closed.
        let mut argument = base();
        argument["status"] = serde_json::json!("archived");
        assert!(parse_assurance_argument(&argument).is_err());
    }
}
