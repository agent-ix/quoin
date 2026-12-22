// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Bounded access to retained record revisions.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use ix_trace_rs::implements;
use quoin_change_assurance::ChangeAssuranceRecord;
use quoin_change_assurance::error::Subject;
use quoin_change_assurance::ids::{RecordId, Revision};
use quoin_change_assurance::intake::Published;
use quoin_change_assurance::model::ReviewDecision;
use quoin_change_assurance::records::{
    read_change_record_json, record_bytes, record_digest, validate_decision,
};
use quoin_store::store::change_assurance_root;
use quoin_store::{parse_strict_json, parse_strict_json_str};

use crate::ServerError;

const MAX_RECORD_BYTES: u64 = 1_048_576;
const MAX_RECORDS_SCANNED: usize = 10_000;
const MAX_DIRECTORY_DEPTH: usize = 8;

/// Access to immutable records within one configured repository.
#[derive(Clone, Debug)]
pub(crate) struct RecordStorage {
    repository: PathBuf,
    flow_state_dir: PathBuf,
}

impl RecordStorage {
    /// Construct an adapter rooted at a fixed repository path.
    pub(crate) fn new(repository: PathBuf, flow_state_dir: PathBuf) -> Self {
        Self {
            repository,
            flow_state_dir,
        }
    }

    /// Read and integrity-check one exact revision.
    #[implements("FR-274-AC-2", "FR-274-AC-7")]
    pub(crate) fn get(&self, record_id: &str, revision: u64) -> Result<Option<RecordView>, String> {
        let id = validate_id(record_id)?;
        let revision = Revision::new(revision, Subject::Record, "revision")
            .map_err(|error| error.to_string())?;
        let relative = record_relative_path(id.as_str(), revision.get())?;
        let Some(bytes) = safe_read(&self.repository, &relative)? else {
            return Ok(None);
        };
        let record = read_change_record_json(
            &parse_strict_json(&bytes).map_err(|_| "record JSON is invalid")?,
        )
        .map_err(|_| "record schema is invalid")?;
        if record.record_id != id || record.revision != revision {
            return Err("record identity does not match its retained path".to_owned());
        }
        let digest = record_digest(&bytes);
        let status = self.decision_status(&record, &digest);
        RecordView::new(record, digest, status).map(Some)
    }

