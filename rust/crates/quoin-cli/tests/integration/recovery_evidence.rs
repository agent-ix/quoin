// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin recovery-evidence` over signed drill records (FR-306).

#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "fixture and result assertions"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use serde_json::{Value, json};
use ssh_key::private::Ed25519Keypair;
use ssh_key::{HashAlg, LineEnding, PrivateKey};

use super::access_modules;
use super::recovery::{Files, copy, record, remove, replace, shared, system};

const AT: &str = "2026-12-10T00:00:00Z";
const APP: &str = "ix://example/plant/APP";
const DRILL: &str = "DRL-APP.md";
const LESSONS: &str =
    "\n## Corrective Actions\n\n| Action | Reference |\n|---|---|\n| Label the key | RUN |\n";

fn key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

/// The line of a signers file that trusts `seed`.
fn trusted(name: &str, seed: u8) -> String {
    let public = key(seed).public_key().to_openssh().expect("public key");
    format!("{name} {public}\n")
}

/// The signature section of `text`, signed for `system`.
fn block(text: &str, system: &str, seed: u8) -> String {
    let namespace = format!("quoin-recovery-drill:{system}");
    let pem = key(seed)
        .sign(&namespace, HashAlg::Sha512, text.as_bytes())
        .expect("sign")
        .to_pem(LineEnding::LF)
        .expect("armor");
    format!("\n## Signature\n\n```text\n{pem}```\n")
}

fn sign_for(files: &mut Files, name: &str, system: &str, seed: u8) {
    let (_, text) = files
        .iter_mut()
        .find(|(file, _)| file == name)
        .expect("fixture file");
    let signature = block(text, system, seed);
    text.push_str(&signature);
}

fn sign(files: &mut Files) {
    sign_for(files, DRILL, APP, 1);
}

/// One system whose drill lists a lesson and is not yet signed.
fn unsigned() -> Files {
    let mut files = shared(&[(1, "APP")]);
    files.extend(system("APP", &[]));
    let (_, drill) = files
        .iter_mut()
        .find(|(file, _)| file == DRILL)
        .expect("drill");
    drill.push_str(LESSONS);
    files
}

fn signed() -> Files {
    let mut files = unsigned();
    sign(&mut files);
    files
}

/// Stand-ins for the types of the operational module and for two clause packs.
fn modules(scratch: &Path) -> Vec<PathBuf> {
    let text = |key: &str| json!({"from": "frontmatter_field", "path": [key], "required": false});
    let types = json!({
        "name": "drill-types", "version": "1.0.0", "manifest_version": "1.0.0",
        "evidence_kinds": {"recovery-drill": {"description": "A drill.", "facts": {
            "plan": "p", "backup_check": "b", "timed_restore": "t", "lessons": "l"}}},
        "semantic": {"package": "example/drill-types", "contract_version": "1.0.0",
            "exports": ["recovery_drill"], "targets": ["json-schema", "markdown"],
            "mappings": ["relationships"]},
        "edge_types": {
            "follows": {"description": "f", "category": "traceability"},
            "restores_from": {"description": "r", "category": "traceability"}},
        "object_types": [{
            "name": "recovery_drill", "data_schema": {"type": "object"},
            "allowed_links": {"follows": ["*"], "restores_from": ["*"]},
            "body_extraction": {"yield_pattern": {"match": {
                "result": text("result"),
                "corrective_actions":
                    {"from": "section_body", "after_heading": "Corrective Actions",
                     "required": false}}}},
            "provides": {"recovery-drill": {
                "plan": {"link": "follows"}, "backup_check": {"link": "restores_from"},
                "timed_restore": {"field": "result", "is": ["passed"]},
                "lessons": "corrective_actions"}},
        }],
    });
    let clause = |id: &str, facts: &[&str]| {
        json!({"id": id, "force": "mandatory", "subjects": [], "obligatedActors": [],
            "approvalRoles": [], "styles": {}, "expectedOutputs": ["drill-record"],
            "needs": {"drill-record": {"recovery-drill": facts}}})
    };
    let clauses = json!({
        "schemaVersion": "clause-set-v1", "authority": "example", "id": "recovery",
        "title": "Recovery", "version": "1",
        "rights": {"structure": "citation_only", "text": "original", "clearance_ref": null,
            "licence": "Original"},
        "outputCatalog": {"drill-record": {"kind": "record", "description": "A drill."}},
        "clauses": [
            clause("all", &["plan", "backup_check", "timed_restore", "lessons"]),
            clause("backup", &["backup_check"]),
        ],
    });
    let pack = json!({"name": "drill-clauses", "version": "1.0.0", "manifest_version": "1.0.0",
        "clause_sets": ["clauses.json"]});
    let mut roots = access_modules::roots(scratch, &[]);
    for (name, manifest) in [("drill-types", &types), ("drill-clauses", &pack)] {
        let root = scratch.join(name);
        fs::create_dir_all(&root).expect("module root");
        fs::write(root.join("manifest.yaml"), manifest.to_string()).expect("manifest");
        roots.push(root);
    }
    fs::write(
        scratch.join("drill-clauses/clauses.json"),
        clauses.to_string(),
    )
    .expect("clauses");
    roots
}

