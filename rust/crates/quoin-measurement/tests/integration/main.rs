// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-measurement.

#[path = "../common/census.rs"]
mod census;
#[path = "../common/copy.rs"]
mod copy;
#[path = "../common/paths.rs"]
mod paths;
#[path = "../common/release_evidence.rs"]
mod release_evidence;

mod tc_1016_constant_predictor_intake;
mod tc_165_measurement_attachments;
mod tc_1947_campaign_input_origins;
mod tc_1948_observation_interval_intake;
mod tc_1954_interval_decisions;
mod tc_2400_population_set;
mod tc_2500_paired_runs;
mod tc_2607_raw_evidence_integrity;
mod tc_2720_raw_file_digests;
mod tc_2893_dated_claims;
mod tc_2893_future_time;
mod tc_2893_open_clock;
mod tc_2893_operational_attention;
mod tc_3000_proportion_population;
mod tc_3500_paired_verify;
mod tc_3600_report_order;
mod tc_468_boundary;
mod tc_468_date_time;
mod tc_468_module_sizes;
mod tc_468_source_seam;
mod tc_469_reports;
mod tc_469_wire_enums;
mod tc_471_intake;
mod tc_472_evidence_representations;
mod tc_472_operational_lock;
mod tc_477_collection_location;
mod tc_479_fr044_fr045_criteria;
mod tc_479_fr056_criteria;
mod tc_479_fr057_criteria;
mod tc_479_fr058_criteria;
mod tc_479_fr059_criteria;
mod tc_479_fr060_criteria;
mod tc_479_fr061_criteria;
mod tc_958_stage_verdicts;
mod tc_960_statistical_design;
mod tc_961_measurement_verify;
mod tc_968_portfolio_ranking;
mod tc_975_protected_apparatus;
mod tc_fr100_readonly_corpus;
mod tc_fr100_single_domain_sources;
mod tc_fr252_evidence_v2;
mod tc_nfr023_figure_provenance;
