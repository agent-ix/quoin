// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The conventions `.claude/skills/rust-style/SKILL.md` states, checked.
//!
//! A source-inspection test is a last resort (rust-review §2), and it is the
//! right resort here: no runtime path can observe whether a file carries an
//! SPDX header, and an idiom doc nobody enforces is a doc that stops being
//! true. Every rule below is one the style doc states in prose.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]

use ix_trace_rs::trace;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    // crates/quoin-core -> crates -> <workspace root>
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Test fixtures must not write or copy a file, mark it executable, and then
/// launch it from a test. Those operations race across test threads and can
/// fail with ETXTBSY. Script stubs use the shared interpreter runner; binary
/// copies use the shared hard-link/child-copy helper.
#[trace("NFR-027-AC-9")]
#[test]
fn test_fixtures_do_not_write_executables_before_launch() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_sources(&root.join("crates"), &mut files);

    let mut violations = Vec::new();
    let mut scanned = 0usize;
    for file in &files {
        if file.ends_with("quoin-test-support/src/lib.rs") {
            continue;
        }
        scanned += 1;
        let source = std::fs::read_to_string(file).unwrap();
        let masked = mask(&source);
        assert!(
            masked.is_ok(),
            "could not inspect {}: {:?}",
            file.display(),
            masked.as_ref().err()
        );
        let masked = masked.unwrap();
        let command_names = command_names(&masked);
        let mut violation = false;
        for (start, end) in function_bodies(&masked) {
            let body = &masked[start..end];
            let original_body = &source[start..end];
            let writes = [
                "fs::write(",
                "std::fs::write(",
                "fs::copy(",
                "std::fs::copy(",
            ]
            .iter()
            .any(|needle| body.contains(needle));
            let executable_mode = has_executable_mode(body);
            let launches = command_names
                .iter()
                .any(|name| body.contains(&format!("{name}::new(")))
                || body.contains("std::process::Command::new(");
            let copies_cargo_binary = copies_cargo_binary(body, original_body);
            if (writes && executable_mode && launches) || copies_cargo_binary {
                violation = true;
                break;
            }
        }
        if violation {
            violations.push(file.strip_prefix(&root).unwrap().display().to_string());
        }
    }

    eprintln!("executable-fixture convention population: {scanned} Rust files");
    assert!(
        scanned > 100,
        "inconclusive: too few Rust files were scanned"
    );
    assert!(
        violations.is_empty(),
        "tests must use quoin-test-support for executable fixtures: {violations:?}"
    );

    assert!(unsafe_executable_fixture(
        "fs::write(path, bytes); set_permissions(from_mode(0o755)); Command::new(path)"
    ));
    assert!(unsafe_executable_fixture(
        "fs::write(path, bytes); set_permissions(Permissions::from_mode(0o700)); Command::new(path)"
    ));
    assert!(unsafe_executable_fixture(
        "fs::write(path, bytes); set_mode(mode); Command::new(path)"
    ));
    assert!(!unsafe_executable_fixture(
        "fs::write(path, bytes); set_permissions(Permissions::from_mode(0o600)); Command::new(path)"
    ));
    assert!(!unsafe_executable_fixture(
        "write_script(path, body); Command::new(path)"
    ));
    assert!(!unsafe_executable_fixture(
        "fs::hard_link(source, path); Command::new(path)"
    ));
    assert!(unsafe_executable_fixture(
        "fs::copy(env!(\"CARGO_BIN_EXE_quoin\"), path); Command::new(path)"
    ));
    assert!(copies_cargo_binary(
        "fs::copy(binary, destination)",
        "let binary = env!(\"CARGO_BIN_EXE_quoin\"); fs::copy(binary, destination)"
    ));
}

fn copies_cargo_binary(masked: &str, source: &str) -> bool {
    let binary_names = cargo_binary_variables(source);
    for needle in ["fs::copy(", "std::fs::copy("] {
        let mut from = 0usize;
        while let Some(found) = masked[from..].find(needle) {
            let call_start = from + found;
            let open = call_start + needle.len() - 1;
            from = open + 1;
            let Some(arguments) = call_argument(source, open) else {
                continue;
            };
            let source_argument = arguments.split(',').next().unwrap_or("");
            let names: BTreeSet<&str> = source_argument
                .split(|character: char| !(character.is_alphanumeric() || character == '_'))
                .filter(|name| !name.is_empty())
                .collect();
            if source_argument.contains("CARGO_BIN_EXE_")
                || binary_names
                    .iter()
                    .any(|name| names.contains(name.as_str()))
            {
                return true;
            }
        }
    }
    false
}

