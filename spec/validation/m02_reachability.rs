use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;

fn cells(line: &str) -> Vec<String> {
    line.trim().trim_matches('|').split('|').map(|s| s.trim().to_string()).collect()
}

fn operation(line: &str) -> Option<String> {
    line.split("operation:").nth(1)?.split(',').next().map(|s| s.trim().to_string())
}
fn events(line: &str) -> Option<String> {
    let tail = line.split("emitted_events:").nth(1)?;
    let value = tail.trim().trim_end_matches('}').trim();
    let inner = value.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() { Some(String::new()) } else { Some(inner.to_string()) }
}
fn event(line: &str) -> Option<String> {
    line.split("event:").nth(1)?.split(',').next().map(|s| s.trim().to_string())
}

fn main() {
    let path = "spec/machines/design-approval.md";
    let source = fs::read_to_string(path).expect("read M02");
    let mut states = HashSet::new();
    let mut edges: Vec<(String, String, String)> = Vec::new();
    let mut body_by_op: HashMap<String, (String, String)> = HashMap::new();
    let mut bindings: HashMap<String, (String, String)> = HashMap::new();
    let mut in_states = false;
    let mut in_transitions = false;
    let mut in_bindings = false;
    let mut frontmatter = true;
    let mut saw_frontmatter_delimiter = false;
    let mut contract: HashMap<String, (String, String, String)> = HashMap::new();

    for line in source.lines() {
        if line == "---" && frontmatter { if saw_frontmatter_delimiter { frontmatter = false; } else { saw_frontmatter_delimiter = true; } continue; }
        if frontmatter && line.contains("id: M02-T") {
            let id = line.split("id:").nth(1).unwrap().split(',').next().unwrap().trim().to_string();
            let op = operation(line).expect("operation in contract");
            let trigger = event(line).expect("event trigger in contract");
            let output = events(line).expect("emitted_events in contract");
            assert!(contract.insert(id.clone(), (op, trigger, output)).is_none(), "duplicate typed transition record {id}");
        }
        if line == "## States" { in_states = true; in_transitions = false; in_bindings = false; continue; }
        if line == "## Transitions" { in_states = false; in_transitions = true; in_bindings = false; continue; }
        if line == "## Output bindings" { in_states = false; in_transitions = false; in_bindings = true; continue; }
        if line.starts_with("## ") && line != "## States" && line != "## Transitions" && line != "## Output bindings" { in_states = false; in_transitions = false; in_bindings = false; }
        if !line.starts_with('|') { continue; }
        let c = cells(line);
        if c.len() < 2 || c[0].starts_with("---") || c[0] == "State" || c[0] == "From" || c[0] == "Transition" { continue; }
        if in_states { states.insert(c[0].clone()); }
        if in_transitions && c.len() == 5 {
            assert!(c[4].is_empty(), "legacy Emits cell must be empty for operation {}", c[2]);
            edges.push((c[0].clone(), c[1].clone(), c[2].clone()));
            assert!(body_by_op.insert(c[2].clone(), (c[0].clone(), c[1].clone())).is_none(), "duplicate body operation {}", c[2]);
        }
        if in_bindings && c.len() == 3 {
            let event = if c[2] == "—" { String::new() } else { c[2].clone() };
            assert!(bindings.insert(c[0].clone(), (c[1].clone(), event)).is_none(), "duplicate output binding {}", c[0]);
        }
    }
    let initial = "Draft".to_string();
    assert!(states.contains(&initial), "initial state missing");
    assert!(source.contains("type: consumes\n    target: ix://agent-ix/quoin/E018") && source.contains("type: consumes\n    target: ix://agent-ix/quoin/E019"), "M02 must consume canonical E018/E019 triggers");
    assert!(source.contains("outer record order and inner reference order") && source.contains("emits exactly one\ncanonical E018"), "approval evidence must preserve the M70 evidence order and emit one committed outcome");
    assert!(!source.contains("ordered(current_M70_plan.accepted_method_records.evidence_ref"), "do not reorder evidence by method projection");
    assert!(source.contains("E016.design_revision = current_specification_revision") && source.contains("current_M46_finding_disposition(finding.id).revision = revision"), "resume must bind submitted design and M46 dispositions to the original revision");
    let e018 = fs::read_to_string("spec/events/E018.md").expect("canonical E018");
    let e019 = fs::read_to_string("spec/events/E019.md").expect("canonical E019");
    assert!(e018.contains("acceptance_evidence") && e018.contains("revision") && !e018.contains("approval_plan_id"), "use canonical E018 payload inventory only");
    assert!(e019.contains("required_changes") && e019.contains("revision"), "use canonical E019 payload inventory");
    let mut ids_by_op = HashMap::new();
    for (id, (op, trigger, expected)) in &contract {
        assert!(source.contains(&format!("type: consumes\n    target: {trigger}")), "trigger must appear in M02's consumed-event inventory for {id}");
        let output_count = if expected.is_empty() { 0 } else { expected.split(',').count() };
        let expected_count = if id == "M02-T16" || id == "M02-T17" { 2 } else { output_count };
        assert!(output_count == expected_count && ((id == "M02-T16" || id == "M02-T17") || output_count <= 1), "invalid output cardinality for {id}");
        assert!(expected.is_empty() || expected.split(", ").all(|output| ["ix://agent-ix/quoin/E017", "ix://agent-ix/quoin/E018", "ix://agent-ix/quoin/E019", "ix://agent-ix/quoin/E020", "ix://agent-ix/quoin/M02-RetirementPrepared", "ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested"].contains(&output)), "M02 emitted an undeclared event or request for {id}");
        assert!(ids_by_op.insert(op.clone(), id.clone()).is_none(), "duplicate operation in contract {op}");
        assert!(body_by_op.contains_key(op), "contract operation absent in transition body: {op}");
        let (bound_op, output) = bindings.get(id).expect("missing output binding");
        assert_eq!(bound_op, op, "output binding operation mismatch for {id}");
        assert_eq!(output, expected, "body output binding differs from operating_contract for {id}");
    }
    assert_eq!(contract.len(), edges.len(), "contract/body transition count mismatch");
    assert_eq!(contract.len(), bindings.len(), "contract/output binding count mismatch");
    assert_eq!(contract.get("M02-T08"), Some(&("record_review".to_string(), "ix://agent-ix/ix-board/E191".to_string(), "ix://agent-ix/quoin/E017".to_string())), "T08 must project the M45 E191 receipt to one E017");
    assert_eq!(contract.get("M02-T10"), Some(&("request_changes".to_string(), "ix://agent-ix/ix-board/E192".to_string(), "ix://agent-ix/quoin/E019".to_string())), "T10 must derive E019 from M46 E192 source findings");
    assert_eq!(contract.get("M02-T11"), Some(&("resubmit_changes".to_string(), "ix://agent-ix/ix-board/E194".to_string(), String::new())), "T11 must consume M46 E194 and not republish it");
    assert_eq!(contract.get("M02-T12"), Some(&("approve".to_string(), "ix://agent-ix/quoin/M02-OwnerApprovalRequested".to_string(), "ix://agent-ix/quoin/E018".to_string())), "T12 must use the distinct owner request and emit E018 with the protected publish");
    assert_eq!(contract.get("M02-T13"), Some(&("refuse_approval".to_string(), "ix://agent-ix/quoin/M02-OwnerApprovalRequested".to_string(), String::new())), "T13 must use the distinct owner request and emit no approval");
    let retirement_request = "ix://agent-ix/quoin/M02-OwnerRetirementRequested";
    let prepared = "ix://agent-ix/quoin/M02-RetirementPrepared";
    assert_eq!(contract.get("M02-T16a"), Some(&("prepare_retirement_with_successor".to_string(), retirement_request.to_string(), prepared.to_string())), "T16a must durably prepare without publishing E020");
    assert_eq!(contract.get("M02-T17a"), Some(&("prepare_retirement_without_successor".to_string(), retirement_request.to_string(), prepared.to_string())), "T17a must durably prepare without publishing E020");
    let retirement_outputs = "ix://agent-ix/quoin/E020, ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested";
    assert_eq!(contract.get("M02-T16"), Some(&("retire_with_successor".to_string(), prepared.to_string(), retirement_outputs.to_string())), "T16 must atomically commit and emit E020 plus M04 route");
    assert_eq!(contract.get("M02-T17"), Some(&("retire_without_successor".to_string(), prepared.to_string(), retirement_outputs.to_string())), "T17 must atomically commit and emit E020 plus M04 route");
    assert!(!contract.contains_key("M02-T14"), "M14, not M02, owns E085 and review obligation creation");
    assert!(!source.contains("type: raises\n    target: ix://agent-ix/ix-board/E329"), "M02 must not emit E329 directly");
    assert!(source.contains("type: raises\n    target: ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested"), "M02 must route qualified E020 to the Board #456-supported M04 contract");
    assert!(!source.contains("type: consumes\n    target: ix://agent-ix/ix-board/E085"), "M14 owns E085; M02 must not consume it");
    assert!(source.contains("target: ix://agent-ix/ix-board/M04"), "M02 must retain the Board-owned M04 route as a dependency");
    for (id, heading) in [("M02-T16", "### retire_with_successor"), ("M02-T17", "### retire_without_successor")] {
        let body = source.split(heading).nth(1).expect("retirement operation").split("### ").next().expect("retirement operation body");
        assert!(body.contains("durable M02-RetirementPrepared receipt") && body.contains("Atomically commit") && body.contains("emit canonical E020 once") && body.contains("each exact currently Ready affected case") && body.contains("occurred_at` from the prepared receipt") && body.contains("original_cause` equal") && body.contains("`case`") && body.contains("`case_revision`") && body.contains("`governing_plan_revision`") && body.contains("Board PR\n#456"), "{id} must commit E020 and bind its exact per-case M04 route");
    }
    for (id, heading, arm) in [("M02-T16a", "### prepare_retirement_with_successor", "successor:SpecRef"), ("M02-T17a", "### prepare_retirement_without_successor", "withdrawn:Reason")] {
        let body = source.split(heading).nth(1).expect("retirement prepare operation").split("### ").next().expect("retirement prepare operation body");
        assert!(body.contains("immutable owner-retirement request") && body.contains("durable, machine-local `M02-RetirementPrepared` receipt") && body.contains(arm) && body.contains("separate receipt UUID") && body.contains("state Approved and emits no") && !body.contains("emit one canonical E020"), "{id} must prepare a durable noncanonical receipt while Approved");
    }
    let findings_answered = source.split("### FindingsAnswered").nth(1).expect("FindingsAnswered fence").split("### ").next().expect("FindingsAnswered body");
    assert!(findings_answered.contains("change_request_sender_id = current_M45_review.reviewer_id") && findings_answered.contains("change_request_review_id = current_M45_review.id") && findings_answered.contains("current_M45_review.specification_id = specification_id") && findings_answered.contains("current_M45_review.subject = specification_id + \"@\" + revision") && findings_answered.contains("current_M45_review.revision = revision") && findings_answered.contains("E019.revision = current_specification_revision") && findings_answered.contains("E019.required_changes = required_changes") && findings_answered.contains("current_M46_verification.source_event_id = E194.id"), "T11 must bind persisted E019, M45 scope and M46 E194 verification");
    assert!(source.contains("change_request_review_id`"), "T10 must persist the exact M45 review id");
    assert!(source.contains("set(current_M70_plan.required_methods) = set(current_M70_plan.current_evidence.required_method)") && source.contains("disposition = \"resolved\""), "M70 evidence must use pinned required_method/disposition fields and resolved entries");
    assert!(source.contains("current_M70_plan.subject_pins, required_method, producer_receipt"), "each accepted evidence reference must stay joined to its exact method record and plan pins");
    for (from, to, op) in &edges {
        assert!(states.contains(from), "unknown transition source {from}");
        assert!(states.contains(to), "unknown transition target {to}");
        assert!(contract.contains_key(ids_by_op.get(op).expect("operation absent in contract")), "body operation absent from contract: {op}");
    }
    let mut seen = HashSet::new();
    let mut queue = VecDeque::from([initial.clone()]);
    while let Some(state) = queue.pop_front() {
        if !seen.insert(state.clone()) { continue; }
        for (from, to, _) in &edges { if *from == state { queue.push_back(to.clone()); } }
    }
    assert_eq!(seen, states, "not every declared state is reachable from Draft");
    let terminals: HashSet<&str> = ["Approved", "Superseded", "Withdrawn"].into_iter().collect();
    for state in &states { if !terminals.contains(state.as_str()) { assert!(edges.iter().any(|(f,t,_)| f == state && t != state), "nonterminal state has no exit: {state}"); } }
    let e015 = fs::read_to_string("spec/events/E015.md").expect("E015 schema");
    let e016 = fs::read_to_string("spec/events/E016.md").expect("E016 schema");
    let e017 = fs::read_to_string("spec/events/E017.md").expect("E017 schema");
    let e020 = fs::read_to_string("spec/events/E020.md").expect("E020 schema");
    let e322 = fs::read_to_string("spec/events/E322.md").expect("E322 schema");
    let e331 = fs::read_to_string("spec/events/E331.md").expect("E331 schema");
    let approval_request = fs::read_to_string("spec/events/M02-OwnerApprovalRequested.md").expect("owner approval request schema");
    let retirement_request = fs::read_to_string("spec/events/M02-OwnerRetirementRequested.md").expect("owner retirement request schema");
    let retirement_prepared = fs::read_to_string("spec/events/M02-RetirementPrepared.md").expect("durable retirement preparation schema");
    assert!(e015.contains("\"required\": [\"occurred_at\", \"specification\", \"revision\", \"requirements\"]") && !e015.contains("validation_receipt_id"), "E015 must use only its FR-1546 wire roster and require requirements");
    assert!(e016.contains("\"machines\", \"contracts\"]") && e016.contains("SpecRevision logical value") && e016.contains("MachineId logical value") && e016.contains("SpecRef logical value"), "E016 must require both typed arrays and SpecRevision");
    assert!(e017.contains("\"methods\", \"findings\"]") && e017.contains("\"findings\": { \"type\": \"array\""), "E017 must require typed method and finding arrays");
    assert!(e020.contains("successor") && e020.contains("SpecRef logical value") && e020.contains("withdrawn") && e020.contains("Reason logical value") && e020.contains("\"oneOf\""), "E020 must implement the exclusive typed choice");
    assert!(e322.contains("\"specification_revision\", \"designer\"]") && e322.contains("SpecRevision logical value") && e322.contains("Principal logical value") && e322.contains("\"additionalProperties\": false"), "E322 must be closed to the FR-1546 logical codecs");
    assert!(e331.contains("\"revision\", \"reason\"]") && e331.contains("SpecRevision logical value") && e331.contains("Reason logical value") && e331.contains("\"additionalProperties\": false"), "E331 must be closed to the FR-1546 logical codecs");
    assert!(approval_request.contains("idempotent command") && approval_request.contains("owner_approval_request_id") && approval_request.contains("specification_revision") && approval_request.contains("\"additionalProperties\": false"), "owner approval must have a distinct typed idempotent request trigger");
    assert!(retirement_request.contains("idempotent command") && retirement_request.contains("owner_retirement_request_id") && retirement_request.contains("\"oneOf\"") && retirement_request.contains("\"additionalProperties\": false"), "owner retirement must have a distinct typed idempotent request trigger");
    assert!(retirement_prepared.contains("retirement_receipt_id") && retirement_prepared.contains("retirement_event_identity") && retirement_prepared.contains("\"issuer\": { \"const\": \"ix://agent-ix/quoin\" }") && retirement_prepared.contains("\"event_id\": { \"type\": \"string\", \"format\": \"uuid\" }"), "prepared receipt must bind a distinct durable id and issuer-qualified event identity");
    let review_guard = source.split("### ReviewIsIndependentAndCurrent").nth(1).expect("review guard").split("### ").next().expect("review guard body");
    assert!(review_guard.contains("current_M45_review.original_event_id = E191.id") && review_guard.contains("current_M45_review.revision = revision") && !review_guard.contains("E017"), "T08 must validate the M45 E191 source before constructing its outgoing E017");
    let finding_guard = source.split("### QualifiedM45M46SourceFindings").nth(1).expect("source finding guard").split("### ").next().expect("source finding guard body");
    assert!(finding_guard.contains("current_M45_review.original_event_id = E191.id") && finding_guard.contains("current_M46_original_findings.source_event_id = E192.id") && finding_guard.contains("current_M46_original_findings.blocking_findings") && !finding_guard.contains("E019."), "T10 must require original M45/M46 facts, not outgoing E019");
    let approval_request_guard = source.split("### OwnerApprovalRequestIsCurrent").nth(1).expect("owner approval request guard").split("### ").next().expect("owner approval request guard body");
    assert!(approval_request_guard.contains("M02-OwnerApprovalRequested.owner_approval_request_id") && approval_request_guard.contains("M02-OwnerApprovalRequested.specification_revision") && approval_request_guard.contains("immutable_owner_approval_request.status = \"open\""), "T12/T13 must bind the same immutable typed owner request");
    let approval_body = source.split("### approve").nth(1).expect("approve operation").split("### ").next().expect("approve operation body");
    assert!(approval_body.contains("same owner request reads the already committed E018") && approval_body.contains("without another provider write or event") && approval_body.contains("Conflicting reuse"), "T12 must make owner request replay idempotent around the single E018 outcome");
    let approval_evidence_inventory = source.split("- clause: ApprovalEvidenceAccepted").nth(1).expect("approval evidence inventory").split("on_unknown:").next().expect("approval evidence inventory body");
    assert!(!approval_evidence_inventory.contains("M76-qualification-run") && source.contains("qualification_disposition.status = \"required\"") && source.contains("qualification_disposition.status = \"not_required\""), "M76 evidence must be required only for M70's required-method disposition");
    for (id, guard_name, arm) in [("M02-T16", "RetirementHasSuccessor", "E020.disposition.successor"), ("M02-T17", "RetirementHasNoSuccessor", "E020.disposition.withdrawn")] {
        let guard = source.split(&format!("### {guard_name}")).nth(1).expect("retirement branch guard").split("### ").next().expect("retirement branch guard body");
        assert!(guard.contains("M02-RetirementPrepared.owner_retirement_request_id = M02-OwnerRetirementRequested.owner_retirement_request_id") && guard.contains("retirement_receipt_id !=") && guard.contains("retirement_event_identity.event_id !=") && guard.contains(&arm.replace("E020.disposition", "M02-RetirementPrepared.disposition")) && guard.contains("RetirementReassessmentRouteQualified") && !guard.contains("E020."), "{id} must guard from the prepared receipt before emitting E020");
    }
    for (id, guard_name, arm) in [("M02-T16a", "OwnerRetirementRequestWithSuccessor", "successor"), ("M02-T17a", "OwnerRetirementRequestWithoutSuccessor", "withdrawn")] {
        let guard = source.split(&format!("### {guard_name}")).nth(1).expect("owner request branch guard").split("### ").next().expect("owner request branch guard body");
        assert!(guard.contains("M02-OwnerRetirementRequested.owner_retirement_request_id") && guard.contains("M02-OwnerRetirementRequested.disposition") && guard.contains(arm), "{id} must bind its own owner-request choice before E020");
    }
    let route_guard = source.split("### RetirementReassessmentRouteQualified").nth(1).expect("exact M04 route guard").split("### ").next().expect("route guard body");
    assert!(route_guard.contains("current_affected_ready_cases.is_complete = true") && route_guard.contains("case.phase = \"Ready\"") && route_guard.contains("case.governing_plan_revision != \"\"") && route_guard.contains("request.case = case.case") && route_guard.contains("request.case_revision = case.case_revision") && route_guard.contains("request.governing_plan_revision = case.governing_plan_revision") && route_guard.contains("request.original_cause.issuer = M02-RetirementPrepared.retirement_event_identity.issuer") && route_guard.contains("request.original_cause.event_id = M02-RetirementPrepared.retirement_event_identity.event_id") && route_guard.contains("request.occurred_at = M02-RetirementPrepared.occurred_at") && !route_guard.contains("E020."), "M04 route must bind complete Ready case scope and prepared issuer-qualified E020 identity");
    assert!(source.contains("authority: ix://agent-ix/ix-board/M46") && !finding_guard.contains("dev-team/finding-disposition"), "M46 finding and verification receipts are Board-owned evidence");
    assert!(source.contains("current_M70_current_use_readback.authorizes_current_use = true") && source.contains("not qualification_method_required(current_M70_plan.required_methods)") && source.contains("concatenation of each current M70 evidence record's `evidence_references`") && source.contains("Historical accepted E283 or an earlier") && source.contains("M76 run alone does not authorize current approval"), "M70-owned current-use readback must qualify later adverse evidence and conditional M76 with ordered output evidence");
    assert!(!source.contains("includes_all_applicable_E282") && !source.contains("E282.qualification_run.result"), "M02 must use M70's owner readback, not a noncanonical E282 adverse-cut field");
    assert!(source.contains("type: consumes\n    target: ix://agent-ix/quoin/M02-RetirementPrepared") && source.contains("type: raises\n    target: ix://agent-ix/quoin/E020"), "M02 must prepare locally and emit E020 only during terminal retirement");
    assert!(source.contains("E085 remains an M14 clock") && source.contains("unset parameter; no deadline is invented"), "M14 owns the review clock and M02 does not invent its duration");
    assert!(source.contains("current_M70_preapproval_withdrawal_readback.source_event_id = E331.id") && source.contains("current_M70_preapproval_withdrawal_readback.lookup_complete = true") && source.contains("current_M70_preapproval_withdrawal_readback.disposition = \"no_matching_live_plan\"") && source.contains("settlement_owner = \"M70\"") && source.contains("settlement_boundary = \"first_candidate\"") && source.contains("current M70 contract does not define that ingress"), "M70 readback must support complete no-match lookup and explicitly identify the matched-plan contract gap");
    let withdrawal_inventory = source.split("- clause: M70PreapprovalWithdrawalIngress").nth(1).expect("M70 withdrawal guard inventory").split("on_unknown:").next().expect("M70 withdrawal evidence list");
    assert!(!withdrawal_inventory.contains("M70-plan") && source.contains("matched_plan.specification_id = specification_id") && source.contains("matched_plan.revision = revision"), "no-match M70 lookup must not require a plan record and matched plan scope must be exact");
    println!("M02 validation PASS: {} states, {} joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, M45/M46 source direction, distinct owner request triggers, exact E020-to-M04 branch routes, schema codecs, M70/M76 readback and E331/M14 ownership checked", states.len(), edges.len());
}
