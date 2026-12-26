// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The evidence-store adapter for `quoin evidence export-test-result` (FR-185).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use clap::{Arg, ArgMatches, Command};
use ix_cli_kit::exit::Outcome;
use ix_trace_rs::implements;
use quoin_core::protocol::{Diagnostic, Response};
use quoin_evidence::export::provenance::{Provenance, check_signed_subjects, read_provenance};
use quoin_evidence::export::test_result::{
    ExportError, ExportScope, build_statement, check_subject,
};
use quoin_evidence::monitoring::{MonitoringReport, SeriesReport, SessionFault, judge_sessions};
use quoin_evidence::source::DiskEvidence;
use quoin_evidence::store::{
    attested_files, dated_ahead, latest_runs, read_bindings, read_sessions,
};
use quoin_evidence::types::{Binding, RunRecord};
use quoin_store::store::{Content, StorePath, publish};
use serde_json::Value;

use super::required;

pub(super) fn command() -> Command {
    Command::new("export-test-result")
        .about("Export retained test evidence as an in-toto Test Result statement")
        .arg(
            Arg::new("subject")
                .long("subject")
                .value_name("FILE")
                .help(
                    "JSON array of in-toto subjects with SHA-256 digests and revision annotations",
                )
                .required(true),
        )
        .arg(
            Arg::new("execution-provenance")
                .long("execution-provenance")
                .required(true),
        )
        .arg(Arg::new("output").long("output").required(true))
        .arg(
            Arg::new("evidence-dir")
                .long("evidence-dir")
                .default_value("spec/evidence"),
        )
}

#[implements("FR-185-AC-11", "FR-185-AC-17")]
pub(super) fn run(arguments: &ArgMatches) -> Result<Response, String> {
    let subject_path = required(arguments, "subject")?;
    let output_path = PathBuf::from(required(arguments, "output")?);
    let evidence_path = PathBuf::from(
        arguments
            .get_one::<String>("evidence-dir")
            .map_or("spec/evidence", String::as_str),
    );

    let subject_bytes = match std::fs::read(&subject_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Ok(refused(
                "evidence_subject_invalid",
                format!("cannot read {subject_path}: {error}"),
            ));
        }
    };
    let subject: Value = match serde_json::from_slice(&subject_bytes) {
        Ok(subject) => subject,
        Err(error) => {
            return Ok(refused(
                "evidence_subject_invalid",
                format!("{subject_path}: {error}"),
            ));
        }
    };
    if let Err(error) = check_subject(subject.clone()) {
        return Ok(refused("evidence_subject_invalid", error.to_string()));
    }

    let provenance_path = required(arguments, "execution-provenance")?;
    let suites_path = evidence_path.join("suites.md");
    let provenance = match read_provenance_files(&provenance_path, &suites_path) {
        Ok(provenance) => provenance,
        Err(message) => return Ok(refused("evidence_provenance_invalid", message)),
    };
    if let Err(error) = check_signed_subjects(&subject, &provenance) {
        return Ok(refused("evidence_provenance_invalid", error.to_string()));
    }

    let source = DiskEvidence::at_path(&evidence_path);
    let bindings_path = evidence_path.join("bindings.json");
    if !bindings_path.is_file() {
        return Ok(store_invalid(format!(
            "{} is missing",
            bindings_path.display()
        )));
    }
    let bindings = match read_bindings(&source) {
        Ok(file) => file.bindings,
        Err(error) => {
            return Ok(store_invalid(format!(
                "{}: {error}",
                bindings_path.display()
            )));
        }
    };
    let monitoring = match read_monitoring(&source, &evidence_path, &bindings, &provenance.criteria)
    {
        Ok(monitoring) => monitoring,
        Err(message) => return Ok(store_invalid(message)),
    };

    let runs = match bound_runs(&evidence_path, &provenance) {
        Ok(runs) => runs,
        Err(message) => return Ok(store_invalid(message)),
    };
    let scope = ExportScope {
        source_revision: &provenance.source_revision,
        required: &provenance.required,
        source: &provenance.source,
        monitoring: Some(&monitoring),
    };
    let statement = match build_statement(subject, &bindings, &runs, scope) {
        Ok(statement) => statement,
        Err(error @ ExportError::Subject(_)) => {
            return Ok(refused("evidence_subject_invalid", error.to_string()));
        }
        Err(error) => return Ok(refused("evidence_provenance_invalid", error.to_string())),
    };
    let serialized = serde_json::to_string(&statement).map_err(|error| error.to_string())?;
    let value =
        quoin_store::parse_strict_json_str(&serialized).map_err(|error| error.to_string())?;
    let bytes = quoin_store::canonical_bytes(&value).map_err(|error| error.to_string())?;
    if let Err(error) = publish_output(&output_path, &bytes) {
        return Ok(output_failed(error));
    }
    let mut diagnostics = held_back(&monitoring, &provenance);
    diagnostics.extend(rests_on(&monitoring, &statement.predicate.passed_tests));
    Ok(Response {
        diagnostics,
        ..Response::ok(serde_json::json!({
            "rendered": format!("Exported in-toto Test Result statement to {}", output_path.display())
        }))
    })
}