fn run(files: &Files, system: &str, signers: &str, at: &str) -> Output {
    let scratch = tempfile::tempdir().expect("scratch");
    let root = scratch.path().join("member");
    fs::create_dir_all(&root).expect("member");
    for (name, text) in files {
        fs::write(root.join(name), text).expect("record");
    }
    let allowed = scratch.path().join("allowed_signers");
    fs::write(&allowed, signers).expect("signers");
    let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
    command
        .args(["recovery-evidence", system, "--as-of", at, "--signers"])
        .arg(&allowed)
        .arg("--repo")
        .arg(format!("example/plant={}", root.display()));
    for module in modules(scratch.path()) {
        command.arg("--module").arg(module);
    }
    command.output().expect("run quoin")
}

fn answered(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn answer_at(files: &Files, at: &str) -> Value {
    answered(&run(files, "APP", &trusted("ops@example.invalid", 1), at))
}

fn answer(files: &Files) -> Value {
    answer_at(files, AT)
}

fn drill<'a>(answer: &'a Value, id: &str) -> &'a Value {
    answer["drills"]
        .as_array()
        .expect("drills")
        .iter()
        .find(|drill| drill["record"] == format!("ix://example/plant/{id}"))
        .expect("the drill is listed")
}

fn reasons(answer: &Value, id: &str) -> Vec<String> {
    drill(answer, id)["reasons"]
        .as_array()
        .expect("reasons")
        .iter()
        .map(|reason| reason["code"].as_str().expect("code").to_owned())
        .collect()
}

/// Nothing counts, no clause holds a record and `DRL-APP` says why.
fn refused(answer: &Value, code: &str) {
    assert!(answer["counted"].is_null(), "{code}: {answer:#}");
    assert!(
        reasons(answer, "DRL-APP").contains(&code.to_owned()),
        "{code}: {answer:#}"
    );
    for clause in answer["clauses"].as_array().expect("clauses") {
        assert!(clause["record"].is_null(), "{code}: {clause:#}");
        assert_eq!(clause["missing"], clause["needs"], "{code}");
    }
}

fn missing(answer: &Value, clause: &str) -> Value {
    answer["clauses"]
        .as_array()
        .expect("clauses")
        .iter()
        .find(|entry| entry["clause"] == clause)
        .expect("clause")["missing"]
        .clone()
}

