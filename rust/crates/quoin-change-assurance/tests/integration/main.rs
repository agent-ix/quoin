// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Integration tests for quoin-change-assurance.

#[path = "../common/mod.rs"]
mod common;

mod tc_1015_receipt_omission;
mod tc_1511_claimed_approval;
mod tc_1511_record_and_payload;
mod tc_1592_signed_at_boundaries;
mod tc_1788_content_binding;
mod tc_455_attestations;
mod tc_455_boundary;
mod tc_455_contract;
mod tc_455_intake;
mod tc_455_records;
mod tc_455_verify;
mod tc_503_schema_assets;
mod tc_964_apparatus;
mod tc_change_requests;
mod tc_external_configuration;
mod tc_proof_integrity;
mod tc_system_settings;
