// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Licensed-pack detection and placement through the shipped binary
//! (FR-137, FR-138). The pack verdict is the engine's `check_publishable`;
//! these tests drive it end to end over synthetic `example.invalid` modules.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use crate::pack_support;

use ix_trace_rs::trace;
use pack_support::{SENTINEL, git_init, quoin, scratch, snapshot, text, write_module};

/// A repository directory with a `.git` entry, holding a licensed module.
fn pack_in_work_tree(scratch: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let repo = scratch.join("repo");
    git_init(&repo);
    let module = write_module(&repo.join("mods"), "widget-pack", "licensed");
    (repo, module)
}

/// The refusal is the work-tree code and names the enclosing root.
fn assert_inside_work_tree(refused: &std::process::Output, root: &std::path::Path) {
    assert!(!refused.status.success(), "{}", text(refused));
    let output = text(refused);
    assert!(output.contains("QM024_PACK_INSIDE_WORK_TREE"), "{output}");
    let root = root.canonicalize().unwrap();
    assert!(output.contains(&root.display().to_string()), "{output}");
}

fn source_arg(dir: &std::path::Path) -> String {
    format!("path:{}", dir.display())
}

#[trace("FR-137-AC-1")]
#[test]
fn tc_1492_100_a_pack_outside_every_work_tree_installs_and_lists_as_a_pack() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let module = write_module(&scratch.path().join("src"), "widget-pack", "licensed");
    let installed = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&module)],
        &[],
    );
    assert!(installed.status.success(), "{}", text(&installed));
    let listed = quoin(&home, scratch.path(), &["module", "list"], &[]);
    assert!(listed.status.success(), "{}", text(&listed));
    assert!(
        text(&listed).contains("\"pack\": true"),
        "{}",
        text(&listed)
    );
}

#[trace("FR-137-AC-2", "FR-137-AC-5")]
#[test]
fn tc_1492_101_a_pack_in_a_work_tree_is_refused_naming_source_root_and_set() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let (repo, module) = pack_in_work_tree(scratch.path());
    let before = snapshot(&home);

    let refused = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&module)],
        &[],
    );
    assert!(!refused.status.success(), "{}", text(&refused));
    let output = text(&refused);
    let repo = repo.canonicalize().unwrap();
    assert!(
        output.contains(&module.canonicalize().unwrap().display().to_string()),
        "{output}"
    );
    assert!(output.contains(&repo.display().to_string()), "{output}");
    assert!(output.contains("example.invalid/rules@2"), "{output}");
    assert!(output.contains("outside any git work tree"), "{output}");
    assert!(!output.contains(SENTINEL), "{output}");
    assert_eq!(snapshot(&home), before);
}

#[trace("FR-137-AC-3")]
#[test]
fn tc_1492_102_a_module_without_licensed_text_installs_from_a_work_tree() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let repo = scratch.path().join("repo");
    git_init(&repo);
    let mut names = Vec::new();
    for (name, rights) in [
        ("a-none", "none"),
        ("b-original", "original"),
        ("c-cleared", "explicitly_cleared"),
    ] {
        let module = write_module(&repo.join("mods"), name, rights);
        let installed = quoin(
            &home,
            scratch.path(),
            &["module", "install", &source_arg(&module)],
            &[],
        );
        assert!(installed.status.success(), "{}", text(&installed));
        names.push(name);
    }
    let listed = text(&quoin(&home, scratch.path(), &["module", "list"], &[]));
    assert_eq!(listed.matches("\"pack\": false").count(), 3, "{listed}");
}

#[trace("FR-137-AC-4")]
#[test]
fn tc_1492_103_a_git_file_or_a_stray_empty_git_dir_above_the_source_refuses() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let linked = scratch.path().join("linked");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join(".git"), "gitdir: /elsewhere\n").unwrap();
    let stray = scratch.path().join("stray");
    std::fs::create_dir_all(stray.join(".git")).unwrap();
    for tree in [&linked, &stray] {
        let module = write_module(&tree.join("mods"), "widget-pack", "licensed");
        let refused = quoin(
            &home,
            scratch.path(),
            &["module", "install", &source_arg(&module)],
            &[],
        );
        assert_inside_work_tree(&refused, tree);
    }
}