#[test]
#[trace("FR-306-AC-1", "FR-306-AC-8")]
fn a_passed_signed_drill_is_evidence_for_each_clause_that_asks() {
    let answer = answer(&signed());
    assert_eq!(answer["counted"]["record"], "ix://example/plant/DRL-APP");
    assert_eq!(answer["counted"]["signed_by"], "ops@example.invalid");
    assert_eq!(
        answer["counted"]["parts"],
        json!(["backup_check", "lessons", "plan", "timed_restore"])
    );
    // What was read beside the signed record is named, as nobody signed it.
    assert_eq!(
        answer["counted"]["unsigned_records"],
        json!(
            ["APP", "BKP-APP", "LEAD", "RTG-APP", "RUN"]
                .map(|id| format!("ix://example/plant/{id}"))
        )
    );
    assert_eq!(drill(&answer, "DRL-APP")["counts"], true);
    assert_eq!(reasons(&answer, "DRL-APP"), Vec::<String>::new());
    let clauses = answer["clauses"].as_array().expect("clauses");
    assert_eq!(clauses.len(), 2);
    for clause in clauses {
        assert_eq!(clause["record"], "ix://example/plant/DRL-APP");
        assert_eq!(clause["missing"], json!([]));
        assert_eq!(clause["decision"], "for_a_person");
    }
    assert_eq!(answer["gaps"], json!([]), "{answer:#}");
}

#[test]
#[trace("FR-306-AC-2")]
fn an_unsigned_or_changed_record_never_counts() {
    refused(&answer(&unsigned()), "unsigned");

    // Each edit of a signed record, the smallest included.
    for (from, to) in [
        (
            "measured_downtime_minutes: 150",
            "measured_downtime_minutes: 15",
        ),
        ("environment: sandbox", "environment: sandbox "),
        ("| Label the key |", "| Label the keys |"),
        ("# DRL-APP\n", "# DRL-APP\n\n"),
        ("performed_by", "performed_by "),
    ] {
        let mut files = signed();
        replace(&mut files, DRILL, from, to);
        refused(&answer(&files), "changed_since_signed");
    }

    let mut files = signed();
    let (_, text) = files.iter_mut().find(|(f, _)| f == DRILL).expect("drill");
    *text = text.replace('\n', "\r\n");
    refused(&answer(&files), "changed_since_signed");

    let mut files = signed();
    let (_, text) = files.iter_mut().find(|(f, _)| f == DRILL).expect("drill");
    text.push_str("\nAlso restored the billing data.\n");
    refused(&answer(&files), "unreadable_signature");

    let mut files = signed();
    sign(&mut files);
    refused(&answer(&files), "unreadable_signature");

    for (from, to) in [
        (
            "-----BEGIN SSH SIGNATURE-----\n",
            "-----BEGIN SSH SIGNATURE-----\nAAAA\n",
        ),
        ("```text\n", ""),
        (
            "-----END SSH SIGNATURE-----\n```\n",
            "-----END SSH SIGNATURE-----\n",
        ),
    ] {
        let mut files = signed();
        replace(&mut files, DRILL, from, to);
        refused(&answer(&files), "unreadable_signature");
    }

    let mut files = unsigned();
    let (_, text) = files.iter_mut().find(|(f, _)| f == DRILL).expect("drill");
    text.push_str("\n## Signature\n\n```text\n```\n");
    refused(&answer(&files), "unreadable_signature");
}

/// A fence of four backticks ends the block for the record reader, and the
/// signature reader passes over all that stands before the signature.
#[test]
#[trace("FR-306-AC-2")]
fn text_put_into_the_signature_block_is_not_read_as_signed() {
    for added in [
        LESSONS,
        "\n## Steps\n\n| Step | Result | Finished At |\n|---|---|---|\n| Restore | passed | x |\n",
        "\n## Relationships\n\n| Name | Verb | Target |\n|---|---|---|\n\
         | n | restores_from | BKP-APP |\n",
    ] {
        let mut files = signed();
        replace(
            &mut files,
            DRILL,
            "```text\n-----BEGIN",
            &format!("```text\n````\n{added}\n```text\n-----BEGIN"),
        );
        refused(&answer(&files), "unreadable_signature");
    }
}

