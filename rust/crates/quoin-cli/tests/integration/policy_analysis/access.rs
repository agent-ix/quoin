// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin policy-analysis access` on a turbine that a supplier may only read.
//!
//! The four result files are unchanged output of the real analyzer, made and
//! checked by `kept_run`; see the README beside them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_core::entitlement_snapshots::{DRIFT_REPORT_SCHEMA, EXPORT_SCHEMA};
use quoin_core::policy_access::POLICY_ACCESS_SCHEMA;
use quoin_jsonschema::SchemaValidator;
use serde_json::{Value, json};

use super::{copy_tree, fixtures, stderr};
use crate::access_modules::{self, Family};

const QUESTION: &str = "never-permits:ROLE-supplier:dispatch:T7";
const T7: &str = "ix://example/wind-facility/T7";
const VENDOR: &str = "ix://example/wind-access/VENDOR";
const SECOND: &str = "ix://example/wind-access/SECOND";
const BEFORE: &str = "2026-12-21T10:00:00Z";
const NOW: &str = "2026-12-21T12:00:00Z";
const RECORDED: &str = "2026-12-21T09:30:00Z";
const LATER: &str = "2026-12-21T11:30:00Z";
const POLICY: &str = "facility/policies/turbine.cedar";
const RECORD: &str = "facility/spec/POLICY-turbine.md";
const SUPPLIER: &str = "facility/spec/ROLE-supplier.md";
const ASSIGNMENT: &str = "access/spec/ASSIGN-supplier.md";
const DIRECTORY: &str = "exports/directory-09.json";
const DATABASE: &str = "exports/database-09.json";
const LATER_DATABASE: &str = "exports/database-11.json";

/// A request directory with the records, the exports, the generated questions
/// and the recorded runs.
pub(super) struct Wind {
    scratch: tempfile::TempDir,
    request: Value,
}

fn result(name: &str) -> Value {
    let path = fixtures().join(format!("../policy-access/results/{name}.json"));
    serde_json::from_slice(&fs::read(path).expect("a result fixture")).expect("result JSON")
}

/// The path declarations of the access tests, with the record contracts that
/// the questions need.
fn modules(scratch: &Path) {
    let contracted = [
        "authorization_policy",
        "role",
        "permission",
        "asset",
        "data_classification",
    ];
    let staged = access_modules::staged(
        &scratch.join("paths"),
        &[Family {
            package: "agent-ix/spec-objects-governance",
            name: "inventory_distinction",
            verb: "distinguished_from",
            from: &["governed_asset"],
            to: &["governed_asset"],
        }],
    );
    copy_tree(&fixtures().join("modules"), &scratch.join("modules"));
    for root in staged {
        let text = fs::read_to_string(root.join("manifest.yaml")).expect("path manifest");
        let mut manifest: Value = serde_json::from_str(&text).expect("path manifest JSON");
        let name = root.file_name().expect("module name");
        let target = scratch.join("modules").join(name);
        let text = if target.exists() {
            let contracts =
                fs::read_to_string(target.join("manifest.yaml")).expect("contract manifest");
            format!("{contracts}\ntraceability: {}\n", manifest["traceability"])
        } else {
            fs::create_dir_all(&target).expect("module directory");
            manifest["object_types"]
                .as_array_mut()
                .expect("object types")
                .retain(|kind| !contracted.iter().any(|other| kind["name"] == *other));
            manifest["semantic"]["exports"]
                .as_array_mut()
                .expect("exports")
                .retain(|kind| !contracted.iter().any(|other| kind == other));
            manifest.to_string()
        };
        fs::write(target.join("manifest.yaml"), text).expect("module manifest");
    }
}

fn request() -> Value {
    let member = |name| {
        json!({
            "snapshot": {
                "repo": format!("example/wind-{name}"),
                "revision": "release-1", "coverage": "complete"
            },
            "observation": {
                "observed_at": "2026-12-21T09:00:00Z", "fresh_until": "2026-12-22T00:00:00Z"
            },
            "root": name
        })
    };
    json!({
        "scope": "north-reach", "as_of": NOW, "known_at": NOW,
        "limits": { "max_depth": 12, "max_paths": 128, "max_work": 10000 },
        "sources": [
            { "source_authority": "wind-directory", "source_kind": "directory" },
            { "source_authority": "wind-database", "source_kind": "database" }
        ],
        "exports": [DIRECTORY, DATABASE],
        "approved_members": [member("facility"), member("access")],
        "previous": { "as_of": BEFORE, "known_at": BEFORE },
        "policy_record": "ix://example/wind-facility/POLICY-turbine",
        "watched": ["personal"],
        "question_set": "facility/questions",
        "evidence": "facility",
        "analysis": { "suite": "SUITE-AUTHZ", "timestamp": RECORDED },
        "comparison": { "suite": "SUITE-CHANGE", "timestamp": RECORDED },
        "deployed": {
            "file": "now.cedar", "source": "turbine gateway",
            "observed_at": "2026-12-21T11:55:00Z", "fresh_until": "2026-12-22T00:00:00Z"
        },
        "previously_deployed": {
            "file": "before.cedar", "source": "turbine gateway",
            "observed_at": "2026-12-21T09:55:00Z", "fresh_until": "2026-12-22T00:00:00Z"
        }
    })
}