#[trace("FR-137-AC-6")]
#[test]
fn tc_1492_104_the_registry_record_is_the_same_shape_and_the_verdict_is_recomputed() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let src = scratch.path().join("src");
    let pack = write_module(&src, "widget-pack", "licensed");
    let plain = write_module(&src, "plain-module", "none");
    for module in [&pack, &plain] {
        let installed = quoin(
            &home,
            scratch.path(),
            &["module", "install", &source_arg(module)],
            &[],
        );
        assert!(installed.status.success(), "{}", text(&installed));
    }
    let registry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(home.join("filament/registry.json")).unwrap())
            .unwrap();
    let keys = |entry: &serde_json::Value| -> Vec<String> {
        entry.as_object().unwrap().keys().cloned().collect()
    };
    let entries = registry["plugins"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(keys(&entries[0]), keys(&entries[1]));

    let installed_rules = home.join("filament/modules/widget-pack/rules.yaml");
    std::fs::write(
        &installed_rules,
        pack_support::clause_set_yaml("rules", "original"),
    )
    .unwrap();
    let listed = text(&quoin(&home, scratch.path(), &["module", "list"], &[]));
    assert!(listed.contains("\"pack\": false"), "{listed}");
    assert!(!listed.contains("\"pack\": true"), "{listed}");
}

#[trace("FR-137-AC-8")]
#[test]
fn tc_1492_106_a_clause_set_without_rights_fails_install_with_the_load_error() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let module = write_module(&scratch.path().join("src"), "widget-pack", "licensed");
    std::fs::write(
        module.join("rules.yaml"),
        "schemaVersion: clause-set-v1\nauthority: example.invalid\nid: bare\ntitle: Bare\n\
         version: \"1\"\nclauses: []\n",
    )
    .unwrap();
    let refused = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&module)],
        &[],
    );
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(text(&refused).contains("rules.yaml"), "{}", text(&refused));
    assert!(!home.join("filament/modules/widget-pack").exists());
    let listed = text(&quoin(&home, scratch.path(), &["module", "list"], &[]));
    assert!(!listed.contains("widget-pack"), "{listed}");
}

/// Give `module` one licensed crosswalk set and no other set.
fn only_a_licensed_mapping(module: &std::path::Path, rows: &str) {
    std::fs::write(
        module.join("map.yaml"),
        format!(
            "schemaVersion: crosswalk-set-v1\nauthority: example.invalid\nid: map\n\
             title: Synthetic mapping\nversion: \"1\"\n\
             rights: {{structure: original, text: licensed}}\n\
             provenance: {{method: Written by hand}}\n\
             from: {{authority: example.invalid, id: rules, version: \"2\"}}\n\
             to: {{authority: example.invalid, id: others, version: \"1\"}}\nrows: {rows}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        module.join("manifest.yaml"),
        "name: widget-pack\nversion: 0.1.0\ncrosswalk_sets: [map.yaml]\n",
    )
    .unwrap();
}

#[trace("FR-137-AC-16", "FR-137-AC-5")]
#[test]
fn tc_1492_109_a_module_with_only_a_licensed_crosswalk_set_is_a_pack() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let install = |module: &std::path::Path| {
        let source = source_arg(module);
        quoin(&home, scratch.path(), &["module", "install", &source], &[])
    };
    let row =
        format!("{{fromClause: R-1, toClause: O-1, relationship: equal, rationale: {SENTINEL}}}");
    let (repo, inside) = pack_in_work_tree(scratch.path());
    only_a_licensed_mapping(&inside, &format!("[{row}]"));
    let refused = install(&inside);
    assert_inside_work_tree(&refused, &repo);
    let output = text(&refused);
    assert!(output.contains("example.invalid/map@1"), "{output}");
    assert!(!output.contains(SENTINEL), "{output}");

    // The rows as a mapping do not load, and the reason shows no rationale.
    let outside = write_module(&scratch.path().join("src"), "widget-pack", "licensed");
    only_a_licensed_mapping(&outside, &row);
    let refused = install(&outside);
    assert!(!refused.status.success(), "{}", text(&refused));
    let output = text(&refused);
    assert!(output.contains("QM026_PACK_LOAD_FAILED"), "{output}");
    assert!(output.contains("map.yaml"), "{output}");
    assert!(!output.contains(SENTINEL), "{output}");

    only_a_licensed_mapping(&outside, &format!("[{row}]"));
    let installed = install(&outside);
    assert!(installed.status.success(), "{}", text(&installed));
    let listed = text(&quoin(&home, scratch.path(), &["module", "list"], &[]));
    assert!(listed.contains("\"pack\": true"), "{listed}");
}

