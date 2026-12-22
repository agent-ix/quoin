// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Closing a violation and retiring a suite: what a signed Inspection
//! attestation does to the sessions it lists (FR-280, FR-116).

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::stored::{StoredSession, StoredSessions};
use crate::ids::SuiteId;
use crate::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR};
use crate::qualify::manual::{
    AdmittedInspection, Finding, INSPECTION_PROTOCOL, InspectedTarget, Signer,
};

/// Where the store is in a repository.
pub(crate) const STORE: &str = "spec/evidence/";

/// The question that a target has when it retires a suite.
pub(crate) const RETIRE_SUITE: &str = "retire-suite";

/// Who made a closing attestation, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ClosedBy {
    /// The signer of the commit that introduced the attestation.
    pub by: String,
    /// The time of that commit.
    pub at: String,
    /// The attestation file.
    pub record: String,
    /// The notes of its questions.
    pub notes: Vec<String>,
}

/// Why a target closes and retires nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// The reason.
    pub reason: String,
    /// Whether the attestation itself says so. When it does not, a person may
    /// have made it in good order: its signature or its commit was not read, or
    /// a file it lists changed after it.
    pub is_certain: bool,
}

impl Rejection {
    fn certain(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            is_certain: true,
        }
    }

    fn open(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            is_certain: false,
        }
    }
}

/// One target of an attestation that lists files of sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    /// The criterion of the target.
    pub obligation: String,
    /// The attestation file.
    pub record: String,
    /// The files it lists, from the root of the store.
    pub files: BTreeSet<String>,
    /// The documents, from the root of the store, that were already missing in
    /// the commit that introduced the attestation.
    pub missing_then: BTreeSet<String>,
    /// Whether it asks to retire the suite, beside closing violations.
    pub retires: bool,
    /// The files, from the root of the store, that the suites it lists held in
    /// the commit that introduced the attestation. `None` when they were not
    /// read, as for a target that does not ask to retire.
    pub held_then: Option<BTreeSet<String>>,
    /// Who closed the sessions, or why the target closes nothing.
    pub signed: Result<ClosedBy, Rejection>,
}

/// What the host reads from the commit that introduced an attestation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Introduced {
    /// The time of the commit, in RFC 3339.
    pub at: Option<String>,
    /// The paths, from the root of the repository, of the documents of listed
    /// runs that the commit does not hold.
    pub missing: BTreeSet<String>,
    /// The paths, from the root of the repository, of the session files that it
    /// holds of the suites that a target lists. Read for a target that asks to
    /// retire a suite.
    pub held: Option<BTreeSet<String>>,
}

/// The material of a target that lists at least one file of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The session files, from the root of the store.
    pub files: BTreeSet<String>,
    /// The first path that is no file of a session. With one, the target is an
    /// ordinary inspection and closes nothing.
    pub other: Option<String>,
}

/// Whether a target asks to retire a suite, beside closing violations.
#[must_use]
pub fn asks_to_retire(target: &InspectedTarget) -> bool {
    target
        .questions
        .iter()
        .any(|question| question.id == RETIRE_SUITE)
}

/// What a target says about sessions. `None` when it lists none of their files.
#[implements("FR-116-AC-27", "FR-280-AC-20")]
#[must_use]
pub fn listed_sessions(target: &InspectedTarget, stored: &StoredSessions) -> Option<Listed> {
    let mut listed = Listed {
        files: BTreeSet::new(),
        other: None,
    };
    let mut names_session = false;
    for path in &target.material {
        let file = path.strip_prefix(STORE).unwrap_or_default();
        if stored
            .sessions
            .iter()
            .any(|session| session.run == file || session.document == file)
        {
            names_session = true;
            listed.files.insert(file.to_owned());
        } else if is_removed_session(file, stored) {
            listed.files.insert(file.to_owned());
        } else if listed.other.is_none() {
            listed.other = Some(path.clone());
        }
    }
    names_session.then_some(listed)
}

/// A session of which both files were removed leaves a path that names nothing.
/// A target that lists it stays a closing one, whose material has changed.
fn is_removed_session(file: &str, stored: &StoredSessions) -> bool {
    suite_of(file).is_some_and(|suite| {
        stored
            .sessions
            .iter()
            .any(|session| session.suite.as_str() == suite)
    }) && !stored.other_files.iter().any(|other| other == file)
}

impl Closing {
    /// Judge one target of an admitted attestation. `None` when the attestation
    /// has no such target.
    #[implements("FR-280-AC-19", "FR-280-AC-20")]
    #[must_use]
    pub fn new(
        admitted: &AdmittedInspection,
        index: usize,
        listed: Listed,
        introduced: &Introduced,
    ) -> Option<Self> {
        let target = admitted.signed.record.targets.get(index)?;
        let current = admitted.material_current.get(index).copied().flatten();
        let in_store = |paths: &BTreeSet<String>| {
            paths
                .iter()
                .filter_map(|path| path.strip_prefix(STORE).map(str::to_owned))
                .collect()
        };
        Some(Self {
            obligation: target.target.id.clone(),
            record: admitted.signed.file.clone(),
            files: listed.files,
            missing_then: in_store(&introduced.missing),
            retires: asks_to_retire(target),
            held_then: introduced.held.as_ref().map(in_store),
            signed: match listed.other {
                Some(other) => Err(Rejection::certain(format!(
                    "it lists {other}, which is no file of a session"
                ))),
                None => signed(admitted, target, current, introduced),
            },
        })
    }

