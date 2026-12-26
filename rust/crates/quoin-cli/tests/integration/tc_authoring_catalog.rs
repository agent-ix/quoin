// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Module-root discovery, the catalog commands, the `write` authoring pack and
//! the config root, through the shipped binary.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test assertions deliberately panic to report a failed command contract"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ix_trace_rs::trace;
use quoin_modules::{InstalledModule, MarketplaceManifest, ModuleRegistry, Source};
use serde_json::{Value, json};

const DEFAULT_MODULES: &str = include_str!("../../../../../default-modules.yaml");

/// A hermetic home whose default modules are already installed at their pins,
/// so `catalog` and `write` reconcile without any git work.
struct Home {
    scratch: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let home = Self {
            scratch: tempfile::tempdir().expect("scratch directory is created"),
        };
        install_defaults(&home.ix_home());
        home
    }

    fn ix_home(&self) -> PathBuf {
        self.scratch.path().join("ix-home")
    }

    /// Write one module under the scratch directory and return its root.
    fn module(&self, dir: &str, manifest: &str) -> PathBuf {
        let root = self.scratch.path().join(dir);
        fs::create_dir_all(&root).expect("module root is created");
        fs::write(root.join("manifest.yaml"), manifest).expect("manifest writes");
        root
    }

    fn command(&self, modules: &str, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin"));
        command
            .args(args)
            .current_dir(self.scratch.path())
            .env("HOME", self.scratch.path())
            .env("IX_HOME", self.ix_home())
            .env("XDG_CONFIG_HOME", self.scratch.path().join("xdg"))
            .env("QUOIN_MODULE_PATHS", modules)
            .env_remove("IX_CONFIG_ROOT")
            .env_remove("QUOIN_ORG")
            .env_remove("QUOIN_SEMANTIC_ROOT");
        command
    }

    fn run(&self, modules: &str, args: &[&str]) -> Output {
        self.command(modules, args)
            .output()
            .expect("the quoin binary runs")
    }

    fn stdout(&self, modules: &str, args: &[&str]) -> String {
        let output = self.run(modules, args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            text(&output.stderr)
        );
        text(&output.stdout)
    }

    fn json(&self, modules: &str, args: &[&str]) -> Value {
        serde_json::from_str(&self.stdout(modules, args)).expect("command emits JSON")
    }
}

fn install_defaults(ix_home: &Path) {
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).expect("default manifest");
    let mut plugins = Vec::new();
    for entry in manifest.enabled_entries() {
        let target = ix_home.join("filament/modules").join(entry.name.as_str());
        fs::create_dir_all(&target).expect("module target is materialized");
        fs::write(
            target.join("manifest.yaml"),
            format!("name: {}\nversion: 0.0.0\n", entry.name.as_str()),
        )
        .expect("module fixture manifest is written");
        fs::write(target.join(".quoin-materialize-complete"), "").expect("marker writes");
        plugins.push(InstalledModule {
            name: entry.name.clone(),
            source: entry.source.clone(),
            r#ref: entry.source.requested_ref().map(str::to_owned),
            resolved_path: target.display().to_string(),
            target_path: target.display().to_string(),
            installed_at: "2026-01-01T00:00:00Z".to_owned(),
        });
    }
    ModuleRegistry {
        schema_version: 1,
        plugins,
    }
    .write(&ix_home.join("filament/registry.json"))
    .expect("module registry is written");
}

fn default_names() -> Vec<String> {
    let mut names = MarketplaceManifest::from_yaml(DEFAULT_MODULES)
        .expect("default manifest")
        .enabled_entries()
        .map(|entry| entry.name.as_str().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("output is UTF-8")
}

fn path_list(roots: &[&Path]) -> String {
    std::env::join_paths(roots)
        .expect("module roots form a path list")
        .into_string()
        .expect("module roots are UTF-8")
}

fn names(items: &Value) -> Vec<&str> {
    items
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item["name"].as_str().expect("a name"))
        .collect()
}

fn module_named<'a>(catalog: &'a Value, name: &str) -> &'a Value {
    catalog["modules"]
        .as_array()
        .expect("modules")
        .iter()
        .find(|module| module["name"] == name)
        .unwrap_or_else(|| panic!("module {name} is listed: {catalog}"))
}