#[test]
#[trace("FR-306-AC-5")]
fn a_drill_that_is_not_read_as_one_hides_the_earlier_pass() {
    let later = "result: failed\nended: 2026-12-05T04:30Z\n";
    for (object, links) in [
        ("recovery-drill", vec![("drills", "APP")]),
        ("recovery-drill", vec![]),
        ("note", vec![("drills", "APP")]),
    ] {
        let mut files = signed();
        let (name, text) = record("DRL-TYPO", "recovery_drill", later, &links, "");
        let kind = if object == "note" {
            "note"
        } else {
            "recovery_drill"
        };
        let text = text
            .replace("type: recovery_drill\n", &format!("type: {kind}\n"))
            .replace("object: recovery_drill\n", &format!("object: {object}\n"));
        files.push((name, text));
        refused(&answer(&files), "records_hidden");
    }
}

#[test]
#[trace("FR-306-AC-2", "FR-306-AC-1")]
fn a_record_signed_with_windows_line_ends_or_blank_lines_counts() {
    // Signed as written with CRLF.
    let mut files = unsigned();
    let (_, text) = files.iter_mut().find(|(f, _)| f == DRILL).expect("drill");
    *text = text.replace('\n', "\r\n");
    sign(&mut files);
    assert!(!answer(&files)["counted"].is_null(), "{:#}", answer(&files));

    // More blank lines before the heading than one are not signed either.
    let mut files = signed();
    replace(&mut files, DRILL, "\n## Signature", "\n\n\n## Signature");
    assert!(!answer(&files)["counted"].is_null());
}

#[test]
#[trace("FR-306-AC-3")]
fn only_a_trusted_key_counts() {
    let mut files = unsigned();
    sign_for(&mut files, DRILL, APP, 2);
    refused(&answer(&files), "unknown_signer");

    // A trusted key that is limited to another system.
    let line = trusted("ops", 1).replacen(
        "ops ",
        "ops namespaces=\"quoin-recovery-drill:ix://example/plant/DB\" ",
        1,
    );
    refused(
        &answered(&run(&signed(), "APP", &line, AT)),
        "unknown_signer",
    );
    let line = trusted("ops", 1).replacen(
        "ops ",
        "ops namespaces=\"other,quoin-recovery-drill:ix://example/plant/*\" ",
        1,
    );
    let counted = answered(&run(&signed(), "APP", &line, AT));
    assert_eq!(counted["counted"]["signed_by"], "ops");

    for signers in [
        String::new(),
        "# nobody\n".to_owned(),
        trusted("ops", 1).replacen("ops ", "ops valid-before=\"20250101\" ", 1),
        trusted("ops", 1).replacen("ops ", "ops cert-authority ", 1),
        "ops ssh-rsa AAAAB3NzaC1yc2E=\n".to_owned(),
        "ops ssh-ed25519 notakey\n".to_owned(),
        format!("{}broken\n", trusted("ops", 1)),
    ] {
        let output = run(&signed(), "APP", &signers, AT);
        assert!(!output.status.success(), "{signers:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("invalid_signers"),
            "{signers:?}"
        );
    }
}

#[test]
#[trace("FR-306-AC-4")]
fn a_drill_of_another_system_does_not_count_for_this_one() {
    let mut files = shared(&[(1, "APP"), (2, "DB")]);
    files.extend(system("APP", &[]));
    files.extend(system("DB", &[]));
    remove(&mut files, DRILL);
    sign_for(&mut files, "DRL-DB.md", "ix://example/plant/DB", 1);
    let other = answer(&files);
    assert!(other["counted"].is_null(), "{other:#}");
    assert!(reasons(&other, "DRL-DB").contains(&"drill_of_another_system".to_owned()));
    assert!(other["gaps"].to_string().contains("no_drill"));

    // Signed for one system and then pointed at, or copied to, another.
    let mut files = unsigned();
    sign_for(&mut files, DRILL, "ix://example/plant/DB", 1);
    refused(&answer(&files), "signed_for_something_else");

    // Another repository, where the same ids are other systems.
    let mut files = unsigned();
    sign_for(&mut files, DRILL, "ix://example/other/APP", 1);
    refused(&answer(&files), "signed_for_something_else");
}

/// An unsigned system with one change, then signed.
fn changed_then_signed(from: &str, to: &str) -> Files {
    let mut files = unsigned();
    replace(&mut files, DRILL, from, to);
    sign(&mut files);
    files
}

