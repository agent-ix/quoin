// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-core.

#[path = "../common/mod.rs"]
mod common;
#[path = "../../../quoin-cli/tests/suite_registry/mod.rs"]
mod suite_registry;

mod tc_1045_spec_integrity;
mod tc_1080_matrix_boundary;
mod tc_127_goldens_root;
mod tc_165_attachments;
mod tc_166_spec_fuzz_skill;
mod tc_446_reconcile_revalidation;
mod tc_449_config_modules_boundary;
mod tc_452_module_install_criteria;
mod tc_452_semantic_boundary;
mod tc_457_change_assurance_boundary;
mod tc_478_measurement_intake;
mod tc_478_measurement_reports;
mod tc_500_graph_boundary;
mod tc_501_auditor_boundary;
mod tc_502_quire_boundary;
mod tc_961_measurement_verify;
mod tc_fr050_quoin_decision_reconciliation;
mod tc_fr096_boundary_constraints;
mod tc_fr096_refusals;
mod tc_fr117_semantic_module_architecture;
mod tc_fr188_verifier_stdin_broken_pipe;
mod tc_fr278_security_testing;
mod tc_fr312_assurance_depth;
mod tc_library_containment;
mod tc_native_suites_spawn_no_retained_implementation;
mod tc_nfr013_architecture_metrics;
mod tc_nfr046_verifier_limits;
mod tc_plat1250_composed_proof;
mod tc_plat1806_record_exit_status;
mod tc_plat348_finding_and_sbom_record;
mod tc_source_conventions;
mod tc_ver80_differential_report_record;
mod tc_workspace_dependency_graph_is_acyclic;
