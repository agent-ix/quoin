// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! References between installed modules, through the shipped binary (FR-019).

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use ix_trace_rs::trace;

use crate::pack_support::{quoin, scratch, snapshot, text, write_module};

/// A scratch directory with an IX home and module sources.
struct Site {
    scratch: tempfile::TempDir,
}

impl Site {
    fn new() -> Self {
        Self { scratch: scratch() }
    }

    fn home(&self) -> PathBuf {
        self.scratch.path().join("ix-home")
    }

    fn store(&self) -> PathBuf {
        self.home().join("filament")
    }

    fn run(&self, arguments: &[&str]) -> Output {
        quoin(&self.home(), self.scratch.path(), arguments, &[])
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert!(output.status.success(), "{arguments:?}: {}", text(&output));
        text(&output)
    }

    /// Run a command that is refused: it has to say every one of `parts` and
    /// leave the registry and the modules as they were.
    fn refused(&self, arguments: &[&str], parts: &[&str]) {
        let before = snapshot(&self.store());
        let output = self.run(arguments);
        let said = text(&output);
        assert!(!output.status.success(), "{arguments:?}: {said}");
        for part in parts {
            assert!(said.contains(part), "no {part}: {said}");
        }
        assert!(!said.contains(".quoin-install"), "{said}");
        assert_eq!(snapshot(&self.store()), before);
    }

    /// Write the source of module `name` with the files `schemas/<own>.json`,
    /// that refers to each `<module>/<schema>` of `refers`, and return its
    /// install argument.
    fn source(&self, dir: &str, name: &str, own: &[&str], refers: &[&str]) -> String {
        let root = self.scratch.path().join(dir).join(name);
        fs::create_dir_all(root.join("schemas")).expect("module source");
        for schema in own {
            fs::write(
                root.join("schemas").join(format!("{schema}.json")),
                r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object"}"#,
            )
            .expect("schema");
        }
        let mut manifest = format!("name: {name}\nversion: 0.1.0\n");
        if !refers.is_empty() {
            manifest.push_str("artifact_types:\n");
        }
        for (index, reference) in refers.iter().enumerate() {
            let (module, schema) = reference.split_once('/').expect("module/schema");
            writeln!(
                manifest,
                "  - {{name: {name}-{index}, frontmatter_schema_ref: ../{module}/schemas/{schema}.json}}"
            )
            .expect("manifest text");
        }
        fs::write(root.join("manifest.yaml"), manifest).expect("manifest");
        format!("path:{}", root.display())
    }

    /// Write the source of module `name` that declares the semantic package
    /// `agent-ix/<package>` and imports each `agent-ix/<package>` of `imports`,
    /// and return its install argument.
    fn package(
        &self,
        dir: &str,
        name: &str,
        package: &str,
        version: &str,
        imports: &[(&str, &str)],
    ) -> String {
        let root = self.scratch.path().join(dir).join(name);
        fs::create_dir_all(&root).expect("module source");
        let mut manifest = format!(
            "manifest_version: 1.0.0\nname: {name}\nversion: {version}\nobject_types:\n\
             - name: entity\n  data_schema:\n    type: object\nsemantic:\n  \
             contract_version: 1.0.0\n  package: agent-ix/{package}\n  exports: [entity]\n  \
             targets: [json-schema]\n"
        );
        if !imports.is_empty() {
            manifest.push_str("  imports:\n");
        }
        for (package, version) in imports {
            writeln!(manifest, "    agent-ix/{package}: {version}").expect("manifest text");
        }
        fs::write(root.join("manifest.yaml"), manifest).expect("manifest");
        format!("path:{}", root.display())
    }

    fn installed(&self, module: &str) -> bool {
        self.store().join("modules").join(module).is_dir()
    }
}

