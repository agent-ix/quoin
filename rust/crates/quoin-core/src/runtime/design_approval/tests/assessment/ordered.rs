// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Ordered M70 qualification evidence at protected M02 publication.
use super::*;
use crate::ops::assurance_depth::tests::method;
use crate::ops::assurance_depth::tests::{attach, evaluation, local};
use crate::runtime::assurance_depth::{
    Outcome,
    tests::{index, qualifying},
};
use ix_trace_rs::trace;
use serde_json::json;

#[trace("FR-311-AC-3", "FR-312-AC-4")]
#[test]
#[ignore = "requires an explicit compatible signature-verify executable"]
fn tc_m70_ordered_qualification_guards_m02_publish_and_replay() {
    for allow in [false, true] {
        publish_after_read(allow);
    }
}
fn publish_after_read(allow: bool) {
    let fixture = Fixture::new();
    let declaration = fixture.specify();
    fixture.submit_and_review(&declaration);
    let mut cut = original(&fixture, &declaration);
    let lab = Lab::new(&cut);
    let mut writer = lab.writer();
    writer.design_enrollment = Some(&fixture.enrollment);

    let methods = vec![method("qualification-a"), method("qualification-b")];
    cut.policy.as_mut().unwrap().mandatory.clone_from(&methods);
    cut.current.agreement = Some((c("record"), methods));
    lab.submit(&writer, &cut, 0, "M70-T01");
    choose(&lab, &writer, &mut cut);
    agreement(&lab, &writer, &mut cut);

    local(&mut cut, "E282", 60, Actor::EvidenceProducer);
    let first = qualifying(&cut, "qualification-a", 71, Outcome::Passed);
    attach(&mut cut, first.clone(), "accepted");
    lab.submit(&writer, &cut, 3, "M70-T09-Agreed");

    cut.current.receipts = Some(vec![first.clone()]);
    local(&mut cut, "E282", 62, Actor::EvidenceProducer);
    let mut second = qualifying(&cut, "qualification-b", 73, Outcome::Passed);
    second.references = vec![object(&json!({"id":"third"}))];
    attach(&mut cut, second.clone(), "accepted");
    lab.submit(&writer, &cut, 4, "M70-T08-Gathering");

    cut.current.receipts = Some(vec![first.clone(), second.clone()]);
    cut.current.latest = Some(vec![index(&first), index(&second)]);
    local(
        &mut cut,
        "M70-DecisionEvaluation",
        64,
        Actor::AssessmentDecider,
    );
    evaluation(&mut cut, "accepted");
    lab.submit(&writer, &cut, 5, "M70-T15");

    assert_eq!(
        lab.call(&writer, "assurance_depth.current", &cut, 6)
            .unwrap()["verdict"],
        "allowed"
    );
    let failed = qualifying(&cut, "qualification-a", 75, Outcome::Failed);
    let mut changed = cut.clone();
    changed.current.latest = Some(vec![index(&failed)]);
    changed.current.findings = None;
    let join = Joined {
        lab: &lab,
        writer: &writer,
        fixture: &fixture,
        cut: if allow { &cut } else { &changed },
    };
    let request = fixture.approval_request();
    let result = join.dispatch("design_approval.submit", &request);
    if !allow {
        assert_eq!(result["decision"]["row"], "M02-T13", "{result}");
        assert_eq!(result["decision"]["emitted_events"], json!([]));
        assert_eq!(result["published_events"], 0);
        assert_eq!(
            result["decision"]["owner_proof"]["approval"]["adverse"][0]["original"],
            json!(failed.qualification.unwrap().recorded)
        );
        return;
    }
    assert_eq!(result["decision"]["row"], "M02-T12", "{result}");
    let issued = &result["decision"]["emitted_events"][0]["event"];
    assert_eq!(issued["event_kind"], "E018");
    assert_eq!(
        issued["payload"]["acceptance_evidence"],
        json!([{"id":"first"},{"id":"second"},{"id":"third"}])
    );
    assert_eq!(
        lab.call(&writer, "assurance_depth.current", &changed, 6)
            .unwrap()["verdict"],
        "denied"
    );
    let replay = Joined {
        cut: &changed,
        ..join
    }
    .dispatch("design_approval.submit", &request);
    assert_eq!(replay["decision"], result["decision"]);
    assert_eq!(replay["published_events"], 0);
}
