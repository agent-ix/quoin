// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Read-time host observations for retained analysis runs (FR-153).

use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

/// The observation file protocol this build reads.
pub(crate) const PROTOCOL: &str = "quoin.analysis-run-observation/v2";

/// One caller-supplied observation file. Signature contents remain opaque
/// until the host verifies them against the history-derived introducing commit,
/// and the CI execution is admitted only from a signed bundle.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RunObservationFile {
    /// The input protocol.
    pub(crate) protocol: String,
    /// Exact canonical store-relative run record path.
    pub(crate) record: String,
    /// Expected purpose of the run represented by the record.
    #[serde(default)]
    pub(crate) run_kind: Option<String>,
    /// Exact FR-078 target this host observation is admitted for.
    pub(crate) selected_target: Option<quoin_quire_types::TargetLocus>,
    /// Source HEAD selected for this read operation.
    pub(crate) selected_head: Option<String>,
    /// The signed execution-observation bundle of the run that produced the
    /// record; a relative path is relative to this file.
    pub(crate) ci_observation: Option<String>,
    /// Complete signature verification result, not yet admitted.
    pub(crate) signature_result: Option<Value>,
    /// Claimed actor identity, not yet admitted.
    pub(crate) actor_authority: Option<ActorAuthority>,
}

/// Claimed actor; identity is admitted only after verified signature evidence.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ActorAuthority {
    /// Claimed actor principal.
    pub(crate) actor: String,
    /// Admission reference.
    pub(crate) admission_ref: String,
}

/// Load and validate repeated `--run-observation` inputs.
pub(crate) fn read_run_observations(paths: &[String]) -> Result<Vec<RunObservationFile>, String> {
    let mut observations = Vec::new();
    let mut records = BTreeSet::new();
    for path in paths {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read run observation {path}: {error}"))?;
        let mut observation = parse(&text)
            .map_err(|error| format!("cannot parse run observation {path}: {error}"))?;
        validate(&observation, path)?;
        if let Some(bundle) = &observation.ci_observation {
            let base = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
            let resolved = std::path::absolute(base.join(bundle))
                .map_err(|error| format!("run observation {path} ci_observation: {error}"))?;
            observation.ci_observation = Some(
                resolved
                    .to_str()
                    .ok_or_else(|| format!("run observation {path} ci_observation is not UTF-8"))?
                    .to_owned(),
            );
        }
        if !records.insert(observation.record.clone()) {
            return Err(format!(
                "run observation {path} repeats record {}; each record needs one distinct observation",
                observation.record
            ));
        }
        observations.push(observation);
    }
    Ok(observations)
}

/// One observation file. A file naming another protocol keeps only its protocol
/// and record: nothing else in it is read, so its record stays unevaluated.
fn parse(text: &str) -> Result<RunObservationFile, serde_json::Error> {
    let value: Value = serde_json::from_str(text)?;
    let text_of = |name: &str| value.get(name).and_then(Value::as_str);
    match text_of("protocol") {
        Some(protocol) if !protocol.is_empty() && protocol != PROTOCOL => Ok(RunObservationFile {
            protocol: protocol.to_owned(),
            record: text_of("record").unwrap_or_default().to_owned(),
            run_kind: None,
            selected_target: None,
            selected_head: None,
            ci_observation: None,
            signature_result: None,
            actor_authority: None,
        }),
        _ => serde_json::from_str(text),
    }
}

fn validate(observation: &RunObservationFile, path: &str) -> Result<(), String> {
    if observation.protocol.is_empty() {
        return Err(format!("run observation {path} names no protocol"));
    }
    if observation.record.is_empty() || !canonical_run_path(&observation.record) {
        return Err(format!(
            "run observation {path} record must be a canonical runs/<suite>/<timestamp>.json path"
        ));
    }
    if observation
        .run_kind
        .as_deref()
        .is_some_and(|kind| !matches!(kind, "analysis" | "formal_rule"))
    {
        return Err(format!(
            "run observation {path} run_kind must be analysis or formal_rule"
        ));
    }
    if observation
        .ci_observation
        .as_deref()
        .is_some_and(str::is_empty)
    {
        return Err(format!("run observation {path} ci_observation is empty"));
    }
    if observation
        .signature_result
        .as_ref()
        .is_some_and(|result| !result.is_object())
    {
        return Err(format!(
            "run observation {path} signature_result must be an object"
        ));
    }
    Ok(())
}

fn canonical_run_path(path: &str) -> bool {
    let mut components = path.split('/');
    matches!(components.next(), Some("runs"))
        && components
            .next()
            .is_some_and(|suite| !suite.is_empty() && suite != "." && suite != "..")
        && components.next().is_some_and(|file| {
            file.strip_suffix(".json")
                .is_some_and(|stem| !stem.is_empty())
                && !matches!(file, "." | "..")
        })
        && components.next().is_none()
        && !path.contains('\\')
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test fixtures may panic"
)]
mod tests {
    use super::{PROTOCOL, read_run_observations};
    use ix_trace_rs::trace;
    use std::fs;

    fn file(value: &serde_json::Value) -> (tempfile::TempDir, String) {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("observation.json");
        fs::write(&path, serde_json::to_vec(value).expect("JSON encoding"))
            .expect("observation file");
        (
            directory,
            path.to_str().expect("UTF-8 temp path").to_owned(),
        )
    }

    fn observation(record: &str) -> serde_json::Value {
        serde_json::json!({
            "protocol": PROTOCOL,
            "record": record,
        })
    }

