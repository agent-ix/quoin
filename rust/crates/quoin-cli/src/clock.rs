// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin clock`: the reports a CRA, NIS2 or CIP-008 case asks for, when each
//! is due and what each must contain (FR-262).

use std::collections::BTreeMap;

use clap::{Arg, ArgAction, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use quoin_clock::{DEFAULT_PACK_DATA, RecordStatus, read_record_with_pack_files, render_markdown};
use quoin_core::protocol::{Diagnostic, Response, canonical_json};
use quoin_store::read_regular_file_bounded;

/// The one-line summary, shared by the grammar and the root help catalogue.
pub(crate) const ABOUT: &str =
    "List the reports a CRA, NIS2 or CIP-008 case asks for and when each is due.";

/// The largest case or incident file read, in bytes.
const MAX_INPUT_BYTES: u64 = 1024 * 1024;

pub(crate) fn command() -> Command {
    Command::new("clock")
        .about(ABOUT)
        .arg(
            Arg::new("case")
                .value_name("INCIDENT")
                .index(1)
                .required(true)
                .help("Incident id; reads spec/incidents/<id>.md from the current directory"),
        )
        .arg(
            Arg::new("incident")
                .long("incident")
                .value_name("FILE")
                .help("Incident record file (defaults to spec/incidents/<id>.md)"),
        )
        .arg(
            Arg::new("pack-module")
                .long("pack-module")
                .value_name("DIR")
                .help("Module installation root (defaults to IX_FILAMENT_MODULES_PATH or IX_HOME)"),
        )
        .arg(
            Arg::new("pack-data")
                .long("pack-data")
                .value_name("FILE")
                .help(
                    "External reporting data JSON (defaults to spec/packs/reporting-rules-v1.json)",
                ),
        )
        .arg(
            Arg::new("as-of").long("as-of").value_name("INSTANT").help(
                "Override the read instant, YYYY-MM-DDTHH:MM[:SS]Z (defaults to current UTC)",
            ),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .action(ArgAction::SetTrue)
                .help("Emit the quoin.reporting-clock/v1 result as JSON instead of Markdown"),
        )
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

fn read_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = read_regular_file_bounded(path, MAX_INPUT_BYTES)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    String::from_utf8(bytes).map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    run_at(arguments, std::path::Path::new("."), current_utc())
}

fn run_at(
    arguments: &ArgMatches,
    cwd: &std::path::Path,
    default_as_of: String,
) -> Result<Response, String> {
    let text = |name: &str| arguments.get_one::<String>(name).map(String::as_str);
    let incident_id = text("case").unwrap_or_default();
    let default_path = cwd.join(format!("spec/incidents/{incident_id}.md"));
    let incident_path = text("incident")
        .map(std::path::PathBuf::from)
        .unwrap_or(default_path);
    let record_text = match read_file(&incident_path) {
        Ok(text) => text,
        Err(message) => return Ok(refused("clock.bad_input", message)),
    };
    let as_of = text("as-of").map(str::to_owned).unwrap_or(default_as_of);
    let pack_module = text("pack-module").map(std::path::Path::new);
    let default_pack = cwd.join(DEFAULT_PACK_DATA);
    let pack_data = text("pack-data")
        .map(std::path::PathBuf::from)
        .unwrap_or(default_pack);
    match read_record_with_pack_files(&record_text, &as_of, pack_module, &pack_data) {
        Ok(result) => {
            if result.incident != incident_id {
                return Ok(refused(
                    "clock.bad_input",
                    format!(
                        "requested incident {incident_id}, but {} contains {}",
                        incident_path.display(),
                        result.incident
                    ),
                ));
            }
            if result.status == RecordStatus::Unresolved {
                let rendered = if arguments.get_flag("json") {
                    format!(
                        "{}\n",
                        canonical_json(&result).map_err(|error| error.to_string())?
                    )
                } else {
                    format!(
                        "# Reporting clock for {}\n\nUnresolved: {}. Record the regime applicability decision, decision maker, and aware-at time in `## Reporting clock`.\n",
                        result.incident,
                        result.unresolved.join(", ")
                    )
                };
                return Ok(Response::ok(serde_json::json!({ "rendered": rendered })));
            }
            let rendered = if arguments.get_flag("json") {
                format!(
                    "{}\n",
                    canonical_json(&result).map_err(|error| error.to_string())?
                )
            } else {
                result
                    .clock
                    .as_ref()
                    .map(render_markdown)
                    .unwrap_or_default()
            };
            Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
        }
        Err(error) => Ok(refused(error.code(), error.to_string())),
    }
}

fn current_utc() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

#[cfg(test)]
mod tests {
    use super::{command, current_utc, run_at};
    use ix_trace_rs::trace;

    #[test]
    #[trace("FR-262-AC-7")]
    fn command_uses_default_incident_path_and_current_utc() {
        let root = std::env::temp_dir().join(format!("quoin-clock-cli-{}", std::process::id()));
        let incidents = root.join("spec/incidents");
        std::fs::create_dir_all(&incidents).expect("incident dir");
        let packs = root.join("spec/packs");
        std::fs::create_dir_all(&packs).expect("pack dir");
        let record = "---\nid: INC-7\ntype: incident\nreporting_clock_schema: quoin.reporting-clock/v1\n---\n## Reporting clock\n\n| Field | Value |\n|---|---|\n| Regime | nis2-significant-incident |\n| Applicability decided by | Ada |\n| Aware at | 2026-12-01T09:00Z |\n";
        std::fs::write(incidents.join("INC-7.md"), record).expect("write incident");
        let source_pack = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../spec/packs/reporting-rules-v1.json");
        std::fs::copy(source_pack, packs.join("reporting-rules-v1.json")).expect("copy pack");
        let module = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../quoin-clock/tests/fixtures/cra-module");
        let args = command()
            .try_get_matches_from([
                "clock",
                "INC-7",
                "--pack-module",
                module.to_str().expect("module path"),
                "--json",
            ])
            .expect("valid arguments");
        let before = current_utc();
        let response = run_at(&args, &root, current_utc()).expect("clock command");
        let after = current_utc();
        let rendered = response.payload["rendered"]
            .as_str()
            .expect("rendered JSON");
        let output: serde_json::Value = serde_json::from_str(rendered).expect("clock JSON");
        let as_of = output["as_of"].as_str().expect("as_of");
        assert!(as_of >= before.as_str() && as_of <= after.as_str());
        assert_eq!(output["incident"], "INC-7");
        std::fs::remove_dir_all(root).expect("remove temp root");
    }
}
