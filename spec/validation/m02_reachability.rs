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
    assert!(!source.contains("type: raises\n    target: ix://agent-ix/quoin/E018") && !source.contains("type: raises\n    target: ix://agent-ix/quoin/E019"), "M02 must not republish canonical E018/E019 input outcomes");
    assert!(source.contains("E018.acceptance_evidence = ordered_concat(current_M70_plan.current_evidence.evidence_references)"), "approval evidence must preserve ordered evidence references");
    assert!(!source.contains("ordered(current_M70_plan.accepted_method_records.evidence_ref"), "do not reorder evidence by method projection");
    assert!(source.contains("E016.design_revision = revision") && source.contains("current_finding_disposition(finding.id).revision = revision"), "resume must bind submitted design and current dispositions to the original revision");
    let e018 = fs::read_to_string("spec/events/E018.md").expect("canonical E018");
    let e019 = fs::read_to_string("spec/events/E019.md").expect("canonical E019");
    assert!(e018.contains("acceptance_evidence") && e018.contains("revision") && !e018.contains("approval_plan_id"), "use canonical E018 payload inventory only");
    assert!(e019.contains("required_changes") && e019.contains("revision"), "use canonical E019 payload inventory");
    let mut ids_by_op = HashMap::new();
    for (id, (op, trigger, expected)) in &contract {
        assert!(source.contains(&format!("type: consumes\n    target: {trigger}")), "trigger must appear in M02's consumed-event inventory for {id}");
        let output_count = if expected.is_empty() { 0 } else { expected.split(',').count() };
        assert!(output_count <= if id == "M02-T10" { 2 } else { 1 }, "invalid output cardinality for {id}");
        assert!(ids_by_op.insert(op.clone(), id.clone()).is_none(), "duplicate operation in contract {op}");
        assert!(body_by_op.contains_key(op), "contract operation absent in transition body: {op}");
        let (bound_op, output) = bindings.get(id).expect("missing output binding");
        assert_eq!(bound_op, op, "output binding operation mismatch for {id}");
        assert_eq!(output, expected, "body output binding differs from operating_contract for {id}");
    }
    assert_eq!(contract.len(), edges.len(), "contract/body transition count mismatch");
    assert_eq!(contract.len(), bindings.len(), "contract/output binding count mismatch");
    assert_eq!(contract.get("M02-T10"), Some(&("request_changes".to_string(), "ix://agent-ix/quoin/E019".to_string(), "ix://agent-ix/ix-board/E192".to_string())), "T10 must consume E019 and publish only E192");
    assert_eq!(contract.get("M02-T12"), Some(&("approve".to_string(), "ix://agent-ix/quoin/E018".to_string(), String::new())), "T12 must consume E018 without publishing a duplicate event");
    let reassessment = "ix://agent-ix/ix-board/M04-ReadinessEvaluationRequested";
    assert_eq!(contract.get("M02-T16"), Some(&("retire_with_successor".to_string(), "ix://agent-ix/quoin/E020".to_string(), reassessment.to_string())), "T16 must retain E020 and route reassessment through M04");
    assert_eq!(contract.get("M02-T17"), Some(&("retire_without_successor".to_string(), "ix://agent-ix/quoin/E020".to_string(), reassessment.to_string())), "T17 must retain E020 and route reassessment through M04");
    assert!(!source.contains("type: raises\n    target: ix://agent-ix/ix-board/E329"), "M02 must not emit E329 directly");
    assert!(source.contains("original_cause` to the issuer-qualified E020") && source.contains("case_revision") && source.contains("governing_plan_revision"), "M04 reassessment request must preserve E020 cause and exact case/plan revisions");
    let findings_answered = source.split("### FindingsAnswered").nth(1).expect("FindingsAnswered fence").split("### ").next().expect("FindingsAnswered body");
    assert!(findings_answered.contains("change_request_sender_id = current_M45_review.reviewer_id") && findings_answered.contains("change_request_review_id = current_M45_review.id") && findings_answered.contains("current_M45_review.specification_id = specification_id") && findings_answered.contains("current_M45_review.subject = specification_id + \"@\" + revision") && findings_answered.contains("current_M45_review.revision = revision"), "T11 must bind sender and exact persisted M45 review scope");
    assert!(source.contains("change_request_review_id`"), "T10 must persist the exact M45 review id");
    assert!(source.contains("set(current_M70_plan.required_methods) = set(current_M70_plan.current_evidence.required_method)") && source.contains("disposition = \"resolved\""), "M70 evidence must use pinned required_method/disposition fields and resolved entries");
    assert!(source.contains("current_M70_plan.source_revision, required_method, producer_receipt"), "each accepted evidence reference must stay joined to its exact method record");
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
    println!("M02 validation PASS: {} states, {} joined contract/body/output bindings, all reachable from Draft, all nonterminal states have exits, every legacy Emits cell empty, canonical input/no-duplicate outputs, E020-to-M04 route, evidence order/resume scope and per-transition output cardinality checked", states.len(), edges.len());
}
