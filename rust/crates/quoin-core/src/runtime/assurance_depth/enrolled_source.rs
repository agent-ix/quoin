// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Enforce one deployment-enrolled Runtime permission domain at the M70 host seam.

use super::{
    Bound, CoreError, Cut, DutyResult, EffectResult, FrozenRequest, Issuance, Locator, Peer,
    PriorPlan, Reference, SourcePermissionDomain, Sources, Subject, WorkflowEnrollment,
};
use ix_factory_contracts::{
    error::{ContractError, ErrorCode},
    permission::{
        OriginalGroupPermissionDisposition, PendSourcePermissionDomain,
        ReadOriginalGroupPermissionDisposition,
    },
};
use ix_trace_rs::implements;
use std::time::Instant;

#[cfg(target_os = "linux")]
use super::RuntimePermissionCustody;

/// Deployment wrapper for the Runtime M31 private source-permission service.
///
/// `enrolled` is the complete `SourcePermissionDomain` pinned in the Runtime
/// deployment. The wrapped host owns the authenticated private channel and
/// the owner custody callback; every M70 lookup and exchange is checked
/// against the same full pin before it reaches either callback.
pub struct EnrolledPermissionSources<'a> {
    inner: &'a dyn Sources,
    enrolled: Option<SourcePermissionDomain>,
    #[cfg(target_os = "linux")]
    runtime_permission: Option<&'a dyn RuntimePermissionCustody>,
}

impl<'a> EnrolledPermissionSources<'a> {
    /// Bind a trusted host source to the exact Runtime deployment enrollment.
    #[must_use]
    pub const fn new(inner: &'a dyn Sources, enrolled: SourcePermissionDomain) -> Self {
        Self {
            inner,
            enrolled: Some(enrolled),
            #[cfg(target_os = "linux")]
            runtime_permission: None,
        }
    }

    /// Keep Runtime permission reads refusing until the deployment has a
    /// complete enrolled source domain.
    #[must_use]
    #[implements("FR-312-AC-6")]
    pub const fn refusing(inner: &'a dyn Sources) -> Self {
        Self {
            inner,
            enrolled: None,
            #[cfg(target_os = "linux")]
            runtime_permission: None,
        }
    }

    /// Use Runtime's authenticated in-process owner for original custody.
    #[must_use]
    #[cfg(target_os = "linux")]
    pub const fn with_runtime_permission(
        mut self,
        runtime_permission: &'a dyn RuntimePermissionCustody,
    ) -> Self {
        self.runtime_permission = Some(runtime_permission);
        self
    }

    fn pin_error() -> ContractError {
        ContractError::new(
            ErrorCode::MismatchedPins,
            "source permission domain differs from Runtime enrollment",
        )
    }

    #[implements("FR-312-AC-6")]
    fn enrollment_error() -> ContractError {
        ContractError::new(
            ErrorCode::UnsupportedBoundary,
            "M70/Runtime-source-permission-owner-unavailable",
        )
    }
}

impl Sources for EnrolledPermissionSources<'_> {
    fn compare(
        &self,
        query: &Locator,
        visit: &mut dyn FnMut(&Cut) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        self.inner.compare(query, visit)
    }

    fn domain(
        &self,
        subject: &Subject,
        prior: Option<&PriorPlan>,
    ) -> Option<SourcePermissionDomain> {
        let enrolled = self.enrolled.as_ref()?;
        self.inner
            .domain(subject, prior)
            .filter(|domain| domain == enrolled)
    }

    fn commit_time(&self, clock: &Reference) -> Option<String> {
        self.inner.commit_time(clock)
    }

    fn issuance(&self, request: &super::Coordinate) -> Option<Issuance> {
        self.inner.issuance(request)
    }

    fn duty_custody(&self, key: &FrozenRequest) -> Option<Bound<DutyResult>> {
        self.inner.duty_custody(key)
    }

    fn effect_custody(&self, key: &FrozenRequest) -> Option<Bound<EffectResult>> {
        self.inner.effect_custody(key)
    }

    fn peer(&self, query: &Locator, original: &Cut) -> Option<Peer> {
        self.inner.peer(query, original)
    }

    fn workflow_enrollment(
        &self,
        plan: &super::Coordinate,
        scope: &super::Scope,
        method: &super::Coordinate,
    ) -> Option<WorkflowEnrollment> {
        self.inner.workflow_enrollment(plan, scope, method)
    }

    fn workflow_assurance_enrollment<'a>(
        &'a self,
        query: &Locator,
        original: &Cut,
        peer: &Peer,
        request: &ix_flow::workflow::Request,
        admission: &ix_flow::workflow::M71OriginalReceipt,
        gate: &ix_flow::workflow::Proof,
    ) -> Option<super::WorkflowAssuranceOwner<'a>> {
        self.inner
            .workflow_assurance_enrollment(query, original, peer, request, admission, gate)
    }

    fn with_peer(
        &self,
        query: &Locator,
        original: &Cut,
        visit: &mut dyn FnMut(Option<Peer>) -> Result<(), CoreError>,
    ) -> Result<(), CoreError> {
        self.inner.with_peer(query, original, visit)
    }

    fn permission_custody(
        &self,
        request: &ReadOriginalGroupPermissionDisposition,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError> {
        let Some(enrolled) = &self.enrolled else {
            return Err(Self::enrollment_error());
        };
        if request.domain != *enrolled {
            return Err(Self::pin_error());
        }
        #[cfg(target_os = "linux")]
        {
            match self.runtime_permission {
                Some(runtime_permission) => {
                    runtime_permission.read_original_group(request, deadline)
                }
                None => self.inner.permission_custody(request, deadline),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.inner.permission_custody(request, deadline)
        }
    }

    fn permission_pend_and_read(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Option<Result<OriginalGroupPermissionDisposition, ContractError>> {
        let Some(enrolled) = &self.enrolled else {
            return Some(Err(Self::enrollment_error()));
        };
        if request.domain != *enrolled {
            return Some(Err(Self::pin_error()));
        }
        #[cfg(target_os = "linux")]
        {
            self.runtime_permission
                .map(|owner| owner.pend_and_read_original(request, deadline))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (request, deadline);
            None
        }
    }

    #[implements("FR-312-AC-6")]
    fn permission_lookup_original(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Option<Result<Option<OriginalGroupPermissionDisposition>, ContractError>> {
        #[cfg(target_os = "linux")]
        {
            let Some(enrolled) = &self.enrolled else {
                return Some(Err(Self::enrollment_error()));
            };
            if request.domain != *enrolled {
                return Some(Err(Self::pin_error()));
            }
            self.runtime_permission
                .map(|owner| owner.lookup_original_group(request, deadline))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (request, deadline);
            None
        }
    }

    #[cfg(unix)]
    fn open(
        &self,
        domain: &SourcePermissionDomain,
        deadline: Instant,
    ) -> Result<std::os::unix::net::UnixStream, ContractError> {
        let Some(enrolled) = &self.enrolled else {
            return Err(Self::enrollment_error());
        };
        if domain != enrolled {
            return Err(Self::pin_error());
        }
        self.inner.open(domain, deadline)
    }
}
