// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-graph-analysis.

#[path = "../support/mod.rs"]
mod support;

mod tc_062_unresolved_bindings;
mod tc_1760_stale_cause_parse;
mod tc_385_binding_order_is_not_observable;
mod tc_385_module_sizes;
mod tc_385_one_canonical_json;
mod tc_500_restated_criteria;
