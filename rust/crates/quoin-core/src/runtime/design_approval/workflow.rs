// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

use std::fs;
use std::path::{Path, PathBuf};

use ix_trace_rs::implements;

use crate::error::CoreError;
use crate::ops::design_approval::model::{Envelope, Kind, Object, QUOIN};

use super::store::Launch;
use super::{Enrollment, EnrollmentLock, Host, Locked, Snapshot, fail, io_unknown};

/// Exact signed launch input locator. Host enrollment chooses its source.
pub struct LaunchLocator<'a> {
    /// Exact introducing commit.
    pub commit: &'a str,
    /// Command path in the enrolled source.
    pub path: &'a str,
    /// Prebound ix-flow ID named by the signed launch input.
    pub run_id: &'a str,
}

/// Canonical ix-flow locations bound to the original launch.
pub struct WorkflowRoots<'a> {
    /// The configuration root whose state directory holds the run.
    pub config: &'a Path,
    /// The installed skill root resolving this workflow definition.
    pub skill: &'a Path,
}

/// Protected workflow enrollment used by the native launcher or a trusted embedder.
pub struct WorkflowHost<'a> {
    host: Host<'a>,
    standalone_without_enrollment: bool,
}

impl WorkflowHost<'static> {
    /// Resolve the native installation's protected workflow enrollment.
    #[must_use]
    pub fn native() -> Self {
        Self {
            host: Host::native(),
            standalone_without_enrollment: true,
        }
    }
}

impl<'a> WorkflowHost<'a> {
    /// Use the exact enrollment selected by a trusted embedding application.
    #[must_use]
    pub fn embedded(enrollment_path: &'a Path, uid: u32) -> Self {
        Self {
            host: Host {
                enrollment_path,
                uid,
                owners: None,
            },
            standalone_without_enrollment: false,
        }
    }

    /// Reserve the original managed launch before invoking ix-flow.
    ///
    /// Returns false for a positively out-of-scope launch.
    ///
    /// # Errors
    ///
    /// Enrolled launches with missing scope, signed authority, or exact binding fail.
    #[implements("FR-311-AC-2")]
    pub fn reserve_workflow(
        &self,
        repository: &Path,
        targets: &[PathBuf],
        workflow: &str,
        roots: &WorkflowRoots<'_>,
        locator: Option<LaunchLocator<'_>>,
    ) -> Result<bool, CoreError> {
        let Some((enrollment, _authority)) = self.managed(repository, workflow)? else {
            return if locator.is_some() {
                Err(fail(
                    "M02-workflow-scope",
                    "signed launch does not resolve an enrolled workflow",
                ))
            } else {
                Ok(false)
            };
        };
        let locator = locator.ok_or_else(|| {
            fail(
                "M02-workflow-launch",
                "enrolled workflow requires an exact signed launch and prebound run ID",
            )
        })?;
        let (original, _, signer) =
            enrollment.signed::<Envelope<Object>>(locator.commit, locator.path)?;
        enrollment.check_envelope(&original.subject_revision, &original)?;
        enrollment.authorize(&signer, &original)?;
        let enrolled = enrollment.revision(&original.subject_revision)?;
        let Some(session) = &original.session_generation else {
            return Err(fail(
                "M02-workflow-launch",
                "signed launch lacks a session generation",
            ));
        };
        let usable_id = session.subject.kind == "native_session"
            && session.subject.issuer == QUOIN
            && session.subject.issued_id == locator.run_id
            && super::enrollment::uuid(locator.run_id);
        if !usable_id
            || original.correlation_id != workflow
            || targets.is_empty()
            || targets.iter().any(|target| {
                !enrolled
                    .scope
                    .paths
                    .iter()
                    .any(|path| target.starts_with(repository.join(path)))
                    || enrolled
                        .scope
                        .exclusions
                        .iter()
                        .any(|path| target.starts_with(repository.join(path)))
            })
        {
            return Err(fail(
                "M02-workflow-launch",
                "signed launch, target scope and workflow do not agree",
            ));
        }
        let lock = Locked::open(&enrollment.store, self.host.uid)?;
        let mut state = lock.read(self.host.uid)?;
        let launch = Launch {
            workflow: workflow.into(),
            subject: original.subject_revision,
            request: original.event_id,
            scope_revision: enrollment.program_revision.revision,
            enrollment_generation: enrollment.generation,
            generation: session.revision.clone(),
            targets: targets.to_owned(),
            config_root: roots.config.to_owned(),
            skill_root: roots.skill.to_owned(),
            attached: false,
        };
        if let Some(known) = state.launches.get(locator.run_id) {
            if known.workflow != launch.workflow
                || known.subject != launch.subject
                || known.request != launch.request
                || known.scope_revision != launch.scope_revision
                || known.enrollment_generation != launch.enrollment_generation
                || known.generation != launch.generation
                || known.targets != launch.targets
                || known.config_root != launch.config_root
                || known.skill_root != launch.skill_root
            {
                return Err(fail(
                    "M02-workflow-launch",
                    "workflow ID is already reserved for another launch",
                ));
            }
        } else {
            state.launches.insert(locator.run_id.into(), launch);
            lock.write(&state)?;
        }
        Ok(true)
    }

