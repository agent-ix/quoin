// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! FR-312 durable plan history, first-input custody and serialized admission.
use super::{Writer, failure};
use crate::error::CoreError;
use crate::ops::assurance_depth::model::{Coordinate, Cut, EventId, Plan, Selection, Subject};
use crate::ops::design_approval::model::digest;
use crate::protocol::canonical_json;
use crate::runtime::design_approval::{
    bounded_file, decode_strict, protected_store_file, store::Locked,
};
use ix_factory_contracts::permission::{
    OriginalGroupPermissionDisposition, PendSourcePermissionDomain,
};
use ix_trace_rs::implements;
use quoin_store::store::{Content, StorePath, publish};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const FORMAT: &str = "quoin.m70-state/v1";
const MAX: u64 = 64 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Publication<T> {
    checksum: String,
    snapshot: T,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub(super) enum ResultRecord {
    Transition(Box<Selection>),
    DuplicatePlan(Coordinate),
    NoMatch(Coordinate),
    BoundWithdrawal(EventId),
    Invalidated(Coordinate),
    Reconciled(Box<Intent>, bool),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Original {
    pub(super) cut: Cut,
    pub(super) result: ResultRecord,
    pub(super) permission: Option<OriginalGroupPermissionDisposition>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intent {
    pub(super) prior: Option<super::PriorPlan>,
    pub(super) scope: super::Scope,
    pub(super) plan: Coordinate,
    pub(super) kind: String,
    pub(super) subject: Subject,
    pub(super) original: EventId,
    pub(super) request: PendSourcePermissionDomain,
    pub(super) canonical: Vec<u8>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    format: String,
    program: Coordinate,
    authority: Coordinate,
    pub(super) history: Vec<Original>,
    pub(super) intents: Vec<Intent>,
    pub(super) plans: Vec<Plan>,
}

impl Snapshot {
    pub(super) fn prior(&self, subject: &Subject) -> Option<&Plan> {
        self.plans
            .iter()
            .rev()
            .find(|p| &p.scope.subject == subject)
    }
    pub(super) fn find(&self, event: &EventId) -> Option<&Original> {
        self.history.iter().find(|r| r.cut.original == *event)
    }
    pub(super) fn plan(&self, key: &Coordinate) -> Option<&Plan> {
        self.plans.iter().find(|plan| plan.key == *key)
    }
    pub(super) fn live(&self, subject: &Subject) -> Option<&Plan> {
        self.plans
            .iter()
            .find(|plan| &plan.scope.subject == subject && !plan.phase.terminal())
    }
    #[implements("FR-312-AC-5")]
    pub(super) fn fenced(&self, subject: &Subject) -> bool {
        self.history
            .iter()
            .any(|r| &r.cut.scope.subject == subject && r.cut.kind == "E331")
    }
    #[implements("FR-312-AC-4", "FR-312-AC-6")]
    pub(super) fn denied(&self, plan: &Plan) -> bool {
        self.fenced(&plan.scope.subject)
            || self
                .plans
                .iter()
                .rev()
                .find(|p| p.scope.subject == plan.scope.subject)
                .is_none_or(|p| p.key != plan.key)
            || self
                .history
                .iter()
                .any(|r| matches!(&r.result,ResultRecord::Invalidated(key) if key==&plan.key)||
                    matches!(&r.result,ResultRecord::Reconciled(intent,true) if intent.plan==plan.key))
    }
    #[implements("FR-312-AC-3", "FR-312-AC-6")]
    fn validate(&self, writer: &Writer<'_>) -> Result<(), CoreError> {
        let invalid = || failure("M70/invalid-original-index");
        if self.format != FORMAT
            || self.program != writer.program
            || self.authority != writer.authority
        {
            return Err(invalid());
        }
        let mut originals = std::collections::BTreeSet::new();
        for item in &self.history {
            if !originals.insert(&item.cut.original) || item.cut.program != self.program {
                return Err(invalid());
            }
            if !crate::ops::assurance_depth::reducer::authority(&item.cut) {
                return Err(invalid());
            }
            let expected = match &item.result {
                ResultRecord::Transition(t) if t.row == "M70-T01" || t.row == "M70-T02" => self
                    .history
                    .iter()
                    .take_while(|r| r.cut.original != item.cut.original)
                    .any(|r| {
                        r.cut.scope.subject == item.cut.scope.subject
                            && matches!(&r.result,ResultRecord::Transition(t) if t.row=="M70-T15")
                    })
                    .then_some("admission-replacement"),
                ResultRecord::Transition(t) => super::invalidation(t),
                ResultRecord::NoMatch(_) | ResultRecord::BoundWithdrawal(_) => {
                    Some("withdrawal-fence")
                }
                ResultRecord::Invalidated(_) => Some("current-use-lost"),
                ResultRecord::Reconciled(intent, confirmed) => {
                    if intent.original != item.cut.original
                        || intent.request.causal_input.bytes != item.cut.bytes
                        || item
                            .permission
                            .as_ref()
                            .is_some_and(|r| r.request_bytes != intent.canonical)
                    {
                        return Err(invalid());
                    }
                    confirmed.then_some("current-use-lost")
                }
                ResultRecord::DuplicatePlan(_) => None,
            };
            if item.permission.is_some() != expected.is_some() {
                return Err(invalid());
            }
            #[cfg(unix)]
            if let Some(receipt) = &item.permission {
                let request = ix_factory_contracts::codec::decode::<PendSourcePermissionDomain>(
                    &receipt.request_bytes,
                )
                .map_err(|_| invalid())?;
                super::permission::check_original(
                    |read, until| writer.sources.permission_custody(read, until),
                    writer.deadline()?,
                    &request.domain,
                    &request,
                    &receipt.request_bytes,
                    receipt,
                )
                .map_err(|_| invalid())?;
                if request.causal_input.bytes != item.cut.bytes
                    || request.causal_input.source.subject.issued_id != item.cut.original.event_id
                    || request.causal_input.source.subject.issuer != item.cut.original.issuer
                    || Some(request.reason.as_str()) != expected
                    || request.domain.source_authority != self.authority
                {
                    return Err(invalid());
                }
            }
        }
        self.validate_index()
    }

    fn validate_index(&self) -> Result<(), CoreError> {
        let invalid = || failure("M70/invalid-original-index");
        for (i, plan) in self.plans.iter().enumerate() {
            let conflict = self.plans.iter().take(i).any(|other| {
                other.key == plan.key
                    || (!plan.phase.terminal()
                        && !other.phase.terminal()
                        && other.scope.subject == plan.scope.subject)
            });
            let current = self.history.iter().rev().find_map(|r| {
                let ResultRecord::Transition(selected) = &r.result else {
                    return None;
                };
                (selected.plan == plan.key).then_some(selected)
            });
            if plan.version == 0
                || conflict
                || current.is_none_or(|r| r.version != plan.version || r.phase != plan.phase)
            {
                return Err(invalid());
            }
        }
        for pending in &self.intents {
            let version = pending.prior.as_ref().map_or(0, |p| p.version);
            if self.find(&pending.original).is_some()
                || pending.request.previous_owner_revision != version.to_string()
                || pending.prior.as_ref().is_some_and(|prior| {
                    self.plan(&prior.key).is_none_or(|plan| {
                        !prior.matches(plan) || plan.scope.subject != pending.subject
                    })
                })
                || pending.request.domain.source_authority != self.authority
                || pending.request.causal_input.source.subject.issued_id
                    != pending.original.event_id
                || pending.request.causal_input.source.subject.issuer != pending.original.issuer
                || ix_factory_contracts::codec::encode(&pending.request).map_err(|_| invalid())?
                    != pending.canonical
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

pub(super) struct Guard<'a> {
    _lock: Locked<'a>,
    dir: &'a Path,
}

impl<'a> Guard<'a> {
    #[implements("FR-312-AC-3")]
    pub(super) fn open(writer: &'a Writer<'_>) -> Result<(Self, Snapshot), CoreError> {
        let dir = writer.store;
        if writer.uid == 0 {
            return Err(failure("M70/private-service-owner"));
        }
        let lock = Locked::open(dir, writer.uid)?;
        let guard = Self { _lock: lock, dir };
        let path = dir.join("assessment.json");
        let marker = dir.join("assessment.initialized");
        let exists = |file: &Path| match fs::symlink_metadata(file) {
            Ok(_) => {
                protected_store_file(file, writer.uid)?;
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(failure("M70/unreadable-store")),
        };
        let initialized = exists(&marker)?;
        let state: Snapshot = if exists(&path)? {
            let saved: Publication<Snapshot> = decode_strict(&bounded_file(&path, MAX)?)?;
            if digest(canonical_json(&saved.snapshot)?.as_bytes()) != saved.checksum {
                return Err(failure("M70/incomplete-original-store"));
            }
            saved.snapshot
        } else if initialized {
            return Err(failure("M70/missing-initialized-store"));
        } else {
            let new = Snapshot {
                format: FORMAT.into(),
                authority: writer.authority.clone(),
                program: writer.program.clone(),
                history: vec![],
                intents: vec![],
                plans: vec![],
            };
            guard.publish(writer, &new)?;
            new
        };
        state.validate(writer)?;
        if initialized {
            if bounded_file(&marker, 128)? != FORMAT.as_bytes() {
                return Err(failure("M70/store-format"));
            }
        } else {
            if !state.history.is_empty() || !state.intents.is_empty() || !state.plans.is_empty() {
                return Err(failure("M70/uninitialized-store"));
            }
            publish(
                &StorePath::Named(marker),
                Content::Artifact(FORMAT.as_bytes()),
            )
            .map_err(|_| failure("M70/store-initialize"))?;
        }
        Ok((guard, state))
    }
    #[implements("FR-312-AC-3")]
    pub(super) fn publish(&self, writer: &Writer<'_>, state: &Snapshot) -> Result<(), CoreError> {
        state.validate(writer)?;
        let data = canonical_json(&Publication {
            checksum: digest(canonical_json(state)?.as_bytes()),
            snapshot: state,
        })?;
        if u64::try_from(data.len()).unwrap_or(u64::MAX) > MAX {
            return Err(failure("M70/store-size"));
        }
        publish(
            &StorePath::Named(self.dir.join("assessment.json")),
            Content::Artifact(data.as_bytes()),
        )
        .map_err(|_| failure("M70/store-publication"))
        .map(|_| ())
    }
}
