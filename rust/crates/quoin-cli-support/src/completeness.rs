// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Rust adapter for retained `quoin completeness`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::ops::quire::DocumentSnapshotPayload;
use quoin_core::protocol::{Diagnostic, Response};

use crate::core_runtime::{config_root, invoke};
use crate::installed_modules::{InstalledModules, unchecked};

/// Define the completeness command.
#[must_use]
pub fn command() -> Command {
    Command::new("completeness")
        .about("Report declared vocabulary values that no requirement owns")
        .arg(Arg::new("repo").long("repo").default_value("."))
        .arg(Arg::new("bundle").long("bundle"))
        .arg(Arg::new("module").long("module"))
        .arg(Arg::new("strict").long("strict").action(ArgAction::SetTrue))
        .arg(Arg::new("json").long("json").action(ArgAction::SetTrue))
}

/// Assemble the selected bundle and render its completeness assessment.
///
/// # Errors
///
/// Returns an error if the selected inputs cannot be assembled or the assessment fails.
#[implements("NFR-011-M-2")]
pub fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let repo = required(arguments, "repo")?;
    let bundle = arguments
        .get_one::<String>("bundle")
        .cloned()
        .unwrap_or_else(|| format!("{repo}/spec"));
    let snapshot = invoke(
        "quire.document_snapshot",
        &serde_json::json!({ "scope": repo, "bundle": bundle }),
    )?;
    if !snapshot.outcome.carries_payload() {
        return Ok(snapshot);
    }
    let snapshot: DocumentSnapshotPayload = serde_json::from_value(snapshot.payload)
        .map_err(|error| format!("quire.document_snapshot returned an invalid payload: {error}"))?;
    let (documents, mut unreadable) =
        bundle_snapshot_with_selected(Path::new(&bundle), &snapshot.documents)?;
    // A document that the engine does not read, such as one whose frontmatter is
    // not closed, would otherwise read here as one that declares nothing.
    unreadable.extend(
        snapshot
            .unread
            .iter()
            .map(|entry| serde_json::json!({"path":entry.path,"reason":entry.error})),
    );
    let roots = arguments
        .get_one::<String>("module")
        .map_or_else(default_roots, |root| vec![root.clone()]);
    let (modules, unreadable_modules) = module_snapshot(&roots);
    // Modules that the caller named do not come from the install.
    let is_installed_set = arguments.get_one::<String>("module").is_none();
    let (gone, not_checked) = if is_installed_set {
        gone_modules(&modules)
    } else {
        (Vec::new(), None)
    };
    let response = invoke(
        "completeness.assess_bundle",
        &serde_json::json!({ "bundle_root": bundle, "strict": arguments.get_flag("strict"), "documents": documents, "unreadable": unreadable, "modules": modules, "unreadable_modules": unreadable_modules }),
    )?;
    if !response.outcome.carries_payload() {
        return Ok(response);
    }
    let (rendered, warning) = if arguments.get_flag("json") {
        (
            serde_json::to_string_pretty(&response.payload).map_err(|error| error.to_string())?,
            None,
        )
    } else {
        render(&response.payload)
    };
    let outcome = if response
        .payload
        .get("verdict")
        .and_then(serde_json::Value::as_str)
        == Some("FAIL")
        || (arguments.get_flag("strict")
            && (!gone.is_empty()
                || response
                    .payload
                    .get("verdict")
                    .and_then(serde_json::Value::as_str)
                    == Some("UNCHECKED")))
    {
        Outcome::Partial
    } else {
        response.outcome
    };
    let mut diagnostics = response.diagnostics;
    diagnostics.extend(gone);
    diagnostics.extend(not_checked);
    Ok(Response {
        payload: serde_json::json!({ "rendered": rendered, "warning": warning }),
        diagnostics,
        outcome,
    })
}

/// The installed modules that are not there, and why they could not be checked if
/// so. A vocabulary that such a module declares is missing from the assessment.
#[implements("FR-283-AC-8", "FR-283-AC-14")]
fn gone_modules(modules: &[serde_json::Value]) -> (Vec<Diagnostic>, Option<Diagnostic>) {
    let loaded: Vec<String> = modules
        .iter()
        .filter_map(|module| {
            let manifest = quoin_yaml::from_str(module.get("manifest")?.as_str()?).ok()?;
            manifest.get("name")?.as_str().map(str::to_owned)
        })
        .collect();
    match InstalledModules::read(invoke) {
        Ok(installed) => (installed.not_there(&loaded), None),
        Err(detail) => (Vec::new(), Some(unchecked(&detail))),
    }
}

