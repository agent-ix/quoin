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
        url,
        path,
        r#ref: Some(pin),
        ..
    } = &entry.source
    else {
        panic!("a pinned folder of a repository: {:?}", entry.source);
    };
    let cache = tempfile::tempdir().unwrap();
    let checkout = std::env::var_os("SPEC_OBJECTS_SAFETY_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../spec-objects-safety")
        });
    let module = if checkout.is_dir() {
        install(&checkout, pin, path, cache.path())
    } else {
        GixResolver::new(cache.path().join("remote"))
            .resolve(
                &quoin_modules::to_git_url(url),
                Revision::Ref(pin),
                Some(path),
            )
            .expect("the pinned safety module can be resolved from its declared repository")
            .dir
    };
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

/// The section that the module's template ends with.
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
        let released = spec.join("release-history.json");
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
                let path = spec.join(format!("trail-{index}.json"));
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

#[trace("FR-299-AC-15")]
#[test]
fn tc_3310_001_only_a_met_report_writes_typed_evidence_with_source_digests() {
    let project = Project::new(&people(), &roles(), &trails());
    let evidence = project.dir.path().join("spec/REPORT.md");
    let output = project.run(&["--strict", "--evidence", evidence.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let record = fs::read_to_string(&evidence).expect("typed report record");
    let frontmatter = record
        .strip_prefix("---\n")
        .and_then(|body| {
            body.split_once("\n---\n")
                .map(|(frontmatter, _)| frontmatter)
        })
        .expect("JSON frontmatter");
    let frontmatter: Value = serde_json::from_str(frontmatter).expect("typed JSON frontmatter");
    assert_eq!(frontmatter["type"], "role_independence_report");
    assert_eq!(frontmatter["outcome"], "met");
    assert_eq!(
        frontmatter["release_roles"]["record"],
        "ix://local/local/RELEASE-ROLES-001"
    );
    assert_eq!(
        frontmatter["release_roles"]["path"],
        "spec/RELEASE-ROLES-001.md"
    );
    assert_eq!(
        frontmatter["independence_policy"]["record"],
        format!("ix://local/local/{POLICY_ID}")
    );
    assert_eq!(frontmatter["independence_policy"]["path"], "spec/POLICY.md");
    let inputs: Value =
        serde_json::from_str(frontmatter["input_json"].as_str().expect("semantic inputs"))
            .expect("semantic input JSON");
    assert_eq!(inputs["approval_trails"].as_array().unwrap().len(), 3);
    assert_eq!(inputs["trail_sources"].as_array().unwrap().len(), 3);
    assert_eq!(
        inputs["release_history"]["protocol"],
        "engineering-assurance.release-history/v1"
    );
    assert_eq!(
        inputs["release_history_source"]["path"],
        "spec/release-history.json"
    );
    assert_eq!(
        inputs["release_roles"]["release"]["product"],
        "Brake controller"
    );
    assert_eq!(
        inputs["independence_policy"]["basis"]["statement"],
        "These rules come only from the free public descriptions listed under Sources. No standard was read for them. They are incomplete and are no substitute for the standard or for the judgement of an assessor."
    );
    assert_eq!(frontmatter["relationships"].as_array().unwrap().len(), 2);
    assert!(
        frontmatter["relationships"]
            .as_array()
            .unwrap()
            .iter()
            .any(|relation| relation["target"] == "ix://local/local/RELEASE-ROLES-001")
    );
    assert!(
        frontmatter["relationships"]
            .as_array()
            .unwrap()
            .iter()
            .any(|relation| relation["target"] == format!("ix://local/local/{POLICY_ID}"))
    );
    assert!(record.contains("## Properties"), "{record}");
    let roles_digest = quoin_store::attachment::sha256_hex(
        &fs::read(project.dir.path().join("spec/RELEASE-ROLES-001.md")).unwrap(),
    );
    let policy_digest = quoin_store::attachment::sha256_hex(
        &fs::read(project.dir.path().join("spec/POLICY.md")).unwrap(),
    );
    assert_eq!(frontmatter["release_roles"]["sha256"], roles_digest);
    assert_eq!(frontmatter["independence_policy"]["sha256"], policy_digest);
    let report: Value = serde_json::from_str(
        frontmatter["report_json"]
            .as_str()
            .expect("embedded report"),
    )
    .expect("embedded report JSON");
    assert_eq!(report["outcome"], "met");

    let mut held = roles();
    held.push(["implementer", "ver", "none"]);
    let not_met = Project::new(&people(), &held, &trails());
    let evidence = not_met.dir.path().join("spec/REPORT.md");
    let output = not_met.run(&[
        "--json",
        "--strict",
        "--evidence",
        evidence.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let report: Value = serde_json::from_slice(&output.stdout).expect("full non-met report");
    assert_eq!(report["outcome"], "not_met", "{report}");
    assert!(!evidence.exists(), "non-met report wrote accepted evidence");

    let mut incomplete_roles = roles();
    incomplete_roles.retain(|[role, ..]| *role != "tester");
    let missing = Project::new(&people(), &incomplete_roles, &[]);
    let evidence = missing.dir.path().join("spec/REPORT.md");
    let output = missing.run(&[
        "--json",
        "--strict",
        "--evidence",
        evidence.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let report: Value = serde_json::from_slice(&output.stdout).expect("full missing report");
    assert_eq!(report["outcome"], "missing", "{report}");
    assert!(!evidence.exists(), "missing report wrote accepted evidence");

    let existing = project.dir.path().join("spec/REPORT.md");
    fs::write(&existing, "keep existing evidence").unwrap();
    let output = project.run(&["--evidence", existing.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(
        fs::read_to_string(existing).unwrap(),
        "keep existing evidence"
    );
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
            "outside `## Roles`",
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

const ROLES_FILE: &str = "spec/RELEASE-ROLES-001.md";
/// A row that makes the verifier an implementer: read, the release is not met.
const BAD: &str = "| brake | implementer | ver | none |\n";
/// The same facts without outer pipes.
const BARE: &str = "brake | implementer | ver | none\n";
const HEADER: &str = "| Item | Role | Person | Approval |\n| --- | --- | --- | --- |\n";
/// A sentence that splits at its pipes into as many cells as a row of Roles.
const FOUR_CELLS: &str = "The roles are verifier | validator | assessor | tester.";
const LAST_ROLE: &str = "| brake | assessor | ass | CAR-ASS |\n";

/// Put `below` directly below the table of Roles, `after` at the end of the
/// document and `before` above the first section.
fn placed(before: &str, below: &str, after: &str) -> Project {
    let project = Project::new(&people(), &roles(), &trails());
    let path = project.dir.path().join(ROLES_FILE);
    let content = fs::read_to_string(&path).unwrap();
    assert_eq!(content.matches(LAST_ROLE).count(), 1);
    let content = content
        .replace("## Release\n", &format!("{before}## Release\n"))
        .replace(LAST_ROLE, &format!("{LAST_ROLE}{below}"));
    fs::write(&path, content + after).unwrap();
    project
}

/// Run each named project once with `--strict` and give those that do not
/// answer with `status` and, on standard error, one of `words`.
fn wrong(cases: Vec<(String, Project, Vec<String>)>, status: i32) -> Vec<String> {
    cases
        .into_iter()
        .filter_map(|(name, project, words)| {
            let output = project.run(&["--strict"]);
            let error = text(&output.stderr);
            let is_right = output.status.code() == Some(status)
                && output.stdout.is_empty() == (status == 2)
                && (words.is_empty() || words.iter().any(|word| error.contains(word)));
            (!is_right).then(|| format!("{name}: {:?} {error}", output.status.code()))
        })
        .collect()
}

#[track_caller]
fn assert_no_report_for(cases: Vec<(&str, Project)>) {
    let cases = cases
        .into_iter()
        .map(|(name, project)| (name.to_owned(), project, vec!["spec/".to_owned()]))
        .collect();
    let wrong = wrong(cases, 2);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A titled section with `rows`.
fn table(title: &str, rows: &str) -> String {
    format!("\n{title}\n\n{rows}")
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_013_record_data_that_is_not_delivered_gives_no_report() {
    let cases = [
        ("without outer pipes", BARE.to_owned()),
        (
            "unspaced, without outer pipes",
            "brake|implementer|ver|none\n".to_owned(),
        ),
        ("one cell and no pipe", "door\n".to_owned()),
        (
            "without the last pipe, apart",
            format!("\n{}", BAD.replace("none |", "none")),
        ),
        (
            "without the first pipe, apart",
            format!("\n{}", BAD.replacen("| ", "", 1)),
        ),
        ("without outer pipes, apart", format!("\n{BARE}")),
        (
            "a sentence with as many cells as the table",
            format!("\n{FOUR_CELLS}\n"),
        ),
        (
            "more cells than the table, and no end of a sentence",
            "\nThe roles run verifier | validator | assessor | tester | designer\n".to_owned(),
        ),
        (
            "after a number sign",
            format!("\n#12 adds one more row:\n{BAD}"),
        ),
        (
            "after a number sign at once",
            format!("#12 adds one more row:\n{BAD}"),
        ),
        ("after a comment", format!("<!-- more -->\n{BAD}")),
        (
            "after a commented heading",
            format!("\n<!--\n## old\n-->\n\n{BAD}"),
        ),
        (
            "after a commented heading, without outer pipes",
            format!("\n<!--\n## old\n-->\n\n{BARE}"),
        ),
        ("in a comment", format!("\n<!-- {} -->\n", BAD.trim())),
        ("in a quote", format!("\n> {BAD}")),
        ("in an indented code block", format!("\n    {BAD}")),
        (
            "in a list below a level 3 heading",
            format!("\n### More\n\n1. {BAD}"),
        ),
        (
            "a code span and nothing else",
            format!("\n`{}`\n", BAD.trim()),
        ),
        (
            "bold cells",
            "\n**brake** | **implementer** | **ver** | none\n".to_owned(),
        ),
        ("escaped pipes", format!("\n{}", BAD.replace('|', "\\|"))),
        (
            "after a lone carriage return",
            format!("\nA note.\r{}\rThat is all.\n", BAD.trim()),
        ),
        (
            "an HTML table",
            "\n<table><tr><td>brake</td><td>implementer</td><td>ver</td></tr></table>\n".to_owned(),
        ),
        ("a second table", format!("\n{HEADER}{BAD}")),
        (
            "a second section",
            table("## Roles", &format!("{HEADER}{BAD}")),
        ),
        (
            "a numbered second section",
            table("## 2. Roles", &format!("{HEADER}{BAD}")),
        ),
        ("a second section, rows alone", table("##\tRoles", BAD)),
    ]
    .into_iter()
    .map(|(name, below)| (name, placed("", &below, "")))
    .collect();
    assert_no_report_for(cases);

    // The refusal of extraction names the line, as the ones of the command do.
    let project = placed("", &format!("\n{FOUR_CELLS}\n"), "");
    let record = fs::read_to_string(project.dir.path().join(ROLES_FILE)).unwrap();
    let at = record.lines().position(|line| line == FOUR_CELLS).unwrap() + 1;
    let error = text(&project.run(&["--strict"]).stderr);
    assert!(error.contains(&format!("at line {at} ")), "{error}");
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_018_record_data_in_another_section_gives_no_report() {
    let code = "````\n```\n````\n\n";
    let mut cases = Vec::new();
    cases.extend(
        [
            ("four ticks around three", code),
            ("three ticks around tildes", "```\n~~~\n```\n\n"),
            (
                "tildes in a list",
                "- text\n\n  ~~~ x\n\nText.\n\n  ~~~\n\n",
            ),
        ]
        .into_iter()
        .flat_map(|(name, before)| {
            [
                (name, placed(before, &format!("\n{BAD}"), "")),
                (
                    name,
                    placed(
                        before,
                        &table("## More roles", &format!("{HEADER}{BAD}")),
                        "",
                    ),
                ),
            ]
        }),
    );
    let other = [
        ("the columns", format!("{HEADER}{BAD}")),
        ("the columns without outer pipes", format!("Item | Role | Person | Approval\n--- | --- | --- | ---\n{BARE}")),
        ("one more column", "| Item | Role | Person | Approval | Note |\n|---|---|---|---|---|\n| brake | implementer | ver | none | x |\n".to_owned()),
        ("one column fewer", "| Item | Role | Person |\n|---|---|---|\n| brake | implementer | ver |\n".to_owned()),
        ("another order", "| Role | Item | Person | Approval |\n|---|---|---|---|\n| implementer | brake | ver | none |\n".to_owned()),
        ("bold headers", "| **Item** | **Role** | **Person** | **Approval** |\n|---|---|---|---|\n| brake | implementer | ver | none |\n".to_owned()),
        ("longer headers in small letters", "| `item` | role held | persons | approval record |\n|:-:|:-:|:-:|:-:|\n| brake | implementer | ver | none |\n".to_owned()),
        ("the columns in a quote", format!("> {}> {BAD}", HEADER.replace("|\n|", "|\n> |"))),
        ("the columns in a code block", format!("```\n{HEADER}{BAD}```\n")),
        ("the columns in a comment", format!("<!--\n{HEADER}{BAD}-->\n")),
        ("rows alone", BAD.to_owned()),
        ("a row without outer pipes", BARE.to_owned()),
        ("the rows below another table", format!("| Topic | Text |\n| --- | --- |\n| a | b |\n{HEADER}{BAD}")),
        ("a wider row in another table", format!("| Topic | Text |\n| --- | --- |\n| a | b |\n{BAD}")),
    ];
    for (name, rows) in &other {
        cases.push((name, placed("", "", &table("## More roles", rows))));
        cases.push((name, placed(&format!("{rows}\n"), "", "")));
    }
    // Code spans of three ticks open no code block in Markdown.
    cases.push((
        "after a code span of three ticks",
        placed(
            "",
            "",
            &format!("\n```quoin``` prints it.\n\n## More roles\n\n{HEADER}{BAD}"),
        ),
    ));
    assert_no_report_for(cases);
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_019_record_data_beside_any_table_gives_no_report() {
    let mut cases = Vec::new();
    for (name, from, to) in [
        ("above the header", HEADER, format!("{BAD}{HEADER}")),
        (
            "above the header, without outer pipes",
            HEADER,
            format!("{BARE}{HEADER}"),
        ),
        (
            "a heading above the row",
            LAST_ROLE,
            format!("{LAST_ROLE}# Notes\n\n{BAD}"),
        ),
    ] {
        let project = Project::new(&people(), &roles(), &trails());
        rewrite(&project, ROLES_FILE, from, &to);
        cases.push((name, project));
    }
    for (name, from, to) in [
        (
            "an item without outer pipes",
            "| brake | SIL 4 |\n",
            "| brake | SIL 4 |\n\ndoor | SIL 4\n",
        ),
        (
            "a person apart",
            "| ass | ass@example.org | Example Assessors | Rail | none |\n",
            "\n| ass | ass@example.org | Example Assessors | Rail | none |\n",
        ),
        (
            "a second release",
            "| Brake controller | 2.4.0 |\n",
            "| Brake controller | 2.4.0 |\n\nDoor controller | 2.4.0\n",
        ),
    ] {
        let project = Project::new(&people(), &roles(), &trails());
        rewrite(&project, ROLES_FILE, from, to);
        cases.push((name, project));
    }
    for (name, from, to) in [
        (
            "a policy rule without outer pipes",
            "| SIL 3 | validator | project_manager | reporting_line | csa, kealu, heicon |\n",
            "\nSIL 3 | validator | project_manager | reporting_line | csa, kealu, heicon\n",
        ),
        ("a policy level apart", "| SIL 4 |\n", "\nSIL 4 |\n"),
        (
            "a policy rule below another heading",
            "## Limits\n",
            "## Limits\n\n| SIL 0 | verifier | validator | person | csa |\n",
        ),
    ] {
        let project = Project::new(&people(), &roles(), &trails());
        rewrite(&project, "spec/POLICY.md", from, to);
        cases.push((name, project));
    }
    assert_no_report_for(cases);
}

#[trace("FR-299-AC-12")]
#[test]
fn tc_2993_014_a_sentence_with_a_pipe_leaves_the_report() {
    let mut cases: Vec<(String, Project)> = [
        "A reader can grep for `verifier|validator`.",
        "A role is a verifier|validator, or another one.",
        "The verifier|validator signs after the test, and this\nsentence goes on.",
        "Write a row as `| item | role | person | approval |`.",
        "The roles are verifier | validator | assessor.",
        "Approvals are written as `id | none`",
    ]
    .into_iter()
    .flat_map(|sentence| {
        let above = Project::new(&people(), &roles(), &trails());
        rewrite(
            &above,
            ROLES_FILE,
            HEADER,
            &format!("{sentence}\n\n{HEADER}"),
        );
        let items = Project::new(&people(), &roles(), &trails());
        rewrite(
            &items,
            ROLES_FILE,
            "## People",
            "A level is `SIL 3 | SIL 4`, or SIL 0|SIL 1|SIL 2.\n\n## People",
        );
        [
            (format!("above: {sentence}"), above),
            (format!("in Items, and above: {sentence}"), items),
            (
                format!("below: {sentence}"),
                placed("", &format!("\n{sentence}\n"), ""),
            ),
            (
                format!("elsewhere: {sentence}"),
                placed(
                    &format!("{sentence}\n\n"),
                    "",
                    &format!("\n## Notes\n\n{sentence}\n"),
                ),
            ),
        ]
    })
    .collect();
    for (name, rows) in [
        (
            "another table",
            "| Item | Drawing |\n| --- | --- |\n| brake | D-12 |\n",
        ),
        (
            "a table about columns",
            "| Column | Meaning |\n| --- | --- |\n| Role | what a person did for an item |\n| Person | who held the role |\n",
        ),
        (
            "a command",
            "```sh\ncat log.txt | grep verifier\n  | sort\n```\n",
        ),
        (
            "a comment",
            "<!-- `Reports to` is a person, or `none`. -->\n",
        ),
        ("text above a rule", "Use a|b.\n---\n"),
        ("a sentence with the cells of a role", FOUR_CELLS),
    ] {
        cases.push((
            name.to_owned(),
            placed("", "", &format!("\n## Notes\n\n{rows}")),
        ));
    }
    cases.push((
        "a comment below".to_owned(),
        placed("", "<!-- the end -->\n", ""),
    ));
    let windows = Project::new(&people(), &roles(), &trails());
    let path = windows.dir.path().join(ROLES_FILE);
    let content = fs::read_to_string(&path).unwrap().replace('\n', "\r\n");
    fs::write(&path, content).unwrap();
    cases.push(("Windows line ends".to_owned(), windows));
    let cases = cases
        .into_iter()
        .map(|(name, project)| (name, project, Vec::new()))
        .collect();
    let wrong = wrong(cases, 0);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A section after Roles with one table.
fn roster(title: &str, header: &str, rows: &str) -> String {
    let rule = "| --- ".repeat(header.matches('|').count() - 1);
    table(title, &format!("{header}\n{rule}|\n{rows}\n"))
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_020_a_role_in_a_table_with_other_headers_gives_no_report() {
    let team = |row: &str| roster("## Team", "| Name | Role |", row);
    let mut cases = vec![
        (
            "a team table",
            team("| ver | implementer |"),
            "ver",
            "implementer",
        ),
        (
            "additional roles",
            roster(
                "## Additional roles",
                "| Component | Role | Name | Sign-off |",
                "| brake | implementer | ver | none |",
            ),
            "ver",
            "implementer",
        ),
        (
            "a stand-in table",
            roster(
                "## Stand-ins",
                "| Name | Role | From | To |",
                "| ver | implementer | May | June |",
            ),
            "ver",
            "implementer",
        ),
        (
            "an item for which the person has no such role",
            roster(
                "## Team",
                "| Part | Name | Role |",
                "| door | des | implementer |",
            ),
            "des",
            "implementer",
        ),
    ];
    for (name, cell) in [
        ("a comma", "verifier, implementer"),
        ("a semicolon", "verifier; implementer"),
        ("a slash", "verifier/implementer"),
        ("an ampersand", "verifier & implementer"),
        ("a line break", "verifier<br>implementer"),
        ("the word and", "Verifier and Implementers"),
    ] {
        let row = format!("| ver | {cell} |");
        cases.push((name, team(&row), "ver", "implementer"));
    }
    cases.push((
        "an identity",
        team("| **ver@example.org** | implementer |"),
        "ver",
        "implementer",
    ));
    let cases = cases
        .into_iter()
        .map(|(name, after, person, role)| {
            let project = placed("", "", &after);
            rewrite(
                &project,
                ROLES_FILE,
                "| brake | SIL 4 |\n",
                "| brake | SIL 4 |\n| door | SIL 4 |\n",
            );
            (name, project, person, role)
        })
        .collect();
    assert_unstated(cases);
}

/// Each named project, whose last line gives `person` the role `role`, is
/// refused with that line, person and role.
#[track_caller]
fn assert_unstated(cases: Vec<(&str, Project, &str, &str)>) {
    let wrong: Vec<String> = cases
        .into_iter()
        .filter_map(|(name, project, person, role)| {
            let content = fs::read_to_string(project.dir.path().join(ROLES_FILE)).unwrap();
            let line = content.lines().count();
            let output = project.run(&["--strict"]);
            let error = text(&output.stderr);
            let expected = format!(":{line}: a table gives `{person}` the role `{role}`");
            let is_right = output.status.code() == Some(2)
                && output.stdout.is_empty()
                && error.contains(&expected);
            (!is_right).then(|| format!("{name}: {:?} {error}", output.status.code()))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A release that meets the policy, whose verifier is written surname first,
/// with `after` at the end of the document.
fn surname_first(after: &str) -> Project {
    verifier_named("Smith, Ada", after)
}

/// A release that meets the policy, whose verifier has the name `name`.
fn verifier_named(name: &str, after: &str) -> Project {
    let project = placed("", "", after);
    for (from, to) in [
        ("| ver | ver@example.org |", "| {} | ver@example.org |"),
        ("| verifier | ver |", "| verifier | {} |"),
    ] {
        rewrite(&project, ROLES_FILE, from, &to.replace("{}", name));
    }
    project
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_024_a_value_is_recognised_whatever_divides_it() {
    let mut cases: Vec<_> = [
        ("a comma in the record only", "Smith, Ada", "Smith Ada"),
        ("a comma in the table only", "Smith Ada", "Smith, Ada"),
    ]
    .into_iter()
    .map(|(case, recorded, written)| {
        let team = roster(
            "## Team",
            "| Name | Role |",
            &format!("| {written} | implementer |"),
        );
        let project = verifier_named(recorded, &team);
        (case, project, recorded, "implementer")
    })
    .collect();
    let team = roster(
        "## Team",
        "| Part | Name | Role |",
        "| doors-brakes | des | implementer |",
    );
    let project = placed("", "", &team);
    rewrite(
        &project,
        ROLES_FILE,
        "| brake | SIL 4 |\n",
        "| brake | SIL 4 |\n| doors/brakes | SIL 4 |\n",
    );
    cases.push(("an item with a slash", project, "des", "implementer"));
    let team = roster(
        "## Team",
        "| Name | Role |",
        "| des | test-integration engineer |",
    );
    let project = placed(
        "",
        "| brake | test/integration engineer | ver | none |\n",
        &team,
    );
    cases.push((
        "a role with a slash",
        project,
        "des",
        "test/integration engineer",
    ));
    assert_unstated(cases);
}

#[trace("FR-299-AC-10")]
#[test]
fn tc_2993_022_a_value_that_holds_a_divider_is_recognised() {
    let mut cases: Vec<_> = [
        ("a name with a comma", "Smith, Ada"),
        ("a list with a semicolon", "Smith, Ada; Jones, Bob"),
        ("a list with a line break", "Smith, Ada<br>Jones, Bob"),
    ]
    .into_iter()
    .map(|(name, cell)| {
        let team = roster(
            "## Team",
            "| Name | Role |",
            &format!("| {cell} | implementer |"),
        );
        (name, surname_first(&team), "Smith, Ada", "implementer")
    })
    .collect();
    let project = placed(
        "",
        "",
        &roster(
            "## Team",
            "| Part | Name | Role |",
            "| doors and brakes | des | implementer |",
        ),
    );
    rewrite(
        &project,
        ROLES_FILE,
        "| brake | SIL 4 |\n",
        "| brake | SIL 4 |\n| doors and brakes | SIL 4 |\n",
    );
    cases.push(("an item with the word and", project, "des", "implementer"));
    assert_unstated(cases);
}

#[trace("FR-299-AC-12")]
#[test]
fn tc_2993_023_a_name_with_a_comma_that_agrees_with_roles_leaves_the_report() {
    let team = roster("## Team", "| Name | Role |", "| Smith, Ada | verifier |");
    let wrong = wrong(
        vec![("a team table".to_owned(), surname_first(&team), Vec::new())],
        0,
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[trace("FR-299-AC-12")]
#[test]
fn tc_2993_021_a_table_that_agrees_with_roles_leaves_the_report() {
    let cases = [
        (
            "a team table",
            roster(
                "## Team",
                "| Name | Role |",
                "| des | designer and implementer |\n| ver@example.org | verifier |",
            ),
        ),
        (
            "a revision history",
            roster(
                "## History",
                "| Revision | Author | Change |",
                "| 2 | ver | the implementer section was rewritten |",
            ),
        ),
        (
            "a table of terms",
            roster(
                "## Terms",
                "| Term | Meaning |",
                "| implementer | who builds an item |\n| verifier | who checks it |",
            ),
        ),
    ]
    .into_iter()
    .map(|(name, after)| (name.to_owned(), placed("", "", &after), Vec::new()))
    .collect();
    let wrong = wrong(cases, 0);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A second document for the release, in which the verifier implemented.
fn second() -> String {
    let project = placed("", BAD, "");
    fs::read_to_string(project.dir.path().join(ROLES_FILE))
        .unwrap()
        .replace("RELEASE-ROLES-001", "RELEASE-ROLES-002")
}

/// A project that is met, with `content` as the file `name` below `spec/`.
fn beside(name: &str, content: impl AsRef<[u8]>) -> Project {
    let project = Project::new(&people(), &roles(), &trails());
    fs::write(project.dir.path().join("spec").join(name), content).unwrap();
    project
}

#[trace("FR-299-AC-11")]
#[test]
fn tc_2993_015_another_spelling_of_the_release_is_the_same_release() {
    let mut cases = Vec::new();
    for release in ["2.4.0", "v2.4.0", "V 2.4.0", "Release 2.4.0", "2.4"] {
        for product in ["Brake controller", "brake-controller"] {
            let row = format!("| {product} | {release} |");
            let content = second().replace("| Brake controller | 2.4.0 |", &row);
            cases.push((row, beside("R2.md", content), vec!["spec/R2.md".to_owned()]));
        }
    }
    let wrong_same = wrong(cases, 2);
    assert!(wrong_same.is_empty(), "{}", wrong_same.join("\n"));
    let mut cases = Vec::new();
    for row in [
        "| Brake controller | 2.4.1 |",
        "| Brake controller | v2.40 |",
        "| Brake controller | 2.4.0-rc1 |",
        "| Door controller | 2.4.0 |",
    ] {
        let content = second().replace("| Brake controller | 2.4.0 |", row);
        cases.push((row.to_owned(), beside("R2.md", content), Vec::new()));
    }
    let wrong_other = wrong(cases, 0);
    assert!(wrong_other.is_empty(), "{}", wrong_other.join("\n"));
}

#[trace("FR-299-AC-13")]
#[test]
fn tc_2993_016_a_second_document_that_does_not_load_gives_no_report() {
    let second = second();
    let mut not_utf8 = second.clone().into_bytes();
    not_utf8.extend(b"\xff\n");
    let file = |name: &str, content: Vec<u8>| {
        let path = format!("spec/{name}");
        (path.clone(), beside(name, content), vec![path])
    };
    let mut cases = vec![file("NOT-UTF-8.md", not_utf8)];
    for (name, from, to) in [
        (
            "OPEN-QUOTE.md",
            "title: \"BrakeRoles\"",
            "title: \"BrakeRoles",
        ),
        ("NO-END.md", "\n---\n#", "\n#"),
        ("NO-START.md", "---\nid", "id"),
        ("LATE-START.md", "---\nid", "\n---\nid"),
        ("NO-FRONTMATTER-TYPE.md", "type: release_roles\n", ""),
        (
            "TYPE.md",
            "type: release_roles\nobject: release_roles",
            "type: Release-Roles\nobject: Release-Roles",
        ),
        (
            "OTHER-TYPE.md",
            "type: release_roles\nobject: release_roles",
            "type: release_rolls\nobject: release_rolls",
        ),
        ("SECOND.markdown", "x", "x"),
    ] {
        let content = second.replacen(from, to, 1);
        assert!(name == "SECOND.markdown" || content != second, "{name}");
        cases.push(file(name, content.into_bytes()));
    }
    let linked = Project::new(&people(), &roles(), &trails());
    fs::write(linked.dir.path().join("R2.md"), &second).unwrap();
    std::os::unix::fs::symlink("../R2.md", linked.dir.path().join("spec/LINK.md")).unwrap();
    cases.push(("a link".to_owned(), linked, vec!["spec/LINK.md".to_owned()]));
    let refused = wrong(cases, 2);
    assert!(refused.is_empty(), "{}", refused.join("\n"));

    let cases = [
        ("README.md", "# Specification\n\nThe release_roles document is RELEASE-ROLES-001.\n"),
        ("FR-1.md", "---\nid: FR-1\ntitle: \"open\ntype: FR\n---\n# FR-1\n"),
        ("NOTE.md", "---\nid: NOTE-1\ntitle: \"Note\"\ntype: note\n---\n# Note\n\nSee the release_roles document.\n"),
    ]
    .map(|(name, content)| (name.to_owned(), beside(name, content), Vec::new()));
    let refused = wrong(cases.into(), 0);
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

#[trace("FR-299-AC-14")]
#[test]
fn tc_2993_017_a_checkout_behind_the_release_history_gives_no_report() {
    let project = Project::new(&people(), &roles(), &trails());
    let released = project.history.clone().unwrap();
    for listed in [
        &[
            ("CAR-VER", 1),
            ("CAR-VER", 2),
            ("CAR-VAL", 1),
            ("CAR-ASS", 1),
        ][..],
        &[("CAR-VER", 3), ("CAR-VAL", 1), ("CAR-ASS", 1)],
    ] {
        fs::write(&released, history(listed).to_string()).unwrap();
        assert_refused(&project, "stored_record_outdated");
        let newest = listed.iter().map(|(_, revision)| revision).max().unwrap();
        assert_refused(&project, &format!("lists revision {newest} of CAR-VER"));
        assert_refused(&project, "revision 1");
    }
    // An earlier revision beside the stored one was merged for this release too.
    let project = Project::new(&people(), &roles(), &trails()[1..]);
    store(project.dir.path(), "CAR-VER", 2);
    let released = project.history.clone().unwrap();
    let listed = [
        ("CAR-VER", 1),
        ("CAR-VER", 2),
        ("CAR-VAL", 1),
        ("CAR-ASS", 1),
    ];
    fs::write(&released, history(&listed).to_string()).unwrap();
    assert_eq!(project.report()["outcome"], "missing");
}