#[trace("FR-006-AC-1", "FR-006-AC-2", "FR-006-AC-3", "FR-006-AC-4")]
#[test]
fn module_roots_resolve_directly_or_one_level_down_and_others_are_skipped() {
    let home = Home::new();
    let direct = home.module("direct", "name: direct\n");
    let nested = home.module("outer/inner", "name: nested\n");
    // A candidate holding one child without a manifest beside one with it.
    let mixed = home.scratch.path().join("mixed");
    fs::create_dir_all(mixed.join("a-no-manifest")).expect("manifest-less child");
    home.module("mixed/b-module", "name: mixed-child\n");
    let empty = home.scratch.path().join("empty");
    fs::create_dir_all(&empty).expect("empty candidate");
    let file = home.scratch.path().join("a-file");
    fs::write(&file, "not a directory").expect("file candidate");
    let missing = home.scratch.path().join("missing");

    let modules = path_list(&[
        &missing,
        &empty,
        &file,
        &direct,
        nested.parent().expect("outer directory"),
        &mixed,
    ]);
    let catalog = home.json(&modules, &["catalog", "list", "--json"]);

    assert_eq!(
        module_named(&catalog, "direct")["root"],
        json!(direct.to_string_lossy())
    );
    assert_eq!(
        module_named(&catalog, "nested")["root"],
        json!(nested.to_string_lossy())
    );
    assert_eq!(
        module_named(&catalog, "mixed-child")["root"],
        json!(mixed.join("b-module").to_string_lossy())
    );
    assert_eq!(
        catalog["modules"].as_array().map(Vec::len),
        Some(3 + default_names().len()),
        "the missing, empty and file candidates contribute nothing: {catalog}"
    );
}

#[trace("FR-007-AC-1", "FR-007-AC-2")]
#[test]
fn env_module_roots_come_first_and_empty_entries_are_dropped() {
    let home = Home::new();
    // An empty entry would resolve to the working directory if it were kept.
    fs::write(
        home.scratch.path().join("manifest.yaml"),
        "name: from-working-directory\n",
    )
    .expect("working-directory manifest writes");
    let env = home.module("env-module", "name: from-env\n");
    let modules = format!(":{}::", env.display());

    let catalog = home.json(&modules, &["catalog", "list", "--json"]);
    let listed = names(&catalog["modules"]);

    assert_eq!(listed.first(), Some(&"from-env"), "{listed:?}");
    assert!(!listed.contains(&"from-working-directory"), "{listed:?}");
    let mut installed = listed[1..].to_vec();
    installed.sort_unstable();
    assert_eq!(installed, default_names());
}

#[trace("FR-008-AC-2")]
#[test]
fn a_repeated_module_name_is_loaded_once() {
    let home = Home::new();
    let first = home.module("first", "name: dup\nartifact_types: [{name: Kept}]\n");
    let second = home.module("second", "name: dup\nartifact_types: [{name: Dropped}]\n");

    let catalog = home.json(
        &path_list(&[&first, &second]),
        &["catalog", "list", "--json"],
    );
    let listed = names(&catalog["modules"]);

    assert_eq!(listed.iter().filter(|name| **name == "dup").count(), 1);
    assert_eq!(names(&catalog["entries"]), ["Kept"]);
}

/// Twenty installed modules declare one name. They are created in ascending
/// directory order, so a newest-first listing would keep the last one.
#[trace("FR-007-AC-4")]
#[test]
fn of_installed_modules_with_one_name_the_first_by_directory_name_wins() {
    let home = Home::new();
    for index in 0..20 {
        let root = home
            .ix_home()
            .join(format!("filament/modules/dup-{index:02}"));
        fs::create_dir_all(&root).expect("installed module root");
        fs::write(
            root.join("manifest.yaml"),
            format!("name: dup\nartifact_types: [{{name: From{index:02}}}]\n"),
        )
        .expect("manifest writes");
    }

    let catalog = home.json("", &["catalog", "list", "--json"]);

    assert_eq!(names(&catalog["entries"]), ["From00"]);
}