#[trace("FR-137-AC-9")]
#[test]
fn tc_1492_107_a_symlink_is_judged_by_what_it_points_at() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let (repo, inside) = pack_in_work_tree(scratch.path());
    let outside = write_module(&scratch.path().join("clean"), "widget-pack", "licensed");

    let to_inside = scratch.path().join("link-to-inside");
    std::os::unix::fs::symlink(&inside, &to_inside).unwrap();
    let refused = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&to_inside)],
        &[],
    );
    assert_inside_work_tree(&refused, &repo);

    let to_outside = scratch.path().join("repo/link-to-outside");
    std::os::unix::fs::symlink(&outside, &to_outside).unwrap();
    let installed = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&to_outside)],
        &[],
    );
    assert!(installed.status.success(), "{}", text(&installed));
}

#[trace("FR-137-AC-10")]
#[test]
fn tc_1492_108_gitignore_and_the_git_environment_do_not_change_the_verdict() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let (repo, module) = pack_in_work_tree(scratch.path());
    std::fs::write(repo.join(".gitignore"), "mods/\n").unwrap();
    let elsewhere = scratch.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let refused = quoin(
        &home,
        scratch.path(),
        &["module", "install", &source_arg(&module)],
        &[("GIT_DIR", &elsewhere), ("GIT_WORK_TREE", &elsewhere)],
    );
    assert_inside_work_tree(&refused, &repo);
}

#[cfg(unix)]
#[trace("FR-137-AC-11")]
#[test]
fn tc_1492_109_an_unreadable_clause_set_costs_only_its_own_row() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let src = scratch.path().join("src");
    for (name, rights) in [("widget-pack", "licensed"), ("plain-module", "none")] {
        let module = write_module(&src, name, rights);
        let installed = quoin(
            &home,
            scratch.path(),
            &["module", "install", &source_arg(&module)],
            &[],
        );
        assert!(installed.status.success(), "{}", text(&installed));
    }
    let rules = home.join("filament/modules/widget-pack/rules.yaml");
    std::fs::set_permissions(&rules, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&rules).is_ok() {
        // Running with privileges that ignore file modes: no way to make it unreadable.
        return;
    }
    let listed = quoin(&home, scratch.path(), &["module", "list"], &[]);
    std::fs::set_permissions(&rules, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(listed.status.success(), "{}", text(&listed));
    let output = text(&listed);
    assert!(output.contains("\"pack\": null"), "{output}");
    assert!(output.contains("loadError"), "{output}");
    assert!(output.contains("rules.yaml"), "{output}");
    assert!(output.contains("plain-module"), "{output}");
    assert!(output.contains("\"pack\": false"), "{output}");
}

/// Add a second file for the key of `rules.yaml` to the module at `module`.
fn repeat_rules(module: &std::path::Path) {
    std::fs::copy(module.join("rules.yaml"), module.join("rules-again.yaml")).unwrap();
    let manifest = module.join("manifest.yaml");
    let listed = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, format!("{listed}  - rules-again.yaml\n")).unwrap();
}

fn assert_names_both_files(output: &str) {
    for part in ["example.invalid/rules@2", "rules.yaml", "rules-again.yaml"] {
        assert!(output.contains(part), "no {part}: {output}");
    }
    assert!(!output.contains(SENTINEL), "{output}");
}

#[trace("FR-282-AC-4", "FR-282-AC-2")]
#[test]
fn tc_2546_100_a_module_that_declares_one_clause_set_twice_is_not_installed() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let store = home.join("filament");
    let src = scratch.path().join("src");
    let install = |module: &std::path::Path| {
        let arguments = ["module", "install", &source_arg(module)];
        quoin(&home, scratch.path(), &arguments, &[])
    };
    let refuse = |module: &std::path::Path, installed: &str| {
        let before = snapshot(&store);
        let refused = install(module);
        assert!(!refused.status.success(), "{}", text(&refused));
        assert_names_both_files(&text(&refused));
        assert!(text(&refused).contains(installed), "{}", text(&refused));
        assert_eq!(snapshot(&store), before);
    };

    let repeated = write_module(&src.join("repeated"), "widget-pack", "licensed");
    repeat_rules(&repeated);
    refuse(&repeated, "nothing was installed");
    assert!(!store.exists(), "a refused first install leaves nothing");

    let module = write_module(&src, "widget-pack", "licensed");
    let installed = install(&module);
    assert!(installed.status.success(), "{}", text(&installed));

    // The folder that the installed version came from gets the second file.
    repeat_rules(&module);
    refuse(&module, "the installed copy was left untouched");
    // That folder is gone, and the refused version comes from another one.
    std::fs::remove_dir_all(&module).unwrap();
    refuse(&repeated, "the installed copy was left untouched");
}

