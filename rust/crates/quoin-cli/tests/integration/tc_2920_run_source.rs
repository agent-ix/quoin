// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! What a recorded run says about the source that it covered (FR-296), through
//! the real command and compared with what the real Git shows for a commit.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test bodies: a panic here is a failing test, which is the intended signal"
)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::Duration;

use ix_trace_rs::trace;
use serde_json::{Value, json};

use crate::tc_2512_recorded_failures::Fixture;

const TAGGED: &str = "#[trace(\"FR-001-AC-1\")]\n#[test]\nfn works() {}\n";
const PASS: &str =
    r#"{"entries":[{"symbol":"works","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#;
const FAIL: &str =
    r#"{"entries":[{"symbol":"works","outcome":"fail","traceIds":["FR-001-AC-1"]}]}"#;
const CORE: &str = "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src/core]\n";

/// What a case does to the files of a repository.
type Change = fn(&Repo);

/// A repository with one criterion, its test and a covered folder, all committed.
struct Repo {
    fixture: Fixture,
}

impl Repo {
    /// The files, before anything is a repository.
    fn plain(footprints: &str) -> Self {
        let repo = Self {
            fixture: Fixture::new(),
        };
        repo.write("tests/a.rs", TAGGED);
        repo.write("src/core/a.rs", "pub fn a() {}\n");
        repo.write("src/core/sub/b.rs", "pub fn b() {}\n");
        repo.write("src/top.rs", "pub fn top() {}\n");
        repo.write("spec/evidence/footprints.yaml", footprints);
        repo
    }

    fn new(footprints: &str) -> Self {
        let repo = Self::plain(footprints);
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.commit("base");
        repo
    }