    /// Return latest revisions with an explicit human-work signal, bounded to a fixed scan.
    #[implements("FR-274-AC-5")]
    #[allow(
        clippy::too_many_lines,
        reason = "the bounded traversal, status check, and truncation report form one query"
    )]
    pub(crate) fn needing_person(&self, limit: usize) -> Result<ScanResult, String> {
        if limit == 0 {
            return Ok(ScanResult::empty());
        }
        if limit > 100 {
            return Err("limit exceeds 100".to_owned());
        }
        let root = change_assurance_root(&self.repository).join("records");
        if !root
            .try_exists()
            .map_err(|_| "record listing is unavailable")?
        {
            return Ok(ScanResult::empty());
        }
        #[cfg(target_os = "linux")]
        let secure_root = root_file(&self.repository)?;
        let root_relative = PathBuf::from("spec/evidence/change-assurance/records");
        let mut candidates: Vec<(String, u64)> = Vec::new();
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("record listing is unavailable".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ScanResult::empty());
            }
            Err(_) => return Err("record listing is unavailable".to_owned()),
        }
        let mut directories = vec![(PathBuf::new(), 0_usize)];
        let mut visited = 0_usize;
        let mut truncated = false;
        let mut depth_limited = false;
        while let Some((relative_directory, depth)) = directories.pop() {
            if depth > MAX_DIRECTORY_DEPTH {
                depth_limited = true;
                continue;
            }
            #[cfg(target_os = "linux")]
            let directory_fd = open_directory(
                &secure_root,
                &root_relative.join(&relative_directory),
                false,
            )?;
            #[cfg(target_os = "linux")]
            let directory_path = {
                use std::os::fd::AsRawFd;
                PathBuf::from(format!("/proc/self/fd/{}", directory_fd.as_raw_fd()))
            };
            #[cfg(not(target_os = "linux"))]
            let directory_path = root.join(&relative_directory);
            let entries =
                fs::read_dir(&directory_path).map_err(|_| "record listing is unavailable")?;
            for entry in entries {
                visited += 1;
                if visited > MAX_RECORDS_SCANNED {
                    truncated = true;
                    break;
                }
                let entry = entry.map_err(|_| "record listing is unavailable")?;
                let metadata = fs::symlink_metadata(entry.path())
                    .map_err(|_| "record listing is unavailable")?;
                let name = entry.file_name();
                let logical_path = root.join(&relative_directory).join(&name);
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    if depth == MAX_DIRECTORY_DEPTH {
                        depth_limited = true;
                    } else {
                        directories.push((relative_directory.join(name), depth + 1));
                    }
                } else if metadata.is_file()
                    && logical_path.extension().is_some_and(|ext| ext == "json")
                    && let Some((id, revision)) = relative_identity(&root, &logical_path)
                {
                    candidates.push((id, revision));
                }
            }
            if visited > MAX_RECORDS_SCANNED {
                truncated = true;
                break;
            }
        }
        candidates.sort_by(|left, right| left.0.cmp(&right.0).then(right.1.cmp(&left.1)));
        let mut seen = std::collections::BTreeSet::new();
        let mut output = Vec::new();
        let mut output_bytes = 0_usize;
        for (id, revision) in candidates {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(view) = self.get(&id, revision)?
                && (view.model.definition.unknowns.iter().any(|unknown| {
                    unknown.disposition
                        != quoin_change_assurance::model::record::Disposition::Resolved
                }) || (view.model.review_workflow.signed_approval.required
                    && view.decision_status != "approved"))
            {
                if output.len() >= limit {
                    truncated = true;
                    break;
                }
                let next_bytes = output_bytes.saturating_add(view.record.len());
                if next_bytes > 4 * 1024 * 1024 {
                    truncated = true;
                    break;
                }
                output_bytes = next_bytes;
                output.push(view);
            }
        }
        Ok(ScanResult {
            records: output,
            truncated,
            depth_limited,
            entries_scanned: visited.min(MAX_RECORDS_SCANNED),
        })
    }

    fn decision_status(&self, record: &ChangeAssuranceRecord, digest: &str) -> String {
        let run_id = record.review_workflow.run_id.as_str();
        if validate_id(run_id).is_err() || run_id.contains('/') {
            return "invalid_workflow_identity".to_owned();
        }
        let path = PathBuf::from(format!("{run_id}.json"));
        let bytes = match safe_read(&self.flow_state_dir, &path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return "pending".to_owned(),
            Err(_) => return "invalid_decision_history".to_owned(),
        };
        let Ok(value) = parse_strict_json(&bytes) else {
            return "invalid_decision_history".to_owned();
        };
        let check = validate_decision(record, digest, Some(&value));
        match check.event.map(|event| event.decision) {
            Some(ReviewDecision::Approved)
                if check.outcome == quoin_change_assurance::Outcome::Valid =>
            {
                "approved".to_owned()
            }
            Some(ReviewDecision::Rejected) => "rejected".to_owned(),
            Some(ReviewDecision::Revise) => "revise".to_owned(),
            _ if check.outcome == quoin_change_assurance::Outcome::Incomplete => {
                "pending".to_owned()
            }
            _ => "invalid_decision".to_owned(),
        }
    }

    /// Open one validated genesis record. Existing retained content is immutable.
    #[implements("FR-274-AC-2", "FR-274-AC-6")]
    pub(crate) fn open(&self, text: &str) -> Result<bool, String> {
        let text_bytes = u64::try_from(text.len()).map_err(|_| "record exceeds 1 MiB")?;
        if text_bytes > MAX_RECORD_BYTES {
            return Err("record exceeds 1 MiB".to_owned());
        }
        let value = parse_strict_json_str(text).map_err(|error| error.to_string())?;
        let record = ChangeAssuranceRecord::from_json(&value).map_err(|error| error.to_string())?;
        if !record.revision.is_genesis() {
            return Err("open accepts only genesis revision 1".to_owned());
        }
        let id = validate_id(record.record_id.as_str())?;
        let relative = record_relative_path(id.as_str(), record.revision.get())?;
        let bytes = record_bytes(&record).map_err(|_| "record failed integrity preparation")?;
        safe_publish(&self.repository, &relative, &bytes)
            .map(|published| published == Published::Retained)
    }
}

