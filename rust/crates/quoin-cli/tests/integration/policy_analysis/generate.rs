// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::fmt::Write as _;
use std::fs;

use engineering_assurance::policy_analysis::QuestionSet;
use ix_trace_rs::trace;
use serde_json::{Value, json};

use super::{Clinic, POLICY, copy_tree, fixtures, ids, stderr, tree};

const VIEW: &str = r#"action == ClinicApp::Action::"view", resource is ClinicApp::Document"#;
const GRANTS_VIEW: &str =
    "relationships:\n  - {type: grants, target: ix://example-org/clinic/PERM-view-record}\n";

fn policy(clinic: &Clinic, output: &str, number: u32) -> String {
    fs::read_to_string(
        clinic
            .path(output)
            .join(format!("policies/{number:06}.cedar")),
    )
    .expect("the generated policy")
}

#[trace("FR-275-AC-1", "FR-275-AC-2", "FR-275-AC-8")]
#[test]
fn the_one_missing_grant_becomes_the_one_question() {
    let clinic = Clinic::new();
    let set = clinic.generate("out/questions", &[]);
    let environment = json!({
        "principal_type": "ClinicApp::User",
        "action": "ClinicApp::Action::\"view\"",
        "resource_type": "ClinicApp::Document"
    });
    assert_eq!(
        set,
        json!({
            "schema": "authorization-policy-analysis-question-set/v1",
            "status": "ready",
            "policy_path": "inputs/application.cedar",
            "schema_path": "inputs/schema.cedarschema",
            "source_policy_path": "policies/clinic.cedar",
            "source_schema_path": "policies/clinic.cedarschema",
            "environments": [environment],
            "change_impact_bindings": [],
            "questions": [{
                "id": "never-permits:ROLE-billing:view:ASSET-patient-record",
                "kind": "never_permits",
                "role_id": "ROLE-billing",
                "asset_id": "ASSET-patient-record",
                "verb": "view",
                "request_env": environment,
                "policies2_path": "policies/000001.cedar",
                "traces": ["FR-001-AC-1", "FR-001-AC-2"]
            }]
        })
    );
    let files = tree(&clinic.path("out/questions"));
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        [
            "inputs/application.cedar",
            "inputs/schema.cedarschema",
            "policies/000001.cedar",
            "question-set.json"
        ]
    );
    for (staged, source) in [
        ("inputs/application.cedar", "policies/clinic.cedar"),
        ("inputs/schema.cedarschema", "policies/clinic.cedarschema"),
    ] {
        assert_eq!(
            files[staged],
            fs::read(clinic.path(source)).expect("source file")
        );
    }
    assert_eq!(
        policy(&clinic, "out/questions", 1),
        format!(
            "permit(principal in ClinicApp::Role::\"billing\", {VIEW}) unless {{ principal in ClinicApp::Role::\"clinician\" && !(ClinicApp::Role::\"billing\" in ClinicApp::Role::\"clinician\") }};\n"
        )
    );
    QuestionSet::parse(&files["question-set.json"]).expect("the shared reader accepts the file");
}

#[trace("FR-275-AC-2")]
#[test]
fn each_granting_role_adds_one_exclusion_in_role_id_order() {
    let clinic = Clinic::new();
    clinic.role("auditor", GRANTS_VIEW);
    // A role that has the grant but no Cedar name cannot be excluded.
    clinic.record("ROLE-unmapped", "role", GRANTS_VIEW);
    clinic.generate("granted", &[]);
    assert_eq!(
        policy(&clinic, "granted", 1),
        format!(
            "permit(principal in ClinicApp::Role::\"billing\", {VIEW}) unless {{ principal in ClinicApp::Role::\"auditor\" && !(ClinicApp::Role::\"billing\" in ClinicApp::Role::\"auditor\") || principal in ClinicApp::Role::\"clinician\" && !(ClinicApp::Role::\"billing\" in ClinicApp::Role::\"clinician\") }};\n"
        )
    );

    let ungranted = Clinic::new();
    ungranted.record("ROLE-clinician", "role", "");
    let set = ungranted.generate("out", &[]);
    assert_eq!(
        ids(&set),
        [
            "never-permits:ROLE-billing:view:ASSET-patient-record",
            "never-permits:ROLE-clinician:view:ASSET-patient-record"
        ]
    );
    for (number, role) in [(1, "billing"), (2, "clinician")] {
        assert_eq!(
            policy(&ungranted, "out", number),
            format!("permit(principal in ClinicApp::Role::\"{role}\", {VIEW});\n")
        );
    }
}

