// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Clause discharge operations over the evidence host.

mod discharge;
mod verification;

use quoin_core::capabilities::{Capabilities, EvidenceHost};
use quoin_core::error::{CoreError, CoreErrorCode};

pub(crate) mod taxonomy {
    pub(crate) use quoin_core::ops::evidence::taxonomy::map_error;
}
use quoin_core::ops::evidence::boundary::{absolute, bound, parse, value};
pub(crate) use quoin_core::ops::evidence::check_scalar;

pub use self::discharge::{
    ApprovalSubjectRequest, DischargeReportRequest, InwardCompletenessPayload, MAX_DISCHARGE_BYTES,
    PackRequirementsMatrixPayload, PackRequirementsMatrixRequest, RecordDischargeOpRequest,
    RecordDischargePayload, RecordedDischargeFact, RequirementsMatrixPayload, approval_subject,
    discharge_report, inward_completeness, pack_matrix, record_discharge, requirements_matrix,
};
pub(crate) use self::verification::policy_for_binding;
pub use self::verification::{ApprovalInputs, GitsignInputs, check_supplied_report};

fn host<'a>(
    capabilities: &Capabilities<'a>,
    op: &'static str,
) -> Result<&'a dyn EvidenceHost, CoreError> {
    quoin_core::ops::evidence::boundary::host(
        capabilities,
        op,
        "this build dispatched an evidence operation without granting an evidence host",
    )
}
