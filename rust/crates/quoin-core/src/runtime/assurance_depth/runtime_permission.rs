// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! In-process caller for Runtime's authenticated source-permission owner.

use std::time::Instant;

use ix_factory_contracts::{
    codec,
    error::{ContractError, ErrorCode},
    permission::{OriginalGroupPermissionDisposition, ReadOriginalGroupPermissionDisposition},
    permission::PendSourcePermissionDomain,
};
use ix_runtime::identity::{
    Actor, Authority, Store,
    source_permission_owner::{SourcePermissionOwner, SourcePermissionOwnerRequest},
};
use ix_trace_rs::implements;

/// Authenticated Runtime custody call used by the M70 writer.
pub trait RuntimePermissionCustody {
    /// Read the exact original under Runtime's current native authority boundary.
    fn read_original_group(
        &self,
        request: &ReadOriginalGroupPermissionDisposition,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>;

    /// Pend the exact M70 request and read the original through the same Runtime boundary.
    fn pend_and_read_original(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError>;
}

/// Production caller for a trusted Runtime owner and its authenticated actor.
pub struct RuntimePermissionCaller<'a, S: Store> {
    owner: &'a SourcePermissionOwner,
    authority: &'a Authority<S>,
    actor: &'a Actor,
    refresh_actor: &'a dyn Fn() -> Result<Actor, ContractError>,
}

impl<'a, S: Store> RuntimePermissionCaller<'a, S> {
    /// Bind the Runtime owner to the active authority, actor and trusted refresh path.
    #[must_use]
    pub const fn new(
        owner: &'a SourcePermissionOwner,
        authority: &'a Authority<S>,
        actor: &'a Actor,
        refresh_actor: &'a dyn Fn() -> Result<Actor, ContractError>,
    ) -> Self {
        Self {
            owner,
            authority,
            actor,
            refresh_actor,
        }
    }
}

impl<S: Store> RuntimePermissionCustody for RuntimePermissionCaller<'_, S> {
    #[implements("FR-312-AC-6")]
    fn read_original_group(
        &self,
        request: &ReadOriginalGroupPermissionDisposition,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError> {
        if Instant::now() >= deadline {
            return Err(ContractError::new(
                ErrorCode::Unavailable,
                "Runtime source permission deadline expired",
            ));
        }
        let mut original = None;
        self.owner.handle(
            self.authority,
            self.actor,
            SourcePermissionOwnerRequest::Group(request.clone()),
            || (self.refresh_actor)(),
            |bytes, owner_deadline| {
                if Instant::now() >= deadline.min(owner_deadline) {
                    return Err(ContractError::new(
                        ErrorCode::Unavailable,
                        "Runtime source permission deadline expired",
                    ));
                }
                original = Some(codec::decode(bytes)?);
                Ok(())
            },
        )?;
        original.ok_or_else(|| {
            ContractError::new(
                ErrorCode::Unavailable,
                "Runtime source permission owner returned no original",
            )
        })
    }

    #[implements("FR-312-AC-6")]
    fn pend_and_read_original(
        &self,
        request: &PendSourcePermissionDomain,
        deadline: Instant,
    ) -> Result<OriginalGroupPermissionDisposition, ContractError> {
        if Instant::now() >= deadline {
            return Err(ContractError::new(
                ErrorCode::Unavailable,
                "Runtime source permission deadline expired",
            ));
        }
        let mut original = None;
        self.owner.handle(
            self.authority,
            self.actor,
            SourcePermissionOwnerRequest::Pend(request.clone()),
            || (self.refresh_actor)(),
            |bytes, owner_deadline| {
                if Instant::now() >= deadline.min(owner_deadline) {
                    return Err(ContractError::new(
                        ErrorCode::Unavailable,
                        "Runtime source permission deadline expired",
                    ));
                }
                original = Some(codec::decode(bytes)?);
                Ok(())
            },
        )?;
        original.ok_or_else(|| {
            ContractError::new(
                ErrorCode::Unavailable,
                "Runtime source permission owner returned no original",
            )
        })
    }
}

#[cfg(all(test, unix))]
#[path = "runtime_permission/tests.rs"]
mod tests;