#[trace("FR-275-AC-3")]
#[test]
fn only_an_asset_of_a_watched_category_is_asked_about() {
    let clinic = Clinic::new();
    clinic.record(
        "CLASS-financial",
        "data_classification",
        "regulated_categories: [financial]\n",
    );
    clinic.record(
        "ASSET-invoice",
        "asset",
        "relationships:\n  - {type: references, target: CLASS-financial}\n",
    );
    clinic.edit(
        POLICY,
        "  resources:\n",
        "  resources:\n    ASSET-invoice: ClinicApp::Invoice\n",
    );
    let patient = "never-permits:ROLE-billing:view:ASSET-patient-record";
    assert_eq!(ids(&clinic.generate("health", &[])), [patient]);
    let both = clinic.generate("both", &["health", "financial", "health"]);
    let invoice = [
        "never-permits:ROLE-billing:view:ASSET-invoice",
        "never-permits:ROLE-clinician:view:ASSET-invoice",
    ];
    assert_eq!(ids(&both), [invoice[0], patient, invoice[1]]);
    assert_eq!(ids(&clinic.generate("financial", &["financial"])), invoice);
}

/// A change to the clinic, and the refusal's code, field and value.
type Refusal = (fn(&Clinic), &'static str, &'static str, &'static str);

/// Every case runs, so one that is not refused does not hide the next.
fn assert_each_refused(cases: &[Refusal]) {
    let wrong: Vec<_> = cases
        .iter()
        .filter(|(change, code, field, value)| {
            std::panic::catch_unwind(|| {
                let clinic = Clinic::new();
                change(&clinic);
                clinic.refuses(code, field, value);
            })
            .is_err()
        })
        .map(|(_, code, field, value)| (code, field, value))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {}: {wrong:?}",
        wrong.len(),
        cases.len()
    );
}

#[trace("FR-275-AC-4")]
#[test]
fn a_mapping_that_does_not_match_the_records_is_refused() {
    assert_each_refused(&[
        (
            |clinic| {
                clinic.edit(
                    POLICY,
                    "    ASSET-patient-record: ClinicApp::Document\n",
                    "",
                );
                clinic.edit(POLICY, "  resources:\n", "  resources: {}\n");
            },
            "unmapped_watched_asset",
            "cedar_entities.resources",
            "ASSET-patient-record",
        ),
        (
            |clinic| clinic.edit(POLICY, "    ROLE-billing:", "    ROLE-nobody:"),
            "unknown_mapped_role",
            "cedar_entities.roles",
            "ROLE-nobody",
        ),
        (
            |clinic| {
                clinic.edit(
                    POLICY,
                    "  resources:\n",
                    "  resources:\n    ASSET-nothing: ClinicApp::Nothing\n",
                );
            },
            "unknown_mapped_asset",
            "cedar_entities.resources",
            "ASSET-nothing",
        ),
        (
            |clinic| {
                clinic.edit(
                    POLICY,
                    "  actions:\n",
                    "  actions:\n    burn: ClinicApp::Action::\"burn\"\n",
                );
            },
            "unknown_mapped_verb",
            "cedar_entities.actions",
            "burn",
        ),
        (
            |clinic| clinic.edit(POLICY, "  principal_type: ClinicApp::User\n", ""),
            "invalid_record",
            "id",
            "AUTH-POLICY-clinic",
        ),
    ]);
}

