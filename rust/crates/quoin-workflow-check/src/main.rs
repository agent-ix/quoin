// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! Release checks exercise the actual packaged binary and published ix-flow.
//! Audit inventories receipts without validating or rewriting historical evidence.

mod assurance_handoff;
mod audit;
mod breaks;
mod customer_journey;
mod inventory;
mod module_package;
#[cfg(test)]
mod module_package_tests;
mod mutation;
mod platform_evidence;
mod release_run;
mod selftest_container;
mod smoke;

use std::process::ExitCode;

type Result<T> = std::result::Result<T, String>;

fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [operation, version, program, destination] if operation == "module-package" => {
            module_package::run(version, program, destination)
        }
        [operation, repo] if operation == "inventory" => inventory::run(repo),
        [operation, repo, names @ ..] if operation == "breaks" => breaks::run(repo, names),
        [operation, repo, output, rest @ ..] if operation == "mutation" => {
            mutation::run(repo, output, rest)
        }
        [operation] if operation == "selftest-container" => selftest_container::run(),
        [operation, stack, output] if operation == "customer-journey" => customer_journey::run(stack, output),
        [operation, binary, runner, plugin] if operation == "smoke" => smoke::run(binary, runner, plugin),
        [operation, state, repos @ ..] if operation == "audit" => audit::run(state, repos),
        [operation, request] if operation == "assurance-handoff" => assurance_handoff::run(request),
        [operation, run, tag_commit, tag, run_id, attempt, repository, artifacts, report_html, workflow_id]
            if operation == "release-run" =>
        {
            release_run::run(&release_run::RunArguments {
                run_json_path: run,
                tag_commit_sha_path: tag_commit,
                tag,
                expected_run_id: run_id,
                expected_attempt: attempt,
                repository,
                artifact_root: artifacts,
                report_html_path: report_html,
                expected_workflow_id_path: workflow_id,
            })
        }
        [operation, target, tag, commit, run_id, attempt, binary, archive, smoke_status, smoke_log, selftest_status, selftest_result, output]
            if operation == "platform-evidence" =>
        {
            platform_evidence::run(&platform_evidence::Arguments {
                target,
                tag,
                commit,
                run_id,
                attempt,
                binary,
                archive,
                smoke_status,
                smoke_log,
                selftest_status,
                selftest_result,
                output,
            })
        }
        _ => Err("usage: quoin-workflow-check module-package <version> <native-quoin> <new-directory> | inventory <repo> | breaks <repo> [--check | <name>...] | mutation <repo> <new-output-directory> [<cargo-mutants-argument>...] | smoke <quoin-executable> <ix-flow.js> <quoin-plugin-directory> | audit <state-directory> <repo>... | release-run <run-json> <tag-commit-sha-file> <tag> <run-id> <run-attempt> <repository> <artifact-root> <report-html-output> <expected-workflow-id-file> | platform-evidence <target> <tag> <commit> <run-id> <run-attempt> <binary> <archive> <smoke-status> <smoke-log-or-dash> <selftest-status> <selftest-result-or-dash> <output> | assurance-handoff <request.json> | customer-journey <stack-file> <new-output-directory> | selftest-container".to_owned()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn require(condition: bool, detail: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(detail.into())
    }
}