/// Read bundle frontmatter through the sole parser shared with assurance.
///
/// # Errors
///
/// Returns an error if the bundle cannot be read or the parser fails.
pub fn read_frontmatter(root: &Path) -> Result<Response, String> {
    let (documents, unreadable) = bundle_snapshot(root)?;
    invoke(
        "completeness.read_frontmatter",
        &serde_json::json!({ "documents": documents, "unreadable": unreadable }),
    )
}

fn bundle_snapshot(
    root: &Path,
) -> Result<(Vec<serde_json::Value>, Vec<serde_json::Value>), String> {
    bundle_snapshot_with_selected(root, &[])
}

#[implements("NFR-011-M-2")]
fn bundle_snapshot_with_selected(
    root: &Path,
    selected: &[quoin_core::ops::quire::DocumentSnapshotEntry],
) -> Result<(Vec<serde_json::Value>, Vec<serde_json::Value>), String> {
    let mut files = Vec::new();
    let mut unlisted = Vec::new();
    walk(root, &mut files, &mut unlisted);
    files.sort();
    unlisted.sort();
    let (documents, mut unreadable) =
        bundle_sources(root, files, selected, |path| std::fs::read_to_string(path))?;
    unreadable.extend(unlisted.into_iter().map(|(path, reason)| {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let relative = relative.to_string_lossy().replace('\\', "/");
        let path = if relative.is_empty() {
            ".".to_owned()
        } else {
            relative
        };
        serde_json::json!({"path":path,"reason":reason})
    }));
    Ok((documents, unreadable))
}

#[implements("NFR-011-M-2")]
fn bundle_sources(
    root: &Path,
    files: Vec<PathBuf>,
    selected: &[quoin_core::ops::quire::DocumentSnapshotEntry],
    mut read: impl FnMut(&Path) -> std::io::Result<String>,
) -> Result<(Vec<serde_json::Value>, Vec<serde_json::Value>), String> {
    let selected = index_snapshot(selected)?;
    let mut documents = Vec::new();
    let mut unreadable = Vec::new();
    for path in files {
        let relative = path.strip_prefix(root).ok().map_or_else(
            || path.display().to_string(),
            |path| path.to_string_lossy().replace('\\', "/"),
        );
        let identity = path.canonicalize().unwrap_or_else(|_| path.clone());
        let contents = selected.get(&identity).map_or_else(
            || read(&path).map_err(|error| error.to_string()),
            |entry| match (&entry.content, &entry.error) {
                (Some(content), None) => Ok(content.clone()),
                (None, Some(error)) => Err(error.clone()),
                _ => Err("document snapshot entry must contain content or an error".to_owned()),
            },
        );
        match contents {
            Ok(raw) => documents.push(serde_json::json!({"path":relative,"raw":raw})),
            Err(reason) => {
                unreadable.push(serde_json::json!({"path":relative,"reason":reason}));
            }
        }
    }
    Ok((documents, unreadable))
}

#[implements("NFR-011-M-2")]
fn index_snapshot(
    selected: &[quoin_core::ops::quire::DocumentSnapshotEntry],
) -> Result<HashMap<PathBuf, &quoin_core::ops::quire::DocumentSnapshotEntry>, String> {
    let mut indexed = HashMap::with_capacity(selected.len());
    for entry in selected {
        if entry.content.is_some() == entry.error.is_some() {
            return Err(format!(
                "quire.document_snapshot entry `{}` must have exactly one read result",
                entry.path
            ));
        }
        let path = PathBuf::from(&entry.path);
        if indexed.insert(path.clone(), entry).is_some() {
            return Err(format!(
                "quire.document_snapshot returned duplicate selected path `{}`",
                path.display()
            ));
        }
    }
    Ok(indexed)
}

/// The markdown files below `path`, and each folder there that cannot be listed.
/// A folder that is not there holds nothing.
#[implements("FR-037-AC-16")]
fn walk(path: &Path, files: &mut Vec<PathBuf>, unlisted: &mut Vec<(PathBuf, String)>) {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                unlisted.push((path.to_path_buf(), error.to_string()));
            }
            return;
        }
    };
    for entry in entries.flatten() {
        let entry_path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&entry_path, files, unlisted);
        } else if entry_path
            .extension()
            .is_some_and(|extension| extension == "md")
            && (kind.is_file() || entry_path.is_file())
        {
            files.push(entry_path);
        }
    }
}

