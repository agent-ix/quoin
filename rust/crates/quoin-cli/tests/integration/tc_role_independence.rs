// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin role-independence` over the records of a project (FR-299), with the
//! `spec-objects-safety` module at the pin of `default-modules.yaml`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::LazyLock;

use ix_trace_rs::trace;
use quoin_modules::{GitResolver, GixResolver, MarketplaceManifest, Revision, Source};
use serde_json::{Value, json};
use tempfile::TempDir;

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");
const POLICY_ID: &str = "RAIL-SOFTWARE-INDEPENDENCE";

/// The module folder of `spec-objects-safety` at the pinned ref, read from the
/// checkout beside this repository or `SPEC_OBJECTS_SAFETY_DIR`.
static MODULE: LazyLock<(TempDir, PathBuf)> = LazyLock::new(|| {
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).expect("default modules");
    let entry = manifest
        .entries
        .iter()
        .find(|entry| entry.name.as_str() == "spec-objects-safety")
        .expect("a default module");
    let Source::GitSubdir {
        path,
        r#ref: Some(pin),
        ..
    } = &entry.source
    else {
        panic!("a pinned folder of a repository: {:?}", entry.source);
    };
    let checkout = std::env::var_os("SPEC_OBJECTS_SAFETY_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-safety"),
        PathBuf::from,
    );
    let cache = tempfile::tempdir().unwrap();
    let module = install(&checkout, pin, path, cache.path());
    (cache, module)
});

/// The folder `path` of `checkout` at `pin`, installed below `cache`. A commit
/// that only a remote branch of the checkout holds is served through a bare
/// repository that borrows the checkout's objects and gives it a branch.
fn install(checkout: &Path, pin: &str, path: &str, cache: &Path) -> PathBuf {
    let resolve = |from: &Path, into: &str| {
        GixResolver::new(cache.join(into))
            .resolve(from.to_str().unwrap(), Revision::Ref(pin), Some(path))
            .map(|installed| installed.dir)
    };
    if let Ok(module) = resolve(checkout, "direct") {
        return module;
    }
    let commit = git(
        checkout,
        &["rev-parse", "--verify", &format!("{pin}^{{commit}}")],
    );
    let objects = git(
        checkout,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
    );
    let borrowed = cache.join("borrowed.git");
    git(cache, &["init", "--quiet", "--bare", "borrowed.git"]);
    fs::write(
        borrowed.join("objects/info/alternates"),
        format!("{objects}\n"),
    )
    .unwrap();
    git(&borrowed, &["update-ref", "refs/heads/pinned", &commit]);
    git(&borrowed, &["symbolic-ref", "HEAD", "refs/heads/pinned"]);
    resolve(&borrowed, "from-borrowed").expect("the safety checkout has the pinned ref")
}

/// The trimmed output of a `git` command in `dir`, which must succeed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.org",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} in {}: {}",
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[trace("FR-299-AC-7")]
#[test]
fn tc_2993_012_a_pin_that_only_a_remote_branch_holds_is_installed() {
    let checkout = tempfile::tempdir().unwrap();
    let dir = checkout.path();
    git(dir, &["init", "--quiet", "--initial-branch=main"]);
    git(dir, &["commit", "--quiet", "--allow-empty", "-m", "base"]);
    let base = git(dir, &["rev-parse", "HEAD"]);
    fs::create_dir(dir.join("module")).unwrap();
    fs::write(dir.join("module/manifest.yaml"), "name: pinned\n").unwrap();
    git(dir, &["add", "module"]);
    git(dir, &["commit", "--quiet", "-m", "pinned"]);
    let pin = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["update-ref", "refs/remotes/origin/main", &pin]);
    git(dir, &["reset", "--quiet", "--hard", &base]);
    let cache = tempfile::tempdir().unwrap();
    let module = install(dir, &pin, "module", cache.path());
    assert!(module.join("manifest.yaml").is_file());
}

/// The section that the module's skeleton ends with.
const PROPERTIES: &str = "\n## Properties\n\n| Field | Type | Multiplicity | Constraints |\n| --- | --- | --- | --- |\n| record_id | UUID | 1..1 | identity |\n";

