// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! Bounded access to retained record revisions.

use std::fs;
use std::path::{Component, Path, PathBuf};

use quoin_change_assurance::error::Subject;
use quoin_change_assurance::ids::{RecordId, Revision};
use quoin_change_assurance::intake::disk::DiskEvidenceStore;
use quoin_change_assurance::{
    ChangeAssuranceRecord, read_change_record_with_digest, write_change_record,
};
use quoin_store::parse_strict_json_str;
use quoin_store::store::change_assurance_root;

use crate::ServerError;

const MAX_RECORD_BYTES: u64 = 1_048_576;
const MAX_RECORDS_SCANNED: usize = 10_000;
const MAX_DIRECTORY_DEPTH: usize = 8;

/// Access to immutable records within one configured repository.
#[derive(Clone, Debug)]
pub(crate) struct RecordStorage {
    repository: PathBuf,
}

impl RecordStorage {
    /// Construct an adapter rooted at a fixed repository path.
    pub(crate) fn new(repository: PathBuf) -> Self {
        Self { repository }
    }

    /// Read and integrity-check one exact revision.
    pub(crate) fn get(&self, record_id: &str, revision: u64) -> Result<Option<RecordView>, String> {
        let id = validate_id(record_id)?;
        let revision = Revision::new(revision, Subject::Record, "revision")
            .map_err(|error| error.to_string())?;
        let store = DiskEvidenceStore::new(&self.repository);
        read_change_record_with_digest(&store, &id, revision)
            .map_err(|error| error.to_string())?
            .map(|(record, digest)| RecordView::new(record, digest))
            .transpose()
    }

    /// Return latest revisions with an explicit human-work signal, bounded to a fixed scan.
    pub(crate) fn needing_person(&self, limit: usize) -> Result<Vec<RecordView>, String> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let root = change_assurance_root(&self.repository).join("records");
        if fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err("record store root is not a regular directory".to_owned());
        }
        let mut candidates: Vec<(String, u64)> = Vec::new();
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut directories = vec![(root.clone(), 0_usize)];
        let mut visited = 0_usize;
        while let Some((directory, depth)) = directories.pop() {
            if depth > MAX_DIRECTORY_DEPTH {
                continue;
            }
            let entries = fs::read_dir(&directory).map_err(|error| error.to_string())?;
            for entry in entries {
                visited += 1;
                if visited > MAX_RECORDS_SCANNED {
                    break;
                }
                let entry = entry.map_err(|error| error.to_string())?;
                let metadata =
                    fs::symlink_metadata(entry.path()).map_err(|error| error.to_string())?;
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    directories.push((entry.path(), depth + 1));
                } else if metadata.is_file()
                    && entry.path().extension().is_some_and(|ext| ext == "json")
                {
                    if let Some((id, revision)) = relative_identity(&root, &entry.path()) {
                        candidates.push((id, revision));
                    }
                }
            }
            if visited > MAX_RECORDS_SCANNED {
                break;
            }
        }
        candidates.sort_by(|left, right| left.0.cmp(&right.0).then(right.1.cmp(&left.1)));
        let mut seen = std::collections::BTreeSet::new();
        let mut output = Vec::new();
        for (id, revision) in candidates {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(view) = self.get(&id, revision)?
                && (view.model.review_workflow.signed_approval.required
                    || !view.model.definition.unknowns.is_empty())
            {
                output.push(view);
                if output.len() >= limit {
                    break;
                }
            }
        }
        Ok(output)
    }

    /// Open one validated genesis record. Existing retained content is immutable.
    pub(crate) fn open(&self, text: &str) -> Result<bool, String> {
        if text.len() > MAX_RECORD_BYTES as usize {
            return Err("record exceeds 1 MiB".to_owned());
        }
        let value = parse_strict_json_str(text).map_err(|error| error.to_string())?;
        let record = ChangeAssuranceRecord::from_json(&value).map_err(|error| error.to_string())?;
        if !record.revision.is_genesis() {
            return Err("open accepts only genesis revision 1".to_owned());
        }
        let mut store = DiskEvidenceStore::new(&self.repository);
        write_change_record(&mut store, &record)
            .map(|published| published == quoin_change_assurance::Published::Retained)
            .map_err(|error| error.to_string())
    }
}

/// A validated record and its retained content digest.
pub(crate) struct RecordView {
    pub(crate) record: String,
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
}