#[trace("FR-282-AC-5")]
#[test]
fn tc_2546_101_an_installed_module_with_a_repeated_key_costs_only_its_own_row() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let src = scratch.path().join("src");
    for (name, rights) in [("widget-pack", "licensed"), ("plain-module", "none")] {
        let module = write_module(&src, name, rights);
        let arguments = ["module", "install", &source_arg(&module)];
        let installed = quoin(&home, scratch.path(), &arguments, &[]);
        assert!(installed.status.success(), "{}", text(&installed));
    }
    repeat_rules(&home.join("filament/modules/widget-pack"));
    let listed = quoin(&home, scratch.path(), &["module", "list"], &[]);
    assert!(listed.status.success(), "{}", text(&listed));
    let output = text(&listed);
    assert_names_both_files(&output);
    for verdict in ["\"pack\": null", "\"pack\": false"] {
        assert_eq!(output.matches(verdict).count(), 1, "{verdict}: {output}");
    }
}

#[cfg(unix)]
#[trace("FR-019-AC-10")]
#[test]
fn tc_2546_102_a_clause_set_file_that_is_a_symbolic_link_is_refused() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let store = home.join("filament");
    let module = write_module(&scratch.path().join("src"), "widget-pack", "original");
    let install = || {
        let arguments = ["module", "install", &source_arg(&module)];
        quoin(&home, scratch.path(), &arguments, &[])
    };
    let rules = module.join("rules.yaml");
    let linked = scratch.path().join("linked-rules.yaml");
    std::fs::rename(&rules, &linked).unwrap();
    std::os::unix::fs::symlink(&linked, &rules).unwrap();
    let refuse = |installed: &str| {
        let before = snapshot(&store);
        let refused = install();
        assert!(!refused.status.success(), "{}", text(&refused));
        let output = text(&refused);
        let link = module.canonicalize().unwrap().join("rules.yaml");
        for part in [
            "QM026_PACK_LOAD_FAILED",
            &format!("{} is a symbolic link", link.display()),
            installed,
        ] {
            assert!(output.contains(part), "no {part}: {output}");
        }
        assert!(!output.contains(".quoin-install"), "{output}");
        assert_eq!(snapshot(&store), before);
    };
    refuse("nothing was installed");

    std::fs::remove_file(&rules).unwrap();
    std::fs::copy(&linked, &rules).unwrap();
    let installed = install();
    assert!(installed.status.success(), "{}", text(&installed));
    std::fs::remove_file(&rules).unwrap();
    std::os::unix::fs::symlink(&linked, &rules).unwrap();
    refuse("the installed copy was left untouched");
}