#[trace("FR-275-AC-4")]
#[test]
fn a_missing_record_or_cedar_file_is_refused() {
    assert_each_refused(&[
        (
            |clinic| clinic.edit("spec/ROLE-clinician.md", "PERM-view-record", "PERM-gone"),
            "unresolved_reference",
            "ROLE-clinician.grants",
            "ix://example-org/clinic/PERM-gone",
        ),
        (
            |clinic| {
                clinic.edit(
                    "spec/PERM-view-record.md",
                    "ASSET-patient-record",
                    "ASSET-gone",
                );
            },
            "unresolved_reference",
            "PERM-view-record.acts_on",
            "ix://example-org/clinic/ASSET-gone",
        ),
        (
            |clinic| clinic.edit("spec/ASSET-patient-record.md", "CLASS-health", "CLASS-gone"),
            "unresolved_reference",
            "ASSET-patient-record.references",
            "ix://example-org/clinic/CLASS-gone",
        ),
        (
            |clinic| {
                fs::copy(
                    clinic.path("spec/ROLE-billing.md"),
                    clinic.path("spec/copy.md"),
                )
                .expect("a second record");
            },
            "duplicate_record_id",
            "id",
            "ROLE-billing",
        ),
        (
            |clinic| fs::remove_file(clinic.path("policies/clinic.cedar")).expect("removed"),
            "input_unavailable",
            "policy_file",
            "policies/clinic.cedar",
        ),
        (
            |clinic| {
                fs::remove_file(clinic.path("policies/clinic.cedarschema")).expect("removed");
                fs::create_dir(clinic.path("policies/clinic.cedarschema")).expect("a directory");
            },
            "input_not_regular",
            "schema_file",
            "policies/clinic.cedarschema",
        ),
    ]);
}

#[trace("FR-275-AC-5")]
#[test]
fn a_grant_of_a_referenced_role_is_not_inherited() {
    let clinic = Clinic::new();
    clinic.record(
        "ROLE-billing",
        "role",
        "relationships:\n  - {type: references, target: ROLE-clinician}\n",
    );
    let billing = "never-permits:ROLE-billing:view:ASSET-patient-record";
    assert_eq!(ids(&clinic.generate("linked", &[])), [billing]);
    clinic.record("ROLE-billing", "role", GRANTS_VIEW);
    assert_eq!(clinic.generate("granted", &[])["status"], "no_work");
}

#[trace("FR-275-AC-6")]
#[test]
fn two_runs_write_the_same_bytes() {
    let clinic = Clinic::new();
    clinic.role("auditor", "");
    clinic.role("porter", "");
    let set = clinic.generate("first", &["health", "personal"]);
    clinic.generate("second", &["personal", "health"]);
    assert_eq!(tree(&clinic.path("first")), tree(&clinic.path("second")));
    let ids = ids(&set);
    assert_eq!(ids.len(), 3);
    assert!(ids.is_sorted());
}

#[trace("FR-275-AC-8")]
#[test]
fn a_path_that_leaves_the_repository_is_refused() {
    let clinic = Clinic::new();
    for path in [
        "../policy.md",
        "/policy.md",
        "spec/./policy.md",
        "spec//policy.md",
    ] {
        clinic.refuses_run(path, "out", ("invalid_path", "--policy-record", path));
        clinic.refuses_run(POLICY, path, ("invalid_path", "--output-dir", path));
    }
    clinic.refuses_run(
        "spec/none.md",
        "out",
        ("input_unavailable", "--policy-record", "spec/none.md"),
    );
    clinic.refuses_run(
        "spec",
        "out",
        ("input_not_regular", "--policy-record", "spec"),
    );
    clinic.refuses_run(
        "policies/clinic.cedar",
        "out",
        (
            "policy_record_not_found",
            "--policy-record",
            "policies/clinic.cedar",
        ),
    );
    assert!(!clinic.path("out").exists());

    fs::create_dir(clinic.path("out")).expect("an output directory");
    clinic.generate("out", &[]);
    let before = tree(&clinic.path("out"));
    clinic.refuses_run(
        POLICY,
        "out",
        ("output_directory_not_empty", "--output-dir", "out"),
    );
    assert_eq!(tree(&clinic.path("out")), before);
}

