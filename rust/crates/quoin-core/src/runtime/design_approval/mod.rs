// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::fs::File;
use std::io::Read;
use std::path::Path;

use ix_trace_rs::implements;
use serde::Serialize;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::capabilities::DesignApprovalHost;
use crate::error::{CoreError, CoreErrorCode};
use crate::ops::design_approval::model::{
    Envelope, EventId, Input, Kind, Object, Occurrence, Phase, Revision, RevisionState, Role,
};
use crate::ops::design_approval::reducer::{
    self, Decision, Evidence, Fact, Policy, Rejection, Row,
};
use crate::ops::design_approval::{Apply, Current, Receipt, Reconcile, Submit, payload};
use crate::protocol::Response;
use crate::runtime::assurance_depth::Writer as AssessmentWriter;
use owners::OwnerPurpose;

mod documents;
mod enrollment;
/// Owner readback contracts used by the trusted runtime embedder.
pub mod owners;
pub(super) mod store;
mod workflow;

pub use workflow::{LaunchLocator, WorkflowHost, WorkflowRoots};

use enrollment::{Enrollment, event_identity};
use store::{Handoff, Locked, Record, Snapshot, event_key};

const INSTALLATION_ENROLLMENT: &str = "/etc/quoin/design-approval.json";

/// Parse an M02 request without ignoring duplicate keys at any depth.
///
/// # Errors
///
/// Returns an invalid-request diagnostic for malformed or oversized input.
pub fn parse_request(bytes: &[u8]) -> Result<Value, CoreError> {
    if bytes.len() > 32 * 1024 {
        return Err(CoreError::new(
            CoreErrorCode::Refused,
            "design-approval request exceeds 32 KiB",
        ));
    }
    decode_strict(bytes).map_err(|error| CoreError::new(CoreErrorCode::BadJson, error.message))
}

/// Run the normal Quoin dispatcher with the embedding service's protected M02
/// enrollment and original owner services. The path and authority are host
/// grants. Operation arguments cannot select them.
///
/// # Errors
///
/// Returns the operation's refusal or runtime error.
pub fn dispatch_embedded(
    operation: &str,
    request: &Value,
    settings: &super::RuntimeSettings,
    enrollment_path: &Path,
    authority_uid: u32,
    owners: &dyn owners::OwnerSource,
) -> Result<Response, CoreError> {
    let host = Host {
        enrollment_path,
        uid: authority_uid,
        owners: Some(owners),
    };
    super::dispatch_impl(operation, request, settings, None, Some(&host), None)
}

/// Run the normal dispatcher with the enrolled M02 writer, authenticated
/// Board owner source, and protected M70 assessment writer supplied by the
/// deployment host.
///
/// The M02 approval path nests the M70 current-use comparison inside the
/// Board owner comparison and keeps both comparisons active through M02's
/// durable publication. The operation request cannot choose any of these
/// host grants. Other M02 owner routes use the Board source directly; an E331
/// request is additionally joined through M70's existing withdrawal lookup.
///
/// # Errors
///
/// Returns the operation's refusal or runtime error. Missing or unavailable
/// owner evidence remains pending/unknown through the existing M02 contract.
#[implements("FR-311-AC-3", "FR-312-AC-4", "FR-312-AC-5")]
pub fn dispatch_with_assessment(
    operation: &str,
    request: &Value,
    settings: &super::RuntimeSettings,
    enrollment_path: &Path,
    authority_uid: u32,
    board: &dyn owners::OwnerSource,
    assessment: &AssessmentWriter<'_>,
) -> Result<Response, CoreError> {
    let owners = AssessmentOwners { board, assessment };
    let host = Host {
        enrollment_path,
        uid: authority_uid,
        owners: Some(&owners),
    };
    super::dispatch_impl(
        operation,
        request,
        settings,
        None,
        Some(&host),
        Some(assessment),
    )
}

struct AssessmentOwners<'a, 'writer> {
    board: &'a dyn owners::OwnerSource,
    assessment: &'a AssessmentWriter<'writer>,
}

impl owners::OwnerSource for AssessmentOwners<'_, '_> {
    fn event(&self, query: &owners::OwnerQuery) -> Result<Option<owners::PeerEvent>, CoreError> {
        self.board.event(query)
    }

    #[implements("FR-312-AC-4", "FR-312-AC-5")]
    fn compare(
        &self,
        query: &owners::OwnerQuery,
        visit: &mut dyn FnMut(&owners::OwnerCut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        if query.purpose == OwnerPurpose::BoardEvent {
            return self.board.compare(query, visit);
        }
        self.board.compare(query, &mut |peers| {
            self.assessment.compare_design(query, peers.clone(), visit)
        })
    }
}

pub(super) struct Host<'a> {
    enrollment_path: &'a Path,
    uid: u32,
    owners: Option<&'a dyn owners::OwnerSource>,
}

struct EnrollmentLock(File);

impl Drop for EnrollmentLock {
    fn drop(&mut self) {
        // An unrelated concurrent fork can temporarily hold a copy of this file.
        // Release the flock explicitly when the protected comparison ends.
        let _ = self.0.unlock();
    }
}