#[trace("FR-009-AC-1", "FR-009-AC-2", "FR-009-AC-3", "FR-009-AC-4")]
#[test]
fn manifest_fields_resolve_with_fallbacks_and_malformed_entries_are_ignored() {
    let home = Home::new();
    let unnamed = home.module(
        "basename-module",
        "artifact_types:\n  - name: WithSchema\n    frontmatter_schema_ref: schemas/a.json\n  - name: NoSchema\n  - just-a-string\n  - {frontmatter_schema_ref: nameless.json}\n  - 7\nobject_types: not-a-list\n",
    );
    fs::create_dir_all(unnamed.join("templates")).expect("templates");
    fs::write(unnamed.join("templates/withschema.md"), "# a\n").expect("lowercase template");
    let versioned = home.module("versioned", "name: versioned\nversion: 2.1.0\n");

    let catalog = home.json(
        &path_list(&[&unnamed, &versioned]),
        &["catalog", "list", "--json"],
    );

    let basename = module_named(&catalog, "basename-module");
    assert!(basename.get("version").is_none(), "{basename}");
    assert_eq!(module_named(&catalog, "versioned")["version"], "2.1.0");
    assert_eq!(names(&catalog["entries"]), ["WithSchema", "NoSchema"]);
    let with_schema = &catalog["entries"][0];
    assert_eq!(
        with_schema["schemaPath"],
        json!(unnamed.join("schemas/a.json").to_string_lossy())
    );
    assert_eq!(
        with_schema["templatePath"],
        json!(unnamed.join("templates/withschema.md").to_string_lossy())
    );
    let no_schema = &catalog["entries"][1];
    assert!(no_schema.get("schemaPath").is_none(), "{no_schema}");
    assert!(no_schema.get("templatePath").is_none(), "{no_schema}");
}

#[trace("FR-009-AC-5")]
#[test]
fn only_the_types_own_casing_or_lowercase_names_a_template() {
    let home = Home::new();
    let module = home.module(
        "casing",
        "name: casing\nartifact_types: [{name: MixedCase}, {name: Other}]\n",
    );
    fs::create_dir_all(module.join("templates")).expect("templates");
    fs::write(module.join("templates/MixedCase.md"), "# a\n").expect("exact template");
    fs::write(module.join("templates/OTHER.md"), "# b\n").expect("other casing");

    let catalog = home.json(&path_list(&[&module]), &["catalog", "list", "--json"]);

    assert_eq!(
        catalog["entries"][0]["templatePath"],
        json!(module.join("templates/MixedCase.md").to_string_lossy())
    );
    let other = &catalog["entries"][1];
    assert!(other.get("templatePath").is_none(), "{other}");
}

/// Module releases before PLAT-3108 ship `skeletons/`.
#[trace("FR-009-AC-6")]
#[test]
fn a_template_in_the_old_folder_resolves_after_the_new_folder() {
    let home = Home::new();
    let module = home.module(
        "folders",
        "name: folders\nartifact_types: [{name: Moved}, {name: Old}]\n",
    );
    for file in [
        "templates/moved.md",
        "skeletons/Moved.md",
        "skeletons/old.md",
    ] {
        let path = module.join(file);
        fs::create_dir_all(path.parent().expect("folder")).expect("folder is created");
        fs::write(path, "# a\n").expect("template writes");
    }

    let catalog = home.json(&path_list(&[&module]), &["catalog", "list", "--json"]);

    for (entry, file) in ["templates/moved.md", "skeletons/old.md"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            catalog["entries"][entry]["templatePath"],
            json!(module.join(file).to_string_lossy())
        );
    }
}

#[trace("FR-010-AC-1", "FR-010-AC-2", "FR-011-AC-3", "FR-011-AC-4")]
#[test]
fn catalog_show_resolves_any_case_and_refuses_an_absent_type() {
    let home = Home::new();
    let module = home.module(
        "types",
        "name: types\nartifact_types: [{name: FR}]\nobject_types: [{name: domain}]\n",
    );
    let modules = path_list(&[&module]);

    let upper = home.json(&modules, &["catalog", "show", "FR", "--json"]);
    let lower = home.json(&modules, &["catalog", "show", "fr", "--json"]);
    assert_eq!(upper, lower);
    assert_eq!(upper["name"], "FR");
    assert_eq!(upper["kind"], "artifact");
    let object = home.json(&modules, &["catalog", "show", "DOMAIN", "--json"]);
    assert_eq!(object["name"], "domain");
    assert_eq!(object["kind"], "object");

    assert_eq!(
        home.stdout(&modules, &["catalog", "show", "FR"]),
        format!("artifact FR from types\n{}\n", module.display())
    );

    let unknown = home.run(&modules, &["catalog", "show", "nonesuch"]);
    assert!(!unknown.status.success());
    assert!(
        text(&unknown.stderr).contains("catalog type not found: nonesuch"),
        "{}",
        text(&unknown.stderr)
    );
    let omitted = home.run(&modules, &["catalog", "show"]);
    assert!(!omitted.status.success());
    assert_eq!(text(&omitted.stdout), "");
}

