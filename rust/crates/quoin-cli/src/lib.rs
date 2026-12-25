// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX
//! The parsers of imported files, for the fuzz targets in `rust/fuzz`. The
//! library is empty in an ordinary build.
#![cfg(fuzzing)]
#![forbid(unsafe_code)]
#![allow(dead_code, reason = "the targets use the parsers, not the commands")]

mod contracts;
#[path = "../../quoin-auditor/tests/integration/readers/choices.rs"]
mod reader_choices;
mod reqif_import;

/// How the `ReqIF` reader broke its rule on a document made from `bytes`.
#[must_use]
pub fn reqif(bytes: &[u8]) -> Option<String> {
    reqif_import::rules::check(bytes).broken
}

/// Give the `ReqIF` reader the text itself: it must only return.
pub fn reqif_raw(bytes: &[u8]) {
    reqif_import::rules::raw(bytes);
}

/// How the `OpenAPI` reader broke its rule on a document made from `bytes`.
#[must_use]
pub fn openapi(bytes: &[u8]) -> Option<String> {
    contracts::openapi_rules(bytes)
}

/// Give the `OpenAPI` reader the text itself: it must only return.
pub fn openapi_raw(text: &str) {
    contracts::openapi_raw(text);
}
