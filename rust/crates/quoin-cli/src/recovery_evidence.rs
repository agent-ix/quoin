// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! CLI entry point for the drill evidence query (FR-306).

use std::path::PathBuf;

use clap::{Arg, ArgMatches, Command, value_parser};
use ix_trace_rs::implements;
use quoin_core::protocol::Response;
use quoin_core::recovery::{drill_evidence, read_signers};
use quoin_quire::{PayloadLimit, payload};

use crate::recovery::{arguments, question};

pub(crate) const ABOUT: &str = "Say which clauses a signed recovery drill is evidence for.";

/// The largest signers file that is read.
const SIGNERS_LIMIT: u64 = 1 << 20;

pub(crate) fn command() -> Command {
    arguments(Command::new("recovery-evidence").about(ABOUT))
        .arg(
            Arg::new("signers")
                .long("signers")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .required(true)
                .help("The trusted keys, as an OpenSSH allowed_signers file"),
        )
        .after_long_help(concat!(
            "SIGNING A DRILL\n",
            "  Sign the finished record, which ends with one newline, for the drilled system:\n",
            "    ssh-keygen -Y sign -f KEY -n quoin-recovery-drill:ix://ORG/REPO/SYSTEM drill.md\n",
            "  Then add to the end of drill.md the heading `## Signature` and, in a ``` block,\n",
            "  the content of drill.md.sig. Nothing may follow that block.\n",
            "  A client's own restore result is a drill with record_source: imported, signed\n",
            "  the same way with the client's key.\n\n",
            "TRUSTED KEYS\n",
            "  One line for each key: NAME [namespaces=\"...\"] ssh-ed25519 AAAA...\n",
            "  Only ed25519 keys and the namespaces option are read. Keep the file outside the\n",
            "  repositories that are asked about.\n\n",
            "RESULT\n",
            "  JSON. counted is the one drill that is evidence: the latest drill of the system,\n",
            "  signed by a trusted key, passed, in effect and without a gap. drills gives the\n",
            "  reasons why each other one does not count. clauses names every clause that asks\n",
            "  for a drill, and the parts it still misses. No clause is ever said to be met:\n",
            "  decision is for_a_person.\n",
            "  The signature covers the drill record only. counted.unsigned_records lists the\n",
            "  records that were read beside it; nobody signed them.",
        ))
}

#[implements("FR-306-AC-3", "FR-306-AC-7")]
pub(crate) fn run(matches: &ArgMatches) -> Result<Response, String> {
    let path = matches
        .get_one::<PathBuf>("signers")
        .ok_or("missing --signers")?;
    let unreadable =
        |error: std::io::Error| format!("invalid_signers: {}: {error}", path.display());
    let metadata = std::fs::metadata(path).map_err(unreadable)?;
    if !metadata.is_file() || metadata.len() > SIGNERS_LIMIT {
        return Err(format!(
            "invalid_signers: {} is no file of at most {SIGNERS_LIMIT} bytes",
            path.display()
        ));
    }
    let signers = read_signers(&std::fs::read_to_string(path).map_err(unreadable)?)
        .map_err(|error| error.to_string())?;
    let (corpus, system, as_of) = question(matches)?;
    let report =
        drill_evidence(&corpus, &system, &as_of, &signers).map_err(|error| error.to_string())?;
    let rendered = payload::encode("recovery evidence report", &report, PayloadLimit::DEFAULT)
        .map_err(|error| error.to_string())?;
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}