impl Wind {
    /// The read-only policy with its questions, and no recorded run.
    pub(super) fn unrecorded() -> Self {
        let scratch = tempfile::tempdir().expect("scratch directory");
        modules(scratch.path());
        let wind = Self {
            scratch,
            request: request(),
        };
        copy_tree(&fixtures().join("../policy-access"), &wind.path(""));
        fs::create_dir(wind.path("criteria")).expect("criteria module");
        fs::copy(
            fixtures().join("criteria-module.yaml"),
            wind.path("criteria/manifest.yaml"),
        )
        .expect("criteria module");
        fs::create_dir(wind.path("facility/.git")).expect("git directory");
        crate::suite_registry::declare_suites(
            &wind.path("facility"),
            &[
                "SUITE-AUTHZ",
                "SUITE-CHANGE",
                "SUITE-ANALYSIS",
                "SUITE-COMPARISON",
            ],
        );
        // The registry is a corpus document: without frontmatter it is a lost record.
        let registry = "facility/spec/evidence/suites.md";
        let table = fs::read_to_string(wind.path(registry)).expect("suite registry");
        wind.write(
            registry,
            &format!("---\nid: SR-001\ntype: SuiteRegistry\ntitle: Suites\n---\n\n{table}"),
        );
        wind.write(
            "facility/.git/config",
            "[remote \"origin\"]\n\turl = https://github.com/example/wind-facility.git\n",
        );
        wind.generate();
        wind
    }

    /// The read-only policy, answered, compared and deployed at both points.
    fn new() -> Self {
        let wind = Self::unrecorded();
        for text in ["now.cedar", "before.cedar"] {
            fs::copy(wind.path(POLICY), wind.path(text)).expect("deployed policy");
        }
        // An earlier run of the suite, with the opposite answer, is not read.
        wind.record("SUITE-AUTHZ", "2026-12-21T09:00:00Z", &result("widened"));
        wind.record("SUITE-AUTHZ", RECORDED, &result("read-only"));
        wind.record("SUITE-CHANGE", RECORDED, &result("unchanged"));
        wind
    }

    fn copy(&self) -> Self {
        let scratch = tempfile::tempdir().expect("scratch directory");
        copy_tree(self.scratch.path(), scratch.path());
        Self {
            scratch,
            request: self.request.clone(),
        }
    }

    /// A path of the request directory.
    pub(super) fn path(&self, path: &str) -> PathBuf {
        self.scratch.path().join("request").join(path)
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.path(path), text).expect("fixture file");
    }

    fn edit(&self, path: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.path(path)).expect("fixture file");
        assert!(text.contains(from), "{path} has no {from:?}");
        self.write(path, &text.replace(from, to));
    }

    /// Set one field of an export.
    fn set(&self, path: &str, field: &str, value: Value) {
        let text = fs::read(self.path(path)).expect("export");
        let mut export: Value = serde_json::from_slice(&text).expect("export JSON");
        export[field] = value;
        self.write(path, &export.to_string());
    }

    /// Let the policy record map a second role, which has no grant.
    fn map_visitor(&self) {
        self.write(
            "facility/spec/ROLE-visitor.md",
            "---\nid: ROLE-visitor\ntitle: Visitor\ntype: role\nobject: role\n---\n",
        );
        self.edit(
            RECORD,
            "  roles:\n",
            "  roles:\n    ROLE-visitor: Wind::Role::\"visitor\"\n",
        );
    }

    fn quoin(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        let home = self.scratch.path();
        command
            .current_dir(self.path("facility"))
            .env("HOME", home)
            .env("IX_HOME", home)
            .env("IX_FILAMENT_MODULES_PATH", home.join("modules"))
            .env_remove("IX_SCHEMA_PATH")
            .env_remove("QUOIN_MODULE_PATHS");
        command
    }

    /// Generate the question set from the records as they are.
    pub(super) fn generate(&self) {
        let questions = self.path("facility/questions");
        if questions.exists() {
            fs::remove_dir_all(questions).expect("the old question set");
        }
        let output = self
            .quoin()
            .args(["policy-analysis", "generate", "--watch", "personal"])
            .args(["--policy-record", "spec/POLICY-turbine.md"])
            .args(["--output-dir", "questions"])
            .output()
            .expect("quoin runs");
        assert!(output.status.success(), "{}", stderr(&output));
    }

    fn record(&self, suite: &str, timestamp: &str, result: &Value) {
        self.write("result.json", &result.to_string());
        let output = self
            .quoin()
            .args(["evidence", "record", "--module", "../criteria", "--json"])
            .args(["--suite", suite, "--timestamp", timestamp])
            .args(["--tool", "cedar 4.14.1", "--adapter", "cedar-analysis"])
            .args(["--results", "../result.json"])
            .output()
            .expect("quoin runs");
        let recorded = self.companion(suite, timestamp).exists();
        assert!(recorded, "{}", stderr(&output));
    }

    fn companion(&self, suite: &str, timestamp: &str) -> PathBuf {
        let name = timestamp.replace(':', "~3A");
        self.path("facility/spec/evidence/analysis-reports")
            .join(suite)
            .join(format!("{name}.json"))
    }

    /// Record this result in its own suite and name it in the request.
    fn answer(&mut self, field: &str, result: &Value) {
        let suite = format!("SUITE-{}", field.to_uppercase());
        self.record(&suite, RECORDED, result);
        self.request[field] = json!({ "suite": suite, "timestamp": RECORDED });
    }

    fn run(&self, command: &[&str], request: &Value) -> Output {
        self.write("request.json", &request.to_string());
        self.quoin()
            .args(command)
            .args(["--request", "../request.json"])
            .args(["--module", "../../modules/spec-objects-governance"])
            .args(["--module", "../../modules/spec-objects-security"])
            .output()
            .expect("quoin runs")
    }

    /// The report, checked against its published schema.
    fn report(&self) -> Value {
        let output = self.run(&["policy-analysis", "access"], &self.request);
        assert!(output.status.success(), "{}", stderr(&output));
        let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
        let named = |text: &str| {
            let schema: Value = serde_json::from_str(text).expect("schema JSON");
            (schema["$id"].as_str().expect("$id").to_owned(), schema)
        };
        let (drift, export) = (named(DRIFT_REPORT_SCHEMA), named(EXPORT_SCHEMA));
        let validator = SchemaValidator::compile_vendored(
            Path::new("policy-access-v1.schema.json"),
            &named(POLICY_ACCESS_SCHEMA).1,
            &[(&drift.0, drift.1), (&export.0, export.1)],
        )
        .expect("the published schema compiles");
        assert!(validator.is_valid(&report), "{report:#}");
        report
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

fn names(value: &Value) -> BTreeSet<&str> {
    list(value).iter().filter_map(Value::as_str).collect()
}

fn holder<'a>(row: &'a Value, person: &str) -> &'a Value {
    list(&row["holders"])
        .iter()
        .find(|holder| holder["principal"] == person)
        .expect("the holder")
}