/// The reason for a module folder in which no manifest was found.
const NO_MANIFEST: &str = "it has no manifest.yaml, and no folder directly in it has one";

/// The reason for a further module beside the one that was read.
const FURTHER_MODULE: &str = "the folder above it holds more than one module, and only the first by name is read; \
     name this one on its own";

fn unreadable_module(module: &str, reason: &str) -> serde_json::Value {
    serde_json::json!({"module":module,"reason":reason})
}

/// The modules at `roots` as the assessment reads them, and the ones that could
/// not be found or opened, each with its reason.
#[implements("FR-037-AC-14")]
fn module_snapshot(roots: &[String]) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let mut modules = Vec::new();
    let mut unreadable = Vec::new();
    let mut seen = BTreeSet::new();
    for given in roots {
        let mut found = located(Path::new(given)).into_iter();
        let Some(root) = found.next() else {
            unreadable.push(unreadable_module(given, NO_MANIFEST));
            continue;
        };
        if !seen.insert(root.clone()) {
            continue;
        }
        unreadable.extend(
            found.map(|further| unreadable_module(&further.display().to_string(), FURTHER_MODULE)),
        );
        let manifest = match std::fs::read_to_string(root.join("manifest.yaml")) {
            Ok(manifest) => manifest,
            Err(error) => {
                unreadable.push(unreadable_module(
                    &root.display().to_string(),
                    &format!("manifest.yaml cannot be read: {error}"),
                ));
                continue;
            }
        };
        let refs = invoke(
            "completeness.schema_refs",
            &serde_json::json!({"manifest":manifest}),
        )
        .and_then(|response| {
            if response.outcome.carries_payload() {
                return Ok(response.payload);
            }
            let reasons: Vec<_> = response
                .diagnostics
                .iter()
                .map(|diagnostic| diagnostic.message.as_str())
                .collect();
            Err(reasons.join("; "))
        });
        let refs = match refs {
            Ok(refs) => refs,
            Err(reason) => {
                unreadable.push(unreadable_module(
                    &root.display().to_string(),
                    &format!("manifest.yaml is refused: {reason}"),
                ));
                continue;
            }
        };
        let mut schemas = BTreeMap::new();
        for reference in refs
            .get("refs")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
        {
            let source = root.join(reference);
            let value = std::fs::read_to_string(&source).map_or_else(
                |error| serde_json::json!({"unreadable":error.to_string()}),
                |text| serde_json::json!({"text":text}),
            );
            schemas.insert(reference.to_owned(), value);
        }
        modules.push(serde_json::json!({"label":root,"manifest":manifest,"schemas":schemas}));
    }
    (modules, unreadable)
}

/// The module at `candidate`: the folder itself, or the first folder in it with
/// a manifest. Every further folder with one follows; it is not read.
#[implements("FR-006-AC-5", "FR-037-AC-14")]
fn located(candidate: &Path) -> Vec<PathBuf> {
    if candidate.join("manifest.yaml").is_file() {
        return vec![candidate.to_path_buf()];
    }
    let Ok(entries) = std::fs::read_dir(candidate) else {
        return Vec::new();
    };
    let mut modules = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.yaml").is_file())
        .collect::<Vec<_>>();
    modules.sort_unstable();
    modules
}
fn default_roots() -> Vec<String> {
    let mut roots = std::env::var("QUOIN_MODULE_PATHS")
        .ok()
        .map_or_else(Vec::new, |paths| {
            paths
                .split(':')
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
                .collect()
        });
    let home = config_root()
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".ix")));
    if let Some(home) = home {
        roots.extend(installed_roots(&home));
    }
    roots
}

/// The module directories installed under `home`, in name order. A file there
/// is not a module, nor is a hidden folder without one, such as the state folder
/// of an install; a link that leads nowhere is a module that is missing.
#[implements("FR-007-AC-4", "FR-019-AC-8")]
fn installed_roots(home: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(home.join("filament/modules")) else {
        return Vec::new();
    };
    let mut paths = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| !path.is_file() && !quoin_modules::is_install_leftover(path))
        .filter(|path| !is_hidden(path) || !located(path).is_empty())
        .collect::<Vec<_>>();
    paths.sort_unstable();
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect()
}
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

