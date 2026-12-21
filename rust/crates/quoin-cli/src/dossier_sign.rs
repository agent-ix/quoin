// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin dossier sign-export` and `verify-export`: a person signs an
//! exported submission bundle with their OpenSSH key, and anyone verifies it
//! against the signer list (FR-263).

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_export_sign::{SignRequest, sign, verify};

/// The largest check report read, in bytes.
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;

fn path_arg(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

pub(crate) fn sign_command() -> Command {
    Command::new("sign-export")
        .about("Sign an exported submission bundle with your OpenSSH key")
        .arg(
            path_arg(
                "bundle",
                "FILE",
                "The bundle `dossier export --submission` wrote",
            )
            .required(true),
        )
        .arg(path_arg("repo", "DIR", "The checkout it was exported from").default_value("."))
        .arg(path_arg("source-rev", "REV", "The revision it was exported from").required(true))
        .arg(
            path_arg(
                "profile",
                "PATH",
                "The submission profile's path in the repository",
            )
            .required(true),
        )
        .arg(
            path_arg(
                "report",
                "FILE",
                "The `dossier check --submission ... --json` report",
            )
            .required(true),
        )
        .arg(
            path_arg(
                "accept",
                "SECTION:ITEM",
                "Accept one unconfirmed client-supplied item; repeat for each",
            )
            .action(ArgAction::Append),
        )
        .arg(
            path_arg(
                "signer",
                "PRINCIPAL",
                "Your principal as the signer list names it",
            )
            .required(true),
        )
        .arg(
            path_arg(
                "key",
                "FILE",
                "Your private key, or the public key of a key in an agent or on a security key",
            )
            .required(true),
        )
}

pub(crate) fn verify_command() -> Command {
    Command::new("verify-export")
        .about("Verify a signed submission bundle against a signer list")
        .arg(
            path_arg(
                "bundle",
                "FILE",
                "The bundle; its .signature.json and .sig sit beside it",
            )
            .required(true),
        )
        .arg(
            path_arg(
                "allowed-signers",
                "FILE",
                "The OpenSSH allowed-signers list",
            )
            .required(true),
        )
        .arg(path_arg(
            "repo",
            "DIR",
            "A checkout, to also check the profile at the source commit",
        ))
}

fn refused(code: &str, message: String) -> Response {
    Response {
        payload: serde_json::Value::Null,
        diagnostics: vec![Diagnostic {
            code: code.to_owned(),
            message,
            context: BTreeMap::new(),
        }],
        outcome: Outcome::Refused,
    }
}

fn text<'a>(arguments: &'a ArgMatches, name: &str) -> &'a str {
    arguments.get_one::<String>(name).map_or("", String::as_str)
}

pub(crate) fn run_sign(arguments: &ArgMatches) -> Result<Response, String> {
    let report_path = text(arguments, "report");
    let report = match std::fs::metadata(report_path) {
        Ok(meta) if meta.len() <= MAX_REPORT_BYTES => std::fs::read_to_string(report_path),
        Ok(_) => {
            return Ok(refused(
                "sign.bad_input",
                format!("{report_path}: too large"),
            ));
        }
        Err(error) => Err(error),
    };
    let report = match report {
        Ok(report) => report,
        Err(error) => return Ok(refused("sign.bad_input", format!("{report_path}: {error}"))),
    };
    let accept = arguments
        .get_many::<String>("accept")
        .into_iter()
        .flatten()
        .cloned()
        .collect::<Vec<_>>();
    let repo = PathBuf::from(text(arguments, "repo"));
    let bundle = PathBuf::from(text(arguments, "bundle"));
    let key = PathBuf::from(text(arguments, "key"));
    match sign(&SignRequest {
        repo: &repo,
        bundle: &bundle,
        source_rev: text(arguments, "source-rev"),
        profile: text(arguments, "profile"),
        report: &report,
        accept: &accept,
        signer: text(arguments, "signer"),
        key: &key,
    }) {
        Ok(signed) => Ok(Response::ok(serde_json::json!({
            "rendered": format!("{}\n{}\n", signed.manifest.display(), signed.signature.display())
        }))),
        Err(error) => Ok(refused(error.code(), error.to_string())),
    }
}

pub(crate) fn run_verify(arguments: &ArgMatches) -> Result<Response, String> {
    let bundle = PathBuf::from(text(arguments, "bundle"));
    let signers = PathBuf::from(text(arguments, "allowed-signers"));
    let repo = arguments.get_one::<String>("repo").map(PathBuf::from);
    match verify(&bundle, &signers, repo.as_deref()) {
        Ok(result) => {
            let rendered = format!(
                "{}\n",
                canonical_json(&result).map_err(|error| error.to_string())?
            );
            if result.status == "verified" {
                Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
            } else {
                Ok(Response {
                    payload: serde_json::json!({ "rendered": rendered }),
                    diagnostics: vec![Diagnostic {
                        code: "sign.not_verified".to_owned(),
                        message: format!(
                            "signature valid: {}; changed: {}",
                            result.signature_valid,
                            if result.changed.is_empty() {
                                "none".to_owned()
                            } else {
                                result.changed.join(", ")
                            }
                        ),
                        context: BTreeMap::new(),
                    }],
                    outcome: Outcome::Refused,
                })
            }
        }
        Err(error) => Ok(refused(error.code(), error.to_string())),
    }
}