impl Host<'_> {
    pub(super) fn native() -> Self {
        Self {
            enrollment_path: Path::new(INSTALLATION_ENROLLMENT),
            uid: 0,
            owners: None,
        }
    }

    fn open(&self, repository: &str) -> Result<Enrollment, CoreError> {
        let enrollment = Enrollment::load(self.enrollment_path, self.uid)?;
        enrollment.repository(repository)?;
        Ok(enrollment)
    }

    #[cfg(unix)]
    fn enrollment_lock(&self) -> Result<EnrollmentLock, CoreError> {
        use std::os::unix::fs::OpenOptionsExt as _;
        trusted_path(self.enrollment_path, self.uid)?;
        let mut name = self.enrollment_path.as_os_str().to_os_string();
        name.push(".lock");
        let path = std::path::PathBuf::from(name);
        match File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(io_unknown("M02-enrollment-lock", error)),
        }
        trusted_path(&path, self.uid)?;
        protected_store_file(&path, self.uid)?;
        let file = File::open(path).map_err(|error| io_unknown("M02-enrollment-lock", error))?;
        file.try_lock_shared()
            .map_err(|error| io_unknown("M02-enrollment-lock", error))?;
        Ok(EnrollmentLock(file))
    }

    #[cfg(not(unix))]
    fn enrollment_lock(&self) -> Result<EnrollmentLock, CoreError> {
        Err(fail(
            "M02-enrollment-lock",
            "protected enrollment comparison is unavailable for this host",
        ))
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Application<'a> {
    Applied {
        original: &'a EventId,
        replayed: bool,
        executed_effects: usize,
        published_events: usize,
        decision: &'a Decision,
    },
    Pending {
        original: &'a EventId,
        version: u64,
        rejection: &'a Rejection,
    },
    Custody {
        original: &'a EventId,
        version: u64,
        missing_source: Option<&'static str>,
    },
}

