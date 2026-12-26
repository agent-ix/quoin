// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Shared repository evidence assembly for the Quoin and Dossier command adapters.

#![forbid(unsafe_code)]

pub mod analysis_evidence;
pub mod ci_collector;
pub mod completeness;
pub mod config;
pub mod core_runtime;
pub mod evidence;
pub mod formal_rules;
pub mod installed_modules;
pub mod intake_order;
pub mod invocation;
mod manual_acts;
pub mod matrix;
mod monitoring;
mod run_observation;
mod signed_response;

/// Return the version of the Quoin source that supplied these evidence operations.
#[must_use]
pub const fn build_version() -> &'static str {
    env!("QUOIN_VERSION")
}