#[trace("FR-019-AC-12")]
#[test]
fn module_remove_names_the_modules_that_refer_to_it() {
    let site = Site::new();
    let base = site.source("src", "base", &["shared"], &[]);
    let referring = site.source("src", "referring", &[], &["base/shared"]);
    site.ok(&["module", "install", &base]);
    site.ok(&["module", "install", &referring]);

    let parts = [
        "QM037_MODULE_REFERENCED",
        "`referring`",
        "`../base/schemas/shared.json`",
    ];
    site.refused(&["module", "remove", "base"], &parts);
    // A name that is not installed stops the whole command.
    site.refused(
        &["module", "remove", "referring", "base", "absent"],
        &["QM019_MODULE_NOT_INSTALLED", "absent"],
    );

    site.ok(&["module", "remove", "base", "referring"]);
    assert!(!site.installed("base") && !site.installed("referring"));
}

#[trace("FR-019-AC-13")]
#[test]
fn module_install_names_the_references_that_an_update_breaks() {
    let site = Site::new();
    let base = site.source("v1", "base", &["shared", "other"], &[]);
    let referring = site.source("src", "referring", &[], &["base/shared"]);
    site.ok(&["module", "install", &base]);
    site.ok(&["module", "install", &referring]);

    let without = site.source("v2", "base", &["other"], &[]);
    let parts = [
        "QM037_MODULE_REFERENCED",
        "`referring`",
        "`../base/schemas/shared.json`",
        "the installed copy was left untouched",
    ];
    site.refused(&["module", "install", &without], &parts);

    let keeping = site.source("v3", "base", &["shared"], &[]);
    site.ok(&["module", "install", &keeping]);
    // The referring module and the new version that it needs go together.
    let moved = site.source("v4", "base", &["moved"], &[]);
    let follower = site.source("v4", "referring", &[], &["base/moved"]);
    site.ok(&["module", "install", &moved, &follower]);
}

#[trace("FR-019-AC-14")]
#[test]
fn two_modules_that_refer_to_each_other_install_in_one_command() {
    let site = Site::new();
    let left = site.source("src", "left", &["own"], &["right/own"]);
    let right = site.source("src", "right", &["own"], &["left/own"]);
    site.refused(
        &["module", "install", &left],
        &["first install the module `right`"],
    );
    let lacking = site.source("lacking", "right", &[], &["left/own"]);
    site.refused(
        &["module", "install", &left, &lacking],
        &["`../right/schemas/own.json`", "nothing was installed"],
    );
    site.refused(&["module", "install", &left, &left], &["left", "twice"]);

    site.ok(&["module", "install", &left, &right]);
    let listed = site.ok(&["module", "list"]);
    assert!(
        listed.contains("left") && listed.contains("right"),
        "{listed}"
    );
    assert!(!listed.contains("QM038"), "{listed}");
    // An update of both: the second is refused, so the first is not put in place.
    let newer = site.source("newer", "left", &["own", "more"], &["right/own"]);
    let broken = site.source("newer", "right", &["own"], &["left/absent"]);
    site.refused(&["module", "install", &newer, &broken], &["absent.json"]);

    site.refused(&["module", "remove", "left"], &["`right`"]);
    site.ok(&["module", "remove", "left", "right"]);
}