impl DesignApprovalHost for Host<'_> {
    fn apply(&self, request: &Apply) -> Result<Response, CoreError> {
        let enrollment_lock = self.enrollment_lock()?;
        let enrollment = self.open(&request.repository)?;
        let enrolled = enrollment.revision(&request.subject)?;
        let key = event_key(&request.original)?;
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let state = lock.read(self.uid)?;
        if let Some(record) = state.inputs.get(&key) {
            let exact = find(&state, &key, &request.subject)?;
            if let Some(decision) = &exact.decision {
                return response(&applied(&record.original.event_id, decision, true));
            }
        }
        drop(lock);
        let query = owners::OwnerQuery {
            revision: request.subject.clone(),
            original: request.original.clone(),
            purpose: OwnerPurpose::BoardEvent,
            program_revision: enrollment.program_revision.clone(),
        };
        let Some(source) = self.owners else {
            return Err(fail(
                "M45/M46-owner-event",
                "original Board event source is unavailable",
            ));
        };
        let original = source.event(&query)?.ok_or_else(|| {
            fail(
                "M45/M46-owner-event",
                "the exact original Board event is unavailable",
            )
        })?;
        let (event, input, provenance) = enrollment.project_board(&query, original)?;
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let mut state = lock.read(self.uid)?;
        workflow::check_signed_run(&enrollment, &state, &event)?;
        if let Some(record) = state.inputs.get(&key) {
            if record.original != event
                || record.provenance.digest != provenance.digest
                || record.provenance.board_binding != provenance.board_binding
            {
                return Err(conflict(
                    "changed immutable Board event under the same identity",
                ));
            }
            if let Some(decision) = &record.decision {
                return response(&applied(&record.original.event_id, decision, true));
            }
        } else {
            let source = admit_subject(
                &mut state,
                &event,
                &input,
                request.expected_version,
                &enrolled.authors,
            )?;
            let record = Record {
                request_id: None,
                admitted_version: source,
                admitted_phase: source_phase(&state, &event, &input).unwrap_or(Phase::Draft),
                admitted_revision: source_revision(&state, &event, &input),
                original: event,
                provenance,
                decision: None,
                rejection: None,
                handoffs: Vec::new(),
                validation: None,
            };
            admit(&mut state, &key, record)?;
            lock.write(&state)?;
        }
        drop(lock);
        drop(enrollment_lock);
        self.continue_original(&enrollment, &query, &key, &input)
    }

    #[implements("FR-311-AC-1")]
    fn submit(&self, request: &Submit) -> Result<Response, CoreError> {
        let enrollment_lock = self.enrollment_lock()?;
        let enrollment = self.open(&request.repository)?;
        let (event, provenance, signer) =
            enrollment.signed::<Envelope<Object>>(&request.commit, &request.path)?;
        let input = enrollment.check_envelope(&request.subject, &event)?;
        enrollment.authorize(&signer, &event)?;
        let enrolled = enrollment.revision(&request.subject)?;
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let mut state = lock.read(self.uid)?;
        workflow::check_signed_run(&enrollment, &state, &event)?;
        let key = event_key(&event.event_id)?;
        if let Some(record) = state.inputs.get(&key) {
            if record.original != event || record.provenance.digest != provenance.digest {
                return Err(conflict(
                    "changed immutable input under the same event identity",
                ));
            }
            if let Some(decision) = &record.decision {
                return response(&applied(&event.event_id, decision, true));
            }
        } else {
            let source = admit_subject(
                &mut state,
                &event,
                &input,
                request.expected_version,
                &enrolled.authors,
            )?;
            let record = Record {
                request_id: request_id(&input).map(ToOwned::to_owned),
                admitted_version: source,
                admitted_phase: source_phase(&state, &event, &input).unwrap_or(Phase::Draft),
                admitted_revision: source_revision(&state, &event, &input),
                original: event,
                provenance,
                decision: None,
                rejection: None,
                handoffs: Vec::new(),
                validation: None,
            };
            admit(&mut state, &key, record)?;
            lock.write(&state)?;
        }
        let query = owner_query(&enrollment, &state, &key)?;
        drop(lock);
        drop(enrollment_lock);
        self.continue_original(&enrollment, &query, &key, &input)
    }

    #[implements("FR-311-AC-4")]
    fn current(&self, request: &Current) -> Result<Response, CoreError> {
        let _enrollment_lock = self.enrollment_lock()?;
        let enrollment = self.open(&request.repository)?;
        if request.specification.repository != enrollment.repository_id {
            return Err(fail(
                "specification",
                "specification belongs to a different repository",
            ));
        }
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let state = lock.read(self.uid)?;
        response(&json!({ "governing": state.governing(&request.specification) }))
    }

    #[implements("FR-311-AC-4")]
    fn receipt(&self, request: &Receipt) -> Result<Response, CoreError> {
        let _enrollment_lock = self.enrollment_lock()?;
        let enrollment = self.open(&request.repository)?;
        enrollment.revision(&request.subject)?;
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let state = lock.read(self.uid)?;
        if !event_identity(&request.original) {
            return Err(fail("immutable-input", "invalid event identity"));
        }
        let key = event_key(&request.original)?;
        if let Ok(record) = find(&state, &key, &request.subject) {
            return response(record);
        }
        let (_, output) = original_output(&state, &request.subject, &request.original)
            .ok_or_else(|| fail("immutable-output", "exact original output is unavailable"))?;
        response(output)
    }

    #[implements("FR-311-AC-4")]
    fn reconcile(&self, request: &Reconcile) -> Result<Response, CoreError> {
        let enrollment_lock = self.enrollment_lock()?;
        let enrollment = self.open(&request.repository)?;
        enrollment.revision(&request.subject)?;
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let mut state = lock.read(self.uid)?;
        let key = event_key(&request.original)?;
        if find(&state, &key, &request.subject).is_err() {
            Self::prepare_completion(&enrollment, &lock, &mut state, request, &key)?;
        }
        let record = find(&state, &key, &request.subject)?;
        if let Some(decision) = &record.decision {
            return response(&applied(&record.original.event_id, decision, true));
        }
        if record.provenance.signer.is_none() {
            drop(lock);
            drop(enrollment_lock);
            return self.apply(&Apply {
                repository: request.repository.clone(),
                subject: request.subject.clone(),
                original: request.original.clone(),
                expected_version: request.expected_version,
            });
        }
        let (event, provenance, signer) = enrollment
            .signed::<Envelope<Object>>(&record.provenance.commit, &record.provenance.path)?;
        let prepared = record.original.event_kind == Kind::RetirementPrepared;
        if (!prepared && event != record.original) || provenance.digest != record.provenance.digest
        {
            return Err(conflict(
                "retained original no longer agrees with its installed source",
            ));
        }
        let input = if prepared {
            Input::Prepared(enrollment::from_payload(&record.original)?)
        } else {
            enrollment.check_envelope(&request.subject, &event)?
        };
        enrollment.authorize(&signer, &event)?;
        workflow::check_signed_run(&enrollment, &state, &event)?;
        if source_state(&state, &record.original, &input)
            .is_none_or(|revision| revision.version != request.expected_version)
        {
            return Err(conflict("expected lifecycle version is stale"));
        }
        let query = owner_query(&enrollment, &state, &key)?;
        drop(lock);
        drop(enrollment_lock);
        self.continue_original(&enrollment, &query, &key, &input)
    }
}