/// The state of the monitoring sessions, once every run of the store was read.
/// `criteria` are those of the signed Test Matrix, which is complete.
#[implements("FR-185-AC-17", "FR-185-AC-18", "FR-280-AC-29")]
fn read_monitoring(
    source: &DiskEvidence,
    evidence: &Path,
    bindings: &[Binding],
    criteria: &BTreeSet<String>,
) -> Result<MonitoringReport, String> {
    let mut skipped = Vec::new();
    // Read only to refuse an unreadable store; the runs the statement rests on
    // are the ones the provenance binds by digest.
    latest_runs(source, &mut skipped)
        .map_err(|error| format!("{}: {error}", evidence.display()))?;
    let ahead = dated_ahead(source).map_err(|error| error.to_string())?;
    if let Some(path) = ahead.first() {
        return Err(format!(
            "{}: the record is dated ahead of this clock",
            evidence.join(path).display()
        ));
    }
    let sessions = read_sessions(source).map_err(|error| error.to_string())?;
    // A session that cannot be read fails its obligation and not the export.
    skipped.retain(|path| !sessions.sessions.iter().any(|session| session.run == *path));
    // An attestation that cannot be read refuses the export of a store with
    // sessions, as it stops the audit.
    if !sessions.sessions.is_empty() {
        attested_files(source).map_err(|error| error.to_string())?;
    }
    let known = criteria.iter().map(String::as_str).collect();
    // This command reads no git state, so it knows of no closed violation.
    let monitoring =
        judge_sessions(&sessions, bindings, &[], &known).map_err(|stop| stop.to_string())?;
    match skipped.first() {
        Some(path) => Err(format!(
            "{}: invalid run record",
            evidence.join(path).display()
        )),
        None => Ok(monitoring),
    }
}

/// One diagnostic for each required obligation that a monitoring session keeps
/// out of `passedTests`: the predicate has no member for a reason.
#[implements("FR-185-AC-17")]
fn held_back(monitoring: &MonitoringReport, provenance: &Provenance) -> Vec<Diagnostic> {
    provenance
        .required
        .iter()
        .filter_map(|obligation| {
            let faults: Vec<&SessionFault> = monitoring.faults_of(obligation).collect();
            let lost = monitoring.series_of(obligation);
            let lost: Vec<&SeriesReport> = lost.filter(|it| !it.lost.is_empty()).collect();
            let timestamp = faults.first().and_then(|fault| fault.timestamp.as_ref());
            let suite = faults.first().map(|fault| &fault.suite);
            let suite = suite.or_else(|| lost.first().map(|series| &series.suite))?;
            let context = [
                ("obligation", Some(obligation)),
                ("suite", Some(suite)),
                ("timestamp", timestamp),
            ];
            let named = faults.iter().map(ToString::to_string);
            let lost = lost.iter().map(|series| {
                format!(
                    "the monitoring of {} lost events: {}",
                    series.suite,
                    series.lost.join(", ")
                )
            });
            let named: Vec<String> = named.chain(lost).collect();
            Some(Diagnostic {
                code: "monitoring-session".to_owned(),
                message: format!("{obligation} is not in passedTests: {}", named.join("; ")),
                context: context
                    .into_iter()
                    .filter_map(|(name, value)| Some((name.to_owned(), value?.clone())))
                    .collect(),
            })
        })
        .collect()
}

