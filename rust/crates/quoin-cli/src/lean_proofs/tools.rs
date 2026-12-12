// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Invoke the pinned Lake build, fresh kernel checker and Lean inspection.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::implements;
use quoin_evidence::lean_proofs::{
    LEAN_VERSION, LeanToolchain, MAX_ENTRIES, MAX_REPORT_BYTES, PERMITTED_AXIOMS, ProofRejection,
    ProofResult, ProofUnavailability,
};
use quoin_quire::coverage::{LeanBinding, LeanManifest, LeanModule};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::snapshot::Snapshot;

const CHECKER: &[u8] = include_bytes!("check.lean");
const INVENTORY: &[u8] = include_bytes!("bind.lean");
const TRACE_REVISION: &str = "cf2d8695020e0cfc5464b02e059352922835ffc3";

pub(super) struct Toolchain {
    root: Option<PathBuf>,
    pub(super) identity: Option<LeanToolchain>,
}

impl Toolchain {
    #[implements("FR-240-AC-1", "FR-240-AC-5")]
    pub(super) fn observe(path: &Path) -> Self {
        let root = path.canonicalize().ok();
        let identity = root.as_deref().and_then(|path| {
            let compiler = tool(path, "lean")?;
            let output = process(&compiler, path).arg("--version").output().ok()?;
            if !output.status.success() {
                return None;
            }
            let text = std::str::from_utf8(&output.stdout).ok()?;
            let version = text.strip_prefix("Lean (version ")?.split_once(',')?.0;
            let commit = text.split_once(", commit ")?.1.split_once(',')?.0;
            if commit.len() != 40
                || !commit
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            {
                return None;
            }
            Some(LeanToolchain {
                version: version.to_owned(),
                commit: commit.to_owned(),
            })
        });
        Self { root, identity }
    }

    pub(super) fn available(&self) -> Result<Tools<'_>, ProofUnavailability> {
        let root = self
            .root
            .as_deref()
            .ok_or(ProofUnavailability::ToolUnavailable)?;
        let identity = self
            .identity
            .as_ref()
            .ok_or(ProofUnavailability::ToolUnavailable)?;
        if !identity.is_pinned() {
            return Err(ProofUnavailability::WrongToolchain);
        }
        let missing = ProofUnavailability::ToolUnavailable;
        let compiler = tool(root, "lean").ok_or(missing)?;
        let lake = tool(root, "lake").ok_or(missing)?;
        let kernel = tool(root, "leanchecker").ok_or(missing)?;
        let lake_version = process(&lake, root)
            .arg("--version")
            .output()
            .map_err(|_| missing)?;
        if !lake_version.status.success()
            || !std::str::from_utf8(&lake_version.stdout).is_ok_and(|text| {
                text.trim_end()
                    .ends_with(&format!("(Lean version {LEAN_VERSION})"))
            })
        {
            return Err(missing);
        }
        Ok(Tools {
            root,
            compiler,
            lake,
            kernel,
        })
    }
}

fn tool(root: &Path, name: &str) -> Option<PathBuf> {
    let executable = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = root.join("bin").join(executable).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

pub(super) struct Tools<'a> {
    root: &'a Path,
    compiler: PathBuf,
    lake: PathBuf,
    kernel: PathBuf,
}

impl<'a> Tools<'a> {
    #[implements("FR-240-AC-5", "FR-240-AC-7")]
    pub(super) fn prepare(self, snapshot: &'a Snapshot) -> Result<Prepared<'a>, String> {
        if !snapshot.pins_trace_library(TRACE_REVISION) {
            return Err("lean-proof-library: the committed Lake manifest does not pin the reviewed ix-trace-lean package".to_owned());
        }
        let checker = snapshot.scratch().join("quoin-inspect.lean");
        let inventory = snapshot.scratch().join("quoin-bindings.lean");
        fs::write(&checker, CHECKER).map_err(|error| format!("lean-proof-helper: {error}"))?;
        fs::write(&inventory, INVENTORY).map_err(|error| format!("lean-proof-helper: {error}"))?;
        Ok(Prepared {
            tools: self,
            snapshot,
            checker,
            inventory,
        })
    }
}

pub(super) struct Prepared<'a> {
    tools: Tools<'a>,
    snapshot: &'a Snapshot,
    checker: PathBuf,
    inventory: PathBuf,
}