    fn path(&self, path: &str) -> PathBuf {
        self.fixture.repo.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn git_in(&self, directory: &str, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(arguments)
            .current_dir(self.path(directory))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn git(&self, arguments: &[&str]) -> String {
        self.git_in(".", arguments)
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", message]);
    }

    /// Mode and id of a path in a commit, as a record states them.
    fn at(&self, commit: &str, path: &str) -> Value {
        let line = self.git(&["ls-tree", commit, "--", path]);
        let mut fields = line.split_whitespace();
        let (mode, _kind, id) = (fields.next(), fields.next(), fields.next());
        json!({ "mode": mode.unwrap_or(""), "id": id.unwrap_or("") })
    }

    fn results(&self, text: &str) -> PathBuf {
        let path = self.path("target/results.json");
        self.write("target/results.json", text);
        self.write("target/.gitignore", "*\n");
        path
    }

    /// Record the results that were written before.
    fn record_with(&self, suite: &str, second: u32, extra: &[&str]) -> Output {
        let timestamp = format!("2026-12-22T00:00:0{second}Z");
        let mut arguments = vec!["evidence", "record", "--module", ".", "--suite", suite];
        if !extra.contains(&"--adapter") {
            arguments.extend(["--adapter", "entries"]);
        }
        arguments.extend(["--tool", "runner 1.0.0"]);
        arguments.extend(["--timestamp", &timestamp]);
        if !extra.contains(&"--results") {
            arguments.extend(["--results", "target/results.json"]);
        }
        arguments.extend(extra);
        self.fixture.quoin(&arguments)
    }

    fn stored(&self, suite: &str, second: u32) -> PathBuf {
        self.path(&format!(
            "spec/evidence/runs/{suite}/2026-12-22T00~3A00~3A0{second}Z.json"
        ))
    }

    fn stored_run(&self, suite: &str, second: u32) -> Value {
        serde_json::from_slice(&fs::read(self.stored(suite, second)).unwrap()).unwrap()
    }

    /// Write a passing result and record it; the `source` of the stored run.
    fn run(&self, second: u32) -> Value {
        self.results(PASS);
        let output = self.record_with("SUITE-1", second, &[]);
        assert!(output.status.success(), "{output:?}");
        self.stored_run("SUITE-1", second)["source"].clone()
    }
}

/// Longer than the step of a file system's clock.
fn tick() {
    std::thread::sleep(Duration::from_millis(50));
}

fn keys(object: &Value) -> Vec<&str> {
    let members = object.as_object().into_iter().flatten();
    members.map(|(key, _)| key.as_str()).collect()
}

#[trace("FR-296-AC-1", "FR-030-AC-1")]
#[test]
fn a_run_states_the_objects_of_what_it_covered() {
    let repo = Repo::new(
        "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src/core/, src/top.rs]\n  SUITE-9: [src/other]\n",
    );
    let source = repo.run(1);
    let stored = repo.stored_run("SUITE-1", 1);
    assert_eq!(stored["schemaVersion"], 3);
    assert_eq!(source["state"], "read", "{stored}");
    let covered = ["spec/FR-001.md", "src/core", "src/top.rs", "tests/a.rs"];
    assert_eq!(keys(&source["objects"]), covered);
    assert_eq!(source["unstated"], json!({}));
    for path in covered {
        assert_eq!(source["objects"][path], repo.at("HEAD", path), "{path}");
    }
    let head = repo.git(&["rev-parse", "HEAD"]);
    assert!(!stored.to_string().contains(head.trim()), "{stored}");
}

#[trace("FR-296-AC-2")]
#[test]
fn a_fix_after_the_run_differs_after_a_squash_merge() {
    let repo = Repo::new(CORE);
    repo.git(&["switch", "--quiet", "--create", "feature"]);
    repo.write("src/core/a.rs", "pub fn a() { broken() }\n");
    let source = repo.run(1);
    repo.commit("the change and its run");
    repo.write("src/core/a.rs", "pub fn a() { fixed() }\n");
    repo.commit("a later fix");
    repo.git(&["switch", "--quiet", "main"]);
    repo.git(&["merge", "--quiet", "--squash", "feature"]);
    repo.commit("one commit");
    let objects = &source["objects"];
    assert_eq!(source["state"], "read");
    assert_ne!(objects["src/core"], repo.at("HEAD", "src/core"));
    assert_eq!(objects["tests/a.rs"], repo.at("HEAD", "tests/a.rs"));
}

#[trace("FR-296-AC-3")]
#[test]
fn a_rebase_over_another_change_differs_only_when_it_is_covered() {
    for (changed, is_same) in [("src/core/theirs.rs", false), ("docs/theirs.md", true)] {
        let repo = Repo::new(CORE);
        repo.git(&["switch", "--quiet", "--create", "theirs"]);
        repo.write(changed, "older\n");
        repo.commit("an older change of somebody else");
        repo.git(&["switch", "--quiet", "main"]);
        repo.write("src/core/mine.rs", "pub fn mine() {}\n");
        let source = repo.run(1);
        repo.commit("my change and its run");
        repo.git(&["rebase", "--quiet", "theirs"]);
        assert_eq!(source["state"], "read");
        let recorded = &source["objects"]["src/core"];
        assert_eq!(
            *recorded == repo.at("HEAD", "src/core"),
            is_same,
            "{changed}"
        );
    }
}

#[trace("FR-296-AC-4")]
#[test]
fn uncommitted_edits_are_in_the_ids() {
    let edit: [(&str, Change); 3] = [
        ("edited", |repo| repo.write("src/core/a.rs", "edited\n")),
        ("new", |repo| repo.write("src/core/new/c.rs", "new\n")),
        ("deleted", |repo| {
            fs::remove_file(repo.path("src/core/a.rs")).unwrap();
        }),
    ];
    for (name, change) in edit {
        let repo = Repo::new(CORE);
        change(&repo);
        let source = repo.run(1);
        let recorded = &source["objects"]["src/core"];
        assert_eq!(recorded["mode"], "040000", "{name}: {source}");
        assert_ne!(*recorded, repo.at("HEAD", "src/core"), "{name}");
        repo.commit("the edit");
        assert_eq!(*recorded, repo.at("HEAD", "src/core"), "{name}");
    }
}

#[trace("FR-296-AC-5")]
#[test]
fn a_run_on_a_branch_that_lacks_a_change_differs_from_the_merge() {
    let repo = Repo::new(CORE);
    repo.git(&["switch", "--quiet", "--create", "feature"]);
    repo.write("src/core/mine.rs", "pub fn mine() {}\n");
    let source = repo.run(1);
    repo.commit("my change and its run");
    repo.git(&["switch", "--quiet", "main"]);
    repo.write("src/core/sub/b.rs", "pub fn b() { changed_on_main() }\n");
    repo.commit("a change of main");
    repo.git(&["merge", "--quiet", "--no-edit", "feature"]);
    let recorded = &source["objects"]["src/core"];
    assert_eq!(source["state"], "read");
    assert_eq!(*recorded, repo.at("feature", "src/core"));
    assert_ne!(*recorded, repo.at("HEAD", "src/core"));
}

#[trace("FR-296-AC-6")]
#[test]
fn a_path_that_cannot_be_stated_says_why() {
    let repo = Repo::new(
        "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src/core, src/Core, build, spec, spec/evidence/suites.md, vendor, assets, name]\n",
    );
    repo.write("build/out.o", "ignored\n");
    repo.write(".gitignore", "build/\n");
    repo.write("vendor/dep/lib.c", "int x;\n");
    repo.git_in("vendor/dep", &["init", "--quiet"]);
    repo.git_in("vendor/dep", &["add", "--all"]);
    repo.git_in("vendor/dep", &["commit", "--quiet", "-m", "dep"]);
    repo.write("assets/logo.bin", "large\n");
    repo.write(".gitattributes", "*.bin filter=lfs\n");
    let source = repo.run(1);
    let expected = json!({
        "assets": "converted-by-git", "build": "no-file", "name": "no-file",
        "spec": "evidence-store", "spec/evidence/suites.md": "evidence-store",
        "src/Core": "no-file", "vendor": "submodule",
    });
    assert_eq!(source["unstated"], expected, "{source}");
    let stated = ["spec/FR-001.md", "src/core", "tests/a.rs"];
    assert_eq!(keys(&source["objects"]), stated);
}

#[cfg(target_os = "linux")]
#[trace("FR-296-AC-6")]
#[test]
fn a_file_name_that_is_not_utf8_is_not_stated() {
    use std::os::unix::ffi::OsStrExt as _;
    let repo = Repo::new(CORE);
    let name = std::ffi::OsStr::from_bytes(b"src/core/a\xfe.txt");
    fs::write(repo.fixture.repo.path().join(name), "x").unwrap();
    let source = repo.run(1);
    assert_eq!(source["unstated"], json!({ "src/core": "name-not-utf8" }));
}

#[trace("FR-296-AC-7")]
#[test]
fn a_change_after_the_results_is_not_taken_for_the_source_of_the_run() {
    let changes: [(&str, Change); 4] = [
        ("src/core", |repo| repo.write("src/core/a.rs", "edited\n")),
        ("src/core", |repo| repo.write("src/core/sub/c.rs", "new\n")),
        ("src/core", |repo| {
            fs::remove_file(repo.path("src/core/sub/b.rs")).unwrap();
        }),
        ("tests/a.rs", |repo| repo.write("tests/a.rs", TAGGED)),
    ];
    for (path, change) in changes {
        let repo = Repo::new(CORE);
        repo.write("src/core/sub/d.rs", "keeps the folder\n");
        repo.results(PASS);
        tick();
        change(&repo);
        let output = repo.record_with("SUITE-1", 1, &[]);
        assert!(output.status.success(), "{output:?}");
        let source = repo.stored_run("SUITE-1", 1)["source"].clone();
        assert_eq!(source["unstated"], json!({ path: "changed-after-results" }));
        assert_eq!(source["objects"].as_object().unwrap().len(), 2, "{source}");
    }
}

#[trace("FR-296-AC-8", "FR-296-AC-15")]
#[test]
fn a_source_that_nobody_knows_is_not_guessed() {
    let not_known = |reason: &str| json!({ "state": "not-known", "reason": reason });
    let repo = Repo::plain(CORE);
    assert_eq!(repo.run(1), not_known("not-a-git-repository"));

    let repo = Repo::new(CORE);
    repo.results(PASS);
    let output = repo.record_with("SUITE-1", 1, &["--imported"]);
    let run = repo.stored_run("SUITE-1", 1);
    assert_eq!(run["source"], not_known("imported-result"));
    assert_eq!(run["schemaVersion"], 3);
    let text = String::from_utf8(output.stdout).unwrap();
    let line = "  source not known: imported-result";
    assert!(text.lines().any(|it| it == line), "{text}");

    let output = repo.record_with("SUITE-1", 3, &["--imported", "--adapter", "sarif"]);
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("--imported"), "{message}");

    // Standard input has no time at which it was written.
    let mut child = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["evidence", "record", "--module", ".", "--suite", "SUITE-1"])
        .args(["--adapter", "entries", "--tool", "runner 1.0.0"])
        .args(["--timestamp", "2026-12-22T00:00:02Z", "--results", "-"])
        .current_dir(repo.path("."))
        .env("IX_HOME", repo.path("target/home"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), PASS.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
    let source = &repo.stored_run("SUITE-1", 2)["source"];
    assert_eq!(*source, not_known("results-time-not-known"));
}

#[cfg(unix)]
#[trace("FR-296-AC-9", "FR-296-AC-15")]
#[test]
fn links_are_followed_to_what_they_lead_to() {
    use std::os::unix::fs::symlink;
    let repo = Repo::new(
        "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [src/core, alias/deep/b.rs]\n",
    );
    repo.write("shared/real/x.rs", "x\n");
    repo.write("shared/real/unused.rs", "unused\n");
    // src/core/link.rs -> shared/hop.rs -> shared/real/x.rs
    symlink("../../shared/hop.rs", repo.path("src/core/link.rs")).unwrap();
    symlink("real/x.rs", repo.path("shared/hop.rs")).unwrap();
    // Inside the folder, so its tree has it already.
    symlink("a.rs", repo.path("src/core/near.rs")).unwrap();
    symlink("..", repo.path("src/core/sub/up")).unwrap();
    // A covered path through a link: alias/deep -> ../other
    repo.write("other/b.rs", "b\n");
    fs::create_dir(repo.path("alias")).unwrap();
    symlink("../other", repo.path("alias/deep")).unwrap();
    // Links that lead nowhere.
    symlink("../../../outside.rs", repo.path("src/core/out.rs")).unwrap();
    symlink("/etc/hostname", repo.path("src/core/root.rs")).unwrap();
    symlink("missing.rs", repo.path("src/core/none.rs")).unwrap();
    symlink("loop_b.rs", repo.path("src/core/loop_a.rs")).unwrap();
    symlink("loop_a.rs", repo.path("src/core/loop_b.rs")).unwrap();
    repo.results(PASS);
    let output = repo.record_with("SUITE-1", 1, &[]);
    let source = repo.stored_run("SUITE-1", 1)["source"].clone();
    assert_eq!(
        source["unstated"],
        json!({
            "src/core/loop_a.rs": "link-loop", "src/core/loop_b.rs": "link-loop",
            "src/core/none.rs": "no-file", "src/core/out.rs": "outside-repository",
            "src/core/root.rs": "outside-repository",
        }),
        "{source}"
    );
    let stated = [
        "alias/deep",
        "other/b.rs",
        "shared/hop.rs",
        "shared/real/x.rs",
        "spec/FR-001.md",
        "src/core",
        "tests/a.rs",
    ];
    assert_eq!(keys(&source["objects"]), stated);
    repo.commit("the links");
    for path in stated {
        assert_eq!(source["objects"][path], repo.at("HEAD", path), "{path}");
    }
    assert_eq!(source["objects"]["alias/deep"]["mode"], "120000");
    let text = String::from_utf8(output.stdout).unwrap();
    let line = "  source not stated: src/core/none.rs (no-file)";
    assert!(text.lines().any(|it| it == line), "{text}");
}

#[trace("FR-296-AC-10")]
#[test]
fn a_footprint_that_is_not_valid_is_refused_before_anything_is_written() {
    let one = |entry: &str| {
        format!("protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [{entry}]\n")
    };
    let cases = [
        (one("\"src/**\""), "src/**"),
        (one("\"!src/core\""), "!src/core"),
        (one("src/../core"), "src/../core"),
        (one("/src"), "/src"),
        (one("."), "."),
        (one(""), "SUITE-1"),
        (one("[]"), "footprints.yaml"),
        ("protocol: other/v1\nsuites: {}\n".to_owned(), "protocol"),
        ("suites: {}\n".to_owned(), "protocol"),
    ];
    for (text, named) in cases {
        let repo = Repo::new(&text);
        repo.results(PASS);
        let output = repo.record_with("SUITE-1", 1, &[]);
        assert!(!output.status.success(), "{text}");
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(message.contains("footprints.yaml"), "{text}: {message}");
        assert!(message.contains(named), "{text}: {message}");
        let store: Vec<_> = fs::read_dir(repo.path("spec/evidence")).unwrap().collect();
        assert_eq!(
            store.len(),
            2,
            "{text}: only the footprints and the registry"
        );
    }
    let other = "protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-2: [src/core]\n";
    let source = Repo::new(other).run(1);
    assert_eq!(keys(&source["objects"]), ["spec/FR-001.md", "tests/a.rs"]);
    let repo = Repo::new(CORE);
    fs::remove_file(repo.path("spec/evidence/footprints.yaml")).unwrap();
    let source = repo.run(1);
    assert_eq!(keys(&source["objects"]), ["spec/FR-001.md", "tests/a.rs"]);
}

#[trace("FR-296-AC-12", "FR-030-AC-3")]
#[test]
fn recording_a_stored_run_again_keeps_the_source_it_states() {
    let repo = Repo::new(CORE);
    assert_eq!(repo.run(1)["state"], "read");
    let path = repo.stored("SUITE-1", 1);
    let current = fs::read(&path).unwrap();
    let mut old: Value = serde_json::from_slice(&current).unwrap();
    old["schemaVersion"] = json!(1);
    old.as_object_mut().unwrap().remove("source");
    let old = quoin_store::parse_strict_json_str(&old.to_string()).unwrap();
    let old = quoin_store::canonical_json_bytes(&old).unwrap();
    repo.write("src/core/a.rs", "changed since\n");
    for stored in [current, old] {
        fs::write(&path, &stored).unwrap();
        repo.results(PASS);
        let output = repo.record_with("SUITE-1", 1, &[]);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(fs::read(&path).unwrap(), stored);
        repo.results(FAIL);
        let output = repo.record_with("SUITE-1", 1, &[]);
        assert!(!output.status.success(), "{output:?}");
        assert_eq!(fs::read(&path).unwrap(), stored);
    }
}

#[cfg(unix)]
#[trace("FR-296-AC-13")]
#[test]
fn the_recording_does_not_touch_the_repository() {
    let repo = Repo::new(CORE);
    repo.write(".gitattributes", "*.txt text\n");
    repo.commit("attributes");
    // Git stores the text with LF, whatever the file has.
    repo.write("src/core/lines.txt", "one\r\ntwo\r\n");
    repo.write(".gitattributes", "*.txt text\n*.rs filter=mark\n");
    let marker = repo.path("target/filter-ran");
    repo.results(PASS);
    let clean = format!("touch '{}'; cat", marker.display());
    repo.git(&["config", "filter.mark.clean", &clean]);
    let index = fs::read(repo.path(".git/index")).unwrap();
    let objects = repo.git(&["count-objects", "-v"]);
    let source = repo.run(1);
    assert!(!marker.exists(), "a filter of the repository ran");
    assert_eq!(fs::read(repo.path(".git/index")).unwrap(), index);
    assert_eq!(repo.git(&["count-objects", "-v"]), objects);
    assert_eq!(source["unstated"]["src/core"], "converted-by-git");

    repo.write(".gitattributes", "*.txt text\n");
    let source = repo.run(2);
    repo.commit("the lines");
    assert_eq!(source["objects"]["src/core"], repo.at("HEAD", "src/core"));
}

#[trace("FR-296-AC-14")]
#[test]
fn a_renamed_suite_does_not_hide_the_failure_of_the_old_name() {
    let repo = Repo::new(CORE);
    repo.run(1);
    repo.results(FAIL);
    repo.record_with("SUITE-1", 2, &[]);
    repo.write(
        "spec/evidence/footprints.yaml",
        &CORE.replace("SUITE-1", "SUITE-2"),
    );
    repo.results(PASS);
    let output = repo.record_with("SUITE-2", 3, &[]);
    assert!(output.status.success(), "{output:?}");
    let report = repo.fixture.json();
    let findings = report["findings"].as_array().unwrap();
    let is_named = findings.iter().any(|finding| {
        finding["kind"] == "stale-evidence" && finding.to_string().contains("SUITE-1:works")
    });
    assert!(is_named, "{report}");
    assert_eq!(report["healthy"], json!([]));
    let [passed, renamed] =
        [("SUITE-1", 1), ("SUITE-2", 3)].map(|(suite, at)| repo.stored_run(suite, at));
    assert_eq!(passed["source"]["state"], "read");
    assert_eq!(passed["source"], renamed["source"]);
}

#[trace("FR-296-AC-13")]
#[test]
fn a_file_that_the_index_holds_with_crlf_keeps_it_as_git_does() {
    for by_attribute in [true, false] {
        let repo = Repo::new(CORE);
        repo.write("src/core/crlf.txt", "one\r\n");
        repo.commit("a file with CRLF");
        if by_attribute {
            repo.write(".gitattributes", "* text=auto\n");
        } else {
            repo.git(&["config", "core.autocrlf", "true"]);
        }
        repo.write("src/core/crlf.txt", "one\r\ntwo\r\n");
        repo.write("src/core/new.txt", "new\r\n");
        let source = repo.run(1);
        repo.commit("the edit");
        assert_eq!(
            source["objects"]["src/core"],
            repo.at("HEAD", "src/core"),
            "{by_attribute}: {source}"
        );
    }
}

/// Record after `change`, which is made once the results are written.
fn run_after(repo: &Repo, change: impl FnOnce(&Repo)) -> Value {
    repo.results(PASS);
    tick();
    change(repo);
    let output = repo.record_with("SUITE-1", 1, &[]);
    assert!(output.status.success(), "{output:?}");
    repo.stored_run("SUITE-1", 1)["source"].clone()
}

#[cfg(unix)]
#[trace("FR-296-AC-7")]
#[test]
fn a_folder_above_that_was_replaced_is_not_taken_for_the_source_of_the_run() {
    let repo = Repo::new(CORE);
    repo.write("tried/core/a.rs", "tried\n");
    // The suite runs on `tried`, and then the files of before are back.
    fs::rename(repo.path("src"), repo.path("orig")).unwrap();
    fs::rename(repo.path("tried"), repo.path("src")).unwrap();
    let source = run_after(&repo, |repo| {
        fs::rename(repo.path("src"), repo.path("tried")).unwrap();
        fs::rename(repo.path("orig"), repo.path("src")).unwrap();
    });
    let expected = json!({ "src/core": "changed-after-results" });
    assert_eq!(source["unstated"], expected, "{source}");
    assert!(source["objects"]["src/core"].is_null(), "{source}");
}

#[trace("FR-296-AC-7")]
#[test]
fn an_untracked_file_deleted_from_its_own_folder_after_the_results_is_noticed() {
    // An allow list ignores every name that it does not include again. The second
    // one ignores the content of a folder, not the folder.
    let allow_list = "*\n!*/\n!*.rs\n!*.md\n!*.yaml\n!.gitignore\n";
    let content_only = "src/core/new/*\n!src/core/new/*.rs\n";
    for (ignored, file) in [
        ("", "src/core/new/c.rs"),
        (allow_list, "src/core/new/c.rs"),
        // The folder above the deleted file has tracked files.
        (allow_list, "src/core/sub/new/c.rs"),
        (content_only, "src/core/new/c.rs"),
    ] {
        let repo = Repo::new(CORE);
        repo.write(".gitignore", ignored);
        repo.write(file, "not tracked\n");
        let source = run_after(&repo, |repo| {
            fs::remove_file(repo.path(file)).unwrap();
        });
        let expected = json!({ "src/core": "changed-after-results" });
        assert_eq!(source["unstated"], expected, "{ignored:?} {file}: {source}");
    }
}

#[cfg(unix)]
#[trace("FR-296-AC-7")]
#[test]
fn a_folder_above_the_repository_option_that_was_replaced_is_noticed() {
    let repo = Repo {
        fixture: Fixture::new(),
    };
    repo.write(
        "mono/pkg/spec/FR-001.md",
        &fs::read_to_string(repo.path("spec/FR-001.md")).unwrap(),
    );
    repo.write("mono/pkg/tests/a.rs", TAGGED);
    repo.write("mono/pkg/src/core/a.rs", "pub fn a() {}\n");
    repo.write("mono/pkg/spec/evidence/footprints.yaml", CORE);
    crate::suite_registry::declare_suites(&repo.path("mono/pkg"), &["SUITE-1"]);
    repo.git(&["init", "--quiet", "--initial-branch=main"]);
    repo.commit("base");
    repo.write("tried/pkg/src/core/a.rs", "tried\n");
    // The suite runs on `tried`, and then the files of before are back.
    fs::rename(repo.path("mono"), repo.path("orig")).unwrap();
    fs::rename(repo.path("tried"), repo.path("mono")).unwrap();
    repo.results(PASS);
    tick();
    fs::rename(repo.path("mono"), repo.path("tried")).unwrap();
    fs::rename(repo.path("orig"), repo.path("mono")).unwrap();
    let output = repo.record_with("SUITE-1", 1, &["--repo", "mono/pkg"]);
    assert!(output.status.success(), "{output:?}");
    let run = repo.path("mono/pkg/spec/evidence/runs/SUITE-1/2026-12-22T00~3A00~3A01Z.json");
    let run: Value = serde_json::from_slice(&fs::read(run).unwrap()).unwrap();
    let source = &run["source"];
    // Everything that was covered is below the folder.
    let changed = "changed-after-results";
    let expected = json!({ "spec/FR-001.md": changed, "src/core": changed, "tests/a.rs": changed });
    assert_eq!(source["unstated"], expected, "{source}");
    assert_eq!(source["objects"], json!({}), "{source}");
}

#[trace("FR-296-AC-7")]
#[test]
fn an_ignored_folder_that_changes_after_the_results_changes_nothing() {
    let repo = Repo::new(CORE);
    repo.write(".gitignore", "build/\n");
    repo.write("src/core/build/out", "1\n");
    repo.write("src/core/cache/.gitignore", "*\n");
    let source = run_after(&repo, |repo| {
        repo.write("src/core/build/later", "2\n");
        repo.write("src/core/cache/later", "2\n");
    });
    assert_eq!(source["unstated"], json!({}), "{source}");
}

#[cfg(unix)]
#[trace("FR-296-AC-7", "FR-296-AC-9")]
#[test]
fn the_end_of_a_link_that_was_switched_after_the_results_is_not_stated() {
    use std::os::unix::fs::symlink;
    let repo =
        Repo::new("protocol: quoin.evidence-footprint/v1\nsuites:\n  SUITE-1: [current/x.rs]\n");
    repo.write("v1/x.rs", "1\n");
    repo.write("v2/x.rs", "2\n");
    symlink("v1", repo.path("current")).unwrap();
    let source = run_after(&repo, |repo| {
        fs::remove_file(repo.path("current")).unwrap();
        symlink("v2", repo.path("current")).unwrap();
    });
    let expected = json!({
        "current": "changed-after-results", "v2/x.rs": "changed-after-results",
    });
    assert_eq!(source["unstated"], expected, "{source}");
    assert_eq!(keys(&source["objects"]), ["spec/FR-001.md", "tests/a.rs"]);
}

#[trace("FR-296-AC-6", "FR-296-AC-15")]
#[test]
fn a_file_that_only_the_users_configuration_ignores_is_named() {
    let repo = Repo::new(CORE);
    repo.write("target/.gitignore", "*\n");
    repo.write("target/excludes", ".DS_Store\n");
    let excludes = repo.path("target/excludes");
    repo.git(&["config", "core.excludesFile", excludes.to_str().unwrap()]);
    repo.write("src/core/.DS_Store", "mine\n");
    repo.results(PASS);
    let output = repo.record_with("SUITE-1", 1, &[]);
    let source = repo.stored_run("SUITE-1", 1)["source"].clone();
    let expected = json!({
        "src/core": "ignored-by-user-config",
        "src/core/.DS_Store": "ignored-by-user-config",
    });
    assert_eq!(source["unstated"], expected, "{source}");
    let text = String::from_utf8(output.stdout).unwrap();
    let line = "  source not stated: src/core/.DS_Store (ignored-by-user-config)";
    assert!(text.lines().any(|it| it == line), "{text}");
}

#[trace("FR-296-AC-15")]
#[test]
fn a_test_whose_name_is_not_in_the_source_is_named() {
    let repo = Repo::new(CORE);
    repo.results(
        r#"{"entries":[{"symbol":"works[1]","outcome":"pass","traceIds":["FR-001-AC-1"]}]}"#,
    );
    let output = repo.record_with("SUITE-1", 1, &[]);
    assert!(output.status.success(), "{output:?}");
    let source = repo.stored_run("SUITE-1", 1)["source"].clone();
    let expected = json!({ "works[1]": "name-not-in-source" });
    assert_eq!(source["unstatedTests"], expected, "{source}");
    let text = String::from_utf8(output.stdout).unwrap();
    let line = "  source not stated: test works[1] (name-not-in-source)";
    assert!(text.lines().any(|it| it == line), "{text}");
}

#[trace("FR-296-AC-8")]
#[test]
fn a_repository_that_git_cannot_read_gives_no_source() {
    let repo = Repo::plain(CORE);
    repo.write(".git", "gitdir: /nonexistent\n");
    let expected = json!({ "state": "not-known", "reason": "git-failed" });
    assert_eq!(repo.run(1), expected);
}

#[cfg(unix)]
#[trace("FR-296-AC-6")]
#[test]
fn a_file_that_cannot_be_read_is_not_stated() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = Repo::new(CORE);
    let path = repo.path("src/core/a.rs");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    // The superuser reads it all the same.
    if fs::File::open(&path).is_ok() {
        return;
    }
    let source = repo.run(1);
    let expected = json!({ "src/core": "unreadable" });
    assert_eq!(source["unstated"], expected, "{source}");
}