/// `(person, identity, organisation, unit, reports to)`.
type Person = [&'static str; 5];
/// `(role, person, approval)`.
type Role = [&'static str; 3];

fn people() -> Vec<Person> {
    [
        ["pat", "Example Rail", "Software", "none"],
        ["rea", "Example Rail", "Software", "pat"],
        ["des", "Example Rail", "Software", "pat"],
        ["tia", "Example Rail", "Test", "pat"],
        ["ver", "Example Rail", "Safety", "hana"],
        ["val", "Example Rail", "Safety", "hana"],
        ["hana", "Example Rail", "Safety", "none"],
        ["ass", "Example Assessors", "Rail", "none"],
    ]
    .map(|[person, organisation, unit, reports_to]| {
        let identity = format!("{person}@example.org").leak();
        [person, identity, organisation, unit, reports_to]
    })
    .to_vec()
}

fn roles() -> Vec<Role> {
    vec![
        ["project_manager", "pat", "none"],
        ["requirements_manager", "rea", "none"],
        ["designer", "des", "none"],
        ["implementer", "des", "none"],
        ["tester", "tia", "none"],
        ["verifier", "ver", "CAR-VER"],
        ["validator", "val", "CAR-VAL"],
        ["assessor", "ass", "CAR-ASS"],
    ]
}

/// In a trail, the digest of the newest stored revision of its record.
const STORED: &str = "stored";

/// The change record that every stored revision copies.
const RECORD: &str =
    include_str!("../../../../../tests/fixtures/change-assurance-cli/record-body.json");

const RELEASED: [&str; 3] = ["CAR-VER", "CAR-VAL", "CAR-ASS"];

/// Retain `revision` of the change record `record` below `repo`.
fn store(repo: &Path, record: &str, revision: u64) {
    let mut body: Value = serde_json::from_str(RECORD).unwrap();
    body["record_id"] = json!(record);
    body["revision"] = json!(revision);
    let dir = repo
        .join("spec/evidence/change-assurance/records")
        .join(record);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{revision}.json")), body.to_string()).unwrap();
}

/// The record digest as `quoin change-assurance record-digest` gives it.
fn digest(repo: &Path, record: &str, revision: u64) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["change-assurance", "record-digest", "--record", record])
        .args(["--revision", &revision.to_string(), "--repo"])
        .arg(repo)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    text(&output.stdout).trim().to_owned()
}

fn history(records: &[(&str, u64)]) -> Value {
    let records: Vec<Value> = records
        .iter()
        .map(|(record, revision)| json!({"record_id": record, "revision": revision}))
        .collect();
    json!({
        "protocol": "engineering-assurance.release-history/v1",
        "records": records,
    })
}

fn trail(record: &str, person: &str, meaning: &str, complete: bool) -> Value {
    json!({
        "protocol": "engineering-assurance.approval-trail-result/v1",
        "record_id": record,
        "record_digest": STORED,
        "complete": complete,
        "entries": [{
            "tag": format!("approve/{record}"),
            "status": "approved",
            "approver": format!("{person}@example.org"),
            "claimed_at": "2026-12-01T10:00:00Z",
            "meaning": [meaning],
        }],
    })
}

fn trails() -> Vec<Value> {
    [("CAR-VER", "ver"), ("CAR-VAL", "val"), ("CAR-ASS", "ass")]
        .map(|(record, person)| trail(record, person, "approved", true))
        .to_vec()
}

/// A repository with one release record, the shipped rail policy, the stored
/// change records, the release history and trails.
struct Project {
    dir: TempDir,
    trails: Vec<PathBuf>,
    history: Option<PathBuf>,
}

impl Project {
    fn new(people: &[Person], roles: &[Role], trails: &[Value]) -> Self {
        Self::with_references(people, roles, trails, &[POLICY_ID])
    }