impl Host<'_> {
    fn prepare_completion(
        enrollment: &Enrollment,
        lock: &Locked<'_>,
        state: &mut Snapshot,
        request: &Reconcile,
        key: &str,
    ) -> Result<(), CoreError> {
        let (original, output) = original_output(state, &request.subject, &request.original)
            .filter(|(_, output)| output.event.event_kind == Kind::RetirementPrepared)
            .ok_or_else(|| {
                fail(
                    "M02-RetirementPrepared",
                    "exact original preparation receipt is unavailable",
                )
            })?;
        let (owner_event, provenance, signer) = enrollment
            .signed::<Envelope<Object>>(&original.provenance.commit, &original.provenance.path)?;
        enrollment.authorize(&signer, &owner_event)?;
        if owner_event != original.original || provenance.digest != original.provenance.digest {
            return Err(conflict(
                "original retirement authority differs from prepared custody",
            ));
        }
        let prepared: Envelope<Object> =
            serde_json::from_value(payload(&output.event)?).map_err(store_error)?;
        let input = Input::Prepared(enrollment::from_payload(&prepared)?);
        let revision = source_state(state, &prepared, &input)
            .filter(|revision| {
                revision.version == request.expected_version && revision.phase == Phase::Approved
            })
            .ok_or_else(|| conflict("prepared retirement is for a stale governing revision"))?;
        let record = Record {
            request_id: None,
            admitted_version: revision.version,
            admitted_phase: revision.phase,
            admitted_revision: revision.revision.clone(),
            original: prepared,
            provenance,
            decision: None,
            rejection: None,
            handoffs: Vec::new(),
            validation: None,
        };
        admit(state, key, record)?;
        lock.write(state)
    }

    fn continue_original(
        &self,
        enrollment: &Enrollment,
        query: &owners::OwnerQuery,
        key: &str,
        input: &Input,
    ) -> Result<Response, CoreError> {
        let mut result = None;
        if let Some(owners) = self.owners
            && matches!(
                input,
                Input::Approval(_)
                    | Input::Withdrawal(_)
                    | Input::Prepared(_)
                    | Input::Review
                    | Input::Finding
                    | Input::Verification
                    | Input::Submission(_)
            )
        {
            owners.compare(query, &mut |cut| {
                if result.is_some() {
                    return Err(store_error("owner compared the same M02 publication twice"));
                }
                result = Some(self.advance(enrollment, key, input, Some(cut)));
                result
                    .as_ref()
                    .and_then(|result| result.as_ref().err())
                    .map_or(Ok(()), |error| Err(error.clone()))
            })?;
        }
        result.unwrap_or_else(|| self.advance(enrollment, key, input, None))
    }

    #[implements("FR-311-AC-3", "FR-311-AC-4")]
    fn advance(
        &self,
        enrollment: &Enrollment,
        key: &str,
        input: &Input,
        cut: Option<&owners::OwnerCut>,
    ) -> Result<Response, CoreError> {
        let _enrollment_lock = self.enrollment_lock()?;
        let current = Enrollment::load(self.enrollment_path, self.uid)?;
        if current.generation != enrollment.generation {
            return Err(conflict(
                "enrollment changed during the protected comparison",
            ));
        }
        let lock = Locked::open(&enrollment.store, self.uid)?;
        let mut state = lock.read(self.uid)?;
        let snapshot = &mut state;
        let record = snapshot
            .inputs
            .get(key)
            .ok_or_else(|| store_error("M02 custody is missing"))?;
        let original = &record.original;
        if let Some(decision) = &record.decision {
            return response(&applied(&original.event_id, decision, true));
        }
        if let Some(signer) = &record.provenance.signer {
            current.authorize(signer, original)?;
        }
        workflow::check_signed_run(&current, snapshot, original)?;
        let revision = source_state(snapshot, original, input)
            .ok_or_else(|| conflict("admitted revision is no longer current"))?;
        if revision.revision != record.admitted_revision
            || (revision.version != record.admitted_version
                && !matches!(
                    input,
                    Input::Approval(_) | Input::Withdrawal(_) | Input::Verification
                )
                && !(matches!(input, Input::Submission(_))
                    && record.admitted_phase == Phase::ChangesRequested))
        {
            return Err(conflict("admitted source lifecycle coordinate changed"));
        }
        if revision.phase != record.admitted_phase {
            if matches!(input, Input::Submission(_))
                && record.admitted_phase == Phase::ChangesRequested
            {
                return response(&Application::Custody {
                    original: &original.event_id,
                    version: record.admitted_version,
                    missing_source: None,
                });
            }
            return Err(conflict(
                "original input is retained for a different lifecycle phase",
            ));
        }
        let enrolled = current.revision(&original.subject_revision)?;
        if enrolled.authors != revision.authors && revision.revision == original.subject_revision {
            return Err(conflict("original revision's complete author set changed"));
        }
        check_cause(snapshot, revision, original, input)?;
        if matches!(input, Input::Submission(_)) && revision.phase == Phase::ChangesRequested {
            return retain_resubmission(&lock, snapshot, key, cut);
        }
        let witness = SourceWitness {
            snapshot,
            record,
            revision,
        };
        let evidence = qualified_evidence(&current, enrolled, input, cut, &witness)?;
        let policy = decision_policy(&current, &witness, &evidence)?;
        let version = revision.version;
        match reducer::transition(revision, original, input, &evidence, &policy) {
            Ok(selected) => commit_move(&lock, snapshot, key, selected, enrolled, &evidence),
            Err(rejection) => keep_pending(&lock, snapshot, key, version, &rejection),
        }
    }
}

struct SourceWitness<'a> {
    snapshot: &'a Snapshot,
    record: &'a Record,
    revision: &'a RevisionState,
}

fn qualified_evidence(
    current: &Enrollment,
    enrolled: &enrollment::EnrolledRevision,
    input: &Input,
    cut: Option<&owners::OwnerCut>,
    witness: &SourceWitness<'_>,
) -> Result<Evidence, CoreError> {
    let SourceWitness {
        snapshot,
        record,
        revision,
    } = witness;
    let original = &record.original;
    let key = event_key(&original.event_id)?;
    let mut evidence = Evidence {
        owner_request_open: record.request_id.as_ref().is_some_and(|id| {
            snapshot
                .owner_requests
                .get(id)
                .is_some_and(|owner| owner == &key)
        }),
        references: vec![
            original.authority_reference.subject.clone(),
            enrolled.authorship.clone(),
        ],
        ..Evidence::default()
    };
    if let Some(cut) = cut {
        owners::populate(cut, revision, record, input, &mut evidence)?;
        if matches!(input, Input::Verification) && !verification_matches(snapshot, revision, cut)? {
            evidence.findings_answered = Fact::missing(
                crate::ops::design_approval::model::BOARD,
                "M46/original-verification-handoff-keys",
            );
        }
    }
    documents::read(current, enrolled, input, snapshot, &mut evidence);
    if let Input::Declaration(declaration) = input
        && original.producer == Role::Planner
        && revision.requirements != declaration.requirements
    {
        evidence.scope_and_requirements = Fact::Known(false);
    }
    if let Input::Retirement(request) = input
        && let crate::ops::design_approval::model::Retirement::Successor(successor) =
            &request.disposition
    {
        evidence.successor = Fact::Known(
            *successor != revision.revision.specification
                && snapshot.governing(successor).is_some(),
        );
    }
    if let Input::Prepared(receipt) = input
        && let crate::ops::design_approval::model::Retirement::Successor(successor) =
            &receipt.disposition
    {
        evidence.successor = Fact::Known(
            *successor != revision.revision.specification
                && snapshot.governing(successor).is_some(),
        );
    }
    Ok(evidence)
}

