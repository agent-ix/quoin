// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-evidence.

mod adapter_purity;
mod assurance_record_ids;
mod monitoring_support;
mod store_behaviour;
mod tc_2512_obligation_join;
mod tc_2525_counted_tests;
mod tc_2526_case_table;
mod tc_2526_mock_inspection;
mod tc_2543_gc_retention;
mod tc_2850_skipped_tests;
mod tc_2920_run_source;
mod tc_adapters_behaviour;
mod tc_audit_lines;
mod tc_cargo_deny;
mod tc_contract_conformance_fixtures;
#[cfg(feature = "differential-report")]
mod tc_differential_report_v2;
mod tc_fr030_store_gap_criteria;
mod tc_fr030_symbol_path_join;
mod tc_fr033_junit_corpus;
mod tc_fr033_junit_counts;
mod tc_fr033_junit_xml;
mod tc_fr034_scan_store;
mod tc_fr116_acts;
mod tc_fr120_junit_path_retry;
mod tc_fr151_run_projection_pair;
mod tc_fr276_policy_analysis;
mod tc_fsl_monitor;
mod tc_licence_policy;
mod tc_monitoring_events;
mod tc_monitoring_members;
mod tc_monitoring_readings;
mod tc_monitoring_result;
mod tc_monitoring_running;
mod tc_monitoring_series;
mod tc_monitoring_session;
mod tc_monitoring_sinks;
mod tc_monitoring_state;
mod tc_monitoring_store;
mod tc_nfr025_round_trip;
mod tc_nfr029_self_contained_result;
mod tc_osv_scanner;
mod tc_plat_1791_lost_bindings;
mod tc_repeated_member;
mod tc_scan_coverage;
mod tc_scan_rows;
mod tc_scan_shapes;
mod tc_spdx_fixtures;
mod tc_syft_cyclonedx;
mod tc_test_result_export;
mod tc_test_result_provenance;