#[cfg(unix)]
#[trace("FR-275-AC-8")]
#[test]
fn a_link_out_of_the_repository_is_refused() {
    use std::os::unix::fs::symlink;

    let clinic = Clinic::new();
    let outside = tempfile::tempdir().expect("another directory");
    fs::copy(
        clinic.path("policies/clinic.cedar"),
        outside.path().join("clinic.cedar"),
    )
    .expect("a file outside");
    symlink(outside.path(), clinic.path("linked")).expect("a link");
    clinic.refuses_run(
        POLICY,
        "linked/out",
        ("invalid_path", "--output-dir", "linked/out"),
    );
    clinic.edit(POLICY, "policies/clinic.cedar\n", "linked/clinic.cedar\n");
    clinic.refuses("invalid_path", "policy_file", "linked/clinic.cedar");
    fs::remove_file(clinic.path("linked")).expect("unlinked");
    clinic.edit(POLICY, "linked/clinic.cedar\n", "policies/link.cedar\n");
    symlink("clinic.cedar", clinic.path("policies/link.cedar")).expect("a link");
    clinic.refuses("input_not_regular", "policy_file", "policies/link.cedar");
}

#[trace("FR-275-AC-9", "FR-275-AC-14")]
#[test]
fn a_permission_names_its_asset_in_one_of_two_ways() {
    let both = "verb: view\nresource: ix://example-org/clinic/ASSET-patient-record\nrelationships:\n  - {type: acts_on, target: ASSET-patient-record}\n";
    let acts_on = "verb: view\nrelationships:\n  - {type: acts_on, target: ASSET-patient-record}\n";
    for fields in [
        acts_on,
        "verb: view\nresource: ix://example-org/clinic/ASSET-patient-record\n",
    ] {
        let clinic = Clinic::new();
        clinic.record("PERM-view-record", "permission", fields);
        assert_eq!(
            ids(&clinic.generate("out", &[])),
            ["never-permits:ROLE-billing:view:ASSET-patient-record"]
        );
    }
    let clinic = Clinic::new();
    clinic.record("PERM-view-record", "permission", both);
    clinic.refuses(
        "ambiguous_permission_resource",
        "PERM-view-record.resource",
        "ASSET-patient-record, ix://example-org/clinic/ASSET-patient-record",
    );
}

#[trace("FR-275-AC-9", "FR-275-AC-14")]
#[test]
fn one_cedar_name_stands_for_one_authored_key() {
    let clinic = Clinic::new();
    clinic.record("ASSET-invoice", "asset", "");
    clinic.edit(
        POLICY,
        "  resources:\n",
        "  resources:\n    ASSET-invoice: ClinicApp::Document\n",
    );
    clinic.refuses(
        "duplicate_resource_type",
        "cedar_entities.resources",
        "ClinicApp::Document",
    );

    let clinic = Clinic::new();
    clinic.edit(POLICY, "Role::\"billing\"", "Role::\"clinician\"");
    clinic.refuses(
        "duplicate_role_entity_uid",
        "cedar_entities.roles",
        "ClinicApp::Role::\"clinician\"",
    );

    let clinic = Clinic::new();
    clinic.record(
        "PERM-edit-record",
        "permission",
        "verb: edit\nresource: ix://example-org/clinic/ASSET-patient-record\n",
    );
    clinic.edit(
        POLICY,
        "  actions:\n",
        "  actions:\n    edit: ClinicApp::Action::\"view\"\n",
    );
    clinic.refuses(
        "duplicate_action_entity_uid",
        "cedar_entities.actions",
        "ClinicApp::Action::\"view\"",
    );

    let clinic = Clinic::new();
    clinic.edit(
        POLICY,
        "question_trace_bindings:\n",
        "question_trace_bindings:\n  - {role_id: ROLE-billing, asset_id: ASSET-patient-record, verb: view, trace_ids: [FR-009-AC-1]}\n",
    );
    clinic.refuses(
        "duplicate_question_trace_binding",
        "question_trace_bindings",
        "role ROLE-billing, asset ASSET-patient-record, verb view",
    );
}