#[trace("FR-011-AC-1", "FR-011-AC-2")]
#[test]
fn catalog_list_prints_one_line_per_module_and_is_the_default() {
    let home = Home::new();
    let versioned = home.module("versioned", "name: versioned\nversion: 1.2.3\n");
    let unversioned = home.module("unversioned", "name: unversioned\n");
    let modules = path_list(&[&versioned, &unversioned]);

    let listed = home.stdout(&modules, &["catalog", "list"]);
    let lines = listed.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 2 + default_names().len(), "{listed}");
    assert_eq!(lines[0], format!("versioned@1.2.3 {}", versioned.display()));
    assert_eq!(
        lines[1],
        format!("unversioned@unknown {}", unversioned.display())
    );

    assert_eq!(home.stdout(&modules, &["catalog"]), listed);
    let json = home.json(&modules, &["catalog", "--json"]);
    assert_eq!(json, home.json(&modules, &["catalog", "list", "--json"]));
    for key in ["modules", "entries", "duplicates"] {
        assert!(json[key].is_array(), "{key} is part of the whole catalog");
    }
}

#[trace("FR-012-AC-1", "FR-012-AC-4")]
#[test]
fn catalog_validate_refuses_a_duplicate_type_with_sorted_declaring_modules() {
    let home = Home::new();
    let zeta = home.module("zeta", "name: zeta\nartifact_types: [{name: FR}]\n");
    let alpha = home.module("alpha", "name: alpha\nartifact_types: [{name: FR}]\n");
    let modules = path_list(&[&zeta, &alpha]);

    for args in [
        &["catalog", "validate"][..],
        &["catalog", "validate", "--json"],
    ] {
        let output = home.run(&modules, args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let report: Value = serde_json::from_slice(&output.stderr)
            .unwrap_or_else(|error| panic!("{error}: {}", text(&output.stderr)));
        assert_eq!(report["ok"], false);
        assert_eq!(
            report["duplicates"],
            json!([{"kind": "artifact", "name": "FR", "modules": ["alpha", "zeta"]}])
        );
    }
}

#[trace("FR-012-AC-2", "FR-012-AC-3")]
#[test]
fn catalog_validate_reports_the_module_count_of_a_clean_catalog() {
    let home = Home::new();
    let one = home.module("one", "name: one\nartifact_types: [{name: FR}]\n");
    let modules = path_list(&[&one]);
    let count = 1 + default_names().len();

    assert_eq!(
        home.stdout(&modules, &["catalog", "validate"]),
        format!("catalog ok ({count})\n")
    );
    assert_eq!(
        home.json(&modules, &["catalog", "validate", "--json"]),
        json!({"ok": true, "duplicates": [], "modules": count})
    );
}

/// A repository directory and a module declaring a full, a bare and an object
/// type, for the `write` tests.
fn write_fixture(home: &Home) -> (PathBuf, PathBuf, String) {
    let repo = home.scratch.path().join("repo");
    fs::create_dir_all(&repo).expect("repository directory");
    let module = home.module(
        "authoring",
        "name: authoring\nartifact_types:\n  - name: Zulu\n    frontmatter_schema_ref: schemas/zulu.json\n  - name: Bare\nobject_types: [{name: alpha}]\n",
    );
    fs::create_dir_all(module.join("templates")).expect("templates");
    fs::write(module.join("templates/Zulu.md"), "# Zulu\n").expect("template writes");
    let modules = path_list(&[&module]);
    (repo, module, modules)
}

#[trace("FR-013-AC-1", "FR-013-AC-2")]
#[test]
fn write_refuses_no_types_and_a_repo_dir_that_is_not_a_directory() {
    let home = Home::new();
    let (repo, _, modules) = write_fixture(&home);
    let repo = repo.to_str().expect("UTF-8 path");
    let file = home.scratch.path().join("plain-file");
    fs::write(&file, "x").expect("file writes");
    let file = file.to_str().expect("UTF-8 path");

    for (args, expected) in [
        (&["write", repo][..], "write requires --types"),
        (
            &["write", repo, "--types", " , ,"],
            "write requires --types",
        ),
        (&["write", "--types", "Zulu"], "write requires <repo_dir>"),
        (
            &["write", "no-such-directory", "--types", "Zulu"],
            "write repo_dir is not a directory",
        ),
        (
            &["write", file, "--types", "Zulu"],
            "write repo_dir is not a directory",
        ),
    ] {
        let output = home.run(&modules, args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(
            text(&output.stderr).contains(expected),
            "{args:?}: {}",
            text(&output.stderr)
        );
    }
}

#[trace("FR-013-AC-3", "FR-013-AC-4")]
#[test]
fn write_splits_and_trims_types_and_lists_available_types_sorted() {
    let home = Home::new();
    let (repo, _, modules) = write_fixture(&home);
    let repo = repo.to_str().expect("UTF-8 path");

    let pack = home.json(
        &modules,
        &["write", repo, "--types", " Zulu , ,alpha,", "--json"],
    );
    assert_eq!(names(&pack["types"]), ["Zulu", "alpha"]);

    let output = home.run(&modules, &["write", repo, "--types", "nonesuch"]);
    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("catalog type not found: nonesuch\nAvailable types: alpha, Bare, Zulu"),
        "{stderr}"
    );
}

#[trace(
    "FR-014-AC-1",
    "FR-014-AC-2",
    "FR-014-AC-3",
    "FR-014-AC-4",
    "FR-015-AC-1",
    "FR-025-AC-6"
)]
#[test]
fn write_emits_each_contract_the_organization_and_the_validation_command() {
    let home = Home::new();
    let (repo, module, modules) = write_fixture(&home);
    let repo_text = repo.to_str().expect("UTF-8 path");
    let args = ["write", repo_text, "--types", "Zulu,Bare", "--org", "acme"];
    let command = format!("quire validate --scope {repo_text} \"spec/**/*.md\"");

    let rendered = home.stdout(&modules, &args);
    let root = module.display();
    for expected in [
        format!("Repo: {repo_text}\nOrg: acme (from --org)\n"),
        format!(
            "- Zulu (artifact)\n  module: authoring\n  module_root: {root}\n  template: {root}/templates/Zulu.md\n  schema: {root}/schemas/zulu.json\n"
        ),
        format!(
            "- Bare (artifact)\n  module: authoring\n  module_root: {root}\n  contract: manifest only\n"
        ),
        format!("Validate command: {command}"),
    ] {
        assert!(rendered.contains(&expected), "{expected:?} in {rendered}");
    }

    let mut json_args = args.to_vec();
    json_args.push("--json");
    let pack = home.json(&modules, &json_args);
    assert_eq!(
        pack,
        json!({
            "repoRoot": repo_text,
            "org": "acme",
            "orgSource": "flag",
            "types": [
                {
                    "name": "Zulu",
                    "kind": "artifact",
                    "moduleName": "authoring",
                    "moduleRoot": module.to_string_lossy(),
                    "schemaPath": module.join("schemas/zulu.json").to_string_lossy(),
                    "templatePath": module.join("templates/Zulu.md").to_string_lossy(),
                },
                {
                    "name": "Bare",
                    "kind": "artifact",
                    "moduleName": "authoring",
                    "moduleRoot": module.to_string_lossy(),
                },
            ],
            "validation": {
                "command": command,
                "scope": repo_text,
                "globs": ["spec/**/*.md"],
            },
        })
    );
}

