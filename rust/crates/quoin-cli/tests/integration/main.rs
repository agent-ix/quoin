// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-cli.

mod access_comparison;
#[path = "../access_modules/mod.rs"]
mod access_modules;
mod clause_text;
mod continuity;
mod effective_access;
mod entitlement_snapshots;
mod field_lineage;
#[cfg(unix)]
mod flow_model;
mod lean_proof_observation;
mod monitoring_events;
#[cfg(unix)]
mod monitoring_support;
#[cfg(unix)]
mod monitoring_ward;
#[path = "../pack_support/mod.rs"]
mod pack_support;
mod policy_analysis;
mod reconcile;
mod recovery;
mod recovery_evidence;
mod recovery_on_paper;
mod release_tools;
#[path = "../signed_observation_support/mod.rs"]
mod signed_observation_support;
#[path = "../suite_registry/mod.rs"]
mod suite_registry;
mod tc_020_workflow_launcher;
mod tc_063_record_attributes_help;
mod tc_099_config_commands;
mod tc_102_shell_cutover;
mod tc_1046_build_version_worktree;
mod tc_1080_matrix_command;
mod tc_1322_change_assurance_exit_grammar;
mod tc_133_bundle_budget;
mod tc_1492_licensed_packs;
mod tc_1493_pack_sandbox;
mod tc_1511_change_assurance_claimed_approval;
mod tc_1597_criticality_mutation_floor;
mod tc_171_profile_mappings;
mod tc_171_security_analysis_skill;
mod tc_172_licensed_pack_boundary;
mod tc_1817_suite004_record;
mod tc_1839_module_lag;
mod tc_1854_dropped_declarations_a;
mod tc_1854_dropped_declarations_b;
mod tc_1915_completeness_advisory;
mod tc_1946_campaign_cli;
mod tc_217_suite_records;
mod tc_2396_change_assurance_external;
mod tc_2472_wind_fixture;
mod tc_2512_recorded_failures;
mod tc_2525_gone_tests;
mod tc_2526_uninspected_mocks;
mod tc_2533_c_cpp_sources;
mod tc_2543_failed_last;
mod tc_2543_gc_open_failures;
mod tc_2543_untagged_and_unread;
mod tc_2544_same_name;
mod tc_2550_unread_inputs;
mod tc_2565_missing_module;
mod tc_2568_older_writer;
mod tc_2599_scan_only;
mod tc_2661_measured_mutation_runs;
mod tc_2672_ada_sources;
mod tc_2692_lifecycle;
mod tc_2692_stress;
mod tc_2726_java_sources;
mod tc_2920_run_source;
mod tc_2921_module_references;
mod tc_2995_java_sources;
mod tc_3002_image_results;
mod tc_3003_nfr_populations;
mod tc_304_evidence_age;
mod tc_3054_repair_gone;
mod tc_3160_upgrade_defaults;
mod tc_3408_static_analysis;
mod tc_3513_paired_verify_command;
mod tc_961_verify_command;
mod tc_985_tamper_command;
mod tc_997_change_assurance_receipt_apparatus;
mod tc_authoring_catalog;
mod tc_catalog_command;
mod tc_contract_impact;
mod tc_contract_impact_names;
mod tc_fr001_fr002_cli_contract;
mod tc_fr030_tool_identity;
mod tc_fr031_advice_filters;
mod tc_fr034_sarif_record;
mod tc_fr048_assurance_record_cli;
mod tc_fr048_record_assurance;
mod tc_fr069_conformance_record;
mod tc_fr099_validator_parity;
mod tc_fr112_npm_update;
#[cfg(unix)]
mod tc_fr116_signed_inspection;
mod tc_fr278_security_testing;
mod tc_fr290_coverage;
mod tc_go_evidence;
mod tc_graph_command;
mod tc_ix_config_root;
mod tc_live_help_contracts;
mod tc_module_command;
#[cfg(unix)]
mod tc_monitor_command;
#[cfg(unix)]
mod tc_monitor_events;
#[cfg(unix)]
mod tc_monitor_rule;
#[cfg(unix)]
mod tc_monitor_sinks;
#[cfg(all(unix, feature = "fsl-monitor-integration"))]
mod tc_monitor_sinks_fsl;
#[cfg(unix)]
mod tc_monitoring_running;
#[cfg(unix)]
mod tc_monitoring_series;
#[cfg(unix)]
mod tc_monitoring_states;
#[cfg(unix)]
mod tc_monitoring_unchanged;
#[cfg(unix)]
mod tc_monitoring_watches;
mod tc_nfr044_selftest_offline;
mod tc_observe_command;
mod tc_plat1806_record_exit;
mod tc_plat2435_reqif_matrix;
mod tc_plat2851_reqif_gone;
mod tc_plat3196_false_passes;
mod tc_plat_1789_signed_approval_chain;
mod tc_plat_1791_gc_cli;
mod tc_plat_2658_import_baseline;
mod tc_release_artifact;
mod tc_release_provenance_command;
mod tc_released_stores;
mod tc_role_independence;
mod tc_selftest_command;
mod tc_semantic_sweep_command;
mod tc_shell_contract;
mod tc_test_result_export;
mod tc_ver80_differential_report_command;
mod tc_version_command;
mod wind_comparison;
mod wind_example;
mod wind_names;
