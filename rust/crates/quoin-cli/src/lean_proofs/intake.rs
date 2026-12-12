// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Authenticated admission and read-only presentation of Lean proof reports.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::{Response, canonical_json};
use quoin_evidence::lean_proofs::{
    MAX_REPORT_BYTES, ProofReport, ProofResult, parse_report, parse_selections,
};
use quoin_evidence::{DiskEvidence, EvidenceSource};
use quoin_quire::coverage::{LeanProofLink, Request, lean_proof_links};
use quoin_quire::ids::ScopeRoot;
use quoin_store::attachment::{is_sha256_hex, sha256_hex};
use quoin_store::bounded_read::read_regular_file_bounded;
use quoin_store::trusted_git::{self, Content, Untracked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::snapshot;
use crate::ci_collector::{Collector, Subject, Verified};
use crate::evidence::{json_arg, repo_arg, required};

const SUBJECT: &str = "lean-proof-observation.json";
const PURPOSE: &str = "quoin.lean-proof-observation/v1";
const STORE_DIR: &str = "lean-proofs";
const MAX_BUNDLE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RETAINED_BYTES: u64 = (MAX_BUNDLE_BYTES + MAX_REPORT_BYTES as u64) * 2 + 1024;

pub(crate) fn record_command() -> Command {
    shared_arguments(
        Command::new("record-lean-proofs")
            .about("Verify and retain a signed Lean proof report")
            .arg(
                Arg::new("input")
                    .long("input")
                    .value_name("REPORT")
                    .required(true),
            )
            .arg(
                Arg::new("bundle")
                    .long("bundle")
                    .value_name("BUNDLE")
                    .required(true),
            ),
    )
}

pub(crate) fn view_command() -> Command {
    shared_arguments(
        Command::new("lean-proofs")
            .about("Read authenticated Lean proof results for this revision"),
    )
}

fn shared_arguments(command: Command) -> Command {
    command
        .arg(repo_arg())
        .arg(json_arg())
        .arg(
            Arg::new("module")
                .long("module")
                .value_name("DIR")
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("github-repository")
                .long("github-repository")
                .required(true),
        )
        .arg(
            Arg::new("base-branch")
                .long("base-branch")
                .default_value("main"),
        )
        .arg(
            Arg::new("engineering-assurance")
                .long("engineering-assurance")
                .required(true),
        )
}

/// The raw signed bytes remain inside the record, even when their whitespace
/// differs from Quoin's canonical formatting.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Retained {
    report: String,
    bundle: String,
}

struct Intake {
    trust: Collector,
    modules: Vec<String>,
}

impl Intake {
    fn from_arguments(arguments: &ArgMatches) -> Result<Self, String> {
        let repo = PathBuf::from(required(arguments, "repo")?)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        sealed_head(&repo)?;
        let verifier = PathBuf::from(required(arguments, "engineering-assurance")?);
        if !verifier.is_absolute() || !verifier.is_file() {
            return Err("lean-proof-verifier: --engineering-assurance must name an absolute executable path".to_owned());
        }
        Ok(Self {
            trust: Collector {
                repository: repo,
                github_repository: required(arguments, "github-repository")?,
                base_branch: required(arguments, "base-branch")?,
                engineering_assurance: verifier,
                gh: "gh".into(),
            },
            modules: arguments
                .get_many::<String>("module")
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
        })
    }

    fn repo(&self) -> &Path {
        &self.trust.repository
    }

    #[implements("FR-241-AC-2")]
    fn verify(
        &self,
        retained: &Retained,
        digest: &str,
        revision: &str,
    ) -> Result<Verified, String> {
        let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
        let bundle = scratch.path().join("proof-observation.sigstore.json");
        fs::write(&bundle, &retained.bundle).map_err(|error| error.to_string())?;
        let verified = self
            .trust
            .verify(
                bundle
                    .to_str()
                    .ok_or("lean-proof-bundle: scratch path is not UTF-8")?,
                &[Subject {
                    name: SUBJECT.to_owned(),
                    sha256: digest.to_owned(),
                }],
            )
            .map_err(|(_, message)| format!("lean-proof-provenance: {message}"))?;
        require_provenance(revision, &verified.commit, &verified.predicate)?;
        Ok(verified)
    }