fn cargo_binary_variables(source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut from = 0usize;
    while let Some(found) = source[from..].find("CARGO_BIN_EXE_") {
        let binary_at = from + found;
        from = binary_at + "CARGO_BIN_EXE_".len();
        let Some(binding_at) = source[..binary_at].rfind("let ") else {
            continue;
        };
        let binding = &source[binding_at + "let ".len()..binary_at];
        let Some((left, right)) = binding.rsplit_once('=') else {
            continue;
        };
        if right.contains(';') {
            continue;
        }
        let Some(name) = left
            .split(|character: char| !(character.is_alphanumeric() || character == '_'))
            .rfind(|name| !name.is_empty())
        else {
            continue;
        };
        names.insert(name.to_owned());
    }
    names
}

fn unsafe_executable_fixture(source: &str) -> bool {
    let writes = [
        "fs::write(",
        "std::fs::write(",
        "fs::copy(",
        "std::fs::copy(",
    ]
    .iter()
    .any(|needle| source.contains(needle));
    let executable_mode = has_executable_mode(source);
    let launches = source.contains("Command::new(") || source.contains("ProcessCommand::new(");
    let copies_cargo_binary = (source.contains("fs::copy(") || source.contains("std::fs::copy("))
        && source.contains("CARGO_BIN_EXE_")
        && launches;
    (writes && executable_mode && launches) || copies_cargo_binary
}

fn has_executable_mode(source: &str) -> bool {
    let mut from = 0usize;
    while let Some(found) = source[from..].find("0o") {
        let start = from + found + 2;
        let end = source[start..]
            .find(|character: char| !(('0'..='7').contains(&character) || character == '_'))
            .map_or(source.len(), |offset| start + offset);
        if let Ok(mode) = u32::from_str_radix(&source[start..end].replace('_', ""), 8)
            && mode & 0o111 != 0
        {
            return true;
        }
        from = end.max(start + 1);
    }

    for method in ["from_mode(", "set_mode("] {
        let mut from = 0usize;
        while let Some(found) = source[from..].find(method) {
            let open = from + found + method.len() - 1;
            from = open + 1;
            let Some(argument) = call_argument(source, open) else {
                continue;
            };
            let argument = argument.trim();
            if argument.is_empty() {
                continue;
            }
            let literal = argument
                .strip_prefix("0o")
                .map(|digits| digits.trim_end_matches("u32").trim_end_matches("usize"));
            let is_octal_literal = literal.is_some_and(|digits| {
                !digits.is_empty()
                    && digits
                        .chars()
                        .all(|character| ('0'..='7').contains(&character) || character == '_')
            });
            if !is_octal_literal {
                // The mode is computed elsewhere. Treat an unknown value as
                // potentially executable when paired with a write and launch.
                return true;
            }
        }
    }
    false
}

fn function_bodies(masked: &str) -> Vec<(usize, usize)> {
    let mut bodies = Vec::new();
    let mut from = 0usize;
    while let Some(found) = masked[from..].find("fn ") {
        let start = from + found;
        from = start + 3;
        let Some(open_relative) = masked[start..].find('{') else {
            continue;
        };
        let open = start + open_relative;
        let mut depth = 0usize;
        let mut close = None;
        for (at, character) in masked.char_indices().skip_while(|(at, _)| *at < open) {
            match character {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(at);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(close) = close {
            bodies.push((open, close));
            from = close + 1;
        }
    }
    bodies
}

/// Provenance: quoin#375
#[test]
fn tc_375_every_rust_file_carries_the_agpl_spdx_header() {
    let root = workspace_root();
    let mut files = Vec::new();
    rust_sources(&root.join("crates"), &mut files);

    let mut missing = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let head: String = text.lines().take(2).collect::<Vec<_>>().join("\n");
        if !head.contains("SPDX-License-Identifier: AGPL-3.0-or-later")
            || !head.contains("Copyright (C) 2026 Agent-IX")
        {
            missing.push(file.strip_prefix(&root).unwrap().display().to_string());
        }
    }
    assert_eq!(missing, Vec::<String>::new());
}

/// Provenance: quoin#375
#[trace("NFR-027-AC-2", "NFR-027-AC-9", "NFR-027-M-2")]
#[test]
fn tc_375_every_crate_opts_into_the_workspace_lint_policy() {
    // The policy has one source of truth. Per-crate overrides are rejected;
    // exceptions need an explicit workspace-level decision instead.
    let root = workspace_root();
    let root_manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(has_single_workspace_lint_policy(&root_manifest));
    assert!(!has_single_workspace_lint_policy(
        "[workspace.lints.rust]\nunsafe_code = \"forbid\"\n"
    ));
    assert!(!crate_uses_workspace_lints(
        "[lints]\nworkspace = true\n[lints.rust]\nunsafe_code = \"allow\"\n"
    ));

    let mut crates = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let manifest = entry.unwrap().path().join("Cargo.toml");
        if manifest.exists() {
            crates.push(manifest);
        }
    }
    eprintln!(
        "NFR-027 workspace-lint manifest population: {}",
        crates.len()
    );
    assert!(
        !crates.is_empty(),
        "inconclusive: no crate manifests were scanned"
    );

    let mut violations = Vec::new();
    for manifest in &crates {
        let text = std::fs::read_to_string(manifest).unwrap();
        if !crate_uses_workspace_lints(&text) {
            violations.push(manifest.strip_prefix(&root).unwrap().display().to_string());
        }
    }
    assert!(
        violations.is_empty(),
        "crate manifests missing workspace lint opt-in or adding per-crate overrides: {violations:?}"
    );
}