/// A rule that ends in `/` names folders, so it includes files that only it shows.
#[trace("FR-296-AC-7")]
#[test]
fn a_folder_included_again_with_a_slash_is_looked_at() {
    for ignored in [
        "src/core/gen/*\n!src/core/gen/keep/\n",
        "src/core/gen/*\n!src/core/gen/k*/\n",
    ] {
        // The file is deleted after the results, and then its folder too.
        for takes_folder in [false, true] {
            let repo = Repo::new(CORE);
            repo.write(".gitignore", ignored);
            let without = repo.at("HEAD", "src/core");
            repo.write("src/core/gen/keep/c.rs", "not tracked\n");
            let source = run_after(&repo, |repo| {
                fs::remove_file(repo.path("src/core/gen/keep/c.rs")).unwrap();
                if takes_folder {
                    fs::remove_dir(repo.path("src/core/gen/keep")).unwrap();
                }
            });
            assert_ne!(
                source["objects"]["src/core"], without,
                "{ignored}: {source}"
            );
            assert_eq!(
                source["unstated"],
                json!({ "src/core": "changed-after-results" }),
                "{ignored}: {source}"
            );
        }
    }
}

/// The same file is in the id when nothing deletes it.
#[trace("FR-296-AC-7")]
#[test]
fn a_file_in_a_folder_included_again_with_a_slash_is_in_the_id() {
    let repo = Repo::new(CORE);
    repo.write(".gitignore", "src/core/gen/*\n!src/core/gen/keep/\n");
    let without = repo.at("HEAD", "src/core");
    repo.write("src/core/gen/keep/c.rs", "not tracked\n");
    let source = run_after(&repo, |_| {});
    assert_eq!(source["unstated"], json!({}), "{source}");
    assert_ne!(source["objects"]["src/core"], without, "{source}");
}
