// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::fs;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use ix_trace_rs::implements;
use quoin_store::trusted_git;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::error::CoreError;
use crate::ops::design_approval::model::{
    self, COMMON, COMMON_REVISION, Coordinate, Envelope, Input, Kind, MACHINE, MODEL, MODEL_SHA256,
    Object, Principal, QUOIN, Reference, Revision, Role,
};

use super::store::Provenance;
use super::{bounded_file, decode_strict, fail, io_unknown, owners, trusted_path};

const ENROLLMENT_BOUND: u64 = 4 * 1024 * 1024;
pub(super) const DOCUMENT_BOUND: u64 = 2 * 1024 * 1024;
const SOURCE: &str = "design-approval-enrollment";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enrollment {
    schema: String,
    pub(super) repository_root: PathBuf,
    pub(super) repository_id: String,
    pub(super) program_revision: Coordinate,
    pub(super) command_repository: PathBuf,
    command_prefix: PathBuf,
    command_head_ref: String,
    pub(super) document_repository: PathBuf,
    pub(super) verifier: PathBuf,
    pub(super) allowed_signers: PathBuf,
    pub(super) store: PathBuf,
    pub(super) modules: Vec<ModulePin>,
    pub(super) clock: Reference,
    approved_model: String,
    approved_model_sha256: String,
    approved_common_contract: String,
    approved_common_revision: String,
    grants: Vec<Grant>,
    pub(super) revisions: Vec<EnrolledRevision>,
    #[serde(skip)]
    pub(super) generation: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    signer: String,
    principal: Principal,
    role: Role,
    authority: Coordinate,
    subject: Revision,
    revoked: bool,
    delegated_by: Option<Coordinate>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EnrolledRevision {
    pub(super) subject: Revision,
    pub(super) authors: Vec<Principal>,
    pub(super) authorship: Reference,
    pub(super) scope: Scope,
    pub(super) documents: Vec<PathBuf>,
    pub(super) governing_machines: Vec<MachineDocument>,
    pub(super) boundary_contracts: Vec<ContractDocument>,
    pub(super) design_assessment: Option<DesignAssessment>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ModulePin {
    pub(super) root: PathBuf,
    digest: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    pub(super) paths: Vec<PathBuf>,
    pub(super) exclusions: Vec<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MachineDocument {
    pub(super) id: String,
    pub(super) path: PathBuf,
    pub(super) relation: String,
    pub(super) related_from: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContractDocument {
    pub(super) subject: model::SpecRef,
    pub(super) path: PathBuf,
    pub(super) relation: String,
    pub(super) related_from: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DesignAssessment {
    pub(super) subject: Revision,
    pub(super) decided_by: Principal,
    pub(super) no_further_design: bool,
    pub(super) original: Reference,
}

impl Enrollment {
    #[implements("FR-311-AC-1")]
    pub(super) fn load(path: &Path, uid: u32) -> Result<Self, CoreError> {
        trusted_path(path, uid)?;
        let bytes = bounded_file(path, ENROLLMENT_BOUND)?;
        let mut enrollment: Self = decode_strict(&bytes)?;
        if enrollment.schema != "quoin.m02-enrollment/v1"
            || enrollment.approved_model != MODEL
            || enrollment.approved_model_sha256 != MODEL_SHA256
            || digest(MACHINE.as_bytes()) != MODEL_SHA256
            || enrollment.approved_common_contract != COMMON
            || enrollment.approved_common_revision != COMMON_REVISION
        {
            return Err(fail(
                SOURCE,
                "approved M02 and FR-020 artifact binding unavailable",
            ));
        }
        if !token(&enrollment.repository_id)
            || enrollment.program_revision.subject.kind != "program"
            || !coordinate(&enrollment.program_revision)
            || !relative_path(&enrollment.command_prefix)
            || !enrollment.command_head_ref.starts_with("refs/heads/")
            || !reference(&enrollment.clock)
        {
            return Err(fail(
                SOURCE,
                "deployment identity or command scope is invalid",
            ));
        }
        for trusted in [
            &enrollment.command_repository,
            &enrollment.document_repository,
            &enrollment.verifier,
            &enrollment.allowed_signers,
            &enrollment.store,
        ]
        .into_iter()
        .chain(enrollment.modules.iter().map(|module| &module.root))
        {
            trusted_path(trusted, uid)?;
            if trusted.starts_with(&enrollment.repository_root) {
                return Err(fail(
                    SOURCE,
                    "trust source is inside the candidate checkout",
                ));
            }
        }
        for module in &enrollment.modules {
            if module.digest != module_digest(&module.root, uid)? {
                return Err(fail(
                    SOURCE,
                    "actual validation modules differ from the enrolled pins",
                ));
            }
        }
        for source in [
            &enrollment.command_repository,
            &enrollment.document_repository,
        ] {
            let git_dir = source.join(".git");
            trusted_path(&git_dir, uid)?;
            if !git_dir.is_dir()
                || git_dir
                    .join("objects/info/alternates")
                    .symlink_metadata()
                    .is_ok()
            {
                return Err(fail(SOURCE, "enrolled Git object database is redirected"));
            }
        }
        super::private_store(&enrollment.store, uid)?;
        enrollment.generation = enrollment_generation(path, &bytes, &enrollment)?;
        Ok(enrollment)
    }

    pub(super) fn repository(&self, actual: &str) -> Result<(), CoreError> {
        let actual = Path::new(actual);
        let canonical = actual
            .canonicalize()
            .map_err(|error| io_unknown("repository", error))?;
        if canonical != self.repository_root || actual != canonical {
            return Err(fail(
                SOURCE,
                "repository is not the exact enrolled candidate root",
            ));
        }
        Ok(())
    }

    pub(super) fn revision(&self, subject: &Revision) -> Result<&EnrolledRevision, CoreError> {
        let mut records = self
            .revisions
            .iter()
            .filter(|record| record.subject == *subject);
        let Some(record) = records.next() else {
            return Err(fail(
                SOURCE,
                "exact revision authorship and scope are unavailable",
            ));
        };
        if subject.specification.repository != self.repository_id
            || !token(&subject.specification.specification_id)
            || !object_id(&subject.revision)
            || !model::exact_nonempty(
                record
                    .authors
                    .iter()
                    .map(|author| (&author.issuer, &author.id)),
            )
            || !record.authors.iter().all(principal)
            || !reference(&record.authorship)
            || records.next().is_some()
        {
            return Err(fail(SOURCE, "revision authorship or scope is ambiguous"));
        }
        let object = trusted_git::read(
            &self.document_repository,
            &["cat-file", "-t", &subject.revision],
        );
        if object.as_deref() != Some(b"commit\n") {
            return Err(fail(SOURCE, "enrolled document revision is unreadable"));
        }
        Ok(record)
    }

    #[implements("FR-311-AC-1")]
    pub(super) fn signed<T: serde::de::DeserializeOwned>(
        &self,
        commit: &str,
        path: &str,
    ) -> Result<(T, Provenance, String), CoreError> {
        let requested_path = Path::new(path);
        if !object_id(commit)
            || !relative_path(requested_path)
            || !requested_path.starts_with(&self.command_prefix)
            || requested_path.extension().and_then(std::ffi::OsStr::to_str) != Some("json")
        {
            return Err(fail(
                "signed-input",
                "invalid immutable commit or input path",
            ));
        }
        let repo = &self.command_repository;
        if !git_succeeds(
            repo,
            &[
                "merge-base",
                "--is-ancestor",
                commit,
                self.command_head_ref.as_str(),
            ],
        ) {
            return Err(fail(
                "signed-input",
                "introducing commit is outside the enrolled command history",
            ));
        }
        let bytes = git_document(repo, commit, path)
            .ok_or_else(|| fail("signed-input", "input bytes unavailable"))?;
        verify_introduction(repo, commit, path)?;
        let signer = self.signer(commit)?;
        let input = decode_strict(&bytes)?;
        let provenance = Provenance {
            commit: commit.into(),
            path: path.into(),
            digest: digest(&bytes),
            original: String::from_utf8(bytes)
                .map_err(|error| io_unknown("signed-input", error))?,
            signer: Some(signer.clone()),
            board_binding: None,
        };
        Ok((input, provenance, signer))
    }

    fn signer(&self, commit: &str) -> Result<String, CoreError> {
        let result = super::super::engineering_assurance_call_offline(
            &self.verifier,
            "signature-verify",
            &serde_json::json!({
                "protocol": "engineering-assurance.signature-verify-request/v1",
                "repository": self.command_repository,
                "revision": commit,
                "kind": "commit",
                "allowed_signers": self.allowed_signers,
            }),
        )
        .map_err(|error| io_unknown("signature-verify", error))?;
        let verified: serde_json::Value =
            decode_strict(&result.stdout).map_err(|error| io_unknown("signature-verify", error))?;
        let field = |name| verified.get(name).and_then(serde_json::Value::as_str);
        let signer = verified.get("signer");
        let signing_principal = signer
            .and_then(|value| value.get("principal"))
            .and_then(serde_json::Value::as_str)
            .filter(|value| token(value));
        if result.status.success()
            && field("protocol") == Some("engineering-assurance.signature-verify-result/v1")
            && field("kind") == Some("commit")
            && field("status") == Some("signed_valid")
            && field("verified_commit_id") == Some(commit)
            && signer
                .and_then(|value| value.get("mapping"))
                .and_then(serde_json::Value::as_str)
                == Some("mapped")
            && let Some(principal) = signing_principal
        {
            return Ok(principal.into());
        }
        Err(fail(
            "signature-verify",
            "original introducing commit lacks an exact verified signer",
        ))
    }

    pub(super) fn authorize(
        &self,
        signer: &str,
        event: &Envelope<Object>,
    ) -> Result<(), CoreError> {
        if self
            .grants
            .iter()
            .any(|grant| grant.signer == signer && grant.principal != event.producer_identity)
        {
            return Err(fail(
                SOURCE,
                "the verified signer does not map to one exact principal",
            ));
        }
        let mut matching = self.grants.iter().filter(|grant| {
            grant.signer == signer
                && grant.principal == event.producer_identity
                && grant.role == event.producer
                && grant.subject == event.subject_revision
                && grant.authority == event.authority_reference
        });
        let authorized = matching
            .next()
            .is_some_and(|grant| !grant.revoked && self.delegation_current(grant));
        if !authorized || matching.next().is_some() {
            return Err(fail(SOURCE, "current exact principal grant is unavailable"));
        }
        Ok(())
    }

    fn delegation_current(&self, grant: &Grant) -> bool {
        let mut cursor = grant;
        for _ in 0..self.grants.len() {
            let Some(parent) = &cursor.delegated_by else {
                return true;
            };
            let mut parents = self.grants.iter().filter(|other| {
                other.authority == *parent
                    && other.subject == grant.subject
                    && other.role == grant.role
            });
            let Some(parent) = parents.next() else {
                return false;
            };
            if parent.revoked || parents.next().is_some() {
                return false;
            }
            cursor = parent;
        }
        false
    }

    pub(super) fn check_envelope(
        &self,
        subject: &Revision,
        event: &Envelope<Object>,
    ) -> Result<Input, CoreError> {
        let occurred = OffsetDateTime::parse(&event.occurred_at.timestamp, &Rfc3339);
        let observed = OffsetDateTime::parse(&event.observed_at, &Rfc3339);
        if *subject != event.subject_revision
            || event.subject_id != subject.specification
            || event.subject_kind != "specification"
            || event.program_revision != self.program_revision
            || event.model_revision.subject.kind != "model_revision"
            || event.model_revision.subject.issuer != QUOIN
            || event.model_revision.subject.issued_id != "M02"
            || event.model_revision.revision != MODEL
            || event.schema_version != "1"
            || !event_identity(&event.event_id)
            || !principal(&event.producer_identity)
            || !coordinate(&event.authority_reference)
            || !token(&event.correlation_id)
            || !reference(&event.occurred_at.clock)
            || !matches!((occurred, observed), (Ok(before), Ok(after)) if before <= after)
            || !event.evidence_references.iter().all(reference)
            || (matches!(
                event.event_kind,
                Kind::E016 | Kind::E017 | Kind::E322 | Kind::E331
            ) && event.causation_event_id.is_none())
            || event
                .causation_event_id
                .as_ref()
                .is_some_and(|cause| !event_identity(cause) || *cause == event.event_id)
            || [
                &event.case_revision,
                &event.assignment_epoch,
                &event.session_generation,
                &event.provider_generation,
            ]
            .into_iter()
            .flatten()
            .any(|value| !coordinate(value))
            || event
                .effect_intent_id
                .as_ref()
                .is_some_and(|value| !reference(value))
        {
            return Err(fail(
                "signed-input",
                "event envelope is outside its enrolled authority or subject",
            ));
        }
        input(event)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "validate and project the complete original Board envelope together"
    )]
    pub(super) fn project_board(
        &self,
        query: &owners::OwnerQuery,
        source: owners::PeerEvent,
    ) -> Result<(Envelope<Object>, Input, Provenance), CoreError> {
        let invalid = || {
            fail(
                "M45/M46-owner-event",
                "original Board scope, envelope or provider readback is unverified",
            )
        };
        if source.revision != query.revision
            || self.program_revision != query.program_revision
            || !principal(&source.principal)
            || !reference(&source.provider_receipt)
            || !event_identity(&query.original)
            || matches!(&source.binding, owners::BoardBinding::Review { receipt, .. }
                if receipt.value != source.provider_receipt)
        {
            return Err(invalid());
        }
        let raw = crate::protocol::canonical_json(&source.original)?;
        if raw.len() > 2 * 1024 * 1024 {
            return Err(invalid());
        }
        let original: BoardEnvelope = decode_strict(raw.as_bytes())?;
        let (role, input, body_fields, subject) = match original.event_kind {
            Kind::E191 => (
                Role::Reviewer,
                Input::Review,
                &["review", "exact_head", "method", "author", "record_id"][..],
                "review",
            ),
            Kind::E192 => (
                Role::FindingReader,
                Input::Finding,
                &["review", "finding", "evidence", "severity"][..],
                "finding",
            ),
            Kind::E194 => (
                Role::FindingReader,
                Input::Verification,
                &["finding", "correction_head", "targeted_tests"][..],
                "finding",
            ),
            _ => return Err(invalid()),
        };
        if original.event_id != query.original
            || original.event_id.issuer != model::BOARD
            || original.producer_identity != source.principal
            || original.producer.is_empty()
            || original.schema_version != "1"
            || original.program_revision != query.program_revision
            || original.subject_kind != subject
            || original.subject_id.is_empty()
            || original.subject_revision.is_empty()
            || !source.binding.matches_envelope(&original)
            || original
                .causation_event_id
                .as_ref()
                .is_none_or(|cause| !event_identity(cause) || *cause == original.event_id)
            || original.model_revision.subject.issuer != model::BOARD
            || original.model_revision.revision != "afd561e4c1af20fdad5173eed03e8ee83703547b"
            || !coordinate(&original.authority_reference)
            || !original.evidence_references.iter().all(reference)
            || !token(&original.correlation_id)
            || !reference(&original.occurred_at.clock)
            || !matches!(
                (OffsetDateTime::parse(&original.occurred_at.timestamp, &Rfc3339),
                    OffsetDateTime::parse(&original.observed_at, &Rfc3339)),
                (Ok(before), Ok(after)) if before <= after
            )
            || original
                .payload
                .get("occurred_at")
                .and_then(serde_json::Value::as_str)
                != Some(original.occurred_at.timestamp.as_str())
            || original.payload.len() != 1 + body_fields.len()
            || !body_fields
                .iter()
                .all(|field| board_value(&original.payload, field))
        {
            return Err(invalid());
        }
        let actor = match &source.binding {
            owners::BoardBinding::Review { author, .. } => author.value.clone(),
            _ => original.producer_identity,
        };
        let mut evidence_references = original.evidence_references;
        evidence_references.push(source.provider_receipt);
        let event = Envelope {
            event_id: original.event_id,
            event_kind: original.event_kind,
            schema_version: original.schema_version,
            producer: role,
            producer_identity: actor,
            subject_kind: "specification".into(),
            subject_id: query.revision.specification.clone(),
            subject_revision: query.revision.clone(),
            occurred_at: original.occurred_at,
            observed_at: original.observed_at,
            authority_reference: original.authority_reference,
            model_revision: original.model_revision,
            correlation_id: original.correlation_id,
            causation_event_id: original.causation_event_id,
            evidence_references,
            program_revision: original.program_revision,
            case_revision: original.case_revision,
            assignment_epoch: original.assignment_epoch,
            session_generation: original.session_generation,
            provider_generation: original.provider_generation,
            effect_intent_id: original.effect_intent_id,
            payload: original.payload,
        };
        let provenance = Provenance {
            commit: String::new(),
            path: String::new(),
            digest: digest(raw.as_bytes()),
            original: raw,
            signer: None,
            board_binding: Some(source.binding),
        };
        Ok((event, input, provenance))
    }
}

#[cfg(unix)]
fn enrollment_generation(
    path: &Path,
    data: &[u8],
    enrollment: &Enrollment,
) -> Result<String, CoreError> {
    use std::os::unix::fs::MetadataExt as _;
    let signer_source = bounded_file(&enrollment.allowed_signers, ENROLLMENT_BOUND)?;
    let identities = [path, &enrollment.allowed_signers, &enrollment.verifier]
        .into_iter()
        .map(|path| {
            let source = metadata(path)?;
            Ok((
                source.dev(),
                source.ino(),
                source.len(),
                source.mtime(),
                source.mtime_nsec(),
                source.ctime(),
                source.ctime_nsec(),
            ))
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    // The lock serializes administrative updates. The generation additionally
    // distinguishes a prior signed intake from the current installed cut.
    Ok(format!(
        "{}:{}:{identities:?}",
        digest(data),
        digest(&signer_source)
    ))
}

#[cfg(not(unix))]
fn enrollment_generation(_: &Path, _: &[u8], _: &Enrollment) -> Result<String, CoreError> {
    Err(fail(
        SOURCE,
        "protected enrollment comparison is unavailable for this host",
    ))
}

fn verify_introduction(repo: &Path, commit: &str, path: &str) -> Result<(), CoreError> {
    let unavailable = || {
        fail(
            "signed-input",
            "complete introducing commit and parent provenance is unavailable",
        )
    };
    if trusted_git::read(repo, &["rev-parse", "--is-shallow-repository"]).as_deref()
        != Some(b"false\n")
    {
        return Err(unavailable());
    }
    let raw = bounded_git_read(repo, &["cat-file", "commit", commit], DOCUMENT_BOUND)
        .ok_or_else(unavailable)?;
    let headers = std::str::from_utf8(&raw)
        .ok()
        .and_then(|content| content.split_once("\n\n"))
        .map(|(headers, _)| headers)
        .ok_or_else(unavailable)?;
    let parents: Vec<_> = headers
        .lines()
        .filter_map(|line| line.strip_prefix("parent "))
        .collect();
    let introduced = |comparison: &[&str]| {
        let mut args = vec![
            "--literal-pathspecs",
            "diff-tree",
            "-r",
            "--no-commit-id",
            "--no-renames",
            "--diff-filter=A",
            "--name-only",
            "-z",
        ];
        args.extend_from_slice(comparison);
        args.extend(["--", path]);
        bounded_git_read(repo, &args, 4096)
            .is_some_and(|result| result.strip_suffix(&[0]) == Some(path.as_bytes()))
    };
    if parents.is_empty() {
        if introduced(&["--root", commit]) {
            return Ok(());
        }
    } else if parents
        .iter()
        .all(|parent| object_id(parent) && introduced(&[parent, commit]))
    {
        return Ok(());
    }
    Err(unavailable())
}

pub(super) fn module_digest(root: &Path, uid: u32) -> Result<String, CoreError> {
    let mut directories = vec![root.to_path_buf()];
    let mut files = std::collections::BTreeMap::new();
    let mut visited = 0_usize;
    let mut bytes = 0_usize;
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).map_err(|error| io_unknown("module-pin", error))? {
            let path = entry
                .map_err(|error| io_unknown("module-pin", error))?
                .path();
            visited += 1;
            if visited > 2_048 {
                return Err(fail(
                    "module-pin",
                    "enrolled module exceeds the entry bound",
                ));
            }
            trusted_path(&path, uid)?;
            if path.is_dir() {
                directories.push(path);
            } else {
                let file = bounded_file(&path, DOCUMENT_BOUND)?;
                bytes += file.len();
                if bytes > 32 * 1024 * 1024 {
                    return Err(fail("module-pin", "enrolled module exceeds the byte bound"));
                }
                let name = path
                    .strip_prefix(root)
                    .map_err(|error| io_unknown("module-pin", error))?;
                let name = name
                    .to_str()
                    .ok_or_else(|| fail("module-pin", "module filename is not UTF-8"))?;
                files.insert(name.to_owned(), digest(&file));
            }
        }
    }
    if !files.contains_key("manifest.yaml") {
        return Err(fail("module-pin", "module manifest is unavailable"));
    }
    Ok(digest(crate::protocol::canonical_json(&files)?.as_bytes()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BoardEnvelope {
    event_id: model::EventId,
    event_kind: Kind,
    schema_version: String,
    producer: String,
    producer_identity: Principal,
    subject_kind: String,
    subject_id: Object,
    subject_revision: Object,
    occurred_at: model::Occurrence,
    observed_at: String,
    authority_reference: Coordinate,
    model_revision: Coordinate,
    correlation_id: String,
    causation_event_id: Option<model::EventId>,
    evidence_references: Vec<Reference>,
    program_revision: Coordinate,
    case_revision: Option<Coordinate>,
    assignment_epoch: Option<Coordinate>,
    session_generation: Option<Coordinate>,
    provider_generation: Option<Coordinate>,
    effect_intent_id: Option<Reference>,
    payload: Object,
}

impl owners::BoardBinding {
    fn matches_envelope(&self, event: &BoardEnvelope) -> bool {
        let member = |name| {
            event
                .payload
                .get(name)
                .and_then(serde_json::Value::as_object)
        };
        let (subject, revision) = match self {
            Self::Review {
                review,
                head,
                author,
                receipt,
                subject,
                subject_revision,
            } if event.event_kind == Kind::E191
                && subject.value == review.value
                && uuid(&review.value)
                && object_id(&head.value)
                && reference(&receipt.value)
                && member("review") == Some(&review.raw)
                && member("exact_head") == Some(&head.raw)
                && member("record_id") == Some(&receipt.raw)
                && member("author") == Some(&author.raw)
                && principal(&author.value) =>
            {
                (&subject.raw, subject_revision)
            }
            Self::Finding {
                review,
                finding,
                subject,
                subject_revision,
            } if event.event_kind == Kind::E192
                && uuid(&review.value)
                && reference(&finding.id)
                && subject.value == finding.id
                && member("review") == Some(&review.raw)
                && member("finding") == Some(&finding.record) =>
            {
                (&subject.raw, subject_revision)
            }
            Self::Verification {
                finding,
                head,
                proposal,
                subject,
                subject_revision,
            } if event.event_kind == Kind::E194
                && object_id(&head.value)
                && reference(&finding.id)
                && subject.value == finding.id
                && event_identity(proposal)
                && event.causation_event_id.as_ref() == Some(proposal)
                && member("finding") == Some(&finding.record)
                && member("correction_head") == Some(&head.raw) =>
            {
                (&subject.raw, subject_revision)
            }
            _ => return false,
        };
        &event.subject_id == subject && &event.subject_revision == revision
    }
}

fn board_value(payload: &Object, field: &str) -> bool {
    let value = payload.get(field);
    if matches!(field, "evidence" | "targeted_tests") {
        return value
            .and_then(serde_json::Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.as_object().is_some_and(|item| !item.is_empty()))
            });
    }
    value
        .and_then(serde_json::Value::as_object)
        .is_some_and(|item| !item.is_empty())
}

#[allow(
    clippy::too_many_lines,
    reason = "one typed payload and exact scope check per admitted kind"
)]
fn input(event: &Envelope<Object>) -> Result<Input, CoreError> {
    let invalid = || {
        fail(
            "signed-input",
            "event kind, payload and authenticated producer do not agree",
        )
    };
    let revision = &event.subject_revision;
    let timestamp = event
        .payload
        .get("occurred_at")
        .and_then(serde_json::Value::as_str);
    if timestamp != Some(&event.occurred_at.timestamp) {
        return Err(invalid());
    }
    match (
        event.event_kind,
        event.producer,
        event.event_id.issuer.as_str(),
    ) {
        (Kind::E015, Role::SpecSteward | Role::Planner, QUOIN) => {
            let item: model::Declaration = from_payload(event)?;
            if &item.revision == revision
                && item.specification == revision.specification
                && item.requirements.iter().all(|requirement| {
                    requirement.specification == item.specification && token(&requirement.id)
                })
            {
                return Ok(Input::Declaration(item));
            }
        }
        (Kind::E016, Role::Designer, QUOIN) => {
            let item: model::Submission = from_payload(event)?;
            if &item.design_revision == revision
                && item.machines.iter().all(|id| token(id))
                && event.causation_event_id.is_some()
            {
                return Ok(Input::Submission(item));
            }
        }
        (Kind::E322, Role::Designer, QUOIN) => {
            let item: model::Started = from_payload(event)?;
            if &item.specification_revision == revision
                && item.designer == event.producer_identity
                && event.causation_event_id.is_some()
            {
                return Ok(Input::Start(item));
            }
        }
        (Kind::E331, Role::Owner, QUOIN) => {
            let item: model::Withdrawal = from_payload(event)?;
            if &item.revision == revision && reason(&item.reason) {
                return Ok(Input::Withdrawal(item));
            }
        }
        (Kind::ApprovalRequested, Role::Owner, QUOIN) => {
            let item: model::ApprovalRequest = from_payload(event)?;
            if &item.specification_revision == revision
                && item.requested_by == event.producer_identity
                && uuid(&item.owner_approval_request_id)
                && item.owner_approval_request_id != event.event_id.event_id
            {
                return Ok(Input::Approval(item));
            }
        }
        (Kind::RetirementRequested, Role::Owner, QUOIN) => {
            let item: model::RetirementRequest = from_payload(event)?;
            let disposition = match &item.disposition {
                model::Retirement::Successor(specification) => {
                    token(&specification.repository) && token(&specification.specification_id)
                }
                model::Retirement::Withdrawn(reason_value) => reason(reason_value),
            };
            if &item.revision == revision
                && item.requested_by == event.producer_identity
                && uuid(&item.owner_retirement_request_id)
                && item.owner_retirement_request_id != event.event_id.event_id
                && disposition
            {
                return Ok(Input::Retirement(item));
            }
        }
        (Kind::E017, Role::Reviewer, QUOIN) => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Attempt {
                occurred_at: String,
                revision: Revision,
                methods: Vec<Object>,
                findings: Vec<Object>,
            }
            let attempt: Attempt = from_payload(event)?;
            if &attempt.revision == revision
                && Some(attempt.occurred_at.as_str()) == timestamp
                && attempt.methods.len() <= 128
                && attempt.findings.len() <= 2_048
                && event.causation_event_id.is_some()
            {
                return Ok(Input::SelfReview);
            }
        }
        _ => {}
    }
    Err(invalid())
}

pub(super) fn from_payload<T: serde::de::DeserializeOwned>(
    event: &Envelope<Object>,
) -> Result<T, CoreError> {
    serde_json::from_value(serde_json::Value::Object(event.payload.clone()))
        .map_err(|error| io_unknown("signed-input", error))
}

pub(super) fn git_document(repo: &Path, commit: &str, path: &str) -> Option<Vec<u8>> {
    if !relative_path(Path::new(path)) {
        return None;
    }
    let object = format!("{commit}:{path}");
    let size = trusted_git::read(repo, &["cat-file", "-s", &object])?;
    let size: u64 = std::str::from_utf8(&size).ok()?.trim().parse().ok()?;
    if size > DOCUMENT_BOUND {
        return None;
    }
    let bytes = bounded_git_read(repo, &["cat-file", "blob", &object], DOCUMENT_BOUND)?;
    (u64::try_from(bytes.len()).ok() == Some(size)).then_some(bytes)
}

pub(super) fn bounded_git_read(repo: &Path, args: &[&str], limit: u64) -> Option<Vec<u8>> {
    let mut child = trusted_git::command(repo, args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .and_then(|stdout| stdout.take(limit + 1).read_to_end(&mut bytes).ok());
    let within_limit = read
        .and_then(|read| u64::try_from(read).ok())
        .is_some_and(|read| read <= limit);
    if !within_limit {
        let _ = child.kill();
    }
    child
        .wait()
        .ok()
        .filter(|status| within_limit && status.success())
        .map(|_| bytes)
}

fn git_succeeds(repo: &Path, arguments: &[&str]) -> bool {
    trusted_git::command(repo, arguments)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(super) fn relative_path(value: &Path) -> bool {
    value
        .to_str()
        .is_some_and(|value| value.len() <= 1024 && !value.contains([':', '\\', '\n', '\r']))
        && value.components().next().is_some()
        && value
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

pub(super) fn object_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub(super) fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

pub(super) fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .is_ok_and(|uuid| !uuid.is_nil() && uuid.hyphenated().to_string() == value)
}

fn principal(value: &Principal) -> bool {
    token(&value.issuer) && token(&value.id)
}

fn reason(value: &model::Reason) -> bool {
    token(&value.code) && !value.detail.trim().is_empty() && value.detail.len() <= 4096
}

pub(super) fn event_identity(value: &model::EventId) -> bool {
    token(&value.issuer) && uuid(&value.event_id)
}

pub(super) fn reference(value: &Reference) -> bool {
    token(&value.kind) && token(&value.issuer) && token(&value.issued_id)
}

pub(super) fn coordinate(value: &Coordinate) -> bool {
    reference(&value.subject) && token(&value.revision)
}

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(super) fn metadata(path: &Path) -> Result<fs::Metadata, CoreError> {
    fs::symlink_metadata(path).map_err(|error| io_unknown(SOURCE, error))
}