    /// FR-153-AC-12: both read views accept repeatable observation files.
    #[trace("FR-153-AC-12")]
    #[test]
    fn matrix_and_derived_assurance_accept_repeatable_observations() {
        let args = [
            "view",
            "--run-observation",
            "one.json",
            "--run-observation",
            "two.json",
            "--engineering-assurance",
            "/bin/engineering-assurance",
            "--allowed-signers",
            "/etc/ssh/allowed_signers",
        ];
        for (name, command) in [
            ("matrix", crate::matrix::command()),
            ("assurance", crate::assurance::command()),
        ] {
            let matches = command
                .try_get_matches_from(args.map(String::from))
                .unwrap_or_else(|error| panic!("{name} accepts repeated observations: {error}"));
            assert_eq!(
                matches
                    .get_many::<String>("run-observation")
                    .expect("repeatable option")
                    .count(),
                2
            );
        }
    }

    /// FR-153-AC-17: observation files reject malformed selectors, unknown
    /// members, duplicate record selectors and the deleted self-asserted
    /// members; a version 1 file is not read and carries nothing but its record.
    #[trace("FR-153-AC-17")]
    #[test]
    fn malformed_and_duplicate_observation_inputs_are_refused() {
        let mut unknown = observation("runs/unit/2026-11-13.json");
        unknown["unknown"] = serde_json::json!(true);
        let mut checkout = observation("runs/unit/2026-11-13.json");
        checkout["checkout_sha"] = serde_json::json!("a".repeat(40));
        let mut association = observation("runs/unit/2026-11-13.json");
        association["ci_association"] = serde_json::json!({"system": "github"});
        let mut authorized = observation("runs/unit/2026-11-13.json");
        authorized["actor_authority"] = serde_json::json!({
            "actor": "alice",
            "admission_ref": "policy-1",
            "authorized": ["FR-001-AC-1"],
        });
        let traversal = observation("runs/unit/../2026-11-13.json");
        let mut unnamed = observation("runs/unit/2026-11-13.json");
        unnamed["protocol"] = serde_json::json!("");
        for refused in [
            unknown,
            checkout,
            association,
            authorized,
            traversal,
            unnamed,
        ] {
            let (directory, path) = file(&refused);
            assert!(
                read_run_observations(std::slice::from_ref(&path)).is_err(),
                "{refused}"
            );
            drop(directory);
        }

        let mut version_one = observation("runs/unit/2026-11-13.json");
        version_one["protocol"] = serde_json::json!("quoin.analysis-run-observation/v1");
        version_one["checkout_sha"] = serde_json::json!("a".repeat(40));
        version_one["selected_head"] = serde_json::json!("a".repeat(40));
        version_one["run_kind"] = serde_json::json!("analysis");
        let (directory, path) = file(&version_one);
        let unread = read_run_observations(&[path]).expect("not an error");
        let unread = unread.first().expect("one observation");
        assert_eq!(unread.record, "runs/unit/2026-11-13.json");
        assert!(unread.run_kind.is_none() && unread.selected_head.is_none());
        drop(directory);

        let (directory, first) = file(&observation("runs/unit/2026-11-13.json"));
        let (directory_two, second) = file(&observation("runs/unit/2026-11-13.json"));
        assert!(read_run_observations(&[first, second]).is_err());
        drop((directory, directory_two));
    }

    /// FR-116-AC-17: a waiver is no host observation, at any level of the file.
    #[trace("FR-116-AC-17")]
    #[test]
    fn a_waiver_shaped_observation_is_refused() {
        let record = "runs/unit/2026-11-13.json";
        let (directory, path) = file(&observation(record));
        assert!(read_run_observations(std::slice::from_ref(&path)).is_ok());
        drop(directory);

        let waiver = serde_json::json!({"by": "owner", "reason": "accepted"});
        let mut top = observation(record);
        top.as_object_mut()
            .expect("an object")
            .insert("waiver".to_owned(), waiver.clone());
        let mut authority = observation(record);
        authority.as_object_mut().expect("an object").insert(
            "actor_authority".to_owned(),
            serde_json::json!({
                "actor": "alice", "admission_ref": "policy-1", "waiver": waiver,
            }),
        );
        for value in [top, authority] {
            let (directory, path) = file(&value);
            let error = read_run_observations(std::slice::from_ref(&path)).expect_err("refused");
            assert!(error.contains("unknown field `waiver`"), "{error}");
            drop(directory);
        }
    }

    /// FR-153-AC-14: individually valid but conflicting selected HEADs are
    /// accepted as observations so the qualifier can report record-conflict.
    #[trace("FR-153-AC-14")]
    #[test]
    fn conflicting_valid_heads_are_retained_for_qualification() {
        let mut first = observation("runs/unit/2026-11-13.json");
        first["selected_head"] = serde_json::json!("a".repeat(40));
        let mut second = observation("runs/scan/2026-11-13.json");
        second["selected_head"] = serde_json::json!("b".repeat(40));
        let (directory_one, first) = file(&first);
        let (directory_two, second) = file(&second);
        let inputs = read_run_observations(&[first, second]).expect("typed host facts");
        assert_eq!(inputs.len(), 2);
        drop((directory_one, directory_two));
    }

    /// FR-153-AC-15: the bundle path is read relative to the observation file.
    #[trace("FR-153-AC-15")]
    #[test]
    fn a_relative_bundle_path_resolves_beside_the_observation_file() {
        let mut value = observation("runs/unit/2026-11-13.json");
        value["ci_observation"] = serde_json::json!("bundle.json");
        let (directory, path) = file(&value);
        let observations = read_run_observations(&[path]).expect("observation");
        assert_eq!(
            observations
                .first()
                .and_then(|observation| observation.ci_observation.as_deref()),
            directory.path().join("bundle.json").to_str()
        );
    }
}