fn has_single_workspace_lint_policy(manifest: &str) -> bool {
    manifest.matches("[workspace.lints.").count() == 2
        && manifest.contains("[workspace.lints.rust]")
        && manifest.contains("[workspace.lints.clippy]")
}

fn crate_uses_workspace_lints(manifest: &str) -> bool {
    manifest.contains("[lints]\nworkspace = true")
        && !manifest.contains("[lints.rust]")
        && !manifest.contains("[lints.clippy]")
}

/// Every Rust library and executable is a crate root, so each one opts into
/// the compiler-level unsafe prohibition at the boundary.
#[trace("NFR-027-AC-1", "NFR-027-AC-9", "NFR-027-M-1")]
#[test]
fn tc_nfr_027_every_crate_root_forbids_unsafe() {
    let root = workspace_root();
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap() {
        let crate_dir = entry.unwrap().path();
        let src = crate_dir.join("src");
        for filename in ["lib.rs", "main.rs"] {
            let path = src.join(filename);
            if path.exists() {
                roots.push(path);
            }
        }
    }

    let mut missing = Vec::new();
    for path in &roots {
        let source = std::fs::read_to_string(path).unwrap();
        if !root_forbids_unsafe(&source) {
            missing.push(path.strip_prefix(&root).unwrap().display().to_string());
        }
    }
    eprintln!("NFR-027 crate-root population: {}", roots.len());
    assert!(
        !roots.is_empty(),
        "inconclusive: no crate roots were scanned"
    );
    assert!(
        missing.is_empty(),
        "crate roots missing unsafe prohibition: {missing:?}"
    );
    assert!(root_forbids_unsafe("#![forbid(unsafe_code)]\nfn main() {}"));

    let temp = tempfile::tempdir().unwrap();
    let healthy = temp.path().join("healthy.rs");
    std::fs::write(&healthy, "#![forbid(unsafe_code)]\npub fn safe() {}\n").unwrap();
    let healthy_output = std::process::Command::new("rustc")
        .args(["--crate-type=lib", "--emit=metadata", "--out-dir"])
        .arg(temp.path())
        .arg(&healthy)
        .output()
        .unwrap();
    assert!(
        healthy_output.status.success(),
        "healthy control failed to compile: {}",
        String::from_utf8_lossy(&healthy_output.stderr)
    );

    let source = temp.path().join("forbidden.rs");
    std::fs::write(
        &source,
        "#![forbid(unsafe_code)]\npub fn planted() { unsafe {} }\n",
    )
    .unwrap();
    let output = std::process::Command::new("rustc")
        .args(["--crate-type=lib", "--emit=metadata", "--out-dir"])
        .arg(temp.path())
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "rustc accepted a planted unsafe block under #![forbid(unsafe_code)]"
    );
}

fn root_forbids_unsafe(source: &str) -> bool {
    source
        .lines()
        .any(|line| line.trim() == "#![forbid(unsafe_code)]")
}

const WORKSPACE_TEST_RECIPE: &str = "cd $(RUST_DIR) && cargo test --workspace --exclude quoin-jev --locked --no-fail-fast -j 4 $(CARGO_TARGET_FLAG) -- --test-threads=4";
const JEV_TEST_RECIPE: &str = "cd $(RUST_DIR) && cargo test -p quoin-jev --locked --no-fail-fast -j 4 $(CARGO_TARGET_FLAG) -- --test-threads=4";

