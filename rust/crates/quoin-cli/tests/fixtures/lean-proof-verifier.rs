// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! External verifier double for the Lean proof intake and view test.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        std::env::args().skip(1).collect::<Vec<_>>(),
        ["execution-observation-verify", "--request", "-"]
    );
    let mut request = String::new();
    io::stdin().read_to_string(&mut request)?;
    let executable = std::env::current_exe()?;
    let directory = executable.parent().ok_or("verifier fixture directory")?;
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("verification-requests.jsonl"))?;
    writeln!(log, "{request}")?;
    io::stdout().write_all(&fs::read(directory.join("verified.json"))?)?;
    Ok(())
}
