// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files that a report names relative to a Go module, as repository paths
//! (FR-033-AC-41).

use std::path::Path;

use ix_trace_rs::implements;

use crate::error::EvidenceError;
use crate::types::RunEntry;

/// The module path that the `module` line of a `go.mod` states.
fn module_line(go_mod: &str) -> Option<&str> {
    go_mod.lines().find_map(|line| {
        let line = line.split("//").next().unwrap_or_default().trim();
        // A space or a tab must follow the word.
        let rest = line.strip_prefix("module")?;
        let path = rest.trim_start();
        (path.len() < rest.len()).then(|| path.trim_matches(['"', '`']))
    })
}

/// Whether the `go` command ignores a folder of this name.
fn is_ignored(name: &str) -> bool {
    name == "vendor" || name == "testdata" || name.starts_with('.') || name.starts_with('_')
}

/// The folders below `repo` whose `go.mod` declares `module`: empty, or a path
/// that ends with `/`. A linked folder is not entered.
fn module_folders(repo: &Path, module: &str) -> std::io::Result<Vec<String>> {
    let mut found = Vec::new();
    let mut open = vec![String::new()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(repo.join(&folder))? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry.file_type()?;
            if kind.is_dir() && !is_ignored(&name) {
                open.push(format!("{folder}{name}/"));
            } else if kind.is_file()
                && name == "go.mod"
                && module_line(&std::fs::read_to_string(entry.path())?) == Some(module)
            {
                found.push(folder.clone());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Rewrite the file of each entry, and the file in front of its symbol, from
/// the folder of `module` to the root of `repo`.
///
/// # Errors
///
/// Refuses, under the name of `adapter`, when no `go.mod` or more than one
/// declares `module`, and when a joined path is no file of the repository.
#[implements("FR-033-AC-41")]
pub fn join_go_module(
    adapter: &str,
    entries: &mut [RunEntry],
    module: &str,
    repo: &Path,
) -> Result<(), EvidenceError> {
    let refuse = |message: String| EvidenceError::adapter(adapter, message);
    let folders = module_folders(repo, module)
        .map_err(|error| refuse(format!("cannot look for the go.mod of {module:?}: {error}")))?;
    let folder = match folders.as_slice() {
        [folder] => folder,
        [] => {
            return Err(refuse(format!(
                "no go.mod below the repository root declares module {module:?}"
            )));
        }
        many => {
            let files: Vec<String> = many.iter().map(|it| format!("{it}go.mod")).collect();
            return Err(refuse(format!(
                "more than one go.mod declares module {module:?}: {}",
                files.join(", ")
            )));
        }
    };
    for entry in entries {
        let Some(file) = entry.path.take() else {
            continue;
        };
        let joined = format!("{folder}{file}");
        if !repo.join(&joined).is_file() {
            return Err(refuse(format!("{joined} is no file of the repository")));
        }
        if let Some(rest) = entry.symbol.as_str().strip_prefix(&file) {
            entry.symbol = RunEntry::new(format!("{joined}{rest}"), entry.outcome).symbol;
        }
        entry.path = Some(joined);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use ix_trace_rs::trace;

    use super::module_line;

    #[trace("FR-033-AC-41")]
    #[test]
    fn the_module_line_is_read_with_comments_and_quotes() {
        assert_eq!(
            module_line("// a\nmodule example.com/m // b\n\ngo 1.25\n"),
            Some("example.com/m")
        );
        assert_eq!(
            module_line("module \"example.com/m\"\n"),
            Some("example.com/m")
        );
        assert_eq!(module_line("modulex example.com/m\n"), None);
    }
}