fn decision_policy(
    enrollment: &Enrollment,
    witness: &SourceWitness<'_>,
    evidence: &Evidence,
) -> Result<Policy, CoreError> {
    let SourceWitness {
        snapshot,
        record,
        revision,
    } = witness;
    let original = &record.original;
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(store_error)?;
    let policy = Policy {
        actor: original.producer_identity.clone(),
        role: original.producer,
        next_id: Uuid::new_v4().to_string(),
        retirement_id: Uuid::new_v4().to_string(),
        case_ids: evidence
            .ready_cases
            .as_ref()
            .into_iter()
            .flatten()
            .map(|_| Uuid::new_v4().to_string())
            .collect(),
        occurred_at: Occurrence {
            clock: enrollment.clock.clone(),
            timestamp: now.clone(),
        },
        observed_at: now,
        current_governing: snapshot.governing(&original.subject_id).is_some(),
        pending_obligations: revision.preparation.is_some() && revision.retirement.is_none(),
        registered_wait: false,
    };
    Ok(policy)
}

fn retain_resubmission(
    lock: &Locked<'_>,
    snapshot: &mut Snapshot,
    key: &str,
    cut: Option<&owners::OwnerCut>,
) -> Result<Response, CoreError> {
    let record = snapshot
        .inputs
        .get(key)
        .ok_or_else(|| store_error("M02 resubmission custody missing"))?;
    let original = &record.original;
    let event_id = original.event_id.clone();
    let subject = original.subject_revision.clone();
    let revision = snapshot
        .revision(&subject)
        .ok_or_else(|| store_error("M02 revision missing"))?;
    let Some(changes) = &revision.changes else {
        return Err(store_error("outstanding M02 changes missing"));
    };
    if original.causation_event_id.as_ref() != Some(&changes.requested)
        || revision
            .resubmission
            .as_ref()
            .is_some_and(|accepted| *accepted != event_id)
    {
        return Err(conflict(
            "resubmission is not a fresh input for the current E019",
        ));
    }
    let version = revision.version;
    let mut handoffs = record.handoffs.clone();
    let complete = cut.is_some_and(|cut| {
        record_verification_handoffs(&mut handoffs, changes, &event_id, &subject, cut)
    });
    let state = snapshot
        .revision_mut(&subject)
        .ok_or_else(|| store_error("M02 revision missing"))?;
    state.resubmission = Some(event_id.clone());
    snapshot
        .inputs
        .get_mut(key)
        .ok_or_else(|| store_error("M02 resubmission custody missing"))?
        .handoffs = handoffs;
    lock.write(snapshot)?;
    response(&Application::Custody {
        original: &event_id,
        version,
        missing_source: (!complete)
            .then_some("Board independently authorized M46 proposal-verification handoff"),
    })
}

#[implements("FR-311-AC-3", "FR-311-AC-4")]
fn commit_move(
    lock: &Locked<'_>,
    snapshot: &mut Snapshot,
    key: &str,
    move_: reducer::Transition,
    enrolled: &enrollment::EnrolledRevision,
    evidence: &Evidence,
) -> Result<Response, CoreError> {
    let original = &snapshot
        .inputs
        .get(key)
        .ok_or_else(|| store_error("selected M02 custody missing"))?
        .original;
    let event_id = original.event_id.clone();
    let subject = original.subject_revision.clone();
    let changed = snapshot
        .revision_mut(&move_.state.revision)
        .ok_or_else(|| store_error("selected M02 revision missing"))?;
    *changed = move_.state;
    if move_.decision.row == Row::T18 {
        snapshot
            .revisions
            .push(RevisionState::draft(subject, enrolled.authors.clone()));
    }
    let record = snapshot
        .inputs
        .get_mut(key)
        .ok_or_else(|| store_error("selected M02 custody missing"))?;
    record.decision = Some(move_.decision.clone());
    record.rejection = None;
    record.validation = evidence.validation.as_ref().cloned();
    if matches!(move_.decision.row, Row::T05 | Row::T06) {
        record.handoffs.push(Handoff::BoardReview {
            id: Uuid::new_v4().to_string(),
            revision: record.original.subject_revision.clone(),
            submission: event_id.clone(),
        });
    }
    lock.write(snapshot)?;
    response(&applied(&event_id, &move_.decision, false))
}

