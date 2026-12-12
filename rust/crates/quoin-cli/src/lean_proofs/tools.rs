// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Invoke the pinned Lake build, fresh kernel checker and Lean inspection.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ix_trace_rs::implements;
use quoin_evidence::lean_proofs::{
    LEAN_VERSION, LeanToolchain, MAX_REPORT_BYTES, PERMITTED_AXIOMS, ProofRejection, ProofResult,
    ProofSelection, ProofUnavailability,
};
use serde::Deserialize;

use super::snapshot::Snapshot;

const CHECKER: &[u8] = include_bytes!("check.lean");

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
    pub(super) fn prepare(
        self,
        snapshot: &'a Snapshot,
    ) -> Result<Prepared<'a>, ProofUnavailability> {
        let helper = snapshot.scratch().join("quoin-inspect.lean");
        let prepared = Prepared {
            tools: self,
            snapshot,
            helper,
            replay: None,
        };
        let unavailable = ProofUnavailability::EnvironmentUnavailable;
        fs::write(&prepared.helper, CHECKER).map_err(|_| unavailable)?;
        let output = prepared.lake(["env"]).map_err(|_| unavailable)?;
        if !output.status.success()
            || prepared.isolated_search_path(&output.stdout).is_none()
            || !snapshot.source_dependencies()
        {
            return Err(unavailable);
        }
        Ok(prepared)
    }
}

pub(super) struct Prepared<'a> {
    tools: Tools<'a>,
    snapshot: &'a Snapshot,
    helper: PathBuf,
    replay: Option<ModuleReplay>,
}

struct ModuleReplay {
    source: String,
    module: String,
    result: Result<ReplayedArtifact, ProofResult>,
}

struct ReplayedArtifact {
    search_path: String,
    path: PathBuf,
}

impl Prepared<'_> {
    #[implements("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3", "FR-240-AC-4")]
    pub(super) fn check(&mut self, selection: &ProofSelection) -> ProofResult {
        if !self.replay.as_ref().is_some_and(|replay| {
            replay.source == selection.path && replay.module == selection.module
        }) {
            self.replay = Some(ModuleReplay {
                source: selection.path.clone(),
                module: selection.module.clone(),
                result: self.replay_module(selection),
            });
        }
        match self.replay.as_ref().map(|replay| &replay.result) {
            Some(Ok(artifact)) => self.inspect(selection, artifact),
            Some(Err(error)) => error.clone(),
            None => unavailable(ProofUnavailability::EnvironmentUnavailable),
        }
    }

    #[implements("FR-240-AC-1", "FR-240-AC-3", "FR-240-AC-4")]
    fn replay_module(&self, selection: &ProofSelection) -> Result<ReplayedArtifact, ProofResult> {
        let source = self.snapshot.root.join(&selection.path);
        if !source.is_file() || !self.snapshot.owns(&source) {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        }
        let source_arg = format!("./{}", selection.path);
        let Ok(setup) = self.lake(["setup-file", &source_arg]) else {
            return Err(unavailable(ProofUnavailability::ToolUnavailable));
        };
        if !setup.status.success() {
            return Err(rejected(ProofRejection::BuildFailed));
        }
        let Ok(setup) = serde_json::from_slice::<ModuleSetup>(&setup.stdout) else {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        };
        if setup.name != selection.module {
            return Err(rejected(ProofRejection::WrongModule));
        }

        let Ok(build) = self.lake(["-J", "query", &format!("{source_arg}:olean")]) else {
            return Err(unavailable(ProofUnavailability::ToolUnavailable));
        };
        if !build.status.success() {
            return Err(rejected(ProofRejection::BuildFailed));
        }
        let Ok(artifact) = serde_json::from_slice::<PathBuf>(&build.stdout) else {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        };
        if !artifact.is_file() || !self.snapshot.owns(&artifact) || !self.snapshot.matches_lock() {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        }
        let Ok(artifact) = artifact.canonicalize() else {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        };
        let Ok(environment) = self.lake(["env"]) else {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        };
        let Some(search_path) = self.isolated_search_path(&environment.stdout) else {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        };
        if !environment.status.success() {
            return Err(unavailable(ProofUnavailability::EnvironmentUnavailable));
        }
        let Ok(replay) = process(&self.tools.kernel, &self.snapshot.root)
            .env("LEAN_PATH", &search_path)
            .args(["--fresh", &selection.module])
            .output()
        else {
            return Err(unavailable(ProofUnavailability::ToolUnavailable));
        };
        if !replay.status.success() {
            return Err(rejected(ProofRejection::KernelRejected));
        }
        Ok(ReplayedArtifact {
            search_path,
            path: artifact,
        })
    }

    #[implements("FR-240-AC-1", "FR-240-AC-2", "FR-240-AC-3")]
    fn inspect(&self, selection: &ProofSelection, artifact: &ReplayedArtifact) -> ProofResult {
        // The helper is itself elaborated with the pinned system imports.
        // Introduce the project path only inside the running helper.
        let Ok(observed) = process(&self.tools.compiler, &self.snapshot.root)
            .env("LEAN_SYSROOT", self.tools.root)
            .arg("--run")
            .arg(&self.helper)
            .args([
                &selection.module,
                &selection.qualified_name,
                &artifact.search_path,
            ])
            .arg(&artifact.path)
            .args(PERMITTED_AXIOMS)
            .output()
        else {
            return unavailable(ProofUnavailability::InspectionUnavailable);
        };
        if !self.snapshot.matches_lock() {
            return unavailable(ProofUnavailability::EnvironmentUnavailable);
        }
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
            .arg("--no-cache")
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
struct ModuleSetup {
    name: String,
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