fn state(holds_role: bool, approved: &str, configured: &str) -> Value {
    json!({ "holds_role": holds_role, "approved": approved, "configured": configured })
}

#[trace("FR-279-AC-1", "FR-279-AC-6", "FR-279-AC-10")]
#[test]
fn a_read_only_supplier_policy_adds_nothing_to_the_design() {
    let report = Wind::new().report();
    assert_eq!(list(&report["rows"]).len(), 1);
    let row = &report["rows"][0];
    assert_eq!(row["question"], QUESTION);
    assert_eq!(row["role"], "ix://example/wind-facility/ROLE-supplier");
    assert_eq!(row["asset"], T7);
    assert_eq!(row["verb"], "dispatch");
    assert_eq!(
        row["analysis"],
        json!({
            "run": { "suite": "SUITE-AUTHZ", "timestamp": RECORDED },
            "verdict": "holds",
            "counterexamples": {}
        })
    );
    assert_eq!(
        row["holders"],
        json!([{
            "principal": VENDOR,
            "current": state(true, "deny", "deny"),
            "previous": state(true, "deny", "deny")
        }])
    );
    assert_eq!(row["gaps"], json!([]));
    let policy = &report["policy"];
    assert_eq!(
        policy["analysed_input"],
        json!({
            "path": "facility/questions/inputs/application.cedar",
            "basis": "caller_statement"
        })
    );
    assert_eq!(policy["deployed"]["text"], "text_equals_analysed_input");
    assert_eq!(policy["text_change"], "same");

    // The access that the design does give is in the report of the grants.
    let configured = &report["access"][T7]["current"]["configured"];
    assert!(list(&configured["decisions"]).iter().any(|decision| {
        decision["principal"] == VENDOR
            && decision["action"]["value"] == "read_vibration"
            && decision["decision"] == "allow"
    }));
}

#[trace("FR-275-AC-25", "FR-279-AC-2", "FR-279-AC-8")]
#[test]
fn a_widened_command_permission_has_an_explained_counterexample() {
    let mut wind = Wind::new();
    fs::copy(
        wind.path("facility/policies/widened.cedar"),
        wind.path(POLICY),
    )
    .expect("the wider policy");
    fs::copy(wind.path(POLICY), wind.path("now.cedar")).expect("deployed policy");
    wind.generate();
    wind.answer("analysis", &result("widened"));
    wind.answer("comparison", &result("change"));
    let report = wind.report();
    let row = &report["rows"][0];
    assert_eq!(row["role"], "ix://example/wind-facility/ROLE-supplier");
    assert_eq!(row["asset"], T7);
    assert_eq!(row["verb"], "dispatch");
    assert_eq!(row["analysis"]["verdict"], "does_not_hold");
    let recorded = &result("widened")["questions"][0]["steps"][0];
    let witness = &recorded["counterexample"];
    let step = recorded["id"].as_str().expect("the step");
    assert_eq!(row["analysis"]["counterexamples"][step], *witness);
    // What the user reads: a user in role supplier may send `dispatch`.
    let text = witness.as_str().expect("the counterexample");
    assert_supplier_may_dispatch(text);
    assert_eq!(row["gaps"], json!([]));
    assert_eq!(report["policy"]["text_change"], "different");

    assert_eq!(list(&report["comparisons"]).len(), 1);
    let comparison = &report["comparisons"][0];
    assert_eq!(row["comparisons"], json!([comparison["id"]]));
    assert_eq!(comparison["environment"], row["environment"]);
    assert_eq!(comparison["change"], "widened");
    assert_eq!(comparison["from"], "release-2");
    assert_eq!(comparison["to"], "release-3");
    let shown = comparison["analysis"]["counterexamples"].as_object();
    let shown = shown.expect("counterexamples");
    assert_eq!(shown.len(), 2);
    for text in shown.values() {
        assert_supplier_may_dispatch(text.as_str().expect("the counterexample"));
    }
    // The same question of the earlier text had no counterexample.
    assert_eq!(
        result("read-only")["questions"][0]["verdict"],
        json!("holds")
    );
    assert_eq!(list(&report["unmatched"]).len(), 1);
    let other = &report["unmatched"][0];
    assert_eq!(other["reason"], "environment_not_asked");
    assert_eq!(other["analysis"]["verdict"], "holds");

    // The configured grants say what they said before.
    assert_eq!(holder(row, VENDOR)["current"], state(true, "deny", "deny"));
}

/// The request that Cedar found: who, which command, on what.
fn assert_supplier_may_dispatch(counterexample: &str) {
    let request = "principal: Wind::User::\"\", action: Wind::Action::\"dispatch\", \
                   resource: Wind::Turbine::\"\"\n";
    assert!(counterexample.starts_with(request), "{counterexample}");
    let role = "Wind::User::\"\" in [Wind::Role::\"supplier\"]";
    assert!(counterexample.contains(role), "{counterexample}");
}

