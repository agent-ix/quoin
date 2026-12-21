// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! `quoin soup report` (FR-144): one row per `soup_record`, the advisories
//! attached to it (FR-142) and its support (FR-143).
//!
//! The report is a view. It reads the records below `--records`, the retained
//! scans, the stored discharge facts (through the `--binding` report) and the
//! optional `--support` file, and it writes nothing. A value no input stated
//! is `unknown` or `not stated`; nothing is scored or defaulted (NFR-030).

mod dossier;
mod render;
pub(crate) mod snapshot;
pub use dossier::{DossierRow, DossierSource, dossier_source};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::ArgMatches;
use ix_trace_rs::implements;
use quoin_compliance::DischargeReport;
use quoin_core::protocol::Response;
use quoin_evidence::DiskEvidence;
use quoin_evidence::store::latest_scans;
use serde_json::{Map, Value};

use super::advisory::{self, RecordJoin, ScanState, Unmatched, VexScanState};
use super::plan;
use super::policy::{self, LicenceState, PolicyUnmatched, RecordPolicy};
use super::support::{
    Evaluation, RecordSupport, SupportError, SupportFile, as_of_date, parse_support, record_support,
};
use super::{Existing, Stop, arg, read_all_records, refuse};
use quoin_compliance::runtime::dispatch;
use quoin_core::error::CoreErrorCode;
use quoin_core::runtime::RuntimeSettings;

/// A support file larger than this is not read.
const MAX_SUPPORT_BYTES: u64 = 4 * 1024 * 1024;

/// A list a record may leave out (`Absent`), state empty (`Empty`) or fill.
#[derive(Debug, PartialEq, Eq)]
enum Listed<T> {
    Absent,
    Empty,
    Items(Vec<T>),
}

/// One reviewer-stated anomaly.
#[derive(Debug, PartialEq, Eq)]
struct Anomaly {
    statement: String,
    source_ref: Option<String>,
}

/// A person's VEX statement for one advisory (FR-144).
struct VexStatement {
    advisory: String,
    status: String,
    justification: Option<String>,
    impact_statement: Option<String>,
    action_statement: Option<String>,
    assessed_by: String,
    assessed_at: String,
    evidence_refs: Vec<String>,
    stale: bool,
}

/// One row of the report.
struct Row {
    join: RecordJoin,
    version: Option<String>,
    supplier: Option<String>,
    license: Option<String>,
    /// The fact that states the licence where the record names one instead.
    license_fact_ref: Option<String>,
    serves: Listed<String>,
    anomalies: Listed<Anomaly>,
    vex_statements: Vec<VexStatement>,
    support: Evaluation,
    policy: RecordPolicy,
}

impl Row {
    fn unresolved_advisory(&self) -> bool {
        self.join
            .advisories
            .iter()
            .any(|a| matches!(a.resolution, advisory::Resolution::Unresolved(_)))
    }

    fn unresolved_policy(&self) -> bool {
        self.policy
            .findings
            .iter()
            .any(|f| matches!(f.resolution, advisory::Resolution::Unresolved(_)))
    }

    /// An unresolved advisory or policy finding.
    fn unresolved(&self) -> bool {
        self.unresolved_advisory() || self.unresolved_policy()
    }

    /// 0: an unresolved advisory; 1: past end of support; 2: the rest.
    fn group(&self) -> u8 {
        if self.unresolved() {
            0
        } else if self.support.past_end_of_support {
            1
        } else {
            2
        }
    }
}

/// Everything the renderers print.
struct Report {
    as_of: String,
    rows: Vec<Row>,
    scans: Vec<ScanState>,
    unmatched: Vec<Unmatched>,
    /// The `licence-policy` scan, which the advisory scans do not cover.
    licence: LicenceState,
    /// Distinct `cargo-deny` policy findings read, when its scan was read.
    deny_policy_read: Option<usize>,
    /// Policy findings attached to no record.
    unmatched_policy: Vec<PolicyUnmatched>,
    /// Retained scan files that could not be read, which no scan state covers.
    unreadable_scans: Vec<String>,
}

