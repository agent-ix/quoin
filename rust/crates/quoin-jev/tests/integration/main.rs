// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-jev.

#[path = "../eval_v2_support/mod.rs"]
mod eval_v2_support;
#[path = "../gap_battery_support/mod.rs"]
mod gap_battery_support;
#[path = "../gap_remaining4_support/mod.rs"]
mod gap_remaining4_support;
#[path = "../gap_semantic_support/mod.rs"]
mod gap_semantic_support;
#[path = "../support/mod.rs"]
mod support;

mod corpus_adequacy;
mod ears_grading_math;
mod eval_v2_corpus;
mod gap_remaining4_labels;
mod grading_math;
mod live_criterion_strength;
mod live_ears_semantic;
mod live_eval_v2;
mod live_gap_battery;
mod live_gap_remaining4;
mod live_gap_semantic;
mod tc_1016_constant_predictor;
mod tc_1024_round2_variants;
mod tc_1027_eval_harness;
mod tc_1028_severity_variants;
mod tc_1029_exceeds_variants;
mod tc_1030_intent_variants;
mod tc_1031_criterion_soundness;
mod tc_1035_python_units;
mod tc_2013_graded_corpus;
mod tc_2022_graded_items;
mod tc_3302_gate_observations;