#[trace("FR-279-AC-3")]
#[test]
fn a_change_of_members_and_grants_is_visible_under_an_unchanged_policy() {
    let mut wind = Wind::new();
    let later = ["exports/directory-11.json", "exports/database-11.json"];
    wind.request["exports"] = json!([DIRECTORY, DATABASE, later[0], later[1]]);
    let report = wind.report();
    let row = &report["rows"][0];
    assert_eq!(report["policy"]["text_change"], "same");
    assert_eq!(row["analysis"]["verdict"], "holds");
    assert_eq!(row["gaps"], json!([]));
    assert_eq!(list(&row["holders"]).len(), 2);
    assert_eq!(
        *holder(row, SECOND),
        json!({
            "principal": SECOND,
            "current": state(true, "deny", "allow"),
            "previous": state(false, "deny", "deny")
        })
    );
    assert_eq!(holder(row, VENDOR)["current"], state(true, "deny", "deny"));

    // The FR-270 report beside it is the one that its own command gives.
    let given = &wind.request;
    let output = wind.run(
        &["entitlement-snapshots"],
        &json!({
            "evaluation": {
                "scope": given["scope"], "as_of": given["as_of"], "limits": given["limits"],
                "query": { "kind": "to_resource", "resource": T7 }
            },
            "known_at": given["known_at"], "sources": given["sources"],
            "exports": given["exports"], "approved_members": given["approved_members"],
            "previous": given["previous"]
        }),
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let drift: Value = serde_json::from_slice(&output.stdout).expect("drift JSON");
    assert_eq!(report["access"][T7], drift);
    assert_eq!(list(&drift["access_changes"]).len(), 2);
}

type Change = Box<dyn Fn(&mut Wind)>;
/// What is changed, the change and the gaps that it must give.
type Case = (&'static str, Change, &'static [&'static str]);

fn edit(path: &'static str, from: &'static str, to: &'static str) -> Change {
    Box::new(move |wind| wind.edit(path, from, to))
}

fn answer(field: &'static str, result: Value) -> Change {
    Box::new(move |wind| wind.answer(field, &result))
}

/// Leave optional fields of the request out.
fn without(fields: &'static [&'static str]) -> Change {
    Box::new(move |wind| {
        for field in fields {
            wind.request[*field] = Value::Null;
        }
    })
}

/// The read-only result with another answer to its question.
fn answered(change: impl Fn(&mut Value)) -> Value {
    let mut result = result("read-only");
    change(&mut result["questions"][0]);
    result
}

/// Give a question a verdict that establishes nothing.
fn undecided(question: &mut Value, verdict: &str, exit_code: Option<i32>) {
    question["verdict"] = json!(verdict);
    let step = &mut question["steps"][0];
    step["verdict"] = json!(verdict);
    step["stdout_excerpt"] = json!("");
    let step = step.as_object_mut().expect("a step");
    step.remove("exit_code");
    if let Some(code) = exit_code {
        step.insert("exit_code".to_owned(), json!(code));
    }
}

fn rename(question: &mut Value) {
    question["id"] = json!("never-permits:other");
    question["steps"][0]["id"] = json!("never-permits:other:run");
}

/// The comparison result with a change to each of its questions.
fn compared(change: impl Fn(&mut Value)) -> Value {
    let mut result = result("unchanged");
    let questions = result["questions"].as_array_mut().expect("questions");
    questions.iter_mut().for_each(change);
    result
}

fn grant_dispatch(wind: &mut Wind) {
    let grant = "  - {type: grants, target: 'ix://example/wind-facility/PERM-dispatch'}\n";
    wind.edit(SUPPLIER, "---\n\n#", &format!("{grant}---\n\n#"));
}

fn question_cases() -> Vec<Case> {
    const DIFFER: &[&str] = &["questions_differ_from_records"];
    vec![
        (
            "no question is left",
            Box::new(|wind| {
                grant_dispatch(wind);
                wind.generate();
            }),
            &["no_questions", "set_and_result_differ"],
        ),
        ("a grant was added", Box::new(grant_dispatch), DIFFER),
        (
            "a role was added",
            Box::new(|wind| wind.map_visitor()),
            DIFFER,
        ),
        (
            "the role has another Cedar name",
            edit(RECORD, "Role::\"supplier\"", "Role::\"contractor\""),
            DIFFER,
        ),
        (
            "a generated policy was edited",
            edit(
                "facility/questions/policies/000001.cedar",
                "supplier",
                "visitor",
            ),
            DIFFER,
        ),
        (
            "a generated policy is extra",
            Box::new(|wind| wind.write("facility/questions/policies/000002.cedar", "")),
            DIFFER,
        ),
        (
            "a generated policy is missing",
            Box::new(|wind| {
                fs::remove_dir_all(wind.path("facility/questions/policies")).expect("policies");
            }),
            DIFFER,
        ),
        (
            "the role is gone",
            Box::new(|wind| {
                fs::remove_file(wind.path(SUPPLIER)).expect("role record");
                wind.edit(RECORD, "    ROLE-supplier: Wind::Role::\"supplier\"\n", "");
                wind.edit(
                    RECORD,
                    "  - {type: governs, target: 'ix://example/wind-facility/ROLE-supplier'}\n",
                    "",
                );
            }),
            &[
                "questions_differ_from_records",
                "role_holders_incomplete",
                "unresolved_record",
            ],
        ),
    ]
}

fn run_cases() -> Vec<Case> {
    const LATER_RUN: &[&str] = &["later_analysis_recorded"];
    const DIFFER: &[&str] = &["set_and_result_differ"];
    let mut two = result("read-only");
    let mut extra = two["questions"][0].clone();
    rename(&mut extra);
    let questions = two["questions"].as_array_mut().expect("questions");
    questions.push(extra);
    let mut cases: Vec<Case> = vec![
        (
            "a later answer",
            Box::new(|wind| wind.record("SUITE-AUTHZ", LATER, &result("widened"))),
            LATER_RUN,
        ),
        (
            "a later comparison",
            Box::new(|wind| wind.record("SUITE-CHANGE", LATER, &result("change"))),
            LATER_RUN,
        ),
        (
            "a later damaged answer",
            Box::new(|wind| {
                wind.record("SUITE-AUTHZ", LATER, &result("widened"));
                fs::write(wind.companion("SUITE-AUTHZ", LATER), "{").expect("damage");
            }),
            LATER_RUN,
        ),
        (
            "no answer to the question",
            answer("analysis", answered(rename)),
            &["no_result", "set_and_result_differ"],
        ),
        ("one answer more", answer("analysis", two), DIFFER),
        (
            "an answer about another environment",
            answer(
                "analysis",
                answered(|question| {
                    question["request_env"]["action"] = json!("Wind::Action::\"read_vibration\"");
                }),
            ),
            DIFFER,
        ),
        (
            "an answer that read another question policy",
            answer(
                "analysis",
                answered(|question| {
                    let other = json!("policies/000002.cedar");
                    question["inputs"]["policies2_path"] = other.clone();
                    question["steps"][0]["inputs"]["policies2_path"] = other;
                }),
            ),
            DIFFER,
        ),
        (
            "an answer with other traces",
            answer(
                "analysis",
                answered(|question| question["traces"] = json!(["FR-001-AC-1"])),
            ),
            DIFFER,
        ),
    ];
    for (verdict, code) in [
        ("analysis_failed", Some(1)),
        ("unrecognized_output", Some(0)),
        ("unavailable", None),
        ("timed_out", None),
    ] {
        let result = answered(|question| undecided(question, verdict, code));
        cases.push((verdict, answer("analysis", result), &["no_verdict"]));
    }
    cases
}

fn comparison_cases() -> Vec<Case> {
    const NONE: &[&str] = &["no_comparison"];
    let other = |field: &'static str, path: &'static str| {
        let result = compared(|question| question["inputs"][field] = json!(path));
        (field, answer("comparison", result), NONE)
    };
    vec![
        ("no comparison", without(&["comparison"]), NONE),
        other("source_policy_path", "policies/other.cedar"),
        other("source_schema_path", "policies/other.cedarschema"),
        (
            "a comparison without a verdict",
            answer(
                "comparison",
                compared(|question| {
                    undecided(question, "timed_out", None);
                    let question = question.as_object_mut().expect("a question");
                    question.remove("change_impact");
                }),
            ),
            NONE,
        ),
    ]
}

fn text_cases() -> Vec<Case> {
    vec![
        (
            "no deployed policy",
            without(&["deployed"]),
            &["deployed_policy_not_supplied", "text_change_unknown"],
        ),
        (
            "one byte differs",
            Box::new(|wind| {
                let text = fs::read_to_string(wind.path("now.cedar")).expect("policy");
                wind.write("now.cedar", &format!("{text}\n"));
            }),
            &["deployed_policy_differs"],
        ),
        (
            "the deployed policy is stale",
            Box::new(|wind| wind.request["deployed"]["fresh_until"] = json!(NOW)),
            &["deployed_policy_stale", "text_change_unknown"],
        ),
        (
            "no earlier deployed policy",
            without(&["previously_deployed"]),
            &["text_change_unknown"],
        ),
        (
            "the earlier deployed policy is stale",
            Box::new(|wind| wind.request["previously_deployed"]["fresh_until"] = json!(BEFORE)),
            &["text_change_unknown"],
        ),
        (
            "no earlier point",
            without(&["previous", "previously_deployed"]),
            &["no_previous_point"],
        ),
    ]
}

fn holder_cases() -> Vec<Case> {
    const INCOMPLETE: &[&str] = &["role_holders_incomplete"];
    const UNKNOWN: &[&str] = &["decision_unknown", "role_holders_incomplete"];
    vec![
        (
            "the assignment is over",
            edit(ASSIGNMENT, "2027-01-01", "2026-12-20"),
            &["no_role_holder"],
        ),
        (
            "the assignment has no dates",
            edit(
                ASSIGNMENT,
                "validity_interval: {start: '2026-12-01T00:00:00Z', end: '2027-01-01T00:00:00Z'}\n",
                "",
            ),
            INCOMPLETE,
        ),
        (
            "the assignment names nobody",
            edit(
                ASSIGNMENT,
                "  - {type: assigned_principal, target: 'ix://example/wind-access/DIAGNOSTICS'}\n",
                "",
            ),
            INCOMPLETE,
        ),
        (
            "the directory is partial",
            edit(DIRECTORY, "\"complete\"", "\"partial\""),
            UNKNOWN,
        ),
        (
            "the partial directory lists no member",
            Box::new(|wind| {
                wind.edit(DIRECTORY, "\"complete\"", "\"partial\"");
                wind.set(DIRECTORY, "memberships", json!([]));
            }),
            INCOMPLETE,
        ),
        (
            "the directory is stale",
            edit(DIRECTORY, "2026-12-22T00:00:00Z", LATER),
            UNKNOWN,
        ),
        (
            "the grants are partial",
            edit(DATABASE, "\"complete\"", "\"partial\""),
            &["decision_unknown"],
        ),
        (
            "no grant names the asset",
            Box::new(|wind| wind.set(DATABASE, "grants", json!([]))),
            &["asset_not_in_exports"],
        ),
    ]
}

/// The cases after which nobody is listed for the role.
const NOBODY: [&str; 4] = [
    "the role is gone",
    "the assignment is over",
    "the assignment names nobody",
    "the partial directory lists no member",
];

/// Compare the gaps of one case, and check that they hide nothing.
fn check_gaps(name: &str, report: &Value, expected: &BTreeSet<&str>) {
    let shared = names(&report["policy"]["gaps"]);
    let rows = list(&report["rows"]);
    assert_eq!(rows.is_empty(), expected.contains("no_questions"), "{name}");
    if rows.is_empty() {
        assert_eq!(shared, *expected, "{name}");
    }
    for row in rows {
        let found = names(&row["gaps"]);
        assert_eq!(found, *expected, "{name}");
        assert!(shared.is_subset(&found), "{name}: {shared:?}");
        let verdict = &row["analysis"]["verdict"];
        if expected.contains("no_result") {
            assert!(verdict.is_null(), "{name}");
        } else if expected.contains("no_verdict") {
            assert_eq!(verdict, name);
        } else {
            assert_eq!(verdict, "holds", "{name}");
        }
        let holders = list(&row["holders"]);
        assert_eq!(holders.is_empty(), NOBODY.contains(&name), "{name}");
        for holder in holders {
            let unknown = holder["current"]["configured"] == "unknown";
            assert_eq!(unknown, expected.contains("decision_unknown"), "{name}");
        }
    }
    if name.starts_with("source_") {
        assert_eq!(report["comparisons"], json!([]), "{name}");
        let reasons: Vec<_> = list(&report["unmatched"])
            .iter()
            .map(|result| &result["reason"])
            .collect();
        assert_eq!(reasons, ["other_source_paths"; 2], "{name}");
    }
}

#[trace(
    "FR-279-AC-4",
    "FR-279-AC-5",
    "FR-279-AC-6",
    "FR-279-AC-7",
    "FR-279-AC-8",
    "FR-279-AC-9"
)]
#[test]
fn every_missing_or_doubtful_input_is_a_named_gap() {
    let complete = Wind::new();
    let mut seen = BTreeSet::new();
    let cases = [
        question_cases(),
        run_cases(),
        comparison_cases(),
        text_cases(),
        holder_cases(),
    ];
    for (name, change, expected) in cases.into_iter().flatten() {
        let mut wind = complete.copy();
        change(&mut wind);
        let expected: BTreeSet<&str> = expected.iter().copied().collect();
        check_gaps(name, &wind.report(), &expected);
        seen.extend(expected);
    }
    let schema: Value = serde_json::from_str(POLICY_ACCESS_SCHEMA).expect("schema JSON");
    let declared = names(&schema["$defs"]["gaps"]["items"]["enum"]);
    assert_eq!(seen, declared, "each declared gap has a case");
}