fn required(arguments: &ArgMatches, name: &str) -> Result<String, String> {
    arguments
        .get_one::<String>(name)
        .cloned()
        .ok_or_else(|| format!("--{name} is required"))
}
fn render(payload: &serde_json::Value) -> (String, Option<String>) {
    let mut lines = Vec::new();
    let mut warnings = Vec::new();
    if payload
        .get("vocabularies")
        .and_then(serde_json::Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        warnings.push(
            "no active module declares `traceability.vocabulary_coverage`, so nothing was checked. \
             Install one (e.g. spec-artifacts-iso) or pass --module."
                .replace("\n             ", ""),
        );
    }
    for unresolved in array(payload, "unresolved") {
        let name = string(unresolved, "name");
        let reason = string(unresolved, "reason");
        warnings.push(format!("vocabulary '{name}' not resolved: {reason}"));
    }
    for unreadable in array(payload, "unreadable") {
        let path = string(unreadable, "path");
        let reason = string(unreadable, "reason");
        warnings.push(format!("frontmatter unreadable in {path}: {reason}"));
    }
    for unreadable in array(payload, "unreadableModules") {
        let module = string(unreadable, "module");
        let reason = string(unreadable, "reason");
        warnings.push(format!(
            "module {module} not read, so its vocabularies were not checked: {reason}"
        ));
    }
    for rollup in array(payload, "rollups") {
        lines.push(format!(
            "{}: {}/{} owned, {} excused, {} unowned",
            string(rollup, "vocabulary"),
            number(rollup, "owned"),
            number(rollup, "declared"),
            number(rollup, "excused"),
            number(rollup, "unowned"),
        ));
    }
    let findings = array(payload, "findings");
    for finding in findings {
        let document = finding
            .get("document")
            .and_then(serde_json::Value::as_str)
            .map_or_else(String::new, |document| format!(" {document}:"));
        lines.push(format!(
            "  [{}]{} {}",
            string(finding, "severity"),
            document,
            string(finding, "message"),
        ));
    }
    let high = findings
        .iter()
        .filter(|finding| string(finding, "severity") == "high")
        .count();
    let medium = findings
        .iter()
        .filter(|finding| string(finding, "severity") == "medium")
        .count();
    lines.push(format!(
        "\n{} — {high} high, {medium} medium (bundle {})",
        string(payload, "verdict"),
        string(payload, "bundleRoot"),
    ));
    (
        lines.join("\n"),
        (!warnings.is_empty()).then(|| warnings.join("\n")),
    )
}

fn array<'a>(payload: &'a serde_json::Value, key: &str) -> &'a [serde_json::Value] {
    payload
        .get(key)
        .and_then(serde_json::Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn string<'a>(payload: &'a serde_json::Value, key: &str) -> &'a str {
    payload
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