    #[implements("FR-241-AC-3")]
    fn reconcile(&self, report: &ProofReport) -> Result<(), String> {
        require_revision(&report.revision, &sealed_head(self.repo())?)?;
        let bytes =
            snapshot::committed_selection(self.repo(), &report.revision, &report.selection_path)
                .ok_or("lean-proof-selection: the selected document is absent from the revision")?;
        let selection = parse_selections(&bytes).map_err(|error| error.to_string())?;
        if !selection
            .selections
            .iter()
            .eq(report.observations.iter().map(|entry| &entry.selection))
        {
            return Err(
                "lean-proof-selection: report tuples differ from the committed selection"
                    .to_owned(),
            );
        }
        let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
        let root = snapshot::materialize_source(self.repo(), &report.revision, scratch.path())
            .ok_or("lean-proof-source: cannot read the committed source tree")?;
        let modules = self.snapshot_modules(&root)?;
        let request = Request {
            scope: ScopeRoot::open(&root).map_err(|error| error.to_string())?,
            modules: crate::analysis_evidence::module_selection(&modules)?,
        };
        let links = lean_proof_links(&request, &self.trust.github_repository)
            .map_err(|error| format!("lean-proof-trace: {error}"))?;
        require_links(report, &links)
    }

    fn snapshot_modules(&self, snapshot: &Path) -> Result<Vec<String>, String> {
        self.modules
            .iter()
            .map(|raw| {
                let path = Path::new(raw)
                    .canonicalize()
                    .map_err(|error| error.to_string())?;
                let path = path
                    .strip_prefix(self.repo())
                    .map_or(path.clone(), |relative| snapshot.join(relative));
                path.into_os_string()
                    .into_string()
                    .map_err(|_| "module path is not UTF-8".to_owned())
            })
            .collect()
    }
}

#[implements("FR-241-AC-1", "FR-241-AC-2", "FR-241-AC-3", "FR-241-AC-5")]
pub(crate) fn record(arguments: &ArgMatches) -> Result<Response, String> {
    let intake = Intake::from_arguments(arguments)?;
    let retained = Retained {
        report: read_text(
            Path::new(&required(arguments, "input")?),
            MAX_REPORT_BYTES as u64,
        )?,
        bundle: read_text(Path::new(&required(arguments, "bundle")?), MAX_BUNDLE_BYTES)?,
    };
    let report = parse_report(retained.report.as_bytes()).map_err(|error| error.to_string())?;
    require_revision(&report.revision, &sealed_head(intake.repo())?)?;
    let digest = sha256_hex(retained.report.as_bytes());
    intake.verify(&retained, &digest, &report.revision)?;
    intake.reconcile(&report)?;
    let path = record_path(&report.revision, &digest);
    let created = store_verified(&intake, &retained, &report.revision, &digest, &path)?;
    let rendered = if arguments.get_flag("json") {
        canonical_json(&json!({
            "revision": report.revision, "digest": digest, "path": path, "created": created,
        }))
        .map_err(|error| error.to_string())?
    } else {
        format!(
            "{} spec/evidence/{path}",
            if created { "Recorded" } else { "Retained" }
        )
    };
    Ok(Response::ok(json!({ "rendered": rendered })))
}

#[implements("FR-241-AC-1", "FR-241-AC-5")]
fn store_verified(
    intake: &Intake,
    retained: &Retained,
    revision: &str,
    digest: &str,
    path: &str,
) -> Result<bool, String> {
    let mut store = DiskEvidence::new(intake.repo());
    let store_path = checked_store_path(store.root(), path)?;
    let _lock = store.lock_store().map_err(|error| error.to_string())?;
    require_revision(revision, &sealed_head(intake.repo())?)?;
    if store_path.exists() {
        let existing = read_retained(&store_path)?;
        if existing.report != retained.report {
            return Err(
                "lean-proof-retained: stored bytes differ from the verified report".to_owned(),
            );
        }
        if existing.bundle != retained.bundle {
            intake.verify(&existing, digest, revision)?;
        }
        Ok(false)
    } else {
        let bytes = canonical_json(retained).map_err(|error| error.to_string())?;
        store
            .publish(path, bytes.as_bytes())
            .map_err(|error| error.to_string())
    }
}

#[derive(Serialize)]
struct EvidenceEntry {
    digest: String,
    selection: quoin_evidence::lean_proofs::ProofSelection,
    result: ProofResult,
    workflow: String,
    run: u64,
    attempt: u64,
}