pub(super) fn run(arguments: &ArgMatches, settings: &RuntimeSettings) -> Result<Response, Stop> {
    let repo = PathBuf::from(arg(arguments, "repo").unwrap_or("."));
    let records_dir =
        arg(arguments, "records").map_or_else(|| repo.join("spec/soup"), PathBuf::from);
    let as_of = arg(arguments, "as-of").ok_or_else(|| "--as-of is required".to_owned())?;
    let binding_path =
        arg(arguments, "binding").ok_or_else(|| "--binding is required".to_owned())?;

    let report = load_report(
        &repo,
        &records_dir,
        binding_path,
        as_of,
        arg(arguments, "support").map(Path::new),
        settings,
    )?;
    let rendered = if arguments.get_flag("json") {
        render::json(&report)?
    } else {
        render::markdown(&report)
    };
    Ok(Response::ok(serde_json::json!({ "rendered": rendered })))
}

fn load_report(
    repo: &Path,
    records_dir: &Path,
    binding_path: &str,
    as_of: &str,
    support_path: Option<&Path>,
    settings: &RuntimeSettings,
) -> Result<Report, Stop> {
    if !repo.exists() {
        return Err(refuse(
            "soup.path_missing",
            format!(
                "--repo {} does not exist (no such file or directory)",
                repo.display()
            ),
            &[("path", repo.display().to_string())],
        ));
    }
    let as_of_day = as_of_date(as_of).map_err(support_refusal)?;
    let support = match support_path {
        Some(path) => read_support(path)?,
        None => SupportFile::default(),
    };
    let existing = read_distinct_records(records_dir)?;
    let binding = read_binding(binding_path)?;
    let discharge = discharge_report(repo, &binding, as_of, settings)?;
    build(repo, existing, as_of, as_of_day, &support, &discharge)
}

/// The `soup_record` files below `records_dir`, refused when two carry one purl.
fn read_distinct_records(records_dir: &Path) -> Result<Vec<Existing>, Stop> {
    let existing = read_all_records(records_dir)?;
    if let Some((first, second)) = plan::duplicate_records(&existing) {
        return Err(refuse(
            "soup.duplicate_records",
            format!(
                "two records carry the purl {}: {} and {}",
                first.purl,
                first.path.display(),
                second.path.display()
            ),
            &[
                ("first", first.path.display().to_string()),
                ("second", second.path.display().to_string()),
            ],
        ));
    }
    Ok(existing)
}

/// Join the records, the retained scans and the supplied inputs into the report
/// both renderings and the release snapshot print.
fn build(
    repo: &Path,
    existing: Vec<Existing>,
    as_of: &str,
    as_of_day: time::Date,
    support: &SupportFile,
    discharge: &DischargeReport,
) -> Result<Report, Stop> {
    let mut unreadable_scans = Vec::new();
    let scans = latest_scans(&DiskEvidence::new(repo), &mut unreadable_scans)
        .map_err(|error| format!("cannot read the retained scans: {error}"))?;
    let joined = advisory::join(&existing, &scans, discharge);
    let mut policy = policy::join(&existing, &scans, discharge);
    let mut fronts: BTreeMap<PathBuf, Map<String, Value>> = existing
        .into_iter()
        .map(|record| (record.path, record.front))
        .collect();

    let mut rows = Vec::with_capacity(joined.records.len());
    for record in joined.records {
        let front = fronts.remove(&record.path).unwrap_or_default();
        let own_policy = policy
            .records
            .remove(&record.path)
            .ok_or_else(|| Stop::Fail(format!("no policy join for {}", record.path.display())))?;
        rows.push(row(record, &front, support, as_of_day, own_policy)?);
    }
    rows.sort_by(|a, b| {
        (a.group(), &a.join.purl, &a.join.path).cmp(&(b.group(), &b.join.purl, &b.join.path))
    });
    unreadable_scans.sort();
    Ok(Report {
        as_of: as_of.to_owned(),
        rows,
        scans: joined.scans,
        unmatched: joined.unmatched,
        licence: policy.licence,
        deny_policy_read: policy.deny_read,
        unmatched_policy: policy.unmatched,
        unreadable_scans,
    })
}

/// The `--binding` file, parsed.
fn read_binding(path: &str) -> Result<Value, Stop> {
    let bytes = std::fs::read(path).map_err(|error| format!("cannot read {path}: {error}"))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| Stop::Fail(format!("clause binding is not JSON: {error}")))
}

/// Why the discharge report could not be built.
pub(super) enum DischargeFailure {
    /// The core rejected the `--binding` document as a request.
    BadBinding(String),
    /// The core refused with a response of its own.
    Refused(Box<Response>),
    /// The host failed.
    Failed(String),
}