fn number(payload: &serde_json::Value, key: &str) -> u64 {
    payload
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    reason = "test fixtures use expect to report malformed local test data"
)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use super::{
        bundle_sources, command, index_snapshot, installed_roots, located, module_snapshot, render,
    };
    use ix_trace_rs::trace;
    use quoin_core::ops::quire::DocumentSnapshotEntry;
    use tempfile::tempdir;

    /// Twenty modules under `directory`, created in ascending name order so
    /// that a newest-first listing yields the last name first.
    fn modules_under(directory: &std::path::Path) -> Vec<PathBuf> {
        (0..20)
            .map(|index| {
                let module = directory.join(format!("module-{index:02}"));
                std::fs::create_dir_all(&module).expect("module root");
                std::fs::write(module.join("manifest.yaml"), "name: m\n").expect("manifest");
                module
            })
            .collect()
    }

    #[trace("FR-006-AC-5")]
    #[test]
    fn completeness_locates_the_first_child_by_name() {
        let scratch = tempdir().expect("scratch directory");
        for candidate in 0..8 {
            let candidate = scratch.path().join(format!("candidate-{candidate}"));
            let modules = modules_under(&candidate);

            assert_eq!(located(&candidate), modules);
        }
    }

    #[trace("FR-037-AC-14")]
    #[test]
    fn a_further_module_in_a_folder_is_named() {
        let scratch = tempdir().expect("scratch directory");
        let modules = modules_under(scratch.path());
        let folder = scratch.path().display().to_string();

        let (read, unreadable) = module_snapshot(&[folder.clone(), folder]);

        assert_eq!(read.len(), 1);
        assert_eq!(unreadable.len(), modules.len() - 1);
        for (entry, module) in unreadable.iter().zip(modules.iter().skip(1)) {
            assert_eq!(
                entry.get("module").and_then(serde_json::Value::as_str),
                module.to_str()
            );
            assert!(
                entry.to_string().contains("more than one module"),
                "{entry}"
            );
        }
    }

    /// A module that was installed as a link and then moved is missing, not
    /// absent.
    #[cfg(unix)]
    #[trace("FR-037-AC-14")]
    #[test]
    fn an_installed_link_that_leads_nowhere_is_named() {
        let home = tempdir().expect("scratch home");
        let installed = home.path().join("filament/modules");
        std::fs::create_dir_all(&installed).expect("modules folder");
        let link = installed.join("moved");
        std::os::unix::fs::symlink(home.path().join("gone"), &link).expect("a link");

        let roots = installed_roots(home.path());

        assert_eq!(roots, [link.display().to_string()]);
        let (read, unreadable) = module_snapshot(&roots);
        assert_eq!((read.len(), unreadable.len()), (0, 1));
    }

    #[trace("FR-007-AC-4", "FR-019-AC-8")]
    #[test]
    fn completeness_lists_installed_modules_in_name_order() {
        let home = tempdir().expect("scratch home");
        let installed = home.path().join("filament/modules");
        std::fs::create_dir_all(installed.join("module-install-AbC123/previous"))
            .expect("folder of an install that did not end");
        let expected = modules_under(&installed)
            .iter()
            .map(|module| module.display().to_string())
            .collect::<Vec<_>>();
        std::fs::write(home.path().join("filament/modules/notes.txt"), "").expect("a file");

        assert_eq!(installed_roots(home.path()), expected);
    }

    #[trace("FR-037", "FR-062")]
    #[test]
    fn tc_445_742_renders_the_complete_assessment_and_warns_separately() {
        let payload = serde_json::json!({
            "bundleRoot": "spec",
            "vocabularies": [],
            "unresolved": [{"name": "quality", "reason": "schema absent"}],
            "unreadable": [{"path": "FR-001.md", "reason": "invalid frontmatter"}],
            "rollups": [{"vocabulary": "security", "owned": 1, "declared": 3, "excused": 1, "unowned": 1}],
            "findings": [
                {"severity": "high", "document": "FR-001.md", "message": "missing reason"},
                {"severity": "medium", "message": "unowned reliability"}
            ],
            "verdict": "FAIL"
        });

        let (rendered, warning) = render(&payload);

        assert_eq!(
            rendered,
            "security: 1/3 owned, 1 excused, 1 unowned\n  [high] FR-001.md: missing reason\n  [medium] unowned reliability\n\nFAIL — 1 high, 1 medium (bundle spec)"
        );
        assert_eq!(
            warning.as_deref(),
            Some(
                "no active module declares `traceability.vocabulary_coverage`, so nothing was checked. Install one (e.g. spec-artifacts-iso) or pass --module.\nvocabulary 'quality' not resolved: schema absent\nfrontmatter unreadable in FR-001.md: invalid frontmatter"
            )
        );
    }

    /// Provenance: PLAT-2808
    #[trace("FR-037-AC-14")]
    #[test]
    fn a_module_that_cannot_be_found_opened_or_accepted_is_named() {
        let scratch = tempdir().expect("scratch directory");
        let absent = scratch.path().join("absent");
        let binary = scratch.path().join("binary");
        let large = scratch.path().join("large");
        let good = scratch.path().join("good");
        for module in [&binary, &large, &good] {
            std::fs::create_dir(module).expect("module root");
        }
        std::fs::write(binary.join("manifest.yaml"), [0xff, 0xfe]).expect("manifest");
        std::fs::write(large.join("manifest.yaml"), "#".repeat(1024 * 1024 + 1)).expect("manifest");
        std::fs::write(good.join("manifest.yaml"), "name: good\n").expect("manifest");
        let roots = [&absent, &binary, &large, &good].map(|root| root.display().to_string());

        let (modules, unreadable) = module_snapshot(&roots);

        assert_eq!(modules.len(), 1);
        let [first, second, third] = unreadable.as_slice() else {
            unreachable!("three modules are named: {unreadable:?}");
        };
        for (entry, root, reason) in [
            (first, &absent, "no manifest.yaml"),
            (second, &binary, "cannot be read"),
            (third, &large, "exceeds the accepted size"),
        ] {
            assert_eq!(
                entry.get("module").and_then(serde_json::Value::as_str),
                root.to_str()
            );
            assert!(entry.to_string().contains(reason), "{entry}");
        }
    }

    #[trace("FR-037", "FR-062")]
    #[test]
    fn tc_445_743_preserves_the_retained_completeness_grammar() {
        let matches = command()
            .try_get_matches_from([
                "completeness",
                "--repo",
                "other",
                "--bundle",
                "other/spec",
                "--module",
                "module",
                "--strict",
                "--json",
            ])
            .expect("the retained completeness grammar parses");

        assert_eq!(
            matches.get_one::<String>("repo").map(String::as_str),
            Some("other")
        );
        assert_eq!(
            matches.get_one::<String>("bundle").map(String::as_str),
            Some("other/spec")
        );
        assert_eq!(
            matches.get_one::<String>("module").map(String::as_str),
            Some("module")
        );
        assert!(matches.get_flag("strict"));
        assert!(matches.get_flag("json"));
    }

    #[trace("NFR-011-M-2")]
    #[test]
    fn tc_nfr011_document_snapshot_is_reused_without_reopening_selected_documents() {
        let root = tempdir().expect("temporary bundle root");
        let selected_path = root.path().join("selected.md");
        let bundle_only_path = root.path().join("bundle-only.md");
        let unreadable_path = root.path().join("unreadable.md");
        std::fs::write(&selected_path, "filesystem value must not be read")
            .expect("selected file exists for canonical path lookup");
        std::fs::write(&bundle_only_path, "bundle-only placeholder")
            .expect("bundle-only file exists");
        std::fs::write(&unreadable_path, "unreadable placeholder")
            .expect("unreadable file exists for canonical path lookup");
        let selected_path = selected_path
            .canonicalize()
            .expect("selected canonical path");
        let unreadable_path = unreadable_path
            .canonicalize()
            .expect("unreadable canonical path");
        let snapshot = vec![
            DocumentSnapshotEntry {
                path: selected_path.display().to_string(),
                content: Some("snapshot bytes".to_owned()),
                error: None,
            },
            DocumentSnapshotEntry {
                path: unreadable_path.display().to_string(),
                content: None,
                error: Some("permission denied".to_owned()),
            },
        ];
        let selected_paths = snapshot
            .iter()
            .map(|entry| PathBuf::from(&entry.path))
            .collect::<Vec<_>>();
        let mut expected_selected = vec![selected_path.clone(), unreadable_path.clone()];
        expected_selected.sort();
        assert_eq!(selected_paths, expected_selected);
        assert!(
            snapshot
                .iter()
                .all(|entry| entry.content.is_some() ^ entry.error.is_some())
        );
        let mut files = vec![
            selected_path.clone(),
            bundle_only_path
                .canonicalize()
                .expect("bundle canonical path"),
            unreadable_path,
        ];
        files.sort();
        let reads = RefCell::new(Vec::new());

        let (documents, unreadable) = bundle_sources(root.path(), files, &snapshot, |path| {
            reads.borrow_mut().push(path.to_path_buf());
            Ok("bundle-only bytes".to_owned())
        })
        .expect("valid snapshot entries");

        assert_eq!(
            reads.into_inner(),
            vec![bundle_only_path],
            "selected and selected-unreadable paths must not be reopened"
        );
        assert_eq!(
            documents,
            vec![
                serde_json::json!({"path":"bundle-only.md","raw":"bundle-only bytes"}),
                serde_json::json!({"path":"selected.md","raw":"snapshot bytes"}),
            ]
        );
        assert_eq!(
            unreadable,
            vec![serde_json::json!({"path":"unreadable.md","reason":"permission denied"})]
        );
        let first = snapshot.first().expect("a snapshot entry");
        assert!(
            index_snapshot(&[first.clone(), first.clone()]).is_err(),
            "duplicate selected paths must be rejected"
        );
    }
}