/// The other module is there whole while the copy is judged, and its own faults
/// are not those of the copy.
#[trace("FR-019-AC-17", "FR-019-AC-14")]
#[test]
fn a_referenced_schema_is_read_with_the_other_files_of_its_module() {
    let site = Site::new();
    let base = site.source("src", "base", &["shared"], &[]);
    let root = site.scratch.path().join("src/base");
    let id = "https://example.invalid/base/schemas";
    fs::write(root.join("schemas/row.json"), r#"{"type":"string"}"#).expect("second file");
    let shared = format!(
        r#"{{"$id":"{id}/shared.json","type":"object","properties":{{"row":{{"$ref":"{id}/row.json"}}}}}}"#
    );
    fs::write(root.join("schemas/shared.json"), shared).expect("schema");
    fs::write(
        root.join("manifest.yaml"),
        "name: base\nversion: 0.1.0\nartifact_types:\n  - {name: old, template_ref: old.md}\n",
    )
    .expect("manifest");
    let plain = site.source("src", "plain", &[], &["base/shared"]);
    let clauses = site.source("src", "clauses", &[], &["base/shared"]);
    let with_sets = write_module(&site.scratch.path().join("sets"), "clauses", "original");
    let root = site.scratch.path().join("src/clauses");
    fs::copy(with_sets.join("rules.yaml"), root.join("rules.yaml")).expect("clause set");
    let manifest = fs::read_to_string(root.join("manifest.yaml")).expect("manifest");
    fs::write(
        root.join("manifest.yaml"),
        format!("{manifest}clause_sets: [rules.yaml]\n"),
    )
    .expect("manifest");

    // The other module is the new version of the same command, then the installed one.
    site.ok(&["module", "install", &clauses, &base]);
    for module in [&plain, &clauses] {
        site.ok(&["module", "install", module]);
    }
    let listed = site.ok(&["module", "list"]);
    assert_eq!(listed.matches("\"pack\": false").count(), 3, "{listed}");

    // Without the second file the schema does not load, and the message is about
    // the source.
    fs::remove_file(site.store().join("modules/base/schemas/row.json")).expect("removed");
    site.refused(
        &["module", "install", &clauses],
        &["QM026_PACK_LOAD_FAILED", "row.json"],
    );
    // The same for a module whose only set is a crosswalk set.
    let mapping = site.source("map", "mapping", &[], &["base/shared"]);
    let root = site.scratch.path().join("map/mapping");
    site.ok(&["module", "install", &mapping]);
    fs::write(
        root.join("map.yaml"),
        "schemaVersion: crosswalk-set-v1\nauthority: example.invalid\nid: map\n\
         title: Synthetic mapping\nversion: \"1\"\n\
         rights: {structure: original, text: original}\n\
         provenance: {method: Written by hand}\n\
         from: {authority: example.invalid, id: rules, version: \"2\"}\n\
         to: {authority: example.invalid, id: others, version: \"1\"}\nrows: []\n",
    )
    .expect("crosswalk set");
    let manifest = fs::read_to_string(root.join("manifest.yaml")).expect("manifest");
    fs::write(
        root.join("manifest.yaml"),
        format!("{manifest}crosswalk_sets: [map.yaml]\n"),
    )
    .expect("manifest");
    site.refused(
        &["module", "install", &mapping],
        &["QM026_PACK_LOAD_FAILED", "row.json"],
    );
}

#[trace("FR-070-AC-6", "FR-019-AC-14")]
#[test]
fn two_modules_of_one_command_may_not_declare_one_package() {
    let site = Site::new();
    let alpha = site.package("src", "alpha", "shared", "0.1.0", &[]);
    let beta = site.package("src", "beta", "shared", "0.1.0", &[]);
    let parts = ["semantic.duplicate-package", "alpha", "beta"];
    site.refused(&["module", "install", &alpha, &beta], &parts);
    site.refused(&["module", "install", &beta, &alpha], &parts);
    assert!(!site.installed("alpha") && !site.installed("beta"));
}

#[trace("FR-075-AC-3", "FR-019-AC-14")]
#[test]
fn a_provider_and_its_importer_install_and_update_in_one_command() {
    for importer_first in [false, true] {
        let site = Site::new();
        let pair = |dir: &str, version: &str, imported: &str| {
            let provider = site.package(dir, "provider", "provider", version, &[]);
            let imports = [("provider", imported)];
            let importer = site.package(dir, "importer", "importer", version, &imports);
            if importer_first {
                [importer, provider]
            } else {
                [provider, importer]
            }
        };
        let install = |sources: &[String; 2]| {
            site.ok(&["module", "install", &sources[0], &sources[1]]);
        };
        install(&pair("v1", "0.1.0", "0.1.0"));
        install(&pair("v2", "0.2.0", "0.2.0"));
        // The installed provider does not count for one that the command replaces.
        let stale = pair("v3", "0.3.0", "0.2.0");
        site.refused(
            &["module", "install", &stale[0], &stale[1]],
            &["semantic.import-unresolved"],
        );
    }
}

#[trace("FR-075-AC-3", "FR-019-AC-14")]
#[test]
fn an_import_cycle_between_the_modules_of_one_command_is_refused() {
    let site = Site::new();
    let left = site.package("src", "left", "left", "0.1.0", &[("right", "0.1.0")]);
    let right = site.package("src", "right", "right", "0.1.0", &[("left", "0.1.0")]);
    site.refused(
        &["module", "install", &left, &right],
        &["semantic.import-cycle"],
    );
}

#[cfg(unix)]
#[trace("FR-019-AC-16")]
#[test]
fn a_removal_that_fails_on_one_module_keeps_every_module() {
    use std::os::unix::fs::PermissionsExt;

    let site = Site::new();
    let first = site.source("src", "first", &["own"], &[]);
    let second = site.source("src", "second", &["own"], &[]);
    site.ok(&["module", "install", &first, &second]);
    let locked = site.store().join("modules/second");
    let mode = |mode| {
        fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).expect("permissions");
    };
    mode(0o500);
    site.refused(
        &["module", "remove", "first", "second"],
        &["QM018_MATERIALIZE_FAILED", "second"],
    );
    mode(0o700);
    site.ok(&["module", "remove", "first", "second"]);
    assert!(!site.installed("first") && !site.installed("second"));
}