/// CI keeps the declared format, lint, build, test, and dependency lanes live.
#[trace("NFR-027-AC-8", "NFR-027-AC-9")]
#[test]
fn tc_nfr_027_ci_runs_the_rust_gates_without_softening_them() {
    let repository = workspace_root().parent().unwrap().to_path_buf();
    let makefile = std::fs::read_to_string(repository.join("Makefile")).unwrap();
    let workflow =
        std::fs::read_to_string(repository.join(".github/workflows/build-test.yml")).unwrap();
    eprintln!("NFR-027 CI gate-config population: 2 files");

    assert!(ci_runs_rust_gates(&makefile, &workflow));
    for (recipe, narrowed) in [
        (
            WORKSPACE_TEST_RECIPE,
            "cd $(RUST_DIR) && cargo test -p quoin-core --locked --no-fail-fast -j 4 $(CARGO_TARGET_FLAG) -- --test-threads=4",
        ),
        ("$(MAKE) rust-test-jev", "true"),
        (JEV_TEST_RECIPE, "cd $(RUST_DIR) && cargo test -p quoin-jev"),
    ] {
        let narrow_test = makefile.replace(recipe, narrowed);
        assert_ne!(narrow_test, makefile, "fixture must change {recipe}");
        assert!(!ci_runs_rust_gates(&narrow_test, &workflow), "{recipe}");
    }
    let disabled_lint = workflow.replace(
        "      - name: Format and lint\n        run: make rust-lint",
        "      - name: Format and lint\n        if: false\n        run: make rust-lint",
    );
    assert!(!ci_runs_rust_gates(&makefile, &disabled_lint));
    let disabled_job = workflow.replace(
        "  rust:\n    name: Rust",
        "  rust:\n    if: false\n    name: Rust",
    );
    assert!(!ci_runs_rust_gates(&makefile, &disabled_job));
}

fn ci_runs_rust_gates(makefile: &str, workflow: &str) -> bool {
    makefile.contains("rust-gate: rust-lint rust-deny rust-test workflow-test")
        && makefile.contains("cargo fmt --all --check")
        && makefile.contains("cargo clippy --workspace --all-targets --all-features")
        && makefile.contains("-D warnings")
        && makefile.contains("cargo build --workspace --locked")
        && has_full_workspace_test_recipe(makefile)
        && makefile.contains("cargo deny check")
        && required_workflow_job(workflow, "rust", "name: Rust")
        && required_workflow_step(workflow, "Format and lint", "run: make rust-lint")
        && required_workflow_step(workflow, "Build", "run: make rust-build")
        && required_workflow_step(workflow, "Test", "run: make rust-test")
        && required_workflow_job(workflow, "rust-deny", "cargo-deny-action")
        && !workflow.contains("continue-on-error")
}

/// The whole workspace, in two runs: `quoin-jev` runs alone.
fn has_full_workspace_test_recipe(makefile: &str) -> bool {
    make_recipes(makefile, "rust-test: build-inputs")
        == [
            "cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- inventory \"$(CURDIR)\"",
            WORKSPACE_TEST_RECIPE,
            "$(MAKE) rust-test-jev",
        ]
        && make_recipes(makefile, "rust-test-jev:") == [JEV_TEST_RECIPE]
}

fn make_recipes<'a>(makefile: &'a str, rule: &str) -> Vec<&'a str> {
    makefile
        .lines()
        .skip_while(|line| *line != rule)
        .skip(1)
        .map_while(|line| line.strip_prefix('\t'))
        .collect()
}

fn required_workflow_step(workflow: &str, name: &str, command: &str) -> bool {
    let marker = format!("- name: {name}");
    let Some(start) = workflow.find(&marker) else {
        return false;
    };
    let line_start = workflow[..start].rfind('\n').map_or(0, |index| index + 1);
    let indent = workflow[line_start..start].len();
    let mut block_end = workflow.len();
    let tail = &workflow[line_start..];
    let mut lines = tail.split_inclusive('\n');
    let mut consumed = lines.next().map_or(0, str::len);
    for line in lines {
        let content = line.trim_end_matches('\n');
        if content.trim_start().starts_with("- name:")
            && content.len() - content.trim_start().len() == indent
        {
            block_end = line_start + consumed;
            break;
        }
        consumed += line.len();
    }
    let block = &workflow[line_start..block_end];
    block.lines().any(|line| line.contains(command))
        && !block
            .lines()
            .any(|line| line.trim_start().starts_with("if:"))
        && !block.contains("continue-on-error")
}