impl From<DischargeFailure> for Stop {
    fn from(failure: DischargeFailure) -> Self {
        match failure {
            DischargeFailure::BadBinding(message) | DischargeFailure::Failed(message) => {
                Self::Fail(message)
            }
            DischargeFailure::Refused(response) => Self::Refuse(response),
        }
    }
}

/// The discharge report of the `--binding` clause set over the stored facts.
#[implements("FR-100-AC-13")]
fn discharge_report(
    repo: &Path,
    binding: &Value,
    as_of: &str,
    settings: &RuntimeSettings,
) -> Result<DischargeReport, DischargeFailure> {
    // The discharge report is evaluated at an instant; a `--as-of` date is
    // the start of that UTC day.
    let instant = if as_of.contains('T') {
        as_of.to_owned()
    } else {
        format!("{as_of}T00:00:00Z")
    };
    let operation = "evidence.discharge_report";
    let response = dispatch(
        operation,
        &serde_json::json!({ "repo": repo, "binding": binding, "asOf": instant }),
        settings,
    )
    .map_err(|error| {
        let message = format!("native runtime {operation} failed: {error}");
        if error.code == CoreErrorCode::BadRequest {
            DischargeFailure::BadBinding(message)
        } else {
            DischargeFailure::Failed(message)
        }
    })?;
    if !response.outcome.carries_payload() {
        return Err(DischargeFailure::Refused(Box::new(response)));
    }
    serde_json::from_value(response.payload).map_err(|error| {
        DischargeFailure::Failed(format!("evidence.discharge_report returned {error}"))
    })
}

#[cfg(test)]
mod dispatch_tests {
    #![allow(
        clippy::expect_used,
        clippy::panic,
        reason = "a missing fixture or unexpected refusal is a failing test"
    )]
    use super::discharge_report;
    use ix_trace_rs::trace;
    use quoin_core::runtime::RuntimeSettings;

    #[trace("FR-100-AC-13")]
    #[test]
    fn soup_report_discharge_uses_the_compliance_runtime_extension() {
        let repo = tempfile::tempdir().expect("temporary repository root");
        let binding = serde_json::json!({
            "schemaVersion": "clause-binding-v1",
            "clauseSet": {
                "authority": "example.invalid",
                "id": "soup-report-fixture",
                "version": "1.0.0"
            },
            "context": {},
            "clauses": []
        });
        let settings = RuntimeSettings {
            ix_home: Some(repo.path().to_path_buf()),
            semantic_root: None,
        };

        let report = discharge_report(repo.path(), &binding, "2026-12-21", &settings)
            .unwrap_or_else(|_| {
                panic!("the compliance discharge operation is composed into the SOUP runtime")
            });
        assert_eq!(report.as_of, "2026-12-21T00:00:00Z");
        assert_eq!(report.clause_set.id, "soup-report-fixture");
    }
}

