// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The set of products a replay runs on, read from its stack file.

use super::Product;
use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const SCHEMA: &str = "quoin.customer-journey-stack/v1";
const MAX_VERSION_LENGTH: usize = 120;
/// The characters of a version line beside letters and digits.
const VERSION_MARKS: &[u8] = b" .-+()";

/// What the stated commits are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Basis {
    /// Current main of every product: the counted run.
    CurrentMain,
    /// Released versions: a second run beside the counted one.
    Released,
}

/// One product under test.
pub(super) struct Tool {
    pub(super) product: Product,
    pub(super) executable: PathBuf,
    /// The exact line that `--version` must print.
    pub(super) version: String,
    commit: String,
}

/// The products under test.
pub(super) struct Tools {
    basis: Basis,
    pub(super) quire: Tool,
    pub(super) quoin: Tool,
    pub(super) dossier: Tool,
    pub(super) ea: Tool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StackFile {
    schema: String,
    basis: Basis,
    quire: Value,
    quoin: Value,
    dossier: Value,
    engineering_assurance: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    executable: PathBuf,
    version: String,
    commit: String,
}

fn is_commit(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The abbreviated commit of a version between two releases, as `git describe`
/// writes it: `0.53.0-26-g764546293`.
fn described_commit(version: &str) -> Option<&str> {
    let words = version.split_whitespace();
    let mut commits = words.filter_map(|word| {
        let (rest, commit) = word.rsplit_once("-g")?;
        let (_, distance) = rest.rsplit_once('-')?;
        let is_distance = !distance.is_empty() && distance.bytes().all(|it| it.is_ascii_digit());
        let is_hex = commit.len() >= 4 && commit.bytes().all(|it| it.is_ascii_hexdigit());
        (is_distance && is_hex).then_some(commit)
    });
    commits.next()
}

/// A version line goes into the retained reports, so it can hold no path.
fn is_version(text: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || VERSION_MARKS.contains(&byte);
    !text.is_empty()
        && text.len() <= MAX_VERSION_LENGTH
        && text.trim() == text
        && text.bytes().all(is_allowed)
}

impl Tool {
    #[implements("IT-004-SC-06")]
    fn new(product: Product, name: &str, basis: Basis, entry: Value) -> Result<Self, String> {
        let refuse = |detail: &str| format!("acceptance: stack file: {name}{detail}");
        let entry: Entry =
            serde_json::from_value(entry).map_err(|error| refuse(&format!(": {error}")))?;
        if !entry.executable.is_absolute() {
            return Err(refuse(".executable: not an absolute path"));
        }
        if !is_version(&entry.version) {
            return Err(refuse(".version: not a version line"));
        }
        if !is_commit(&entry.commit) {
            return Err(refuse(
                ".commit: not a commit id of 40 lowercase hexadecimal digits",
            ));
        }
        match described_commit(&entry.version) {
            Some(_) if basis == Basis::Released => {
                Err(refuse(".version: between two releases, not a release"))
            }
            Some(commit) if !entry.commit.starts_with(commit) => {
                Err(refuse(".version: names another commit than the stated one"))
            }
            _ => Ok(Self {
                product,
                executable: entry.executable,
                version: entry.version,
                commit: entry.commit,
            }),
        }
    }

    /// The identity that a report retains: never the path of the executable.
    fn identity(&self) -> Value {
        json!({
            "version": self.version,
            "commit": self.commit,
            "version_names_commit": described_commit(&self.version).is_some(),
        })
    }
}

impl Tools {
    /// Read a stack file. Nothing is run: each case compares the versions.
    #[implements("IT-004-SC-06")]
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let bytes =
            fs::read(path).map_err(|error| format!("acceptance: stack file: {}", error.kind()))?;
        Self::parse(&bytes)
    }

    #[implements("IT-004-SC-06")]
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let file: StackFile = serde_json::from_slice(bytes)
            .map_err(|error| format!("acceptance: stack file: {error}"))?;
        if file.schema != SCHEMA {
            return Err(format!("acceptance: stack file: schema is not {SCHEMA}"));
        }
        let tool = |product, name, entry| Tool::new(product, name, file.basis, entry);
        Ok(Self {
            basis: file.basis,
            quire: tool(Product::Quire, "quire", file.quire)?,
            quoin: tool(Product::Quoin, "quoin", file.quoin)?,
            dossier: tool(Product::Dossier, "dossier", file.dossier)?,
            ea: tool(
                Product::Ea,
                "engineering_assurance",
                file.engineering_assurance,
            )?,
        })
    }

    pub(super) fn get(&self, product: Product) -> Option<&Tool> {
        match product {
            Product::Quire => Some(&self.quire),
            Product::Quoin => Some(&self.quoin),
            Product::Dossier => Some(&self.dossier),
            Product::Ea => Some(&self.ea),
            Product::Suite => None,
        }
    }