#[trace("FR-019-AC-15")]
#[test]
fn a_reference_whose_file_is_gone_is_named_by_module_list_and_catalog_list() {
    let site = Site::new();
    // `catalog list` installs the default modules that are not there, so the
    // home starts from the fixture that has a record for each of them.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/retained-catalog");
    copy_tree(&fixture.join("ix-home"), &site.home());
    let base = site.source("src", "base", &["shared"], &[]);
    let referring = site.source("src", "referring", &[], &["base/shared"]);
    site.ok(&["module", "install", &base]);
    site.ok(&["module", "install", &referring]);
    fs::remove_file(site.store().join("modules/base/schemas/shared.json")).expect("removed");

    for command in [["module", "list"], ["catalog", "list"]] {
        let said = site.ok(&command);
        for part in [
            "QM038_MODULE_REFERENCE_MISSING",
            "`referring`",
            "`../base/schemas/shared.json`",
        ] {
            assert!(said.contains(part), "{command:?}: no {part}: {said}");
        }
    }
}

/// The words of the one install that `doctor` printed, as a shell reads them,
/// and what the diagnostic says after it. Each of the `count` diagnostics of a
/// module that cannot be read names the same command.
#[cfg(unix)]
fn printed_install(output: &Output, count: usize) -> (Vec<String>, String) {
    let said = text(output);
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stderr).expect(&said);
    let after: Vec<&str> = diagnostics
        .iter()
        .filter_map(|diagnostic| diagnostic["message"].as_str())
        .filter(|message| message.contains("cannot be read as a module"))
        .map(|message| message.split_once("; run `quoin ").expect(message).1)
        .collect();
    assert_eq!(after.len(), count, "{said}");
    let first = after.first().expect("a diagnostic");
    assert!(after.iter().all(|rest| rest == first), "{said}");
    let (command, rest) = first.split_once('`').expect("end of the command");
    let words = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("printf '%s\\n' {command}"))
        .output()
        .expect("a shell");
    assert!(words.status.success(), "{command}");
    let words = String::from_utf8(words.stdout).expect("UTF-8");
    (words.lines().map(str::to_owned).collect(), rest.to_owned())
}

#[cfg(unix)]
impl Site {
    /// Run `doctor` and then the install that it prints, both from a folder that
    /// is not the one of the installs, and check that no module is left damaged.
    fn repair(&self, unreadable: usize) {
        let elsewhere = self.scratch.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("directory");
        let doctor = || quoin(&self.home(), &elsewhere, &["module", "doctor"], &[]);
        let (words, _) = printed_install(&doctor(), unreadable);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let output = quoin(&self.home(), &elsewhere, &words, &[]);
        assert!(output.status.success(), "{words:?}: {}", text(&output));
        let after = text(&doctor());
        assert!(!after.contains("cannot be read as a module"), "{after}");
        assert!(!after.contains("holds no manifest.yaml"), "{after}");
    }

    fn damage(&self, module: &str) {
        let manifest = self
            .store()
            .join("modules")
            .join(module)
            .join("manifest.yaml");
        fs::write(manifest, "name: [\n").expect("damaged");
    }
}