#[trace("FR-279-AC-8")]
#[test]
fn two_roles_of_one_environment_refer_to_one_listed_comparison() {
    let wind = Wind::new();
    wind.map_visitor();
    wind.generate();
    let report = wind.report();
    let asked: Vec<_> = list(&report["rows"])
        .iter()
        .filter(|row| row["verb"] == "dispatch")
        .collect();
    assert_eq!(asked.len(), 2);
    assert_ne!(asked[0]["role"], asked[1]["role"]);
    let listed: Vec<_> = list(&report["comparisons"])
        .iter()
        .filter(|comparison| comparison["environment"] == asked[0]["environment"])
        .collect();
    assert_eq!(listed.len(), 1);
    for row in asked {
        assert_eq!(row["comparisons"], json!([listed[0]["id"]]));
    }
}

const CHILD: &str = "ix://example/wind-access/CHILD";
const THIRD: &str = "ix://example/wind-access/THIRD";

/// The groups of the directory: `DIAGNOSTICS` and those inside it.
fn members(edges: &[(&str, &str)]) -> Value {
    let row = |(index, (group, member)): (usize, &(&str, &str))| {
        json!({
            "id": format!("member-{index}"), "group": group, "member": member,
            "effective_at": "2026-12-01T00:00:00Z"
        })
    };
    edges.iter().enumerate().map(row).collect()
}

