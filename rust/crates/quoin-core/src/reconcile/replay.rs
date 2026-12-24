// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The behaviour corpus and the comparison of two outcomes (FR-302). The
//! caller runs the programs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde::Deserialize;

use super::mask::{self, Mask, Side};
use super::{Difference, Found, Kind, digest, invalid, refused, value};
use crate::error::CoreError;

const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const MAX_TIMEOUT_SECONDS: u64 = 3600;

/// One program and the arguments it always gets.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    /// A name on `PATH`, or a path relative to the request.
    pub program: String,
    /// The leading arguments.
    #[serde(default)]
    pub args: Vec<String>,
}

/// The `replay` member of a request.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayRequest {
    /// The JSON Lines corpus.
    pub corpus: PathBuf,
    /// The program under test.
    pub new: Program,
    /// The old program, to run on the same inputs.
    pub old: Option<Program>,
    /// The time limit of one run.
    pub timeout_seconds: Option<u64>,
    /// Compare standard output as JSON values.
    #[serde(default)]
    pub json_stdout: bool,
    /// Where the programs write generated values.
    #[serde(default, deserialize_with = "mask::objects")]
    pub masks: Vec<Mask>,
}

impl ReplayRequest {
    /// The time limit of one run.
    ///
    /// # Errors
    ///
    /// Refuses a limit of zero or over one hour.
    pub fn timeout_seconds(&self) -> Result<u64, CoreError> {
        let seconds = self.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
        if seconds == 0 || seconds > MAX_TIMEOUT_SECONDS {
            return Err(invalid(format!(
                "`timeout_seconds` is between 1 and {MAX_TIMEOUT_SECONDS}"
            )));
        }
        Ok(seconds)
    }
}

/// What the old program did, as a case records it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    exit: i32,
    stdout: String,
    stderr: Option<String>,
    files: Option<BTreeMap<String, String>>,
    /// The files that are executable.
    #[serde(default)]
    executable: BTreeSet<String>,
}

/// One recorded input.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// Its name in the corpus.
    pub id: String,
    /// Arguments after those of the program.
    #[serde(default)]
    pub args: Vec<String>,
    /// Standard input.
    #[serde(default)]
    pub stdin: String,
    /// Files of the working directory.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    /// The recorded outputs.
    pub expect: Option<Expect>,
}

/// What one run did.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The exit status, `timeout` or `signal <n>`.
    pub exit: String,
    /// Standard output.
    pub stdout: Vec<u8>,
    /// Standard error.
    pub stderr: Vec<u8>,
    /// Every file of the working directory after the run, and each empty
    /// directory as its path with a final `/`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// The files that are executable.
    pub executable: BTreeSet<String>,
}

impl Case {
    /// The outcome the case records, and whether it records standard error.
    #[must_use]
    pub fn recorded(&self) -> Option<(Outcome, bool)> {
        let expect = self.expect.as_ref()?;
        let files = expect.files.as_ref().unwrap_or(&self.files);
        let outcome = Outcome {
            exit: expect.exit.to_string(),
            stdout: expect.stdout.clone().into_bytes(),
            stderr: expect.stderr.clone().unwrap_or_default().into_bytes(),
            files: files
                .iter()
                .map(|(path, content)| (path.clone(), content.clone().into_bytes()))
                .collect(),
            executable: expect.executable.clone(),
        };
        Some((outcome, expect.stderr.is_some()))
    }
}

fn inside(path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Read a corpus and check it against the request.
///
/// # Errors
///
/// Refuses a corpus that cannot be read in full, has no case, names a case
/// twice or a file outside the working directory, and expected outputs that are
/// missing or stated beside an old program.
#[implements("FR-302-AC-3")]
pub fn corpus(name: &str, bytes: &[u8], has_old: bool) -> Result<Vec<Case>, CoreError> {
    let mut ids = BTreeSet::new();
    let mut cases = Vec::new();
    for (line, case) in value::lines::<Case>(name, bytes)? {
        let id = &case.id;
        if !ids.insert(id.clone()) {
            return Err(refused(format!(
                "{name}:{line}: the case `{id}` is given twice"
            )));
        }
        let expected = case
            .expect
            .as_ref()
            .and_then(|expect| expect.files.as_ref());
        let mut paths = case
            .files
            .keys()
            .chain(expected.into_iter().flat_map(BTreeMap::keys));
        if let Some(path) = paths.find(|path| !inside(path)) {
            return Err(refused(format!(
                "{name}:{line}: case `{id}` names the file `{path}` outside its directory"
            )));
        }
        if has_old == case.expect.is_some() {
            return Err(invalid(format!(
                "{name}:{line}: case `{id}` needs `expect` without an `old` program, and none with it"
            )));
        }
        cases.push(case);
    }
    if cases.is_empty() {
        return Err(refused(format!("{name}: the corpus has no case")));
    }
    Ok(cases)
}

fn shown(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => format!("bytes {}", digest(bytes)),
    }
}