#[trace("FR-275-AC-10")]
#[test]
fn a_set_holds_at_most_256_questions() {
    let clinic = Clinic::new();
    let mut roles = String::from("  roles:\n");
    // Billing is the first question, so 255 more reach the limit.
    for number in 1..256 {
        clinic.record(&format!("ROLE-{number:03}"), "role", "");
        writeln!(
            roles,
            "    ROLE-{number:03}: ClinicApp::Role::\"{number:03}\""
        )
        .expect("text");
    }
    clinic.edit(POLICY, "  roles:\n", &roles);
    let set = clinic.generate("full", &[]);
    assert_eq!(ids(&set).len(), 256);
    let files = tree(&clinic.path("full"));
    assert_eq!(files.len(), 259);
    assert!(files.contains_key("policies/000256.cedar"));

    clinic.role("extra", "");
    clinic.refuses("question_budget_exceeded", "questions", "257");
}

#[trace("FR-275-AC-11")]
#[test]
fn a_policy_that_grants_everything_leaves_no_work() {
    let clinic = Clinic::new();
    clinic.record("ROLE-billing", "role", GRANTS_VIEW);
    let set = clinic.generate("out", &[]);
    assert_eq!(set["status"], "no_work");
    assert_eq!(set["questions"], json!([]));
    assert_eq!(set["environments"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        tree(&clinic.path("out")).keys().collect::<Vec<_>>(),
        [
            "inputs/application.cedar",
            "inputs/schema.cedarschema",
            "question-set.json"
        ]
    );
}

#[trace("FR-275-AC-12")]
#[test]
fn a_question_has_only_the_trace_ids_of_its_own_binding() {
    let clinic = Clinic::new();
    clinic.role("auditor", "");
    clinic.edit(
        POLICY,
        "question_trace_bindings:\n",
        "traces_to: [FR-009-AC-1]\nquestion_trace_bindings:\n",
    );
    let set = clinic.generate("out", &[]);
    assert_eq!(
        ids(&set),
        [
            "never-permits:ROLE-auditor:view:ASSET-patient-record",
            "never-permits:ROLE-billing:view:ASSET-patient-record"
        ]
    );
    assert_eq!(set["questions"][0]["traces"], json!([]));
    assert_eq!(
        set["questions"][1]["traces"],
        json!(["FR-001-AC-1", "FR-001-AC-2"])
    );
}

#[trace("FR-275-AC-15")]
#[test]
fn an_environment_binding_supplies_only_change_impact_traces() {
    let clinic = Clinic::new();
    let binding = |resource: &str, ids: &str| {
        format!(
            "  - {{principal_type: ClinicApp::User, action: 'ClinicApp::Action::\"view\"', resource_type: {resource}, trace_ids: [{ids}]}}\n"
        )
    };
    let header = "question_trace_bindings:\n";
    clinic.edit(
        POLICY,
        header,
        &format!(
            "{header}{}{}",
            binding("ClinicApp::Document", "FR-002-AC-2, FR-002-AC-1"),
            binding("ClinicApp::Archive", "FR-003-AC-1")
        ),
    );
    let set = clinic.generate("first", &[]);
    let expected = |resource: &str, ids: &[&str]| {
        json!({
            "principal_type": "ClinicApp::User",
            "action": "ClinicApp::Action::\"view\"",
            "resource_type": resource,
            "trace_ids": ids
        })
    };
    assert_eq!(
        set["change_impact_bindings"],
        json!([
            expected("ClinicApp::Archive", &["FR-003-AC-1"]),
            expected("ClinicApp::Document", &["FR-002-AC-1", "FR-002-AC-2"])
        ])
    );
    assert_eq!(
        set["questions"][0]["traces"],
        json!(["FR-001-AC-1", "FR-001-AC-2"])
    );

    clinic.edit(
        POLICY,
        header,
        &format!("{header}{}", binding("ClinicApp::Archive", "FR-004-AC-1")),
    );
    clinic.refuses(
        "duplicate_question_trace_binding",
        "question_trace_bindings",
        "principal type ClinicApp::User, action ClinicApp::Action::\"view\", resource type ClinicApp::Archive",
    );
}

#[trace("FR-275-AC-16")]
#[test]
fn a_record_that_only_carries_policy_fields_is_not_a_policy() {
    for (field, value) in [("type", "role"), ("object", "role"), ("type", "other")] {
        let clinic = Clinic::new();
        clinic.edit(
            POLICY,
            &format!("{field}: authorization_policy\n"),
            &format!("{field}: {value}\n"),
        );
        clinic.refuses("not_an_authorization_policy", field, value);
    }
}

#[trace("FR-275-AC-17")]
#[test]
fn a_link_to_another_repository_is_not_a_link_to_a_local_record() {
    assert_each_refused(&[
        (
            |clinic| {
                clinic.record(
                    "ROLE-billing",
                    "role",
                    "relationships:\n  - {type: grants, target: ix://other-org/other-repo/PERM-view-record}\n",
                );
            },
            "unresolved_reference",
            "ROLE-billing.grants",
            "ix://other-org/other-repo/PERM-view-record",
        ),
        (
            |clinic| clinic.edit("spec/PERM-view-record.md", "example-org/", "other-org/"),
            "unresolved_reference",
            "PERM-view-record.acts_on",
            "ix://other-org/clinic/ASSET-patient-record",
        ),
        (
            |clinic| {
                clinic.record(
                    "PERM-view-record",
                    "permission",
                    "verb: view\nresource: ix://example-org/other/ASSET-patient-record\n",
                );
            },
            "unresolved_reference",
            "PERM-view-record.resource",
            "ix://example-org/other/ASSET-patient-record",
        ),
        (
            |clinic| clinic.edit("spec/ASSET-patient-record.md", "clinic/", "clinic/spec/"),
            "unresolved_reference",
            "ASSET-patient-record.references",
            "ix://example-org/clinic/spec/CLASS-health",
        ),
        (
            |clinic| clinic.edit(POLICY, "example-org/clinic/", "example-org/"),
            "unresolved_reference",
            "AUTH-POLICY-clinic.governs",
            "ix://example-org/ROLE-clinician",
        ),
        (
            |clinic| fs::remove_file(clinic.path(".git/config")).expect("no origin"),
            "unresolved_reference",
            "AUTH-POLICY-clinic.governs",
            "ix://example-org/clinic/ROLE-clinician",
        ),
    ]);

    // The refusal says what was compared and where it comes from.
    let clinic = Clinic::new();
    clinic.edit(POLICY, "example-org/clinic/", "other-org/clinic/");
    let foreign = (
        "unresolved_reference",
        "AUTH-POLICY-clinic.governs",
        "ix://other-org/clinic/ROLE-clinician",
    );
    let refusal = clinic.refuses_watch(POLICY, "out", &[], foreign);
    assert!(
        refusal.contains("this repository is example-org/clinic, by its git origin remote"),
        "{refusal}"
    );
    fs::remove_file(clinic.path(".git/config")).expect("no origin");
    let refusal = clinic.refuses_watch(POLICY, "out", &[], foreign);
    assert!(
        refusal.contains("this repository has no git origin remote"),
        "{refusal}"
    );

    let clinic = Clinic::new();
    clinic.edit(
        "spec/ROLE-clinician.md",
        "example-org/clinic",
        "Example-Org/Clinic",
    );
    assert_eq!(
        ids(&clinic.generate("out", &[])),
        ["never-permits:ROLE-billing:view:ASSET-patient-record"]
    );
}

/// With another role to ask about, a foreign grant did not empty the set: it
/// dropped the billing question and excused billing in the auditor's, so an
/// application policy that lets billing in was reported as holding.
#[trace("FR-275-AC-17")]
#[test]
fn a_foreign_grant_does_not_make_a_role_a_granting_role() {
    let clinic = Clinic::new();
    clinic.role("auditor", "");
    let two = [
        "never-permits:ROLE-auditor:view:ASSET-patient-record",
        "never-permits:ROLE-billing:view:ASSET-patient-record",
    ];
    assert_eq!(ids(&clinic.generate("before", &[])), two);
    clinic.record(
        "ROLE-billing",
        "role",
        "relationships:\n  - {type: grants, target: ix://other-org/other-repo/PERM-view-record}\n",
    );
    clinic.refuses(
        "unresolved_reference",
        "ROLE-billing.grants",
        "ix://other-org/other-repo/PERM-view-record",
    );
}

#[trace("FR-275-AC-18")]
#[test]
fn a_damaged_classification_link_is_refused_on_an_unmapped_asset() {
    let refusal = ("invalid_record", "id", "ASSET-lab");
    let shapes: [fn(&Clinic); 4] = [
        |clinic| {
            clinic.record(
                "ASSET-lab",
                "asset",
                "relationships: {type: references, target: CLASS-health}\n",
            );
        },
        |clinic| {
            clinic.record(
                "ASSET-lab",
                "asset",
                "relationships:\n  - {type: references, to: CLASS-health}\n",
            );
        },
        |clinic| {
            clinic.record(
                "ASSET-lab",
                "asset",
                "relationships:\n  - {type: references, target: [CLASS-health]}\n",
            );
        },
        |clinic| {
            clinic.record(
                "ASSET-lab",
                "asset",
                "relationships:\n  - {type: reference, target: CLASS-health}\n",
            );
        },
    ];
    assert_each_refused(&shapes.map(|shape| (shape, refusal.0, refusal.1, refusal.2)));
}

#[trace("FR-275-AC-24")]
#[test]
fn a_record_file_that_was_cut_off_is_refused() {
    let whole = Clinic::new();
    let length = fs::read(whole.path("spec/PERM-view-record.md"))
        .expect("permission record")
        .len();
    for kept in [0, 1, 2, 3, length / 2] {
        let clinic = Clinic::new();
        let path = clinic.path("spec/PERM-view-record.md");
        let text = fs::read(&path).expect("permission record");
        fs::write(&path, text.get(..kept).expect("first bytes")).expect("cut the record");
        let result = clinic.run(POLICY, "out/questions", &[]);
        assert_ne!(result.status.code(), Some(0), "{kept} bytes");
        let diagnostics: Value =
            serde_json::from_str(&stderr(&result)).expect("one JSON diagnostic list");
        let context = &diagnostics[0]["context"];
        assert_eq!(context["refusal"], "unreadable_record", "{diagnostics}");
        let value = context["value"].as_str().expect("path of the record");
        assert!(value.ends_with("spec/PERM-view-record.md"), "{value}");
    }
}

#[trace("FR-275-AC-19")]
#[test]
fn a_watched_category_is_one_that_the_module_declares() {
    let mut clinic = Clinic::new();
    let cases = [
        (vec!["helth"], "helth"),
        (vec!["health,financial"], "health,financial"),
        (vec!["health", "finacial"], "finacial"),
        (vec!["genetic"], "genetic"),
    ];
    let accepted: Vec<_> = cases
        .iter()
        .filter(|(watched, value)| clinic.run(POLICY, value, watched).status.success())
        .map(|(_, value)| *value)
        .collect();
    assert_eq!(accepted, [""; 0]);
    for (watched, value) in cases {
        let expected = ("unknown_watched_category", "--watch", value);
        let refusal = clinic.refuses_watch(POLICY, "out", &watched, expected);
        assert!(refusal.contains("health, personal, financial"), "{refusal}");
        assert!(!clinic.path("out").exists());
    }

    let modules = tempfile::tempdir().expect("another module set");
    copy_tree(&fixtures().join("modules"), modules.path());
    let schema = modules
        .path()
        .join("spec-objects-security/schemas/DataClassificationFrontmatter.json");
    let text = fs::read_to_string(&schema).expect("the contract");
    fs::write(&schema, text.replace("\"personal\"", "\"genetic\"")).expect("another vocabulary");
    clinic.modules = modules.path().to_path_buf();
    assert_eq!(
        clinic.generate("genetic", &["genetic"])["status"],
        "no_work"
    );
    clinic.refuses_watch(
        POLICY,
        "out",
        &["personal"],
        ("unknown_watched_category", "--watch", "personal"),
    );
}

#[trace("FR-275-AC-20")]
#[test]
fn a_verb_role_or_asset_that_the_mapping_leaves_out_is_refused() {
    assert_each_refused(&[
        (
            |clinic| {
                clinic.record(
                    "PERM-delete-record",
                    "permission",
                    "verb: delete\nrelationships:\n  - {type: acts_on, target: ASSET-patient-record}\n",
                );
            },
            "unmapped_permission_verb",
            "cedar_entities.actions",
            "delete",
        ),
        (
            |clinic| {
                clinic.record("ROLE-auditor", "role", "");
                clinic.edit(
                    POLICY,
                    "relationships:\n",
                    "relationships:\n  - {type: governs, target: ix://example-org/clinic/ROLE-auditor}\n",
                );
            },
            "unmapped_governed_role",
            "cedar_entities.roles",
            "ROLE-auditor",
        ),
        (
            |clinic| {
                clinic.record("ASSET-invoice", "asset", "");
                clinic.edit(
                    POLICY,
                    "  resources:\n",
                    "  resources:\n    ASSET-invoice: ClinicApp::Invoice\n",
                );
            },
            "unclassified_mapped_asset",
            "cedar_entities.resources",
            "ASSET-invoice",
        ),
    ]);
}

#[trace("FR-275-AC-21")]
#[test]
fn an_asset_that_nothing_is_asked_about_is_named_on_stderr() {
    let clinic = Clinic::new();
    assert_eq!(clinic.notices("plain", &[]), []);

    clinic.record("ASSET-shelf", "asset", "");
    clinic.record("CLASS-public", "data_classification", "");
    clinic.record(
        "ASSET-map",
        "asset",
        "relationships:\n  - {type: references, target: CLASS-public}\n",
    );
    clinic.record(
        "CLASS-financial",
        "data_classification",
        "regulated_categories: [financial]\n",
    );
    clinic.record(
        "ASSET-invoice",
        "asset",
        "relationships:\n  - {type: references, target: CLASS-financial}\n",
    );
    clinic.edit(
        "spec/ASSET-patient-record.md",
        "relationships:\n",
        "relationships:\n  - {type: reference, target: ix://other-org/shared/CLASS-health}\n",
    );
    let notice = |code: &str, asset: &str| (code.to_owned(), asset.to_owned());
    assert_eq!(
        clinic.notices("left-out", &[]),
        [
            notice("unwatched_asset", "ASSET-invoice"),
            notice("unwatched_asset", "ASSET-map"),
            notice("unresolved_asset_link", "ASSET-patient-record"),
            notice("unclassified_asset", "ASSET-shelf"),
        ]
    );
}

/// A role that the policy does not know is in no question, also when a grant
/// makes it look harmless.
#[trace("FR-275-AC-23")]
#[test]
fn a_role_that_the_policy_does_not_name_is_named_on_stderr() {
    let clinic = Clinic::new();
    clinic.record("ROLE-auditor", "role", "");
    clinic.record("ROLE-porter", "role", GRANTS_VIEW);
    let notice = |role: &str| ("unmapped_role".to_owned(), role.to_owned());
    assert_eq!(
        clinic.notices("out", &[]),
        [notice("ROLE-auditor"), notice("ROLE-porter")]
    );
}

#[trace("FR-275-AC-22")]
#[test]
fn a_record_with_a_misspelled_type_is_refused() {
    let wrong: Vec<_> = [
        ("asset", "assett"),
        ("permission", "permision"),
        ("role", "roles"),
        ("data_classification", "classification"),
        ("authorization_policy", "policy"),
    ]
    .into_iter()
    .filter(|(object, kind)| {
        let clinic = Clinic::new();
        clinic.write(
            "spec/EXTRA-1.md",
            &format!("---\nid: EXTRA-1\ntitle: EXTRA-1\ntype: {kind}\nobject: {object}\n---\n\n# EXTRA-1\n"),
        );
        let output = clinic.run(POLICY, "out", &[]);
        let text = stderr(&output);
        output.status.success()
            || ["mismatched_record_type", "EXTRA-1.type", "EXTRA-1.md"]
                .into_iter()
                .chain([*object, *kind])
                .any(|part| !text.contains(part))
    })
    .collect();
    assert_eq!(wrong, [("", ""); 0]);
}