/// An approved record of the nested group, with this tenant field.
fn approve_child(wind: &Wind, tenant: &str) {
    wind.write(
        "access/spec/CHILD.md",
        &format!(
            "---\nid: CHILD\ntitle: Child\ntype: access_group\nobject: access_group\n{tenant}---\n"
        ),
    );
}

/// The case, its memberships, the tenant field of the approved record of the
/// nested group, the holders and the gaps.
type Nested<'a> = (
    &'a str,
    &'a [(&'a str, &'a str)],
    Option<&'a str>,
    &'a [&'a str],
    &'a [&'a str],
);

#[trace("FR-279-AC-9")]
#[test]
fn a_nested_group_gives_the_role_by_the_rules_of_effective_access() {
    const INCOMPLETE: &[&str] = &["role_holders_incomplete"];
    const GROUP: &str = "ix://example/wind-access/DIAGNOSTICS";
    let complete = Wind::new();
    let nested = [(GROUP, CHILD), (CHILD, VENDOR)];
    let cases: [Nested<'_>; 7] = [
        (
            "approved",
            &nested,
            Some("tenant: north-reach\n"),
            &[VENDOR],
            &[],
        ),
        ("only exported", &nested, None, &[VENDOR], &[]),
        (
            "of another tenant",
            &nested,
            Some("tenant: south-reach\n"),
            &[],
            &["no_role_holder"],
        ),
        ("without a tenant", &nested, Some(""), &[VENDOR], INCOMPLETE),
        ("without rows", &nested[..1], None, &[], INCOMPLETE),
        (
            "without rows, beside a person",
            &[(GROUP, CHILD), (GROUP, VENDOR)],
            None,
            &[VENDOR],
            INCOMPLETE,
        ),
        (
            "an account without a record",
            &[(GROUP, THIRD), (GROUP, VENDOR)],
            None,
            &[THIRD, VENDOR],
            &[],
        ),
    ];
    for (name, edges, tenant, people, gaps) in cases {
        let wind = complete.copy();
        wind.set(DIRECTORY, "memberships", members(edges));
        // VENDOR has an approved record; THIRD is known by its account only.
        wind.set(
            DIRECTORY,
            "accounts",
            json!([{ "principal": THIRD, "kind": "person", "status": "active" }]),
        );
        if let Some(tenant) = tenant {
            approve_child(&wind, tenant);
        }
        let row = &wind.report()["rows"][0];
        let listed: Vec<_> = list(&row["holders"])
            .iter()
            .map(|holder| &holder["principal"])
            .collect();
        assert_eq!(listed, people, "{name}");
        let gaps: BTreeSet<&str> = gaps.iter().copied().collect();
        assert_eq!(names(&row["gaps"]), gaps, "{name}");
    }
}

