// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The in-process Stage 9 command boundary (quoin#521).
//!
//! Command families hand parsed requests to the one production runtime. This
//! preserves the core response/diagnostic taxonomy while eliminating the
//! Rust-to-Rust subprocess and its JSON reparse.

use ix_trace_rs::implements;
use quoin_cli_support::core_runtime::{settings, settle_dispatch};
use quoin_core::protocol::Response;
use quoin_core::runtime::dispatch;

/// Invoke a core operation through the retained runtime.
#[implements("FR-029-AC-18")]
pub(crate) fn invoke(operation: &str, request: &serde_json::Value) -> Result<Response, String> {
    invoke_with_settings(operation, request, settings())
}

/// Invoke with a command-scoped runtime setting override.
pub(crate) fn invoke_with_settings(
    operation: &str,
    request: &serde_json::Value,
    runtime_settings: quoin_core::runtime::RuntimeSettings,
) -> Result<Response, String> {
    settle_dispatch(
        operation,
        request,
        dispatch(operation, request, &runtime_settings),
    )
}

/// Invoke with one explicitly selected composed-proof verifier executable.
pub(crate) fn invoke_with_composed_proof_verifier(
    operation: &str,
    request: &serde_json::Value,
    executable: &std::path::Path,
) -> Result<Response, String> {
    let mut runtime_settings = quoin_cli_support::core_runtime::settings();
    runtime_settings.composed_proof_verifier = Some(executable.to_path_buf());
    invoke_with_settings(operation, request, runtime_settings)
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions report failures")]
mod tests {
    use super::invoke;

    /// Trace: quoin#521
    #[test]
    fn tc_521_core_operations_run_in_process_without_the_protocol_executable() {
        let response = invoke("core.ping", &serde_json::json!({}))
            .expect("the embedded runtime answers without a quoin-core process on PATH");
        assert!(response.outcome.carries_payload());
        assert!(response.payload.get("core_version").is_some());
    }
}