pub(crate) struct ScanResult {
    pub(crate) records: Vec<RecordView>,
    pub(crate) truncated: bool,
    pub(crate) depth_limited: bool,
    pub(crate) entries_scanned: usize,
}

impl ScanResult {
    fn empty() -> Self {
        Self {
            records: Vec::new(),
            truncated: false,
            depth_limited: false,
            entries_scanned: 0,
        }
    }
}

/// A validated record and its retained content digest.
pub(crate) struct RecordView {
    pub(crate) record: String,
    pub(crate) decision_status: String,
    model: ChangeAssuranceRecord,
}

#[derive(serde::Serialize)]
struct ChangeAssuranceRecordJson {
    record_id: String,
    revision: u64,
    repository: String,
    base_revision: String,
    scope: Vec<String>,
    signed_approval_required: bool,
    unknown_count: usize,
    content_digest: String,
    decision_status: String,
}

impl FromViewParts for ChangeAssuranceRecordJson {
    fn from_parts(record: &ChangeAssuranceRecord, digest: String, decision_status: String) -> Self {
        Self {
            record_id: record.record_id.to_string(),
            revision: record.revision.get(),
            repository: record.subject.repository.as_str().to_owned(),
            base_revision: record.subject.base_revision.as_str().to_owned(),
            scope: record.subject.scope.clone(),
            signed_approval_required: record.review_workflow.signed_approval.required,
            unknown_count: record.definition.unknowns.len(),
            content_digest: digest,
            decision_status,
        }
    }
}

trait FromViewParts {
    fn from_parts(record: &ChangeAssuranceRecord, digest: String, decision_status: String) -> Self;
}

impl RecordView {
    fn new(
        record: ChangeAssuranceRecord,
        digest: String,
        decision_status: String,
    ) -> Result<Self, String> {
        let summary =
            ChangeAssuranceRecordJson::from_parts(&record, digest, decision_status.clone());
        let value = record.to_json().map_err(|error| error.to_string())?;
        let rendered =
            quoin_store::json::pretty::canonical_json(&value).map_err(|error| error.to_string())?;
        let record_json = serde_json::json!({"summary": summary, "record": rendered}).to_string();
        Ok(Self {
            record: record_json,
            decision_status,
            model: record,
        })
    }
}

fn validate_id(value: &str) -> Result<RecordId, String> {
    if value.is_empty()
        || value.len() > 256
        || value.split('/').any(|component| {
            component.is_empty()
                || matches!(component, "." | "..")
                || component.contains('\\')
                || component.contains('\0')
        })
    {
        return Err("record id cannot contain dot path components".to_owned());
    }
    RecordId::parse(value, Subject::Record, "record_id").map_err(|error| error.to_string())
}

fn record_relative_path(record_id: &str, revision: u64) -> Result<PathBuf, String> {
    let id = validate_id(record_id)?;
    let mut path = PathBuf::from("spec/evidence/change-assurance/records");
    for component in id.as_str().split('/') {
        path.push(component);
    }
    path.push(format!("{revision}.json"));
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("record path is invalid".to_owned());
    }
    Ok(path)
}

#[cfg(target_os = "linux")]
fn open_directory(
    root: &File,
    relative: &Path,
    create: bool,
) -> Result<rustix::fd::OwnedFd, String> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, mkdirat, openat2};
    let mut current = openat2(
        root,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|_| "record root is unavailable")?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("record path is invalid".to_owned());
        };
        let name = name.to_str().ok_or("record path is invalid")?;
        let next = openat2(
            &current,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
        );
        current = match next {
            Ok(fd) => fd,
            Err(error) if create && error.kind() == std::io::ErrorKind::NotFound => {
                let _ = mkdirat(&current, name, Mode::from_raw_mode(0o700));
                openat2(
                    &current,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                    Mode::empty(),
                    ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
                )
                .map_err(|_| "record directory is unavailable")?
            }
            Err(_) => return Err("record directory is unavailable".to_owned()),
        };
    }
    Ok(current)
}