fn vibration_grant(id: &str, grantee: &str) -> Value {
    json!({
        "id": id, "grantee": grantee, "action": "read_vibration", "decision": "allow",
        "asset": {
            "governed_asset": "ix://example/wind-facility/T7-INVENTORY",
            "security_asset": T7
        },
        "effective_at": "2026-12-01T00:00:00Z"
    })
}

#[trace("FR-279-AC-12")]
#[test]
fn a_loss_through_a_foreign_group_needs_the_earlier_approved_members() {
    let mut wind = Wind::new();
    wind.set(DIRECTORY, "memberships", members(&[(CHILD, VENDOR)]));
    approve_child(&wind, "tenant: south-reach\n");
    let direct = vibration_grant("direct", VENDOR);
    let mut ended = direct.clone();
    ended["revoked_at"] = json!("2026-12-21T11:00:00Z");
    let child = vibration_grant("child", CHILD);
    wind.set(DATABASE, "grants", json!([direct, child]));
    wind.set(LATER_DATABASE, "grants", json!([ended, child]));
    wind.request["exports"] = json!([DIRECTORY, DATABASE, LATER_DATABASE]);

    let output = wind.run(&["policy-analysis", "access"], &wind.request);
    let message = stderr(&output);
    assert!(output.status.success(), "{message}");
    let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
    let changes = list(&report["access"][T7]["access_changes"]);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(
        changes[0]["change"], "removal_unproven",
        "the group can have been of the evaluated tenant at the earlier point"
    );
    for part in [VENDOR, T7, "give previous.approved_members"] {
        assert!(message.contains(part), "{part} is not in {message}");
    }
}

#[trace("FR-279-AC-13")]
#[test]
fn an_earlier_access_through_a_foreign_group_cannot_be_judged() {
    let mut wind = Wind::new();
    wind.set(DIRECTORY, "memberships", members(&[(CHILD, VENDOR)]));
    approve_child(&wind, "tenant: south-reach\n");
    wind.request["exports"] = json!([DIRECTORY, DATABASE, LATER_DATABASE]);
    let active = vibration_grant("child", CHILD);
    let revoked = |at: &str| {
        let mut grant = active.clone();
        grant["revoked_at"] = json!(at);
        grant
    };
    let (between, before) = (
        revoked("2026-12-21T11:00:00Z"),
        revoked("2026-12-21T09:00:00Z"),
    );
    // Revoked between the points, or before both. Then the access is closed anyway.
    for (earlier, later, advised) in [(&active, &between, true), (&before, &before, false)] {
        wind.set(DATABASE, "grants", json!([earlier]));
        wind.set(LATER_DATABASE, "grants", json!([later]));
        let output = wind.run(&["policy-analysis", "access"], &wind.request);
        let message = stderr(&output);
        assert!(output.status.success(), "{message}");
        let report: Value = serde_json::from_slice(&output.stdout).expect("report JSON");
        assert_eq!(
            list(&report["access"][T7]["access_changes"]),
            [] as [Value; 0]
        );
        for part in [VENDOR, T7, "give previous.approved_members"] {
            assert_eq!(message.contains(part), advised, "{part}: {message}");
        }
    }
}

/// Supply one more export: that of the database with another value of a field.
fn add_export(wind: &mut Wind, field: &str, value: Value) {
    fs::copy(wind.path(DATABASE), wind.path("exports/more.json")).expect("export");
    wind.set("exports/more.json", "export_id", json!("more"));
    wind.set("exports/more.json", field, value);
    let exports = wind.request["exports"].as_array_mut();
    exports.expect("exports").push(json!("exports/more.json"));
}

#[trace("FR-279-AC-10", "FR-279-AC-11")]
#[test]
fn an_export_without_a_part_is_refused_with_and_without_questions() {
    let complete = Wind::new();
    let mut unasked = complete.copy();
    grant_dispatch(&mut unasked);
    unasked.generate();
    assert_eq!(list(&unasked.report()["rows"]), [] as [Value; 0]);
    for wind in [complete, unasked] {
        for (field, value, refusal) in [
            (
                "source_authority",
                json!("wind-iam"),
                "unlisted_entitlement_source: export more of wind-iam (database)",
            ),
            (
                "tenant",
                json!("south-reach"),
                "foreign_entitlement_export: export more of wind-database (database) is of tenant south-reach",
            ),
        ] {
            let mut wind = wind.copy();
            add_export(&mut wind, field, value);
            let output = wind.run(&["policy-analysis", "access"], &wind.request);
            let message = stderr(&output);
            assert!(!output.status.success(), "{refusal}");
            assert!(output.stdout.is_empty(), "{refusal}");
            assert!(message.contains(refusal), "{refusal}: {message}");
        }
    }
}