    fn with_references(
        people: &[Person],
        roles: &[Role],
        trails: &[Value],
        references: &[&str],
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let spec = dir.path().join("spec");
        fs::create_dir_all(&spec).unwrap();
        fs::copy(
            MODULE.1.join("policies/rail-software-independence.md"),
            spec.join("POLICY.md"),
        )
        .unwrap();
        let relationships = references
            .iter()
            .map(|target| format!("  - target: {target}\n    type: references\n"))
            .collect::<Vec<_>>()
            .concat();
        let relationships = if references.is_empty() {
            String::new()
        } else {
            format!("relationships:\n{relationships}")
        };
        let people = people
            .iter()
            .map(|row| format!("| {} |\n", row.join(" | ")))
            .collect::<Vec<_>>()
            .concat();
        let roles = roles
            .iter()
            .map(|[role, person, approval]| format!("| brake | {role} | {person} | {approval} |\n"))
            .collect::<Vec<_>>()
            .concat();
        fs::write(
            spec.join("RELEASE-ROLES-001.md"),
            format!(
                "---\nid: RELEASE-ROLES-001\ntitle: \"BrakeRoles\"\ntype: release_roles\nobject: release_roles\n{relationships}---\n# [RELEASE-ROLES-001] BrakeRoles\n\n## Release\n\n| Product | Release |\n| --- | --- |\n| Brake controller | 2.4.0 |\n\n## Items\n\n| Item | Level |\n| --- | --- |\n| brake | SIL 4 |\n\n## People\n\n| Person | Identity | Organisation | Unit | Reports to |\n| --- | --- | --- | --- | --- |\n{people}\n## Roles\n\n| Item | Role | Person | Approval |\n| --- | --- | --- | --- |\n{roles}{PROPERTIES}"
            ),
        )
        .unwrap();
        for record in RELEASED {
            store(dir.path(), record, 1);
        }
        let released = dir.path().join("release-history.json");
        fs::write(
            &released,
            history(&RELEASED.map(|record| (record, 1))).to_string(),
        )
        .unwrap();
        let trails = trails
            .iter()
            .enumerate()
            .map(|(index, trail)| {
                let mut trail = trail.clone();
                if trail["record_digest"] == STORED {
                    let record = trail["record_id"].as_str().unwrap().to_owned();
                    trail["record_digest"] = json!(digest(dir.path(), &record, 1));
                }
                let path = dir.path().join(format!("trail-{index}.json"));
                fs::write(&path, trail.to_string()).unwrap();
                path
            })
            .collect();
        Self {
            dir,
            trails,
            history: Some(released),
        }
    }

    fn run(&self, extra: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .arg("role-independence")
            .arg("spec/RELEASE-ROLES-001.md")
            .arg("--module")
            .arg(&MODULE.1)
            .current_dir(self.dir.path())
            .args(extra);
        for trail in &self.trails {
            command.arg("--trail").arg(trail);
        }
        if let Some(history) = &self.history {
            command.arg("--release-history").arg(history);
        }
        command.output().unwrap()
    }