fn required_workflow_job(workflow: &str, name: &str, command: &str) -> bool {
    let marker = format!("{name}:");
    let Some(start) = workflow.lines().position(|line| line.trim() == marker) else {
        return false;
    };
    let lines: Vec<_> = workflow.lines().collect();
    let indent = lines[start].len() - lines[start].trim_start().len();
    let mut block = vec![lines[start]];
    for line in lines.iter().skip(start + 1) {
        let current_indent = line.len() - line.trim_start().len();
        if !line.trim().is_empty() && current_indent <= indent {
            break;
        }
        block.push(line);
    }
    block.iter().any(|line| line.contains(command))
        && !block
            .iter()
            .any(|line| line.trim_start().starts_with("if:"))
        && !block.iter().any(|line| line.contains("continue-on-error"))
}

// ---------------------------------------------------------------------------
// FR-036-AC-8 / CON-1: the executables quoin starts.
//
// quoin transcribes; the consumer's CI executes (ADR-0011 invariant 1). The
// set is asserted whole, so a new binary fails by default. The scan fails
// CLOSED: a file it cannot lex, or a process construction it cannot resolve to
// a known executable, is an error naming the file and line, never a skip.
// ---------------------------------------------------------------------------

/// Developer and test-support crates that are not part of Quoin's runtime.
const DEVELOPER_TOOLS: &[&str] = &[
    "quoin-suite-trace",
    "quoin-test-support",
    "quoin-workflow-check",
];

/// Executables quoin starts. Configured tool paths are explicit inputs to
/// capability adapters; the other names are fixed process dependencies.
const EXPECTED_EXECUTABLES: &[&str] = &[
    "$CAPABILITY_TOOL",
    "$CONFIGURED_TOOL",
    "$EDITOR",
    "$OPERATOR_COMMAND",
    "/bin/sh",
    "cargo",
    "engineering-assurance",
    "fsl",
    "gh",
    "git",
    "ix-flow",
    "node",
    "quoin",
    "quoin-selftest-runner",
];

/// Non-literal executor arguments, each keyed by the file that owns it:
/// `runner_program()` names `ix-flow`; `config edit` starts the operator's own
/// editor; `observe` runs the command the operator gives after `--`.
const KNOWN_ARGUMENTS: &[(&str, &str, &str)] = &[
    ("quoin-cli-support/src/ci_collector.rs", "&self.gh", "gh"),
    ("quoin-cli/src/observe.rs", "program", "$OPERATOR_COMMAND"),
    (
        "quoin-cli/src/observe.rs",
        "argv.first()?",
        "$OPERATOR_COMMAND",
    ),
    ("quoin-cli/src/flow.rs", "runner_program()", "ix-flow"),
    ("quoin-cli/src/flow.rs", "resolved", "ix-flow"),
    ("quoin-cli/src/flow.rs", "node_program()", "node"),
    ("quoin-cli/src/config.rs", "&editor", "$EDITOR"),
    // A replay runs the old and new programs that its request names (FR-302).
    (
        "quoin-cli/src/reconcile/run.rs",
        "program_path(directory, &program.program)",
        "$OPERATOR_COMMAND",
    ),
    ("quoin-cli/src/selftest.rs", "binary", "quoin"),
    // `evidence suite-context` observes the version of the running quoin.
    ("quoin-cli/src/evidence/normal_suite.rs", "&quoin", "quoin"),
    (
        "quoin-cli/src/selftest.rs",
        "runner",
        "quoin-selftest-runner",
    ),
    (
        "quoin-cli/src/selftest.rs",
        "runner_binary",
        "quoin-selftest-runner",
    ),
    (
        "quoin-cli-support/src/formal_rules.rs",
        "ea",
        "engineering-assurance",
    ),
    // `evidence monitor` runs the monitor that the person chose with `--fsl`.
    ("quoin-cli/src/evidence/monitor/run.rs", "self.fsl", "fsl"),
    ("quoin-cli/src/evidence/monitor/run.rs", "fsl", "fsl"),
    // The Lean adapter resolves lean, lake and leanchecker within --toolchain-dir.
    (
        "quoin-cli/src/lean_proofs/tools.rs",
        "executable",
        "$CONFIGURED_TOOL",
    ),
    (
        "quoin-cli/src/flow/provider.rs",
        "executable",
        "$CONFIGURED_TOOL",
    ),
    (
        "quoin-cli/src/flow/provider.rs",
        "program",
        "$CONFIGURED_TOOL",
    ),
    (
        "quoin-core/src/runtime.rs",
        "executable",
        "$CAPABILITY_TOOL",
    ),
];

/// Executables that only an entry of `KNOWN_ARGUMENTS` may start, so that the
/// file which owns the entry is the only one that starts them. `fsl` decides
/// rules, and FR-036-CON-1 leaves that to the consumer except in a session.
const ONLY_BY_ENTRY: &[&str] = &["fsl"];