impl FromViewParts for ChangeAssuranceRecordJson {
    fn from_parts(record: &ChangeAssuranceRecord, digest: String) -> Self {
        Self {
            record_id: record.record_id.to_string(),
            revision: record.revision.get(),
            repository: record.subject.repository.as_str().to_owned(),
            base_revision: record.subject.base_revision.as_str().to_owned(),
            scope: record.subject.scope.clone(),
            signed_approval_required: record.review_workflow.signed_approval.required,
            unknown_count: record.definition.unknowns.len(),
            content_digest: digest,
        }
    }
}

trait FromViewParts {
    fn from_parts(record: &ChangeAssuranceRecord, digest: String) -> Self;
}

impl RecordView {
    fn new(record: ChangeAssuranceRecord, digest: String) -> Result<Self, String> {
        let summary = ChangeAssuranceRecordJson::from_parts(&record, digest.clone());
        let value = record.to_json().map_err(|error| error.to_string())?;
        let rendered =
            quoin_store::json::pretty::canonical_json(&value).map_err(|error| error.to_string())?;
        let record_json = serde_json::json!({"summary": summary, "record": rendered}).to_string();
        Ok(Self {
            record: record_json,
            model: record,
        })
    }
}

fn validate_id(value: &str) -> Result<RecordId, String> {
    if value
        .split('/')
        .any(|component| matches!(component, "." | ".."))
    {
        return Err("record id cannot contain dot path components".to_owned());
    }
    RecordId::parse(value, Subject::Record, "record_id").map_err(|error| error.to_string())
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

#[cfg(test)]
mod tests {
    use super::RecordStorage;

    const RECORD: &str = r#"{
      "schema_version":2,"record_type":"change_assurance","record_id":"change-1","revision":1,
      "subject":{"repository":"agent-ix/quoin","base_revision":"abc123","scope":["src/evidence"]},
      "source_connections":[{"source_id":"FR-063","kind":"requirement","revision":"1","path":"spec/functional/FR-063-change-assurance-record-integrity.md"}],
      "impact_snapshot":{"identity":"impact-1","revision":"1","completeness":"complete","truncated":false,"gaps":[]},
      "definition":{"requirements":[{"id":"FR-063","statement":"record it","source_ids":["FR-063"]}],"preservation_constraints":[],"proof_obligations":[{"proof_id":"proof-1","statement":"tests pass","obligation_ids":["FR-063-AC-1"],"evidence_kind":"Unit","command":{"argv":["cargo","test"],"working_directory":"."},"tool_identity":"cargo","configuration_ref":"config/test.toml"}],"unknowns":[]},
      "review_workflow":{"run_id":"run-1","decision_event_kind":"change_assurance.review_decided","signed_approval":{"required":false,"signature_kinds":[],"approvers":[]}}
    }"#;

    #[test]
    fn plat_2369_reads_exact_record_and_returns_integrity_digest() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf());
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
        assert!(read.record.contains("content_digest"));
        assert!(read.record.contains("\"revision\":1"));
    }

    #[test]
    fn plat_2369_needs_person_list_is_bounded_and_marks_decision_status_unknown() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf());
        let human_work = RECORD
            .replace("\"required\":false", "\"required\":true")
            .replace("\"signature_kinds\":[]", "\"signature_kinds\":[\"ssh\"]");
        assert!(storage.open(&human_work).expect("open policy record"));
        assert_eq!(storage.needing_person(0).expect("zero limit").len(), 0);
        assert_eq!(storage.needing_person(1000).expect("max limit").len(), 1);
        let unknown_work = RECORD
            .replace("\"record_id\":\"change-1\"", "\"record_id\":\"change-2\"")
            .replace("\"unknowns\":[]", "\"unknowns\":[{\"id\":\"unknown-1\",\"statement\":\"person needed\",\"disposition\":\"open\",\"owner\":\"team\"}]");
        assert!(storage.open(&unknown_work).is_ok());
        assert_eq!(
            storage
                .needing_person(100)
                .expect("list latest records")
                .len(),
            2
        );
    }

    #[test]
    fn plat_2369_open_accepts_genesis_only_and_preserves_existing_revision() {
        let temp = tempfile::tempdir().expect("temp dir");
        let storage = RecordStorage::new(temp.path().to_path_buf());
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
        let storage = RecordStorage::new(temp.path().to_path_buf());
        assert!(storage.get("../escape", 1).is_err());
        assert!(storage.get("change-1/../escape", 1).is_err());
    }
}