fn json(bytes: &[u8]) -> Option<String> {
    value::canonical(std::str::from_utf8(bytes).ok()?, 0).ok()
}

/// Both outcomes as they are compared under the masks of the request.
fn masked(
    case: &Case,
    old: &Outcome,
    new: &Outcome,
    compare_stderr: bool,
    request: &ReplayRequest,
) -> (Outcome, Outcome) {
    let mut given: Vec<&str> = case.args.iter().map(String::as_str).collect();
    given.push(&case.stdin);
    for (path, content) in &case.files {
        given.extend([path.as_str(), content.as_str()]);
    }
    let given = given.join("\n");
    let (mut old, mut new) = (old.clone(), new.clone());
    // Member order is not compared then, so it must not decide the numbers.
    if request.json_stdout
        && let (Some(before), Some(after)) = (json(&old.stdout), json(&new.stdout))
    {
        old.stdout = before.into_bytes();
        new.stdout = after.into_bytes();
    }
    // Outputs on both sides are numbered first, so that one more file does
    // not renumber the others.
    let both: BTreeSet<String> = old
        .files
        .keys()
        .filter(|path| new.files.contains_key(*path))
        .cloned()
        .collect();
    for outcome in [&mut old, &mut new] {
        let mut side = Side::new(&request.masks, &given);
        outcome.stdout = side.apply("stdout", &outcome.stdout);
        if compare_stderr {
            outcome.stderr = side.apply("stderr", &outcome.stderr);
        }
        for shared in [true, false] {
            for (path, content) in &mut outcome.files {
                if both.contains(path) == shared {
                    *content = side.apply(&format!("file:{path}"), content);
                }
            }
        }
    }
    (old, new)
}

/// Every difference between the outcomes of one case.
#[implements("FR-302-AC-1", "FR-302-AC-2", "FR-302-AC-4")]
#[must_use]
pub fn compare(
    stage: &str,
    case: &Case,
    old: &Outcome,
    new: &Outcome,
    compare_stderr: bool,
    request: &ReplayRequest,
) -> Vec<Difference> {
    let id = &case.id;
    let masks;
    let (old, new) = if request.masks.is_empty() {
        (old, new)
    } else {
        masks = masked(case, old, new, compare_stderr, request);
        (&masks.0, &masks.1)
    };
    let mut differences = Vec::new();
    let mut changed = |field: &str, before: Option<String>, after: Option<String>| {
        differences.push(
            Found {
                key: Some(id),
                field: Some(field),
                old: before.as_deref(),
                new: after.as_deref(),
                ..Found::of(Kind::Changed)
            }
            .difference(stage),
        );
    };
    if old.exit != new.exit {
        changed("exit", Some(old.exit.clone()), Some(new.exit.clone()));
    }
    let same_json = request.json_stdout
        && json(&old.stdout).is_some_and(|before| json(&new.stdout) == Some(before));
    if old.stdout != new.stdout && !same_json {
        changed("stdout", Some(shown(&old.stdout)), Some(shown(&new.stdout)));
    }
    if compare_stderr && old.stderr != new.stderr {
        changed("stderr", Some(shown(&old.stderr)), Some(shown(&new.stderr)));
    }
    let paths: BTreeSet<&String> = old.files.keys().chain(new.files.keys()).collect();
    for path in paths {
        let (before, after) = (old.files.get(path), new.files.get(path));
        if before != after {
            changed(
                &format!("file:{path}"),
                before.map(|bytes| shown(bytes)),
                after.map(|bytes| shown(bytes)),
            );
        }
    }
    for path in old.executable.symmetric_difference(&new.executable) {
        let mode = |outcome: &Outcome| {
            let executable = outcome.executable.contains(path);
            Some(
                if executable {
                    "executable"
                } else {
                    "not executable"
                }
                .to_owned(),
            )
        };
        changed(&format!("mode:{path}"), mode(old), mode(new));
    }
    differences
}