#[trace("FR-004-AC-3")]
#[test]
fn no_project_config_ignores_the_project_config_layer() {
    let home = Home::new();
    let (repo, _, modules) = write_fixture(&home);
    fs::create_dir_all(repo.join(".ix/config.d")).expect("project config directory");
    fs::write(repo.join(".ix/config.d/quoin.yaml"), "org: from-project\n")
        .expect("project config writes");
    let repo = repo.to_str().expect("UTF-8 path");
    let args = ["write", repo, "--types", "Zulu", "--json"];

    let layered = home.json(&modules, &args);
    assert_eq!(layered["org"], "from-project");

    let mut disabled = args.to_vec();
    disabled.push("--no-project-config");
    let pack = home.json(&modules, &disabled);
    assert!(pack.get("org").is_none(), "{pack}");
}

#[trace("FR-004-AC-1", "FR-023-AC-1")]
#[test]
fn config_root_flag_then_ix_home_then_home_select_the_module_store() {
    let home = Home::new();
    let flag_root = home.scratch.path().join("flag-root");
    let default_root = home.scratch.path().join(".ix");
    install_one(&flag_root, "from-flag");
    install_one(&default_root, "from-home");
    install_one(&home.ix_home(), "from-ix-home");
    let listed = |mut command: Command| -> Vec<String> {
        let output = command.output().expect("the quoin binary runs");
        assert!(output.status.success(), "{}", text(&output.stderr));
        let value: Value = serde_json::from_slice(&output.stdout).expect("module list is JSON");
        names(&value["plugins"])
            .into_iter()
            .map(str::to_owned)
            .collect()
    };
    let flag = flag_root.to_str().expect("UTF-8 path");

    assert_eq!(
        listed(home.command("", &["module", "list", "--config-root", flag])),
        ["from-flag"]
    );
    assert!(listed(home.command("", &["module", "list"])).contains(&"from-ix-home".to_owned()));
    let mut without_ix_home = home.command("", &["module", "list"]);
    without_ix_home.env_remove("IX_HOME");
    assert_eq!(listed(without_ix_home), ["from-home"]);
}