#[implements("FR-241-AC-4", "FR-241-AC-5")]
pub(crate) fn view(arguments: &ArgMatches) -> Result<Response, String> {
    let intake = Intake::from_arguments(arguments)?;
    let revision = sealed_head(intake.repo())?;
    let store = DiskEvidence::new(intake.repo());
    let directory = format!("{STORE_DIR}/{revision}");
    checked_store_path(store.root(), &directory)?;
    let mut evidence = Vec::new();
    for name in store
        .list_files(&directory)
        .map_err(|error| error.to_string())?
    {
        let digest = name
            .strip_suffix(".json")
            .filter(|digest| is_sha256_hex(digest))
            .ok_or("lean-proof-retained: invalid proof record name")?;
        let path = checked_store_path(store.root(), &record_path(&revision, digest))?;
        let (retained, report) = read_current(&path, digest, &revision)?;
        let verified = intake.verify(&retained, digest, &revision)?;
        intake.reconcile(&report)?;
        evidence.extend(report.observations.into_iter().map(|entry| EvidenceEntry {
            digest: digest.to_owned(),
            selection: entry.selection,
            result: entry.result,
            workflow: verified.workflow_path.clone(),
            run: verified.run_id,
            attempt: verified.run_attempt,
        }));
    }
    require_revision(&revision, &sealed_head(intake.repo())?)?;
    evidence.sort_by(|left, right| {
        left.selection
            .criterion
            .cmp(&right.selection.criterion)
            .then_with(|| left.selection.symbol_id.cmp(&right.selection.symbol_id))
            .then_with(|| left.digest.cmp(&right.digest))
    });
    let rendered = if arguments.get_flag("json") {
        canonical_json(&json!({ "revision":revision, "evidence":evidence }))
            .map_err(|error| error.to_string())?
    } else {
        render(&revision, &evidence)?
    };
    Ok(Response::ok(json!({ "rendered": rendered })))
}