#[cfg(target_os = "linux")]
fn root_file(repository: &Path) -> Result<File, String> {
    let canonical = fs::canonicalize(repository).map_err(|_| "repository root is unavailable")?;
    let metadata =
        fs::symlink_metadata(&canonical).map_err(|_| "repository root is unavailable")?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("repository root is unavailable".to_owned());
    }
    File::open(canonical).map_err(|_| "repository root is unavailable".to_owned())
}

#[cfg(target_os = "linux")]
fn safe_read(repository: &Path, path: &Path) -> Result<Option<Vec<u8>>, String> {
    use rustix::fs::{Mode, OFlags, ResolveFlags, openat2};
    let (parent, filename) = path
        .parent()
        .zip(path.file_name())
        .ok_or("record path is invalid")?;
    if !repository
        .join(parent)
        .try_exists()
        .map_err(|_| "record could not be read")?
    {
        return Ok(None);
    }
    let root = root_file(repository)?;
    let directory = open_directory(&root, parent, false)?;
    let filename = filename.to_str().ok_or("record path is invalid")?;
    let fd = match openat2(
        &directory,
        filename,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    ) {
        Ok(fd) => fd,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("record could not be read".to_owned()),
    };
    let file = File::from(fd);
    let metadata = file.metadata().map_err(|_| "record could not be read")?;
    if !metadata.is_file() || metadata.len() > MAX_RECORD_BYTES {
        return Err("record exceeds the permitted size or is not a regular file".to_owned());
    }
    let mut bytes = Vec::new();
    file.take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "record could not be read")?;
    if u64::try_from(bytes.len()).map_err(|_| "record exceeds the permitted size")?
        > MAX_RECORD_BYTES
    {
        return Err("record exceeds the permitted size".to_owned());
    }
    Ok(Some(bytes))
}