/// Add one registry record to the store under `ix_home`.
fn install_one(ix_home: &Path, name: &str) {
    let path = ix_home.join("filament/registry.json");
    let mut registry = ModuleRegistry::read(&path).expect("registry reads");
    let target = ix_home.join("filament/modules").join(name);
    fs::create_dir_all(&target).expect("module directory");
    fs::write(target.join("manifest.yaml"), format!("name: {name}\n")).expect("manifest writes");
    registry.plugins.push(InstalledModule {
        name: quoin_modules::ModuleName::new(name).expect("a module name"),
        source: quoin_modules::Source::Path {
            path: target.display().to_string(),
        },
        r#ref: None,
        resolved_path: target.display().to_string(),
        target_path: target.display().to_string(),
        installed_at: "2026-01-01T00:00:00Z".to_owned(),
    });
    registry.write(&path).expect("registry writes");
}

#[trace("FR-017-AC-2", "FR-017-AC-3", "FR-019-AC-3")]
#[test]
fn plugin_ensure_defaults_and_list_report_the_installed_plugins() {
    let home = Home::new();

    let ensured = home.json("", &["plugin", "ensure-defaults"]);
    assert_eq!(ensured["ensured"], true);
    let mut reported = names(&ensured["plugins"]);
    reported.sort_unstable();
    assert_eq!(reported, default_names());

    let listed = home.json("", &["plugin", "list"]);
    assert_eq!(listed["plugins"], ensured["plugins"]);
}

/// Network: installs the pinned default modules from their repositories.
#[trace("FR-017-AC-1", "NFR-017-M-1")]
#[test]
#[cfg_attr(
    not(feature = "release-tools"),
    ignore = "network: downloads the pinned default modules; run with --ignored"
)]
fn the_first_catalog_access_installs_the_default_modules_and_loads_their_types() {
    let scratch = tempfile::tempdir().expect("clean home is created");
    let ix_home = scratch.path().join(".ix");

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["catalog", "list", "--json", "--no-project-config"])
        .current_dir(scratch.path())
        .env("HOME", scratch.path())
        .env("IX_HOME", &ix_home)
        .env_remove("IX_CONFIG_ROOT")
        .env_remove("QUOIN_MODULE_PATHS")
        .env_remove("QUOIN_SEMANTIC_ROOT")
        .output()
        .expect("the quoin binary runs");
    assert!(output.status.success(), "{}", text(&output.stderr));
    let catalog: Value = serde_json::from_slice(&output.stdout).expect("catalog JSON");

    let mut listed = names(&catalog["modules"]);
    listed.sort_unstable();
    assert_eq!(listed, default_names());
    for name in default_names() {
        assert!(
            ix_home
                .join("filament/modules")
                .join(&name)
                .join("manifest.yaml")
                .is_file(),
            "{name} is installed in the shared store"
        );
    }
    assert!(names(&catalog["entries"]).contains(&"FR"), "{catalog}");
}