fn read_support(path: &Path) -> Result<SupportFile, Stop> {
    let length = std::fs::metadata(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?
        .len();
    if length > MAX_SUPPORT_BYTES {
        return Err(refuse(
            "soup.support_too_large",
            format!("{} is larger than 4 MiB", path.display()),
            &[("path", path.display().to_string())],
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    parse_support(&text).map_err(support_refusal)
}

fn support_refusal(error: SupportError) -> Stop {
    let context: Vec<(&str, String)> = error
        .context
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    refuse(error.code.as_str(), error.message.into_string(), &context)
}

/// The row of one joined record, from the frontmatter read with it.
#[implements("FR-144-AC-22")]
fn row(
    join: RecordJoin,
    front: &Map<String, Value>,
    support: &SupportFile,
    as_of: time::Date,
    policy: RecordPolicy,
) -> Result<Row, Stop> {
    let own: RecordSupport = record_support(front).map_err(|error| {
        refuse(
            error.code.as_str(),
            format!("{}: {}", join.path.display(), error.message),
            &[
                ("path", join.path.display().to_string()),
                ("purl", join.purl.clone()),
            ],
        )
    })?;
    let serves = list(front, "serves", &join, |item| {
        item.as_str().map(str::to_owned)
    })?;
    let anomalies = list(front, "known_anomalies", &join, |item| {
        let object = item.as_object()?;
        let source_ref = match object.get("source_ref") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_str()?.to_owned()),
        };
        Some(Anomaly {
            statement: object.get("statement")?.as_str()?.to_owned(),
            source_ref,
        })
    })?;
    let version = text_field(front, "version", &join)?;
    let supplier = text_field(front, "supplier", &join)?;
    let license = text_field(front, "license", &join)?;
    let license_fact_ref = text_field(front, "license_fact_ref", &join)?;
    one_licence_source(license.as_ref(), license_fact_ref.as_ref(), &join)?;
    let mut vex_statements = vex_statements(front, &join)?;
    let scan_state = VexScanState::from_join(&join);
    for statement in &mut vex_statements {
        statement.stale = scan_state.is_stale(&join.purl, &statement.advisory);
    }
    Ok(Row {
        version,
        supplier,
        license,
        license_fact_ref,
        serves,
        anomalies,
        vex_statements,
        support: support.evaluate(&join.purl, own, as_of),
        policy,
        join,
    })
}

/// A record states its licence or names the fact that does, never both.
#[implements("FR-144-AC-27")]
fn one_licence_source(
    license: Option<&String>,
    license_fact_ref: Option<&String>,
    join: &RecordJoin,
) -> Result<(), Stop> {
    if license.is_none() || license_fact_ref.is_none() {
        return Ok(());
    }
    Err(refuse(
        "soup.record_field_invalid",
        format!(
            "{} states both `license` and `license_fact_ref`",
            join.path.display()
        ),
        &[
            ("path", join.path.display().to_string()),
            ("field", "license_fact_ref".to_owned()),
        ],
    ))
}

/// A text field a record may leave out. Any other shape refuses the report
/// naming the record and the field, never read as absent.
#[implements("FR-144-AC-25")]
fn text_field(
    front: &Map<String, Value>,
    key: &str,
    join: &RecordJoin,
) -> Result<Option<String>, Stop> {
    match front.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(refuse(
            "soup.record_field_invalid",
            format!(
                "{} states `{key}` in a shape the soup_record type does not allow",
                join.path.display()
            ),
            &[
                ("path", join.path.display().to_string()),
                ("field", key.to_owned()),
            ],
        )),
    }
}

/// Read the authored statement list, refusing a malformed value rather than
/// making a missing statement appear to be a VEX decision.
fn vex_statements(
    front: &Map<String, Value>,
    join: &RecordJoin,
) -> Result<Vec<VexStatement>, Stop> {
    let Some(value) = front.get("vex_statements") else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(vex_field_refusal(join, "vex_statements"));
    };
    items
        .iter()
        .map(|item| {
            let Some(object) = item.as_object() else {
                return Err(vex_field_refusal(join, "vex_statements"));
            };
            let required = |field: &str| {
                object
                    .get(field)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| vex_field_refusal(join, field))
            };
            let optional = |field: &str| match object.get(field) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => Ok(Some(value.clone())),
                Some(_) => Err(vex_field_refusal(join, field)),
            };
            let evidence_refs = match object.get("evidence_refs") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(values)) => values
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| vex_field_refusal(join, "evidence_refs"))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(vex_field_refusal(join, "evidence_refs")),
            };
            Ok(VexStatement {
                advisory: required("advisory")?,
                status: required("status")?,
                justification: optional("justification")?,
                impact_statement: optional("impact_statement")?,
                action_statement: optional("action_statement")?,
                assessed_by: required("assessed_by")?,
                assessed_at: required("assessed_at")?,
                evidence_refs,
                stale: false,
            })
        })
        .collect()
}

fn vex_field_refusal(join: &RecordJoin, field: &str) -> Stop {
    refuse(
        "soup.record_field_invalid",
        format!(
            "{} states `{field}` in a shape the soup_record type does not allow",
            join.path.display()
        ),
        &[
            ("path", join.path.display().to_string()),
            ("field", field.to_owned()),
        ],
    )
}

/// A list field of a record. A field that is not a list of the expected shape
/// is a refusal naming the record, never read as absent or empty.
fn list<T>(
    front: &Map<String, Value>,
    key: &str,
    join: &RecordJoin,
    item: impl Fn(&Value) -> Option<T>,
) -> Result<Listed<T>, Stop> {
    let Some(value) = front.get(key) else {
        return Ok(Listed::Absent);
    };
    let items: Option<Vec<T>> = value
        .as_array()
        .and_then(|values| values.iter().map(&item).collect());
    match items {
        Some(items) if items.is_empty() => Ok(Listed::Empty),
        Some(items) => Ok(Listed::Items(items)),
        None => Err(refuse(
            "soup.record_field_invalid",
            format!(
                "{} states `{key}` in a shape the soup_record type does not allow",
                join.path.display()
            ),
            &[
                ("path", join.path.display().to_string()),
                ("field", key.to_owned()),
            ],
        )),
    }
}