/// The rule for a linked file is the same for every key of the manifest, and a
/// link that the manifest does not name is no reason to refuse.
#[cfg(unix)]
#[trace("FR-019-AC-10")]
#[test]
fn tc_2546_104_no_file_that_the_manifest_names_may_be_a_symbolic_link() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let store = home.join("filament");
    let module = scratch.path().join("src/widget-types");
    let elsewhere = scratch.path().join("elsewhere");
    let schema = r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object"}"#;
    let manifest = "name: widget-types\n\
                    version: 0.1.0\n\
                    artifact_types:\n\
                    \x20 - name: widget\n\
                    \x20   frontmatter_schema_ref: schemas/widget.json\n\
                    \x20   examples: [examples/widget.md]\n";
    let files = [
        ("manifest.yaml", manifest),
        ("schemas/widget.json", schema),
        ("examples/widget.md", "# Widget\n"),
    ];
    for root in [&module, &elsewhere] {
        for (file, content) in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
    }
    let link = |file: &str| {
        std::os::unix::fs::symlink(elsewhere.join(file), module.join(file)).unwrap();
    };
    let install = || {
        let arguments = ["module", "install", &source_arg(&module)];
        quoin(&home, scratch.path(), &arguments, &[])
    };
    let refuse_links = |state: &str| {
        for (file, content) in files {
            let path = module.join(file);
            std::fs::remove_file(&path).unwrap();
            link(file);
            let before = snapshot(&store);
            let refused = install();
            let output = text(&refused);
            assert!(!refused.status.success(), "{file}: {output}");
            let named = module.canonicalize().unwrap().join(file);
            for part in [
                "QM026_PACK_LOAD_FAILED",
                &format!("{} is a symbolic link", named.display()),
                state,
            ] {
                assert!(output.contains(part), "{file}: no {part}: {output}");
            }
            assert!(!output.contains(".quoin-install"), "{file}: {output}");
            assert_eq!(snapshot(&store), before, "{file}");
            std::fs::remove_file(&path).unwrap();
            std::fs::write(&path, content).unwrap();
        }
        // The whole folder of a named file is a link.
        let folder = module.join("schemas");
        std::fs::remove_dir_all(&folder).unwrap();
        link("schemas");
        let refused = install();
        assert!(!refused.status.success(), "{}", text(&refused));
        assert!(
            text(&refused).contains("schemas is a symbolic link"),
            "{}",
            text(&refused)
        );
        std::fs::remove_file(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("widget.json"), schema).unwrap();
    };
    refuse_links("nothing was installed");

    std::os::unix::fs::symlink(&elsewhere, module.join("unnamed")).unwrap();
    let installed = install();
    assert!(installed.status.success(), "{}", text(&installed));
    assert!(!store.join("modules/widget-types/unnamed").exists());
    refuse_links("the installed copy was left untouched");
}

/// A reference into another module is judged against the installed modules, with
/// and without clause sets in the module that has it.
#[trace("FR-019-AC-11")]
#[test]
fn tc_2546_105_a_schema_of_another_installed_module_is_accepted_once_it_is_there() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let store = home.join("filament");
    let src = scratch.path().join("src");
    let refer = |module: &std::path::Path, reference: &str| {
        let manifest = module.join("manifest.yaml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        let types = text.find("artifact_types:").unwrap_or(text.len());
        let own = &text[..types];
        let entry =
            format!("artifact_types:\n  - {{name: widget, frontmatter_schema_ref: {reference}}}\n");
        std::fs::write(&manifest, format!("{own}{entry}")).unwrap();
    };
    let install = |module: &std::path::Path| {
        let arguments = ["module", "install", &source_arg(module)];
        quoin(&home, scratch.path(), &arguments, &[])
    };
    let refuse = |module: &std::path::Path, parts: &[&str]| {
        let before = snapshot(&store);
        let refused = install(module);
        let output = text(&refused);
        assert!(!refused.status.success(), "{output}");
        for part in ["QM026_PACK_LOAD_FAILED", "nothing was installed"]
            .iter()
            .chain(parts)
        {
            assert!(output.contains(part), "no {part}: {output}");
        }
        assert!(!output.contains(".quoin-install"), "{output}");
        assert_eq!(snapshot(&store), before);
    };

    let shared = "../widget-base/schemas/shared.json";
    // Not beside the other sources: a sibling of the source decides nothing.
    let base = write_module(&scratch.path().join("base"), "widget-base", "original");
    std::fs::create_dir(base.join("schemas")).unwrap();
    std::fs::write(
        base.join("schemas/shared.json"),
        r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object"}"#,
    )
    .unwrap();
    let with_clauses = write_module(&src, "widget-pack", "original");
    let without_clauses = src.join("widget-types");
    std::fs::create_dir_all(&without_clauses).unwrap();
    std::fs::write(
        without_clauses.join("manifest.yaml"),
        "name: widget-types\nversion: 0.1.0\n",
    )
    .unwrap();
    let modules = [&with_clauses, &without_clauses];

    for module in modules {
        refer(module, shared);
        let named = format!("`{shared}`");
        refuse(module, &[&named, "first install the module `widget-base`"]);
    }
    let installed = install(&base);
    assert!(installed.status.success(), "{}", text(&installed));
    for module in modules {
        let outside = "../../registry.json";
        refer(module, outside);
        refuse(
            module,
            &["`../../registry.json`", "leaves the modules folder"],
        );
    }
    #[cfg(unix)]
    {
        let link = store.join("modules/widget-base/linked.json");
        std::os::unix::fs::symlink(base.join("schemas/shared.json"), &link).unwrap();
        for module in modules {
            refer(module, "../widget-base/linked.json");
            refuse(module, &["symbolic link", &link.display().to_string()]);
        }
        std::fs::remove_file(link).unwrap();
    }
    for module in modules {
        refer(module, shared);
        let installed = install(module);
        assert!(installed.status.success(), "{}", text(&installed));
    }
    let listed = quoin(&home, scratch.path(), &["module", "list"], &[]);
    assert!(!text(&listed).contains("loadError"), "{}", text(&listed));
}

