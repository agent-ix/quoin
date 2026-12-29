// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The files that the manifest of a module names.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use serde_yaml_ng::Value;

use crate::error::ModulesError;
use crate::module_name::read_manifest;

/// The manifest lists whose entries can name schema files.
const TYPE_SECTIONS: [&str; 3] = ["archetypes", "artifact_types", "object_types"];

/// Where the module that is being installed will stand, and where its copy is.
pub(super) struct Place<'a> {
    /// The root of the copy.
    pub(super) copy: &'a Path,
    /// The symbolic links that the copy left out, relative to its root.
    pub(super) links: Vec<&'a Path>,
    /// The folder of this module once it is installed.
    pub(super) target: &'a Path,
    /// The folder of all installed modules.
    pub(super) modules: &'a Path,
    /// The folders of the installed modules.
    pub(super) installed: Vec<PathBuf>,
    /// The other modules that the same install puts in place.
    pub(super) peers: &'a [Peer],
}

/// A module that the same install puts in place, as it is before that.
pub(super) struct Peer {
    /// The folder of the module once it is installed.
    pub(super) target: PathBuf,
    /// The root of its copy.
    pub(super) copy: PathBuf,
    /// The folder it is copied from.
    pub(super) source: PathBuf,
    /// The symbolic links that the copy left out, relative to its root.
    pub(super) links: Vec<PathBuf>,
}

/// What the files that a manifest names mean for its install.
#[derive(Debug, Default)]
pub(super) struct NamedFiles {
    /// Why the module cannot be installed, one line for each file.
    pub(super) problems: Vec<String>,
    /// Whether one of the problems is a symbolic link.
    pub(super) through_link: bool,
    /// The files of other installed modules that this module reads.
    pub(super) neighbours: Vec<PathBuf>,
}

/// Why a path cannot be followed to its end.
enum Stop {
    Link(PathBuf),
    LeavesModules,
}

impl Place<'_> {
    /// Judge the files that `manifest`, the one of the copy, names.
    ///
    /// A file under a key that a reader opens has to be in the copy or in
    /// another installed module. Any other text of the manifest counts only when
    /// it leads to a symbolic link of this module: whether such a text is meant
    /// as a file is not known otherwise.
    #[implements("FR-019-AC-10", "FR-019-AC-11", "FR-019-AC-18")]
    pub(super) fn judge(&self, manifest: &Path) -> Result<NamedFiles, ModulesError> {
        let document = read_manifest(manifest)?;
        let folder = manifest.parent().unwrap_or(self.copy);
        let start = folder.strip_prefix(self.copy).map_or_else(
            |_| self.target.to_path_buf(),
            |nested| self.target.join(nested),
        );
        let mut named = NamedFiles::default();
        let files: BTreeSet<(&str, bool)> = read_files(&document).into_iter().collect();
        for &(text, may_leave) in &files {
            let parent = Component::ParentDir;
            if !may_leave && Path::new(text).components().any(|part| part == parent) {
                named.problems.push(format!(
                    "the manifest names `{text}`, but the file must be in the module: only a \
                     `frontmatter_schema_ref` can use `..`"
                ));
            } else {
                self.judge_read_file(&start, text, &mut named);
            }
        }
        let read: BTreeSet<&str> = files.into_iter().map(|(text, _)| text).collect();
        let mut texts = Vec::new();
        collect_texts(&document, &mut texts);
        let others: BTreeSet<&str> = texts.into_iter().filter(|t| !read.contains(t)).collect();
        for text in others {
            if let Err(Stop::Link(link)) = self.follow(&start, text)
                && link.starts_with(self.target)
            {
                named.refuse_link(text, &self.now(&link));
            }
        }
        Ok(named)
    }

    fn judge_read_file(&self, start: &Path, text: &str, named: &mut NamedFiles) {
        let leaves = || format!("the manifest names `{text}`, which leaves the modules folder");
        let file = match self.follow(start, text) {
            Ok(file) => file,
            Err(Stop::Link(link)) => return named.refuse_link(text, &self.now(&link)),
            Err(Stop::LeavesModules) => return named.problems.push(leaves()),
        };
        if file.starts_with(self.target) {
            let copied = self.now(&file);
            if !copied.is_file() {
                named.problems.push(format!(
                    "the manifest names `{text}`, but the module has no regular file {}",
                    copied.display()
                ));
            }
            return;
        }
        if let Some((peer, own)) = self.peer_of(&file) {
            if peer.copy.join(own).is_file() {
                named.neighbours.push(file);
            } else {
                let module = peer.target.file_name().unwrap_or_default();
                named.problems.push(format!(
                    "the manifest names `{text}`, a file that the new version of the module `{}` \
                     does not have",
                    module.display()
                ));
            }
            return;
        }
        let installed = self.installed.iter().any(|module| file.starts_with(module));
        if installed && file.is_file() {
            named.neighbours.push(file);
            return;
        }
        let neighbour = file
            .strip_prefix(self.modules)
            .ok()
            .and_then(|file| file.components().next());
        named.problems.push(neighbour.map_or_else(leaves, |module| {
            let module = module.as_os_str().display();
            format!(
                "the manifest names `{text}`, a file that no installed module has; first install \
                 the module `{module}`, in a version with this file, or name both sources in one \
                 command"
            )
        }));
    }

    /// Follow `text` from `start`, both in terms of the installed module.
    fn follow(&self, start: &Path, text: &str) -> Result<PathBuf, Stop> {
        let mut at = start.to_path_buf();
        for component in Path::new(text).components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    at.pop();
                }
                Component::Normal(name) => at.push(name),
                Component::RootDir | Component::Prefix(_) => return Err(Stop::LeavesModules),
            }
            if !at.starts_with(self.modules) {
                return Err(Stop::LeavesModules);
            }
            if self.is_link(&at) {
                return Err(Stop::Link(at));
            }
        }
        Ok(at)
    }

    fn is_link(&self, at: &Path) -> bool {
        if let Ok(own) = at.strip_prefix(self.target) {
            return self.links.contains(&own);
        }
        match self.peer_of(at) {
            Some((peer, own)) => peer.links.iter().any(|link| link == own),
            // The modules folder itself can be a link: that is up to its user.
            None => at != self.modules && at.is_symlink(),
        }
    }

    fn peer_of<'p>(&self, at: &'p Path) -> Option<(&Peer, &'p Path)> {
        self.peers
            .iter()
            .find_map(|peer| Some((peer, at.strip_prefix(&peer.target).ok()?)))
    }

    /// Where a file of the installed module is during the install.
    fn now(&self, at: &Path) -> PathBuf {
        if let Ok(own) = at.strip_prefix(self.target) {
            return self.copy.join(own);
        }
        self.peer_of(at)
            .map_or_else(|| at.to_path_buf(), |(peer, own)| peer.source.join(own))
    }
}