#[cfg(target_os = "linux")]
fn safe_publish(repository: &Path, path: &Path, bytes: &[u8]) -> Result<Published, String> {
    use rustix::fs::{AtFlags, Mode, OFlags, ResolveFlags, linkat, openat2, unlinkat};
    let (parent, filename) = path
        .parent()
        .zip(path.file_name())
        .ok_or("record path is invalid")?;
    let root = root_file(repository)?;
    let directory = open_directory(&root, parent, true)?;
    let filename = filename.to_str().ok_or("record path is invalid")?;
    let temp = format!(".record-{}.tmp", uuid::Uuid::new_v4());
    let fd = openat2(
        &directory,
        temp.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    )
    .map_err(|_| "record could not be retained")?;
    let mut file = File::from(fd);
    let write_result = file.write_all(bytes).and_then(|()| file.sync_all());
    if write_result.is_err() {
        let _ = unlinkat(&directory, temp.as_str(), AtFlags::empty());
        return Err("record could not be retained".to_owned());
    }
    drop(file);
    match linkat(
        &directory,
        temp.as_str(),
        &directory,
        filename,
        AtFlags::empty(),
    ) {
        Ok(()) => {
            let _ = unlinkat(&directory, temp.as_str(), AtFlags::empty());
            rustix::fs::fsync(&directory).map_err(|_| "record could not be durably retained")?;
            Ok(Published::Retained)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = unlinkat(&directory, temp.as_str(), AtFlags::empty());
            let existing_path = path.to_path_buf();
            let existing = safe_read(repository, &existing_path)?
                .ok_or_else(|| "record could not be read".to_owned())?;
            if existing == bytes {
                Ok(Published::AlreadyRetained)
            } else {
                Err("record revision is immutable and already contains different bytes".to_owned())
            }
        }
        Err(_) => {
            let _ = unlinkat(&directory, temp.as_str(), AtFlags::empty());
            Err("record could not be retained".to_owned())
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn safe_read(_: &Path, _: &Path) -> Result<Option<Vec<u8>>, String> {
    Err("safe record access requires Linux openat2 support".to_owned())
}

#[cfg(not(target_os = "linux"))]
fn safe_publish(_: &Path, _: &Path, _: &[u8]) -> Result<Published, String> {
    Err("safe record access requires Linux openat2 support".to_owned())
}

fn relative_identity(root: &Path, path: &Path) -> Option<(String, u64)> {
    let relative = path.strip_prefix(root).ok()?;
    let mut components = relative.components().peekable();
    let mut ids = Vec::new();
    while let Some(component) = components.next() {
        match component {
            Component::Normal(value) if components.peek().is_some() => ids.push(value.to_str()?),
            Component::Normal(value) => {
                let revision = value.to_str()?.strip_suffix(".json")?.parse().ok()?;
                return Some((ids.join("/"), revision));
            }
            _ => return None,
        }
    }
    None
}

/// Ensure OAuth state is private and owned by the current user before the SDK opens it.
pub(crate) fn verify_private_directory(path: &Path) -> Result<(), ServerError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| ServerError::InsecureDataDirectory(path.to_path_buf()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(ServerError::InsecureDataDirectory(path.to_path_buf()));
    }
    #[cfg(unix)]
    {
        use rustix::fs::Mode;
        use rustix::process::geteuid;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = Mode::from_bits_truncate(metadata.permissions().mode());
        let owner = metadata.uid() == geteuid().as_raw();
        if !owner || mode.bits() & 0o077 != 0 {
            return Err(ServerError::InsecureDataDirectory(path.to_path_buf()));
        }
    }
    #[cfg(not(unix))]
    return Err(ServerError::InsecureDataDirectory(path.to_path_buf()));
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "in a test, a panic IS the failure report; the production lints stand"
)]
mod tests {
    use super::RecordStorage;
    use ix_trace_rs::trace;
    use quoin_change_assurance::records::record_digest;
    use std::fs;

    const RECORD: &str = r#"{
      "schema_version":2,"record_type":"change_assurance","record_id":"change-1","revision":1,
      "subject":{"repository":"agent-ix/quoin","base_revision":"abc123","scope":["src/evidence"]},
      "source_connections":[{"source_id":"FR-063","kind":"requirement","revision":"1","path":"spec/functional/FR-063-change-assurance-record-integrity.md"}],
      "impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},
      "definition":{"requirements":[{"id":"FR-063","statement":"record it","source_ids":["FR-063"]}],"preservation_constraints":[],"proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-063-AC-1"],"evidence_kind":"Unit","command":{"argv":["cargo","test"],"working_directory":"."},"tool_identity":"cargo","configuration_ref":"config/test.toml"}],"unknowns":[]},
      "review_workflow":{"run_id":"run-1","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":false,"signature_kinds":[],"approvers":[]}}
    }"#;

    #[test]
    #[trace("FR-274-AC-2", "FR-274-AC-6", "FR-274-AC-7", "FR-063-AC-15")]
    fn plat_2369_reads_exact_record_and_returns_integrity_digest() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf(), temp.path().to_path_buf());
        assert!(
            storage
                .get("change-1", 1)
                .expect("missing lookup")
                .is_none()
        );
        assert!(storage.open(RECORD).expect("open genesis"));
        let read = storage
            .get("change-1", 1)
            .expect("read exact revision")
            .expect("record exists");
        let exact_bytes = fs::read(
            temp.path()
                .join("spec/evidence/change-assurance/records/change-1/1.json"),
        )
        .expect("stored exact bytes");
        let expected_digest = record_digest(&exact_bytes);
        let view: serde_json::Value = serde_json::from_str(&read.record).expect("record view JSON");
        assert_eq!(view["summary"]["content_digest"], expected_digest);
        assert_eq!(view["summary"]["decision_status"], "pending");
        assert_eq!(view["summary"]["revision"], 1);
        let returned_record: serde_json::Value =
            serde_json::from_str(view["record"].as_str().expect("rendered record string"))
                .expect("rendered record JSON");
        let retained_record: serde_json::Value =
            serde_json::from_slice(&exact_bytes).expect("retained record JSON");
        assert_eq!(returned_record, retained_record);
    }

    #[test]
    fn plat_2369_needs_person_list_is_bounded_and_marks_decision_status_unknown() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf(), temp.path().to_path_buf());
        let human_work = RECORD
            .replace("\"required\":false", "\"required\":true")
            .replace("\"signature_kinds\":[]", "\"signature_kinds\":[\"ssh\"]");
        assert!(storage.open(&human_work).expect("open policy record"));
        assert_eq!(
            storage.needing_person(0).expect("zero limit").records.len(),
            0
        );
        assert!(storage.needing_person(1000).is_err());
        assert_eq!(
            storage
                .needing_person(100)
                .expect("max limit")
                .records
                .len(),
            1
        );
        let unknown_work = RECORD
            .replace("\"record_id\":\"change-1\"", "\"record_id\":\"change-2\"")
            .replace("\"unknowns\":[]", "\"unknowns\":[{\"id\":\"unknown-1\",\"statement\":\"person needed\",\"disposition\":\"open\",\"owner\":\"team\"}]");
        assert!(storage.open(&unknown_work).is_ok());
        assert_eq!(
            storage
                .needing_person(100)
                .expect("list latest records")
                .records
                .len(),
            2
        );
        let report = storage.needing_person(1).expect("bounded scan report");
        assert!(report.truncated);
        assert!(!report.depth_limited);
        assert!(report.entries_scanned >= 2);
    }

    #[test]
    #[trace("FR-274-AC-5")]
    fn plat_2369_verified_signed_approval_leaves_human_work_list() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf(), temp.path().to_path_buf());
        let required = RECORD
            .replace("\"required\":false", "\"required\":true")
            .replace("\"signature_kinds\":[]", "\"signature_kinds\":[\"ssh\"]");
        assert!(storage.open(&required).expect("open policy record"));
        let bytes = fs::read(
            temp.path()
                .join("spec/evidence/change-assurance/records/change-1/1.json"),
        )
        .expect("retained record bytes");
        let digest = record_digest(&bytes);
        let event = format!(
            r#"{{"id":"event-1","ts":"2026-08-31T00:00:00.000Z","sequence":1,"actor":{{"id":"reviewer-1","kind":"human"}},"kind":"change_assurance.review_decided","payload":{{"schema_version":2,"record_id":"change-1","revision":1,"decision":"approved","verified_approval":{{"protocol":"engineering-assurance.approval-verify-result/v1","status":"approved","tag":"approval/change-1/1","record_id":"change-1","record_digest":"{digest}","trust":{{"allowed_signers":"/keys/allowed_signers"}},"approver":"reviewer@example.test","meaning":["reviewed","tested"],"signature_kind":"ssh","signed_at":"2026-08-31T10:20:30Z","signed_at_source":"tagger_date"}}}}}}"#
        );
        fs::write(
            temp.path().join("run-1.json"),
            format!(r#"{{"run_id":"run-1","events":[{event}]}}"#),
        )
        .expect("write verified decision history");
        let view = storage
            .get("change-1", 1)
            .expect("read decision status")
            .expect("record exists");
        assert_eq!(view.decision_status, "approved");
        assert!(
            storage
                .needing_person(100)
                .expect("human work query")
                .records
                .is_empty()
        );
    }

    #[test]
    fn plat_2369_open_accepts_genesis_only_and_preserves_existing_revision() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf(), temp.path().to_path_buf());
        assert!(storage.open(RECORD).expect("first open"));
        assert!(!storage.open(RECORD).expect("idempotent open"));
        let successor = RECORD.replace("\"revision\":1", "\"revision\":2");
        assert!(storage.open(&successor).is_err());
        let changed = RECORD.replace(
            "\"base_revision\":\"abc123\"",
            "\"base_revision\":\"changed\"",
        );
        assert!(
            storage.open(&changed).is_err(),
            "collision cannot overwrite immutable evidence"
        );
        assert!(
            storage
                .get("change-1", 1)
                .expect("read after denied writes")
                .unwrap()
                .record
                .contains("abc123")
        );
    }

    #[test]
    fn plat_2369_rejects_path_components_before_store_access() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf(), temp.path().to_path_buf());
        assert!(storage.get("../escape", 1).is_err());
        assert!(storage.get("change-1/../escape", 1).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[trace("FR-274-AC-2")]
    fn plat_2369_record_access_rejects_symlinked_id_directory() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().expect("temp dir");
        let repository = temp.path().join("repo");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&outside).expect("outside directory");
        let records = repository.join("spec/evidence/change-assurance/records");
        fs::create_dir_all(&records).expect("record root");
        symlink(&outside, records.join("change-1")).expect("symlink record id");
        let storage = RecordStorage::new(repository, temp.path().to_path_buf());
        assert!(storage.open(RECORD).is_err());
        assert!(storage.get("change-1", 1).is_err());
    }
}