    /// Attach the actual ix-flow run identity to its authenticated reservation.
    ///
    /// # Errors
    ///
    /// The run must rejoin the exact workflow, repository and reservation.
    pub fn attach_workflow(
        &self,
        repository: &Path,
        workflow: &str,
        run_id: &str,
    ) -> Result<(), CoreError> {
        let (enrollment, _authority) = self.managed(repository, workflow)?.ok_or_else(|| {
            fail(
                "M02-workflow-launch",
                "original managed launch scope unavailable",
            )
        })?;
        let lock = Locked::open(&enrollment.store, self.host.uid)?;
        let mut state = lock.read(self.host.uid)?;
        let launch = state
            .launches
            .get_mut(run_id)
            .filter(|launch| {
                launch.workflow == workflow
                    && launch.scope_revision == enrollment.program_revision.revision
                    && launch.enrollment_generation == enrollment.generation
            })
            .ok_or_else(|| {
                fail(
                    "M02-workflow-launch",
                    "run identity does not join the original reservation",
                )
            })?;
        if !launch.attached {
            launch.attached = true;
            lock.write(&state)?;
        }
        Ok(())
    }

    /// Verify a workflow provider action against the protected managed launch.
    ///
    /// Standalone workflows have no lifecycle grant. This readback never consumes
    /// a lifecycle event or changes an existing run.
    ///
    /// # Errors
    ///
    /// In-scope workflow actions require an attached exact run and target binding.
    #[implements("FR-311-AC-2")]
    pub fn require_workflow(
        &self,
        repository: &Path,
        config_root: &Path,
        targets: &[PathBuf],
        workflow: &str,
        run_id: &str,
    ) -> Result<(), CoreError> {
        let Some((enrollment, _authority)) = self.workflow_enrollment(workflow)? else {
            return Ok(());
        };
        let enrolled = enrolled_repository(&enrollment, repository)?;
        let lock = Locked::open(&enrollment.store, self.host.uid)?;
        let state = lock.read(self.host.uid)?;
        let launch = state.launches.get(run_id);
        if !enrolled && launch.is_none() {
            return Ok(());
        }
        if launch.is_some_and(|launch| {
            enrolled
                && launch.attached
                && launch.workflow == workflow
                && launch.scope_revision == enrollment.program_revision.revision
                && launch.enrollment_generation == enrollment.generation
                && launch.targets == targets
                && launch.config_root == config_root
                && enrollment.revision(&launch.subject).is_ok()
        }) {
            return Ok(());
        }
        Err(fail(
            "M02-workflow-launch",
            "exact attached managed workflow binding is unavailable",
        ))
    }

    fn managed(
        &self,
        repository: &Path,
        workflow: &str,
    ) -> Result<Option<(Enrollment, EnrollmentLock)>, CoreError> {
        let Some((enrollment, authority)) = self.workflow_enrollment(workflow)? else {
            return Ok(None);
        };
        Ok(enrolled_repository(&enrollment, repository)?.then_some((enrollment, authority)))
    }

    fn workflow_enrollment(
        &self,
        workflow: &str,
    ) -> Result<Option<(Enrollment, EnrollmentLock)>, CoreError> {
        if !matches!(workflow, "review" | "design-gate") {
            return Ok(None);
        }
        match fs::symlink_metadata(self.host.enrollment_path) {
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && self.standalone_without_enrollment =>
            {
                return Ok(None);
            }
            Err(error) => return Err(io_unknown("design-approval-enrollment", error)),
            Ok(_) => {}
        }
        let authority = self.host.enrollment_lock()?;
        let enrollment = Enrollment::load(self.host.enrollment_path, self.host.uid)?;
        Ok(Some((enrollment, authority)))
    }
}

fn enrolled_repository(enrollment: &Enrollment, repository: &Path) -> Result<bool, CoreError> {
    let repository = repository
        .canonicalize()
        .map_err(|error| io_unknown("M02-workflow-scope", error))?;
    if repository != enrollment.repository_root
        && repository.starts_with(&enrollment.repository_root)
    {
        return Err(fail(
            "M02-workflow-scope",
            "launch from the exact enrolled repository root",
        ));
    }
    Ok(repository == enrollment.repository_root)
}

pub(super) fn check_signed_run(
    enrollment: &Enrollment,
    state: &Snapshot,
    event: &Envelope<Object>,
) -> Result<(), CoreError> {
    let Some(session) = &event.session_generation else {
        let board_event = matches!(event.event_kind, Kind::E191 | Kind::E192 | Kind::E194);
        if (!board_event && matches!(event.correlation_id.as_str(), "review" | "design-gate"))
            || state.launches.iter().any(|(id, launch)| {
                id == &event.correlation_id
                    || (launch.subject == event.subject_revision
                        && board_event
                        && launch.workflow == "review")
            })
        {
            return Err(fail(
                "M02-workflow-launch",
                "managed action omitted its original run generation",
            ));
        }
        return Ok(());
    };
    if session.subject.kind == "native_session"
        && session.subject.issuer == QUOIN
        && state
            .launches
            .get(&session.subject.issued_id)
            .is_some_and(|launch| {
                launch.attached
                    && launch.subject == event.subject_revision
                    && launch.workflow == event.correlation_id
                    && launch.generation == session.revision
                    && launch.scope_revision == enrollment.program_revision.revision
                    && launch.enrollment_generation == enrollment.generation
            })
    {
        return Ok(());
    }
    Err(fail(
        "M02-workflow-launch",
        "signed managed action lacks its attached run binding",
    ))
}