/// One diagnostic for each suite of sessions that a passed obligation rests on: the
/// statement does not say which rule judged it, and two suites can have two.
#[implements("FR-185-AC-19")]
fn rests_on(monitoring: &MonitoringReport, passed: &[String]) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for series in passed.iter().flat_map(|id| monitoring.series_of(id)) {
        let rules = series.rules.iter().map(|rule| {
            let version = &rule.version;
            format!(
                "clause {}, rule {}, request {}",
                version.clause, version.digest, version.request_digest
            )
        });
        let rules: Vec<String> = rules.collect();
        diagnostics.push(Diagnostic {
            code: "monitoring-rule".to_owned(),
            message: format!(
                "{} is in passedTests and rests on the monitoring sessions of {}: {}",
                series.obligation,
                series.suite,
                rules.join("; ")
            ),
            context: BTreeMap::from([
                ("obligation".to_owned(), series.obligation.clone()),
                ("suite".to_owned(), series.suite.clone()),
            ]),
        });
    }
    diagnostics
}

fn read_provenance_files(provenance_path: &str, suites_path: &Path) -> Result<Provenance, String> {
    let envelope = fs::read(provenance_path)
        .map_err(|error| format!("cannot read {provenance_path}: {error}"))?;
    let suites = fs::read(suites_path)
        .map_err(|error| format!("cannot read {}: {error}", suites_path.display()))?;
    read_provenance(&envelope, &suites).map_err(|error| format!("{provenance_path}: {error}"))
}

/// The run records the provenance binds, each read from its recorded path and
/// compared with its signed digest. A suite whose signed digest is `null`, or
/// that the provenance does not list, has no run.
fn bound_runs(evidence: &Path, provenance: &Provenance) -> Result<Vec<RunRecord>, String> {
    let mut runs = Vec::new();
    for expected in &provenance.runs {
        let Some(digest) = &expected.sha256 else {
            continue;
        };
        let path = evidence.join(&expected.record_path);
        let bytes = fs::read(&path).map_err(|error| {
            format!(
                "{}: run record named by the provenance is unreadable: {error}",
                path.display()
            )
        })?;
        if quoin_store::attachment::sha256_hex(&bytes) != *digest {
            return Err(format!(
                "{}: run record does not match its signed digest",
                path.display()
            ));
        }
        let run: RunRecord = serde_json::from_slice(&bytes)
            .map_err(|error| format!("{}: invalid run record: {error}", path.display()))?;
        if run.suite.as_str() != expected.suite {
            return Err(format!(
                "{}: run record is for suite {}, provenance names {}",
                path.display(),
                run.suite.as_str(),
                expected.suite
            ));
        }
        runs.push(run);
    }
    Ok(runs)
}

fn publish_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    publish_output_with(path, || {
        publish(
            &StorePath::Named(path.to_path_buf()),
            Content::Artifact(bytes),
        )
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", path.display()))
    })
}