/// Fillers keep each character's UTF-8 width so byte offsets agree with the
/// original text.
fn fill(c: char, with: char) -> String {
    if c == '\n' {
        "\n".to_owned()
    } else {
        with.to_string().repeat(c.len_utf8())
    }
}

fn char_line(chars: &[char], at: usize) -> usize {
    chars[..at].iter().filter(|c| **c == '\n').count() + 1
}

/// Blank the (nested) block comment at `start`; returns the index after it.
fn mask_block_comment(chars: &[char], start: usize, out: &mut String) -> Result<usize, String> {
    let mut i = start;
    let mut depth = 0usize;
    loop {
        match (chars.get(i), chars.get(i + 1)) {
            (Some('/'), Some('*')) => {
                depth += 1;
                out.push_str("  ");
                i += 2;
            }
            (Some('*'), Some('/')) => {
                depth -= 1;
                out.push_str("  ");
                i += 2;
                if depth == 0 {
                    return Ok(i);
                }
            }
            (Some(c), _) => {
                out.push_str(&fill(*c, ' '));
                i += 1;
            }
            (None, _) => {
                return Err(format!(
                    "line {}: unterminated block comment",
                    char_line(chars, start)
                ));
            }
        }
    }
}

/// Replace the body of the string literal (plain or raw) at `start` with `_`;
/// returns the index after it.
fn mask_string(chars: &[char], start: usize, out: &mut String) -> Result<usize, String> {
    let mut i = start;
    let c = chars[i];
    let (hashes, raw) = if c == 'r' {
        let hashes = raw_open(chars, i).unwrap_or(0);
        out.push('r');
        for _ in 0..hashes {
            out.push('#');
        }
        out.push('"');
        i += hashes + 2;
        (hashes, true)
    } else {
        out.push('"');
        i += 1;
        (0, false)
    };
    loop {
        let Some(&c) = chars.get(i) else {
            return Err(format!(
                "line {}: unterminated string",
                char_line(chars, start)
            ));
        };
        if !raw && c == '\\' {
            out.push_str(&fill(c, '_'));
            if let Some(&escaped) = chars.get(i + 1) {
                out.push_str(&fill(escaped, '_'));
            }
            i += 2;
        } else if c == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
            out.push('"');
            for _ in 0..hashes {
                out.push('#');
            }
            i += 1 + hashes;
            break;
        } else {
            out.push_str(&fill(c, '_'));
            i += 1;
        }
    }
    Ok(i)
}

