// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-quire.

#[path = "../support/record_sections.rs"]
mod record_sections;

mod analysis_counting;
mod bundle_package;
mod capabilities;
mod fr029_dropped_declarations;
mod payload_contract;
mod systems_load;
mod tc_121_record_key_sections;
mod tc_474_assurance_schema;
mod tc_502_clause_binding_reads;
mod tc_analysis_counting_matrix;
mod tc_fr072_invariants_operations;
mod tc_fr098_validation_parity;
mod tc_fr104_relationship_cases;
mod tc_fr116_ac13_refusal_order;
mod tc_fr116_select_targets;
mod tc_fr122_architecture_record_sections;
mod tc_fr123_business_record_sections;
mod tc_nfr012_skew_diagnostic;
mod tc_record_links;
mod tc_record_tables;
mod volume;