/// Create the repository a default entry's `owner/repo` source resolves to
/// under `remotes`, holding one artifact type, tagged at the entry's ref.
fn stand_in_remote(remotes: &Path, source: &Source, name: &str, artifact_type: &str) {
    let Source::GitSubdir {
        url,
        path,
        r#ref: Some(tag),
    } = source
    else {
        panic!("{name}: a default module is a tagged git subdirectory: {source:?}");
    };
    let repo = remotes.join(format!("{url}.git"));
    fs::create_dir_all(repo.join(path)).expect("module subdirectory");
    fs::write(
        repo.join(path).join("manifest.yaml"),
        format!("name: {name}\nartifact_types: [{{name: {artifact_type}}}]\n"),
    )
    .expect("stand-in manifest writes");
    for args in [
        &["init", "--quiet"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "stand-in",
        ],
        &["-c", "tag.gpgsign=false", "tag", tag],
    ] {
        let output = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .env("HOME", remotes)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            text(&output.stderr)
        );
    }
}

/// The default sources are redirected to local repositories by git's
/// `url.insteadOf`, so the first access fetches, installs and loads them with
/// no network. The artifact types asserted exist only in those repositories.
#[trace("FR-017-AC-1")]
#[test]
fn the_first_catalog_access_installs_every_default_source_and_loads_its_types() {
    let scratch = tempfile::tempdir().expect("clean home is created");
    let remotes = scratch.path().join("remotes");
    let ix_home = scratch.path().join(".ix");
    let manifest = MarketplaceManifest::from_yaml(DEFAULT_MODULES).expect("default manifest");
    let mut types = Vec::new();
    for (index, entry) in manifest.enabled_entries().enumerate() {
        let artifact_type = format!("StandIn{index}");
        stand_in_remote(&remotes, &entry.source, entry.name.as_str(), &artifact_type);
        types.push((entry.name.as_str().to_owned(), artifact_type));
    }
    fs::write(
        scratch.path().join(".gitconfig"),
        format!(
            "[url \"file://{}/\"]\n\tinsteadOf = https://github.com/\n",
            remotes.display()
        ),
    )
    .expect("git configuration writes");
    assert!(!ix_home.exists(), "nothing is installed before the access");

    let output = Command::new(env!("CARGO_BIN_EXE_quoin"))
        .args(["catalog", "list", "--json", "--no-project-config"])
        .current_dir(scratch.path())
        .env("HOME", scratch.path())
        .env("IX_HOME", &ix_home)
        .env("XDG_CONFIG_HOME", scratch.path().join("xdg"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // A source the redirect misses cannot reach the network either.
        .env("https_proxy", "http://127.0.0.1:9")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env_remove("GIT_CONFIG_GLOBAL")
        .env_remove("IX_CONFIG_ROOT")
        .env_remove("QUOIN_MODULE_PATHS")
        .env_remove("QUOIN_SEMANTIC_ROOT")
        .output()
        .expect("the quoin binary runs");
    assert!(output.status.success(), "{}", text(&output.stderr));
    let catalog: Value = serde_json::from_slice(&output.stdout).expect("catalog JSON");

    let mut listed = names(&catalog["modules"]);
    listed.sort_unstable();
    assert_eq!(listed, default_names());
    let entries = names(&catalog["entries"]);
    for (name, artifact_type) in &types {
        assert!(
            ix_home
                .join("filament/modules")
                .join(name)
                .join("manifest.yaml")
                .is_file(),
            "{name} is installed in the shared store"
        );
        assert!(
            entries.contains(&artifact_type.as_str()),
            "{name}: {artifact_type} is loaded: {catalog}"
        );
    }
}