fn keep_pending(
    lock: &Locked<'_>,
    snapshot: &mut Snapshot,
    key: &str,
    version: u64,
    rejection: &Rejection,
) -> Result<Response, CoreError> {
    let stored = snapshot
        .inputs
        .get_mut(key)
        .ok_or_else(|| store_error("pending M02 custody missing"))?;
    let event_id = stored.original.event_id.clone();
    if stored.rejection.as_ref() != Some(rejection) {
        stored.rejection = Some(rejection.clone());
        lock.write(snapshot)?;
    }
    Ok(Response::partial(
        payload(&Application::Pending {
            original: &event_id,
            version,
            rejection,
        })?,
        &CoreError::new(CoreErrorCode::Inconclusive, "M02 has no selected move"),
    ))
}

fn record_verification_handoffs(
    handoffs: &mut Vec<Handoff>,
    changes: &crate::ops::design_approval::model::Changes,
    resubmission: &EventId,
    revision: &Revision,
    cut: &owners::OwnerCut,
) -> bool {
    let mut count = 0;
    for finding in &changes.required {
        let Some(proposal) = current_proposal(cut, changes, resubmission, &finding.id) else {
            continue;
        };
        count += 1;
        if handoffs
            .iter()
            .any(|handoff| handoff_matches(handoff, proposal))
        {
            continue;
        }
        handoffs.push(Handoff::BoardVerification {
            id: Uuid::new_v4().to_string(),
            revision: revision.clone(),
            resubmission: resubmission.clone(),
            changes: changes.requested.clone(),
            original_finding: finding.id.clone(),
            proposal: Box::new(proposal.proposal.clone()),
            proposal_original: proposal.original.clone(),
            applicable_head: proposal.applicable_head.clone(),
        });
    }
    count == changes.required.len()
}

fn current_proposal<'a>(
    cut: &'a owners::OwnerCut,
    changes: &crate::ops::design_approval::model::Changes,
    resubmission: &EventId,
    finding: &crate::ops::design_approval::model::Reference,
) -> Option<&'a owners::VerificationProposal> {
    let mut proposals = cut.proposals.iter().filter(|proposal| {
        proposal.requested == changes.requested
            && proposal.resubmission == *resubmission
            && proposal.finding == *finding
            && enrollment::coordinate(&proposal.proposal)
            && enrollment::event_identity(&proposal.original)
            && proposal.original.issuer == crate::ops::design_approval::model::BOARD
            && enrollment::object_id(&proposal.applicable_head)
    });
    let proposal = proposals.next()?;
    proposals.next().is_none().then_some(proposal)
}

fn handoff_matches(handoff: &Handoff, candidate: &owners::VerificationProposal) -> bool {
    matches!(handoff, Handoff::BoardVerification {
        resubmission, changes, original_finding, proposal, proposal_original, applicable_head, ..
    } if *resubmission == candidate.resubmission && *changes == candidate.requested
        && *original_finding == candidate.finding && **proposal == candidate.proposal
        && *proposal_original == candidate.original && *applicable_head == candidate.applicable_head)
}

fn verification_matches(
    snapshot: &Snapshot,
    revision: &RevisionState,
    cut: &owners::OwnerCut,
) -> Result<bool, CoreError> {
    let (Some(original), Some(changes), Some(findings)) =
        (&revision.resubmission, &revision.changes, &cut.findings)
    else {
        return Ok(false);
    };
    let key = event_key(original)?;
    let Some(record) = snapshot.inputs.get(&key) else {
        return Ok(false);
    };
    Ok(changes.required.iter().all(|finding| {
        current_proposal(cut, changes, original, &finding.id).is_some_and(|proposal| {
            record
                .handoffs
                .iter()
                .any(|handoff| handoff_matches(handoff, proposal))
                && findings.answers.iter().any(|answer| {
                    answer.finding == finding.id
                        && answer.proposal == proposal.proposal
                        && answer.proposal_original == proposal.original
                        && answer.applicable_head == proposal.applicable_head
                })
        })
    }))
}

fn owner_query(
    enrollment: &Enrollment,
    state: &Snapshot,
    key: &str,
) -> Result<owners::OwnerQuery, CoreError> {
    let record = state
        .inputs
        .get(key)
        .ok_or_else(|| store_error("original custody missing"))?;
    Ok(owners::OwnerQuery {
        revision: record.original.subject_revision.clone(),
        original: record.original.event_id.clone(),
        purpose: match record.original.event_kind {
            Kind::ApprovalRequested => OwnerPurpose::Approval,
            Kind::E331 => OwnerPurpose::PreapprovalWithdrawal,
            _ => OwnerPurpose::BoardEvent,
        },
        program_revision: enrollment.program_revision.clone(),
    })
}

fn applied<'a>(original: &'a EventId, decision: &'a Decision, replayed: bool) -> Application<'a> {
    Application::Applied {
        original,
        replayed,
        executed_effects: if replayed {
            0
        } else {
            decision.permitted_effects.len()
        },
        published_events: if replayed {
            0
        } else {
            decision
                .emitted_events
                .iter()
                .filter(|output| !output.local_receipt)
                .count()
        },
        decision,
    }
}

fn adapt_subject_phase(snapshot: &Snapshot, event: &Envelope<Object>, input: &Input) -> bool {
    matches!(input, Input::Declaration(_))
        && event.producer == Role::SpecSteward
        && snapshot.revision(&event.subject_revision).is_none()
        && snapshot.governing(&event.subject_id).is_some()
}