pub(super) struct Exported {
    pub(super) manifest: LeanManifest,
    modules: Vec<BuiltModule>,
    search_path: String,
    trace_library: PathBuf,
    trace_parts: [Option<[u8; 32]>; 3],
}

struct BuiltModule {
    name: String,
    source: String,
    artifact: PathBuf,
    parts: [Option<[u8; 32]>; 3],
}

impl Prepared<'_> {
    #[implements("FR-240-AC-1", "FR-240-AC-5", "FR-240-AC-7")]
    pub(super) fn export(&self, names: &[String], revision: &str) -> Result<Exported, String> {
        let trace_library = self.query_path("@ix-trace-lean/+IxTraceLean:olean")?;
        let trace_path = trace_library
            .parent()
            .filter(|_| {
                self.snapshot
                    .trace_library_package(TRACE_REVISION)
                    .is_some_and(|package| trace_library.starts_with(package))
            })
            .ok_or(
                "lean-proof-library: the tracing library does not belong to the pinned dependency",
            )?;
        let trace_parts = artifact_parts(self.snapshot, &trace_library)
            .ok_or("lean-proof-library: cannot identify the freshly built tracing library")?;
        let mut modules = Vec::with_capacity(names.len());
        for name in names {
            let source = self.query_path(&format!("@/+{name}:lean"))?;
            let relative = source
                .strip_prefix(&self.snapshot.root)
                .ok()
                .and_then(|value| value.to_str())
                .ok_or("lean-proof-source: selected Lean module lies outside the checkout")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            if !self.snapshot.committed_lean_source(&relative) {
                return Err(format!(
                    "lean-proof-source: {relative} is not a committed source file"
                ));
            }
            let artifact = self.query_path(&format!("@/+{name}:olean"))?;
            let parts = artifact_parts(self.snapshot, &artifact)
                .ok_or("lean-proof-artifact: cannot identify the freshly built Lean module")?;
            modules.push(BuiltModule {
                name: name.clone(),
                source: relative,
                artifact,
                parts,
            });
        }

        let environment = self.lake(["env"]).map_err(|error| error.to_string())?;
        let search_path = self.isolated_search_path(&environment.stdout)
            .filter(|_| environment.status.success())
            .ok_or("lean-proof-environment: Lake returned a search path outside the isolated workspace")?;
        // The helper is elaborated against the reviewed library alone. It
        // introduces the project search path only when importing the modules.
        let mut run = process(&self.tools.compiler, &self.snapshot.root);
        run.env("LEAN_SYSROOT", self.tools.root)
            .env("LEAN_PATH", trace_path)
            .arg("--run")
            .arg(&self.inventory)
            .args([revision, &search_path])
            .arg(&trace_library);
        for module in &modules {
            run.args([&module.name, &module.source])
                .arg(&module.artifact);
        }
        if !self.snapshot.source_dependencies() {
            return Err("lean-proof-source: reviewed inputs changed before the export".to_owned());
        }
        let bytes =
            bounded_stdout(&mut run).map_err(|error| format!("lean-proof-export: {error}"))?;
        let manifest = LeanManifest::parse(&bytes, revision)
            .map_err(|error| format!("lean-proof-export: {error}"))?;
        let binding_count: usize = manifest
            .modules()
            .iter()
            .map(|module| module.bindings.len())
            .sum();
        if binding_count == 0 {
            return Err(
                "lean-proof-export: selected modules contain no formalizes bindings".to_owned(),
            );
        }
        if binding_count > MAX_ENTRIES {
            return Err(format!(
                "lean-proof-export: selected modules exceed the limit of {MAX_ENTRIES} bindings"
            ));
        }
        if !manifest
            .modules()
            .iter()
            .map(|module| (&module.module, &module.path))
            .eq(modules.iter().map(|module| (&module.name, &module.source)))
        {
            return Err(
                "lean-proof-export: modules or source paths differ from the selected Lake modules"
                    .to_owned(),
            );
        }
        let exported = Exported {
            manifest,
            modules,
            search_path,
            trace_library,
            trace_parts,
        };
        if !self.same_artifacts(&exported) {
            return Err(
                "lean-proof-artifact: source or build artifact changed during export".to_owned(),
            );
        }
        Ok(exported)
    }

    fn query_path(&self, target: &str) -> Result<PathBuf, String> {
        let output = self
            .lake(["-J", "query", target])
            .map_err(|error| format!("lean-proof-build: {error}"))?;
        if !output.status.success() || output.stdout.len() > MAX_REPORT_BYTES {
            return Err(format!(
                "lean-proof-build: Lake could not build or resolve {target}"
            ));
        }
        let path: PathBuf = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("lean-proof-build: Lake did not return a path: {error}"))?;
        self.snapshot
            .root
            .join(path)
            .canonicalize()
            .map_err(|error| format!("lean-proof-build: cannot read the Lake path: {error}"))
    }

    fn same_artifacts(&self, exported: &Exported) -> bool {
        self.snapshot.source_dependencies()
            && artifact_parts(self.snapshot, &exported.trace_library) == Some(exported.trace_parts)
            && exported
                .modules
                .iter()
                .all(|module| artifact_parts(self.snapshot, &module.artifact) == Some(module.parts))
    }

    #[implements("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3", "FR-240-AC-4")]
    pub(super) fn check(&self, exported: &Exported) -> Result<Vec<ProofResult>, String> {
        let mut results = Vec::new();
        for (module, built) in exported.manifest.modules().iter().zip(&exported.modules) {
            if module.bindings.is_empty() {
                continue;
            }
            match self.replay_module(built, &exported.search_path) {
                Ok(()) => {
                    results.extend(module.bindings.iter().map(|binding| {
                        self.inspect(module, binding, built, &exported.search_path)
                    }));
                }
                Err(result) => {
                    results.extend(std::iter::repeat_n(result, module.bindings.len()));
                }
            }
        }
        if !self.same_artifacts(exported) {
            return Err(
                "lean-proof-artifact: source or build artifact changed during proof checking"
                    .to_owned(),
            );
        }
        Ok(results)
    }

    fn replay_module(&self, module: &BuiltModule, search_path: &str) -> Result<(), ProofResult> {
        let replay = process(&self.tools.kernel, &self.snapshot.root)
            .env("LEAN_PATH", search_path)
            .args(["--fresh", &module.name])
            .output()
            .map_err(|_| unavailable(ProofUnavailability::ToolUnavailable))?;
        if !replay.status.success() {
            return Err(rejected(ProofRejection::KernelRejected));
        }
        Ok(())
    }

    #[implements("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3")]
    fn inspect(
        &self,
        module: &LeanModule,
        binding: &LeanBinding,
        built: &BuiltModule,
        search_path: &str,
    ) -> ProofResult {
        let Ok(theorem) = serde_json::to_string(&binding.theorem) else {
            return unavailable(ProofUnavailability::InspectionUnavailable);
        };
        // The helper is itself elaborated with the pinned system imports.
        // Introduce the project path only inside the running helper.
        let Ok(observed) = process(&self.tools.compiler, &self.snapshot.root)
            .env("LEAN_SYSROOT", self.tools.root)
            .arg("--run")
            .arg(&self.checker)
            .args([module.module.as_str(), &theorem, search_path])
            .arg(&built.artifact)
            .args(PERMITTED_AXIOMS)
            .output()
        else {
            return unavailable(ProofUnavailability::InspectionUnavailable);
        };
        if !observed.status.success() || observed.stdout.len() > MAX_REPORT_BYTES {
            return unavailable(ProofUnavailability::InspectionUnavailable);
        }
        match serde_json::from_slice(&observed.stdout) {
            Ok(Inspection::Inspected {
                axioms,
                untrusted_origin,
            }) => ProofResult::from_axioms(axioms, untrusted_origin),
            Ok(Inspection::NotTheorem) => rejected(ProofRejection::NotTheorem),
            Ok(Inspection::WrongModule) => rejected(ProofRejection::WrongModule),
            Ok(Inspection::Incomplete) | Err(_) => {
                unavailable(ProofUnavailability::InspectionUnavailable)
            }
        }
    }

    fn lake(&self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> std::io::Result<Output> {
        process(&self.tools.lake, &self.snapshot.root)
            .env("LEAN_SYSROOT", self.tools.root)
            .env("LAKE_ARTIFACT_CACHE", "false")
            .env("LAKE_CACHE_DIR", "")
            .env("LAKE_NO_CACHE", "true")
            .args(["--quiet", "--no-cache", "--rehash"])
            .args(args)
            .output()
    }

    fn isolated_search_path(&self, environment: &[u8]) -> Option<String> {
        let environment = std::str::from_utf8(environment).ok()?;
        let setting = |key| {
            let value = environment
                .lines()
                .find_map(|line| line.strip_prefix(key))?;
            std::env::split_paths(value)
                .all(|path| self.isolated_path(&path))
                .then_some(value)
        };
        setting("LEAN_SRC_PATH=")?;
        setting("LEAN_PATH=").map(str::to_owned)
    }

    fn isolated_path(&self, path: &Path) -> bool {
        if !path.is_absolute() {
            return false;
        }
        // A fresh workspace does not have most output directories yet.
        path.ancestors()
            .find(|candidate| candidate.exists())
            .and_then(|existing| existing.canonicalize().ok())
            .is_some_and(|path| {
                path.starts_with(&self.snapshot.root) || path.starts_with(self.tools.root)
            })
    }
}