#[test]
#[trace("FR-306-AC-5")]
fn a_signed_drill_that_did_not_succeed_does_not_count() {
    for (from, to, code) in [
        ("result: passed", "result: failed", "last_drill_failed"),
        (
            "| Check | passed |",
            "| Check | not-run |",
            "passed_drill_with_unpassed_step",
        ),
        (
            "| Restore | passed |",
            "| Restore | failed |",
            "passed_drill_with_unpassed_step",
        ),
        (
            "measured_downtime_minutes: 150",
            "measured_downtime_minutes: 241",
            "drill_over_target",
        ),
        (
            "measured_data_loss_minutes: 10",
            "measured_data_loss_minutes: 16",
            "drill_over_target",
        ),
        ("end: 2027-05-30", "end: 2030-01-01", "drill_valid_too_long"),
        (
            "start: 2026-12-01,",
            "start: 2027-01-01,",
            "drill_not_in_effect",
        ),
        (
            "ended: 2026-12-01T04:30Z",
            "ended: 2027-12-01T04:30Z",
            "drill_in_future",
        ),
        (
            "ended: 2026-12-01T04:30Z",
            "ended: soon",
            "unreadable_value",
        ),
        (
            "result: passed\n",
            "result: failed\nresult: passed\n",
            "repeated_key",
        ),
    ] {
        refused(&answer(&changed_then_signed(from, to)), code);
    }

    // Stale: the same signed drill, asked about after its validity.
    refused(&answer_at(&signed(), "2027-06-01"), "drill_expired");
    // Future-dated: asked about before it ran.
    refused(&answer_at(&signed(), "2026-11-01"), "drill_in_future");
}

#[test]
#[trace("FR-306-AC-5")]
fn an_earlier_pass_does_not_count_after_a_later_drill() {
    let later = |result: &str| {
        let mut files = unsigned();
        copy(
            &mut files,
            DRILL,
            "DRL-LATER",
            &[
                ("ended: 2026-12-01T04:30Z", "ended: 2026-12-05T04:30Z"),
                ("result: passed", result),
            ],
        );
        sign(&mut files);
        files
    };
    // The later drill failed, and was not even signed.
    let answer_failed = answer(&later("result: failed"));
    refused(&answer_failed, "superseded");
    assert!(reasons(&answer_failed, "DRL-LATER").contains(&"unsigned".to_owned()));

    // Of two that ended at once, neither counts.
    let mut files = unsigned();
    copy(&mut files, DRILL, "DRL-TWIN", &[]);
    sign(&mut files);
    sign_for(&mut files, "DRL-TWIN.md", APP, 1);
    refused(&answer(&files), "tied_drills");

    // A later drill that cannot be placed.
    let mut files = signed();
    files.push(record(
        "DRL-LOST",
        "recovery_drill",
        "result: failed\nended: 2026-12-05T04:30Z\n",
        &[],
        "",
    ));
    refused(&answer(&files), "records_hidden");

    let mut files = signed();
    files.push((
        "broken.md".to_owned(),
        "---\nid: DRL-X\nobject: recovery_drill\n  bad: [\n---\n".to_owned(),
    ));
    refused(&answer(&files), "records_hidden");
}