#[trace("FR-137-AC-13")]
#[test]
fn tc_2550_100_a_pack_that_uses_a_schema_of_another_module_is_still_a_pack() {
    let scratch = scratch();
    let home = scratch.path().join("ix-home");
    let store = home.join("filament");
    let run = |arguments: &[&str]| quoin(&home, scratch.path(), arguments, &[]);
    let append = |module: &std::path::Path, types: &str| {
        let manifest = module.join("manifest.yaml");
        let own = std::fs::read_to_string(&manifest).unwrap();
        std::fs::write(&manifest, format!("{own}artifact_types:\n  - {types}\n")).unwrap();
    };
    let refer = |module: &std::path::Path| {
        append(
            module,
            "{name: widget, frontmatter_schema_ref: ../widget-base/shared.json}",
        );
    };
    let base = scratch.path().join("base/widget-base");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(
        base.join("manifest.yaml"),
        "name: widget-base\nversion: 0.1.0\n",
    )
    .unwrap();
    std::fs::write(base.join("shared.json"), r#"{"type":"object"}"#).unwrap();
    // A declaration that does not load, and that the pack has nothing to do with.
    append(&base, "{name: old, template_ref: old.md}");
    let plain = write_module(&scratch.path().join("src"), "plain-module", "none");
    for module in [&base, &plain] {
        let installed = run(&["module", "install", &source_arg(module)]);
        assert!(installed.status.success(), "{}", text(&installed));
    }

    let (repo, inside) = pack_in_work_tree(scratch.path());
    refer(&inside);
    let before = snapshot(&store);
    let refused = run(&["module", "install", &source_arg(&inside)]);
    assert_inside_work_tree(&refused, &repo);
    assert!(!text(&refused).contains(SENTINEL), "{}", text(&refused));
    assert_eq!(snapshot(&store), before);

    let pack = write_module(&scratch.path().join("src"), "widget-pack", "licensed");
    refer(&pack);
    let installed = run(&["module", "install", &source_arg(&pack)]);
    assert!(installed.status.success(), "{}", text(&installed));
    let verdicts = |expected: [usize; 3]| {
        let listed = run(&["module", "list"]);
        let output = text(&listed);
        assert!(listed.status.success(), "{output}");
        let found = ["true", "false", "null"]
            .map(|verdict| output.matches(&format!("\"pack\": {verdict}")).count());
        assert_eq!(found, expected, "{output}");
        output
    };
    verdicts([1, 2, 0]);
    std::fs::remove_dir_all(store.join("modules/widget-base")).unwrap();
    let output = verdicts([0, 1, 2]);
    assert!(output.contains("../widget-base/shared.json"), "{output}");
}

#[trace("FR-019-AC-8")]
#[test]
fn tc_2546_103_the_clause_set_reader_ignores_what_an_install_left_behind() {
    let scratch = scratch();
    let modules = scratch.path().join("modules");
    write_module(&modules, "widget-pack", "original");
    let roots = || {
        // The search that finds the installed modules by their directory.
        let found = quire_rs::loader::load_modules(&[modules.as_path()]);
        assert_eq!(found.failures.len() + found.manifest_errors.len(), 0);
        found
            .modules
            .into_iter()
            .map(|module| (module.root, module.clause_sets.len()))
            .collect::<Vec<_>>()
    };
    let installed = roots();
    assert_eq!(installed.len(), 1);
    for state in ["new", "previous", "refused"] {
        let left = modules.join(".quoin-install/install-1").join(state);
        write_module(&left, "widget-pack", "licensed");
        assert_eq!(roots(), installed, "{state}");
    }
}