#[trace("FR-279-AC-4", "FR-279-AC-6", "FR-279-AC-10")]
#[test]
fn an_unusable_request_gives_no_report() {
    let late = "an observation not later than its point";
    let cases: Vec<(&str, Change)> = vec![
        (
            "unknown field",
            Box::new(|wind| wind.request["digest"] = json!("0")),
        ),
        (
            "escapes the request directory",
            Box::new(|wind| {
                wind.write("../outside.cedar", "");
                wind.request["deployed"]["file"] = json!("../outside.cedar");
            }),
        ),
        (
            "not one approved record",
            Box::new(|wind| {
                wind.request["policy_record"] = json!("ix://example/wind-facility/POLICY-other");
            }),
        ),
        (
            "no approved member with a root",
            Box::new(|wind| {
                wind.request["policy_record"] = json!("ix://example/other/POLICY-turbine");
            }),
        ),
        (
            "no recorded policy analysis",
            Box::new(|wind| wind.request["analysis"]["timestamp"] = json!(LATER)),
        ),
        (
            "analysis-reports",
            Box::new(|wind| {
                fs::write(wind.companion("SUITE-AUTHZ", RECORDED), "{").expect("damage");
            }),
        ),
        (
            late,
            Box::new(|wind| {
                wind.request["deployed"]["observed_at"] = json!("2026-12-21T12:00:01Z");
            }),
        ),
        (
            late,
            Box::new(|wind| {
                wind.request["previously_deployed"]["observed_at"] = json!("2026-12-21T10:00:01Z");
            }),
        ),
        (
            "observed before the text of the earlier point",
            Box::new(|wind| {
                wind.request["deployed"]["observed_at"] = json!("2026-12-21T09:54:59Z");
            }),
        ),
        (
            "previously_deployed needs a previous point",
            without(&["previous"]),
        ),
    ];
    let mut complete = Wind::new();
    for (reason, change) in cases {
        let mut wind = complete.copy();
        change(&mut wind);
        let output = wind.run(&["policy-analysis", "access"], &wind.request);
        let message = stderr(&output);
        assert!(!output.status.success(), "{reason}");
        assert!(output.stdout.is_empty(), "{reason}");
        assert!(message.contains(reason), "{reason}: {message}");
    }
    // An observation at its point is accepted, and one text seen for both points.
    for observed_at in [NOW, "2026-12-21T09:55:00Z"] {
        complete.request["deployed"]["observed_at"] = json!(observed_at);
        assert_eq!(complete.report()["rows"][0]["gaps"], json!([]));
    }
}

/// A holder in a source that was not read is no missing holder.
#[trace("FR-268-AC-10", "FR-268-AC-12", "FR-268-AC-28")]
#[test]
fn role_holders_are_incomplete_when_an_approved_source_was_not_read() {
    let member = "  - {type: assigned_principal, target: 'ix://example/wind-access/DIAGNOSTICS'}\n";
    let outside = "  - {type: assigned_principal, target: 'ix://example/partners/CREW'}\n";
    let changes: [(&str, Change); 3] = [
        (
            "an assignment names a role that has no record",
            Box::new(|wind| {
                let text = fs::read_to_string(wind.path(ASSIGNMENT)).expect("assignment");
                let lost = text
                    .replace("ASSIGN-supplier", "ASSIGN-lost")
                    .replace("ROLE-supplier", "ROLE-gone");
                wind.write("access/spec/ASSIGN-lost.md", &lost);
            }),
        ),
        (
            "the assignment is cut off",
            Box::new(|wind| {
                let text = fs::read_to_string(wind.path(ASSIGNMENT)).expect("assignment");
                let (kept, _) = text.split_once("relationships:").expect("relations");
                wind.write(ASSIGNMENT, kept);
            }),
        ),
        (
            "a further holder is in a repository that the request leaves out",
            Box::new(move |wind| wind.edit(ASSIGNMENT, member, &format!("{member}{outside}"))),
        ),
    ];
    for (name, change) in changes {
        let mut wind = Wind::new();
        change(&mut wind);
        let report = wind.report();
        let gaps = names(&report["rows"][0]["gaps"]);
        assert!(gaps.contains("role_holders_incomplete"), "{name}: {gaps:?}");
        assert!(!gaps.contains("no_role_holder"), "{name}: {gaps:?}");
    }
}

/// An approval that can have changed since its records were read decides nothing.
#[trace("FR-268-AC-26")]
#[test]
fn approved_records_of_unknown_or_past_age_leave_the_holders_undecided() {
    let changes: [(&str, Change, &str); 2] = [
        (
            "no observation",
            Box::new(|wind| {
                for member in [0, 1] {
                    wind.request["approved_members"][member]
                        .as_object_mut()
                        .expect("an approved member")
                        .remove("observation");
                }
            }),
            "unknown",
        ),
        (
            "an observation that ended",
            Box::new(|wind| {
                for member in [0, 1] {
                    wind.request["approved_members"][member]["observation"]["fresh_until"] =
                        json!(NOW);
                }
            }),
            "deny",
        ),
    ];
    for (name, change, earlier) in changes {
        let mut wind = Wind::new();
        change(&mut wind);
        let report = wind.report();
        let row = &report["rows"][0];
        assert_eq!(
            names(&row["gaps"]),
            BTreeSet::from(["decision_unknown", "role_holders_incomplete"]),
            "{name}"
        );
        assert_eq!(
            *holder(row, VENDOR),
            json!({
                "principal": VENDOR,
                "current": state(true, "unknown", "unknown"),
                "previous": state(true, earlier, earlier)
            }),
            "{name}"
        );
    }
}

#[trace("FR-279-AC-14")]
#[test]
fn an_assignment_that_lost_its_frontmatter_is_named_and_prose_elsewhere_is_none() {
    let complete = Wind::new();
    let prose = "# Supplier\n\nDiagnostics holds the role.\n";
    for lost in ["", " \n\t\n", prose] {
        let wind = complete.copy();
        wind.write(ASSIGNMENT, lost);
        let report = wind.report();
        let found = names(&report["rows"][0]["gaps"]);
        assert!(
            found.contains("role_holders_incomplete"),
            "{lost:?}: {found:?}"
        );
        assert!(!found.contains("no_role_holder"), "{lost:?}: {found:?}");
        let approved = &report["access"][T7]["current"]["approved"];
        assert_eq!(approved["status"], "partial", "{lost:?}");
        let gaps = approved["gaps"].to_string();
        assert!(gaps.contains("partial_source"), "{lost:?}: {gaps}");
        assert!(gaps.contains("spec/ASSIGN-supplier.md"), "{lost:?}: {gaps}");
    }

    let wind = complete.copy();
    fs::create_dir(wind.path("access/docs")).expect("docs folder");
    wind.write("access/docs/notes.md", prose);
    assert_eq!(wind.report()["rows"][0]["gaps"], json!([]));
}