    fn report(&self) -> Value {
        let output = self.run(&["--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        serde_json::from_slice(&output.stdout).expect("the report as JSON")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn codes(report: &Value) -> Vec<String> {
    report["items"][0]["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .map(|finding| finding["code"].as_str().expect("code").to_owned())
        .collect()
}

/// The outcome, the text and the strict exit status of a report that is not
/// `met`, with each of `findings` in both renderings.
#[track_caller]
fn assert_not_met_with(project: &Project, outcome: &str, findings: &[&str]) {
    let report = project.report();
    assert_eq!(report["outcome"], outcome, "{report}");
    let printed = project.run(&[]);
    assert_eq!(printed.status.code(), Some(0), "{}", text(&printed.stderr));
    let printed = text(&printed.stdout);
    assert!(
        printed.contains(&format!("Outcome: {outcome}\n")),
        "{printed}"
    );
    for finding in findings {
        assert!(codes(&report).contains(&(*finding).to_owned()), "{report}");
        assert!(printed.contains(finding), "{finding} is not in {printed}");
    }
    let strict = project.run(&["--strict"]);
    assert_eq!(strict.status.code(), Some(1), "{}", text(&strict.stderr));
    assert_eq!(text(&strict.stdout), printed);
}

#[track_caller]
fn assert_refused(project: &Project, word: &str) {
    for extra in [&[][..], &["--json", "--strict"]] {
        let output = project.run(extra);
        let error = text(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{error}");
        assert_eq!(text(&output.stdout), "");
        assert!(error.contains(word), "{word} is not in {error}");
    }
}

#[trace("FR-299-AC-7")]
#[test]
fn tc_2993_001_the_pinned_safety_module_declares_both_types() {
    let manifest = fs::read_to_string(MODULE.1.join("manifest.yaml")).unwrap();
    for kind in ["release_roles", "independence_policy"] {
        assert!(manifest.contains(&format!("- name: {kind}\n")), "{kind}");
    }
}

#[trace("FR-299-AC-1")]
#[test]
fn tc_2993_002_a_release_that_meets_the_policy_is_met() {
    let project = Project::new(&people(), &roles(), &trails());
    let report = project.report();
    assert_eq!(report["outcome"], "met", "{report}");
    assert_eq!(codes(&report), Vec::<String>::new(), "{report}");
    assert_eq!(report["release"]["product"], "Brake controller");
    let strict = project.run(&["--strict"]);
    assert_eq!(strict.status.code(), Some(0), "{}", text(&strict.stderr));
    let printed = text(&strict.stdout);
    for words in [
        "Outcome: met\n",
        "spec/RELEASE-ROLES-001.md",
        "spec/POLICY.md",
        "brake (SIL 4): met",
        "verifier: ver",
        "CAR-VER sha256:",
        "does not say that a person is independent",
    ] {
        assert!(printed.contains(words), "{words} is not in {printed}");
    }
}

#[trace("FR-299-AC-2")]
#[test]
fn tc_2993_003_an_author_who_verified_is_not_met() {
    let mut held = roles();
    held.push(["implementer", "ver", "none"]);
    let project = Project::new(&people(), &held, &trails());
    assert_not_met_with(&project, "not_met", &["same_person"]);
}

#[trace("FR-299-AC-3")]
#[test]
fn tc_2993_004_missing_facts_are_never_met() {
    let mut held = roles();
    held.retain(|[role, ..]| *role != "tester");
    held.retain(|[role, ..]| *role != "designer");
    held.push(["designer", "unknown", "none"]);
    let incomplete = [
        trail("CAR-VER", "ver", "approved", false),
        trail("CAR-VAL", "val", "approved", true),
    ];
    let project = Project::new(&people(), &held, &incomplete);
    assert_not_met_with(
        &project,
        "missing",
        &[
            "role_missing",
            "person_unknown",
            "approval_trail_missing",
            "approval_trail_incomplete",
        ],
    );
}

#[trace("FR-299-AC-4")]
#[test]
fn tc_2993_005_each_finding_code_of_the_crate_is_printed() {
    let mut listed = people();
    // The assessor's unit differs from the implementer's in punctuation only.
    listed.retain(|[person, ..]| *person != "ass");
    listed.push([
        "ass",
        "ass@example.org",
        "Example Rail",
        "Soft-ware",
        "none",
    ]);
    // A second row of one identity, in another unit.
    listed.push(["ver2", "ver@example.org", "Example Rail", "Test", "hana"]);
    let mut held = roles();
    held.push(["implementor", "ver", "none"]);
    let trails = [
        trail("CAR-VER", "ver", "revoked", true),
        trail("CAR-VAL", "val", "approved", true),
        trail("CAR-ASS", "ass", "approved", true),
    ];
    let project = Project::new(&listed, &held, &trails);
    assert_not_met_with(
        &project,
        "missing",
        &[
            "approval_not_standing",
            "person_contradicted",
            "role_without_rules",
            "spelling_unclear",
        ],
    );
}

#[trace("FR-299-AC-5")]
#[test]
fn tc_2993_006_contradicting_trails_give_the_error_code() {
    let mut twice = trails();
    twice.push(trail("CAR-VER", "ver", "revoked", true));
    assert_refused(&Project::new(&people(), &roles(), &twice), "repeated_trail");
}

#[trace("FR-299-AC-6")]
#[test]
fn tc_2993_007_a_document_that_cannot_be_read_in_full_gives_no_report() {
    let mut listed = people();
    listed.push(["extra", "extra@example.org", "", "Software", "none"]);
    assert_refused(&Project::new(&listed, &roles(), &trails()), "Organisation");
    for (references, word) in [
        (&[][..], "references"),
        (&[POLICY_ID, "OTHER-POLICY"][..], "references"),
        (&["OTHER-POLICY"][..], "OTHER-POLICY"),
    ] {
        let project = Project::with_references(&people(), &roles(), &trails(), references);
        assert_refused(&project, word);
    }
}

#[trace("FR-299-AC-8")]
#[test]
fn tc_2993_008_an_approval_of_another_record_revision_is_never_met() {
    let mut older = Project::new(&people(), &roles(), &trails());
    older.history = None;
    let first = digest(older.dir.path(), "CAR-VER", 1);
    store(older.dir.path(), "CAR-VER", 2);
    let second = digest(older.dir.path(), "CAR-VER", 2);
    assert_refused(&older, "record_digest_mismatch");
    assert_refused(&older, &first);
    assert_refused(&older, &second);

    let mut made_up = trails();
    made_up[0]["record_digest"] = json!("sha256:old");
    let mut project = Project::new(&people(), &roles(), &made_up);
    project.history = None;
    assert_refused(&project, "record_digest_mismatch");
    assert_refused(&project, "sha256:old");

    let mut unstored = Project::new(&people(), &roles(), &trails());
    unstored.history = None;
    fs::remove_dir_all(
        unstored
            .dir
            .path()
            .join("spec/evidence/change-assurance/records/CAR-VER"),
    )
    .unwrap();
    assert_refused(&unstored, "record_not_stored");
}

#[trace("FR-299-AC-9")]
#[test]
fn tc_2993_009_an_approval_outside_the_release_history_is_never_met() {
    let mut without = Project::new(&people(), &roles(), &trails());
    let released = without.history.take().unwrap();
    assert_refused(&without, "release_history_missing");
    without.history = Some(released.clone());
    assert_eq!(without.report()["outcome"], "met");

    // CAR-VER was merged for an earlier release.
    fs::write(
        &released,
        history(&[("CAR-VAL", 1), ("CAR-ASS", 1)]).to_string(),
    )
    .unwrap();
    assert_refused(&without, "approval_not_in_release");
    assert_refused(&without, "CAR-VER");

    // Only an earlier revision of the record is in this release.
    let mut revised = trails();
    revised.remove(0);
    let project = Project::new(&people(), &roles(), &revised);
    store(project.dir.path(), "CAR-VER", 2);
    assert_refused(&project, "approval_not_in_release");

    fs::write(&released, "{\"protocol\": \"other\", \"records\": []}").unwrap();
    assert_refused(&without, "engineering-assurance.release-history/v1");
}

/// Replace `from`, which the file has once, with `to`.
#[track_caller]
fn rewrite(project: &Project, file: &str, from: &str, to: &str) {
    let path = project.dir.path().join(file);
    let content = fs::read_to_string(&path).unwrap();
    assert_eq!(content.matches(from).count(), 1, "{from} in {file}");
    fs::write(&path, content.replace(from, to)).unwrap();
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_010_a_table_row_that_would_not_be_read_gives_no_report() {
    let roles_file = "spec/RELEASE-ROLES-001.md";
    for (file, from, to, word) in [
        (
            roles_file,
            "\n## Properties",
            "\n| brake | implementer | ver | none |\n\n## Properties",
            "Roles",
        ),
        (
            roles_file,
            "| brake | SIL 4 |\n",
            "| brake | SIL 4 |\n\n| door | SIL 4 |\n",
            "Items",
        ),
        (
            "spec/POLICY.md",
            "| SIL 0 | verifier | implementer |",
            "\n| SIL 0 | verifier | implementer |",
            "Separations",
        ),
        (
            roles_file,
            "\n## Properties",
            "\n## More roles\n\n| Item | Role | Person | Approval |\n| --- | --- | --- | --- |\n| brake | implementer | ver | none |\n\n## Properties",
            "More roles",
        ),
    ] {
        let mut project = Project::new(&people(), &roles(), &trails());
        project.history = None;
        rewrite(&project, file, from, to);
        assert_refused(&project, word);
    }
}

#[trace("FR-299-AC-11")]
#[test]
fn tc_2993_011_a_second_document_for_the_release_gives_no_report() {
    let mut project = Project::new(&people(), &roles(), &trails());
    project.history = None;
    let spec = project.dir.path().join("spec");
    let first = fs::read_to_string(spec.join("RELEASE-ROLES-001.md")).unwrap();
    let second = first
        .replace("RELEASE-ROLES-001", "RELEASE-ROLES-002")
        .replace(
            "| Brake controller | 2.4.0 |",
            "| brake  Controller | 2.4.0 |",
        )
        .replace(
            "\n## Properties",
            "| brake | implementer | ver | none |\n\n## Properties",
        )
        .replace(
            "none |\n\n| brake | implementer",
            "none |\n| brake | implementer",
        );
    fs::write(spec.join("R2.md"), &second).unwrap();
    assert_refused(&project, "spec/R2.md");
    assert_refused(&project, "spec/RELEASE-ROLES-001.md");

    // A document of another release does not stand in the way.
    fs::write(spec.join("R2.md"), second.replace("2.4.0", "2.3.0")).unwrap();
    let output = project.run(&[]);
    let error = text(&output.stderr);
    assert!(error.contains("release_history_missing"), "{error}");
}
