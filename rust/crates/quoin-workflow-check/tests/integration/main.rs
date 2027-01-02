// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-workflow-check.

mod tc_013_tag_attestation_preserves_manual_release_paths;
mod tc_fr095_ordinary_authoring;
mod tc_fr112_distribution_contract;
mod tc_fr116_evidence_observation_workflow;
mod tc_fr186_assurance_handoff;
mod tc_fr186_release_evidence_artifact;
mod tc_fr307_ix_module;
#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64")
))]
mod tc_fr307_native_identity;
