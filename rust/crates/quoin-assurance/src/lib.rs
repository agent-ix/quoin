// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

#![forbid(unsafe_code)]

//! Evidence approval checking and the requirements evidence matrix (FR-100).

pub mod approval;
pub mod matrix;

pub use approval::{ApprovalRefusal, ApprovalRequest, ApprovalVerdict, ApprovalVerifier};
pub use quoin_quire_types::requirement_of;

#[cfg(test)]
mod tests {
    use super::requirement_of;
    use ix_trace_rs::trace;

    /// Provenance: agent-ix/quoin#447, agent-ix/quoin#384
    #[trace("FR-040-AC-7")]
    #[test]
    fn tc_447_420_an_obligation_id_names_the_requirement_it_belongs_to() {
        assert_eq!(requirement_of("FR-001-AC-3"), "FR-001");
        assert_eq!(requirement_of("NFR-010-M-2"), "NFR-010");
        assert_eq!(requirement_of("StR-009-VC-1"), "StR-009");
    }
}
