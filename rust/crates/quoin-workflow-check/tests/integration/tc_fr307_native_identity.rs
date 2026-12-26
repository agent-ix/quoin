// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Exercise the real operator entry point with a Rust launch recorder.

use std::{fs, process::Command};

use ix_trace_rs::trace;

#[trace("FR-307-AC-7")]
#[test]
fn native_identity_stops_before_launch_and_never_exposes_partial_packages()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("recorder.rs");
    let writer = root.join("ix-module-release");
    let program = root.join("quoin");
    let launched = root.join("launched");
    let written = root.join("written");
    let destination = root.join("published");
    fs::write(
        &source,
        r#"
fn main() -> std::io::Result<()> {
    use std::{env, fs, path::PathBuf};
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--version")) {
        fs::write(env::var_os("PROBE").unwrap(), "")?;
        println!("0.53.0-138-g603f0d612");
        return Ok(());
    }
    fs::write(env::var_os("WRITES").unwrap(), "")?;
    let out = PathBuf::from(args.nth(3).unwrap());
    fs::create_dir_all(&out)?;
    let path = out.join(format!("quoin-0.53.0-138-g603f0d612-{}-{}.tar",
        env::consts::OS, env::consts::ARCH));
    fs::write(path, b"broken tar")?;
    if env::var_os("FAIL_WRITER").is_some() {
        std::process::exit(1);
    }
    Ok(())
}
"#,
    )?;
    assert!(
        Command::new("rustc")
            .arg(source)
            .arg("-o")
            .arg(&writer)
            .status()?
            .success()
    );
    let invoke = |version: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quoin-workflow-check"));
        command
            .env("PATH", root)
            .env("PROBE", &launched)
            .env("WRITES", &written)
            .args(["module-package", version])
            .arg(&program)
            .arg(&destination);
        command
    };
    let exact = "0.53.0-138-g603f0d612";
    let mut foreign = fs::read(&writer)?;
    // Change the native machine field without changing the executable format.
    if cfg!(target_os = "macos") {
        foreign
            .get_mut(4..8)
            .ok_or("short Mach-O")?
            .copy_from_slice(&object::macho::CPU_TYPE_X86_64.to_le_bytes());
    } else {
        let machine = if cfg!(target_arch = "x86_64") {
            object::elf::EM_AARCH64
        } else {
            object::elf::EM_X86_64
        };
        foreign
            .get_mut(18..20)
            .ok_or("short ELF")?
            .copy_from_slice(&machine.to_le_bytes());
    }
    fs::copy(&writer, &program)?;
    fs::write(&program, foreign)?;
    let refusal = invoke(exact).output()?;
    assert!(
        String::from_utf8_lossy(&refusal.stderr).contains("native module runner"),
        "{refusal:?}"
    );
    assert!(!launched.exists());
    fs::write(&program, b"invalid ELF")?;
    let malformed = invoke(exact).output()?;
    assert!(String::from_utf8_lossy(&malformed.stderr).contains("invalid native Quoin"));
    assert!(!launched.exists());
    fs::copy(&writer, &program)?;
    let mismatch = invoke("0.54.0").output()?;
    assert!(!mismatch.status.success());
    assert!(launched.exists());
    assert!(!written.exists());
    assert!(!destination.exists());

    let failure = invoke(exact).env("FAIL_WRITER", "1").output()?;
    assert!(String::from_utf8_lossy(&failure.stderr).contains("ix-module-release package failed"));
    assert!(written.exists());
    assert!(!destination.exists());
    fs::remove_file(&written)?;
    let invalid = invoke(exact).output()?;
    assert!(!invalid.status.success());
    assert!(written.exists());
    assert!(!destination.exists());
    Ok(())
}