impl NamedFiles {
    fn refuse_link(&mut self, text: &str, link: &Path) {
        self.through_link = true;
        self.problems.push(format!(
            "the manifest names `{text}`, which leads to the symbolic link {}",
            link.display()
        ));
    }
}

/// The files under the keys that a reader of the module opens, each with whether
/// its key can name a file of another module.
pub(super) fn read_files(document: &Value) -> Vec<(&str, bool)> {
    let list = |key: &str| {
        document
            .get(key)
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
    };
    let sets = ["clause_sets", "crosswalk_sets"]
        .into_iter()
        .flat_map(list)
        .filter_map(Value::as_str)
        .map(|file| (file, false));
    let schemas = TYPE_SECTIONS.into_iter().flat_map(list).flat_map(|entry| {
        let schema_of = |key: &str| Some((entry.get(key)?.get("schema")?.as_str()?, false));
        let reference = entry.get("frontmatter_schema_ref").and_then(Value::as_str);
        [
            reference.map(|file| (file, true)),
            schema_of("data_schema"),
            schema_of("record_validation"),
        ]
        .into_iter()
        .flatten()
    });
    sets.chain(schemas).collect()
}

fn collect_texts<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => texts.push(text),
        Value::Sequence(items) => {
            for item in items {
                collect_texts(item, texts);
            }
        }
        Value::Mapping(entries) => {
            for (_, entry) in entries {
                collect_texts(entry, texts);
            }
        }
        Value::Tagged(tagged) => collect_texts(&tagged.value, texts),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "in a test, a panic IS the failure report; the production lints stand"
    )]
    use std::fs;

    use ix_trace_rs::trace;

    use super::*;

    /// Judge `manifest` for the module `mod`, whose copy is in `scratch`, beside
    /// the installed module `other`.
    fn judge(scratch: &Path, manifest: &str, links: &[&str]) -> NamedFiles {
        let copy = scratch.join("copy/mod");
        let modules = scratch.join("modules");
        fs::create_dir_all(&copy).expect("copy");
        fs::write(copy.join("present.yaml"), "").expect("file of the module");
        for module in ["other", "unrecorded"] {
            fs::create_dir_all(modules.join(module)).expect("installed module");
            fs::write(modules.join(module).join("shared.json"), "{}").expect("shared file");
        }
        fs::write(copy.join("manifest.yaml"), manifest).expect("manifest");
        let place = Place {
            copy: &copy,
            links: links.iter().map(Path::new).collect(),
            target: &modules.join("mod"),
            modules: &modules,
            installed: vec![modules.join("other"), modules.join("mod")],
            peers: &[],
        };
        place.judge(&copy.join("manifest.yaml")).expect("judged")
    }

    #[trace("FR-019-AC-10")]
    #[test]
    fn tc_2546_016_every_file_that_the_manifest_names_has_to_be_in_the_copy() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let named = judge(
            scratch.path(),
            "name: mod\n\
             description: a text that names no file\n\
             clause_sets: [rules.yaml, present.yaml]\n\
             crosswalk_sets: [rules-to-more.yaml, present.yaml]\n\
             artifact_types:\n\
             \x20 - name: a\n\
             \x20   frontmatter_schema_ref: ./schemas/a.json\n\
             \x20   record_validation: {schema: schemas/record.json}\n\
             \x20   examples: [examples/linked.md, examples/absent.md]\n\
             object_types:\n\
             \x20 - {name: o, data_schema: {schema: schemas/o.json}}\n\
             \x20 - {name: inline, data_schema: {type: object}}\n\
             \x20 - {name: own, data_schema: {schema: ./present.yaml}}\n\
             archetypes:\n\
             \x20 - {name: t, frontmatter_schema_ref: linked/deep/../t.json}\n",
            &["examples/linked.md", "linked", "unnamed.md"],
        );
        let expected = [
            "./schemas/a.json",
            "linked/deep/../t.json",
            "rules-to-more.yaml",
            "rules.yaml",
            "schemas/o.json",
            "schemas/record.json",
            "examples/linked.md",
        ];
        assert_eq!(named.problems.len(), expected.len(), "{named:?}");
        for (problem, text) in named.problems.iter().zip(expected) {
            let start = format!("the manifest names `{text}`, ");
            assert!(problem.starts_with(&start), "no {text}: {problem}");
        }
        assert!(named.through_link);
        assert_eq!(named.neighbours, [] as [PathBuf; 0]);
    }

    /// A manifest that names `file` under one key is refused, although the file
    /// is there.
    fn assert_stays_in_module(manifest_of: impl Fn(&str) -> String) {
        let scratch = tempfile::tempdir().expect("scratch directory");
        for file in ["../other/shared.json", "../mod/present.yaml"] {
            let manifest = format!("name: mod\n{}\n", manifest_of(file));
            let refused = judge(scratch.path(), &manifest, &[]);
            assert_eq!(refused.neighbours, [] as [PathBuf; 0], "{file}");
            assert_eq!(refused.problems.len(), 1, "{file}: {refused:?}");
            let problem = refused.problems.concat();
            for part in [
                format!("names `{file}`"),
                "must be in the module".to_owned(),
            ] {
                assert!(problem.contains(&part), "no {part}: {problem}");
            }
        }
    }

    #[trace("FR-019-AC-18")]
    #[test]
    fn tc_2546_023_a_data_schema_has_to_be_in_the_module() {
        assert_stays_in_module(|file| {
            format!("object_types:\n  - {{name: o, data_schema: {{schema: {file}}}}}")
        });
    }

    #[trace("FR-019-AC-18")]
    #[test]
    fn tc_2546_024_a_record_validation_schema_has_to_be_in_the_module() {
        assert_stays_in_module(|file| {
            format!("artifact_types:\n  - {{name: a, record_validation: {{schema: {file}}}}}")
        });
    }

    #[trace("FR-019-AC-18")]
    #[test]
    fn tc_2546_025_a_clause_set_has_to_be_in_the_module() {
        assert_stays_in_module(|file| format!("clause_sets: [{file}]"));
    }

    #[trace("FR-019-AC-18")]
    #[test]
    fn tc_2546_027_a_crosswalk_set_has_to_be_in_the_module() {
        assert_stays_in_module(|file| format!("crosswalk_sets: [{file}]"));
    }

    #[trace("FR-019-AC-11")]
    #[test]
    fn tc_2546_017_a_reference_that_leaves_the_module_is_judged_where_it_will_stand() {
        let scratch = tempfile::tempdir().expect("scratch directory");
        let judged = |reference: &str| {
            let manifest = format!(
                "name: mod\nartifact_types:\n  - {{name: a, frontmatter_schema_ref: {reference}}}\n"
            );
            judge(scratch.path(), &manifest, &[])
        };
        let shared = scratch.path().join("modules/other/shared.json");
        let accepted = judged("../other/shared.json");
        assert_eq!(accepted.neighbours, [shared]);
        assert_eq!(accepted.problems, [] as [String; 0]);

        let install_first = |module: &str| format!("first install the module `{module}`");
        for (reference, reason) in [
            ("../other/absent.json", install_first("other")),
            ("../absent/shared.json", install_first("absent")),
            ("../unrecorded/shared.json", install_first("unrecorded")),
            ("..", "leaves the modules folder".to_owned()),
            (
                "../../modules/other/shared.json",
                "leaves the modules folder".to_owned(),
            ),
            (
                "/modules/other/shared.json",
                "leaves the modules folder".to_owned(),
            ),
        ] {
            let refused = judged(reference);
            assert_eq!(refused.neighbours, [] as [PathBuf; 0], "{reference}");
            assert_eq!(refused.problems.len(), 1, "{refused:?}");
            let problem = refused.problems.concat();
            for part in [format!("names `{reference}`"), reason] {
                assert!(problem.contains(&part), "no {part}: {problem}");
            }
        }
    }
}