fn render(revision: &str, evidence: &[EvidenceEntry]) -> Result<String, String> {
    use std::fmt::Write as _;
    let mut rendered = format!("Lean proof evidence for {revision}");
    if evidence.is_empty() {
        rendered.push_str("\nNo retained Lean proof results");
    }
    for entry in evidence {
        let criterion = &entry.selection.criterion;
        let result = canonical_json(&entry.result).map_err(|error| error.to_string())?;
        writeln!(
            rendered,
            "\n{} {} {} — {} — {result}",
            criterion.source, criterion.document, criterion.id, entry.selection.symbol_id
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(rendered)
}

fn record_path(revision: &str, digest: &str) -> String {
    format!("{STORE_DIR}/{revision}/{digest}.json")
}

fn read_text(path: &Path, limit: u64) -> Result<String, String> {
    let bytes = read_regular_file_bounded(path, limit).map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

fn read_retained(path: &Path) -> Result<Retained, String> {
    serde_json::from_str(&read_text(path, MAX_RETAINED_BYTES)?).map_err(|error| error.to_string())
}

#[implements("FR-241-AC-4")]
fn read_current(
    path: &Path,
    digest: &str,
    revision: &str,
) -> Result<(Retained, ProofReport), String> {
    let retained = read_retained(path)?;
    if sha256_hex(retained.report.as_bytes()) != digest {
        return Err("lean-proof-retained: report does not match its retained digest".to_owned());
    }
    let report = parse_report(retained.report.as_bytes()).map_err(|error| error.to_string())?;
    require_revision(&report.revision, revision)?;
    Ok((retained, report))
}

fn checked_store_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = root.join(relative);
    for entry in path.ancestors() {
        match fs::symlink_metadata(entry) {
            Ok(metadata) if metadata.is_symlink() => {
                return Err("lean-proof-store: the store path contains a symbolic link".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(path)
}

#[implements("FR-241-AC-1", "FR-241-AC-3")]
fn sealed_head(repo: &Path) -> Result<String, String> {
    let revision = snapshot::head(repo).ok_or("lean-proof-revision: a Git checkout is required")?;
    if !matches!(revision.len(), 40 | 64)
        || !revision
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err("lean-proof-revision: cannot identify a full Git commit".to_owned());
    }
    if trusted_git::matches_head(repo, &[":/"], Untracked::Ignored, Content::Exact) != Some(true)
        || trusted_git::matches_head(
            repo,
            &[
                ":/",
                ":(exclude,top)spec/evidence/lean-proofs",
                ":(exclude,top)spec/evidence/.lock",
            ],
            Untracked::MustBeIgnored,
            Content::Exact,
        ) != Some(true)
    {
        return Err(
            "lean-proof-source: tracked or untracked reviewed inputs differ from HEAD".to_owned(),
        );
    }
    Ok(revision)
}

fn require_revision(offered: &str, expected: &str) -> Result<(), String> {
    if offered == expected {
        Ok(())
    } else {
        Err("lean-proof-revision: report does not name the selected Git commit".to_owned())
    }
}

#[implements("FR-241-AC-2")]
fn require_provenance(revision: &str, commit: &str, predicate: &Value) -> Result<(), String> {
    if commit == revision
        && predicate.get("version").and_then(Value::as_u64) == Some(1)
        && predicate.get("kind").and_then(Value::as_str) == Some(PURPOSE)
    {
        Ok(())
    } else {
        Err("lean-proof-provenance: signed commit or observation purpose does not match".to_owned())
    }
}

#[implements("FR-241-AC-3")]
fn require_links(report: &ProofReport, links: &[LeanProofLink]) -> Result<(), String> {
    let links: BTreeSet<_> = links
        .iter()
        .map(|link| (&link.path, &link.name, &link.symbol_id, &link.criterion))
        .collect();
    for entry in &report.observations {
        let selected = &entry.selection;
        if !links.contains(&(
            &selected.path,
            &selected.qualified_name,
            &selected.symbol_id,
            &selected.criterion,
        )) {
            return Err(format!(
                "lean-proof-trace: {} has no resolved link to {} in {}",
                selected.symbol_id, selected.criterion.id, selected.criterion.document
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "fixture setup failures name the missing precondition"
)]
mod tests {
    use std::process::Command;

    use ix_trace_rs::trace;
    use quoin_evidence::lean_proofs::{LEAN_COMMIT, LEAN_VERSION};

    use super::*;

    const MODULE: &str = r"
name: lean-proof-fixture
version: 0.1.0
description: Trace one Lean proof to one authored criterion
artifact_types:
- name: FR
  grammar_ref: iso-spec-core
  defaults:
    id_pattern: FR-{next:03d}
traceability:
  trace_targets:
  - name: acceptance-criterion
    archetype: FR
    section: Acceptance Criteria
    id_column: ID
  obligations:
  - name: acceptance-criterion
    target: acceptance-criterion
    statement_column: Criteria
    method_column: Verification
  trace_tags:
    formalizes:
    - name: lean-formalizes-comment
      language: lean
      syntax: comment
      pattern: '^--\s*formalizes:\s*(.*)$'
";

    const REQUIREMENT: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The system SHALL report a fact. | Test |\n";

    fn git(root: &Path, args: &[&str]) {
        let result = Command::new("git")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Proof Test",
                "-c",
                "user.email=proof@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("fixture Git command");
        assert!(result.status.success(), "{result:?}");
    }

    fn commit(root: &Path) {
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "proof fixture"]);
    }

    fn fixture(claim: &str) -> (tempfile::TempDir, Intake, Retained) {
        let work = tempfile::tempdir().expect("proof repository");
        let repo = work.path().canonicalize().expect("canonical repository");
        fs::create_dir(repo.join("spec")).expect("create spec directory");
        fs::write(repo.join("manifest.yaml"), MODULE).expect("committed trace module");
        fs::write(repo.join("spec/FR-001.md"), REQUIREMENT).expect("criterion source");
        fs::write(
            repo.join("Proof.lean"),
            format!("-- formalizes: {claim}\ntheorem checked : True := trivial\n"),
        )
        .expect("committed theorem");
        let selection = json!({
            "path": "Proof.lean", "module": "Proof", "qualified_name": "checked",
            "symbol_id": "lean:Proof.lean::checked",
            "criterion": {"source":"acceptance-criterion", "document":"spec/FR-001.md", "id":"FR-001-AC-1"}
        });
        fs::write(
            repo.join("selection.json"),
            json!({"selections":[selection]}).to_string(),
        )
        .expect("committed proof selection");
        git(&repo, &["init", "-q"]);
        commit(&repo);
        let revision = sealed_head(&repo).expect("fixture revision");
        let report = json!({
            "schema": PURPOSE, "revision": revision, "selection_path": "selection.json",
            "toolchain": {"version":LEAN_VERSION, "commit":LEAN_COMMIT},
            "observations": [{"selection":selection, "result":{"outcome":"checked","axioms":[]}}]
        });
        let intake = Intake {
            trust: Collector {
                repository: repo,
                github_repository: "fixture/lean".to_owned(),
                base_branch: "main".to_owned(),
                // The test executable refuses EA arguments. No trust is asserted
                // by the fixture when testing storage after verification.
                engineering_assurance: std::env::current_exe().expect("test executable"),
                gh: "gh".into(),
            },
            modules: Vec::new(),
        };
        (
            work,
            intake,
            Retained {
                report: report.to_string(),
                bundle: "{}".to_owned(),
            },
        )
    }

    #[trace("FR-241-AC-1", "FR-241-AC-5")]
    #[test]
    fn retained_proof_replays_without_touching_other_evidence() {
        let (_work, intake, retained) = fixture("ix://fixture/lean/FR-001-AC-1");
        let report = parse_report(retained.report.as_bytes()).expect("parse report");
        intake
            .reconcile(&report)
            .expect("resolve the qualified criterion from committed source");
        let digest = sha256_hex(retained.report.as_bytes());
        let path = record_path(&report.revision, &digest);
        assert!(
            store_verified(&intake, &retained, &report.revision, &digest, &path)
                .expect("publish after verification")
        );
        intake
            .reconcile(&report)
            .expect("proof receipt is outside the reviewed inputs");
        assert!(
            !store_verified(&intake, &retained, &report.revision, &digest, &path)
                .expect("identical report replay is a no-op")
        );
        assert!(!intake.repo().join("spec/evidence/bindings.json").exists());
        assert!(!intake.repo().join("spec/evidence/runs").exists());
    }

    #[trace("FR-241-AC-3")]
    #[test]
    fn rejects_unresolved_criterion_dirty_inputs_and_stale_revision() {
        let (_work, intake, retained) = fixture("ix://another/repo/FR-001-AC-1");
        let report = parse_report(retained.report.as_bytes()).expect("parse report");
        assert!(
            intake
                .reconcile(&report)
                .expect_err("wrong authority must refuse")
                .contains("no resolved link")
        );
        let untracked = intake.repo().join("Another.lean");
        fs::write(&untracked, "theorem another : True := trivial\n").expect("untracked input");
        assert!(
            intake
                .reconcile(&report)
                .expect_err("new proof source must refuse")
                .contains("differ from HEAD")
        );
        fs::remove_file(untracked).expect("restore clean fixture");
        fs::write(
            intake.repo().join("Proof.lean"),
            "theorem wrong : True := trivial",
        )
        .expect("tracked edit");
        assert!(
            intake
                .reconcile(&report)
                .expect_err("edited proof source must refuse")
                .contains("differ from HEAD")
        );
        commit(intake.repo());
        assert!(
            intake
                .reconcile(&report)
                .expect_err("previous revision must refuse")
                .contains("selected Git commit")
        );
        assert!(!intake.repo().join("spec/evidence").exists());
    }

    #[trace("FR-241-AC-2")]
    #[test]
    fn refuses_wrong_signed_context_and_an_unverified_bundle() {
        let (_work, intake, retained) = fixture("FR-001-AC-1");
        let report = parse_report(retained.report.as_bytes()).expect("parse report");
        let revision = report.revision.as_str();
        let signed = json!({"version":1, "kind":PURPOSE});
        assert!(require_provenance(revision, revision, &signed).is_ok());
        assert!(require_provenance(revision, "wrong-commit", &signed).is_err());
        assert!(require_provenance(revision, revision, &json!({"version":1})).is_err());
        let digest = sha256_hex(retained.report.as_bytes());
        assert!(intake.verify(&retained, &digest, revision).is_err());
        assert!(!intake.repo().join("spec/evidence").exists());
    }

    #[trace("FR-241-AC-4")]
    #[test]
    fn retained_report_must_still_match_its_digest_and_revision() {
        let (_work, intake, retained) = fixture("FR-001-AC-1");
        let report = parse_report(retained.report.as_bytes()).expect("parse report");
        let digest = sha256_hex(retained.report.as_bytes());
        let path = record_path(&report.revision, &digest);
        store_verified(&intake, &retained, &report.revision, &digest, &path)
            .expect("fixture stored after assumed verification");
        let stored = intake.repo().join("spec/evidence").join(path);
        assert!(read_current(&stored, &digest, &report.revision).is_ok());
        assert!(read_current(&stored, &digest, "later-revision").is_err());
        let mut changed = retained;
        changed.report.push('\n');
        fs::write(
            &stored,
            canonical_json(&changed).expect("encode corrupt record"),
        )
        .expect("simulate corruption");
        assert!(read_current(&stored, &digest, &report.revision).is_err());
    }
}