fn publish_output_with(
    path: &Path,
    publish: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "{}: cannot create output directory: {error}",
            parent.display()
        )
    })?;
    let backup = backup_existing(path, parent)?;
    if let Err(publish_error) = publish() {
        return Err(rollback_output(path, parent, backup)
            .err()
            .map_or(publish_error.clone(), |rollback_error| {
                format!("{publish_error}; rollback failed: {rollback_error}")
            }));
    }
    if let Some(backup) = backup
        && let Err(error) = fs::remove_file(&backup)
    {
        let publish_error = format!(
            "{}: cannot remove output rollback file {}: {error}",
            path.display(),
            backup.display()
        );
        return Err(rollback_output(path, parent, Some(backup))
            .err()
            .map_or(publish_error.clone(), |rollback_error| {
                format!("{publish_error}; rollback failed: {rollback_error}")
            }));
    }
    Ok(())
}

fn backup_existing(path: &Path, parent: &Path) -> Result<Option<PathBuf>, String> {
    static NEXT_BACKUP: AtomicU64 = AtomicU64::new(0);
    if path.file_name().is_none() {
        return Err(format!("{}: output path has no file name", path.display()));
    }
    for _ in 0..16 {
        let sequence = NEXT_BACKUP.fetch_add(1, Ordering::Relaxed);
        let backup = parent.join(format!(".quoin-test-result-rollback-{sequence}"));
        match fs::hard_link(path, &backup) {
            Ok(()) => return Ok(Some(backup)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "{}: cannot preserve existing output: {error}",
                    path.display()
                ));
            }
        }
    }
    Err(format!(
        "{}: cannot allocate output rollback path",
        path.display()
    ))
}

fn rollback_output(path: &Path, parent: &Path, backup: Option<PathBuf>) -> Result<(), String> {
    match backup {
        Some(backup) => fs::rename(&backup, path).map_err(|error| {
            format!(
                "cannot restore {} from {}: {error}",
                path.display(),
                backup.display()
            )
        })?,
        None => match fs::remove_file(path) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            Err(error) => return Err(format!("cannot remove {}: {error}", path.display())),
        },
    }
    quoin_store::store::fsync_directory(parent)
        .map_err(|error| format!("cannot sync rollback in {}: {error}", parent.display()))
}

fn refused(code: &str, message: String) -> Response {
    failure(Outcome::Refused, code, message)
}

fn store_invalid(message: String) -> Response {
    failure(Outcome::Invalid, "evidence_store_invalid", message)
}

fn output_failed(message: String) -> Response {
    failure(Outcome::Internal, "evidence_output_write_failed", message)
}

fn failure(outcome: Outcome, code: &str, message: String) -> Response {
    Response {
        payload: Value::Null,
        diagnostics: vec![Diagnostic {
            code: code.to_owned(),
            message,
            context: BTreeMap::new(),
        }],
        outcome,
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "temporary output fixtures identify setup failures directly"
)]
mod tests {
    use super::publish_output_with;
    use ix_trace_rs::trace;
    use std::fs;

    #[trace("FR-185-AC-3")]
    #[test]
    fn a_post_publish_error_removes_a_new_output() {
        let root = tempfile::tempdir().expect("temporary directory");
        let output = root.path().join("statement.json");
        let result = publish_output_with(&output, || {
            let temporary = root.path().join("temporary.json");
            fs::write(&temporary, b"published").expect("simulated temporary");
            fs::rename(temporary, &output).expect("simulated rename");
            Err("directory fsync failed".to_owned())
        });
        assert!(result.is_err());
        assert!(!output.exists());
    }

    #[trace("FR-185-AC-3")]
    #[test]
    fn a_post_publish_error_restores_an_existing_output() {
        let root = tempfile::tempdir().expect("temporary directory");
        let output = root.path().join("statement.json");
        fs::write(&output, b"original").expect("original output");
        let result = publish_output_with(&output, || {
            let temporary = root.path().join("temporary.json");
            fs::write(&temporary, b"replacement").expect("simulated temporary");
            fs::rename(temporary, &output).expect("simulated rename");
            Err("directory fsync failed".to_owned())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(output).expect("restored output"), b"original");
    }
}