/// `(masked, original)`: comments blanked to spaces and string/char bodies
/// replaced by `_`, newlines and offsets preserved, so structure can be read
/// without a comment or a string fooling it.
fn mask(source: &str) -> Result<String, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out.push_str(&fill(chars[i], ' '));
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i = mask_block_comment(&chars, i, &mut out)?;
        } else if c == '"'
            || (c == 'r' && matches!(next, Some('"' | '#')) && raw_open(&chars, i).is_some())
        {
            i = mask_string(&chars, i, &mut out)?;
        } else if c == '\'' {
            // A char literal is `'x'` or `'\..'`; anything else is a lifetime.
            let closes = if next == Some('\\') {
                chars[i + 2..]
                    .iter()
                    .take(10)
                    .position(|c| *c == '\'')
                    .map(|p| i + 3 + p)
            } else if chars.get(i + 2) == Some(&'\'') {
                Some(i + 3)
            } else {
                None
            };
            if let Some(end) = closes {
                for c in &chars[i..end] {
                    out.push_str(&fill(*c, '_'));
                }
                i = end;
            } else {
                out.push('\'');
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok(out)
}

/// Hash count of a raw-string opener at `at` (`r"`, `r#"`), if it is one.
fn raw_open(chars: &[char], at: usize) -> Option<usize> {
    let hashes = chars[at + 1..].iter().take_while(|c| **c == '#').count();
    (chars.get(at + 1 + hashes) == Some(&'"')).then_some(hashes)
}

fn line_at(text: &str, offset: usize) -> usize {
    text[..offset].matches('\n').count() + 1
}

/// Offset of the `}` closing the `{` at `open`, in masked text.
fn matching_brace(masked: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in masked.char_indices().skip_while(|(at, _)| *at < open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// Blank every `#[cfg(test)] mod name { .. }` (attributes may sit between).
fn without_test_modules(masked: &str) -> Result<String, String> {
    let mut text = masked.to_owned();
    let mut from = 0;
    while let Some(found) = text[from..].find("#[cfg(test)]") {
        let at = from + found;
        let mut rest = at + "#[cfg(test)]".len();
        // Skip further attributes and whitespace.
        loop {
            let trimmed = text[rest..].trim_start();
            rest = text.len() - trimmed.len();
            if trimmed.starts_with("#[") {
                let close = trimmed.find(']').ok_or("unclosed attribute")?;
                rest += close + 1;
            } else {
                break;
            }
        }
        let item = &text[rest..];
        let item = item.strip_prefix("pub ").unwrap_or(item);
        if item.starts_with("mod ") {
            let brace_or_semi = text[rest..].find(['{', ';']).map(|p| rest + p);
            match brace_or_semi {
                Some(open) if text.as_bytes()[open] == b'{' => {
                    let close = matching_brace(&text, open).ok_or_else(|| {
                        format!(
                            "line {}: unbalanced braces in a test module",
                            line_at(&text, open)
                        )
                    })?;
                    let blanked: String = text[at..=close]
                        .chars()
                        .map(|c| {
                            if c == '\n' {
                                "\n".to_owned()
                            } else {
                                " ".repeat(c.len_utf8())
                            }
                        })
                        .collect();
                    text.replace_range(at..=close, &blanked);
                }
                // `#[cfg(test)] mod tests;` lives in its own `tests.rs`.
                _ => {}
            }
        }
        from = at + 1;
    }
    Ok(text)
}

/// Names bound to a process `Command` by the file's `use` items.
fn command_names(masked: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut from = 0;
    while let Some(found) = masked[from..].find("use ") {
        let start = from + found;
        from = start + 4;
        let before = masked[..start].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(end) = masked[start..].find(';') else {
            continue;
        };
        let statement = &masked[start + 4..start + end];
        if !statement.contains("process") {
            continue;
        }
        let tokens: Vec<&str> = statement
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|t| !t.is_empty())
            .collect();
        for (index, token) in tokens.iter().enumerate() {
            if *token == "Command" {
                match (tokens.get(index + 1), tokens.get(index + 2)) {
                    (Some(&"as"), Some(alias)) => names.insert((*alias).to_owned()),
                    _ => names.insert("Command".to_owned()),
                };
            }
        }
    }
    names
}

/// The text of the call's argument list starting at the `(` at `open`.
fn call_argument(text: &str, open: usize) -> Option<&str> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices().skip_while(|(at, _)| *at < open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[open + 1..at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The executables `source` (at `path`, relative to `crates/`) starts through
/// a process `Command`, or every reason the scan cannot say.
fn executables_in(path: &str, source: &str) -> Result<BTreeSet<String>, Vec<String>> {
    let masked = mask(source).map_err(|e| vec![format!("{path}: {e}")])?;
    let code = without_test_modules(&masked).map_err(|e| vec![format!("{path}: {e}")])?;
    let names = command_names(&code);
    let mut found = BTreeSet::new();
    let mut errors = Vec::new();
    let mut from = 0;
    while let Some(found_at) = code[from..].find("::new(") {
        let new_at = from + found_at;
        from = new_at + 1;
        let receiver: String = code[..new_at]
            .chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let last = receiver.rsplit("::").next().unwrap_or("");
        let qualified = receiver.ends_with("process::Command");
        if !(qualified || names.contains(last)) {
            continue;
        }
        let open = new_at + "::new".len();
        let line = line_at(&code, new_at);
        let Some(argument) = call_argument(&code, open) else {
            errors.push(format!(
                "{path}:{line}: unbalanced process Command::new call"
            ));
            continue;
        };
        let original = call_argument(source, open).unwrap_or(argument).trim();
        if original.starts_with('"') && original.ends_with('"') && original.len() >= 2 {
            let name = &original[1..original.len() - 1];
            if ONLY_BY_ENTRY.contains(&name) {
                errors.push(format!(
                    "{path}:{line}: `{name}` is started only through its declared argument"
                ));
            }
            found.insert(name.to_owned());
        } else if let Some((_, _, name)) = KNOWN_ARGUMENTS
            .iter()
            .find(|(file, arg, _)| path.ends_with(file) && *arg == original)
        {
            found.insert((*name).to_owned());
        } else {
            errors.push(format!(
                "{path}:{line}: cannot resolve the executable `{original}` to a literal or a known argument"
            ));
        }
    }
    if errors.is_empty() {
        Ok(found)
    } else {
        Err(errors)
    }
}

/// FR-036-AC-8, CON-1.
#[trace("FR-036-AC-8", "FR-036-CON-1")]
#[test]
fn quoin_process_launches_match_the_declared_tool_policy() {
    let crates = workspace_root().join("crates");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap() {
        let krate = entry.unwrap().path();
        let name = krate.file_name().unwrap().to_string_lossy().into_owned();
        if !DEVELOPER_TOOLS.contains(&name.as_str()) && krate.join("src").is_dir() {
            rust_sources(&krate.join("src"), &mut files);
        }
    }
    files.retain(|f| f.file_name().is_none_or(|n| n != "tests.rs"));
    assert!(
        files.len() > 50,
        "the walk must reach the production sources"
    );
    let mut found = BTreeSet::new();
    let mut errors = Vec::new();
    for file in files {
        let relative = file.strip_prefix(&crates).unwrap().display().to_string();
        match executables_in(&relative, &std::fs::read_to_string(&file).unwrap()) {
            Ok(set) => found.extend(set),
            Err(mut e) => errors.append(&mut e),
        }
    }
    assert_eq!(errors, Vec::<String>::new());
    let expected: BTreeSet<String> = EXPECTED_EXECUTABLES
        .iter()
        .map(|n| (*n).to_owned())
        .collect();
    assert_eq!(found, expected);
}

fn injected(source: &str) -> Result<BTreeSet<String>, Vec<String>> {
    executables_in("quoin-x/src/lib.rs", source)
}

/// `fsl` is started for a monitoring session and nowhere else in Quoin.
#[trace("FR-036-AC-8", "FR-036-CON-1")]
#[test]
fn tc_1555_160_fsl_is_started_only_by_a_monitoring_session() {
    const SESSION: &str = "quoin-cli/src/evidence/monitor/run.rs";
    let launch = |argument: &str| format!("fn f() {{ std::process::Command::new({argument}); }}\n");
    for argument in ["fsl", "self.fsl"] {
        assert_eq!(
            executables_in(SESSION, &launch(argument)),
            Ok(BTreeSet::from(["fsl".to_owned()]))
        );
        for elsewhere in [
            "quoin-cli/src/evidence/monitor.rs",
            "quoin-cli/src/evidence/record.rs",
            "quoin-evidence/src/monitoring/session.rs",
        ] {
            let errors = executables_in(elsewhere, &launch(argument)).unwrap_err();
            assert_eq!(errors.len(), 1, "{elsewhere}: {errors:?}");
        }
    }
    for path in [SESSION, "quoin-cli/src/evidence/record.rs"] {
        let errors = executables_in(path, &launch("\"fsl\"")).unwrap_err();
        assert!(errors[0].contains("declared argument"), "{errors:?}");
    }
}

/// The check must be able to fail: each way the first version silently
/// dropped an executor now reports it.
#[trace("FR-036-AC-8", "FR-036-CON-1")]
#[test]
fn the_executable_check_sees_an_injected_binary() {
    let one = |s: &str| BTreeSet::from([s.to_owned()]);
    // A plain literal.
    let plain = "use std::process::Command;\nfn f() { Command::new(\"curl\"); }\n";
    assert_eq!(injected(plain), Ok(one("curl")));
    // (a) a `#[cfg(test)]` in a doc comment or string does not hide the rest.
    let hidden = "/// see #[cfg(test)]\nuse std::process::Command;\nconst S: &str = \"#[cfg(test)]\";\nfn f() { Command::new(\"curl\"); }\n";
    assert_eq!(injected(hidden), Ok(one("curl")));
    // ... while a real test module is excluded, and code after it is read.
    let real = "use std::process::Command;\n#[cfg(test)]\nmod tests { fn t() { Command::new(\"mkfifo\"); } }\nfn f() { Command::new(\"curl\"); }\n";
    assert_eq!(injected(real), Ok(one("curl")));
    // (b) grouped import in any order.
    let grouped = "use std::process::{Stdio, Command};\nfn f() { Command::new(\"curl\"); }\n";
    assert_eq!(injected(grouped), Ok(one("curl")));
    // (c) any alias.
    let aliased = "use std::process::{Command as Cmd, Stdio};\nfn f() { Cmd::new(\"curl\"); }\n";
    assert_eq!(injected(aliased), Ok(one("curl")));
    // Fully qualified, with no import.
    let qualified = "fn f() { std::process::Command::new(\"curl\"); }\n";
    assert_eq!(injected(qualified), Ok(one("curl")));
    // An executable it cannot resolve fails with file and line.
    let opaque = "use std::process::Command;\nfn f() {\n    Command::new(tool);\n}\n";
    let errors = injected(opaque).unwrap_err();
    assert!(errors[0].starts_with("quoin-x/src/lib.rs:3:"), "{errors:?}");
    // A file it cannot lex fails rather than being skipped.
    assert!(injected("fn f() { \"open\n").is_err());
    // clap's `Command` is not a process.
    assert_eq!(
        injected("use clap::Command;\nfn f() { Command::new(\"config\"); }\n"),
        Ok(BTreeSet::new())
    );
}
