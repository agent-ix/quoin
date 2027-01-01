// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::Path;

use ix_trace_rs::implements;
use quoin_store::store::{Content, StorePath, fsync_directory, publish};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreErrorCode};
use crate::ops::design_approval::model::{
    Envelope, EventId, Object, Phase, Revision, RevisionState,
};
use crate::ops::design_approval::reducer::{Decision, Rejection};
use crate::protocol::canonical_json;

use super::{bounded_file, decode_strict, store_error};

const MAX_SNAPSHOT: u64 = 32 * 1024 * 1024;
const FORMAT: &str = "quoin.m02-state/v1";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Provenance {
    pub(super) commit: String,
    pub(super) path: String,
    pub(super) digest: String,
    pub(super) original: String,
    pub(super) signer: Option<String>,
    pub(super) board_binding: Option<super::owners::BoardBinding>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub(super) original: Envelope<Object>,
    pub(super) provenance: Provenance,
    pub(super) request_id: Option<String>,
    pub(super) admitted_version: u64,
    pub(super) admitted_phase: Phase,
    pub(super) admitted_revision: Revision,
    pub(super) decision: Option<Decision>,
    pub(super) rejection: Option<Rejection>,
    pub(super) handoffs: Vec<Handoff>,
    pub(super) validation: Option<crate::ops::design_approval::reducer::Validation>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Handoff {
    BoardReview {
        id: String,
        revision: Revision,
        submission: EventId,
    },
    BoardVerification {
        id: String,
        revision: Revision,
        resubmission: EventId,
        changes: EventId,
        original_finding: crate::ops::design_approval::model::Reference,
        proposal: Box<crate::ops::design_approval::model::Coordinate>,
        proposal_original: EventId,
        applicable_head: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Launch {
    pub(super) workflow: String,
    pub(super) subject: Revision,
    pub(super) request: EventId,
    pub(super) scope_revision: String,
    pub(super) enrollment_generation: String,
    pub(super) generation: String,
    pub(super) targets: Vec<std::path::PathBuf>,
    pub(super) config_root: std::path::PathBuf,
    pub(super) skill_root: std::path::PathBuf,
    pub(super) attached: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    format: String,
    pub(super) revisions: Vec<RevisionState>,
    pub(super) inputs: BTreeMap<String, Record>,
    pub(super) owner_requests: BTreeMap<String, String>,
    pub(super) launches: BTreeMap<String, Launch>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            revisions: Vec::new(),
            inputs: BTreeMap::new(),
            owner_requests: BTreeMap::new(),
            launches: BTreeMap::new(),
        }
    }
}

impl Snapshot {
    pub(super) fn revision(&self, subject: &Revision) -> Option<&RevisionState> {
        self.revisions
            .iter()
            .find(|revision| revision.revision == *subject)
    }

    pub(super) fn revision_mut(&mut self, subject: &Revision) -> Option<&mut RevisionState> {
        self.revisions
            .iter_mut()
            .find(|revision| revision.revision == *subject)
    }

    pub(super) fn governing(
        &self,
        specification: &crate::ops::design_approval::model::SpecRef,
    ) -> Option<&RevisionState> {
        self.revisions.iter().find(|revision| {
            revision.revision.specification == *specification && revision.phase == Phase::Approved
        })
    }

    fn validate(&self) -> Result<(), CoreError> {
        let mut revisions = BTreeSet::new();
        let mut governing = BTreeSet::new();
        if self.format != FORMAT
            || !self.revisions.iter().all(|revision| {
                revisions.insert(&revision.revision)
                    && !revision.authors.is_empty()
                    && (revision.phase != Phase::Approved
                        || (revision.governing_event.is_some()
                            && governing.insert(&revision.revision.specification)))
            })
        {
            return Err(store_error("invalid M02 aggregate or format"));
        }
        for (key, record) in &self.inputs {
            if key != &event_key(&record.original.event_id)?
                || (self.revision(&record.original.subject_revision).is_none()
                    && record.admitted_phase != Phase::Approved)
                || record
                    .request_id
                    .as_ref()
                    .is_some_and(|id| self.owner_requests.get(id) != Some(key))
            {
                return Err(store_error("invalid M02 immutable input index"));
            }
        }
        if !self.owner_requests.iter().all(|(id, key)| {
            self.inputs
                .get(key)
                .is_some_and(|record| record.request_id.as_ref() == Some(id))
        }) {
            return Err(store_error("invalid M02 owner request index"));
        }
        Ok(())
    }
}

pub(super) fn event_key(id: &EventId) -> Result<String, CoreError> {
    canonical_json(&(&id.issuer, &id.event_id))
}

pub(in crate::runtime) struct Locked<'a> {
    dir: &'a Path,
    _lock: File,
}

impl<'a> Locked<'a> {
    pub(in crate::runtime) fn open(dir: &'a Path, authority_uid: u32) -> Result<Self, CoreError> {
        super::private_store(dir, authority_uid)?;
        let lock_path = dir.join("state.lock");
        match File::options()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(store_error(error)),
        }
        super::protected_store_file(&lock_path, authority_uid)?;
        let lock = File::options()
            .write(true)
            .open(&lock_path)
            .map_err(store_error)?;
        lock.try_lock().map_err(|error| {
            CoreError::new(CoreErrorCode::Refused, error.to_string())
                .with_context("source", "M02-state-lock")
        })?;
        fsync_directory(dir).map_err(store_error)?;
        Ok(Self { dir, _lock: lock })
    }

    pub(super) fn read(&self, authority_uid: u32) -> Result<Snapshot, CoreError> {
        let path = self.dir.join("state.json");
        let initialized = self.dir.join("state.initialized");
        let present = match fs::symlink_metadata(&initialized) {
            Ok(_) => {
                super::protected_store_file(&initialized, authority_uid)?;
                if bounded_file(&initialized, 128)? != FORMAT.as_bytes() {
                    return Err(store_error("invalid M02 initialization record"));
                }
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(store_error(error)),
        };
        let state = match fs::symlink_metadata(&path) {
            Ok(_) => {
                super::protected_store_file(&path, authority_uid)?;
                let state: Snapshot = decode_strict(&bounded_file(&path, MAX_SNAPSHOT)?)?;
                state.validate()?;
                state
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !present => {
                let state = Snapshot::default();
                self.write(&state)?;
                state
            }
            Err(error) => return Err(store_error(error).with_context("artifact", "state.json")),
        };
        if !present {
            if !state.inputs.is_empty()
                || !state.revisions.is_empty()
                || !state.owner_requests.is_empty()
                || !state.launches.is_empty()
            {
                return Err(store_error(
                    "nonempty M02 snapshot lacks its initialization record",
                ));
            }
            publish(
                &StorePath::Named(initialized),
                Content::Artifact(FORMAT.as_bytes()),
            )
            .map_err(store_error)?;
        }
        Ok(state)
    }

    #[implements("FR-311-AC-4")]
    pub(super) fn write(&self, state: &Snapshot) -> Result<(), CoreError> {
        state.validate()?;
        let data = canonical_json(state)?;
        if u64::try_from(data.len()).unwrap_or(u64::MAX) > MAX_SNAPSHOT {
            return Err(store_error("M02 snapshot exceeds its size bound"));
        }
        publish(
            &StorePath::Named(self.dir.join("state.json")),
            Content::Artifact(data.as_bytes()),
        )
        .map_err(store_error)?;
        Ok(())
    }
}