fn source_state<'a>(
    snapshot: &'a Snapshot,
    event: &Envelope<Object>,
    input: &Input,
) -> Option<&'a RevisionState> {
    if adapt_subject_phase(snapshot, event, input) {
        snapshot.governing(&event.subject_id)
    } else {
        snapshot.revision(&event.subject_revision)
    }
}

fn source_phase(snapshot: &Snapshot, event: &Envelope<Object>, input: &Input) -> Option<Phase> {
    source_state(snapshot, event, input).map(|state| state.phase)
}

fn source_revision(snapshot: &Snapshot, event: &Envelope<Object>, input: &Input) -> Revision {
    source_state(snapshot, event, input).map_or_else(
        || event.subject_revision.clone(),
        |state| state.revision.clone(),
    )
}

fn admit_subject(
    snapshot: &mut Snapshot,
    event: &Envelope<Object>,
    input: &Input,
    expected_version: u64,
    authors: &[crate::ops::design_approval::model::Principal],
) -> Result<u64, CoreError> {
    let existing = source_state(snapshot, event, input);
    if let Some(state) = existing {
        if state.version != expected_version {
            return Err(conflict("expected lifecycle version is stale"));
        }
        if state.phase == Phase::Approved
            && matches!(input, Input::Declaration(_))
            && state.revision == event.subject_revision
        {
            return Err(conflict(
                "a new draft requires a distinct immutable revision",
            ));
        }
        if state.declaration.is_some()
            && matches!(input, Input::Declaration(_))
            && event.producer == Role::SpecSteward
            && state.revision == event.subject_revision
        {
            return Err(conflict(
                "this revision already has its immutable steward declaration",
            ));
        }
        check_cause(snapshot, state, event, input)?;
        return Ok(state.version);
    }
    if expected_version != 0
        || !matches!(input, Input::Declaration(_))
        || event.producer != Role::SpecSteward
        || event.causation_event_id.is_some()
    {
        return Err(conflict(
            "no matching revision and only a fresh steward declaration can admit one",
        ));
    }
    snapshot.revisions.push(RevisionState::draft(
        event.subject_revision.clone(),
        authors.to_owned(),
    ));
    Ok(0)
}

fn check_cause(
    snapshot: &Snapshot,
    state: &RevisionState,
    event: &Envelope<Object>,
    input: &Input,
) -> Result<(), CoreError> {
    let cause = &event.causation_event_id;
    if matches!(input, Input::Withdrawal(_)) {
        let original = cause
            .as_ref()
            .ok_or_else(|| conflict("E331 requires an original cause"))?;
        let cause_key = event_key(original)?;
        let retained = snapshot.inputs.get(&cause_key).is_some_and(|record| {
            record.original.subject_revision == state.revision
                && record.original.event_kind != Kind::E331
                && (record.decision.is_some() || record.original.event_kind == Kind::E015)
        }) || original_output(snapshot, &state.revision, original).is_some();
        return retained
            .then_some(())
            .ok_or_else(|| conflict("E331 cause is not an original of this revision"));
    }
    let expected = match input {
        Input::Declaration(_)
            if event.producer == Role::SpecSteward && state.phase == Phase::Approved =>
        {
            &state.governing_event
        }
        Input::Declaration(_) if event.producer == Role::Planner => &state.declaration,
        Input::Submission(_) if state.phase == Phase::ChangesRequested => {
            let Some(changes) = &state.changes else {
                return Err(conflict("current changes are missing"));
            };
            return (cause.as_ref() == Some(&changes.requested))
                .then_some(())
                .ok_or_else(|| conflict("E016 does not name the originating E019"));
        }
        Input::Start(_) | Input::Submission(_) => &state.declaration,
        Input::SelfReview => &state.submission,
        _ => return Ok(()),
    };
    if expected.is_none() || cause != expected {
        return Err(conflict(
            "event does not preserve current original causation",
        ));
    }
    Ok(())
}

fn admit(snapshot: &mut Snapshot, key: &str, record: Record) -> Result<(), CoreError> {
    if let Some(id) = &record.request_id {
        if snapshot.owner_requests.contains_key(id) {
            return Err(conflict(
                "owner request UUID was previously bound to a different event",
            ));
        }
        snapshot.owner_requests.insert(id.clone(), key.into());
    }
    snapshot.inputs.insert(key.into(), record);
    Ok(())
}

fn request_id(input: &Input) -> Option<&str> {
    match input {
        Input::Approval(request) => Some(&request.owner_approval_request_id),
        Input::Retirement(request) => Some(&request.owner_retirement_request_id),
        _ => None,
    }
}

fn find<'a>(
    snapshot: &'a Snapshot,
    key: &str,
    requested: &Revision,
) -> Result<&'a Record, CoreError> {
    snapshot
        .inputs
        .get(key)
        .filter(|record| record.original.subject_revision == *requested)
        .ok_or_else(|| fail("immutable-input", "exact original input is unavailable"))
}

fn original_output<'a>(
    snapshot: &'a Snapshot,
    revision: &Revision,
    original: &EventId,
) -> Option<(&'a Record, &'a reducer::Output)> {
    snapshot.inputs.values().find_map(|record| {
        record
            .decision
            .as_ref()?
            .emitted_events
            .iter()
            .find(|output| {
                output.event.subject_revision == *revision && output.event.event_id == *original
            })
            .map(|output| (record, output))
    })
}

pub(super) fn response<T: Serialize>(value: &T) -> Result<Response, CoreError> {
    Ok(Response::ok(payload(value)?))
}

