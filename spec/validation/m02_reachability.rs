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
    assert!(source.contains("E016.design_revision = current_specification_revision") && source.contains("current_finding_disposition(finding.id).revision = revision"), "resume must bind submitted design and current dispositions to the original revision");
    let e018 = fs::read_to_string("spec/events/E018.md").expect("canonical E018");
    let e019 = fs::read_to_string("spec/events/E019.md").expect("canonical E019");
    assert!(e018.contains("acceptance_evidence") && e018.contains("revision") && !e018.contains("approval_plan_id"), "use canonical E018 payload inventory only");
    assert!(e019.contains("required_changes") && e019.contains("revision"), "use canonical E019 payload inventory");
    let mut ids_by_op = HashMap::new();
    for (id, (op, trigger, expected)) in &contract {
        assert!(source.contains(&format!("type: consumes\n    target: {trigger}")), "trigger must appear in M02's consumed-event inventory for {id}");
        let output_count = if expected.is_empty() { 0 } else { expected.split(',').count() };
        assert!(output_count <= 1, "invalid output cardinality for {id}");
        assert!(expected.is_empty() || ["ix://agent-ix/quoin/E018", "ix://agent-ix/quoin/E019", "ix://agent-ix/quoin/E020"].contains(&expected.as_str()), "M02 may publish only its own E018/E019/E020 outcomes for {id}");
        assert!(ids_by_op.insert(op.clone(), id.clone()).is_none(), "duplicate operation in contract {op}");
        assert!(body_by_op.contains_key(op), "contract operation absent in transition body: {op}");
        let (bound_op, output) = bindings.get(id).expect("missing output binding");
        assert_eq!(bound_op, op, "output binding operation mismatch for {id}");
        assert_eq!(output, expected, "body output binding differs from operating_contract for {id}");
    }
    assert_eq!(contract.len(), edges.len(), "contract/body transition count mismatch");
    assert_eq!(contract.len(), bindings.len(), "contract/output binding count mismatch");
    assert_eq!(contract.get("M02-T10"), Some(&("request_changes".to_string(), "ix://agent-ix/quoin/E017".to_string(), "ix://agent-ix/quoin/E019".to_string())), "T10 must turn qualified original findings into the sole M02 changes-request outcome");
    assert_eq!(contract.get("M02-T12"), Some(&("approve".to_string(), "ix://agent-ix/quoin/E017".to_string(), "ix://agent-ix/quoin/E018".to_string())), "T12 must emit E018 with the protected publish, while replay is a no-op");
    assert_eq!(contract.get("M02-T16"), Some(&("retire_with_successor".to_string(), "ix://agent-ix/quoin/E020".to_string(), "ix://agent-ix/quoin/E020".to_string())), "T16 must preserve its Quoin E020 retirement receipt");
    assert_eq!(contract.get("M02-T17"), Some(&("retire_without_successor".to_string(), "ix://agent-ix/quoin/E020".to_string(), "ix://agent-ix/quoin/E020".to_string())), "T17 must preserve its Quoin E020 retirement receipt");
    assert!(!contract.contains_key("M02-T14"), "M14, not M02, owns E085 and review obligation creation");
    assert!(!source.contains("type: raises\n    target: ix://agent-ix/ix-board/E329"), "M02 must not emit E329 directly");
    assert!(!source.contains("type: raises\n    target: ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested"), "M02 must not claim an undeclared Board M04 ingress");
    assert!(!source.contains("type: consumes\n    target: ix://agent-ix/ix-board/E085"), "M14 owns E085; M02 must not consume it");
    assert!(source.contains("target: ix://agent-ix/ix-board/M04"), "M02 must retain the Board-owned M04 route as a dependency");
    for (id, heading) in [("M02-T16", "### retire_with_successor"), ("M02-T17", "### retire_without_successor")] {
        let body = source.split(heading).nth(1).expect("retirement operation").split("### ").next().expect("retirement operation body");
        assert!(body.contains("original E020 event identity as the cause") && body.contains("affected Board case") && body.contains("case_revision") && body.contains("governing_plan_revision") && body.contains("not declared") && body.contains("does not issue a readiness request or E329"), "{id} must retain E020 cause and exact case scope as a blocked Board-owned route");
    }
    let findings_answered = source.split("### FindingsAnswered").nth(1).expect("FindingsAnswered fence").split("### ").next().expect("FindingsAnswered body");
    assert!(findings_answered.contains("change_request_sender_id = current_M45_review.reviewer_id") && findings_answered.contains("change_request_review_id = current_M45_review.id") && findings_answered.contains("current_M45_review.specification_id = specification_id") && findings_answered.contains("current_M45_review.subject = specification_id + \"@\" + revision") && findings_answered.contains("current_M45_review.revision = revision") && findings_answered.contains("E019.revision = current_specification_revision") && findings_answered.contains("E019.required_changes = required_changes"), "T11 must bind sender, exact persisted E019 and M45 review scope");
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
    assert!(e015.contains("\"required\": [\"occurred_at\", \"specification\", \"revision\", \"requirements\"]") && !e015.contains("validation_receipt_id"), "E015 must use only its FR-1546 wire roster and require requirements");
    assert!(e016.contains("\"machines\", \"contracts\"]") && e016.contains("SpecRevision logical value") && e016.contains("MachineId logical value") && e016.contains("SpecRef logical value"), "E016 must require both typed arrays and SpecRevision");
    assert!(e017.contains("\"methods\", \"findings\"]") && e017.contains("\"findings\": { \"type\": \"array\""), "E017 must require typed method and finding arrays");
    assert!(e020.contains("successor") && e020.contains("SpecRef logical value") && e020.contains("withdrawn") && e020.contains("Reason logical value") && e020.contains("\"oneOf\""), "E020 must implement the exclusive typed choice");
    assert!(e322.contains("\"specification_revision\", \"designer\"]") && e322.contains("SpecRevision logical value") && e322.contains("Principal logical value") && e322.contains("\"additionalProperties\": false"), "E322 must be closed to the FR-1546 logical codecs");
    assert!(e331.contains("\"revision\", \"reason\"]") && e331.contains("SpecRevision logical value") && e331.contains("Reason logical value") && e331.contains("\"additionalProperties\": false"), "E331 must be closed to the FR-1546 logical codecs");
    assert!(source.contains("latest_applicable_M76_run") && source.contains("includes_all_applicable_E282") && source.contains("applicable_E282") && source.contains("qualification_method_required(current_M70_plan.required_methods)") && source.contains("concatenation of each current M70 evidence record's `evidence_references`") && source.contains("Historical accepted E283 or an earlier") && source.contains("passing M76 run alone does not authorize current approval"), "current M70/M76 use cut must include later applicable adverse evidence, conditional qualification and ordered output evidence");
    assert!(source.contains("E085 remains an M14 clock") && source.contains("unset parameter; no deadline is invented"), "M14 owns the review clock and M02 does not invent its duration");
    assert!(source.contains("matching an open M70 plan") && source.contains("M70 owns that settlement") && source.contains("this is not E020"), "matching E331 is M70 pre-approval settlement readback");
    println!("M02 validation PASS: {} states, {} joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, exact event direction and cardinality, blocked E020 cause/case scope, schema codecs, current M70/M76 cut and E331/M14 ownership checked", states.len(), edges.len());
}
