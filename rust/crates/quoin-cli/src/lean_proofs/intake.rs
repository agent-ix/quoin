// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Authenticated admission and read-only presentation of Lean proof reports.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_trace_rs::implements;
use quoin_core::protocol::{Response, canonical_json};
use quoin_evidence::lean_proofs::{MAX_REPORT_BYTES, ProofReport, ProofResult};
use quoin_evidence::{DiskEvidence, EvidenceSource};
use quoin_quire::coverage::{LeanManifest, LeanProofLink, Request, lean_proof_links};
use quoin_quire::ids::ScopeRoot;
use quoin_store::attachment::{is_sha256_hex, sha256_hex};
use quoin_store::bounded_read::read_regular_file_bounded;
use quoin_store::trusted_git::{self, Content, Untracked};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{committed_modules, parse_observation, snapshot};
use crate::ci_collector::{Collector, Subject, Verified};
use crate::evidence::{json_arg, repo_arg, required};

const SUBJECT: &str = "lean-proof-observation.json";
const PURPOSE: &str = "quoin.lean-proof-observation/v2";
const STORE_DIR: &str = "lean-proofs/v2";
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
    fn reconcile(&self, report: &ProofReport<LeanManifest>) -> Result<Vec<LeanProofLink>, String> {
        let revision = report.manifest.revision();
        require_revision(revision, &sealed_head(self.repo())?)?;
        let modules = committed_modules(self.repo(), revision, &report.modules_path)?;
        let mut exported_names: Vec<_> = report
            .manifest
            .modules()
            .iter()
            .map(|entry| entry.module.as_str())
            .collect();
        exported_names.sort_unstable();
        if !modules.iter().map(String::as_str).eq(exported_names) {
            return Err(
                "lean-proof-modules: exported modules differ from the committed module list"
                    .to_owned(),
            );
        }
        let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
        let root = snapshot::materialize_source(self.repo(), revision, scratch.path())
            .ok_or("lean-proof-source: cannot read the committed source tree")?;
        for module in report.manifest.modules() {
            if !snapshot::committed_lean_source(&root, revision, &module.path) {
                return Err(format!(
                    "lean-proof-source: {} is not a committed Lean source file",
                    module.path
                ));
            }
        }
        let modules = self.snapshot_modules(&root)?;
        let request = Request {
            scope: ScopeRoot::open(&root).map_err(|error| error.to_string())?,
            modules: crate::analysis_evidence::module_selection(&modules)?,
        };
        let links = lean_proof_links(&request, &self.trust.github_repository, &report.manifest)
            .map_err(|error| format!("lean-proof-trace: {error}"))?;
        require_links(&report.manifest, links)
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
    let revision = sealed_head(intake.repo())?;
    let report = parse_observation(retained.report.as_bytes(), &revision)?;
    let digest = sha256_hex(retained.report.as_bytes());
    intake.verify(&retained, &digest, &revision)?;
    intake.reconcile(&report)?;
    let path = record_path(&revision, &digest);
    let created = store_verified(&intake, &retained, &revision, &digest, &path)?;
    let rendered = if arguments.get_flag("json") {
        canonical_json(&json!({
            "revision": revision, "digest": digest, "path": path, "created": created,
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
    binding: LeanProofLink,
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
    let directory = checked_store_path(store.root(), &directory)?;
    let mut evidence = Vec::new();
    for digest in retained_digests(&directory)? {
        let path = checked_store_path(store.root(), &record_path(&revision, &digest))?;
        let (retained, report) = read_current(&path, &digest, &revision)?;
        let verified = intake.verify(&retained, &digest, &revision)?;
        let bindings = intake.reconcile(&report)?;
        evidence.extend(
            bindings
                .into_iter()
                .zip(report.results)
                .map(|(binding, result)| EvidenceEntry {
                    digest: digest.clone(),
                    binding,
                    result,
                    workflow: verified.workflow_path.clone(),
                    run: verified.run_id,
                    attempt: verified.run_attempt,
                }),
        );
    }
    require_revision(&revision, &sealed_head(intake.repo())?)?;
    evidence.sort_by(|left, right| {
        left.binding
            .criterion
            .cmp(&right.binding.criterion)
            .then_with(|| left.binding.symbol_id.cmp(&right.binding.symbol_id))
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

#[implements("FR-241-AC-4")]
fn retained_digests(directory: &Path) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut digests = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(digest) = name.strip_suffix(".json") else {
            continue;
        };
        if is_sha256_hex(digest) {
            // Include all digest-shaped entries so the bounded, no-follow
            // receipt read refuses a substituted directory or other file type.
            digests.push(digest.to_owned());
        } else if !entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            return Err("lean-proof-retained: invalid proof record name".to_owned());
        }
    }
    digests.sort_unstable();
    Ok(digests)
}

#[implements("FR-241-AC-4")]
fn render(revision: &str, evidence: &[EvidenceEntry]) -> Result<String, String> {
    use std::fmt::Write as _;
    let mut rendered = format!("Lean proof evidence for {revision}");
    if evidence.is_empty() {
        rendered.push_str("\nNo retained Lean proof results");
    }
    for entry in evidence {
        let criterion = &entry.binding.criterion;
        let result = canonical_json(&entry.result).map_err(|error| error.to_string())?;
        write!(
            rendered,
            "\n{} {} {} — {} — ",
            criterion.source, criterion.document, criterion.id, entry.binding.name
        )
        .map_err(|error| error.to_string())?;
        for character in result.chars() {
            // JSON already escapes C0 controls. Escape C1 controls too when
            // the result is printed in the human-readable view.
            if character.is_control() {
                write!(rendered, "\\u{:04x}", u32::from(character))
                    .map_err(|error| error.to_string())?;
            } else {
                rendered.push(character);
            }
        }
        rendered.push('\n');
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
) -> Result<(Retained, ProofReport<LeanManifest>), String> {
    let retained = read_retained(path)?;
    if sha256_hex(retained.report.as_bytes()) != digest {
        return Err("lean-proof-retained: report does not match its retained digest".to_owned());
    }
    let report = parse_observation(retained.report.as_bytes(), revision)?;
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
fn require_links(
    manifest: &LeanManifest,
    links: Vec<LeanProofLink>,
) -> Result<Vec<LeanProofLink>, String> {
    let mut links: BTreeMap<_, _> = links
        .into_iter()
        .map(|link| {
            (
                (
                    link.module.clone(),
                    link.theorem.clone(),
                    link.authored_id.clone(),
                ),
                link,
            )
        })
        .collect();
    manifest
        .modules()
        .iter()
        .flat_map(|module| module.bindings.iter().map(move |binding| (module, binding)))
        .map(|(module, binding)| {
            links
                .remove(&(
                    module.module.clone(),
                    binding.theorem.clone(),
                    binding.criterion_id.clone(),
                ))
                .ok_or_else(|| {
                    format!(
                        "lean-proof-trace: module {} has no unique criterion for {}",
                        module.module, binding.criterion_id
                    )
                })
        })
        .collect()
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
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
";

    const REQUIREMENT: &str = "---\nid: FR-001\ntype: FR\ntitle: Fixture\n---\n\n## Acceptance Criteria\n\n| ID | Criteria | Verification |\n|----|----------|--------------|\n| FR-001-AC-1 | The system SHALL report a fact. | Test |\n";
    const QUOTED_AXIOM: &str = "«first\n\u{009b}second»";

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
            format!("axiom {QUOTED_AXIOM} : True\ntheorem checked : True := trivial\ntheorem rejected : True := {QUOTED_AXIOM}\n"),
        )
        .expect("committed proof source");
        fs::write(repo.join("Empty.lean"), "-- module contains no binding\n")
            .expect("committed empty module");
        fs::write(
            repo.join("modules.json"),
            json!({"modules":["Proof", "Empty"]}).to_string(),
        )
        .expect("committed module list");
        git(&repo, &["init", "-q"]);
        commit(&repo);
        let revision = sealed_head(&repo).expect("fixture revision");
        let binding = |name| {
            json!({
                "theorem": [{"kind": "string", "value": name}], "criterion_id": claim
            })
        };
        let report = json!({
            "schema": PURPOSE, "modules_path": "modules.json",
            "manifest": {
                "schema": "ix-trace-lean.bindings/v1",
                "revision": revision,
                "toolchain": {"version":LEAN_VERSION, "commit":LEAN_COMMIT},
                "modules": [
                    {"module":"Empty", "path":"Empty.lean", "bindings":[]},
                    {"module":"Proof", "path":"Proof.lean", "bindings":[binding("checked"),binding("rejected")]}
                ]
            },
            "results": [
                {"outcome":"checked","axioms":[]},
                {"outcome":"rejected","reason":"forbidden_axiom","axioms":[QUOTED_AXIOM]}
            ]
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

    fn parse_fixture(intake: &Intake, retained: &Retained) -> ProofReport<LeanManifest> {
        let revision = sealed_head(intake.repo()).expect("fixture revision");
        parse_observation(retained.report.as_bytes(), &revision).expect("valid proof report")
    }

    #[trace("FR-241-AC-1", "FR-241-AC-5")]
    #[test]
    fn retained_proof_replays_without_touching_other_evidence() {
        let (_work, intake, retained) = fixture("ix://fixture/lean/FR-001-AC-1");
        let report = parse_fixture(&intake, &retained);
        intake
            .reconcile(&report)
            .expect("resolve the qualified criterion from committed source");
        let digest = sha256_hex(retained.report.as_bytes());
        let path = record_path(report.manifest.revision(), &digest);
        assert!(
            store_verified(
                &intake,
                &retained,
                report.manifest.revision(),
                &digest,
                &path
            )
            .expect("publish after verification")
        );
        intake
            .reconcile(&report)
            .expect("proof receipt is outside the reviewed inputs");
        assert!(
            !store_verified(
                &intake,
                &retained,
                report.manifest.revision(),
                &digest,
                &path
            )
            .expect("identical report replay is a no-op")
        );
        assert!(!intake.repo().join("spec/evidence/bindings.json").exists());
        assert!(!intake.repo().join("spec/evidence/runs").exists());
    }

    fn cli_args<'a>(repo: &'a Path, verifier: &'a Path) -> [&'a str; 7] {
        [
            "lean-proofs",
            "--repo",
            repo.to_str().expect("UTF-8 fixture repository"),
            "--github-repository",
            "fixture/lean",
            "--engineering-assurance",
            verifier.to_str().expect("UTF-8 verifier path"),
        ]
    }

    /// The file the verifier double answers from.
    const VERIFIER_RESULT: &str = "verified.json";

    /// Compile the external verifier double into `directory`.
    fn compiled_verifier(directory: &Path) -> PathBuf {
        let verifier = directory.join(format!("verifier{}", std::env::consts::EXE_SUFFIX));
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let output = Command::new(rustc)
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/lean-proof-verifier.rs"
            ))
            .arg("-o")
            .arg(&verifier)
            .output()
            .expect("compile the external verifier double");
        assert!(output.status.success(), "{output:?}");
        verifier
    }

    fn rendered(response: &Response) -> Value {
        serde_json::from_str(response.payload["rendered"].as_str().expect("JSON payload"))
            .expect("rendered command JSON")
    }

    #[trace("FR-241-AC-1", "FR-241-AC-2", "FR-241-AC-4", "FR-241-AC-5")]
    #[test]
    fn verified_intake_and_view_replay_both_outcomes_for_the_current_criterion() {
        let (_work, intake, retained) = fixture("ix://fixture/lean/FR-001-AC-1");
        let report = parse_fixture(&intake, &retained);
        let inputs = tempfile::tempdir().expect("verifier and input directory outside checkout");
        let input = inputs.path().join(SUBJECT);
        let bundle = inputs.path().join("proof.sigstore.json");
        let verifier = compiled_verifier(inputs.path());
        let verified = inputs.path().join(VERIFIER_RESULT);
        fs::write(&input, &retained.report).expect("candidate proof observation");
        fs::write(&bundle, &retained.bundle).expect("candidate bundle fixture");
        fs::write(
            &verified,
            json!({
                "protocol":"engineering-assurance.execution-observation-verify-result/v1",
                "status":"verified", "repository":"fixture/lean", "commit":report.manifest.revision(),
                "workflow_path":".github/workflows/proofs.yml", "run_id":27, "run_attempt":2,
                "predicate":{"version":1,"kind":PURPOSE}
            })
            .to_string(),
        )
        .expect("deterministic verifier result for this report revision");
        let args = cli_args(intake.repo(), &verifier);
        let record_args = record_command()
            .try_get_matches_from(args.into_iter().chain([
                "--input",
                input.to_str().expect("UTF-8 report path"),
                "--bundle",
                bundle.to_str().expect("UTF-8 bundle path"),
                "--json",
            ]))
            .expect("public intake arguments");
        let view_args = view_command()
            .try_get_matches_from(args.into_iter().chain(["--json"]))
            .expect("public view arguments");

        let historical_bytes = br#"{"report":"quoin.lean-proof-observation/v1","bundle":"{}"}"#;
        let historical_digest = sha256_hex(historical_bytes);
        let historical_dir = DiskEvidence::new(intake.repo())
            .root()
            .join("lean-proofs")
            .join(report.manifest.revision());
        fs::create_dir_all(&historical_dir).expect("store the pre-existing receipt separately");
        let historical_path = historical_dir.join(format!("{historical_digest}.json"));
        fs::write(&historical_path, historical_bytes).expect("represent pre-existing v1 evidence");

        let first = rendered(&record(&record_args).expect("record authenticated proof outcomes"));
        let replay = rendered(&record(&record_args).expect("replay is idempotent"));
        assert_eq!(first["created"], true);
        assert_eq!(replay["created"], false);
        assert_eq!(first["path"], replay["path"]);
        assert_eq!(first["digest"], sha256_hex(retained.report.as_bytes()));

        let observed = rendered(&view(&view_args).expect("current view re-verifies the receipt"));
        assert_eq!(observed["revision"], report.manifest.revision());
        let entries = observed["evidence"].as_array().expect("outcome list");
        assert_eq!(entries.len(), report.results.len());
        for ((entry, expected), name) in entries
            .iter()
            .zip(&report.results)
            .zip(["checked", "rejected"])
        {
            assert_eq!(entry["binding"]["name"], name);
            assert_eq!(entry["binding"]["criterion"]["id"], "FR-001-AC-1");
            assert_eq!(entry["result"], json!(expected));
            assert_eq!(entry["workflow"], ".github/workflows/proofs.yml");
            assert_eq!(entry["run"], 27);
            assert_eq!(entry["attempt"], 2);
        }
        let text_args = view_command()
            .try_get_matches_from(args)
            .expect("public text view arguments");
        let text = view(&text_args).expect("render re-verified proof evidence as text");
        let displayed = text.payload["rendered"].as_str().expect("rendered text");
        assert!(displayed.contains(r"«first\n\u009bsecond»"), "{displayed}");
        assert!(!displayed.contains(QUOTED_AXIOM));
        assert!(!displayed.contains('\u{009b}'));

        fs::remove_file(&verified).expect("make re-verification fail");
        assert!(
            view(&view_args)
                .expect_err("refuse an unauthenticated current receipt")
                .contains("lean-proof-provenance")
        );
        git(
            intake.repo(),
            &["commit", "-qm", "next revision", "--allow-empty"],
        );
        let later = rendered(&view(&view_args).expect("prior receipt is absent"));
        assert_eq!(later["evidence"], json!([]));
        assert_ne!(later["revision"], report.manifest.revision());

        let log = fs::read_to_string(inputs.path().join("verification-requests.jsonl"))
            .expect("verifier request log");
        assert_eq!(log.lines().count(), 5);
        assert_eq!(
            fs::read(historical_path).expect("original v1 receipt remains readable"),
            historical_bytes
        );
        for request in log.lines() {
            let request: Value = serde_json::from_str(request).expect("verification request JSON");
            assert_eq!(request["github_repository"], "fixture/lean");
            assert_eq!(request["base_branch"], "main");
        }
        assert!(!intake.repo().join("spec/evidence/bindings.json").exists());
        assert!(!intake.repo().join("spec/evidence/runs").exists());
    }

    #[trace("FR-241-AC-4")]
    #[test]
    fn view_refuses_a_directory_replacing_a_current_receipt() {
        let (_work, intake, retained) = fixture("ix://fixture/lean/FR-001-AC-1");
        let report = parse_fixture(&intake, &retained);
        let digest = sha256_hex(retained.report.as_bytes());
        let receipt = DiskEvidence::new(intake.repo())
            .root()
            .join(record_path(report.manifest.revision(), &digest));
        fs::create_dir_all(&receipt).expect("substitute a directory for the receipt");
        let args = view_command()
            .try_get_matches_from(cli_args(intake.repo(), &intake.trust.engineering_assurance))
            .expect("public view arguments");
        assert!(
            view(&args)
                .expect_err("corrupt current receipt must be reported")
                .contains("directory")
        );
    }

    #[trace("FR-241-AC-3")]
    #[test]
    fn rejects_unresolved_criterion_dirty_inputs_and_stale_revision() {
        let (_work, intake, retained) = fixture("ix://another/repo/FR-001-AC-1");
        let report = parse_fixture(&intake, &retained);
        assert!(
            intake
                .reconcile(&report)
                .expect_err("wrong authority must refuse")
                .contains("no unique criterion")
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

    #[trace("FR-241-AC-3", "FR-240-AC-6")]
    #[test]
    fn refuses_an_omitted_module_and_missing_result() {
        let (_work, intake, retained) = fixture("FR-001-AC-1");
        let revision = sealed_head(intake.repo()).expect("fixture revision");
        let mut wire: Value = serde_json::from_str(&retained.report).expect("fixture JSON");
        let modules = wire["manifest"]["modules"]
            .as_array_mut()
            .expect("fixture modules");
        modules.remove(0);
        let incomplete = parse_observation(wire.to_string().as_bytes(), &revision)
            .expect("proof result count still matches");
        assert!(
            intake
                .reconcile(&incomplete)
                .expect_err("missing empty module")
                .contains("differ from the committed module list")
        );

        wire["results"] = json!([{"outcome":"checked","axioms":[]}]);
        assert!(
            parse_observation(wire.to_string().as_bytes(), &revision)
                .expect_err("missing proof result")
                .contains("result count")
        );
    }

    #[trace("FR-241-AC-2")]
    #[test]
    fn refuses_wrong_signed_context_and_an_unverified_bundle() {
        let (_work, intake, retained) = fixture("FR-001-AC-1");
        let report = parse_fixture(&intake, &retained);
        let revision = report.manifest.revision();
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
        let report = parse_fixture(&intake, &retained);
        let digest = sha256_hex(retained.report.as_bytes());
        let path = record_path(report.manifest.revision(), &digest);
        store_verified(
            &intake,
            &retained,
            report.manifest.revision(),
            &digest,
            &path,
        )
        .expect("fixture stored after assumed verification");
        let stored = intake.repo().join("spec/evidence").join(path);
        assert!(read_current(&stored, &digest, report.manifest.revision()).is_ok());
        assert!(read_current(&stored, &digest, "later-revision").is_err());
        let mut changed = retained;
        changed.report.push('\n');
        fs::write(
            &stored,
            canonical_json(&changed).expect("encode corrupt record"),
        )
        .expect("simulate corruption");
        assert!(read_current(&stored, &digest, report.manifest.revision()).is_err());
    }
}