#[test]
#[trace("FR-306-AC-6")]
fn a_part_that_the_records_do_not_bear_out_is_missing() {
    let mut files = shared(&[(1, "APP")]);
    files.extend(system("APP", &[]));
    sign(&mut files);
    let no_lessons = answer(&files);
    assert_eq!(missing(&no_lessons, "all"), json!(["lessons"]));
    assert_eq!(missing(&no_lessons, "backup"), json!([]));

    // An empty table is no lesson.
    let mut files = unsigned();
    replace(&mut files, DRILL, "| Label the key | RUN |\n", "");
    sign(&mut files);
    assert_eq!(missing(&answer(&files), "all"), json!(["lessons"]));

    for (from, to) in [
        ("check_result: passed", "check_result: failed"),
        ("checked_on: 2026-12-01", "checked_on: 2027-12-01"),
        ("checked_on: 2026-12-01\ncheck_result: passed\n", ""),
        // Too old to be of the copy that was restored, and after the restore.
        ("checked_on: 2026-12-01", "checked_on: 2015-01-01"),
        ("checked_on: 2026-12-01", "checked_on: 2026-10-26"),
        ("checked_on: 2026-12-01", "checked_on: 2026-12-02"),
        ("retention_days: 35\n", ""),
    ] {
        let mut files = signed();
        replace(&mut files, "BKP-APP.md", from, to);
        let unchecked = answer(&files);
        assert_eq!(missing(&unchecked, "all"), json!(["backup_check"]), "{to}");
        assert_eq!(
            missing(&unchecked, "backup"),
            json!(["backup_check"]),
            "{to}"
        );
        let clauses = unchecked["clauses"].as_array().expect("clauses");
        assert!(clauses.iter().any(|clause| clause["record"].is_null()));
    }

    // As old as copies are kept is still of a kept copy.
    let mut files = signed();
    replace(
        &mut files,
        "BKP-APP.md",
        "checked_on: 2026-12-01",
        "checked_on: 2026-10-27",
    );
    assert_eq!(missing(&answer(&files), "all"), json!([]));

    // The runbook restores the system before what it needs.
    let mut files = shared(&[(2, "DB"), (1, "APP")]);
    files.extend(system("APP", &["DB"]));
    files.extend(system("DB", &[]));
    let (_, text) = files.iter_mut().find(|(f, _)| f == DRILL).expect("drill");
    text.push_str(LESSONS);
    sign(&mut files);
    assert_eq!(missing(&answer(&files), "all"), json!(["plan"]));
}

#[test]
#[trace("FR-306-AC-7")]
fn an_imported_result_signed_with_the_clients_key_counts() {
    let mut files = unsigned();
    replace(
        &mut files,
        DRILL,
        "record_source: exercise",
        "record_source: imported",
    );
    sign_for(&mut files, DRILL, APP, 9);
    let answer = answered(&run(
        &files,
        "APP",
        &format!(
            "{}{}",
            trusted("ops", 1),
            trusted("backup-product@client.invalid", 9)
        ),
        AT,
    ));
    assert_eq!(answer["counted"]["record_source"], "imported");
    assert_eq!(
        answer["counted"]["signed_by"],
        "backup-product@client.invalid"
    );
}

/// The committed sample: signed with `ssh-keygen -Y sign`, read with the record
/// types of the operational module from its own checkout.
#[test]
#[trace("FR-306-AC-1")]
fn the_sample_drill_signed_by_ssh_keygen_is_evidence_with_the_real_types() {
    let checkout = std::env::var_os("SPEC_OBJECTS_OPERATIONAL_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-operational"),
        PathBuf::from,
    );
    assert!(
        checkout.join("spec_objects_operational").is_dir(),
        "spec-objects-operational checkout: set SPEC_OBJECTS_OPERATIONAL_DIR"
    );
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recovery-evidence");
    let scratch = tempfile::tempdir().expect("scratch");
    // The clause pack stand-in; the types come from the module itself.
    let clauses = modules(scratch.path()).pop().expect("clause pack stand-in");
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["recovery-evidence", "AST-001", "--as-of", AT, "--signers"])
        .arg(sample.join("sample_signers"))
        .arg("--repo")
        .arg(format!(
            "example-org/example-kb={}",
            sample.join("spec").display()
        ))
        .arg("--module")
        .arg(checkout.join("spec_objects_operational"))
        .arg("--module")
        .arg(checkout.join("tests/fixtures/modules/spec-objects-operational-test-governance"))
        .arg("--module")
        .arg(clauses)
        .output()
        .expect("run quoin");
    let answer = answered(&output);
    assert_eq!(
        answer["counted"]["signed_by"], "sample-signer@example.invalid",
        "{answer:#}"
    );
    assert_eq!(missing(&answer, "all"), json!([]), "{answer:#}");
}
