// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Closing a violation: what a signed Inspection attestation does to the
//! sessions it lists (FR-280, FR-116).

use std::collections::BTreeSet;

use ix_trace_rs::implements;
use serde::{Deserialize, Serialize};

use super::stored::{StoredSession, StoredSessions};
use crate::paths::{ANALYSIS_REPORTS_DIR, RUNS_DIR};
use crate::qualify::manual::{
    AdmittedInspection, Finding, INSPECTION_PROTOCOL, InspectedTarget, Signer,
};

/// Where the store is in a repository.
pub(crate) const STORE: &str = "spec/evidence/";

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
    /// Who closed the sessions, or why the target closes nothing.
    pub signed: Result<ClosedBy, String>,
}

/// What the host reads from the commit that introduced an attestation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Introduced {
    /// The time of the commit, in RFC 3339.
    pub at: Option<String>,
    /// The paths, from the root of the repository, of the documents of listed
    /// runs that the commit does not hold.
    pub missing: BTreeSet<String>,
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
        Some(Self {
            obligation: target.target.id.clone(),
            record: admitted.signed.file.clone(),
            files: listed.files,
            missing_then: introduced
                .missing
                .iter()
                .filter_map(|path| path.strip_prefix(STORE).map(str::to_owned))
                .collect(),
            signed: match listed.other {
                Some(other) => Err(format!("it lists {other}, which is no file of a session")),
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
        if let Err(reason) = &self.signed {
            return Some(reason.clone());
        }
        let named: BTreeSet<&str> = session.criteria().collect();
        if named.len() > 1 {
            return Some("the run and the document of the session name two criteria".to_owned());
        }
        let is_named = if named.is_empty() {
            criteria.contains(&self.obligation.as_str())
        } else {
            named.contains(self.obligation.as_str())
        };
        if !is_named {
            return Some(format!("it is for {}, another criterion", self.obligation));
        }
        if let Some(file) = session.files().find(|file| !self.files.contains(*file)) {
            return Some(format!("it does not list {file}"));
        }
        (session.document_missing && !self.missing_then.contains(&session.document)).then(|| {
            format!(
                "{} was not yet missing in the commit that introduced it",
                session.document
            )
        })
    }
}

/// The suite of a run or of the document beside it, from the root of the store.
fn suite_of(file: &str) -> Option<&str> {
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
) -> Result<ClosedBy, String> {
    if admitted.signed.record.protocol != INSPECTION_PROTOCOL {
        return Err("its protocol is not read".to_owned());
    }
    if target.questions.is_empty() {
        return Err("it has no question".to_owned());
    }
    for question in &target.questions {
        if question.finding != Finding::Pass {
            return Err(format!("its question {} did not pass", question.id));
        }
        if question.note.trim().is_empty() {
            return Err(format!("its question {} has an empty note", question.id));
        }
    }
    let by = match &admitted.signed.signer {
        Signer::Admitted { actor, .. } => actor.clone(),
        Signer::Rejected(reason) | Signer::Unavailable(reason) => {
            return Err(format!("its signer is not admitted: {reason}"));
        }
    };
    match current {
        Some(true) => {}
        Some(false) => return Err("a file it lists changed after it".to_owned()),
        None => {
            return Err("the files it lists could not be compared with those examined".to_owned());
        }
    }
    let Some(at) = introduced.at.clone() else {
        return Err("the time of the commit that introduced it cannot be read".to_owned());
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