pub(super) fn decode_strict<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T, CoreError> {
    quoin_store::parse_strict_json(data).map_err(|error| io_unknown("strict-json", error))?;
    serde_json::from_slice(data).map_err(|error| io_unknown("strict-json", error))
}

pub(super) fn bounded_file(path: &Path, limit: u64) -> Result<Vec<u8>, CoreError> {
    let file = File::open(path).map_err(store_error)?;
    if !file.metadata().map_err(store_error)?.is_file() {
        return Err(store_error("M02 source is not a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(store_error)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(store_error("M02 source exceeds byte bound"));
    }
    Ok(bytes)
}

#[cfg(unix)]
fn trusted_path(path: &Path, uid: u32) -> Result<(), CoreError> {
    use std::os::unix::fs::MetadataExt as _;
    if !path.is_absolute()
        || path
            .canonicalize()
            .map_err(|error| io_unknown("protected-path", error))?
            != path
    {
        return Err(fail(
            "protected-path",
            "trust path is redirected or not absolute",
        ));
    }
    for component in path.ancestors() {
        let metadata = enrollment::metadata(component)?;
        let trusted_owner = metadata.uid() == uid || metadata.uid() == 0;
        let writable_by_other = metadata.mode() & 0o022 != 0;
        // An administrative sticky ancestor can hold dedicated protected roots.
        let sticky_ancestor = component != path
            && metadata.is_dir()
            && metadata.uid() == 0
            && metadata.mode() & 0o1000 != 0;
        if !trusted_owner
            || (writable_by_other && !sticky_ancestor)
            || metadata.file_type().is_symlink()
            || (component == path && metadata.uid() != uid)
        {
            return Err(fail(
                "protected-path",
                "trust path has unprotected ownership or permissions",
            )
            .with_context("path", component.display().to_string()));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn trusted_path(_: &Path, _: u32) -> Result<(), CoreError> {
    Err(fail(
        "protected-path",
        "native protected enrollment is unavailable for this host",
    ))
}

#[cfg(unix)]
fn private_store(path: &Path, uid: u32) -> Result<(), CoreError> {
    use std::os::unix::fs::MetadataExt as _;
    trusted_path(path, uid)?;
    let metadata = enrollment::metadata(path)?;
    if !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
        return Err(fail(
            "M02-store",
            "state directory must be private to the authority owner",
        ));
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn protected_store_file(path: &Path, uid: u32) -> Result<(), CoreError> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = enrollment::metadata(path)?;
    // The private state directory protects the atomically published file even
    // when the invoking service inherited a group-writable umask.
    if !metadata.is_file() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(fail(
            "M02-store",
            "state file is redirected or outside the enrolled authority",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn private_store(path: &Path, uid: u32) -> Result<(), CoreError> {
    trusted_path(path, uid)
}

#[cfg(not(unix))]
pub(super) fn protected_store_file(path: &Path, uid: u32) -> Result<(), CoreError> {
    trusted_path(path, uid)
}

fn conflict(detail: &str) -> CoreError {
    fail("M02-state-compare", detail)
}

fn fail(source: &str, detail: &str) -> CoreError {
    CoreError::new(CoreErrorCode::Refused, detail).with_context("source", source)
}

fn io_unknown(source: &str, error: impl std::fmt::Display) -> CoreError {
    fail(source, &error.to_string())
}

pub(super) fn store_error(error: impl std::fmt::Display) -> CoreError {
    CoreError::new(CoreErrorCode::Io, error.to_string()).with_context("source", "M02-store")
}

#[cfg(all(test, unix))]
#[path = "tests.rs"]
mod tests;

/// Read the original M02 inbox or outbox. E331 is visible during custody,
/// before the M70 settlement needed for M02 to finish the withdrawal.
#[implements("FR-312-AC-1", "FR-312-AC-5")]
pub(super) fn verify_assessment_source(
    path: &Path,
    uid: u32,
    revision: &Revision,
    cut: &crate::ops::assurance_depth::model::Cut,
) -> Result<(), CoreError> {
    let host = Host {
        enrollment_path: path,
        uid,
        owners: None,
    };
    let _guard = host.enrollment_lock()?;
    let enrolled = Enrollment::load(path, uid)?;
    let scope = enrolled.revision(revision)?;
    let lock = Locked::open(&enrolled.store, uid)?;
    let snapshot = lock.read(uid)?;
    if scope.authors != cut.scope.authors || enrolled.program_revision != cut.program {
        return Err(conflict("M02 assessment scope changed"));
    }
    let key = event_key(&cut.original)?;
    if let Ok(record) = find(&snapshot, &key, revision)
        && (record.decision.is_some() || record.original.event_kind == Kind::E331)
        && format!("{:?}", record.original.event_kind) == cut.kind
        && record.provenance.original.as_bytes() == cut.bytes
    {
        if let Some(signer) = &record.provenance.signer {
            enrolled.authorize(signer, &record.original)?;
        }
        return Ok(());
    }
    if let Some((_, output)) = original_output(&snapshot, revision, &cut.original)
        && format!("{:?}", output.event.event_kind) == cut.kind
        && crate::protocol::canonical_json(&output.event)?.as_bytes() == cut.bytes
    {
        return Ok(());
    }
    Err(conflict("M02 assessment original is absent or changed"))
}