    /// What every report states about the products under test.
    #[implements("IT-004-SC-01", "IT-004-SC-06")]
    pub(super) fn identities(&self) -> Value {
        json!({
            "platform": "linux",
            "basis": self.basis,
            "quire": self.quire.identity(),
            "quoin": self.quoin.identity(),
            "dossier": self.dossier.identity(),
            "engineering_assurance": self.ea.identity(),
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
pub(super) mod tests {
    use super::*;
    use ix_trace_rs::trace;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// A valid stack file over these four executables.
    pub(in crate::customer_journey) fn stack_file(executables: [&str; 4]) -> Value {
        let [quire, quoin, dossier, ea] = executables;
        let entry = |executable: &str, version: &str| {
            json!({"executable": executable, "version": version, "commit": COMMIT})
        };
        json!({
            "schema": SCHEMA,
            "basis": "current-main",
            "quire": entry(quire, "quire 9.9.9 (engine 9.9.9)"),
            "quoin": entry(quoin, "9.9.9-3-g01234567"),
            "dossier": entry(dossier, "dossier 9.9.9-1-g012345678"),
            "engineering_assurance": entry(ea, "engineering-assurance 9.9.9"),
        })
    }

    /// The tools of [`stack_file`].
    pub(in crate::customer_journey) fn tools(executables: [&str; 4]) -> Tools {
        Tools::parse(stack_file(executables).to_string().as_bytes()).unwrap()
    }

    fn refusal(change: impl FnOnce(&mut Value)) -> String {
        let mut file = stack_file(["/q", "/n", "/d", "/e"]);
        change(&mut file);
        Tools::parse(file.to_string().as_bytes()).err().unwrap()
    }

    #[trace("IT-004-SC-06")]
    #[test]
    fn a_stack_file_that_is_incomplete_or_contradicts_itself_is_refused() {
        type Change = fn(&mut Value);
        let cases: [(Change, &str); 14] = [
            (|it| it["schema"] = json!("v0"), "schema is not"),
            (|it| it["basis"] = json!("latest"), "latest"),
            (
                |it| {
                    it.as_object_mut().unwrap().remove("dossier");
                },
                "dossier",
            ),
            (|it| it["other"] = json!(1), "other"),
            (
                |it| {
                    it["quoin"].as_object_mut().unwrap().remove("commit");
                },
                "quoin: missing field `commit`",
            ),
            (|it| it["quoin"]["tag"] = json!("v1"), "quoin: unknown"),
            (
                |it| it["quire"]["executable"] = json!("bin/quire"),
                "quire.executable",
            ),
            (|it| it["quire"]["version"] = json!(""), "quire.version"),
            (
                |it| it["quire"]["version"] = json!("quire /home/a"),
                "quire.version",
            ),
            (
                |it| it["dossier"]["commit"] = json!("0123456"),
                "dossier.commit",
            ),
            (
                |it| it["dossier"]["commit"] = json!(COMMIT.to_uppercase()),
                "dossier.commit",
            ),
            (
                |it| it["dossier"]["version"] = json!("dossier 9.9.9-1-gffff"),
                "dossier.version: names another commit",
            ),
            (
                |it| it["basis"] = json!("released"),
                "quoin.version: between two releases",
            ),
            (
                |it| it["engineering_assurance"] = json!(null),
                "engineering_assurance",
            ),
        ];
        for (change, expected) in cases {
            let error = refusal(change);
            assert!(error.starts_with("acceptance: stack file: "), "{error}");
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }

    #[trace("IT-004-SC-06")]
    #[test]
    fn a_refused_stack_file_creates_no_evidence() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("stack.json");
        let output = root.path().join("replay");
        let run = || super::super::run(file.to_str().unwrap(), output.to_str().unwrap());
        assert!(run().unwrap_err().contains("stack file"));
        fs::write(&file, "{}").unwrap();
        assert!(run().unwrap_err().contains("stack file"));
        assert!(!output.exists());
    }

    #[trace("IT-004-SC-06", "IT-004-SC-01")]
    #[test]
    fn the_reported_identities_hold_versions_and_commits_and_no_path() {
        let identities = tools(["/secret/q", "/secret/n", "/secret/d", "/secret/e"]).identities();
        assert_eq!(identities["basis"], "current-main");
        assert_eq!(
            identities["dossier"],
            json!({
                "version": "dossier 9.9.9-1-g012345678",
                "commit": COMMIT,
                "version_names_commit": true
            })
        );
        for product in ["quire", "engineering_assurance"] {
            assert_eq!(identities[product]["commit"], COMMIT);
            assert_eq!(identities[product]["version_names_commit"], false);
        }
        assert!(!identities.to_string().contains("secret"));
    }

    #[trace("IT-004-SC-06")]
    #[test]
    fn a_release_states_versions_without_a_distance() {
        let mut file = stack_file(["/q", "/n", "/d", "/e"]);
        file["basis"] = json!("released");
        file["quoin"]["version"] = json!("0.53.0");
        file["dossier"]["version"] = json!("dossier 0.2.0");
        let tools = Tools::parse(file.to_string().as_bytes()).unwrap();
        assert_eq!(tools.identities()["basis"], "released");
    }
}