#[cfg(unix)]
#[trace("FR-212-AC-13")]
#[test]
fn one_printed_install_repairs_every_damaged_semantic_module_from_any_folder() {
    let site = Site::new();
    site.package("src", "alpha", "alpha", "0.1.0", &[]);
    let quoted = site.package("it's here", "beta", "beta", "0.1.0", &[]);
    let gone = site.package("src", "gamma", "gamma", "0.1.0", &[]);
    site.ok(&["module", "install", "path:src/alpha", &quoted, &gone]);
    site.damage("alpha");
    site.damage("beta");
    fs::remove_dir_all(site.store().join("modules/gamma")).expect("removed");

    site.repair(2);
    assert!(site.installed("gamma"));
}

#[cfg(unix)]
#[trace("FR-212-AC-13")]
#[test]
fn one_printed_install_repairs_two_modules_that_refer_to_each_other() {
    let site = Site::new();
    let left = site.source("src", "left", &["own"], &["right/own"]);
    let right = site.source("src", "right", &["own"], &["left/own"]);
    site.ok(&["module", "install", &left, &right]);
    site.damage("left");
    site.damage("right");

    site.repair(2);
}

#[cfg(unix)]
#[trace("FR-212-AC-13")]
#[test]
fn the_printed_install_has_the_pinned_source_of_a_default_module_beside_the_others() {
    let site = Site::new();
    let default = "spec-artifacts-process";
    let own = site.source("my own", "own", &[], &[]);
    for source in [
        site.source("src", default, &[], &[]),
        own.clone(),
        site.source("lost", "lost", &[], &[]),
    ] {
        site.ok(&["module", "install", &source]);
    }
    fs::remove_dir_all(site.scratch.path().join("lost")).expect("removed");
    for module in [default, "own", "lost"] {
        site.damage(module);
    }

    let output = site.run(&["module", "doctor"]);
    let said = text(&output);
    let (words, rest) = printed_install(&output, 3);
    let manifest = include_str!("../../../../../default-modules.yaml");
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(manifest).expect("manifest");
    let pinned = manifest
        .enabled_entries()
        .find(|entry| entry.name.as_str() == default)
        .and_then(|entry| entry.source.install_arg())
        .expect("a pinned source");
    let home = site.home().display().to_string();
    assert_eq!(
        words,
        ["module", "install", &pinned, &own, "--config-root", &home]
    );
    assert!(
        rest.starts_with(" with the source of lost added to it"),
        "{rest}"
    );
    assert!(!said.contains("quoin module remove"), "{said}");
}

#[cfg(unix)]
#[trace("FR-212-AC-13")]
#[test]
fn the_diagnostic_says_to_add_the_sources_of_absent_modules_that_a_damaged_one_imports() {
    let site = Site::new();
    let default = "spec-objects-business";
    let business = site.package("src", default, "business", "0.1.0", &[]);
    let provider = site.package("src", "provider", "provider", "0.1.0", &[]);
    let imports = [("business", "0.1.0"), ("provider", "0.1.0")];
    let own = site.package("src", "own", "own", "0.1.0", &imports);
    site.ok(&["module", "install", &business, &provider, &own]);
    site.ok(&["module", "remove", default, "provider"]);
    site.damage("own");

    let (mut words, rest) = printed_install(&site.run(&["module", "doctor"]), 1);
    let manifest = include_str!("../../../../../default-modules.yaml");
    let manifest = quoin_modules::MarketplaceManifest::from_yaml(manifest).expect("manifest");
    let pinned = manifest
        .enabled_entries()
        .find(|entry| entry.name.as_str() == default)
        .and_then(|entry| entry.source.install_arg())
        .expect("a pinned source");
    for part in [
        "add to that command the source of each module that is not installed",
        &pinned,
    ] {
        assert!(rest.contains(part), "no {part}: {rest}");
    }
    // The pinned source needs the network, so the local stand-in is added.
    words.extend([business, provider]);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    site.ok(&words);
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("directory");
    for entry in fs::read_dir(from).expect("fixture directory") {
        let entry = entry.expect("fixture entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("fixture file");
        }
    }
}