    /// Whether it lists a file of `session`.
    pub(super) fn lists(&self, session: &StoredSession) -> bool {
        session.files().any(|file| self.files.contains(file))
    }

    /// Why this target does not close `session`, when it does not.
    pub(super) fn refusal(&self, session: &StoredSession, criteria: &[&str]) -> Option<String> {
        match &self.signed {
            Err(rejection) => Some(rejection.reason.clone()),
            Ok(_) => self
                .omission(session, criteria)
                .or_else(|| self.removed_document(session)),
        }
    }

    /// Who retired the suite of `sessions` with this target, or why nobody did.
    /// It lists every file that the suite holds and every file that it held when
    /// the attestation was made, so that a session which is removed later does
    /// not complete a list that a person left incomplete.
    #[implements("FR-280-AC-29")]
    pub(super) fn retirement(
        &self,
        suite: &SuiteId,
        sessions: &[&StoredSession],
        criteria: &[&str],
    ) -> Result<&ClosedBy, Rejection> {
        if let Err(rejection) = &self.signed
            && rejection.is_certain
        {
            return Err(rejection.clone());
        }
        if let Some(omission) = sessions
            .iter()
            .find_map(|session| self.omission(session, criteria))
        {
            return Err(Rejection::certain(omission));
        }
        let left_out = self
            .held_then
            .iter()
            .flatten()
            .find(|file| suite_of(file) == Some(suite.as_str()) && !self.files.contains(*file));
        if let Some(file) = left_out {
            return Err(Rejection::certain(format!(
                "it does not list {file}, which the suite held in the commit that introduced it"
            )));
        }
        let signed = self.signed.as_ref().map_err(Clone::clone)?;
        if self.held_then.is_none() {
            return Err(Rejection::open(
                "the files that the suite held in the commit that introduced it cannot be read",
            ));
        }
        Ok(signed)
    }

    /// What this target leaves out of `session`, whoever signed it.
    fn omission(&self, session: &StoredSession, criteria: &[&str]) -> Option<String> {
        let is_named = match session.criterion.as_deref() {
            Some(criterion) => criterion == self.obligation,
            None => criteria.contains(&self.obligation.as_str()),
        };
        if !is_named {
            return Some(format!("it is for {}, another criterion", self.obligation));
        }
        session
            .files()
            .find(|file| !self.files.contains(*file))
            .map(|file| format!("it does not list {file}"))
    }

    /// A document that went missing after the attestation was made. A retirement
    /// finds it among the files held then.
    fn removed_document(&self, session: &StoredSession) -> Option<String> {
        (session.document_missing && !self.missing_then.contains(&session.document)).then(|| {
            format!(
                "{} was not yet missing in the commit that introduced it",
                session.document
            )
        })
    }
}

/// The suite of a run or of the document beside it, from the root of the store.
pub(crate) fn suite_of(file: &str) -> Option<&str> {
    let mut parts = file.split('/');
    let is_session_family =
        [RUNS_DIR, ANALYSIS_REPORTS_DIR].contains(&parts.next().unwrap_or_default());
    parts
        .next()
        .filter(|_| is_session_family && parts.next().is_some())
}

fn signed(
    admitted: &AdmittedInspection,
    target: &InspectedTarget,
    current: Option<bool>,
    introduced: &Introduced,
) -> Result<ClosedBy, Rejection> {
    if admitted.signed.record.protocol != INSPECTION_PROTOCOL {
        return Err(Rejection::certain("its protocol is not read"));
    }
    if target.questions.is_empty() {
        return Err(Rejection::certain("it has no question"));
    }
    for question in &target.questions {
        if question.finding != Finding::Pass {
            let reason = format!("its question {} did not pass", question.id);
            return Err(Rejection::certain(reason));
        }
        if question.note.trim().is_empty() {
            let reason = format!("its question {} has an empty note", question.id);
            return Err(Rejection::certain(reason));
        }
    }
    let not_admitted = |reason: &str| format!("its signer is not admitted: {reason}");
    let by = match &admitted.signed.signer {
        Signer::Admitted { actor, .. } => actor.clone(),
        Signer::Rejected(reason) => return Err(Rejection::certain(not_admitted(reason))),
        Signer::Unavailable(reason) => return Err(Rejection::open(not_admitted(reason))),
    };
    match current {
        Some(true) => {}
        Some(false) => return Err(Rejection::open("a file it lists changed after it")),
        None => {
            return Err(Rejection::open(
                "the files it lists could not be compared with those examined",
            ));
        }
    }
    let Some(at) = introduced.at.clone() else {
        return Err(Rejection::open(
            "the time of the commit that introduced it cannot be read",
        ));
    };
    Ok(ClosedBy {
        by,
        at,
        record: admitted.signed.file.clone(),
        notes: target
            .questions
            .iter()
            .map(|question| question.note.clone())
            .collect(),
    })
}