fn process(executable: &Path, directory: &Path) -> Command {
    let mut command = Command::new(executable);
    command.current_dir(directory).stdin(Stdio::null());
    if let Some(bin) = executable.parent() {
        let existing = std::env::var_os("PATH").unwrap_or_default();
        if let Ok(path) = std::env::join_paths(
            std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&existing)),
        ) {
            command.env("PATH", path);
        }
    }

    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(|key| {
            ["LEAN_", "LAKE_", "ELAN_", "LD_", "DYLD_", "GIT_"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
        }) {
            command.env_remove(key);
        }
    }
    command
}

fn artifact_parts(snapshot: &Snapshot, artifact: &Path) -> Option<[Option<[u8; 32]>; 3]> {
    let artifact = artifact.as_os_str();
    let mut parts = [None; 3];
    for (part, suffix) in parts.iter_mut().zip(["", ".server", ".private"]) {
        let mut path = artifact.to_os_string();
        path.push(suffix);
        let path = PathBuf::from(path);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && snapshot.owns(&path) => {
                let mut digest = Sha256::new();
                io::copy(&mut fs::File::open(path).ok()?, &mut digest).ok()?;
                *part = Some(digest.finalize().into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && !suffix.is_empty() => {}
            _ => return None,
        }
    }
    Some(parts)
}

fn bounded_stdout(command: &mut Command) -> io::Result<Vec<u8>> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing exporter output"))
        .and_then(|stdout| {
            stdout
                .take(MAX_REPORT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        });
    if read.is_err() || bytes.len() > MAX_REPORT_BYTES {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    if bytes.len() > MAX_REPORT_BYTES {
        return Err(io::Error::other("export exceeds the report byte ceiling"));
    }
    if !status.success() {
        return Err(io::Error::other(format!("export failed with {status}")));
    }
    Ok(bytes)
}

fn unavailable(reason: ProofUnavailability) -> ProofResult {
    ProofResult::Unavailable { reason }
}

fn rejected(reason: ProofRejection) -> ProofResult {
    ProofResult::Rejected {
        reason,
        axioms: None,
    }
}

#[derive(Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
enum Inspection {
    Inspected {
        axioms: Vec<String>,
        untrusted_origin: bool,
    },
    NotTheorem,
    WrongModule,
    Incomplete,
}
